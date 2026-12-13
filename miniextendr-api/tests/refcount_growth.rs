//! A fresh SEXP must survive the arena's own backing-list allocation.

mod r_test_utils;

use miniextendr_api::expression::r_eval_str_global;
use miniextendr_api::refcount_protect::{RefCountedArena, ThreadLocalArena};
use miniextendr_api::{IntoR, Preserved, Rboolean, SEXP, sys};

/// A weak reference lets us observe collection without reading freed memory.
fn check_insertion(protect: impl FnOnce(SEXP) -> SEXP, release: impl FnOnce(SEXP)) {
    unsafe {
        let env = Preserved::new(r_eval_str_global("new.env()").unwrap());
        let watch = Preserved::new(sys::R_MakeWeakRef(
            *env,
            SEXP::nil(),
            SEXP::nil(),
            Rboolean::FALSE,
        ));

        // Release the only root immediately before calling protect. Every
        // allocation, including the backing-list allocation, collects.
        r_eval_str_global("gctorture(TRUE)").unwrap();
        let value = protect(env.into_sexp());
        r_eval_str_global("gctorture(FALSE)").unwrap();
        r_eval_str_global("invisible(gc())").unwrap();
        assert_eq!(sys::R_WeakRefKey(*watch), value);

        release(value);
        r_eval_str_global("invisible(gc())").unwrap();
        assert!(sys::R_WeakRefKey(*watch).is_nil());
    }
}

#[test]
fn growth_keeps_the_incoming_value_alive() {
    r_test_utils::with_r_thread(|| unsafe {
        let arena = RefCountedArena::with_capacity(1);
        arena.protect(SEXP::scalar_integer(1));
        check_insertion(|x| arena.protect(x), |x| arena.unprotect(x));
        assert!(arena.capacity() > 1);
    });
}

#[test]
fn lazy_initialization_keeps_the_incoming_value_alive() {
    r_test_utils::with_r_thread(|| unsafe {
        assert_eq!(ThreadLocalArena::capacity(), 0);
        check_insertion(
            |x| ThreadLocalArena::protect(x),
            |x| ThreadLocalArena::unprotect(x),
        );
        assert!(ThreadLocalArena::is_empty());
    });
}
