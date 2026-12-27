//! A map read from a `NamedVector` needs present, unique, nonempty and non-NA
//! names. `NamedVec` keeps every value and its name in order.

use crate::r_test_utils;

use miniextendr_api::from_r::{SexpError, TryFromSexp};
use miniextendr_api::{IntoR, NamedVec, NamedVector, OwnedProtect};
use std::collections::{BTreeMap, HashMap};

/// Evaluate R source, protected for the test's duration.
fn r_value(code: &str) -> OwnedProtect {
    let sexp = miniextendr_api::r_str!(code).expect("R code evaluates");
    unsafe { OwnedProtect::new(sexp) }
}

#[test]
fn repeated_name_is_kept_by_named_vec_and_refused_by_named_vector() {
    r_test_utils::with_r_thread(|| {
        let input = r_value("c(id = 8L, name = 24L, id = 4L)");

        let vec = NamedVec::<i32>::try_from_sexp(input.get()).unwrap();
        let output = unsafe { OwnedProtect::new(vec.into_sexp()) };
        let (values, names) = NamedVec::<i32>::try_from_sexp(output.get())
            .unwrap()
            .into_parts();
        assert_eq!(values, [8, 24, 4]);
        assert_eq!(names.unwrap(), ["id", "name", "id"]);

        let hash =
            NamedVector::<HashMap<String, i32>>::try_from_sexp(input.get()).map(|m| m.0.len());
        let tree =
            NamedVector::<BTreeMap<String, i32>>::try_from_sexp(input.get()).map(|m| m.0.len());
        for result in [hash, tree] {
            assert!(
                matches!(&result, Err(SexpError::DuplicateName(name)) if name == "id"),
                "{result:?}"
            );
        }
    });
}

#[test]
fn named_vector_refuses_missing_empty_and_na_names() {
    r_test_utils::with_r_thread(|| {
        for (code, expected) in [
            ("c(1L, 2L)", "NamedVector requires a names attribute"),
            ("c(a = 1L, 2L)", "NamedVector does not allow empty names"),
            (
                "setNames(1:2, c('a', NA))",
                "NamedVector does not allow NA names",
            ),
        ] {
            let input = r_value(code);
            let error = NamedVector::<HashMap<String, i32>>::try_from_sexp(input.get())
                .expect_err(code)
                .to_string();
            assert!(error.contains(expected), "{code}: {error}");
        }
    });
}
