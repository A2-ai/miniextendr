//! Inverses of the grouped Serde writers. Keep one partition rooted at a
//! time. An ALTREP list can compute a new object for each element access.

use super::{
    DfEnumAccess, EnumReadConfig, Frame, Row, RowDeserializer, dataframe_to_vec_collated,
    is_empty_dataframe, read_tag_variant,
};
use crate::condition::RConditionData;
use crate::serde::{RSerdeError, SplitShape};
use crate::{DataFrame, IntoR, OwnedProtect, ProtectScope, SEXP, SEXPTYPE, SexpExt, TryFromSexp};
use serde::de::{
    DeserializeOwned,
    value::{EnumAccessDeserializer, StrDeserializer},
};
use std::collections::HashSet;

/// Read the output of [`vec_to_dataframe_split`](crate::serde::vec_to_dataframe_split).
///
/// For per-variant lists, rows follow R list order and then row order within
/// each frame. Both grouped shapes discard the original interleaving. Use
/// [`SplitShape::Collated`] to preserve that order.
///
/// Pass `None` for `bare_variant` unless reading a single untagged frame.
/// In that case the writer discarded the variant name, so pass its Serde
/// spelling, for example `Some("Click")`. A named list supplies the name
/// itself. Tagged partitions must agree with their names on every row.
///
/// # Errors
///
/// Rejects missing or duplicate partition names, inconsistent tags, missing
/// bare-frame hints and invalid payloads. The grouped enum reader uses
/// Serde's externally tagged variants, like [`dataframe_to_vec_collated`].
pub fn dataframe_to_vec_split<T: DeserializeOwned>(
    sexp: SEXP,
    shape: SplitShape,
    bare_variant: Option<&str>,
) -> Result<Vec<T>, RSerdeError> {
    let column = match shape {
        SplitShape::Collated { column } => return dataframe_to_vec_collated(sexp, &column),
        SplitShape::PerVariantList => None,
        SplitShape::PerVariantListWithTag { column } => Some(column),
    };
    // SAFETY: keep the input reachable across name conversion and all reads.
    let _input = unsafe { OwnedProtect::new(sexp) };
    let mut rows = Vec::new();
    let mut errors = Vec::new();
    if sexp.is_data_frame() {
        read_partition(sexp, bare_variant, column.as_deref(), &mut rows)?;
    } else {
        let names = split_names(sexp)?;
        for (i, name) in names.iter().enumerate() {
            let frame = partition(sexp, i);
            if let Err(error) = read_partition(*frame, Some(name), column.as_deref(), &mut rows) {
                errors.push(format!("{name:?}: {error}"));
            }
        }
    }
    finish(rows, errors)
}

fn finish<T>(rows: Vec<T>, errors: Vec<String>) -> Result<Vec<T>, RSerdeError> {
    if errors.is_empty() {
        Ok(rows)
    } else {
        Err(RSerdeError::Message(errors.join("; ")))
    }
}

fn split_names(input: SEXP) -> Result<Vec<String>, RSerdeError> {
    if input.type_of() != SEXPTYPE::VECSXP || input.is_data_frame() {
        return Err(RSerdeError::Message(
            "expected a named list of data frames".into(),
        ));
    }
    if input.is_empty() {
        return Ok(Vec::new());
    }
    let names = Vec::<Option<String>>::try_from_sexp(input.get_names())
        .map_err(|e| RSerdeError::Message(format!("invalid partition names: {e}")))?;
    let names: Vec<_> = names.into_iter().map(Option::unwrap_or_default).collect();
    let mut seen = HashSet::new();
    if names.len() != input.len()
        || names
            .iter()
            .any(|name| name.is_empty() || !seen.insert(name))
    {
        return Err(RSerdeError::Message(
            "each partition needs a unique, nonempty name".into(),
        ));
    }
    Ok(names)
}

fn partition(input: SEXP, i: usize) -> OwnedProtect {
    // SAFETY: the index is bounded by the validated R list length. Protect
    // this particular element immediately, even when the parent is rooted.
    let i = isize::try_from(i).expect("an index below an R length fits in isize");
    unsafe { OwnedProtect::new(input.vector_elt(i)) }
}

