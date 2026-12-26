//! `ExternalSlice` made from a `Vec` and from a boxed slice: the capacity is
//! part of the allocation it frees.

use miniextendr_api::ExternalSlice;
use std::rc::Rc;

#[test]
fn a_boxed_slice_keeps_its_elements_and_an_exact_capacity() {
    let mut slice = ExternalSlice::from_boxed(vec![3, 1, 2].into_boxed_slice());
    assert_eq!((slice.len(), slice.capacity()), (3, 3));
    slice.as_mut_slice().sort_unstable();
    assert_eq!(slice.as_slice(), [1, 2, 3]);

    let empty = ExternalSlice::<String>::from_boxed(Box::default());
    assert!(empty.is_empty());
    assert_eq!(empty.as_slice(), [] as [String; 0]);
}

#[test]
fn elements_are_dropped_once_with_spare_capacity_left_alone() {
    let element = Rc::new(());
    let mut spare = Vec::with_capacity(8);
    spare.extend([element.clone(), element.clone()]);
    let from_vec = ExternalSlice::new(spare);
    let from_box = ExternalSlice::from_boxed([element.clone()].into());
    assert!(from_vec.capacity() >= 8);
    assert_eq!(Rc::strong_count(&element), 4);
    drop(from_vec);
    assert_eq!(Rc::strong_count(&element), 2);
    drop(from_box);
    assert_eq!(Rc::strong_count(&element), 1);
}
