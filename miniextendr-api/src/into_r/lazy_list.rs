//! The named list an `Altrep<HashMap<String, V>>` makes: R converts a child
//! when it first reads it.
//!
//! data1 owns the values R has not read. data2 is a plain R list with the
//! children it has: that list, not Rust, keeps them alive, so a child lives as
//! long as the vector and no child needs a root of its own.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

#[cfg(feature = "indexmap")]
use indexmap::IndexMap;

use crate::altrep_data::AltrepExtract;
use crate::condition::{ConditionKind, ErrParts, RCondition, into_r_err_parts, plain_err_parts};
use crate::into_r_error::{ElementFailures, r_length};
use crate::unwind_protect::return_altrep_error;
use crate::{Altrep, IntoR, IntoRAltrep, OwnedProtect, R_xlen_t, SEXP, SexpExt, sys};

/// The values of a named list, by position. They wait here after the call, so
/// their type has to promise [`IntoR::OUTLIVES_CALL`].
struct LazyList<V>(RefCell<Vec<Child<V>>>);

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
    Failed(Box<ErrParts>),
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
                r_length(self.len()).unwrap_or_else(|e| std::panic::panic_any(RCondition {
                    kind: ConditionKind::ResultErr,
                    ..RCondition::from_data(&e)
                }));
                let (names, children): (Vec<_>, Vec<_>) = self
                    .into_iter()
                    .map(|(key, value)| (key, Child::Waiting(value)))
                    .unzip();
                // SAFETY: conversion runs on R's thread. Root the list across
                // the allocation of the names vector.
                let list = Altrep(LazyList(RefCell::new(children))).into_sexp();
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
    /// The R list with the children read so far, made on the first read.
    ///
    /// # Safety
    /// `x` is a live, protected list of this class, on R's main thread.
    unsafe fn in_r(x: SEXP) -> SEXP {
        unsafe {
            crate::altrep_data::materialized_altrep_data2(x).unwrap_or_else(|| {
                let children = OwnedProtect::new(SEXP::alloc_list(
                    <Self as crate::altrep_traits::Altrep>::length(x),
                ));
                x.set_altrep_data2(children.get());
                children.get()
            })
        }
    }

    /// Child `i`, converted if this is its first read.
    ///
    /// # Safety
    /// As [`in_r`](Self::in_r); `i` is a position of the list.
    unsafe fn read(x: SEXP, i: R_xlen_t) -> SEXP {
        let index = usize::try_from(i).expect("R list position");
        unsafe {
            // Release the borrow before the conversion can re-enter the list.
            let value = match Self::with_altrep_data(x, |list| {
                let slot = &mut list.0.borrow_mut()[index];
                match slot {
                    Child::Waiting(_) => std::mem::replace(slot, Child::Taken),
                    Child::InR => Child::InR,
                    Child::Taken => Child::Taken,
                    Child::Failed(error) => Child::Failed(error.clone()),
                }
            }) {
                Child::Waiting(value) => value,
                Child::InR => return Self::in_r(x).vector_elt(i),
                Child::Failed(error) => return_altrep_error(*error),
                Child::Taken => return_altrep_error(plain_err_parts(format!(
                    "element {} of this list is not available: its conversion is still \
                         running, or an error interrupted it",
                    i + 1
                ))),
            };
            let children = Self::in_r(x);
            // A reentrant setter owns the slot, even if conversion failed or
            // the replacement is R's NULL. Only finish a still-pending read.
            let finish = |result| {
                Self::with_altrep_data(x, |list| {
                    let slot = &mut list.0.borrow_mut()[index];
                    if matches!(slot, Child::Taken) {
                        *slot = result;
                        true
                    } else {
                        false
                    }
                })
            };
            let child = OwnedProtect::new(value.try_into_sexp().unwrap_or_else(|error| {
                let mut failed = ElementFailures::default();
                let names = x.get_names();
                let key = (names.type_of() == crate::SEXPTYPE::STRSXP)
                    .then(|| names.string_elt_str(i).map(str::to_owned))
                    .flatten();
                failed.push_entry(index, key, &error);
                let error = into_r_err_parts(&failed.into_error());
                finish(Child::Failed(Box::new(error.clone())));
                return_altrep_error(error)
            }));
            if finish(Child::InR) {
                children.set_vector_elt(i, child.get());
            }
            children.vector_elt(i)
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
        let len = unsafe { Self::with_altrep_data(x, |list| list.0.borrow().len()) };
        R_xlen_t::try_from(len).expect("checked when the list was made")
    }
}

impl<V: IntoR + 'static> crate::altrep_traits::AltVec for LazyList<V> {
    const HAS_DATAPTR: bool = true;
    /// R asks for a list's pointer to read only, and refuses to write.
    fn dataptr(x: SEXP, _writable: bool) -> *mut std::ffi::c_void {
        // SAFETY: as in `elt`. data2 is a plain R list.
        unsafe {
            let x = OwnedProtect::new(x);
            for i in 0..<Self as crate::altrep_traits::Altrep>::length(x.get()) {
                Self::read(x.get(), i);
            }
            sys::DATAPTR_RO(Self::in_r(x.get())).cast_mut()
        }
    }
}

impl<V: IntoR + 'static> crate::altrep_traits::AltList for LazyList<V> {
    fn elt(x: SEXP, i: R_xlen_t) -> SEXP {
        // SAFETY: R calls this for a live vector and one of its positions. It
        // turns GC off around the call; a direct caller may not.
        unsafe { Self::read(OwnedProtect::new(x).get(), i) }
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
            Self::in_r(x.get()).set_vector_elt(i, value.get());
            drop(Self::with_altrep_data(x.get(), |list| {
                // Drop the displaced value outside the borrow: it may read this list.
                std::mem::replace(&mut list.0.borrow_mut()[index], Child::InR)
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
