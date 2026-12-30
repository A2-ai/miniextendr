//! Column discovery for a derived frame reader. Only positions and Rust-owned
//! labels survive a lookup, never transient children of an ALTREP list.

use super::{DataFrame, MapChecks};
use crate::from_r::TryFromSexp;
use crate::{OwnedProtect, SEXP, SexpExt};

#[doc(hidden)]
pub struct ColumnReader<'a, I, const N: usize, const E: usize> {
    frame: &'a DataFrame,
    names: I,
    requested: &'static [&'static str; N],
    positions: [isize; N],
    expanded: &'static [&'static str; E],
    suffixes: [Vec<(usize, usize)>; E],
    pub maps: MapChecks,
    pub nrow: usize,
}

impl DataFrame {
    /// The derive supplies the distinct fixed names and expansion bases, each sorted.
    #[doc(hidden)]
    pub fn column_reader<const N: usize, const E: usize>(
        &self,
        requested: &'static [&'static str; N],
        expanded: &'static [&'static str; E],
    ) -> ColumnReader<'_, impl Iterator<Item = (isize, &'static str)>, N, E> {
        ColumnReader {
            frame: self,
            names: self.as_list().text_names(),
            requested,
            positions: [-1; N],
            expanded,
            suffixes: std::array::from_fn(|_| Vec::new()),
            maps: MapChecks::default(),
            nrow: self.nrow(),
        }
    }
}

// A numeric suffix can only follow the final underscore. For one base,
// strip it directly instead of splitting and searching every input name.
fn expansion(bases: &[&str], label: &str) -> Option<(usize, usize)> {
    let (slot, suffix) = match bases {
        [] => return None,
        [base] => (0, label.strip_prefix(base)?.strip_prefix('_')?),
        _ => {
            let (base, suffix) = label.rsplit_once('_')?;
            (bases.binary_search(&base).ok()?, suffix)
        }
    };
    if !crate::markers::is_column_index(suffix.as_bytes(), 0) {
        return None;
    }
    Some((slot, suffix.parse().ok()?))
}

/// Validate the entire tag column before reading any variant payloads.
/// Edited companions lend their tags directly; R may also supply missing tags.
#[doc(hidden)]
pub fn check_variant_tags<'a>(
    tags: impl Iterator<Item = Option<&'a str>>,
    known: fn(&str) -> bool,
) -> Result<(), String> {
    let mut errors = crate::from_r::BatchedErrors::default();
    for (row, tag) in tags.enumerate() {
        match tag {
            Some(tag) if known(tag) => {}
            Some(tag) => errors.push(row, || format!("unknown variant tag {tag:?}")),
            None => errors.push(row, || "variant tag is NA".to_owned()),
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.position_message("row"))
    }
}

/// The present cells of an expanded field, gathered into the container each
/// row keeps. The parallel struct reader does this for strings on R's thread:
/// the workers then neither clone them nor free the columns' buffers.
#[doc(hidden)]
pub fn gather_rows<T, C: From<Vec<T>>>(columns: Vec<Vec<Option<T>>>, nrow: usize) -> Vec<C> {
    let width = columns.len();
    let mut rows = Vec::new();
    rows.resize_with(nrow, Vec::new);
    for column in columns {
        for (row, value) in rows.iter_mut().zip(column) {
            if let Some(value) = value {
                // One wide row must not set every row's capacity.
                if width < 4 && row.is_empty() {
                    row.reserve_exact(width);
                }
                row.push(value);
            }
        }
    }
    rows.into_iter().map(C::from).collect()
}

