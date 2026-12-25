//! `RPrimitive`, `RStringArray` and `RSourced`: Arrow arrays that remember the
//! R vector they were read from and hand that same vector back.

use miniextendr_api::arrow_impl::{
    Array, Float64Array, Float64Type, Int32Type, RPrimitive, RSourced, RStringArray, StringArray,
    UInt8Type,
};
use miniextendr_api::{ExternalPtr, SEXP, miniextendr};

// region: provenance

/// Return a double vector as an R-backed Arrow array.
/// @param x A double vector.
#[miniextendr]
pub fn arrow_source_f64(x: RPrimitive<Float64Type>) -> RPrimitive<Float64Type> {
    x
}

/// Return an integer vector as an R-backed Arrow array.
/// @param x An integer vector.
#[miniextendr]
pub fn arrow_source_i32(x: RPrimitive<Int32Type>) -> RPrimitive<Int32Type> {
    x
}

/// Return a raw vector as an R-backed Arrow array.
/// @param x A raw vector.
#[miniextendr]
pub fn arrow_source_u8(x: RPrimitive<UInt8Type>) -> RPrimitive<UInt8Type> {
    x
}

/// Return a character vector as an R-backed Arrow array.
/// @param x A character vector.
#[miniextendr]
pub fn arrow_source_strings(x: RStringArray) -> RStringArray {
    x
}

/// Double every value: a computed array has no R source, so it is copied.
/// @param x A double vector.
#[miniextendr]
pub fn arrow_source_doubled(x: RPrimitive<Float64Type>) -> RPrimitive<Float64Type> {
    let doubled: Float64Array = x.iter().map(|v| v.map(|v| v * 2.0)).collect();
    RPrimitive::from_arrow(doubled)
}

/// Upper-case every string: a computed array has no R source.
/// @param x A character vector.
#[miniextendr]
pub fn arrow_source_upper(x: RStringArray) -> RStringArray {
    let upper: StringArray = x.iter().map(|s| s.map(str::to_uppercase)).collect();
    RStringArray::from_arrow(upper)
}

/// What an array knows about its source: whether it has one, whether the
/// nulls are R's own `NA`s, and the number of nulls. The four rows are the
/// argument, a computed copy, and the same two for the strings.
/// @param x A double vector.
/// @param s A character vector.
#[miniextendr]
pub fn arrow_source_facts(x: RPrimitive<Float64Type>, s: RStringArray) -> Vec<i32> {
    fn facts(array: &(impl RSourced + AsRef<dyn Array>)) -> [i32; 3] {
        let nulls = AsRef::<dyn Array>::as_ref(array).null_count();
        [
            i32::from(array.r_source().is_some()),
            i32::from(array.nulls_from_sentinels()),
            i32::try_from(nulls).expect("a short vector"),
        ]
    }
    let x_copy = RPrimitive::from_arrow(x.iter().collect::<Float64Array>());
    let s_copy = RStringArray::from_arrow(s.iter().collect::<StringArray>());
    [facts(&x), facts(&x_copy), facts(&s), facts(&s_copy)].concat()
}

// endregion

// region: arrays kept past the call that read them

/// Arrow arrays stored in an external pointer.
#[derive(ExternalPtr)]
pub struct HeldArrays {
    doubles: RPrimitive<Float64Type>,
    strings: RStringArray,
}

/// Keep two R vectors as Arrow arrays past this call.
/// @param doubles A double vector.
/// @param strings A character vector.
#[miniextendr]
pub fn arrow_source_hold(doubles: RPrimitive<Float64Type>, strings: RStringArray) -> HeldArrays {
    HeldArrays { doubles, strings }
}

/// The R vectors behind the arrays kept by `arrow_source_hold()`.
/// @param held Pointer from `arrow_source_hold()`.
/// @param which `"doubles"` or `"strings"`.
#[miniextendr]
pub fn arrow_source_held(held: &HeldArrays, which: &str) -> Option<SEXP> {
    match which {
        "doubles" => held.doubles.r_source(),
        _ => held.strings.r_source(),
    }
}

/// Keep arrays read from fresh vectors while R allocates, then hand the
/// vectors back (run under `gctorture`).
#[miniextendr(noexport)]
pub fn gc_stress_arrow_sources() -> Vec<String> {
    use miniextendr_api::{Preserved, TryFromSexp};

    let read = |values: &[&str]| {
        // Dropped on return: from here on, only the array keeps the vector.
        let strings = Preserved::new(values.to_vec());
        RStringArray::try_from_sexp(*strings).expect("a character vector")
    };
    let first = read(&["alpha", "beta"]);
    let second = read(&["gamma"]);
    let mut out = Vec::new();
    for array in [first, second] {
        let source = Preserved::new(array);
        out.extend(Vec::<String>::try_from_sexp(*source).expect("a character vector"));
    }
    out
}

// endregion
