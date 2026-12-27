//! ALTREP vectors whose callbacks are closures, so that reading a length or an
//! element can change the object a conversion is in the middle of, and a
//! witness that tells whether R has collected an object.
//!
//! R turns its collector off while a string, list or `DATAPTR` callback runs
//! and leaves it on for a length or an integer element. A [`Trap`] therefore
//! belongs in one of the latter two to collect at once.
#![allow(dead_code)]

use miniextendr_api::altrep_data::{AltIntegerData, AltListData, AltStringData, AltrepLen};
use miniextendr_api::expression::r_eval_str_global;
use miniextendr_api::{IntoR, OwnedProtect, SEXP, SexpExt, sys};
use std::cell::Cell;
use std::rc::{Rc, Weak};

/// [`with_r_thread`](crate::r_test_utils::with_r_thread), then `test` again
/// with a collection at every R allocation.
pub fn with_and_without_gctorture(test: impl Fn() + Send + 'static) {
    crate::r_test_utils::with_r_thread(move || {
        test();
        // `with_r_thread` turns this off again when `test` panics.
        unsafe { r_eval_str_global("gctorture(TRUE)") }.unwrap();
        test();
        unsafe { r_eval_str_global("gctorture(FALSE)") }.unwrap();
    });
}

/// An integer vector.
#[derive(miniextendr_api::AltrepInteger)]
#[altrep(manual, class = "ScriptedIntegers")]
pub struct Integers {
    pub len: Box<dyn Fn() -> usize>,
    pub elt: Box<dyn Fn(usize) -> i32>,
}

impl AltrepLen for Integers {
    fn altrep_len(&self) -> usize {
        (self.len)()
    }
}

impl AltIntegerData for Integers {
    fn elt(&self, i: usize) -> i32 {
        (self.elt)(i)
    }
}

/// A character vector. It keeps the strings it has returned.
#[derive(miniextendr_api::AltrepString)]
#[altrep(manual, class = "ScriptedStrings")]
pub struct Strings {
    pub len: Box<dyn Fn() -> usize>,
    pub elt: Box<dyn Fn(usize) -> Option<&'static str>>,
}

impl AltrepLen for Strings {
    fn altrep_len(&self) -> usize {
        (self.len)()
    }
}

impl AltStringData for Strings {
    fn elt(&self, i: usize) -> Option<&str> {
        (self.elt)(i)
    }
}

/// A list. It does not keep the elements it has returned.
#[derive(miniextendr_api::AltrepList)]
#[altrep(manual, class = "ScriptedList")]
pub struct Elements {
    pub len: usize,
    pub elt: Box<dyn Fn(usize) -> SEXP>,
}

impl AltrepLen for Elements {
    fn altrep_len(&self) -> usize {
        self.len
    }
}

impl AltListData for Elements {
    fn elt(&self, i: usize) -> SEXP {
        (self.elt)(i)
    }
}

type Action = Box<dyn FnOnce()>;

/// An action a callback runs once, set after the objects it changes exist.
#[derive(Clone, Default)]
pub struct Trap(Rc<Cell<Option<Action>>>);

impl Trap {
    pub fn set(&self, action: impl FnOnce() + 'static) {
        self.0.set(Some(Box::new(action)));
    }

    /// Run the action and collect, the first time after [`set`](Self::set).
    pub fn spring(&self) {
        if let Some(action) = self.0.take() {
            action();
            unsafe { sys::R_gc() };
        }
    }
}

#[derive(miniextendr_api::ExternalPtr)]
struct Witness {
    _alive: Rc<()>,
}

/// The two ends of a witness: attach the first to an R object, ask the second
/// whether R still has that object.
pub fn witness() -> (Rc<()>, Weak<()>) {
    let alive = Rc::new(());
    let seen = Rc::downgrade(&alive);
    (alive, seen)
}

/// Let `alive` live as long as `x` itself does: only an attribute of `x` holds
/// it. A callback roots the Rust value of its vector, so that value can't tell.
pub fn attach(x: SEXP, alive: Rc<()>) {
    let witness = unsafe { OwnedProtect::new(Witness { _alive: alive }.into_sexp()) };
    x.set_attr(SEXP::symbol("witness"), witness.get());
}

/// Make `codes` a factor with `levels`.
pub fn make_factor(codes: SEXP, levels: SEXP) {
    codes.set_levels(levels);
    let class = unsafe { OwnedProtect::new("factor".into_sexp()) };
    codes.set_class(class.get());
}

/// A one-element character vector that springs `trap` when its length is read.
/// It is empty once R has collected it, so a reader that lost it stops there.
pub fn trapped_string(value: &'static str, trap: &Trap) -> (OwnedProtect, Weak<()>) {
    let (alive, seen) = witness();
    let (trap, own) = (trap.clone(), seen.clone());
    let strings = Strings {
        len: Box::new(move || {
            trap.spring();
            usize::from(own.strong_count() > 0)
        }),
        elt: Box::new(move |_| Some(value)),
    };
    let strings = unsafe { OwnedProtect::new(strings.into_sexp()) };
    attach(strings.get(), alive);
    (strings, seen)
}
