//! `SEXP::default()` is R's `NULL`, not a C null pointer (#2469): a default
//! value converted into a list, through `IntoR for SEXP`, is one R can print
//! and save.

use crate::r_test_utils;

use miniextendr_api::expression::RCall;
use miniextendr_api::{IntoR, OwnedProtect, SEXP, SexpExt};

/// A struct whose `SEXP` field takes its `Default`.
#[derive(Default)]
struct Holder {
    value: SEXP,
}

#[test]
fn sexp_default_is_r_null() {
    r_test_utils::with_r_thread(|| {
        let value = SEXP::default();
        assert!(!value.is_null_ptr() && value.is_nil());
        assert!(Holder::default().value.is_nil());
    });
}

#[test]
fn a_default_sexp_inside_a_list_saves() {
    r_test_utils::with_r_thread(|| {
        // SAFETY: on R's main thread; each value is rooted before the next
        // call allocates.
        unsafe {
            let list = OwnedProtect::new((SEXP::default(), Holder::default().value).into_sexp());
            for i in 0..2 {
                let element = list.get().vector_elt(i);
                assert!(!element.is_null_ptr() && element.is_nil(), "element {i}");
            }
            // `serialize()` reads every element: a C null pointer crashes it.
            let bytes = RCall::new("serialize")
                .arg(list.get())
                .arg(SEXP::nil())
                .eval_base()
                .expect("serialize");
            assert!(bytes.xlength() > 0);
        }
    });
}
