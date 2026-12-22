//! The named list an `Altrep<HashMap<String, V>>` makes: R converts a child
//! when it first reads it.
//!
//! data1 owns the values R has not read. data2 is a plain R list with the
//! children it has: that list, not Rust, keeps them alive, so a child lives as
//! long as the vector and no child needs a root of its own.

use std::cell::RefCell;

use crate::altrep_data::AltrepExtract;
use crate::condition::{ConditionKind, RCondition};
use crate::into_r_error::{ElementFailures, IntoRError, r_length};
use crate::{Altrep, IntoR, OwnedProtect, R_xlen_t, SEXP, SexpExt, sys};

/// The values of a named list, by position. Only values that outlive the call
/// ([`IntoR::OUTLIVES_CALL`]) wait here after it.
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
    Failed(Box<RCondition>),
}

/// Make the list, with `names` as its lazy names. Values that need the
/// current call convert before it returns.
pub(super) fn named_list<V: IntoR + 'static>(names: Vec<String>, values: Vec<V>) -> SEXP {
    // The names conversion checks no length: a list this long has no R index.
    if let Err(error) = r_length(values.len()) {
        std::panic::panic_any(condition(&error));
    }
    let children = values.into_iter().map(Child::Waiting).collect();
    // SAFETY: `into_sexp` runs on R's main thread; both objects are protected.
    unsafe {
        let list = OwnedProtect::new(Altrep(LazyList(RefCell::new(children))).into_sexp());
        let names = OwnedProtect::new(Altrep(names).into_sexp());
        list.get().set_names(names.get());
        if !V::OUTLIVES_CALL {
            LazyList::<V>::convert_all(list.get());
        }
        list.get()
    }
}

/// The condition a returned value raises when it fails to convert.
fn condition(error: &IntoRError) -> RCondition {
    RCondition {
        kind: ConditionKind::ResultErr,
        ..RCondition::from_data(error)
    }
}

impl<V: IntoR + 'static> LazyList<V> {
    /// Child `i` for a read, which takes a waiting value out.
    fn take(&self, i: usize) -> Child<V> {
        let child = &mut self.0.borrow_mut()[i];
        match child {
            Child::Waiting(_) => std::mem::replace(child, Child::Taken),
            Child::InR => Child::InR,
            Child::Taken => Child::Taken,
            Child::Failed(error) => Child::Failed(error.clone()),
        }
    }

    /// Set child `i` and return what it was. As in [`take`](Self::take), no
    /// borrow is left when the value converts or drops: its code may read
    /// this list.
    fn set(&self, i: usize, child: Child<V>) -> Child<V> {
        std::mem::replace(&mut self.0.borrow_mut()[i], child)
    }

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
            let value = match Self::with_altrep_data(x, |list| list.take(index)) {
                Child::Waiting(value) => value,
                Child::InR => return Self::in_r(x).vector_elt(i),
                Child::Failed(error) => std::panic::panic_any(*error),
                Child::Taken => std::panic::panic_any(RCondition {
                    kind: ConditionKind::ResultErr,
                    message: format!(
                        "element {} of this list is not available: its conversion is still \
                         running, or an error interrupted it",
                        i + 1
                    ),
                    ..Default::default()
                }),
            };
            Self::convert(x, i, value).unwrap_or_else(|error| {
                // The error an eager list raises, with this one element.
                let mut failed = ElementFailures::default();
                failed.push_entry(index, Self::name(x, i), &error);
                let error = condition(&failed.into_error());
                let failed = Child::Failed(Box::new(error.clone()));
                Self::with_altrep_data(x, |list| list.set(index, failed));
                std::panic::panic_any(error)
            })
        }
    }

    /// Convert `value`, taken from child `i`, and give it to R.
    ///
    /// # Safety
    /// As [`read`](Self::read).
    unsafe fn convert(x: SEXP, i: R_xlen_t, value: V) -> Result<SEXP, V::Error> {
        let index = usize::try_from(i).expect("R list position");
        unsafe {
            // First: making the R list allocates, and `child` has no root yet.
            let children = Self::in_r(x);
            let child = value.try_into_sexp()?;
            children.set_vector_elt(i, child);
            Self::with_altrep_data(x, |list| list.set(index, Child::InR));
            Ok(child)
        }
    }

    /// Convert every child of a new list, or raise one error for all that fail.
    ///
    /// # Safety
    /// As [`in_r`](Self::in_r).
    unsafe fn convert_all(x: SEXP) {
        let mut failed = ElementFailures::default();
        unsafe {
            for i in 0..<Self as crate::altrep_traits::Altrep>::length(x) {
                let index = usize::try_from(i).expect("R list position");
                let Child::Waiting(value) = Self::with_altrep_data(x, |list| list.take(index))
                else {
                    unreachable!("nobody has read a new list")
                };
                if let Err(error) = Self::convert(x, i, value) {
                    failed.push_entry(index, Self::name(x, i), &error);
                }
            }
        }
        if !failed.is_empty() {
            std::panic::panic_any(condition(&failed.into_error()));
        }
    }

    /// The name R has for child `i` now.
    ///
    /// # Safety
    /// As [`read`](Self::read).
    unsafe fn name(x: SEXP, i: R_xlen_t) -> Option<String> {
        let names = x.get_names();
        (names.type_of() == crate::SEXPTYPE::STRSXP)
            .then(|| names.string_elt_str(i).map(str::to_owned))
            .flatten()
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
                list.set(index, Child::InR)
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
