//! The R to JSON conversion keeps the levels, the names and the elements it is
//! reading, whatever an ALTREP callback does to the object they came from.
#![cfg(feature = "serde_json")]

use crate::r_test_utils;
use crate::scripted_altrep::{
    Elements, Integers, Strings, Trap, attach, make_factor, trapped_string,
    with_and_without_gctorture, witness,
};

use miniextendr_api::protect_headroom::{protect_stack_depth, with_protect_headroom};
use miniextendr_api::serde_impl::{
    FactorHandling, JsonOptions, json_from_sexp, json_from_sexp_with, json_object_from_sexp_with,
};
use miniextendr_api::{IntoR, OwnedProtect, Preserved, SEXP, SexpExt, sys};
use serde_json::json;
use std::cell::Cell;
use std::rc::Rc;

fn rooted(x: impl IntoR) -> OwnedProtect {
    unsafe { OwnedProtect::new(x.into_sexp()) }
}

#[test]
fn factor_levels_survive_the_callback_that_detaches_them() {
    with_and_without_gctorture(|| {
        let trap = Trap::default();
        let (levels, seen) = trapped_string("Fast", &trap);
        let codes = rooted(1_i32);
        make_factor(codes.get(), levels.get());
        let factor = Preserved::new(codes.get());
        drop((codes, levels));
        let x = factor.as_sexp();
        trap.set(move || x.set_levels(SEXP::nil()));
        assert_eq!(
            json_from_sexp(x).map_err(|e| e.to_string()),
            Ok(json!("Fast"))
        );
        assert!(x.get_levels().is_nil(), "the trap ran");
        unsafe { sys::R_gc() };
        assert_eq!(seen.strong_count(), 0, "the levels were kept");
    });
}

#[test]
fn a_factor_converts_with_the_levels_it_had_before_its_codes_were_read() {
    with_and_without_gctorture(|| {
        let trap = Trap::default();
        let codes = rooted(Integers {
            len: Box::new(|| 2),
            elt: {
                let trap = trap.clone();
                Box::new(move |_| {
                    trap.spring();
                    1
                })
            },
        });
        let levels = rooted("Fast");
        make_factor(codes.get(), levels.get());
        let x = codes.get();
        trap.set(move || x.set_levels(rooted("Safe").get()));
        assert_eq!(json_from_sexp(x).unwrap(), json!(["Fast", "Fast"]));
        assert_eq!(json_from_sexp(x).unwrap(), json!(["Safe", "Safe"]));
    });
}

#[test]
fn factor_codes_do_not_need_the_levels() {
    with_and_without_gctorture(|| {
        let levels = rooted(Strings {
            len: Box::new(|| panic!("the length of the levels was read")),
            elt: Box::new(|_| panic!("a level was read")),
        });
        let codes = rooted(vec![2, i32::MIN]);
        make_factor(codes.get(), levels.get());
        let opts = JsonOptions::new().factor(FactorHandling::Index);
        assert_eq!(
            json_from_sexp_with(codes.get(), &opts).unwrap(),
            json!([2, null])
        );
    });
}

/// A string that springs `trap` when its length is read, and is `NA` once
/// `owners` counts none.
fn guarded(trap: &Trap, owners: &std::rc::Weak<()>) -> OwnedProtect {
    let (trap, owners) = (trap.clone(), owners.clone());
    rooted(Strings {
        len: Box::new(move || {
            trap.spring();
            1
        }),
        elt: Box::new(move |_| (owners.strong_count() > 0).then_some("kept")),
    })
}

