use super::IterState;
use std::panic::{AssertUnwindSafe, catch_unwind};

#[test]
fn unused_and_out_of_bounds_reads_never_reserve_a_prefix() {
    let state = IterState::new(std::iter::repeat(7), usize::MAX);
    assert_eq!(state.cache.borrow().capacity(), 0);
    assert_eq!(state.get_element(usize::MAX), None);
    assert_eq!(state.cache.borrow().capacity(), 0);
    assert_eq!(state.get_element(0), Some(7));
    assert_eq!(state.cache.borrow().len(), 1);
    assert_eq!(state.get_element(255), Some(7));
    assert_eq!(state.cache.borrow().len(), 256);
}

#[test]
fn jumping_to_the_last_slot_promotes_only_the_requested_prefix() {
    let mut source = 0..10_000;
    {
        let state = IterState::new(&mut source, 5000);
        assert_eq!(state.get_element(255), Some(255));
        assert_eq!(state.get_element(4999), Some(4999));
        assert_eq!(state.as_materialized().unwrap().len(), 5000);
        assert_eq!(state.cache.borrow().capacity(), 0);
        assert_eq!(state.get_element(256), Some(256));
    }
    assert_eq!(source.next(), Some(5000));
}

#[test]
fn cache_grows_only_through_the_requested_prefix() {
    let draws = std::cell::Cell::new(0);
    let source = std::iter::repeat_with(|| {
        let next = draws.get();
        draws.set(next + 1);
        next
    });
    // The infinite source hints at usize::MAX. Reserving that instead of
    // the requested prefix would overflow Vec's capacity.
    let state = IterState::new(source, usize::MAX);
    assert_eq!(state.len(), usize::MAX);
    assert_eq!(state.cache.borrow().capacity(), 0);
    assert_eq!(draws.get(), 0);
    assert_eq!(state.get_element(0), Some(0));
    assert_eq!(draws.get(), 1);
    assert_eq!(state.get_element(511), Some(511));
    assert_eq!(state.get_element(2), Some(2));
    assert_eq!(state.get_element(511), Some(511));
    assert_eq!(draws.get(), 512);
    assert!(state.as_materialized().is_none());
}

#[test]
fn materialization_never_probes_past_the_declared_prefix() {
    for len in [0, 3] {
        let source = (0..len)
            .map(|i| i.to_string())
            .chain(std::iter::once_with(|| panic!("read beyond the prefix")));
        let state = IterState::new(source, len);
        let expected: Vec<_> = (0..len).map(|i| i.to_string()).collect();
        assert_eq!(state.materialize_all(), expected);
        assert_eq!(state.materialize_all(), expected);
    }
}

#[test]
fn materialization_continues_after_a_cached_prefix() {
    let source = (0..4).chain(std::iter::once_with(|| panic!("read beyond the prefix")));
    let state = IterState::new(source, 4);
    assert_eq!(state.get_element(1), Some(1));
    assert_eq!(state.materialize_all(), [0, 1, 2, 3]);
}

#[test]
fn an_exhausted_source_is_never_polled_again() {
    // Yields 0, then None, then 1 if polled again (not fused).
    struct Flaky(u8);
    impl Iterator for Flaky {
        type Item = i32;
        fn next(&mut self) -> Option<i32> {
            self.0 += 1;
            match self.0 {
                1 => Some(0),
                3 => Some(1),
                _ => None,
            }
        }
    }
    for len in [2, 3] {
        let state = IterState::new(Flaky(0), len);
        assert_eq!(state.get_element(1), None);
        assert_eq!(state.get_element(1), None);
        assert_eq!(state.get_element(0), Some(0));
        assert_eq!(state.try_materialize_all(), Err(1));
    }
}

#[test]
fn early_exhaustion_never_publishes_a_partial_buffer() {
    let state = IterState::new(0..2, 3);
    for _ in 0..2 {
        assert!(catch_unwind(AssertUnwindSafe(|| state.materialize_all())).is_err());
        assert!(state.as_materialized().is_none());
        assert_eq!(state.get_element(0), Some(0));
        assert_eq!(state.get_element(2), None);
    }
    assert_eq!(state.try_materialize_all(), Err(2));
}

#[test]
fn clone_preserves_a_partial_prefix_without_advancing_the_source() {
    let original = IterState::new(10..20i32, 6);
    assert_eq!(original.get_element(2), Some(12));
    let cloned = original.clone();
    assert!(original.as_materialized().is_none());
    assert!(cloned.as_materialized().is_none());
    assert_eq!(cloned.materialize_all(), &[10, 11, 12, 13, 14, 15]);
    assert!(original.as_materialized().is_none());
    assert_eq!(original.get_element(3), Some(13));
    assert_eq!(original.materialize_all(), cloned.materialize_all());
}

