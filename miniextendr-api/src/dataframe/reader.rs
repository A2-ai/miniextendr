//! The static part of a derived frame reader. Only positions survive a lookup:
//! neither a translated name nor a child of an ALTREP list is cached.

use super::DataFrame;
use crate::from_r::BatchedErrors;
use crate::{OwnedProtect, SEXP, SexpExt};

#[doc(hidden)]
pub struct ColumnReader<'a, I, const N: usize> {
    frame: &'a DataFrame,
    names: I,
    requested: &'static [&'static str; N],
    positions: [isize; N],
    map_errors: BatchedErrors,
    pub nrow: usize,
}

impl DataFrame {
    /// The derive supplies the distinct fixed column names in sorted order.
    #[doc(hidden)]
    pub fn column_reader<const N: usize>(
        &self,
        requested: &'static [&'static str; N],
    ) -> ColumnReader<'_, impl Iterator<Item = (isize, &'static str)>, N> {
        ColumnReader {
            frame: self,
            names: self.as_list().text_names(),
            requested,
            positions: [-1; N],
            map_errors: BatchedErrors::default(),
            nrow: self.nrow(),
        }
    }
}

impl<I: Iterator<Item = (isize, &'static str)>, const N: usize> ColumnReader<'_, I, N> {
    // Stop at the requested name. A conversion failure must not force later
    // names. Cache earlier matches for out-of-order fields, first match wins.
    fn position(&mut self, name: &str) -> Option<isize> {
        if name.is_empty() {
            return None;
        }
        let slot = self.requested.binary_search(&name).ok()?;
        if self.positions[slot] >= 0 {
            return Some(self.positions[slot]);
        }
        for (i, label) in &mut self.names {
            if label == name {
                self.positions[slot] = i;
                return Some(i);
            }
            if let Ok(other) = self.requested.binary_search(&label)
                && self.positions[other] < 0
            {
                self.positions[other] = i;
            }
        }
        None
    }

    pub fn read<T>(
        &mut self,
        name: &str,
        kind: &str,
        decode: impl FnOnce(SEXP) -> Result<Vec<T>, String>,
    ) -> Result<Vec<T>, String> {
        let i = self
            .position(name)
            .ok_or_else(|| format!("{kind} `{name}` is missing from the data.frame"))?;
        // Both levels of an ALTLIST can produce a fresh, otherwise unrooted child.
        let column = unsafe { OwnedProtect::new(self.frame.as_sexp().vector_elt(i)) };
        let values = decode(column.get())?;
        if values.len() != self.nrow {
            return Err(format!(
                "{kind} `{name}` has length {} but data.frame has {} rows",
                values.len(),
                self.nrow
            ));
        }
        Ok(values)
    }

    /// Check every present pair before zipping cells into maps. None means
    /// this variant does not supply a pair; required cells are checked by
    /// the variant reader. Accumulate across fields in declaration order.
    pub fn check_map<'k, K: 'k + PartialEq>(
        &mut self,
        name: &str,
        pair: impl Fn(usize) -> Option<(&'k [K], usize)>,
        unique: impl Fn(&[K]) -> bool,
    ) {
        for row in 0..self.nrow {
            let Some((keys, values)) = pair(row) else {
                continue;
            };
            if keys.len() != values {
                self.map_errors.push(row, || {
                    format!(
                        "map column `{name}`: key count {}, value count {values}",
                        keys.len()
                    )
                });
            }
            // Avoid a second collection for small cells. For larger cells the
            // derive supplies the set corresponding to the destination map.
            let distinct = if keys.len() <= 8 {
                keys.iter().enumerate().all(|(i, k)| !keys[..i].contains(k))
            } else {
                unique(keys)
            };
            if !distinct {
                self.map_errors
                    .push(row, || format!("map column `{name}`: duplicate keys"));
            }
        }
    }

    /// Report map shape errors before sequential or Rayon row assembly.
    pub fn finish(self) -> Result<(), String> {
        if self.map_errors.is_empty() {
            Ok(())
        } else {
            Err(self.map_errors.position_message("row"))
        }
    }

    /// None denotes a non-list column, not a NULL cell in a list. The derive
    /// distinguishes those for collection fields and parallel map columns.
    pub fn list<T>(
        &mut self,
        name: &str,
        decode: impl Fn(Option<SEXP>, isize) -> Result<T, String>,
    ) -> Result<Vec<T>, String> {
        let nrow = self.nrow;
        self.read(name, "column", |column| {
            if !column.is_list() {
                return (0..nrow).map(|_| decode(None, 0)).collect();
            }
            (0..column.xlength())
                .map(|i| {
                    let cell = unsafe { OwnedProtect::new(column.vector_elt(i)) };
                    decode(Some(cell.get()), i)
                })
                .collect()
        })
    }
}

/// Typed projections, unlike row readers, must visit every name to reject
/// duplicates. Only input positions survive the walk, not R strings or cells.
#[doc(hidden)]
pub struct ColumnProjection<'a, const N: usize> {
    frame: &'a DataFrame,
    fields: &'static [&'static str; N],
    positions: [Option<usize>; N],
    rows: usize,
    errors: Vec<String>,
}

