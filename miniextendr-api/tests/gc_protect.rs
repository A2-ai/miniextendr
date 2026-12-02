//! Integration tests for GC protection utilities.
//!
//! These tests require R to be initialized and test the actual PROTECT/UNPROTECT
//! behavior. For best results, run with gctorture() enabled to catch imbalances.

mod r_test_utils;

use miniextendr_api::gc_protect::{OwnedProtect, ProtectScope, Protected, tls};
use miniextendr_api::prelude::SEXP;
use miniextendr_api::sys::Rf_allocVector;
use miniextendr_api::{SEXPTYPE, SexpExt};

// region: Balance tests

#[test]
fn protect_scope_balance_basic() {
    // Test: protect N values, verify they're all unprotected on scope drop
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();

        let _a = scope.protect(SEXP::scalar_integer(1));
        let _b = scope.protect(SEXP::scalar_real(2.0));
        let _c = scope.protect(SEXP::scalar_integer(3));

        assert_eq!(scope.count(), 3);
        // scope drops here, UNPROTECT(3) called
    });
}

#[test]
fn protect_scope_balance_empty() {
    // Test: empty scope should not unprotect anything
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        assert_eq!(scope.count(), 0);
        // scope drops, UNPROTECT(0) is a no-op
    });
}

#[test]
fn protect_scope_balance_large() {
    // Test: protect many values
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();

        let values: Vec<_> = (0..100)
            .map(|i| scope.protect(SEXP::scalar_integer(i)))
            .collect();

        // The first `STACK_ROOTS` on the stack; past them, the first value's
        // entry holds a list of it and the rest.
        assert_eq!(scope.count(), ProtectScope::STACK_ROOTS);
        miniextendr_api::sys::R_gc();
        for (i, value) in (0..).zip(&values) {
            assert_eq!(value.as_slice::<i32>(), [i]);
        }
    });
}

/// The protect stack's height, read from the index of a probe entry.
unsafe fn stack_top() -> miniextendr_api::gc_protect::ProtectIndex {
    let mut idx = 0;
    unsafe {
        miniextendr_api::sys::R_ProtectWithIndex(SEXP::nil(), std::ptr::from_mut(&mut idx));
        miniextendr_api::sys::Rf_unprotect(1);
    }
    idx
}

/// A guard made after the scope's 64th value may sit on top when the 65th
/// arrives: the list takes over the first value's entry, pushes nothing, and
/// later values go into it while the guard is alive.
#[test]
fn protect_scope_spills_under_a_newer_entry() {
    r_test_utils::with_r_thread(|| unsafe {
        let top = stack_top();
        {
            let scope = ProtectScope::new();
            let mut values: Vec<SEXP> = (0..ProtectScope::STACK_ROOTS)
                .map(|i| scope.protect_raw(SEXP::scalar_integer(i)))
                .collect();
            let newer = OwnedProtect::new(SEXP::scalar_integer(-1));
            for i in ProtectScope::STACK_ROOTS..ProtectScope::STACK_ROOTS + 200 {
                values.push(scope.protect_raw(SEXP::scalar_integer(i)));
                let _garbage = Rf_allocVector(SEXPTYPE::INTSXP, 16);
            }
            assert_eq!(scope.count(), ProtectScope::STACK_ROOTS);
            miniextendr_api::sys::R_gc();
            for (i, value) in (0..).zip(&values) {
                assert_eq!(value.as_slice::<i32>(), [i], "value {i}");
            }
            assert_eq!(newer.get().as_slice::<i32>(), [-1]);
            drop(newer);
        }
        assert_eq!(stack_top(), top);
    });
}

/// A scope whose first entry is a `protect_with_index` slot spills into its
/// first value's entry, never the slot's.
#[test]
fn protect_scope_spills_past_a_slot_taken_first() {
    r_test_utils::with_r_thread(|| unsafe {
        let top = stack_top();
        {
            let scope = ProtectScope::new();
            let slot = scope.protect_with_index(SEXP::scalar_integer(-1));
            let values: Vec<SEXP> = (0..200)
                .map(|i| scope.protect_raw(SEXP::scalar_integer(i)))
                .collect();
            assert_eq!(scope.count(), ProtectScope::STACK_ROOTS + 1);
            slot.set(SEXP::scalar_integer(-2));
            miniextendr_api::sys::R_gc();
            assert_eq!(slot.get().as_slice::<i32>(), [-2]);
            for (i, value) in (0..).zip(&values) {
                assert_eq!(value.as_slice::<i32>(), [i], "value {i}");
            }
        }
        assert_eq!(stack_top(), top);
    });
}

