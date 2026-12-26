//! What the public iterator states report about themselves: their length from
//! an exact-size source, and which elements a sparse state has kept.

use miniextendr_api::{
    AltIntegerData, AltLogicalData, AltRawData, AltrepLen, IterState, Logical,
    SparseIterLogicalData, SparseIterRawData, SparseIterState, WindowedIterIntData,
    WindowedIterState,
};

#[test]
fn exact_size_sources_set_the_length_without_being_read() {
    // `len()` is all these constructors may ask of the source.
    let source = || {
        [1, 2, 3, 4]
            .into_iter()
            .inspect(|i| assert_ne!(*i, 4, "read past the request"))
    };
    let prefix = IterState::from_exact_size(source());
    let sparse = SparseIterState::from_exact_size(source());
    let window = WindowedIterState::from_exact_size(source(), 2);
    assert_eq!([prefix.len(), sparse.len(), window.len()], [4; 3]);
    assert_eq!(prefix.get_element(1), Some(2));
    assert_eq!(sparse.get_element(1), Some(2));
    assert_eq!(window.get_element(1), Some(2));

    let empty = IterState::from_exact_size(std::iter::empty::<i32>());
    assert!(empty.is_empty());
    assert_eq!(empty.get_element(0), None);
}

#[test]
fn a_sparse_state_keeps_only_the_elements_that_were_read() {
    let state = SparseIterState::new((0..).map(|i| i * 10), 1_000);
    assert_eq!(
        (state.cached_count(), state.iterator_position()),
        (0, Some(0))
    );

    assert_eq!(state.get_element(5), Some(50));
    assert_eq!(state.get_element(900), Some(9_000));
    assert_eq!(state.get_element(5), Some(50));
    assert_eq!(state.cached_count(), 2);
    assert!(state.is_cached(5) && state.is_cached(900));
    assert_eq!(state.iterator_position(), Some(901));

    // Index 6 was skipped on the way to 900; asking for it keeps nothing.
    assert_eq!(state.get_element(6), None);
    assert!(!state.is_cached(6));
    assert_eq!(state.cached_count(), 2);

    // The last element ends the source.
    assert_eq!(state.get_element(999), Some(9_990));
    assert_eq!(state.iterator_position(), None);
    assert_eq!(state.get_element(1_000), None);
}

#[test]
fn a_skipped_element_reads_as_missing_or_zero() {
    let logicals = SparseIterLogicalData::from_iter([true, false, true].into_iter(), 3);
    assert_eq!(logicals.altrep_len(), 3);
    assert_eq!(logicals.elt(1), Logical::False);
    assert_eq!(logicals.elt(0), Logical::Na);
    assert_eq!(logicals.elt(2), Logical::True);

    // A raw vector has no NA, so a skipped byte is zero.
    let bytes = SparseIterRawData::from_exact_iter([7_u8, 8, 9].into_iter());
    assert_eq!(bytes.altrep_len(), 3);
    assert_eq!(bytes.elt(2), 9);
    assert_eq!(bytes.elt(0), 0);
}

#[test]
fn a_window_reads_forward_only() {
    let window = WindowedIterIntData::from_iter((1..=6).map(|i| i * i), 6, 3);
    assert_eq!(window.altrep_len(), 6);
    assert_eq!(window.elt(0), 1);
    assert_eq!(window.elt(2), 9);
    assert_eq!(window.elt(1), 4);
    assert_eq!(window.elt(4), 25);

    let left = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| window.elt(0)));
    let message = *left.unwrap_err().downcast::<String>().unwrap();
    assert!(message.contains("element 1 left the window"), "{message}");
    // The refusal reads nothing: the window still serves its elements.
    assert_eq!(window.elt(5), 36);
}
