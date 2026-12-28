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
    pub fn check_map_lengths(
        &mut self,
        name: &str,
        lengths: impl Fn(usize) -> Option<(usize, usize)>,
    ) {
        for row in 0..self.nrow {
            if let Some((keys, values)) = lengths(row)
                && keys != values
            {
                self.map_errors.push(row, || {
                    format!("map column `{name}`: key count {keys}, value count {values}")
                });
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