/// A guard made before the scope and dropped after the scope's first protect
/// pops that value's entry, so the entry holds the scope's second value by the
/// 65th: the scope panics rather than let its list unroot it.
#[test]
fn protect_scope_refuses_a_spill_after_its_entries_were_popped() {
    r_test_utils::with_r_thread(|| unsafe {
        let top = stack_top();
        {
            let older = OwnedProtect::new(SEXP::scalar_integer(-1));
            let scope = ProtectScope::new();
            scope.protect_raw(SEXP::scalar_integer(0));
            drop(older);
            for i in 1..ProtectScope::STACK_ROOTS {
                scope.protect_raw(SEXP::scalar_integer(i));
            }
            let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                scope.protect_raw(SEXP::scalar_integer(ProtectScope::STACK_ROOTS))
            }));
            let message = refused.expect_err("a spill over popped entries must panic");
            let message = message
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| message.downcast_ref::<String>().map(String::as_str))
                .expect("a panic message")
                .to_owned();
            assert!(message.contains("out of LIFO order"), "{message}");
            // The scope's drop pops its 63 entries and `older`'s, which the
            // guard's own drop left behind.
        }
        assert_eq!(stack_top(), top);
    });
}
// endregion

// region: Nested scope tests

#[test]
fn nested_scopes_independent() {
    // Test: inner scope protections don't affect outer scope count
    r_test_utils::with_r_thread(|| unsafe {
        let outer = ProtectScope::new();
        let _a = outer.protect(SEXP::scalar_integer(1));

        {
            let inner = ProtectScope::new();
            let _b = inner.protect(SEXP::scalar_integer(2));
            let _c = inner.protect(SEXP::scalar_integer(3));

            assert_eq!(inner.count(), 2);
            // inner drops, UNPROTECT(2)
        }

        assert_eq!(outer.count(), 1);
        // outer drops, UNPROTECT(1)
    });
}

#[test]
fn deeply_nested_scopes() {
    r_test_utils::with_r_thread(|| unsafe {
        let s1 = ProtectScope::new();
        let _a = s1.protect(SEXP::scalar_integer(1));

        {
            let s2 = ProtectScope::new();
            let _b = s2.protect(SEXP::scalar_integer(2));

            {
                let s3 = ProtectScope::new();
                let _c = s3.protect(SEXP::scalar_integer(3));
                assert_eq!(s3.count(), 1);
            }

            assert_eq!(s2.count(), 1);
        }

        assert_eq!(s1.count(), 1);
    });
}
// endregion

// region: Reprotect slot tests

#[test]
fn reprotect_slot_count_stays_one() {
    // Test: calling set() multiple times keeps protection count at +1
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();

        let slot = scope.protect_with_index(SEXP::scalar_integer(0));
        assert_eq!(scope.count(), 1);

        // Replace many times
        for i in 1..10 {
            let _ = slot.set(SEXP::scalar_integer(i));
            assert_eq!(scope.count(), 1, "count should stay at 1 after set()");
        }

        assert!(!slot.get().is_null_ptr());
    });
}

#[test]
fn reprotect_slot_value_updates() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();

        let initial = Rf_allocVector(SEXPTYPE::REALSXP, 10);
        let slot = scope.protect_with_index(initial);

        // The slot should track the current value
        assert!(std::ptr::eq(slot.get().0, initial.0));

        let updated = Rf_allocVector(SEXPTYPE::INTSXP, 5);
        let root = slot.set(updated);

        assert!(std::ptr::eq(slot.get().0, updated.0));
        assert!(std::ptr::eq(root.0, updated.0));
    });
}
// endregion

// region: TLS convenience tests

#[test]
fn tls_with_protect_scope_basic() {
    r_test_utils::with_r_thread(|| unsafe {
        let result = tls::with_protect_scope(|| {
            assert!(tls::has_active_scope());
            assert_eq!(tls::scope_depth(), 1);

            let x = tls::protect(SEXP::scalar_integer(42));
            assert_eq!(tls::current_count(), Some(1));

            x.get()
        });

        assert!(!tls::has_active_scope());
        assert!(!result.is_null_ptr());
    });
}