impl DataFrame {
    /// `dataframe(columns)` supplies distinct field labels in sorted order.
    #[doc(hidden)]
    pub fn column_projection<const N: usize>(
        &self,
        fields: &'static [&'static str; N],
        exact: bool,
    ) -> ColumnProjection<'_, N> {
        use std::fmt::Write;
        let mut positions = [None; N];
        let mut duplicates = [false; N];
        let mut errors = Vec::new();
        let mut extras = String::new();
        let names = self.as_sexp().get_names();
        if !names.is_nil() {
            // The zero-sized output lets the name walker batch decoding errors
            // (including lazy names) without building a Vec of owned labels.
            let scan = crate::from_r::map_strsxp_with(names, |label, index| {
                let name = if label == SEXP::na_string() {
                    None
                } else {
                    // SAFETY: the walker roots the label for this call.
                    match unsafe { crate::from_r::try_charsxp_to_str(label) } {
                        Ok(name) => Some(name),
                        Err(e) if exact => return Err(e),
                        Err(_) => return Ok(()),
                    }
                };
                if let Some(slot) = name.and_then(|s| fields.binary_search(&s).ok()) {
                    if positions[slot].is_none() {
                        positions[slot] = Some(index);
                    } else if !duplicates[slot] {
                        duplicates[slot] = true;
                        errors.push(
                            crate::SexpError::DuplicateName(fields[slot].to_owned()).to_string(),
                        );
                    }
                } else if exact {
                    if !extras.is_empty() {
                        extras.push_str(", ");
                    }
                    write!(extras, "{:?}", name.unwrap_or_default()).unwrap();
                }
                Ok(())
            });
            if let Err(e) = scan {
                errors.push(format!("column names: {e}"));
            }
        }
        if !extras.is_empty() {
            errors.push(format!("unexpected extra columns: [{extras}]"));
        }
        ColumnProjection {
            frame: self,
            fields,
            positions,
            rows: self.nrow(),
            errors,
        }
    }
}

impl<T> crate::RVector<T> {
    /// Row count for a typed data-frame column. Unlike `len`, this counts
    /// the first axis of arrays and respects class methods for `NROW`.
    #[doc(hidden)]
    pub fn column_rows(&self) -> Result<usize, super::DataFrameError> {
        let column = unsafe { OwnedProtect::new(self.as_sexp()) };
        super::column_rows(&column)
    }
}

impl<const N: usize> ColumnProjection<'_, N> {
    pub fn read<T: crate::RVectorElement>(
        &mut self,
        slot: usize,
        optional: bool,
    ) -> Option<crate::RVector<T>> {
        let name = self.fields[slot];
        let Some(index) = self.positions[slot] else {
            if !optional {
                self.errors
                    .push(format!("missing required column `{name}`"));
            }
            return None;
        };
        match self.frame.column_index::<crate::RVector<T>>(index) {
            Ok(value) => {
                let col = value.expect("column position from this frame");
                match col.column_rows() {
                    Ok(rows) if rows != self.rows => self.errors.push(format!(
                        "column `{name}`: expected {} rows, got {rows}",
                        self.rows
                    )),
                    Err(e) => self.errors.push(format!("column `{name}`: {e}")),
                    Ok(_) => {}
                }
                Some(col)
            }
            Err(e) => {
                self.errors.push(format!("column `{name}`: {e}"));
                None
            }
        }
    }

    pub fn finish(self, name: &str) -> Result<usize, super::DataFrameError> {
        if self.errors.is_empty() {
            Ok(self.rows)
        } else {
            Err(super::DataFrameError::Conversion(format!(
                "{name}: {}",
                self.errors.join("; ")
            )))
        }
    }
}
