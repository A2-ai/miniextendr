//! Integration tests for ExternalPtr.

use crate::r_test_utils;

use miniextendr_api::externalptr::{ExternalPtr, ExternalSlice, TypedExternal};
use miniextendr_api::prelude::SEXP;
use miniextendr_api::sys::Rf_install;
use std::ffi::CString;

#[test]
fn externalptr_suite() {
    r_test_utils::with_r_thread(|| {
        test_basic_access();
        test_tag_and_protected();
        test_wrap_sexp();
        test_into_raw();

        struct Reading(i32);
        let slice = ExternalPtr::new(ExternalSlice::new(vec![Reading(7)]));
        slice.borrow_mut().as_mut_slice()[0].0 += 1;
        assert_eq!(slice.borrow().as_slice()[0].0, 8);
        let sexp = slice.as_sexp();
        assert!(unsafe { ExternalPtr::<ExternalSlice<Reading>>::wrap_sexp(sexp) }.is_some());
        assert!(unsafe { ExternalPtr::<ExternalSlice<i32>>::wrap_sexp(sexp) }.is_none());
    });
}

fn test_basic_access() {
    let ext = ExternalPtr::new(10i32);
    assert_eq!(*ext.borrow(), 10);

    *ext.borrow_mut() = 42;
    assert_eq!(*ext.borrow(), 42);

    // Debug never raises: a value borrowed mutably prints as `<borrowed>`.
    let alias = unsafe { ExternalPtr::<i32>::wrap_sexp(ext.as_sexp()) }.unwrap();
    let held = ext.borrow_mut();
    assert_eq!(format!("{alias:?}"), "<borrowed>");
    drop(held);
    assert_eq!(format!("{alias:?}"), "42");
}

fn test_tag_and_protected() {
    let ext = ExternalPtr::new(5i32);

    let tag = ext.tag();
    let expected = unsafe {
        let c_str = CString::new("i32").unwrap();
        Rf_install(c_str.as_ptr())
    };
    assert!(std::ptr::eq(tag.0, expected.0));

    let protected = SEXP::scalar_integer(123);
    let ok = unsafe { ext.set_protected(protected) };
    assert!(ok);
    let stored = ext.protected();
    assert!(std::ptr::eq(stored.0, protected.0));
}

fn test_wrap_sexp() {
    let ext = ExternalPtr::new(7i32);
    let sexp: SEXP = ext.as_sexp();

    let same = unsafe { ExternalPtr::<i32>::wrap_sexp(sexp) };
    assert!(same.is_some());

    let wrong = unsafe { ExternalPtr::<f64>::wrap_sexp(sexp) };
    assert!(wrong.is_none());
}

fn test_into_raw() {
    let ext = ExternalPtr::new(99i32);
    let ptr = ExternalPtr::into_raw(ext);
    assert!(!ptr.is_null());

    unsafe {
        let boxed = Box::from_raw(ptr);
        assert_eq!(*boxed, 99);
        drop(boxed);
    }
}

#[derive(miniextendr_api::ExternalPtr)]
struct Cached;

#[derive(miniextendr_api::ExternalPtr)]
struct OtherCached;

struct Listed<T: 'static>(std::marker::PhantomData<T>);
miniextendr_api::impl_typed_external!(Listed<i32>);
miniextendr_api::impl_typed_external!(Listed<f64>);

struct HandWritten;
impl TypedExternal for HandWritten {
    const TYPE_NAME: &'static str = "HandWritten";
    const TYPE_NAME_CSTR: &'static [u8] = b"HandWritten\0";
    const TYPE_ID_CSTR: &'static [u8] = b"tests::HandWritten\0";
}

/// Every pointer of `T`, the first and those reading the kept symbols (#2333),
/// has `T`'s own type name and type ID.
fn assert_type_symbols<T: TypedExternal>(make: impl Fn() -> T) {
    let expected = unsafe { Rf_install(T::TYPE_NAME_CSTR.as_ptr().cast()) };
    let id = std::str::from_utf8(T::TYPE_ID_CSTR.strip_suffix(b"\0").unwrap()).unwrap();
    for _ in 0..2 {
        for ptr in [ExternalPtr::new(make()), unsafe {
            ExternalPtr::new_unchecked(make())
        }] {
            assert!(std::ptr::eq(ptr.tag().0, expected.0));
            assert_eq!(ptr.stored_type_name(), Some(id));
        }
    }
}

#[test]
fn type_symbols_belong_to_their_type() {
    r_test_utils::with_r_thread(|| {
        assert_type_symbols(|| Cached);
        assert_type_symbols(|| OtherCached);
        assert_type_symbols(|| Listed::<i32>(std::marker::PhantomData));
        assert_type_symbols(|| Listed::<f64>(std::marker::PhantomData));
        assert_type_symbols(|| HandWritten);

        assert!(Cached::__mx_type_symbols().is_some());
        assert!(Listed::<i32>::__mx_type_symbols().is_some());
        assert!(HandWritten::__mx_type_symbols().is_none());
    });
}
