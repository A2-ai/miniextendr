//! Benchmarks for `typed_list!` validation overhead.
//!
//! Measures the cost of `validate_list()` — the runtime check that a named R list
//! conforms to a `TypedListSpec`. Compares validation times for small (3 fields),
//! medium (10 fields), and large (50 fields) specs, plus failure paths and strict
//! (`@exact`) mode.

use miniextendr_api::dots::Dots;
use miniextendr_api::list::List;
use miniextendr_api::typed_list::{TypeSpec, TypedEntry, TypedListSpec, validate_list};
use miniextendr_api::{OwnedProtect, R_xlen_t, SEXP, SEXPTYPE, SexpExt, typed_list};
use miniextendr_bench::raw_ffi;

fn main() {
    miniextendr_bench::init();
    divan::main();
}

// region: Fixture builders — create named R lists matching various spec sizes

/// Build a named VECSXP with `n` numeric(1) entries named "f0", "f1", ..., "f{n-1}".
fn make_numeric_list(n: usize) -> SEXP {
    unsafe {
        let list = raw_ffi::Rf_protect(raw_ffi::Rf_allocVector(SEXPTYPE::VECSXP, n as R_xlen_t));
        let names = raw_ffi::Rf_protect(raw_ffi::Rf_allocVector(SEXPTYPE::STRSXP, n as R_xlen_t));

        for i in 0..n {
            list.set_vector_elt(i as R_xlen_t, SEXP::scalar_real(i as f64));

            let key = format!("f{i}");
            names.set_string_elt(i as R_xlen_t, SEXP::charsxp(&key));
        }

        list.set_names(names);
        raw_ffi::Rf_unprotect(2);
        list
    }
}

const MAX_FIELDS: usize = 50;

// Generate the field names once. Each dynamic table can borrow them, even
// in the spec construction benchmarks that build many tables per run.
fn field_name(i: usize) -> &'static str {
    static NAMES: std::sync::LazyLock<[String; MAX_FIELDS]> =
        std::sync::LazyLock::new(|| std::array::from_fn(|i| format!("f{i}")));
    &NAMES[i]
}

fn numeric_entries(n: usize) -> Vec<TypedEntry> {
    (0..n)
        .map(|i| TypedEntry::required(field_name(i), TypeSpec::Numeric(None)))
        .collect()
}

fn mixed_entries(n: usize) -> Vec<TypedEntry> {
    (0..n)
        .map(|i| {
            let spec = match i % 4 {
                0 => TypeSpec::Numeric(None),
                1 => TypeSpec::Integer(None),
                2 => TypeSpec::Character(None),
                _ => TypeSpec::Logical(None),
            };
            TypedEntry::required(field_name(i), spec)
        })
        .collect()
}

/// Build a named list with mixed types matching `mixed_entries`.
fn make_mixed_list(n: usize) -> SEXP {
    unsafe {
        let list = raw_ffi::Rf_protect(raw_ffi::Rf_allocVector(SEXPTYPE::VECSXP, n as R_xlen_t));
        let names = raw_ffi::Rf_protect(raw_ffi::Rf_allocVector(SEXPTYPE::STRSXP, n as R_xlen_t));

        for i in 0..n {
            let val = match i % 4 {
                0 => SEXP::scalar_real(i as f64),
                1 => SEXP::scalar_integer(i as i32),
                2 => SEXP::scalar_string_from_str("x"),
                _ => SEXP::scalar_logical(true),
            };
            list.set_vector_elt(i as R_xlen_t, val);

            let key = format!("f{i}");
            names.set_string_elt(i as R_xlen_t, SEXP::charsxp(&key));
        }

        list.set_names(names);
        raw_ffi::Rf_unprotect(2);
        list
    }
}

const FIELD_COUNTS: &[usize] = &[3, 10, MAX_FIELDS];
// endregion

// region: Inline typed_list! validation (#2332)

