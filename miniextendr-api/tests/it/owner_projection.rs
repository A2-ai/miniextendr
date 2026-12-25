//! The owner may be replaced; an R vector must never see that replacement.
use crate::r_test_utils;
use miniextendr_api::altrep_data::{AltIntegerData, AltStringData};
use miniextendr_api::altrep_traits::{AltInteger, AltVec};
use miniextendr_api::{ExternalPtr, IntoR, OwnedProtect, Projection, SliceView, sys};
use std::cell::Cell;
use std::rc::Rc;

struct Child(String);

#[derive(ExternalPtr)]
struct Owner {
    child: Child,
    numbers: Vec<i32>,
    visits: Cell<usize>,
    lifetime: Rc<()>,
}

fn owner() -> ExternalPtr<Owner> {
    ExternalPtr::new(Owner {
        child: Child("old".to_owned()),
        numbers: vec![1, 2, 3],
        visits: Cell::new(0),
        lifetime: Rc::new(()),
    })
}

fn counted(owner: &Owner) -> &[i32] {
    owner.visits.set(owner.visits.get() + 1);
    &owner.numbers
}

#[test]
fn one_borrow_per_region_and_no_copy_for_dead_views() {
    r_test_utils::with_r_thread(|| {
        let owner = owner();
        for _ in 0..100 {
            drop(owner.slice_view(counted));
        }
        let view = owner.slice_view(counted);
        assert_eq!(owner.borrow().visits.get(), 0);
        assert!(view.as_slice().is_none());
        let mut buf = [0; 5];
        assert_eq!(view.get_region(0, 5, &mut buf), 3);
        assert_eq!(buf, [1, 2, 3, 0, 0]);
        assert_eq!(owner.borrow().visits.get(), 1);
        let mut guard = owner.borrow_mut();
        guard.numbers.clear();
        assert_eq!(view.elt(2), 3);
        assert_eq!(guard.visits.get(), 2);
        drop(guard);
        owner.borrow_mut().numbers.push(42);
        assert_eq!(owner.borrow().visits.get(), 2);
    });
}

#[test]
fn reborrow_after_errors_and_follow_consuming_replacement() {
    r_test_utils::with_r_thread(|| unsafe {
        let owner = owner();
        let handle = owner.project(|owner| &owner.child);
        assert!(handle.with(|c| c.0.parse::<u32>()).is_err());
        assert_eq!(handle.with(|c| c.0.clone()), "old");
        let old = owner.slice_view(counted);
        let mut erased = ExternalPtr::<()>::from_sexp_unchecked(owner.as_sexp());
        let mut taken = erased.take_for_consuming::<Owner>().unwrap();
        taken.numbers.clear();
        taken.child = Child("new".into());
        erased.restore_after_consuming(taken);
        assert_eq!(handle.with(|c| c.0.clone()), "new");
        assert_eq!(old.elt(1), 2);
        let empty = owner.slice_view(counted);
        erased.downcast_mut::<Owner>().unwrap().numbers.push(8);
        assert_eq!(empty.get_region(0, 1, &mut [0]), 0);
    });
}

#[test]
fn borrowed_input_is_rooted_only_until_its_last_projection_dies() {
    r_test_utils::with_r_thread(|| unsafe {
        let owner = owner();
        let weak = Rc::downgrade(&owner.borrow().lifetime);
        let borrowed = ExternalPtr::<Owner>::from_sexp_unchecked(owner.as_sexp());
        let live = Projection::new(borrowed, |o| &o.child);
        let scores = owner.slice_view(counted);
        drop(owner);
        sys::R_gc();
        assert_eq!(scores.elt(1), 2);
        drop(scores);
        sys::R_gc();
        assert_eq!(live.with(|c| c.0.clone()), "old");
        drop(live);
        sys::R_gc();
        assert!(weak.upgrade().is_none());
    });
}

#[test]
fn the_published_pointer_and_its_duplicate_outlive_the_owner() {
    r_test_utils::with_r_thread(|| unsafe {
        type View = SliceView<Owner, i32>;
        let owner = owner();
        let weak = Rc::downgrade(&owner.borrow().lifetime);
        let x = OwnedProtect::new(owner.slice_view(counted).into_sexp());
        let y = OwnedProtect::new(sys::Rf_duplicate(x.get()));
        assert!(View::dataptr_or_null(x.get()).is_null());
        let p = sys::DATAPTR_RO(x.get()).cast::<i32>();
        assert_ne!(p, owner.borrow().numbers.as_ptr());
        owner.borrow_mut().numbers.resize(10000, 99);
        drop(owner);
        sys::R_gc();
        assert!(weak.upgrade().is_none());
        assert_eq!(*p.add(2), 3);
        let writable = View::dataptr(x.get(), true).cast::<i32>();
        assert_eq!(p, writable.cast_const());
        writable.write(42);
        assert_eq!(<View as AltInteger>::elt(x.get(), 0), 42);
        assert_eq!(<View as AltInteger>::elt(y.get(), 0), 1);
    });
}

