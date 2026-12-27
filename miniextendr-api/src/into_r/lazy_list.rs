//! The named list an `Altrep<HashMap<String, V>>` makes: R converts a child
//! when it first reads it.
//!
//! data1 owns the values R has not read. data2 is a paged or flat R list with the
//! children it has: that list, not Rust, keeps them alive, so a child lives as
//! long as the vector and no child needs a root of its own.

use std::cell::RefCell;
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
    pending: RefCell<Pending<V>>,
}

// Rust pages retire independently of the R pages: data2 can become flat
// while a failed conversion or a reentrant read still needs one of these.
const PAGE: usize = 512;

struct Pending<V> {
    pages: Vec<Page<V>>,
    live_pages: usize,
}

struct Page<V> {
    slots: Box<[Child<V>]>,
    remaining: usize,
}

impl<V> Pending<V> {
    fn get_mut(&mut self, index: usize) -> Option<&mut Child<V>> {
        self.pages
            .get_mut(index / PAGE)?
            .slots
            .get_mut(index % PAGE)
    }

    /// Return the displaced child to drop outside the borrow: its destructor
    /// may read the same list. Only InR markers remain on a retired page.
    fn mark_in_r(&mut self, index: usize) -> Option<Child<V>> {
        let page = self.pages.get_mut(index / PAGE)?;
        let slot = page.slots.get_mut(index % PAGE)?;
        if matches!(slot, Child::InR) {
            return None;
        }
        let old = std::mem::replace(slot, Child::InR);
        page.remaining -= 1;
        if page.remaining == 0 {
            page.slots = Box::default();
            self.live_pages -= 1;
            if self.live_pages == 0 {
                self.pages = Vec::new();
            }
        }
        Some(old)
    }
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
                let mut names = Vec::with_capacity(self.len());
                let count = self.len().div_ceil(PAGE);
                let mut pages = Vec::with_capacity(count);
                let mut entries = self.into_iter();
                for _ in 0..count {
                    let remaining = entries.len().min(PAGE);
                    let mut slots = Vec::with_capacity(remaining);
                    for (key, value) in entries.by_ref().take(remaining) {
                        names.push(key);
                        slots.push(Child::Waiting(value));
                    }
                    pages.push(Page { slots: slots.into_boxed_slice(), remaining });
                }
                // SAFETY: conversion runs on R's thread. Root the list across
                // the allocation of the names vector.
                let list = Altrep(LazyList {
                    len,
                    pending: RefCell::new(Pending { live_pages: count, pages }),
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
    /// The R list and offset holding child `i`. A shorter data2 is a page
    /// directory. A full-length data2 is already flat (including small lists).
    /// Resolve after conversion: a reentrant pointer request can flatten it.
    ///
    /// # Safety
    /// `x` is a protected list of this class on R's thread, `i` in `0..len`.
    unsafe fn slot(x: SEXP, i: R_xlen_t, len: R_xlen_t) -> (SEXP, R_xlen_t) {
        unsafe {
            let page_size = R_xlen_t::try_from(PAGE).expect("page size fits R");
            let mut cache = x.altrep_data2_raw();
            if cache.is_nil() {
                let size = if len <= page_size {
                    len
                } else {
                    1 + (len - 1) / page_size
                };
                let new = OwnedProtect::new(SEXP::alloc_list(size));
                x.set_altrep_data2(new.get());
                cache = new.get();
            }
            if cache.xlength() == len {
                return (cache, i);
            }
            let page = i / page_size;
            let mut children = cache.vector_elt(page);
            if children.is_nil() {
                let size = page_size.min(len - page * page_size);
                let new = OwnedProtect::new(SEXP::alloc_list(size));
                cache.set_vector_elt(page, new.get());
                children = new.get();
            }
            (children, i % page_size)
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
                let state = match list.pending.borrow_mut().get_mut(index) {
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
                    if let Some(slot @ Child::Taken) = list.pending.borrow_mut().get_mut(index) {
                        *slot = Child::Failed(error.clone());
                    }
                });
                error
            })?);
            let (children, offset) = Self::slot(x, i, len);
            if Self::with_altrep_data(x, |list| list.pending.borrow_mut().mark_in_r(index))
                .is_some()
            {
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
                    list.pending.borrow().pages.is_empty() && cache.xlength() == list.len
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
            let page_size = R_xlen_t::try_from(PAGE).expect("page size fits R");
            let (len, page_count) =
                Self::with_altrep_data(x, |list| (list.len, list.pending.borrow().pages.len()));
            let cache = x.altrep_data2_raw();
            if cache.is_nil() || cache.xlength() != len {
                let flat = OwnedProtect::new(SEXP::alloc_list(len));
                if !cache.is_nil() {
                    for p in 0..cache.xlength() {
                        let page = cache.vector_elt(p);
                        if !page.is_nil() {
                            for j in 0..page.xlength() {
                                flat.get()
                                    .set_vector_elt(p * page_size + j, page.vector_elt(j));
                            }
                        }
                    }
                }
                // Publish before conversion. Reentrant edits and retries after
                // a failed conversion must use the same list we're filling.
                x.set_altrep_data2(flat.get());
            }
            if page_count != 0 {
                let mut failed = ElementFailures::default();
                for p in 0..page_count {
                    // Do not hold a borrow across conversion: a setter may
                    // complete this page, another page, or the whole list.
                    let slots = Self::with_altrep_data(x, |list| {
                        list.pending
                            .borrow()
                            .pages
                            .get(p)
                            .map_or(0, |page| page.slots.len())
                    });
                    let start = R_xlen_t::try_from(p).unwrap() * page_size;
                    for offset in 0..R_xlen_t::try_from(slots).unwrap() {
                        if let Err(error) = Self::read(x, start + offset) {
                            failed.push_failed(*error);
                        }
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
                list.pending.borrow_mut().mark_in_r(index)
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

#[cfg(test)]
mod tests;
