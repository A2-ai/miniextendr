//! Tuple alias checks run before creating any Rust references (#2014).
use crate::r_test_utils;

use miniextendr_api::condition::RCondition;
use miniextendr_api::expression::r_eval_str_global;
use miniextendr_api::from_r::borrow::assert_no_aliases;
use miniextendr_api::from_r::{NativeBorrow, TryFromSexp};
use miniextendr_api::gc_protect::ProtectScope;
use miniextendr_api::list::ListBuilder;
use miniextendr_api::unwind_protect::with_r_unwind_protect;
use miniextendr_api::{DataFrame, IntoR, RObject, RVector, SEXP, SexpExt};

type Pair = (&'static mut i32, &'static i32);

fn list(scope: &ProtectScope, elements: &[SEXP]) -> SEXP {
    let builder = unsafe { ListBuilder::new(scope, elements.len()) };
    for (index, &element) in elements.iter().enumerate() {
        unsafe { builder.set(isize::try_from(index).unwrap(), element) };
    }
    builder.into_sexp()
}

/// The message `assert_no_aliases` raises, or `None` when it accepts.
fn alias_error<const N: usize>(
    args: [(SEXP, &str); N],
    borrows: [Option<NativeBorrow>; N],
) -> Option<String> {
    let result = with_r_unwind_protect(
        || {
            unsafe { assert_no_aliases(args, borrows) };
            SEXP::nil()
        },
        None,
    );
    unsafe {
        let scope = ProtectScope::new();
        let result = scope.protect(result);
        RCondition::from_tagged_sexp(result.get()).map(|condition| condition.message)
    }
}

fn rejects<const N: usize>(args: [(SEXP, &str); N], borrows: [Option<NativeBorrow>; N]) -> bool {
    alias_error(args, borrows).is_some()
}

#[track_caller]
fn assert_duplicate(message: Option<String>, param: &str) {
    let message = message.expect("expected an alias error");
    let expected = format!("aliasing native arguments: parameter `{param}` contains duplicate");
    assert!(message.contains(&expected), "{message}");
}

#[track_caller]
fn assert_pair(message: Option<String>, a: &str, b: &str) {
    let message = message.expect("expected an alias error");
    let expected = format!("parameters `{a}` and `{b}` borrow the same non-empty R object");
    assert!(message.contains(&expected), "{message}");
}

#[test]
fn tuple_fields_aliasing_each_other_are_rejected() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let v = scope.protect(7i32.into_sexp()).get();
        let other = scope.protect(8i32.into_sexp()).get();
        let pair = list(&scope, &[v, v]);
        assert_duplicate(alias_error([(pair, "pair")], [Pair::NATIVE_BORROW]), "pair");
        // The shared field may come first.
        assert_duplicate(
            alias_error(
                [(pair, "pair")],
                [<(&'static i32, &'static mut i32)>::NATIVE_BORROW],
            ),
            "pair",
        );
        let distinct = list(&scope, &[v, other]);
        assert!(!rejects([(distinct, "pair")], [Pair::NATIVE_BORROW]));
    });
}

#[test]
fn nested_tuple_and_list_fields_are_walked() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let v = scope.protect(7i32.into_sexp()).get();
        let owned = scope.protect(1i32.into_sexp()).get();
        let pair = list(&scope, &[v, v]);
        let nested = list(&scope, &[pair]);
        assert_duplicate(
            alias_error([(nested, "nested")], [<(Pair,)>::NATIVE_BORROW]),
            "nested",
        );
        // Aliases across sibling tuples: `((i32, &mut i32), (&i32,))`.
        let first = list(&scope, &[owned, v]);
        let second = list(&scope, &[v]);
        let siblings = list(&scope, &[first, second]);
        type Siblings = ((i32, &'static mut i32), (&'static i32,));
        assert_duplicate(
            alias_error([(siblings, "nested")], [Siblings::NATIVE_BORROW]),
            "nested",
        );
        // Duplicate leaves of a list field inside a tuple.
        let leaves = list(&scope, &[v, v]);
        let with_list = list(&scope, &[leaves]);
        assert_duplicate(
            alias_error(
                [(with_list, "pair")],
                [<(Vec<&'static mut i32>,)>::NATIVE_BORROW],
            ),
            "pair",
        );
        // Tuple rows repeat the tuple per element; NULL rows borrow nothing.
        let other = scope.protect(8i32.into_sexp()).get();
        let distinct = list(&scope, &[v, other]);
        let rows = list(&scope, &[distinct, distinct]);
        assert_duplicate(
            alias_error([(rows, "rows")], [<Vec<Pair>>::NATIVE_BORROW]),
            "rows",
        );
        let optional_rows = list(&scope, &[SEXP::nil(), distinct, distinct]);
        assert_duplicate(
            alias_error(
                [(optional_rows, "rows")],
                [<Vec<Option<Pair>>>::NATIVE_BORROW],
            ),
            "rows",
        );
        let one_row = list(&scope, &[SEXP::nil(), distinct]);
        assert!(!rejects(
            [(one_row, "rows")],
            [<Vec<Option<Pair>>>::NATIVE_BORROW]
        ));
        // So does a map whose values are tuples.
        let first = list(&scope, &[v, owned]);
        let second = list(&scope, &[v, owned]);
        let map = list(&scope, &[first, second]);
        type Map = std::collections::HashMap<String, (&'static mut i32, i32)>;
        assert_duplicate(alias_error([(map, "map")], [Map::NATIVE_BORROW]), "map");
    });
}

