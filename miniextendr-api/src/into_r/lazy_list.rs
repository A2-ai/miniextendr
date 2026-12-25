//! The named list an `Altrep<HashMap<String, V>>` makes: R converts a child
//! when it first reads it.
//!
//! data1 owns the values R has not read. data2 is a paged or flat R list with the
//! children it has: that list, not Rust, keeps them alive, so a child lives as
//! long as the vector and no child needs a root of its own.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};

#[cfg(feature = "indexmap")]
use indexmap::IndexMap;

use crate::altrep_data::AltrepExtract;
use crate::condition::{ConditionKind, RCondition, into_r_err_parts, plain_err_parts};
use crate::into_r_error::{ElementFailures, FailedElement, r_length};
use crate::unwind_protect::return_altrep_error;
use crate::{Altrep, IntoR, IntoRAltrep, OwnedProtect, R_xlen_t, SEXP, SexpExt, sys};

/// The values of a named list, by position. They wait here after the call, so
/// their type has to promise [`IntoR::OUTLIVES_CALL`].
struct LazyList<V> {
    len: R_xlen_t,
    remaining: Cell<usize>,
    // Once every child lives in R, the pages or flat list suffice.
    children: RefCell<Vec<Child<V>>>,
}

enum Child<V> {
    /// Not converted: R has not read it.
    Waiting(V),
    /// The value is in data2. R's `NULL` is a value too, so an empty slot
    /// there says nothing.
    InR,
    /// The conversion is running, or an R error or a panic ended it. The value
    /// is gone either way.
    Taken,
    /// The conversion failed. Every read raises the same condition.
    Failed(Box<FailedElement>),
}

// Keep each key beside its value until it reaches its final position. A hash
// map has no stable traversal order across maps, and no second walk is needed.
macro_rules! impl_map_into_r_altrep {
    ($map:ident $(, $hasher:ident)?) => {
        impl<V: IntoR + 'static $(, $hasher)?> IntoRAltrep for $map<String, V $(, $hasher)?> {
            fn into_sexp_altrep(self) -> SEXP {
                const {
                    assert!(
                        V::OUTLIVES_CALL,
                        "`Altrep` of a map converts a value when R first reads it, after the call \
                         returned, and this value type does not say that it can wait. Return the \
                         map without `Altrep`. If the type owns its data, you can instead add \
                         `const OUTLIVES_CALL: bool = true;` to its `IntoR` impl"
                    )
                };
                let len = r_length(self.len()).unwrap_or_else(|e| std::panic::panic_any(RCondition {
                    kind: ConditionKind::ResultErr,
                    ..RCondition::from_data(&e)
                }));
                let (names, children): (Vec<_>, Vec<_>) = self
                    .into_iter()
                    .map(|(key, value)| (key, Child::Waiting(value)))
                    .unzip();
                // SAFETY: conversion runs on R's thread. Root the list across
                // the allocation of the names vector.
                let list = Altrep(LazyList {
                    len,
                    remaining: Cell::new(children.len()),
                    children: RefCell::new(children),
                }).into_sexp();
                let list = unsafe { OwnedProtect::new(list) };
                let names = unsafe { OwnedProtect::new(Altrep(names).into_sexp()) };
                list.get().set_names(names.get());
                list.get()
            }
        }
    };
}
impl_map_into_r_altrep!(HashMap, S);
impl_map_into_r_altrep!(BTreeMap);
#[cfg(feature = "indexmap")]
impl_map_into_r_altrep!(IndexMap, S);