#[derive(miniextendr_api::RFactor)]
enum Rank {
    Bronze,
    Gold,
}
#[derive(miniextendr_api::MatchArg)]
enum Choice {
    Green,
    Blue,
}
struct Score(i32);

// SAFETY: this is a conversion, not native in-place storage.
unsafe impl miniextendr_api::altrep_data::AltrepElement for Score {
    type Family = miniextendr_api::altrep_data::family::Integer;
    fn altrep_value(&self) -> i32 {
        self.0
    }
}

#[derive(ExternalPtr)]
struct Categories {
    scores: Vec<Score>,
    ranks: Vec<Rank>,
    choices: Vec<Choice>,
}

#[test]
fn elements_freeze_as_codes_and_names() {
    r_test_utils::with_r_thread(|| {
        let owner = ExternalPtr::new(Categories {
            scores: vec![Score(12)],
            ranks: vec![Rank::Gold, Rank::Bronze],
            choices: vec![Choice::Green, Choice::Blue],
        });
        let scores = owner.slice_view(|o| &o.scores);
        let ranks = owner.slice_view(|o| &o.ranks);
        let choices = owner.slice_view(|o| &o.choices);
        let first = choices.with_elt(0, |name| name.unwrap().to_owned());
        assert_eq!(ranks.elt(0), 2);
        let mut guard = owner.borrow_mut();
        guard.scores.clear();
        assert_eq!(scores.elt(0), 12);
        guard.choices.clear();
        guard.ranks.clear();
        assert_eq!(ranks.elt(1), 1);
        assert_eq!(choices.elt(0), Some(first.as_str()));
    });
}

#[test]
fn a_failed_detach_does_not_grant_the_edit_or_lose_later_subscribers() {
    r_test_utils::with_r_thread(|| {
        let owner = owner();
        let first = owner.slice_view(|o| &o.numbers);
        let retry = owner.slice_view(|o| {
            assert_ne!(o.visits.replace(1), 0, "first projection failed");
            &o.numbers
        });
        let last = owner.slice_view(|o| &o.numbers);
        let attempt = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            owner.borrow_mut().numbers.clear();
        }));
        assert!(attempt.is_err());
        assert_eq!(owner.borrow().numbers, [1, 2, 3]);
        owner.borrow_mut().numbers.clear();
        for view in [first, retry, last] {
            assert_eq!(view.elt(2), 3);
        }
    });
}

#[test]
fn summaries_borrow_once_then_defer_to_writes_without_rereading_the_owner() {
    use miniextendr_api::{
        SexpExt,
        altrep_traits::{SORTED_INCR, UNKNOWN_SORTEDNESS},
    };
    r_test_utils::with_r_thread(|| unsafe {
        type View = SliceView<Owner, i32>;
        let owner = owner();
        owner.borrow_mut().numbers = (1..=2048).collect();
        let x = OwnedProtect::new(owner.slice_view(counted).into_sexp());
        let visits = owner.borrow().visits.get();
        for (f, expected) in [
            (<View as AltInteger>::sum as fn(_, _) -> _, 2_098_176),
            (<View as AltInteger>::min, 1),
            (<View as AltInteger>::max, 2048),
        ] {
            let value = OwnedProtect::new(f(x.get(), false));
            assert_eq!(value.get().as_slice::<i32>(), [expected]);
        }
        assert_eq!(<View as AltInteger>::no_na(x.get()), 1);
        assert_eq!(<View as AltInteger>::is_sorted(x.get()), SORTED_INCR);
        assert_eq!(owner.borrow().visits.get() - visits, 5);
        assert!(View::dataptr_or_null(x.get()).is_null());

        let alias = OwnedProtect::new(sys::Rf_duplicate(x.get()));
        let ptr = View::dataptr(x.get(), true).cast::<i32>();
        let visits = owner.borrow().visits.get();
        ptr.write(i32::MIN);
        assert_eq!(<View as AltInteger>::no_na(x.get()), 0);
        assert_eq!(<View as AltInteger>::is_sorted(x.get()), UNKNOWN_SORTEDNESS);
        assert!(<View as AltInteger>::sum(x.get(), true).is_null_ptr());
        assert!(<View as AltInteger>::min(x.get(), false).is_null_ptr());
        assert!(<View as AltInteger>::max(x.get(), false).is_null_ptr());
        assert_eq!(owner.borrow().visits.get(), visits);
        assert_eq!(<View as AltInteger>::elt(x.get(), 0), i32::MIN);
        assert_eq!(<View as AltInteger>::no_na(alias.get()), 1);
        assert_eq!(<View as AltInteger>::is_sorted(alias.get()), SORTED_INCR);
    });
}