impl<I: Iterator<Item = (isize, &'static str)>, const N: usize, const E: usize>
    ColumnReader<'_, I, N, E>
{
    // A fixed field can stop early: conversion errors must not force later
    // names. The first dynamic field needs the rest, including any fixed
    // columns that will be read after it. Cache positions, not R objects.
    fn scan(&mut self, stop: Option<(&str, usize)>) {
        for (i, label) in &mut self.names {
            if E != 0
                && let Some((slot, k)) = expansion(self.expanded, label)
            {
                self.suffixes[slot]
                    .push((k, usize::try_from(i).expect("nonnegative list position")));
            }
            if let Some((name, slot)) = stop
                && label == name
            {
                self.positions[slot] = i;
                break;
            }
            if let Ok(other) = self.requested.binary_search(&label)
                && self.positions[other] < 0
            {
                self.positions[other] = i;
            }
        }
    }

    fn position(&mut self, name: &str) -> Option<isize> {
        if name.is_empty() {
            return None;
        }
        let slot = self.requested.binary_search(&name).ok()?;
        if self.positions[slot] < 0 {
            self.scan(Some((name, slot)));
        }
        (self.positions[slot] >= 0).then_some(self.positions[slot])
    }

    /// Each distinct expanded field is read once, in numeric order up to the
    /// first gap. The other fields' suffixes stay available for their readers.
    pub fn expanded_columns<T>(
        &mut self,
        base: &str,
        conversion_error: &str,
    ) -> Result<Vec<Vec<Option<T>>>, String>
    where
        Vec<Option<T>>:
            TryFromSexp<Access: crate::from_r::access::RawReadable, Error: std::fmt::Display>,
    {
        self.scan(None);
        let slot = self
            .expanded
            .binary_search(&base)
            .expect("declared expansion");
        let mut positions = std::mem::take(&mut self.suffixes[slot]);
        // Sort by position within each suffix so duplicate names retain the
        // first match. A large sparse suffix never determines an allocation.
        positions.sort_unstable();
        positions.dedup_by_key(|(k, _)| *k);
        let nrow = self.nrow;
        let mut columns = Vec::with_capacity(positions.len());
        for (k, i) in positions {
            if k != columns.len() + 1 {
                break;
            }
            let column = self
                .frame
                .column_index::<Vec<Option<T>>>(i)
                .map_err(|e| format!("column `{base}_{k}` {conversion_error}: {e}"))?
                .expect("position from this frame's names");
            if column.len() != nrow {
                return Err(format!(
                    "column `{base}_{k}` has length {} but data.frame has {nrow} rows",
                    column.len()
                ));
            }
            columns.push(column);
        }
        Ok(columns)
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

    pub fn tags(&mut self, name: &str, known: fn(&str) -> bool) -> Result<Vec<String>, String> {
        let tags = self.read(name, "tag column", |column| {
            Vec::<Option<String>>::try_from_sexp(column)
                .map_err(|e| format!("tag column `{name}` could not be read as strings: {e}"))
        })?;
        check_variant_tags(tags.iter().map(Option::as_deref), known)?;
        // Missing tags have already been rejected. Keep the owned strings for dispatch.
        Ok(tags.into_iter().map(Option::unwrap).collect())
    }

    /// Report map errors before sequential or Rayon row assembly.
    pub fn finish(self) -> Result<(), String> {
        self.maps.finish()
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

type NestedField = (
    &'static str,
    Option<&'static [crate::markers::FrameColumn<'static>]>,
);

/// One string buffer per child, rather than one allocation per matching name.
#[derive(Default)]
struct NestedColumns {
    labels: String,
    entries: Vec<(isize, std::ops::Range<usize>)>,
}

impl DataFrame {
    /// Discover all nested fields on the first projection. A variant with no
    /// contributing rows need not read (or even have) any of its columns.
    #[doc(hidden)]
    pub fn nested_frames<const N: usize>(
        &self,
        fields: [NestedField; N],
    ) -> impl Fn(usize) -> Result<Self, String> + '_ {
        let groups = std::cell::OnceCell::new();
        move |slot| {
            // A single field needs no cache across calls. Borrow ordinary
            // labels and allocate exact-sized storage for dense projections.
            if let [(prefix, schema)] = fields.as_slice() {
                return self.nested_frame(prefix, *schema);
            }
            let groups = groups
                .get_or_init(|| self.nested_columns(&fields))
                .as_ref()
                .map_err(Clone::clone)?;
            let columns = &groups[slot];
            Ok(
                self.project_nested(fields[slot].0, columns.entries.len(), |to| {
                    let (i, range) = &columns.entries[to];
                    (*i, &columns.labels[range.clone()])
                }),
            )
        }
    }

    fn nested_frame(
        &self,
        prefix: &str,
        schema: Option<&[crate::markers::FrameColumn<'_>]>,
    ) -> Result<Self, String> {
        let names = self.as_sexp().get_names();
        let lazy = names.is_altrep();
        let mut count = 0;
        // Validate even unselected names, reporting all bad positions as
        // `names()` does. Keep the decoded suffix only for selected columns.
        let labels = crate::from_r::map_strsxp_with(names, |label, _| {
            if label == SEXP::na_string() {
                return Ok(None);
            }
            // SAFETY: the name walk roots the current CHARSXP. Ordinary names
            // stay rooted by this frame. Copy any transient ALTREP text.
            let name = unsafe { crate::from_r::try_charsxp_to_str(label) }?;
            let Some(inner) = name.strip_prefix(prefix) else {
                return Ok(None);
            };
            if schema.is_some_and(|fields| !crate::markers::is_frame_column(fields, inner)) {
                return Ok(None);
            }
            count += 1;
            Ok(Some(if lazy {
                std::borrow::Cow::Owned(inner.to_owned())
            } else {
                std::borrow::Cow::Borrowed(inner)
            }))
        })
        .map_err(|e| format!("the data.frame's column names: {e}"))?;

        let mut selected = Vec::with_capacity(count);
        selected.extend(
            labels
                .iter()
                .enumerate()
                .filter_map(|(i, label)| label.as_ref().map(|_| i)),
        );
        Ok(self.project_nested(prefix, count, |to| {
            let i = selected[to];
            (
                isize::try_from(i).expect("index below XLENGTH"),
                labels[i].as_deref().expect("selected name"),
            )
        }))
    }

    fn project_nested<'a>(
        &self,
        prefix: &str,
        count: usize,
        column: impl Fn(usize) -> (isize, &'a str),
    ) -> Self {
        // Like `select`, repeat the first match for duplicate names.
        let mut first = std::collections::HashMap::with_capacity(count);
        let indices = (0..count).map(|to| {
            let (i, label) = column(to);
            *first.entry(label).or_insert(i)
        });
        if prefix.is_empty() {
            return self.project_columns(indices, |_| None);
        }
        // A rename must not restore a grouping key lost by selection.
        if super::is_grouped_frame(self.as_sexp()) {
            return self.project_columns(indices, |_| None).strip_prefix(prefix);
        }
        self.project_columns(indices, |to| Some(column(to).1))
    }

    fn nested_columns<const N: usize>(
        &self,
        fields: &[NestedField; N],
    ) -> Result<[NestedColumns; N], String> {
        let names = self.as_sexp().get_names();
        let mut groups = std::array::from_fn(|_| NestedColumns::default());
        let mut order: [usize; N] = std::array::from_fn(|i| i);
        order.sort_unstable_by_key(|&i| fields[i].0);
        // Validate even unselected names, reporting all bad positions as
        // `names()` does. Keep only the suffixes selected by a child.
        crate::from_r::map_strsxp_with(names, |label, i| {
            if label == SEXP::na_string() {
                return Ok(());
            }
            // SAFETY: the walk roots this CHARSXP. Copy selected text before
            // advancing, including translated names and transient ALTREP cells.
            let name = unsafe { crate::from_r::try_charsxp_to_str(label) }?;
            let mut record = |slot: usize, inner: &str| {
                if fields[slot]
                    .1
                    .is_some_and(|schema| !crate::markers::is_frame_column(schema, inner))
                {
                    return;
                }
                let columns = &mut groups[slot];
                let start = columns.labels.len();
                columns.labels.push_str(inner);
                columns.entries.push((
                    isize::try_from(i).expect("index below XLENGTH"),
                    start..columns.labels.len(),
                ));
            };
            // Bare fields share the empty prefix. A name like `a_b_x` can
            // belong to both `a_` and `a_b_`, not just the longest match.
            for end in std::iter::once(0).chain(name.match_indices('_').map(|(i, _)| i + 1)) {
                let (prefix, inner) = name.split_at(end);
                let start = order.partition_point(|&slot| fields[slot].0 < prefix);
                for &slot in &order[start..] {
                    if fields[slot].0 != prefix {
                        break;
                    }
                    record(slot, inner);
                }
            }
            Ok(())
        })
        .map_err(|e| format!("the data.frame's column names: {e}"))?;
        Ok(groups)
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