#[test]
fn names_survive_an_element_that_replaces_them() {
    with_and_without_gctorture(|| {
        let (alive, seen) = witness();
        let trap = Trap::default();
        // Strict conversion refuses the NA this returns when the names are
        // gone, so a regression stops before it reads the next name.
        let first = guarded(&trap, &seen);
        let second = rooted(2_i32);
        let names = rooted(vec!["a", "b"]);
        attach(names.get(), alive);
        let list = Preserved::new(unsafe { SEXP::alloc_list(2) });
        let x = list.as_sexp();
        x.set_vector_elt(0, first.get());
        x.set_vector_elt(1, second.get());
        x.set_names(names.get());
        drop((names, second, first));
        trap.set(move || x.set_names(rooted(vec!["c", "d"]).get()));
        assert_eq!(
            json_from_sexp_with(x, &JsonOptions::strict()).map_err(|e| e.to_string()),
            Ok(json!({"a": "kept", "b": 2}))
        );
        assert_eq!(json_from_sexp(x).unwrap(), json!({"c": "kept", "d": 2}));
        unsafe { sys::R_gc() };
        assert_eq!(seen.strong_count(), 0, "the names were kept");
    });
}

#[test]
fn an_object_is_read_with_the_names_that_were_checked() {
    with_and_without_gctorture(|| {
        let trap = Trap::default();
        let (names, seen) = trapped_string("a", &trap);
        let list = Preserved::new(vec![vec![1_i32]]);
        let x = list.as_sexp();
        x.set_names(names.get());
        drop(names);
        trap.set(move || x.set_attr(SEXP::names_symbol(), SEXP::nil()));
        let object = json_object_from_sexp_with(x, &JsonOptions::new());
        assert!(x.get_names().is_nil(), "the trap ran");
        assert_eq!(
            object
                .map(serde_json::Value::Object)
                .map_err(|e| e.to_string()),
            Ok(json!({"a": 1}))
        );
        unsafe { sys::R_gc() };
        assert_eq!(seen.strong_count(), 0, "the names were kept");
    });
}

#[test]
fn an_element_survives_leaving_its_list() {
    with_and_without_gctorture(|| {
        for names in [None, Some("a")] {
            // An ordinary list, which the element takes itself off.
            let trap = Trap::default();
            let (element, seen) = trapped_string("Fast", &trap);
            let list = Preserved::new(unsafe { SEXP::alloc_list(1) });
            let x = list.as_sexp();
            x.set_vector_elt(0, element.get());
            drop(element);
            if let Some(name) = names {
                x.set_names(rooted(name).get());
            }
            trap.set(move || x.set_vector_elt(0, SEXP::nil()));
            let expected = names.map_or(json!(["Fast"]), |name| json!({name: "Fast"}));
            assert_eq!(json_from_sexp(x).unwrap(), expected);
            unsafe { sys::R_gc() };
            assert_eq!(seen.strong_count(), 0, "the element was kept");

            // A list that computes the element and never holds it.
            let computed = rooted(Elements {
                len: 1,
                elt: Box::new(|_| {
                    let trap = Trap::default();
                    let (element, _) = trapped_string("Fast", &trap);
                    trap.set(|| {});
                    element.get()
                }),
            });
            if let Some(name) = names {
                computed.set_names(rooted(name).get());
            }
            assert_eq!(json_from_sexp(computed.get()).unwrap(), expected);
        }
    });
}

#[test]
fn lazy_lists_and_levels_take_bounded_protect_stack() {
    r_test_utils::with_r_thread(|| {
        let peak = Rc::new(Cell::new(0));
        let elements = rooted(Elements {
            len: 5_000,
            elt: {
                let peak = peak.clone();
                Box::new(move |i| {
                    peak.set(peak.get().max(protect_stack_depth()));
                    i32::try_from(i).unwrap().into_sexp()
                })
            },
        });
        let codes = rooted((1..=5_000).collect::<Vec<i32>>());
        let levels = rooted(Strings {
            len: Box::new(|| 5_000),
            elt: Box::new(|_| Some("Fast")),
        });
        make_factor(codes.get(), levels.get());
        let depth = protect_stack_depth();
        let used = with_protect_headroom(1_000, || {
            let base = protect_stack_depth();
            let list = json_from_sexp(elements.get()).unwrap();
            assert_eq!(list[4_999], json!(4_999));
            let labels = json_from_sexp(codes.get()).unwrap();
            assert_eq!(labels.as_array().unwrap().len(), 5_000);
            peak.get() - base
        });
        assert!(used < 10, "{used} entries");
        assert_eq!(protect_stack_depth(), depth);
    });
}