#[test]
fn tuple_fields_aliasing_other_parameters_are_rejected() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let v = scope.protect(vec![1i32, 2].into_sexp()).get();
        let tag = scope.protect("tag".into_sexp()).get();
        let tagged = list(&scope, &[v, tag]);
        assert_pair(
            alias_error(
                [(tagged, "pair"), (v, "other")],
                [
                    <(&mut [i32], String)>::NATIVE_BORROW,
                    <&[i32]>::NATIVE_BORROW,
                ],
            ),
            "pair",
            "other",
        );
        // Shared tuple field, mutable direct parameter.
        assert_pair(
            alias_error(
                [(v, "first"), (tagged, "pair")],
                [
                    <&mut [i32]>::NATIVE_BORROW,
                    <(&[i32], String)>::NATIVE_BORROW,
                ],
            ),
            "first",
            "pair",
        );
        let scalar = scope.protect(3i32.into_sexp()).get();
        let left = list(&scope, &[scalar, tag]);
        let right = list(&scope, &[scalar, tag]);
        assert_pair(
            alias_error(
                [(left, "left"), (right, "right")],
                [
                    <(&mut i32, String)>::NATIVE_BORROW,
                    <(&i32, String)>::NATIVE_BORROW,
                ],
            ),
            "left",
            "right",
        );
    });
}

#[test]
fn tuple_preflight_preserves_owned_shared_empty_and_invalid_shape_cases() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let v = scope.protect(7i32.into_sexp()).get();
        let pair = list(&scope, &[v, v]);
        assert!(!rejects(
            [(pair, "pair")],
            [<(i32, &mut i32)>::NATIVE_BORROW]
        ));
        assert!(!rejects([(pair, "pair")], [<(&i32, &i32)>::NATIVE_BORROW]));
        // One field will fail type conversion; it does not borrow integer storage.
        assert!(!rejects(
            [(pair, "pair")],
            [<(&mut i32, &f64)>::NATIVE_BORROW]
        ));
        // Exact tuple length is checked before any field conversion.
        assert!(!rejects(
            [(pair, "triple")],
            [<(&mut i32, &i32, i32)>::NATIVE_BORROW]
        ));
        assert!(!rejects(
            [(v, "not_a_list")],
            [<(&mut i32, &i32)>::NATIVE_BORROW]
        ));
        let empty = scope.protect(Vec::<i32>::new().into_sexp()).get();
        let empties = list(&scope, &[empty, empty]);
        assert!(!rejects(
            [(empties, "pair")],
            [<(&mut [i32], &[i32])>::NATIVE_BORROW]
        ));
        // A mutable integer elsewhere in the product must not make two shared
        // double fields conflict with each other.
        let real = scope.protect(1.0f64.into_sexp()).get();
        let mixed = list(&scope, &[v, real, real]);
        assert!(!rejects(
            [(mixed, "mixed")],
            [<(&mut i32, &f64, &f64)>::NATIVE_BORROW]
        ));
    });
}

