//! Collect iterators directly into rooted R vectors.

use miniextendr_api::{RVector, miniextendr};

#[miniextendr(noexport)]
pub fn test_collect_sines(n: i32) -> RVector<f64> {
    (0..n).map(|i| f64::from(i).sin()).collect()
}

#[miniextendr(noexport)]
pub fn test_collect_squares(n: i32) -> RVector<i32> {
    (0..n).map(|i| i * i).collect()
}

#[miniextendr(noexport)]
pub fn test_collect_range() -> RVector<i32> {
    (1..11).collect()
}

#[miniextendr(noexport)]
pub fn test_collect_empty() -> RVector<f64> {
    std::iter::empty().collect()
}

/// An iterator that borrows the argument, whose type has no name.
#[miniextendr(noexport)]
pub fn test_collect_borrowed(x: &[i32]) -> RVector<f64> {
    x.iter().map(|&x| f64::from(x).powi(2)).collect()
}

#[miniextendr(noexport)]
pub fn test_collect_strings_upper(words: Vec<String>) -> RVector<String> {
    words.into_iter().map(|w| w.to_uppercase()).collect()
}

#[miniextendr(noexport)]
pub fn test_collect_strings_numbered(n: i32) -> RVector<String> {
    (1..=n).map(|i| format!("item_{i}")).collect()
}

#[miniextendr(noexport)]
pub fn test_collect_na_f64(n: i32) -> RVector<Option<f64>> {
    (0..n)
        .map(|i| (i % 3 != 0).then_some(f64::from(i)))
        .collect()
}

#[miniextendr(noexport)]
pub fn test_collect_na_i32(n: i32) -> RVector<Option<i32>> {
    (0..n).map(|i| (i % 2 != 0).then(|| i * 10)).collect()
}
