use super::*;
use crate::RNativeType;

fn refusal<V: Numbers>(value: V, range: impl RangeBounds<V::Number>, finite: bool) -> String {
    let error = __mx_outside(&value, &range, finite).map(|e| e.r_reason(true));
    let expected = __mx_expected(&value, "a number", &range, finite);
    error.map_or_else(|| "in".into(), |reason| format!("{expected}: {reason}"))
}

#[test]
fn a_number_outside_its_range() {
    for (text, expected) in [
        (refusal(24u32, 1..=24, false), "in"),
        (
            refusal(25u32, 1..=24, false),
            "a number, from 1 to 24: got 25",
        ),
        (
            refusal(0u64, 1..10, false),
            "a number, at least 1 and below 10: got 0",
        ),
        (refusal(-1i32, 0.., false), "a number, at least 0: got -1"),
        (refusal(5i64, ..=4, false), "a number, at most 4: got 5"),
        (refusal(4i64, ..4, false), "a number, below 4: got 4"),
        (
            refusal(1.5, 0.0..=1.0, false),
            "a number, from 0 to 1: got 1.5",
        ),
        (
            refusal(0.0, (Bound::Excluded(0.0), Bound::Unbounded), false),
            "a number, above 0: got 0",
        ),
        (
            refusal(0.5, (Bound::Excluded(0.5), Bound::Included(1.0)), false),
            "a number, above 0.5 and at most 1: got 0.5",
        ),
        (
            refusal(-1e20, 0.0.., false),
            "a number, at least 0: got -1e+20",
        ),
        (
            refusal(f64::INFINITY, 0.0.., true),
            "a number, at least 0 and finite: got Inf",
        ),
    ] {
        assert_eq!(text, expected);
    }
}

#[test]
fn missing_and_special_values() {
    for (text, expected) in [
        (
            refusal(f64::NAN, 0.0..=1.0, false),
            "a number, from 0 to 1: got NaN",
        ),
        (
            refusal(f64::R_NA, 0.0..=1.0, false),
            "a number, from 0 to 1: NA is not allowed",
        ),
        (
            refusal(i32::R_NA, ..0, false),
            "a number, below 0: NA is not allowed",
        ),
        (refusal(f64::NAN, .., true), "a number, finite: got NaN"),
        (
            refusal(f64::NEG_INFINITY, .., true),
            "a number, finite: got -Inf",
        ),
        (refusal(None::<f64>, 0.0..=1.0, true), "in"),
        (
            refusal(Some(2.0), 0.0..=1.0, false),
            "a number, from 0 to 1: got 2",
        ),
        (refusal(Missing::<f64>::Absent, 0.0..=1.0, false), "in"),
        (
            refusal(Nullable(Some(3u8)), 0..=2, false),
            "a number, from 0 to 2: got 3",
        ),
        (
            refusal(AsNumeric(Some(2.0)), 0.0..=1.0, false),
            "a number, from 0 to 1: got 2",
        ),
    ] {
        assert_eq!(text, expected);
    }
}

#[test]
fn a_vector_lists_every_element_outside() {
    let limits = "a number, from 0 to 1: ";
    for (text, expected) in [
        (
            refusal(vec![0.0, 0.5, 1.0], 0.0..=1.0, false),
            "in".to_string(),
        ),
        (
            refusal(Vec::<f64>::new(), 0.0..=1.0, false),
            "in".to_string(),
        ),
        (
            refusal(vec![2.0, 0.5, 2.0, f64::R_NA], 0.0..=1.0, false),
            format!("{limits}got 2 (elements 1, 3); NA is not allowed (element 4)"),
        ),
        (
            refusal(vec![None, Some(2.0)], 0.0..=1.0, false),
            format!("{limits}got 2 (element 2)"),
        ),
        (
            refusal([0u8, 3].as_slice(), 0..=1, false),
            format!("{limits}got 3 (element 2)"),
        ),
    ] {
        assert_eq!(text, expected);
    }
}

#[test]
fn the_type_forms_check_their_value() {
    assert_eq!(
        InRange::<u32, 1, 24>::new(24).map(InRange::into_inner),
        Some(24)
    );
    assert!(InRange::<u32, 1, 24>::new(0).is_none());
    assert!(InRange::<f64, 0, 1>::new(1.5).is_none());
    // A limit that the type cannot hold allows everything on its side.
    assert!(InRange::<u8, -5, 1000>::new(255).is_some());
    assert_eq!(*Finite::new(2.5).unwrap(), 2.5);
    assert!(Finite::new(vec![1.0, f64::INFINITY]).is_none());
}
