use super::*;
use crate::altrep_traits::{NA_INTEGER, NA_REAL};
use std::cell::Cell;

#[test]
fn chunk_boundaries_determine_missing_slots_not_the_request() {
    let x = StreamingIntData::new(10, 4, |start, dst| {
        assert_eq!(start % 4, 0);
        assert_eq!(dst.len(), 4.min(10 - start));
        let n = dst.len().min(2);
        for (i, slot) in dst[..n].iter_mut().enumerate() {
            *slot = i32::try_from(start + i).unwrap();
        }
        n
    });
    let expected = [
        0, 1, NA_INTEGER, NA_INTEGER, 4, 5, NA_INTEGER, NA_INTEGER, 8, 9,
    ];
    for start in (0..=11).chain([usize::MAX]) {
        for len in (0..=11).chain([usize::MAX]) {
            let mut out = [-1; 11];
            let n = x.get_region(start, len, &mut out);
            let rest = expected.get(start..).unwrap_or_default();
            assert_eq!(n, len.min(rest.len()));
            assert_eq!(out[..n], rest[..n]);
            assert!(out[n..].iter().all(|&v| v == -1));
        }
    }
    assert!(x.cache.borrow().is_empty());
    for (i, value) in expected.into_iter().enumerate() {
        assert_eq!(x.elt(i), value);
    }
    assert_eq!(x.cache.borrow().len(), 3);
}

#[test]
fn fixed_and_arbitrary_regions_keep_distinct_call_contracts() {
    let calls = Cell::new(0);
    let reader = |start: usize, dst: &mut [f64]| {
        calls.set(calls.get() + 1);
        let n = dst.len().min(6usize.saturating_sub(start));
        dst[..n].fill(1.0);
        n
    };
    let fixed = StreamingRealData::new(10, 3, reader);
    let direct = StreamingRealData::from_regions(10, 3, reader);
    for (source, regions) in [(&fixed, 3), (&direct, 1)] {
        calls.set(0);
        let mut out = [0.0; 7];
        assert_eq!(source.get_region(1, usize::MAX, &mut out), 7);
        assert_eq!(calls.get(), regions);
        assert_eq!(out[..5], [1.0; 5]);
        assert!(out[5..].iter().all(|v| v.to_bits() == NA_REAL.to_bits()));
        assert_eq!(source.get_region(4, 0, &mut out), 0);
        assert_eq!(source.get_region(4, 5, &mut []), 0);
        assert_eq!(source.elt(6).to_bits(), NA_REAL.to_bits());
        assert_eq!(source.elt(7).to_bits(), NA_REAL.to_bits());
        assert_eq!(calls.get(), regions + 1);
    }
}