// Keep fixture construction outside the timed loop. Black-box the validated
// value, including its spec, as a caller retaining the result would.
fn typed_dots(dots: &Dots) {
    std::hint::black_box(
        dots.typed(typed_list!(f0 => numeric(1), f1 => numeric(1), f2? => numeric(1)))
            .unwrap(),
    );
}

fn exact_typed_dots(dots: &Dots) {
    std::hint::black_box(
        dots.typed(typed_list!(@exact; f0 => numeric(1), f1 => numeric(1), f2? => numeric(1)))
            .unwrap(),
    );
}

#[divan::bench]
fn typed_call(bencher: divan::Bencher) {
    let list = unsafe { OwnedProtect::new(make_numeric_list(3)) };
    let dots = Dots { inner: list.get() };
    bencher.bench_local(|| typed_dots(divan::black_box(&dots)));
}

#[divan::bench]
fn exact_typed_call(bencher: divan::Bencher) {
    let list = unsafe { OwnedProtect::new(make_numeric_list(3)) };
    let dots = Dots { inner: list.get() };
    bencher.bench_local(|| exact_typed_dots(divan::black_box(&dots)));
}
// endregion

// region: Group 1: Homogeneous numeric validation (happy path)

mod numeric_validation {
    use super::*;

    /// Validate a list with all-numeric fields against a matching spec.
    #[divan::bench(args = FIELD_COUNTS)]
    fn validate_pass(n: usize) {
        let list = make_numeric_list(n);
        let entries = numeric_entries(n);
        let spec = TypedListSpec::new(&entries);
        let list = unsafe { List::from_raw(list) };
        let result = validate_list(list, &spec);
        assert!(result.is_ok());
        let _ = divan::black_box(result);
    }

    /// Validate with a strict spec (no extra fields allowed).
    #[divan::bench(args = FIELD_COUNTS)]
    fn validate_strict_pass(n: usize) {
        let list = make_numeric_list(n);
        let entries = numeric_entries(n);
        let spec = TypedListSpec::strict(&entries);
        let list = unsafe { List::from_raw(list) };
        let result = validate_list(list, &spec);
        assert!(result.is_ok());
        let _ = divan::black_box(result);
    }
}
// endregion

// region: Group 2: Mixed-type validation

mod mixed_validation {
    use super::*;

    /// Validate a list with alternating types against a mixed spec.
    #[divan::bench(args = FIELD_COUNTS)]
    fn validate_mixed_pass(n: usize) {
        let list = make_mixed_list(n);
        let entries = mixed_entries(n);
        let spec = TypedListSpec::new(&entries);
        let list = unsafe { List::from_raw(list) };
        let result = validate_list(list, &spec);
        assert!(result.is_ok());
        let _ = divan::black_box(result);
    }
}
// endregion

// region: Group 3: Failure paths (validation rejects the list)

mod failure_paths {
    use super::*;

    /// Validation fails immediately: first field has wrong type.
    #[divan::bench(args = FIELD_COUNTS)]
    fn wrong_type_first_field(n: usize) {
        // List has all numeric, but spec expects integer for first field.
        let list = make_numeric_list(n);
        let mut entries = numeric_entries(n);
        // Override first entry to expect integer (will fail on numeric input).
        entries[0] = TypedEntry::required("f0", TypeSpec::Integer(None));
        let spec = TypedListSpec::new(&entries);

        let list = unsafe { List::from_raw(list) };
        let result = validate_list(list, &spec);
        assert!(result.is_err());
        let _ = divan::black_box(result);
    }

    /// Validation fails: required field is missing.
    #[divan::bench(args = FIELD_COUNTS)]
    fn missing_required_field(n: usize) {
        let list = make_numeric_list(n);
        let mut entries = numeric_entries(n);
        // Add a required field that doesn't exist in the list.
        entries.push(TypedEntry::required("missing_field", TypeSpec::Any));
        let spec = TypedListSpec::new(&entries);

        let list = unsafe { List::from_raw(list) };
        let result = validate_list(list, &spec);
        assert!(result.is_err());
        let _ = divan::black_box(result);
    }

