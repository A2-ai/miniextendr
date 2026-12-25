//! Fixtures for `with_protect_headroom`: run an R function with only a few
//! free protect-stack entries, so that code taking one entry per element of
//! its input overflows on a few thousand elements
//! (`tests/testthat/test-protect-headroom.R`).

use std::collections::BTreeMap;

use miniextendr_api::expression::eval_with_handlers;
use miniextendr_api::gc_protect::OwnedProtect;
use miniextendr_api::protect_headroom::{
    protect_stack_depth, protect_stack_size, with_protect_headroom,
};
use miniextendr_api::{List, SEXP, miniextendr, sys};

// region: The harness from R

/// Call `f()` with at most `free` protect-stack entries left free, and return
/// its value. An R error from `f`, the protect-stack overflow included, reaches
/// the caller as raised.
/// @param free Number of protect-stack entries to leave free.
/// @param f A function of no arguments, whose body is the call under test.
#[miniextendr(noexport)]
pub fn protect_headroom_call(free: i32, f: SEXP) -> SEXP {
    let free = usize::try_from(free).expect("free must not be negative");
    // The call is built before the headroom shrinks: only its evaluation runs
    // under it.
    let call = unsafe { OwnedProtect::new(sys::Rf_lang1(f)) };
    with_protect_headroom(free, || unsafe {
        eval_with_handlers(call.get(), sys::R_GlobalEnv)
    })
}

/// The number of entries R's protect stack holds (`--max-ppsize`).
#[miniextendr(noexport)]
pub fn protect_headroom_stack_size() -> i32 {
    i32::try_from(protect_stack_size()).expect("protect stack larger than i32::MAX")
}

/// The number of protect-stack entries in use.
#[miniextendr(noexport)]
pub fn protect_headroom_stack_depth() -> i32 {
    i32::try_from(protect_stack_depth()).expect("protect stack larger than i32::MAX")
}

/// Deliberately faulty: protect one new integer per element, then pop them all.
/// It holds nothing to drop, so R's overflow error jumping out skips nothing.
/// @param n Number of entries to protect.
#[miniextendr(noexport)]
pub fn protect_headroom_faulty(n: i32) -> i32 {
    unsafe {
        for i in 0..n {
            sys::Rf_protect(sys::Rf_ScalarInteger(i));
        }
        sys::Rf_unprotect(n);
    }
    n
}

// endregion

// region: Builders with no fixture sized by an argument elsewhere

/// `List::from_values` of `n` integers.
/// @param n Number of elements.
#[miniextendr(noexport)]
pub fn protect_headroom_list_from_values(n: i32) -> List {
    List::from_values((0..n).collect::<Vec<i32>>())
}

/// `List::from_pairs` of `n` named integers.
/// @param n Number of elements.
#[miniextendr(noexport)]
pub fn protect_headroom_list_from_pairs(n: i32) -> List {
    List::from_pairs((0..n).map(|i| (format!("n{i}"), i)).collect::<Vec<_>>())
}

/// A map of `n` entries, returned as a named list.
/// @param n Number of entries.
#[miniextendr(noexport)]
pub fn protect_headroom_map(n: i32) -> BTreeMap<String, i32> {
    (0..n).map(|i| (format!("n{i}"), i)).collect()
}

/// `n` integer vectors, returned as a list of vectors.
/// @param n Number of vectors.
#[miniextendr(noexport)]
pub fn protect_headroom_nested_vecs(n: i32) -> Vec<Vec<i32>> {
    (0..n).map(|i| vec![i, i]).collect()
}

/// `n` tuple rows, returned as a list of lists.
/// @param n Number of rows.
#[miniextendr(noexport)]
pub fn protect_headroom_tuple_rows(n: i32) -> Vec<(i32, String)> {
    (0..n).map(|i| (i, i.to_string())).collect()
}

/// An Arrow batch of `n` rows with a list column, a binary column and a
/// dictionary of `n` levels, returned as a data frame.
/// @param n Number of rows.
#[cfg(feature = "arrow")]
#[miniextendr(noexport)]
pub fn protect_headroom_arrow_lists(n: i32) -> miniextendr_api::arrow_impl::RecordBatch {
    use miniextendr_api::arrow_impl::arrow_array::{BinaryArray, ListArray, types::Int32Type};
    use miniextendr_api::arrow_impl::{ArrayRef, RecordBatch, StringDictionaryArray};
    use std::sync::Arc;

    let names: Vec<String> = (0..n).map(|i| format!("n{i}")).collect();
    let lists =
        ListArray::from_iter_primitive::<Int32Type, _, _>((0..n).map(|i| Some([Some(i), Some(i)])));
    let levels: StringDictionaryArray = names.iter().map(String::as_str).collect();
    let bytes = BinaryArray::from_iter_values(&names);
    RecordBatch::try_from_iter([
        ("lists", Arc::new(lists) as ArrayRef),
        ("levels", Arc::new(levels) as ArrayRef),
        ("bytes", Arc::new(bytes) as ArrayRef),
    ])
    .expect("columns of n rows")
}

/// Arrow batches of one row, returned as one data frame. Every second column is
/// a list, the others are dictionaries with a string of their own per batch.
/// @param columns Number of columns.
/// @param batches Number of batches.
#[cfg(feature = "arrow")]
#[miniextendr(noexport)]
pub fn protect_headroom_arrow_batches(
    columns: i32,
    batches: i32,
) -> miniextendr_api::arrow_impl::RecordBatches {
    use miniextendr_api::arrow_impl::arrow_array::{
        ListArray, RecordBatchIterator, types::Int32Type,
    };
    use miniextendr_api::arrow_impl::{
        ArrayRef, RecordBatch, RecordBatches, StringDictionaryArray,
    };
    use std::sync::Arc;

    let mut read = (0..batches)
        .map(|batch| {
            let level: StringDictionaryArray = [format!("b{batch}").as_str()].into_iter().collect();
            let level: ArrayRef = Arc::new(level);
            let list: ArrayRef = Arc::new(ListArray::from_iter_primitive::<Int32Type, _, _>([
                Some([Some(batch)]),
            ]));
            RecordBatch::try_from_iter((0..columns).map(|column| {
                let array = if column % 2 == 0 { &level } else { &list };
                (format!("c{column}"), Arc::clone(array))
            }))
        })
        .peekable();
    let schema = match read.peek() {
        Some(Ok(batch)) => batch.schema(),
        _ => panic!("at least one batch and one column"),
    };
    RecordBatches::try_from_reader(RecordBatchIterator::new(read, schema))
        .expect("batches of one schema")
}

// endregion