#[test]
fn tls_nested_scopes() {
    r_test_utils::with_r_thread(|| unsafe {
        tls::with_protect_scope(|| {
            assert_eq!(tls::scope_depth(), 1);
            let _a = tls::protect(SEXP::scalar_integer(1));

            tls::with_protect_scope(|| {
                assert_eq!(tls::scope_depth(), 2);
                let _b = tls::protect(SEXP::scalar_integer(2));

                // Inner scope count
                assert_eq!(tls::current_count(), Some(1));
            });

            // Back to outer scope
            assert_eq!(tls::scope_depth(), 1);
            assert_eq!(tls::current_count(), Some(1));
        });

        assert_eq!(tls::scope_depth(), 0);
    });
}

#[test]
fn tls_protect_multiple_values() {
    r_test_utils::with_r_thread(|| unsafe {
        tls::with_protect_scope(|| {
            for i in 0..10 {
                let _ = tls::protect(SEXP::scalar_integer(i));
            }

            assert_eq!(tls::current_count(), Some(10));
        });
    });
}
// endregion

// region: OwnedProtect tests

#[test]
fn owned_protect_basic() {
    r_test_utils::with_r_thread(|| unsafe {
        {
            let guard = OwnedProtect::new(SEXP::scalar_integer(123));
            assert!(!guard.get().is_null_ptr());
            // guard drops, UNPROTECT(1) called
        }
    });
}

#[test]
fn owned_protect_deref() {
    r_test_utils::with_r_thread(|| unsafe {
        let guard = OwnedProtect::new(SEXP::scalar_real(std::f64::consts::PI));

        // Deref to get &SEXP
        let sexp: &miniextendr_api::SEXP = &guard;
        assert!(!sexp.is_null_ptr());
    });
}
// endregion

// region: Convenience method tests

#[test]
fn protect2_convenience() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();

        let (a, b) = scope.protect2(SEXP::scalar_integer(1), SEXP::scalar_real(2.0));

        assert!(!a.get().is_null_ptr());
        assert!(!b.get().is_null_ptr());
        assert_eq!(scope.count(), 2);
    });
}

#[test]
fn protect3_convenience() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();

        let (a, b, c) = scope.protect3(
            SEXP::scalar_integer(1),
            SEXP::scalar_real(2.0),
            SEXP::scalar_integer(3),
        );

        assert!(!a.get().is_null_ptr());
        assert!(!b.get().is_null_ptr());
        assert!(!c.get().is_null_ptr());
        assert_eq!(scope.count(), 3);
    });
}

#[test]
fn protect_raw_convenience() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();

        let sexp = scope.protect_raw(SEXP::scalar_integer(42));

        assert!(!sexp.is_null_ptr());
        assert_eq!(scope.count(), 1);
    });
}
// endregion

// region: TLS panic cleanup tests

#[test]
fn tls_cleanup_on_panic() {
    // Test: TLS scope state should be properly cleaned up after a panic
    // This is critical for preventing dangling protect stack entries
    use std::panic;

    r_test_utils::with_r_thread(|| unsafe {
        // Verify initial state: no active scope
        assert!(!tls::has_active_scope());
        assert_eq!(tls::scope_depth(), 0);

        // Catch a panic that occurs inside a TLS scope
        let result = panic::catch_unwind(panic::AssertUnwindSafe(|| {
            tls::with_protect_scope(|| {
                assert!(tls::has_active_scope());
                assert_eq!(tls::scope_depth(), 1);

                let _x = tls::protect(SEXP::scalar_integer(42));
                assert_eq!(tls::current_count(), Some(1));

                // Panic inside the scope
                panic!("intentional panic for testing");
            });
        }));

        // Verify the panic was caught
        assert!(result.is_err());

        // Critical: TLS state should be cleaned up despite the panic
        // The scope should have been properly unwound
        assert!(
            !tls::has_active_scope(),
            "TLS scope should be cleaned up after panic"
        );
        assert_eq!(
            tls::scope_depth(),
            0,
            "TLS scope depth should be 0 after panic cleanup"
        );
    });
}

