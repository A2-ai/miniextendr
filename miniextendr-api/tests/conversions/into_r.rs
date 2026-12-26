//! Integration tests for IntoR conversions that require an embedded R runtime.

use crate::r_test_utils;

use miniextendr_api::altrep_traits::NA_LOGICAL;
use miniextendr_api::into_r::IntoR;
use miniextendr_api::prelude::{SEXP, SexpExt};
use miniextendr_api::{R_xlen_t, RLogical, Rboolean, SEXPTYPE};

fn scalar_logical(sexp: SEXP) -> i32 {
    sexp.logical_elt(0)
}

fn string_elt_val(sexp: SEXP, idx: usize) -> Option<String> {
    sexp.string_elt_str(idx as R_xlen_t).map(|s| s.to_string())
}

#[cfg(feature = "borsh")]
#[test]
fn borsh_conversion_returns_serialization_errors() {
    use miniextendr_api::condition::RConditionData;
    use miniextendr_api::{Borsh, TryFromSexp};

    r_test_utils::with_r_thread(|| {
        for unchecked in [false, true] {
            let convert = |value| {
                if unchecked {
                    // SAFETY: this test runs on the embedded R thread.
                    unsafe { Borsh(value).try_into_sexp_unchecked() }
                } else {
                    Borsh(value).try_into_sexp()
                }
            };
            let raw = convert(1.5_f64).unwrap();
            assert_eq!(
                Vec::<u8>::try_from_sexp(raw).unwrap(),
                1.5_f64.to_le_bytes()
            );
            let err = convert(f64::NAN).unwrap_err();
            assert_eq!(
                err.message(),
                borsh::to_vec(&f64::NAN).unwrap_err().to_string()
            );
        }
    });
}

#[test]
fn i32_min_is_na_only_in_native_storage() {
    use miniextendr_api::{IsNA, TryFromSexp};

    fn convert<T: IntoR>(value: T, unchecked: bool) -> SEXP {
        if unchecked {
            // SAFETY: this test runs on the embedded R thread.
            unsafe { value.into_sexp_unchecked() }
        } else {
            value.into_sexp()
        }
    }

    r_test_utils::with_r_thread(|| {
        for unchecked in [false, true] {
            let native = convert(i32::MIN, unchecked);
            assert_eq!(native.type_of(), SEXPTYPE::INTSXP);
            assert!(native.integer_elt(0).is_na());

            let native = convert(vec![1, i32::MIN, 3], unchecked);
            assert_eq!(native.type_of(), SEXPTYPE::INTSXP);
            assert_eq!(Vec::<i32>::try_from_sexp(native).unwrap(), [1, i32::MIN, 3]);

            let min = convert(Some(i32::MIN), unchecked);
            assert_eq!(min.type_of(), SEXPTYPE::REALSXP);
            assert_eq!(min.real_elt(0), f64::from(i32::MIN));

            let none = convert(None::<i32>, unchecked);
            assert_eq!(none.type_of(), SEXPTYPE::INTSXP);
            assert!(none.integer_elt(0).is_na());

            let ordinary = convert(vec![Some(i32::MIN + 1), None], unchecked);
            assert_eq!(ordinary.type_of(), SEXPTYPE::INTSXP);
            assert_eq!(ordinary.integer_elt(0), i32::MIN + 1);
            assert!(ordinary.integer_elt(1).is_na());

            let mixed = convert(vec![None, Some(i32::MIN), Some(3), None], unchecked);
            assert_eq!(mixed.type_of(), SEXPTYPE::REALSXP);
            assert!(mixed.real_elt(0).is_na());
            assert_eq!(mixed.real_elt(1), f64::from(i32::MIN));
            assert_eq!(mixed.real_elt(2), 3.);
            assert!(mixed.real_elt(3).is_na());

            let pairs = [("x", None), ("x", Some(i32::MIN)), ("", Some(3))];
            let named = convert(NamedVector(&pairs[..]), unchecked);
            assert_eq!(named.type_of(), SEXPTYPE::REALSXP);
            assert_eq!(extract_names(named), ["x", "x", ""]);
            assert!(named.real_elt(0).is_na());
            assert_eq!(named.real_elt(1), f64::from(i32::MIN));
            assert_eq!(named.real_elt(2), 3.);
        }
    });
}

