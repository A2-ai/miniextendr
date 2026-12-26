//! The shared R trampoline borrows each callback only for the protected call.

use super::with_r_thread;
use crate::unwind_protect::{Boundary, run_r_unwind_protect};
use std::cell::Cell;

struct CountDrop<'a>(&'a Cell<usize>);

impl Drop for CountDrop<'_> {
    fn drop(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

#[test]
fn a_borrowed_move_only_result_outlives_the_callback() {
    with_r_thread(|| {
        let drops = Cell::new(0);
        let captured = CountDrop(&drops);
        let result = run_r_unwind_protect(move || captured).unwrap();
        assert_eq!(drops.get(), 0);
        drop(result);
        assert_eq!(drops.get(), 1);
    });
}

#[test]
fn an_inner_panic_drops_the_capture_and_restores_the_outer_boundary() {
    with_r_thread(|| {
        assert!(!Boundary::active());
        let drops = Cell::new(0);
        run_r_unwind_protect(|| {
            let captured = CountDrop(&drops);
            let panic = run_r_unwind_protect(move || {
                let _captured = captured;
                std::panic::resume_unwind(Box::new(42_u32));
            })
            .unwrap_err();
            assert_eq!(panic.downcast_ref::<u32>(), Some(&42));
            assert_eq!(drops.get(), 1);
            assert!(Boundary::active());
        })
        .unwrap();
        assert!(!Boundary::active());
        assert_eq!(drops.get(), 1);
    });
}
