//! A computed vector's buffer is filled through `Get_region`, one dispatch for
//! a run of elements, and through `Elt` only where no region is given.
use crate::r_test_utils;

use miniextendr_api::altrep_data::{AltIntegerData, AltrepDataptr, AltrepLen};
use miniextendr_api::gc_protect::OwnedProtect;
use miniextendr_api::{IntoR, SexpExt};
use std::cell::Cell;

thread_local! {
    static REGIONS: Cell<usize> = const { Cell::new(0) };
    static ELEMENTS: Cell<usize> = const { Cell::new(0) };
}

/// `0, 10, 20, ...`, whose regions hold at most `run` elements.
#[derive(miniextendr_api::AltrepInteger)]
#[altrep(manual, dataptr, class = "RegionFillTens")]
struct Tens {
    len: usize,
    run: usize,
}

impl AltrepLen for Tens {
    fn altrep_len(&self) -> usize {
        self.len
    }
}

impl AltIntegerData for Tens {
    fn elt(&self, i: usize) -> i32 {
        ELEMENTS.set(ELEMENTS.get() + 1);
        i32::try_from(i).unwrap() * 10
    }

    fn get_region(&self, start: usize, len: usize, buf: &mut [i32]) -> usize {
        REGIONS.set(REGIONS.get() + 1);
        let n = len.min(self.run).min(self.len - start);
        for (k, slot) in buf[..n].iter_mut().enumerate() {
            *slot = i32::try_from(start + k).unwrap() * 10;
        }
        n
    }
}

// No contiguous storage, so `Dataptr` materializes.
impl AltrepDataptr<i32> for Tens {
    fn dataptr(&mut self, _writable: bool) -> Option<*mut i32> {
        None
    }
}

/// Materialize a vector of `len` with regions of `run`, and return the numbers
/// of region and element reads.
fn reads(len: usize, run: usize) -> (usize, usize) {
    REGIONS.set(0);
    ELEMENTS.set(0);
    let x = unsafe { OwnedProtect::new(Tens { len, run }.into_sexp()) };
    let values: &[i32] = unsafe { x.get().as_slice() };
    let expected: Vec<i32> = (0..i32::try_from(len).unwrap()).map(|i| i * 10).collect();
    assert_eq!(values, expected);
    (REGIONS.get(), ELEMENTS.get())
}

#[test]
fn a_buffer_is_filled_by_region() {
    r_test_utils::with_r_thread(|| {
        assert_eq!(reads(1_000, usize::MAX), (1, 0));
        // A short region is followed by the next one.
        assert_eq!(reads(1_000, 300), (4, 0));
        // No region: one element at a time.
        assert_eq!(reads(3, 0), (3, 3));
        assert_eq!(reads(0, 1), (0, 0));
    });
}