    /// Strict validation fails: list has extra fields not in spec.
    #[divan::bench]
    fn extra_fields_rejected() {
        // List has 10 fields but spec only expects 3 (strict mode).
        let list = make_numeric_list(10);
        let entries = numeric_entries(3);
        let spec = TypedListSpec::strict(&entries);
        let list = unsafe { List::from_raw(list) };
        let result = validate_list(list, &spec);
        assert!(result.is_err());
        let _ = divan::black_box(result);
    }
}
// endregion

// region: Group 4: Optional fields

mod optional_fields {
    use super::*;

    /// Spec has optional fields that are present in the list.
    #[divan::bench(args = FIELD_COUNTS)]
    fn all_optional_present(n: usize) {
        let list = make_numeric_list(n);
        let entries: Vec<TypedEntry> = (0..n)
            .map(|i| TypedEntry::optional(field_name(i), TypeSpec::Numeric(None)))
            .collect();
        let spec = TypedListSpec::new(&entries);
        let list = unsafe { List::from_raw(list) };
        let result = validate_list(list, &spec);
        assert!(result.is_ok());
        let _ = divan::black_box(result);
    }

    /// Spec has optional fields that are absent (list is smaller).
    #[divan::bench]
    fn optional_fields_missing() {
        // List has 3 fields, spec expects 3 required + 7 optional.
        let list = make_numeric_list(3);
        let mut entries = numeric_entries(3);
        for i in 3..10 {
            entries.push(TypedEntry::optional(field_name(i), TypeSpec::Numeric(None)));
        }
        let spec = TypedListSpec::new(&entries);
        let list = unsafe { List::from_raw(list) };
        let result = validate_list(list, &spec);
        assert!(result.is_ok());
        let _ = divan::black_box(result);
    }
}
// endregion

// region: Group 5: Length-constrained validation

mod length_check {
    use super::*;

    /// Validate numeric fields with exact length constraint (length=1 scalar).
    #[divan::bench(args = FIELD_COUNTS)]
    fn validate_with_length(n: usize) {
        let list = make_numeric_list(n);
        let entries: Vec<TypedEntry> = (0..n)
            .map(|i| {
                TypedEntry::required(
                    field_name(i),
                    TypeSpec::Numeric(Some(1)), // Exact length = 1
                )
            })
            .collect();
        let spec = TypedListSpec::new(&entries);
        let list = unsafe { List::from_raw(list) };
        let result = validate_list(list, &spec);
        assert!(result.is_ok());
        let _ = divan::black_box(result);
    }

    /// Length constraint fails on first field.
    #[divan::bench]
    fn length_mismatch() {
        let list = make_numeric_list(5);
        let mut entries = numeric_entries(5);
        // First field: expect length=100 but actual is length=1.
        entries[0] = TypedEntry::required("f0", TypeSpec::Numeric(Some(100)));
        let spec = TypedListSpec::new(&entries);

        let list = unsafe { List::from_raw(list) };
        let result = validate_list(list, &spec);
        assert!(result.is_err());
        let _ = divan::black_box(result);
    }
}
// endregion

// region: Group 6: Spec construction cost (baseline)

mod spec_construction {
    use super::*;

    /// Cost of building a TypedListSpec with n required numeric entries.
    #[divan::bench(args = FIELD_COUNTS)]
    fn build_spec(n: usize) {
        let entries = numeric_entries(n);
        let spec = TypedListSpec::new(&entries);
        divan::black_box(spec);
    }

    /// Cost of building a strict TypedListSpec.
    #[divan::bench(args = FIELD_COUNTS)]
    fn build_strict_spec(n: usize) {
        let entries = numeric_entries(n);
        let spec = TypedListSpec::strict(&entries);
        divan::black_box(spec);
    }

    /// Cost of building a mixed-type spec.
    #[divan::bench(args = FIELD_COUNTS)]
    fn build_mixed_spec(n: usize) {
        let entries = mixed_entries(n);
        let spec = TypedListSpec::new(&entries);
        divan::black_box(spec);
    }
}
// endregion
