//! vctrs classes whose `base`, `kind` and `ptype` come from the Rust type.
//!
//! The first two regions are integer classes that say nothing about their base
//! (`tests/testthat/test-vctrs-payload.R` combines them). The others pair the
//! type form with the attribute form, or say only what the type can't.

use miniextendr_api::{
    AsVctrs, IntoList, List, PreferList, PreferVctrs, Rcomplex, Vctrs, miniextendr,
};

// region: An integer class derived without `base`

/// Counts, integers in R because the field is a `Vec<i32>`.
#[derive(Vctrs)]
#[vctrs(class = "typed_count")]
pub struct TypedCount {
    #[vctrs(data)]
    values: Vec<i32>,
}

/// A `typed_count` vector.
/// @param x Integer counts.
/// @keywords internal
#[miniextendr]
pub fn new_typed_count(x: Vec<i32>) -> AsVctrs<TypedCount> {
    AsVctrs(TypedCount { values: x })
}
// endregion

// region: An integer class from an impl block without `kind` and `base`

/// Tallies, integers in R because `new` returns a `Vec<i32>`.
pub struct TypedTally;

/// Integer vctrs class that leaves its base to the constructor.
#[miniextendr(vctrs(abbr = "tly"), internal)]
impl TypedTally {
    /// Create a tally.
    /// @param values Integer counts.
    #[allow(clippy::new_ret_no_self)]
    pub fn new(values: Vec<i32>) -> Vec<i32> {
        values
    }
}
// endregion

// region: The other shapes, derived

/// Rows of integers: a list_of whose prototype is `integer()`, from the
/// element type.
#[derive(Vctrs, PreferVctrs)]
#[vctrs(class = "typed_lists")]
pub struct TypedLists {
    #[vctrs(data)]
    rows: Vec<Vec<i32>>,
}

/// A `typed_lists` vector.
/// @param x List of integer vectors.
/// @keywords internal
#[miniextendr]
pub fn new_typed_lists(x: Vec<Vec<i32>>) -> TypedLists {
    TypedLists { rows: x }
}

/// A record, because two fields are not skipped.
#[derive(Vctrs, PreferVctrs)]
#[vctrs(class = "typed_span", proxy_equal)]
pub struct TypedSpan {
    #[vctrs(data)]
    from: Vec<i32>,
    label: Vec<Option<String>>,
    #[vctrs(skip)]
    _source: String,
}

/// A `typed_span` record.
/// @param from Integer starts.
/// @param label Character labels.
/// @keywords internal
#[miniextendr]
pub fn new_typed_span(from: Vec<i32>, label: Vec<Option<String>>) -> TypedSpan {
    TypedSpan {
        from,
        label,
        _source: "test".to_string(),
    }
}

/// Complex amplitudes, from the field type.
#[derive(Vctrs, PreferVctrs)]
#[vctrs(class = "typed_wave", coerce = "complex", arith)]
pub struct TypedWave {
    #[vctrs(data)]
    values: Vec<Rcomplex>,
}

/// A `typed_wave` vector.
/// @param x Complex amplitudes.
/// @keywords internal
#[miniextendr]
pub fn new_typed_wave(x: Vec<Rcomplex>) -> TypedWave {
    TypedWave { values: x }
}

/// Complex amplitudes, from the attribute.
#[derive(Vctrs, PreferVctrs)]
#[vctrs(class = "wrote_wave", base = "complex", coerce = "complex", arith)]
pub struct WroteWave {
    #[vctrs(data)]
    values: Vec<Rcomplex>,
}

/// A `wrote_wave` vector.
/// @param x Complex amplitudes.
/// @keywords internal
#[miniextendr]
pub fn new_wrote_wave(x: Vec<Rcomplex>) -> WroteWave {
    WroteWave { values: x }
}

/// Lists of dates: a prototype no Rust type gives, evaluated in this package's
/// namespace.
#[derive(Vctrs, PreferVctrs)]
#[vctrs(class = "typed_dates", base = "list", ptype = "typed_dates_ptype()")]
pub struct TypedDates {
    #[vctrs(data)]
    dates: List,
}

/// A `typed_dates` vector.
/// @param x List of `Date` vectors.
/// @keywords internal
#[miniextendr]
pub fn new_typed_dates(x: List) -> TypedDates {
    TypedDates { dates: x }
}
// endregion

// region: The other shapes, from impl blocks

/// A second impl block without a constructor takes its base from the first.
#[miniextendr(vctrs(abbr = "tly"), internal)]
impl TypedTally {
    /// The sum of `values`.
    /// @param values Integer counts.
    pub fn total(values: Vec<i32>) -> i32 {
        values.iter().sum()
    }
}

/// Rows of integers: a list_of, because `new` returns vectors of vectors.
pub struct TypedRows;

/// List-of vctrs class that leaves its kind and prototype to the constructor.
#[miniextendr(vctrs, internal)]
impl TypedRows {
    /// Create the rows.
    /// @param rows List of integer vectors.
    #[allow(clippy::new_ret_no_self)]
    pub fn new(rows: Vec<Vec<i32>>) -> Vec<Vec<i32>> {
        rows
    }
}

/// The fields of a `TypedFraction` record.
#[derive(IntoList, PreferList)]
pub struct FractionFields {
    n: Vec<i32>,
    d: Vec<i32>,
}

/// Fractions: a record, because `new` returns a struct of several fields.
pub struct TypedFraction;

/// Record vctrs class that leaves its kind to the constructor.
#[miniextendr(vctrs, internal)]
impl TypedFraction {
    /// Create fractions.
    /// @param n,d Integer numerators and denominators.
    #[allow(clippy::new_ret_no_self)]
    pub fn new(n: Vec<i32>, d: Vec<i32>) -> FractionFields {
        FractionFields { n, d }
    }
}

/// Complex signals, from the constructor.
pub struct TypedSignal;

/// Complex vctrs class that leaves its base to the constructor.
#[miniextendr(vctrs, internal)]
impl TypedSignal {
    /// Create a signal.
    /// @param values Complex amplitudes.
    #[allow(clippy::new_ret_no_self)]
    pub fn new(values: Vec<Rcomplex>) -> Result<Vec<Rcomplex>, String> {
        Ok(values)
    }
}
// endregion
