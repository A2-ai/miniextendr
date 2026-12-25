//! Root vctrs attributes at production, including across ProtectScope spills.
#![cfg(feature = "vctrs")]

use crate::r_test_utils;

use miniextendr_api::expression::r_eval_str_global;
use miniextendr_api::list::List;
use miniextendr_api::protect_headroom::with_protect_headroom;
use miniextendr_api::{
    IntoR, IntoVctrs, Preserved, ProtectScope, SEXP, SexpExt, Vctrs, VctrsClass, new_list_of,
    new_rcrd, new_vctr,
};

/// The tests share one R session. Restore normal collection even on a failed assertion.
fn with_gctorture<T>(f: impl FnOnce() -> T) -> T {
    struct Restore;
    impl Drop for Restore {
        fn drop(&mut self) {
            unsafe { r_eval_str_global("gctorture(FALSE)").unwrap() };
        }
    }

    unsafe { r_eval_str_global("gctorture(TRUE)").unwrap() };
    let _restore = Restore;
    f()
}

/// Build fresh attributes, then allocate each constructor's payload. Check
/// every value after dropping the producing scope: the objects now own them.
fn check_constructors(names: &[String]) {
    unsafe {
        let (vctr, rcrd, list) = {
            let inputs = ProtectScope::new();
            let attrs: Vec<_> = names
                .iter()
                .map(|name| (name.as_str(), inputs.scalar_string(name)))
                .collect();

            let vctr =
                Preserved::new(new_vctr(vec![3.5].into_sexp(), &["length"], &attrs, None).unwrap());
            let col = inputs.scalar_integer(17);
            let fields = List::from_raw_pairs(vec![("n", col.get())]);
            let rcrd = Preserved::new(new_rcrd(fields, &["record"], &attrs).unwrap());
            let ptype = inputs.protect(Vec::<i32>::new().into_sexp());
            let list = Preserved::new(
                new_list_of(
                    List::from_raw_pairs_empty(),
                    Some(ptype.get()),
                    Some(0),
                    &["integers"],
                    &attrs,
                )
                .unwrap(),
            );
            (vctr, rcrd, list)
        };

        assert_eq!(vctr.as_real(), Some(3.5));
        assert_eq!(rcrd.vector_elt(0).as_integer(), Some(17));
        assert!(list.get_attr(SEXP::symbol("ptype")).is_integer());
        assert_eq!(list.get_attr(SEXP::symbol("size")).as_integer(), Some(0));
        for name in names {
            let key = SEXP::symbol(name);
            for obj in [&vctr, &rcrd, &list] {
                assert_eq!(obj.get_attr(key).string_elt_str(0), Some(name.as_str()));
            }
        }
    }
}

#[test]
fn fresh_attributes_survive_spill_under_gctorture() {
    r_test_utils::with_r_thread(|| {
        let names = (0..70).map(|i| format!("gc_attr_{i}")).collect::<Vec<_>>();
        with_gctorture(|| check_constructors(&names));
    });
}

#[test]
fn many_attributes_fit_limited_protect_stack_headroom() {
    r_test_utils::with_r_thread(|| {
        let names = (0..5_000)
            .map(|i| format!("large_attr_{i}"))
            .collect::<Vec<_>>();
        with_protect_headroom(1_000, || check_constructors(&names));
    });
}

#[derive(Vctrs)]
#[vctrs(class = "attribute_test_list", base = "list", ptype = "integer()")]
struct IntList {
    #[vctrs(data)]
    values: Vec<Vec<i32>>,
}

/// Build the list under gctorture, and check what vctrs reads from it: the
/// prototype of the elements, and no `size`, since they may differ in size.
#[test]
fn list_derive_sets_the_prototype_and_no_size() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let make = || IntList {
            values: vec![vec![3, 5], vec![7]],
        };
        assert!(make().attrs(&scope).is_empty());
        let output = with_gctorture(|| scope.protect(make().into_vctrs().unwrap()));
        let ptype = output.get_attr(SEXP::symbol("ptype"));
        assert!(ptype.is_integer());
        assert_eq!(ptype.xlength(), 0);
        assert_eq!(output.get_attr(SEXP::symbol("size")), SEXP::nil());
        assert_eq!(output.vector_elt(0).as_slice::<i32>(), &[3, 5]);
        assert_eq!(output.vector_elt(1).as_slice::<i32>(), &[7]);

        // The expression is evaluated once per type.
        let again = with_gctorture(|| scope.protect(make().into_vctrs().unwrap()));
        assert_eq!(again.get_attr(SEXP::symbol("ptype")), ptype);
    });
}

#[derive(Vctrs)]
#[vctrs(class = "bad_prototype", base = "list", ptype = "no_such_function()")]
struct BadPrototype {
    #[vctrs(data)]
    values: Vec<Vec<i32>>,
}

#[test]
fn a_prototype_r_refuses_is_an_error_that_names_it() {
    r_test_utils::with_r_thread(|| {
        let error = BadPrototype { values: vec![] }.into_vctrs().unwrap_err();
        let message = error.to_string();
        assert!(message.contains("`no_such_function()`"), "{message}");
        assert!(message.contains("could not find function"), "{message}");
    });
}

#[derive(Vctrs)]
#[vctrs(
    class = "measurement",
    base = "record",
    extends = "point",
    extends = "sample"
)]
struct Measurement {
    #[vctrs(data)]
    value: Vec<f64>,
    r#type: Vec<i32>,
    #[vctrs(skip)]
    _cache: (),
}

#[test]
fn record_derive_keeps_parent_order_and_private_field_names() {
    use miniextendr_api::TryFromSexp;

    r_test_utils::with_r_thread(|| {
        let make = || {
            Preserved::new(
                Measurement {
                    value: vec![1.0, 3.0],
                    r#type: vec![2, 4],
                    _cache: (),
                }
                .into_vctrs()
                .unwrap(),
            )
        };
        let first = with_gctorture(make);
        first.get_names().set_string_elt(0, SEXP::charsxp("edited"));
        let next = with_gctorture(make);
        assert_eq!(
            Vec::<String>::try_from_sexp(next.get_names()).unwrap(),
            ["value", "type"]
        );
        assert_eq!(
            Vec::<String>::try_from_sexp(next.get_class()).unwrap(),
            ["measurement", "point", "sample", "vctrs_rcrd", "vctrs_vctr"]
        );
        assert_eq!(Measurement::additional_classes(), ["point", "sample"]);
    });
}