impl<V: IntoR + 'static> LazyList<V> {
    const PAGE: R_xlen_t = 512;

    /// Mark a conversion or edit exactly once. Give the displaced value to
    /// the caller to drop outside the borrow: its destructor may read `x`.
    fn mark_in_r(&self, index: usize) -> Option<Child<V>> {
        let mut children = self.children.borrow_mut();
        let slot = children.get_mut(index)?;
        if matches!(slot, Child::InR) {
            return None;
        }
        let old = std::mem::replace(slot, Child::InR);
        let remaining = self.remaining.get() - 1;
        self.remaining.set(remaining);
        if remaining == 0 {
            *children = Vec::new();
        }
        Some(old)
    }

    /// The R list and offset holding child `i`. A shorter data2 is a page
    /// directory. A full-length data2 is already flat (including small lists).
    /// Resolve after conversion: a reentrant pointer request can flatten it.
    ///
    /// # Safety
    /// `x` is a protected list of this class on R's thread, `i` in `0..len`.
    unsafe fn slot(x: SEXP, i: R_xlen_t, len: R_xlen_t) -> (SEXP, R_xlen_t) {
        unsafe {
            let mut cache = x.altrep_data2_raw();
            if cache.is_nil() {
                let size = if len <= Self::PAGE {
                    len
                } else {
                    1 + (len - 1) / Self::PAGE
                };
                let new = OwnedProtect::new(SEXP::alloc_list(size));
                x.set_altrep_data2(new.get());
                cache = new.get();
            }
            if cache.xlength() == len {
                return (cache, i);
            }
            let page = i / Self::PAGE;
            let mut children = cache.vector_elt(page);
            if children.is_nil() {
                let size = Self::PAGE.min(len - page * Self::PAGE);
                let new = OwnedProtect::new(SEXP::alloc_list(size));
                cache.set_vector_elt(page, new.get());
                children = new.get();
            }
            (children, i % Self::PAGE)
        }
    }

    /// Child `i`, converted if this is its first read.
    ///
    /// # Safety
    /// `x` is a protected list of this class on R's thread, `i` in bounds.
    unsafe fn read(x: SEXP, i: R_xlen_t) -> Result<SEXP, Box<FailedElement>> {
        let index = usize::try_from(i).expect("R list position");
        unsafe {
            // Release the borrow before the conversion can re-enter the list.
            let (state, len) = Self::with_altrep_data(x, |list| {
                let state = match list.children.borrow_mut().get_mut(index) {
                    Some(slot @ Child::Waiting(_)) => std::mem::replace(slot, Child::Taken),
                    Some(Child::InR) | None => Child::InR,
                    Some(Child::Taken) => Child::Taken,
                    Some(Child::Failed(error)) => Child::Failed(error.clone()),
                };
                (state, list.len)
            });
            let value = match state {
                Child::Waiting(value) => value,
                Child::InR => {
                    let (children, offset) = Self::slot(x, i, len);
                    return Ok(children.vector_elt(offset));
                }
                Child::Failed(error) => return Err(error),
                Child::Taken => return_altrep_error(plain_err_parts(format!(
                    "element {} of this list is not available: its conversion is still \
                         running, or an error interrupted it",
                    i + 1
                ))),
            };
            let child = OwnedProtect::new(value.try_into_sexp().map_err(|error| {
                let names = x.get_names();
                let key = (names.type_of() == crate::SEXPTYPE::STRSXP)
                    .then(|| names.string_elt_str(i).map(str::to_owned))
                    .flatten();
                let error = Box::new(FailedElement::new(index, key, &error));
                // A reentrant setter may already own the slot, even the last one.
                Self::with_altrep_data(x, |list| {
                    if let Some(slot @ Child::Taken) = list.children.borrow_mut().get_mut(index) {
                        *slot = Child::Failed(error.clone());
                    }
                });
                error
            })?);
            let (children, offset) = Self::slot(x, i, len);
            if Self::with_altrep_data(x, |list| list.mark_in_r(index)).is_some() {
                children.set_vector_elt(offset, child.get());
            }
            Ok(children.vector_elt(offset))
        }
    }
}

impl<V: 'static> crate::TypedExternal for LazyList<V> {
    const TYPE_NAME: &'static str = "LazyList";
    const TYPE_NAME_CSTR: &'static [u8] = b"LazyList\0";
    const TYPE_ID_CSTR: &'static [u8] = b"miniextendr_api::LazyList\0";
}

impl<V: IntoR + 'static> crate::altrep_traits::Altrep for LazyList<V> {
    fn length(x: SEXP) -> R_xlen_t {
        // SAFETY: R calls this for a live vector of this class.
        unsafe { Self::with_altrep_data(x, |list| list.len) }
    }
}