#[test]
fn tls_nested_cleanup_on_panic() {
    // Test: nested TLS scopes should be properly cleaned up on panic
    use std::panic;

    r_test_utils::with_r_thread(|| unsafe {
        assert_eq!(tls::scope_depth(), 0);

        let result = panic::catch_unwind(panic::AssertUnwindSafe(|| {
            tls::with_protect_scope(|| {
                assert_eq!(tls::scope_depth(), 1);
                let _a = tls::protect(SEXP::scalar_integer(1));

                tls::with_protect_scope(|| {
                    assert_eq!(tls::scope_depth(), 2);
                    let _b = tls::protect(SEXP::scalar_integer(2));

                    // Panic in innermost scope
                    panic!("nested panic test");
                });
            });
        }));

        assert!(result.is_err());

        // Both nested scopes should be cleaned up
        assert!(!tls::has_active_scope());
        assert_eq!(tls::scope_depth(), 0);
    });
}
// endregion

// region: ReprotectSlot invalidation tests

#[test]
fn reprotect_slot_old_value_unprotected() {
    // Test: after set(), the OLD value should no longer be protected by this slot
    // The new value takes its place in the protection slot
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();

        // Allocate two distinct vectors
        let vec_a = Rf_allocVector(SEXPTYPE::REALSXP, 10);
        let vec_b = Rf_allocVector(SEXPTYPE::INTSXP, 5);

        // Protect vec_a in a reprotect slot
        let slot = scope.protect_with_index(vec_a);
        assert!(std::ptr::eq(slot.get().0, vec_a.0));

        // Replace with vec_b
        slot.set(vec_b);

        // Now vec_b is protected, vec_a is NOT protected by this slot anymore
        assert!(std::ptr::eq(slot.get().0, vec_b.0));
        assert!(!std::ptr::eq(slot.get().0, vec_a.0));

        // The protection count is still 1 (only vec_b is protected)
        assert_eq!(scope.count(), 1);

        // Note: vec_a is now unprotected and eligible for GC
        // (unless protected elsewhere). In a real scenario with gctorture(),
        // accessing vec_a after this point could cause issues if it was collected.
    });
}

#[test]
fn reprotect_slot_multiple_replacements() {
    // Test: multiple set() calls, verifying each replacement invalidates the previous
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();

        let values: Vec<_> = (0..5)
            .map(|i| Rf_allocVector(SEXPTYPE::INTSXP, i + 1))
            .collect();

        let slot = scope.protect_with_index(values[0]);

        for (i, &val) in values.iter().enumerate().skip(1) {
            // Before set: slot points to previous value
            let prev = slot.get();
            assert!(std::ptr::eq(prev.0, values[i - 1].0));

            // After set: slot points to new value
            slot.set(val);
            assert!(std::ptr::eq(slot.get().0, val.0));

            // Count stays at 1 throughout
            assert_eq!(scope.count(), 1);
        }

        // Final value should be the last one
        assert!(std::ptr::eq(slot.get().0, values[4].0));
    });
}
// endregion

// region: Protected tests

#[test]
fn protected_new_drops_unprotect() {
    // Test: Protected::new pushes one protect entry that drops cleanly
    // when the Protected goes out of scope. Net change after drop is zero.
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let outer = scope.protect(SEXP::scalar_integer(1));
        let depth_before = scope.count();
        {
            let p = Protected::<'static, SEXP>::new(outer.get(), outer.get());
            // While `p` is alive, an additional protect entry exists.
            // The drop at the end of this block UNPROTECTs(1).
            let _ = p.get();
        }
        // Net change after p drops is zero.
        assert_eq!(scope.count(), depth_before);
    });
}

#[test]
fn protected_from_trusted_no_stack_change() {
    // Test: Protected::from_trusted does NOT push a protect entry.
    // The scope's count should be unchanged across construction and drop.
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let outer = scope.protect(SEXP::scalar_integer(7));
        let depth_before = scope.count();
        {
            let p = Protected::<'static, SEXP>::from_trusted(outer.get(), outer.get());
            let _ = p.get();
        }
        assert_eq!(scope.count(), depth_before);
    });
}
// endregion

