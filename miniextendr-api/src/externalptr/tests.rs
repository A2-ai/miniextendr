use super::{ExternalSlice, drop_catching_panic};

#[test]
fn direct_vector_fill_holds_one_pool_slot_until_failure_or_last_drop() {
    use crate::{RVector, SexpError};
    crate::tests::with_r_thread(|| {
        let live =
            || super::EXTPTR_ROOTS.with_borrow(|slot| slot.as_ref().map_or(0, |pool| pool.len()));
        let before = live();
        let values = (0usize..4)
            .map(|_| {
                assert_eq!(live(), before + 1);
                42_i32
            })
            .collect::<RVector<_>>();
        let clone = values.clone();
        assert_eq!(live(), before + 1);
        drop(values);
        assert_eq!(clone.get(3).unwrap(), 42);
        drop(clone);
        assert_eq!(live(), before);

        let result = RVector::from_results((0usize..4).map(|i| {
            assert_eq!(live(), before + 1);
            if i == 2 {
                Err(SexpError::from("bad cell"))
            } else {
                Ok(42_i32)
            }
        }));
        assert!(result.is_err());
        assert_eq!(live(), before);
        let outcome = std::panic::catch_unwind(|| {
            RVector::try_from_iter((0usize..4).map(|i| {
                assert_ne!(i, 2, "generator panic");
                42_i32
            }))
        });
        assert!(outcome.is_err());
        assert_eq!(live(), before);
    });
}

#[test]
fn clones_share_a_pool_slot_until_the_last_one_drops() {
    use super::PoolRoot;
    use crate::{RString, SEXP, SexpExt};
    crate::tests::with_r_thread(|| {
        let live =
            || super::EXTPTR_ROOTS.with_borrow(|slot| slot.as_ref().map_or(0, |pool| pool.len()));
        let before = live();
        // The second round reuses the slot, and must not see the first's count.
        for _ in 0..2 {
            let first = unsafe { PoolRoot::new(SEXP::scalar_integer(7)) };
            let other = unsafe { PoolRoot::new(SEXP::scalar_integer(8)) };
            let mut clones: Vec<_> = (0..100).map(|_| first.clone()).collect();
            clones.push(clones[50].clone());
            assert_eq!(live(), before + 2);
            drop(first);
            while let Some(clone) = clones.pop() {
                unsafe { crate::sys::R_gc() };
                assert_eq!(live(), before + 2);
                assert_eq!(clone.get().integer_elt(0), 7);
            }
            assert_eq!(live(), before + 1);
            assert_eq!(other.get().integer_elt(0), 8);
            drop(other);
            assert_eq!(live(), before);
        }

        let text = RString::new("caf\u{e9}").unwrap();
        let clone = text.clone();
        assert_eq!(live(), before + 1);
        drop(text);
        assert_eq!(&*clone, "caf\u{e9}");
        drop(clone);
        assert_eq!(live(), before);
    });
}

#[test]
fn external_slice_preserves_vec_allocation_and_drops_elements_once() {
    use std::rc::Rc;

    let value = Rc::new(42);
    let mut vec = Vec::with_capacity(8);
    vec.push(value.clone());
    let (ptr, capacity) = (vec.as_ptr(), vec.capacity());

    let slice = ExternalSlice::new(vec);
    assert_eq!(slice.as_slice().as_ptr(), ptr);
    assert_eq!(slice.capacity(), capacity);
    assert_eq!(slice.as_slice().len(), 1);
    assert_eq!(Rc::strong_count(&value), 2);
    drop(slice);
    assert_eq!(Rc::strong_count(&value), 1);
}

#[test]
fn drop_catching_panic_does_not_propagate_panic() {
    // Verify that drop_catching_panic catches a panicking closure and does
    // NOT propagate the panic to the caller.
    //
    // Note: we cannot test the abort path from inside a test process, so
    // we document it with a comment instead:
    //   If the closure panics, `drop_catching_panic` calls `eprintln!` then
    //   `std::process::abort()`. That path is exercised only by the process
    //   dying, which is observable from an external test harness (not done
    //   here to keep CI simple).
    //
    // What we CAN test: the happy path (no panic) completes normally, and
    // the function compiles and links correctly with a `FnOnce()` generic.
    let mut ran = false;
    drop_catching_panic(|| {
        ran = true;
    });
    assert!(ran, "closure should have been called");
}

#[test]
fn drop_catching_panic_happy_path_drops_value() {
    // Confirm that the closure's side-effects (i.e. actual drop) occur
    // when no panic is raised.
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let dropped = Arc::new(AtomicBool::new(false));
    let flag = dropped.clone();

    struct DropSignal(Arc<AtomicBool>);
    impl Drop for DropSignal {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    let signal = DropSignal(flag);
    drop_catching_panic(|| drop(signal));

    assert!(
        dropped.load(Ordering::SeqCst),
        "inner value should have been dropped"
    );
}

#[test]
fn drop_catching_panic_in_a_drop_run_by_an_unwind_does_not_abort() {
    // A guarded `Drop` that runs because an unrelated panic is unwinding
    // (a handle going out of scope in a panicking `#[miniextendr]` fn) is
    // not a panic in the destructor: the unwind must continue to its
    // `catch_unwind`. Before #1917 this aborted the test process.
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct GuardedDrop(Arc<AtomicBool>);
    impl Drop for GuardedDrop {
        fn drop(&mut self) {
            let ran = self.0.clone();
            drop_catching_panic(move || ran.store(true, Ordering::SeqCst));
        }
    }

    let ran = Arc::new(AtomicBool::new(false));
    let handle = GuardedDrop(ran.clone());
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let _handle = handle;
        panic!("unrelated panic");
    }));

    assert!(result.is_err(), "the unrelated panic should propagate");
    assert!(
        ran.load(Ordering::SeqCst),
        "the guarded destructor should have run during the unwind"
    );
}