impl<V: IntoR + 'static> crate::altrep_traits::AltVec for LazyList<V> {
    const HAS_DATAPTR_OR_NULL: bool = true;
    fn dataptr_or_null(x: SEXP) -> *const std::ffi::c_void {
        // SAFETY: R asks about a live list of this class. Never convert, flatten
        // pages or expose an incomplete buffer after a failed pointer request.
        unsafe {
            let cache = x.altrep_data2_raw();
            if !cache.is_nil()
                && Self::with_altrep_data(x, |list| {
                    list.remaining.get() == 0 && cache.xlength() == list.len
                })
            {
                sys::DATAPTR_OR_NULL(cache)
            } else {
                std::ptr::null()
            }
        }
    }

    const HAS_DATAPTR: bool = true;
    /// R asks for a list's pointer to read only, and refuses to write.
    fn dataptr(x: SEXP, _writable: bool) -> *mut std::ffi::c_void {
        // SAFETY: as in `elt`. Root the flat list before changing data2.
        unsafe {
            let x = OwnedProtect::new(x);
            let x = x.get();
            let (len, remaining) =
                Self::with_altrep_data(x, |list| (list.len, list.remaining.get()));
            let cache = x.altrep_data2_raw();
            if cache.is_nil() || cache.xlength() != len {
                let flat = OwnedProtect::new(SEXP::alloc_list(len));
                if !cache.is_nil() {
                    for p in 0..cache.xlength() {
                        let page = cache.vector_elt(p);
                        if !page.is_nil() {
                            for j in 0..page.xlength() {
                                flat.get()
                                    .set_vector_elt(p * Self::PAGE + j, page.vector_elt(j));
                            }
                        }
                    }
                }
                // Publish before conversion. Reentrant edits and retries after
                // a failed conversion must use the same list we're filling.
                x.set_altrep_data2(flat.get());
            }
            if remaining != 0 {
                let mut failed = ElementFailures::default();
                for i in 0..len {
                    if let Err(error) = Self::read(x, i) {
                        failed.push_failed(*error);
                    }
                }
                if !failed.is_empty() {
                    return_altrep_error(into_r_err_parts(&failed.into_error()));
                }
            }
            sys::DATAPTR_RO(x.altrep_data2_raw()).cast_mut()
        }
    }
}

impl<V: IntoR + 'static> crate::altrep_traits::AltList for LazyList<V> {
    fn elt(x: SEXP, i: R_xlen_t) -> SEXP {
        // SAFETY: R calls this for a live vector and one of its positions. It
        // turns GC off around the call; a direct caller may not.
        unsafe { Self::read(OwnedProtect::new(x).get(), i) }.unwrap_or_else(|error| {
            let mut failed = ElementFailures::default();
            failed.push_failed(*error);
            return_altrep_error(into_r_err_parts(&failed.into_error()))
        })
    }

    const HAS_SET_ELT: bool = true;
    /// Set one child. The others wait on, and a value that waited here drops
    /// without converting.
    fn set_elt(x: SEXP, i: R_xlen_t, value: SEXP) {
        let index = usize::try_from(i).expect("R list position");
        // SAFETY: as in `elt`.
        unsafe {
            let x = OwnedProtect::new(x);
            let value = OwnedProtect::new(value);
            let len = <Self as crate::altrep_traits::Altrep>::length(x.get());
            let (children, offset) = Self::slot(x.get(), i, len);
            children.set_vector_elt(offset, value.get());
            drop(Self::with_altrep_data(x.get(), |list| {
                list.mark_in_r(index)
            }));
        }
    }
}

crate::impl_inferbase_list!({V} LazyList<V> {V: IntoR + 'static});

impl<V: IntoR + 'static> crate::altrep::RegisterAltrep for LazyList<V> {
    fn get_or_init_class() -> sys::altrep::R_altrep_class_t {
        crate::altrep::generic_altrep_class::<Self>(|| std::any::type_name::<Self>().to_owned())
    }
}
