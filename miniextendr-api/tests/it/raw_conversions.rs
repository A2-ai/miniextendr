#![cfg(feature = "raw_conversions")]

use crate::r_test_utils;

use miniextendr_api::from_r::TryFromSexp;
use miniextendr_api::raw_conversions::{RawSlice, RawSliceTagged, raw_slice_from_bytes};
use miniextendr_api::{IntoR, Preserved};

#[test]
fn zero_sized_tagged_slice_keeps_its_count() {
    r_test_utils::with_r_thread(|| {
        for count in [0, 3] {
            let input = Preserved::new(RawSliceTagged(vec![(); count]));
            let values = RawSliceTagged::<()>::try_from_sexp(input.as_sexp()).unwrap();
            assert_eq!(values.0.len(), count);
        }
    });
}

#[test]
fn zero_sized_elements_cannot_consume_payload_bytes() {
    assert!(raw_slice_from_bytes::<()>(&[]).unwrap().is_empty());
    assert!(raw_slice_from_bytes::<()>(&[1]).is_err());
}

#[test]
fn zero_sized_headerless_slice_requires_an_empty_input() {
    r_test_utils::with_r_thread(|| {
        assert!(RawSlice(vec![(); 3]).try_into_sexp().is_err());
        assert!(RawSlice(Vec::<()>::new()).try_into_sexp().is_ok());
    });
}

#[cfg(target_pointer_width = "64")]
#[test]
fn zero_sized_slice_count_must_fit_the_tagged_header() {
    r_test_utils::with_r_thread(|| {
        let count = u32::MAX as usize + 1;
        assert!(RawSliceTagged(vec![(); count]).try_into_sexp().is_err());
    });
}
