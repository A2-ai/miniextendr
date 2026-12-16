//! Runtime shapes of the shared strict contiguous-container conversions, and
//! the strict readers' rule for a double object.
use crate::r_test_utils;

use miniextendr_api::gc_protect::{OwnedProtect, ProtectScope};
use miniextendr_api::strict::{checked_rows_into_sexp, checked_slice_into_sexp};
use miniextendr_api::{SEXPTYPE, SexpExt, Strict, TryFromSexp, r_str};

#[test]
fn strict_containers_keep_integer_storage_empty_rows_and_null_rows() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let values = [1_i64, 2];
        let sexp = scope
            .protect(checked_slice_into_sexp("&[i64]", &values))
            .get();
        assert_eq!(sexp.type_of(), SEXPTYPE::INTSXP);
        assert_eq!(Vec::<i32>::try_from_sexp(sexp).unwrap(), vec![1, 2]);
        let rows = [Some(values.as_slice()), None, Some(&[][..])];
        let sexp = scope
            .protect(checked_rows_into_sexp::<i64, _>(
                "Vec<Option<&[i64]>>",
                rows.into_iter(),
            ))
            .get();
        assert_eq!(sexp.type_of(), SEXPTYPE::VECSXP);
        assert_eq!(sexp.vector_elt(0).type_of(), SEXPTYPE::INTSXP);
        assert_eq!(sexp.vector_elt(1).type_of(), SEXPTYPE::NILSXP);
        assert_eq!(sexp.vector_elt(2).type_of(), SEXPTYPE::INTSXP);
        assert_eq!(sexp.vector_elt(2).len(), 0);
    });
}

/// Outside a miniextendr boundary the strict readers ask R's `is.numeric()`
/// about a double object in isolation: a `Date` is refused with its class, an
/// object R calls numeric is read, an error in the class's method comes back
/// as the reader's error, and R finds the methods a top-level call would find
/// (#2830).
#[test]
fn strict_readers_read_a_double_object_only_when_r_calls_it_numeric() {
    r_test_utils::with_r_thread(|| unsafe {
        let date = OwnedProtect::new(r_str!("as.Date('2024-01-01')").unwrap());
        let refused = "got an object of class \"Date\"";
        let err = Vec::<Strict<i64>>::try_from(date.get()).unwrap_err();
        assert!(err.to_string().contains(refused), "{err}");
        let err = Vec::<Strict<Option<u64>>>::try_from(date.get()).unwrap_err();
        assert!(err.to_string().contains(refused), "{err}");
        let err = Strict::<isize>::try_from(date.get()).unwrap_err();
        assert!(err.to_string().contains(refused), "{err}");

        let number = OwnedProtect::new(r_str!("structure(c(1, 2), class = 'mx_number')").unwrap());
        assert_eq!(
            Vec::<Strict<i64>>::try_from(number.get()).unwrap(),
            [Strict(1), Strict(2)]
        );

        let broken = OwnedProtect::new(
            r_str!(
                "local({
                    registerS3method('is.numeric', 'mx_broken', function(x) stop('broken method'))
                    structure(1, class = 'mx_broken')
                })"
            )
            .unwrap(),
        );
        let err = Vec::<Strict<i64>>::try_from(broken.get()).unwrap_err();
        assert!(
            err.to_string()
                .contains("is.numeric() failed: broken method"),
            "{err}"
        );

        // R finds a method defined in the global environment, as a top-level
        // `is.numeric(x)` would, and a global binding named `is.numeric`
        // does not replace the base function.
        r_str!(
            "is.numeric.mx_global <- function(x) FALSE
             is.numeric <- function(x) TRUE"
        )
        .unwrap();
        let global = OwnedProtect::new(r_str!("structure(1, class = 'mx_global')").unwrap());
        let err = Vec::<Strict<i64>>::try_from(global.get()).unwrap_err();
        assert!(
            err.to_string()
                .contains("got an object of class \"mx_global\""),
            "{err}"
        );
        let err = Strict::<i64>::try_from(date.get()).unwrap_err();
        assert!(err.to_string().contains(refused), "{err}");
        r_str!("rm(is.numeric.mx_global, is.numeric)").unwrap();
    });
}
