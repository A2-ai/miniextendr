//! ALTREP lists can return fresh, uncached values from every Elt callback.
use crate::r_test_utils;

use miniextendr_api::altrep_data::{AltListData, AltrepLen};
use miniextendr_api::expression::r_eval_str_global;
use miniextendr_api::{IntoR, ProtectScope, SEXP, SexpExt, TryFromRoot};

#[derive(miniextendr_api::AltrepList)]
#[altrep(manual, class = "TransientRootedList")]
pub struct TransientList;

impl AltrepLen for TransientList {
    fn altrep_len(&self) -> usize {
        4
    }
}

impl AltListData for TransientList {
    fn elt(&self, index: usize) -> SEXP {
        unsafe {
            miniextendr_api::sys::R_gc();
        }
        let i = i32::try_from(index).unwrap();
        vec![i, i + 10].into_sexp()
    }
}

/// Return different children every time, or repeat one rooted child.
/// The alias test only runs preflight, so even a regression never creates
/// two mutable Rust references to the repeated storage.
#[derive(miniextendr_api::AltrepList)]
#[altrep(manual, class = "ChangingBorrowList")]
pub struct ChangingList {
    len: usize,
    reads: std::rc::Rc<std::cell::Cell<i32>>,
    repeat: Option<miniextendr_api::Preserved>,
}

impl AltrepLen for ChangingList {
    fn altrep_len(&self) -> usize {
        self.len
    }
}

impl AltListData for ChangingList {
    fn elt(&self, _: usize) -> SEXP {
        let n = self.reads.get() + 1;
        self.reads.set(n);
        match &self.repeat {
            Some(value) => value.as_sexp(),
            None => n.into_sexp(),
        }
    }
}

#[test]
fn shared_tuple_without_alias_check_retains_its_children() {
    use miniextendr_api::TryFromSexp;
    use miniextendr_api::from_r::borrow::{
        assert_or_select, assert_prepared, needs_check, needs_guard,
    };
    use miniextendr_api::from_r::prepared::convert;

    r_test_utils::with_r_thread(|| unsafe {
        type Pair<'a> = (i32, &'a i32);
        let scope = ProtectScope::new();
        let reads = std::rc::Rc::new(std::cell::Cell::new(0));
        let list = scope.protect(
            ChangingList {
                len: 2,
                reads: reads.clone(),
                repeat: None,
            }
            .into_sexp(),
        );
        let args = [(list.get(), "pair")];
        let declared = Pair::NATIVE_BORROW;
        assert!(!needs_check(&[declared]));
        assert!(needs_guard(&[declared]));
        assert_eq!(assert_or_select(args, [declared]), [true]);
        assert_eq!(reads.get(), 0);
        let prepared = Pair::__mx_prepare(list);
        assert_eq!(reads.get(), 2);
        assert_prepared(args, [prepared.borrow(declared)], [prepared.selected()]);
        miniextendr_api::sys::R_gc();
        let pair = convert(prepared, list.get()).unwrap();
        assert_eq!(reads.get(), 2);
        assert_eq!(pair, (1, &2));
    });
}

#[test]
#[should_panic(expected = "duplicate elements")]
fn repeated_mutable_children_are_rejected_before_materialization() {
    use miniextendr_api::TryFromSexp;
    use miniextendr_api::from_r::borrow::{assert_or_select, assert_prepared};

    r_test_utils::with_r_thread(|| unsafe {
        type Rows<'a> = Vec<Option<&'a mut i32>>;
        let scope = ProtectScope::new();
        let reads = std::rc::Rc::new(std::cell::Cell::new(0));
        let list = scope.protect(
            ChangingList {
                len: 2,
                reads: reads.clone(),
                repeat: Some(miniextendr_api::Preserved::new(7_i32)),
            }
            .into_sexp(),
        );
        let args = [(list.get(), "rows")];
        let declared = Rows::NATIVE_BORROW;
        assert_eq!(assert_or_select(args, [declared]), [true]);
        let prepared = Rows::__mx_prepare(list);
        assert_eq!(reads.get(), 2);
        assert_prepared(args, [prepared.borrow(declared)], [prepared.selected()]);
    });
}