#[test]
fn optional_doubles_preserve_r_na_and_ordinary_nan() {
    use miniextendr_api::TryFromSexp;

    r_test_utils::with_r_thread(|| {
        let na = f64::from_bits(0x7ff0_0000_0000_07a2);
        let x = vec![Some(na), None, Some(f64::NAN)].into_sexp();
        let values = Vec::<Option<f64>>::try_from_sexp(x).unwrap();
        assert_eq!(values[..2], [None, None]);
        assert!(values[2].is_some_and(f64::is_nan));
    });
}

#[test]
fn into_r_suite() {
    r_test_utils::with_r_thread(|| {
        test_option_rlogical_scalar();
        test_vec_option_rlogical();
        test_vec_option_rboolean();
        test_string_slice();
        test_as_named_list_vec();
        test_as_named_list_array();
        test_as_named_vector_vec();
        test_as_named_vector_array();
        test_as_named_vector_option();
        test_as_named_list_slice();
        test_as_named_vector_slice();
    });
}

fn test_option_rlogical_scalar() {
    let sexp = Option::<RLogical>::Some(RLogical::TRUE).into_sexp();
    assert_eq!(sexp.type_of(), SEXPTYPE::LGLSXP);
    assert_eq!(scalar_logical(sexp), 1);

    let sexp_na = Option::<RLogical>::None.into_sexp();
    assert_eq!(sexp_na.type_of(), SEXPTYPE::LGLSXP);
    assert_eq!(scalar_logical(sexp_na), NA_LOGICAL);
}

fn test_vec_option_rlogical() {
    let sexp = vec![Some(RLogical::TRUE), None, Some(RLogical::FALSE)].into_sexp();
    assert_eq!(sexp.type_of(), SEXPTYPE::LGLSXP);
    assert_eq!(sexp.xlength(), 3);

    let elts: Vec<i32> = (0..3).map(|i| sexp.logical_elt(i)).collect();
    assert_eq!(elts, &[1, NA_LOGICAL, 0]);
}

fn test_vec_option_rboolean() {
    let sexp = vec![Some(Rboolean::TRUE), None, Some(Rboolean::FALSE)].into_sexp();
    assert_eq!(sexp.type_of(), SEXPTYPE::LGLSXP);
    assert_eq!(sexp.xlength(), 3);

    let elts: Vec<i32> = (0..3).map(|i| sexp.logical_elt(i)).collect();
    assert_eq!(elts, &[1, NA_LOGICAL, 0]);
}

fn test_string_slice() {
    let items = vec!["alpha".to_string(), "beta".to_string()];
    let sexp = items.as_slice().into_sexp();
    assert_eq!(sexp.type_of(), SEXPTYPE::STRSXP);
    assert_eq!(sexp.xlength(), 2);

    assert_eq!(string_elt_val(sexp, 0), Some("alpha".to_string()));
    assert_eq!(string_elt_val(sexp, 1), Some("beta".to_string()));
}

// region: NamedList / NamedVector tests

// SexpExt already imported above
use miniextendr_api::{NamedList, NamedVector};

/// Extract names from an R SEXP as Vec<String>.
fn extract_names(sexp: SEXP) -> Vec<String> {
    let names = sexp.get_names();
    let n = names.len();
    (0..n)
        .map(|i| {
            names
                .string_elt_str(i as R_xlen_t)
                .unwrap_or("")
                .to_string()
        })
        .collect()
}