fn read_partition<T: DeserializeOwned>(
    frame: SEXP,
    expected: Option<&str>,
    column: Option<&str>,
    rows: &mut Vec<T>,
) -> Result<(), RSerdeError> {
    let mut name = expected.map(str::to_owned);
    if name.is_none() && column.is_none() {
        return Err(RSerdeError::Message(
            "an untagged bare data frame needs a bare_variant name".into(),
        ));
    }
    if is_empty_dataframe(frame) {
        // Unit variants have zero columns but still carry a row count.
        let variant = name
            .as_deref()
            .filter(|_| column.is_none())
            .ok_or_else(|| {
                RSerdeError::Message("missing tag column in a zero-column partition".into())
            })?;
        let nrow = crate::dataframe::extract_nrow(frame)
            .map_err(|e| RSerdeError::Message(e.to_string()))?;
        return read_rows(nrow, rows, |_| {
            T::deserialize(StrDeserializer::<RSerdeError>::new(variant))
        });
    }
    let view = DataFrame::from_sexp(frame).map_err(|e| RSerdeError::Message(e.to_string()))?;
    // Refuse a frame with a name that is not text, which `Frame` reads lossily.
    view.names().map_err(RSerdeError::not_text)?;
    // SAFETY: a conversion runs on R's main thread, and the scope drops before
    // the partition's root in the caller.
    let scope = unsafe { ProtectScope::new() };
    let frame = Frame::new(view, EnumReadConfig::default(), &scope);
    if let Some(column) = column
        && frame.column(column).is_none()
    {
        return Err(RSerdeError::Message(format!(
            "missing tag column {column:?}"
        )));
    }
    read_rows(frame.nrow, rows, |i| {
        let row = Row::new(&frame, i);
        if let Some(column) = column {
            let tag = read_tag_variant(&row, column)?;
            if let Some(expected) = &name {
                if *expected != tag {
                    return Err(RSerdeError::Message(format!(
                        "tag {tag:?} disagrees with partition {expected:?}"
                    )));
                }
            } else {
                name = Some(tag.to_owned());
            }
        }
        T::deserialize(EnumAccessDeserializer::new(DfEnumAccess {
            row: &row,
            variant: name.as_deref().expect("a partition has a name or a tag"),
            payload_prefix: String::new(),
        }))
    })
}

fn read_rows<T>(
    nrow: usize,
    rows: &mut Vec<T>,
    mut read: impl FnMut(usize) -> Result<T, RSerdeError>,
) -> Result<(), RSerdeError> {
    let mut errors = Vec::new();
    for row in 0..nrow {
        match read(row) {
            Ok(value) => rows.push(value),
            Err(error) => errors.push(format!("row {}: {error}", row + 1)),
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(RSerdeError::Message(errors.join("; ")))
    }
}

fn read_result_partition<T: DeserializeOwned, U>(
    frame: SEXP,
    rows: &mut Vec<U>,
    wrap: impl Fn(T) -> U,
) -> Result<(), RSerdeError> {
    if is_empty_dataframe(frame) {
        let nrow = crate::dataframe::extract_nrow(frame)
            .map_err(|e| RSerdeError::Message(e.to_string()))?;
        if nrow != 0 {
            return Err(RSerdeError::Message(
                "nonempty result partition has no columns".into(),
            ));
        }
        return Ok(());
    }
    let view = DataFrame::from_sexp(frame).map_err(|e| RSerdeError::Message(e.to_string()))?;
    // SAFETY: as in `read_partition`.
    let scope = unsafe { ProtectScope::new() };
    let frame = Frame::new(view, EnumReadConfig::default(), &scope);
    read_rows(frame.nrow, rows, |i| {
        let row = Row::new(&frame, i);
        T::deserialize(RowDeserializer { row: &row }).map(&wrap)
    })
}

/// Read `list(results = ..., error = ...)` from
/// [`result_to_dataframe`](crate::serde::result_to_dataframe).
///
/// Return all successes followed by all errors, preserving order within
/// each group. Pass the writer's empty-success sentinel (often `()` for
/// R's `NULL`). The sentinel must be distinguishable from a populated
/// success frame. For the all-success bare frame of [`crate::serde::ResultShape::Auto`],
/// read the successes directly with [`dataframe_to_vec`](crate::serde::dataframe_to_vec).
///
/// # Errors
///
/// Rejects missing, duplicate or extra partitions and invalid payloads.
/// An unexpected non-frame value in `results` is never silently discarded.
pub fn dataframe_to_results_split<T: DeserializeOwned, E: DeserializeOwned>(
    sexp: SEXP,
    empty_ok_sentinel: impl IntoR,
) -> Result<Vec<Result<T, E>>, RSerdeError> {
    // SAFETY: protect the list before converting the caller's sentinel.
    let _input = unsafe { OwnedProtect::new(sexp) };
    let names = split_names(sexp)?;
    let (ok, err) = match names.as_slice() {
        [a, b] if a == "results" && b == "error" => (0, 1),
        [a, b] if a == "error" && b == "results" => (1, 0),
        _ => {
            return Err(RSerdeError::Message(
                "expected exactly 'results' and 'error' partitions".into(),
            ));
        }
    };
    let successes = partition(sexp, ok);
    let sentinel = empty_ok_sentinel
        .try_into_sexp()
        .map_err(|e| RSerdeError::Message(e.message()))?;
    // SAFETY: no allocation between conversion and protection.
    let sentinel = unsafe { OwnedProtect::new(sentinel) };
    let mut rows = Vec::new();
    let mut errors = Vec::new();
    if !successes.is_identical(*sentinel)
        && let Err(error) = read_result_partition(*successes, &mut rows, Ok)
    {
        errors.push(format!("results: {error}"));
    }
    let failures = partition(sexp, err);
    if let Err(error) = read_result_partition(*failures, &mut rows, Err) {
        errors.push(format!("error: {error}"));
    }
    finish(rows, errors)
}
