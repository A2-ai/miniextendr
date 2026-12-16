//! A fresh SEXP must survive the arena's own backing-list allocation.

#[path = "refcount/gc.rs"]
mod gc;
#[path = "common/r_test_utils.rs"]
mod r_test_utils;

use gc::check_insertion;
use miniextendr_api::SEXP;
use miniextendr_api::refcount_protect::{RefCountedArena, ThreadLocalArena};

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
