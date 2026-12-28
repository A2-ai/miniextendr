//! Standalone worker kernel. Only the C caller can see the rooted R matrix.
use std::{mem::MaybeUninit, panic, slice, thread};

#[repr(C)]
pub struct FillStatus {
    code: i32,
    joined: i32,
}

fn fill<F>(slots: &mut [MaybeUninit<f64>], nrow: usize, value: F) -> FillStatus
where
    F: Fn(usize, usize) -> Result<f64, ()> + Sync,
{
    let middle = slots.len().div_ceil(2);
    let (left, right) = slots.split_at_mut(middle);
    let write = |part: &mut [MaybeUninit<f64>], offset: usize| {
        for (i, slot) in part.iter_mut().enumerate() {
            let index = offset + i;
            slot.write(value(index % nrow, index / nrow)?);
        }
        Ok::<(), ()>(())
    };
    thread::scope(|scope| {
        let a = scope.spawn(|| write(left, 0));
        let b = scope.spawn(|| write(right, middle));
        let results = [a.join(), b.join()];
        let code = if results.iter().any(Result::is_err) {
            2
        } else if results.iter().any(|r| matches!(r, Ok(Err(())))) {
            1
        } else {
            0
        };
        FillStatus { code, joined: 2 }
    })
}

/// # Safety
/// For nonzero length, the caller supplies exclusive aligned storage for
/// len doubles in one live allocation and nrow is positive. The R main
/// thread retains the root and waits until this function has returned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn probe_fill_slots(
    ptr: *mut MaybeUninit<f64>,
    len: usize,
    nrow: usize,
    mode: i32,
) -> FillStatus {
    if len == 0 {
        return FillStatus { code: 0, joined: 0 };
    }
    // Catch a scope or spawn panic before the C ABI boundary. thread::scope
    // joins previously started workers even when a later spawn panics.
    panic::catch_unwind(|| {
        let slots = unsafe { slice::from_raw_parts_mut(ptr, len) };
        fill(slots, nrow, |row, col| {
            if (row, col) == (1, 0) {
                if mode == 1 {
                    return Err(());
                }
                assert_ne!(mode, 2, "intentional producer panic");
            }
            Ok(row as f64 + 100.0 * col as f64)
        })
    })
    .unwrap_or(FillStatus {
        code: 3,
        joined: -1,
    })
}