/// Exercise the guard alone. It never creates Rust references into either vector.
#[test]
fn preflight_checks_storage_shared_with_an_altrep_cache() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        // Install the same R vector as the view's materialized cache. R may
        // copy the buffer when it creates its own attribute wrappers.
        let x = scope.protect(vec![1i32, 2, 3].into_sexp()).get();
        let data1 = miniextendr_api::ExternalPtr::new(vec![1i32, 2, 3]);
        let data1 = scope.protect(data1.as_sexp()).get();
        let class = miniextendr_api::altrep::generic_altrep_class::<Vec<i32>>(|| {
            "BorrowPreflightIntegers".into()
        });
        let y = scope.protect(class.new_altrep(data1, x)).get();
        assert_ne!(x, y);
        assert!(y.is_altrep());
        assert_eq!(
            miniextendr_api::sys::DATAPTR_RO(x),
            miniextendr_api::sys::DATAPTR_RO(y)
        );
        let borrows = [<&mut [i32]>::NATIVE_BORROW, <&[i32]>::NATIVE_BORROW];
        assert_pair(
            alias_error([(x, "data"), (y, "view")], borrows),
            "data",
            "view",
        );
        let nested = list(&scope, &[x]);
        assert_pair(
            alias_error(
                [(nested, "nested"), (y, "view")],
                [<Vec<&mut [i32]>>::NATIVE_BORROW, <&[i32]>::NATIVE_BORROW],
            ),
            "nested",
            "view",
        );
        assert!(!rejects(
            [(x, "data"), (y, "view")],
            [<&[i32]>::NATIVE_BORROW; 2]
        ));
    });
}

/// `RVector` and `RObject` read R's values during the call, so a mutable
/// slice of the same storage must be refused, however the handle reaches it.
#[test]
fn lazy_handles_conflict_with_a_mutable_slice_they_can_read() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let x = scope.protect(vec![1.0_f64, 2.0].into_sexp()).get();
        let other = scope.protect(vec![3.0_f64].into_sexp()).get();
        let inner = list(&scope, &[other, x]);
        let nested = list(&scope, &[SEXP::nil(), inner]);
        let mutable = <&mut [f64]>::NATIVE_BORROW;

        assert_pair(
            alias_error(
                [(x, "lazy"), (x, "slice")],
                [RVector::<f64>::NATIVE_BORROW, mutable],
            ),
            "lazy",
            "slice",
        );
        for handle in [x, inner, nested] {
            assert_pair(
                alias_error(
                    [(x, "slice"), (handle, "lazy")],
                    [mutable, RObject::NATIVE_BORROW],
                ),
                "slice",
                "lazy",
            );
        }
        assert_pair(
            alias_error(
                [(nested, "lazy"), (x, "slice")],
                [RVector::<RObject>::NATIVE_BORROW, mutable],
            ),
            "lazy",
            "slice",
        );

        // Unrelated storage, shared slices and other lazy handles are fine.
        let fresh = scope.protect(vec![5.0_f64].into_sexp()).get();
        assert!(!rejects(
            [(nested, "lazy"), (fresh, "slice")],
            [RObject::NATIVE_BORROW, mutable]
        ));
        assert!(!rejects(
            [(x, "lazy"), (x, "slice"), (nested, "object")],
            [
                RVector::<f64>::NATIVE_BORROW,
                <&[f64]>::NATIVE_BORROW,
                RObject::NATIVE_BORROW
            ]
        ));
        let empty = scope.protect(Vec::<f64>::new().into_sexp()).get();
        assert!(!rejects(
            [(empty, "lazy"), (empty, "slice")],
            [RVector::<f64>::NATIVE_BORROW, mutable]
        ));
    });
}

/// The check must not ask a lazy argument for a contiguous pointer: with a
/// mutable slice beside it, that would expand the whole vector.
#[test]
fn checking_a_lazy_handle_leaves_compact_data_compact() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let compact = scope
            .protect(r_eval_str_global("as.double(seq_len(100000L))").unwrap())
            .get();
        let wrapper = scope
            .protect(r_eval_str_global("structure(seq_len(100000L), tag = 'a')").unwrap())
            .get();
        let children = list(&scope, &[compact, wrapper]);
        let inside = miniextendr_api::sys::R_altrep_data1(wrapper);
        let mutable = <&mut [f64]>::NATIVE_BORROW;
        let slice = scope.protect(vec![1.0_f64].into_sexp()).get();
        for lazy in [compact, wrapper, children] {
            assert!(!rejects(
                [(lazy, "lazy"), (slice, "slice")],
                [RObject::NATIVE_BORROW, mutable]
            ));
            assert!(!rejects(
                [(slice, "slice"), (lazy, "lazy")],
                [mutable, RObject::NATIVE_BORROW]
            ));
        }
        assert!(miniextendr_api::sys::REAL_OR_NULL(compact).is_null());
        assert_eq!(miniextendr_api::sys::R_altrep_data1(wrapper), inside);
        assert!(miniextendr_api::sys::INTEGER_OR_NULL(inside).is_null());
    });
}

