//! `serde::Exact`: values the general serde mapping refuses go to R and come
//! back unchanged (#2848).

use std::collections::BTreeMap;

use miniextendr_api::miniextendr;
use miniextendr_api::serde::{AsDeserialize, AsSerialize, Exact};

/// Coordinates to counts.
type Counts = BTreeMap<(u8, u8), u128>;

fn sample() -> Counts {
    BTreeMap::from([((3, 5), u128::MAX)])
}

/// A map from coordinates to 128-bit counts, encoded exactly
///
/// `serde_exact_counts()` returns a value that R stores and passes back
/// unchanged, as long as its `serde` attributes are kept.
/// @return `list(keys = , values = )` with the attribute `serde = "map"`.
/// @examples
/// x <- serde_exact_counts()
/// serde_exact_check_counts(x)
/// @rdname serde_exact_counts
#[miniextendr]
pub fn serde_exact_counts() -> Exact<Counts> {
    Exact(sample())
}

/// `serde_exact_check_counts()` is `TRUE` when `x` is the same map.
/// @param x A value `serde_exact_counts()` returned.
/// @rdname serde_exact_counts
#[miniextendr]
pub fn serde_exact_check_counts(x: Exact<Counts>) -> bool {
    x.0 == sample()
}

/// The map without entries.
#[miniextendr(noexport)]
pub fn serde_exact_empty_counts() -> Exact<Counts> {
    Exact(Counts::new())
}

/// `x` read and written again.
#[miniextendr(noexport)]
pub fn serde_exact_echo_counts(x: Exact<Counts>) -> Exact<Counts> {
    x
}

/// `i128::MIN`, `i128::MAX` and `u128::MAX`.
#[miniextendr(noexport)]
pub fn serde_exact_extrema() -> Exact<(i128, i128, u128)> {
    Exact((i128::MIN, i128::MAX, u128::MAX))
}

/// Whether `x` holds the values of `serde_exact_extrema()`.
#[miniextendr(noexport)]
pub fn serde_exact_check_extrema(x: Exact<(i128, i128, u128)>) -> bool {
    x.0 == (i128::MIN, i128::MAX, u128::MAX)
}

/// `x` read and written again.
#[miniextendr(noexport)]
pub fn serde_exact_echo_integers(x: Exact<Vec<i128>>) -> Exact<Vec<i128>> {
    x
}

/// The sample map through the general mapping, which refuses it.
#[miniextendr(noexport)]
pub fn serde_exact_general_write() -> AsSerialize<Counts> {
    AsSerialize(sample())
}

/// The sample map read through the general mapping, which refuses it.
#[miniextendr(noexport)]
pub fn serde_exact_general_read(x: AsDeserialize<Counts>) -> bool {
    x.0 == sample()
}