fn test_as_named_list_vec() {
    let pairs: Vec<(String, i32)> = vec![("a".into(), 1), ("b".into(), 2), ("c".into(), 3)];
    let list: NamedList = pairs.into_iter().collect();
    let sexp = list.as_list().as_sexp();
    assert_eq!(sexp.type_of(), SEXPTYPE::VECSXP);
    assert_eq!(sexp.xlength(), 3);

    let names = extract_names(sexp);
    assert_eq!(names, vec!["a", "b", "c"]);

    // Values are length-1 integer vectors
    assert_eq!(sexp.vector_elt(0).as_integer(), Some(1));
    assert_eq!(sexp.vector_elt(1).as_integer(), Some(2));
    assert_eq!(sexp.vector_elt(2).as_integer(), Some(3));
}

fn test_as_named_list_array() {
    let pairs = [("x", 1.0f64), ("y", 2.0)];
    let list: NamedList = pairs.into_iter().collect();
    let sexp = list.as_list().as_sexp();
    assert_eq!(sexp.type_of(), SEXPTYPE::VECSXP);
    assert_eq!(sexp.xlength(), 2);

    let names = extract_names(sexp);
    assert_eq!(names, vec!["x", "y"]);
}

fn test_as_named_vector_vec() {
    let pairs: Vec<(&str, i32)> = vec![("alice", 95), ("bob", 87)];
    let sexp = NamedVector(pairs).into_sexp();
    assert_eq!(sexp.type_of(), SEXPTYPE::INTSXP);
    assert_eq!(sexp.xlength(), 2);

    let names = extract_names(sexp);
    assert_eq!(names, vec!["alice", "bob"]);
    let data: &[i32] = unsafe { sexp.as_slice() };
    assert_eq!(data, &[95, 87]);
}

fn test_as_named_vector_array() {
    let pairs = [("x", 1.0f64), ("y", 2.0), ("z", 3.0)];
    let sexp = NamedVector(pairs).into_sexp();
    assert_eq!(sexp.type_of(), SEXPTYPE::REALSXP);
    assert_eq!(sexp.xlength(), 3);

    let names = extract_names(sexp);
    assert_eq!(names, vec!["x", "y", "z"]);

    let data: &[f64] = unsafe { sexp.as_slice() };
    assert_eq!(data, &[1.0, 2.0, 3.0]);
}

fn test_as_named_vector_option() {
    let pairs: Vec<(&str, Option<i32>)> = vec![("a", Some(1)), ("b", None), ("c", Some(3))];
    let sexp = NamedVector(pairs).into_sexp();
    assert_eq!(sexp.type_of(), SEXPTYPE::INTSXP);
    assert_eq!(sexp.xlength(), 3);

    let names = extract_names(sexp);
    assert_eq!(names, vec!["a", "b", "c"]);

    let data: &[i32] = unsafe { sexp.as_slice() };
    assert_eq!(data[0], 1);
    assert_eq!(data[1], i32::MIN); // NA_integer_
    assert_eq!(data[2], 3);
}

fn test_as_named_list_slice() {
    struct Key(&'static str);
    impl AsRef<str> for Key {
        fn as_ref(&self) -> &str {
            self.0
        }
    }
    let pairs = [(Key("a"), 1_i32), (Key("b"), 2)];
    let named = unsafe { miniextendr_api::OwnedProtect::new(NamedVector(&pairs[..]).into_sexp()) };
    assert_eq!(extract_names(named.get()), ["a", "b"]);
    let list: NamedList = pairs.iter().collect();
    let sexp = list.as_list().as_sexp();
    assert_eq!(sexp.type_of(), SEXPTYPE::VECSXP);
    assert_eq!(sexp.xlength(), 2);

    let names = extract_names(sexp);
    assert_eq!(names, vec!["a", "b"]);
}

fn test_as_named_vector_slice() {
    let pairs: &[(&str, f64)] = &[("x", 1.0), ("y", 2.0)];
    let sexp = NamedVector(pairs).into_sexp();
    assert_eq!(sexp.type_of(), SEXPTYPE::REALSXP);
    assert_eq!(sexp.xlength(), 2);

    let names = extract_names(sexp);
    assert_eq!(names, vec!["x", "y"]);

    let data: &[f64] = unsafe { sexp.as_slice() };
    assert_eq!(data, &[1.0, 2.0]);
}
// endregion