#[test]
fn nested_rooted_list_and_mutable_list_read_each_position_once() {
    use miniextendr_api::TryFromSexp;
    use miniextendr_api::from_r::borrow::{assert_prepared, select_many};
    use miniextendr_api::from_r::prepared::{convert, convert_rooted, retain};

    r_test_utils::with_r_thread(|| unsafe {
        type Shared<'a> = Vec<Option<Vec<&'a i32>>>;
        type Mutable<'a> = Box<[&'a mut i32]>;
        let scope = ProtectScope::new();
        let reads = std::rc::Rc::new(std::cell::Cell::new(0));
        let list = scope.protect(
            ChangingList {
                len: 2,
                reads: reads.clone(),
                repeat: None,
            }
            .into_sexp(),
        );
        let outer = scope.alloc_vecsxp(1);
        outer.get().set_vector_elt(0, list.get());
        // An unmarked slot between two prepared ones must still participate
        // in the joint check, without shifting the second set of children.
        let scalar = scope.protect(42i32.into_sexp());
        let args = [
            (outer.get(), "shared"),
            (scalar.get(), "scalar"),
            (list.get(), "mutable"),
        ];
        let mut borrows = [
            <Shared as TryFromRoot>::NATIVE_BORROW,
            <&i32 as TryFromRoot>::NATIVE_BORROW,
            Mutable::NATIVE_BORROW,
        ];
        assert_eq!(select_many(args, borrows, true), Some([true, false, true]));
        assert_eq!(reads.get(), 0);
        let shared = retain::<Shared>(outer);
        let mutable = Mutable::__mx_prepare(list);
        assert_eq!(reads.get(), 4);
        let mut inputs = [None; 3];
        shared.record(&mut borrows[0], &mut inputs[0]);
        mutable.record(&mut borrows[2], &mut inputs[2]);
        assert_prepared(args, borrows, inputs);
        miniextendr_api::sys::R_gc();
        let left = convert_rooted(shared, outer).unwrap();
        let right = convert(mutable, list.get()).unwrap();
        miniextendr_api::sys::R_gc();
        assert_eq!(reads.get(), 4);
        assert_eq!(left, [Some(vec![&1, &2])]);
        assert_eq!((*right[0], *right[1]), (3, 4));
    });
}

#[test]
fn retaining_many_transient_children_uses_bounded_protect_headroom() {
    use miniextendr_api::from_r::borrow::assert_prepared;
    use miniextendr_api::from_r::prepared::{convert_rooted, retain};
    use miniextendr_api::protect_headroom::with_protect_headroom;

    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let list = scope.protect(
            ChangingList {
                len: 5_000,
                reads: Default::default(),
                repeat: None,
            }
            .into_sexp(),
        );
        with_protect_headroom(1_000, || {
            let prepared = retain::<Vec<&i32>>(list);
            assert_prepared(
                [(list.get(), "rows")],
                [<Vec<&i32> as TryFromRoot>::NATIVE_BORROW],
                [prepared.selected()],
            );
            let rows = convert_rooted(prepared, list).unwrap();
            assert_eq!(rows.len(), 5_000);
            assert_eq!(*rows[4_999], 5_000);
        });
    });
}

#[test]
fn native_list_children_survive_later_uncached_elt_calls_and_gc() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let root = scope.protect(TransientList.into_sexp());
        let values: Vec<&[i32]> = Vec::try_from_root(root).unwrap();
        miniextendr_api::sys::R_gc();
        // Reuse any freed node of this size, so a collected element shows.
        for _ in 0..10_000 {
            let _ = vec![-1_i32, -1].into_sexp();
        }
        assert_eq!(values, [&[0, 10][..], &[1, 11], &[2, 12], &[3, 13]]);
    });
}