#[test]
fn restored_values_need_no_iterator_constructor() {
    type Source = std::iter::Take<std::iter::Repeat<i32>>;
    let restored = IterState::<Source, i32>::from_values(vec![4, 5, 6]);
    assert_eq!(restored.len(), 3);
    assert_eq!(restored.get_element(1), Some(5));
    assert_eq!(restored.materialize_all(), &[4, 5, 6]);
}

#[test]
fn a_panicking_iterator_cannot_shift_later_items_into_the_failed_slot() {
    use crate::altrep_data::{SparseIterState, WindowedIterState};
    let source = || (0..5).inspect(|&i| assert_ne!(i, 1));
    let prefix = IterState::new(source(), 5);
    let sparse = SparseIterState::new(source(), 5);
    let window = WindowedIterState::new(source(), 5, 3);
    let reads: [&dyn Fn(usize) -> Option<i32>; 3] = [
        &|i| prefix.get_element(i),
        &|i| sparse.get_element(i),
        &|i| window.get_element(i),
    ];
    for read in reads {
        assert_eq!(read(0), Some(0));
        assert!(catch_unwind(AssertUnwindSafe(|| read(1))).is_err());
        assert_eq!(read(0), Some(0));
        assert_eq!(read(1), None);
        assert_eq!(read(2), None);
    }
    assert_eq!(prefix.try_materialize_all(), Err(1));
    assert_eq!(sparse.iterator_position(), None);
}

#[test]
fn regions_advance_only_to_the_clamped_end_and_reuse_the_prefix() {
    use crate::altrep_data::{AltIntegerData, IterIntData};
    use std::cell::Cell;

    let reads = Cell::new(0);
    let data = IterIntData::from_iter((0..).inspect(|_| reads.set(reads.get() + 1)), 12);
    let mut out = [-1; 4];
    assert_eq!(data.get_region(usize::MAX, usize::MAX, &mut out), 0);
    assert_eq!(data.get_region(5, 0, &mut out), 0);
    assert_eq!(data.get_region(5, 1, &mut []), 0);
    assert_eq!(reads.get(), 0);
    assert_eq!(data.get_region(3, usize::MAX, &mut out), 4);
    assert_eq!(out, [3, 4, 5, 6]);
    assert_eq!(reads.get(), 7);
    assert!(data.as_slice().is_none());
    assert_eq!(data.get_region(1, 2, &mut out), 2);
    assert_eq!(out, [1, 2, 5, 6]);
    assert_eq!(reads.get(), 7);
    assert_eq!(data.get_region(11, 4, &mut out), 1);
    assert_eq!(out, [11, 2, 5, 6]);
    assert_eq!(reads.get(), 12);
    assert_eq!(data.as_slice().unwrap().len(), 12);
}

#[test]
fn short_regions_retain_available_values_and_fill_only_the_missing_suffix() {
    use crate::RLogical;
    use crate::altrep_data::{
        AltIntegerData, AltLogicalData, AltRawData, IterIntFromBoolData, IterLogicalData,
        IterRLogicalData, IterRawData,
    };
    let bits =
        IterRLogicalData::from_iter([RLogical::FALSE, RLogical::from_i32(42)].into_iter(), 5);
    let mut out = [-1; 5];
    assert_eq!(bits.get_region(1, 3, &mut out), 3);
    assert_eq!(out, [42, i32::MIN, i32::MIN, -1, -1]);
    assert_eq!(bits.get_region(4, 5, &mut out), 1);
    assert_eq!(out, [i32::MIN, i32::MIN, i32::MIN, -1, -1]);
    assert_eq!(bits.get_region(0, 5, &mut out), 5);
    assert_eq!(out, [0, 42, i32::MIN, i32::MIN, i32::MIN]);
    let logical = IterLogicalData::from_iter([true, false].into_iter(), 3);
    let integer = IterIntFromBoolData::from_iter([true, false].into_iter(), 3);
    let mut other = out;
    assert_eq!(logical.get_region(0, 5, &mut out), 3);
    assert_eq!(integer.get_region(0, 5, &mut other), 3);
    assert_eq!(out, [1, 0, i32::MIN, i32::MIN, i32::MIN]);
    assert_eq!(other, out);
    let raw = IterRawData::from_iter([255].into_iter(), 2);
    let mut bytes = [99; 3];
    assert_eq!(raw.get_region(0, 3, &mut bytes), 2);
    assert_eq!(bytes, [255, 0, 99]);
}