/// Setting an attribute on a long vector wraps it, so the lazy handle and the
/// slice are different R objects over the same storage.
#[test]
fn a_wrapper_conflicts_with_the_vector_it_shares() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let pair = scope
            .protect(
                r_eval_str_global(
                    "local({ x <- as.double(1:100) + 0; list(x, structure(x, a = 1)) })",
                )
                .unwrap(),
            )
            .get();
        let (x, wrapper) = (pair.vector_elt(0), pair.vector_elt(1));
        assert!(!x.is_altrep() && wrapper.is_altrep());
        for flip in [false, true] {
            let (args, borrows) = if flip {
                (
                    [(x, "slice"), (wrapper, "lazy")],
                    [<&mut [f64]>::NATIVE_BORROW, RVector::<f64>::NATIVE_BORROW],
                )
            } else {
                (
                    [(wrapper, "lazy"), (x, "slice")],
                    [RVector::<f64>::NATIVE_BORROW, <&mut [f64]>::NATIVE_BORROW],
                )
            };
            assert_pair(alias_error(args, borrows), args[0].1, args[1].1);
        }
    });
}

/// A lazy list's children are unknown until its provider makes them, and it
/// may hand out the vector that a mutable slice lends.
#[test]
fn a_lazy_list_cannot_be_read_beside_a_mutable_slice() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let lazy = scope
            .protect(crate::rooted_lists::TransientList.into_sexp())
            .get();
        let slice = scope.protect(vec![1_i32].into_sexp()).get();
        let mutable = <&mut [i32]>::NATIVE_BORROW;
        let message = alias_error(
            [(lazy, "lazy"), (slice, "slice")],
            [RVector::<RObject>::NATIVE_BORROW, mutable],
        )
        .expect("an alias error");
        assert!(message.contains("ALTREP list"), "{message}");
        let empty = scope.protect(Vec::<i32>::new().into_sexp()).get();
        assert!(!rejects(
            [(lazy, "lazy"), (empty, "slice")],
            [RVector::<RObject>::NATIVE_BORROW, mutable]
        ));
    });
}

/// R shares list elements freely. A list that holds another one twice at
/// every level has 2^40 paths to its one leaf, and is still 41 objects.
#[test]
fn a_shared_list_is_walked_once() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let x = scope.protect(vec![1.0_f64].into_sexp()).get();
        let mut nested = list(&scope, &[x, x]);
        for _ in 0..40 {
            nested = list(&scope, &[nested, nested]);
        }
        let other = scope.protect(vec![1.0_f64].into_sexp()).get();
        let borrows = [RObject::NATIVE_BORROW, <&mut [f64]>::NATIVE_BORROW];
        assert!(!rejects([(nested, "lazy"), (other, "slice")], borrows));
        assert!(rejects([(nested, "lazy"), (x, "slice")], borrows));
    });
}

#[test]
fn a_selected_list_column_conflicts_only_with_what_it_can_read() {
    crate::r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let frame = scope.protect(
            r_eval_str_global(
                "structure(list(items = list(c(1, 2), NULL, 3)), class = 'data.frame',
                           row.names = 1:3)",
            )
            .unwrap(),
        );
        let element = frame.get().vector_elt(0).vector_elt(0);
        let other = scope.protect(r_eval_str_global("c(5, 6)").unwrap()).get();
        let rows = DataFrame::from_sexp(frame.get())
            .unwrap()
            .select_rows(&[2, 0]);
        let items = rows.as_sexp().vector_elt(0);
        assert!(items.is_altrep());
        let borrows = [<&mut [f64]>::NATIVE_BORROW, RObject::NATIVE_BORROW];
        for x in [rows.as_sexp(), items] {
            assert!(!rejects([(other, "y"), (x, "x")], borrows));
            assert!(rejects([(element, "y"), (x, "x")], borrows));
        }
        // An edit gives the selection a list of its own.
        items.set_vector_elt(0, other);
        assert!(rejects([(other, "y"), (items, "x")], borrows));
        assert!(rejects([(element, "y"), (items, "x")], borrows));
        items.set_vector_elt(1, SEXP::nil());
        assert!(!rejects([(element, "y"), (items, "x")], borrows));
    });
}