#[cfg(feature = "either")]
#[test]
fn prepared_map_uses_the_same_transient_children_for_check_and_conversion() {
    use miniextendr_api::TryFromSexp;
    use miniextendr_api::either_impl::Either;
    use miniextendr_api::from_r::borrow::{assert_or_select, assert_prepared};
    use miniextendr_api::from_r::prepared::convert;

    r_test_utils::with_r_thread(|| unsafe {
        type Values = std::collections::BTreeMap<String, Either<i32, &'static mut [i32]>>;
        let scope = ProtectScope::new();
        let root = scope.protect(TransientList.into_sexp());
        let args = [(root.get(), "values")];
        let declared = Values::NATIVE_BORROW;
        assert_eq!(assert_or_select(args, [declared]), [true]);
        let prepared = Values::__mx_prepare(root);
        let inputs = prepared.selected().unwrap();
        assert_eq!(inputs.len(), 4);
        let expected: Vec<_> = inputs
            .iter()
            .map(|input| miniextendr_api::sys::DATAPTR_RO(input.root.get()).cast::<i32>())
            .collect();
        assert_prepared(args, [prepared.borrow(declared)], [Some(inputs)]);
        miniextendr_api::sys::R_gc();
        let values = convert(prepared, root.get()).unwrap();
        miniextendr_api::sys::R_gc();
        for (index, (input, value)) in expected.into_iter().zip(values.into_values()).enumerate() {
            let Either::Right(v) = value else {
                panic!("expected a borrowed vector")
            };
            let index = i32::try_from(index).unwrap();
            assert_eq!(v, [index, index + 10]);
            assert_eq!(v.as_ptr(), input);
        }
    });
}

#[cfg(feature = "either")]
#[test]
#[should_panic(expected = "checked against both arms")]
fn an_unprepared_fallback_cannot_borrow_fresh_unchecked_children() {
    use miniextendr_api::TryFromSexp;
    use miniextendr_api::either_impl::Either;
    use miniextendr_api::from_r::borrow::{assert_or_select, assert_prepared};

    r_test_utils::with_r_thread(|| unsafe {
        // The middle field of the left arm has no preparation. It will
        // reject the scalar, so the fallback will read the transient list.
        type Left = (Either<i32, &'static mut i32>, Vec<&'static mut i32>, SEXP);
        type Right = (i32, i32, Vec<&'static mut [i32]>);
        type Input = Either<Left, Right>;
        let scope = ProtectScope::new();
        let fields = scope.alloc_vecsxp(3);
        let x = scope.scalar_integer(7);
        let transient = scope.protect(TransientList.into_sexp());
        fields.get().set_vector_elt(0, x.get());
        fields.get().set_vector_elt(1, x.get());
        fields.get().set_vector_elt(2, transient.get());
        let args = [(fields.get(), "input")];
        let declared = Input::NATIVE_BORROW;
        assert_eq!(assert_or_select(args, [declared]), [true]);
        let prepared = Input::__mx_prepare(fields);
        assert_prepared(args, [prepared.borrow(declared)], [prepared.selected()]);
    });
}

#[test]
fn nested_optional_borrows_retain_shape_and_batch_invalid_elements() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let root = scope.protect(r_eval_str_global("list(list(7L, NULL), list(9L))").unwrap());
        let values: Vec<Vec<Option<&i32>>> = Vec::try_from_root(root).unwrap();
        miniextendr_api::sys::R_gc();
        assert_eq!(values, [vec![Some(&7), None], vec![Some(&9)]]);
        let missing: Option<Vec<&i32>> = Option::try_from_root(scope.rooted(SEXP::nil())).unwrap();
        assert!(missing.is_none());

        let invalid = scope.protect(r_eval_str_global("list(1.5, 2L, 3.5)").unwrap());
        let error = Vec::<&i32>::try_from_root(invalid).unwrap_err().to_string();
        assert!(error.contains("1, 3"), "{error}");
    });
}

#[test]
fn character_reference_vectors_preserve_na_and_empty_strings() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let root = scope.protect(vec![Some("retained"), None, Some("")].into_sexp());
        let values: Vec<&str> = Vec::try_from_root(root).unwrap();
        let optional: Vec<Option<&str>> = Vec::try_from_root(root).unwrap();
        miniextendr_api::sys::R_gc();
        assert_eq!(values, ["retained", "", ""]);
        assert_eq!(optional, [Some("retained"), None, Some("")]);
    });
}

#[test]
fn large_borrowed_lists_do_not_use_one_protect_stack_entry_per_element() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let source = scope.alloc_vecsxp(70_000);
        let scalar = scope.scalar_integer(7);
        for index in 0..70_000 {
            source
                .get()
                .set_vector_elt(isize::try_from(index).unwrap(), scalar.get());
        }
        let values: Vec<&i32> = Vec::try_from_root(source).unwrap();
        miniextendr_api::sys::R_gc();
        assert_eq!(values.len(), 70_000);
        assert!(values.iter().all(|value| **value == 7));
    });
}