// region: ReprotectSlot mutation tests (set_with / take / replace / clear / is_nil)
//
// These exercise the slot-mutation API beyond plain set()/get(). Note: every
// mutation below (set_with, take, replace, clear) leaves the *previous* slot
// value unprotected and eligible for GC — pointer-identity asserts here only
// confirm the bookkeeping, so gctorture (see file header) is the real stress.

#[test]
fn reprotect_slot_set_with_allocates_and_reprotects() {
    // set_with: returns the closure's freshly allocated value, the slot tracks
    // it afterward, the protect depth stays at 1, and it differs from the prior
    // value the slot held.
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();

        let initial = Rf_allocVector(SEXPTYPE::REALSXP, 10);
        let slot = scope.protect_with_index(initial);
        assert_eq!(scope.count(), 1);

        let mut produced = SEXP::nil();
        let returned = slot.set_with(|| {
            produced = Rf_allocVector(SEXPTYPE::INTSXP, 5);
            produced
        });

        // Returned value is exactly what the closure produced.
        assert!(std::ptr::eq(returned.0, produced.0));
        // The slot now tracks that value.
        assert!(std::ptr::eq(slot.get().0, produced.0));
        // It differs from the prior value.
        assert!(!std::ptr::eq(slot.get().0, initial.0));
        // The temporary protection was balanced; depth stays at 1.
        assert_eq!(scope.count(), 1);
    });
}

#[test]
fn reprotect_slot_take_returns_old_and_clears() {
    // take: returns the OLD value; afterward the slot holds R_NilValue and the
    // protect depth is unchanged (the slot is still allocated, holding nil).
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();

        let initial = Rf_allocVector(SEXPTYPE::INTSXP, 7);
        let slot = scope.protect_with_index(initial);
        assert_eq!(scope.count(), 1);

        let old = slot.take();

        // Returned value is the old one.
        assert!(std::ptr::eq(old.0, initial.0));
        // Slot now holds nil.
        assert!(slot.is_nil());
        assert!(std::ptr::eq(slot.get().0, SEXP::nil().0));
        // Slot is still allocated; depth unchanged.
        assert_eq!(scope.count(), 1);
    });
}

#[test]
fn reprotect_slot_replace_returns_old_protects_new() {
    // replace: returns the OLD value; the slot tracks the NEW value afterward;
    // the protect depth is unchanged.
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();

        let initial = Rf_allocVector(SEXPTYPE::REALSXP, 3);
        let slot = scope.protect_with_index(initial);
        assert_eq!(scope.count(), 1);

        let replacement = Rf_allocVector(SEXPTYPE::INTSXP, 4);
        let old = slot.replace(replacement);

        // Returned value is the old one.
        assert!(std::ptr::eq(old.0, initial.0));
        // Slot now tracks the new value.
        assert!(std::ptr::eq(slot.get().0, replacement.0));
        assert!(!std::ptr::eq(slot.get().0, initial.0));
        // Depth unchanged.
        assert_eq!(scope.count(), 1);
    });
}

#[test]
fn reprotect_slot_clear_sets_nil() {
    // clear: afterward the slot holds R_NilValue; the protect depth is unchanged.
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();

        let initial = Rf_allocVector(SEXPTYPE::INTSXP, 2);
        let slot = scope.protect_with_index(initial);
        assert_eq!(scope.count(), 1);

        slot.clear();

        assert!(slot.is_nil());
        assert!(std::ptr::eq(slot.get().0, SEXP::nil().0));
        // Slot is still allocated; depth unchanged.
        assert_eq!(scope.count(), 1);
    });
}

#[test]
fn reprotect_slot_is_nil_tracks_state() {
    // is_nil: false while the slot holds a real value, true after clear() and
    // after take().
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();

        let initial = Rf_allocVector(SEXPTYPE::REALSXP, 6);
        let slot = scope.protect_with_index(initial);

        // Holding a real value: not nil.
        assert!(!slot.is_nil());

        // After clear(): nil.
        slot.clear();
        assert!(slot.is_nil());

        // Put a real value back, then take() should also leave it nil.
        let again = Rf_allocVector(SEXPTYPE::INTSXP, 1);
        slot.set(again);
        assert!(!slot.is_nil());

        let _old = slot.take();
        assert!(slot.is_nil());

        // Depth unchanged throughout (single slot).
        assert_eq!(scope.count(), 1);
    });
}
// endregion
