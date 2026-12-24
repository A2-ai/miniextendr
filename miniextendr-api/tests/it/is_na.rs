use miniextendr_api::{IsNA, RLogical, RNativeType, Rcomplex};

#[test]
fn native_na_detection_distinguishes_nan_and_computed_na() {
    assert!(i32::R_NA.is_na());
    assert!(!0i32.is_na());
    assert!(IsNA::is_na(&RLogical::NA));
    assert!(!IsNA::is_na(&RLogical::from_i32(42)));
    assert!(f64::R_NA.is_na());
    assert!(f64::from_bits(0x7ff8_0000_0000_07a2).is_na());
    assert!(!f64::NAN.is_na());
    assert!(!f64::INFINITY.is_na());
    assert!(!f64::from_bits(0x3ff0_0000_0000_07a2).is_na());
}

#[test]
fn either_complex_component_can_be_na() {
    assert!(
        Rcomplex {
            r: f64::R_NA,
            i: 0.0
        }
        .is_na()
    );
    assert!(
        Rcomplex {
            r: 0.0,
            i: f64::R_NA
        }
        .is_na()
    );
    assert!(
        !Rcomplex {
            r: f64::NAN,
            i: 0.0
        }
        .is_na()
    );
    assert!(Rcomplex::R_NA.is_na());
}

#[test]
fn optional_iterator_items_use_the_native_na_sentinel() {
    use miniextendr_api::{AltComplexData, AltLogicalData, AltRealData, AltrepIteratorExt};

    let data = [Some(f64::NAN), None, Some(1.5)]
        .into_iter()
        .into_altrep_data_exact();
    assert!(data.elt(0).is_nan());
    assert!(!data.elt(0).is_na());
    assert!(data.elt(1).is_na());
    assert_eq!(data.elt(2), 1.5);

    let logical = [Some(RLogical::from_i32(42)), None]
        .into_iter()
        .into_altrep_data_exact();
    let mut values = [0; 2];
    logical.get_region(0, 2, &mut values);
    assert_eq!(values, [42, i32::MIN]);

    let complex = [None::<Rcomplex>].into_iter().into_altrep_data_exact();
    assert!(complex.elt(0).is_na());
}

#[test]
fn optional_iterator_distinguishes_integer_minimum_from_none() {
    use miniextendr_api::{AltIntegerData, AltRealData, AltrepIteratorExt};
    use std::cell::Cell;

    let draws = Cell::new(0);
    let data = [Some(i32::MIN), None, Some(i32::MAX)]
        .into_iter()
        .inspect(|_| draws.set(draws.get() + 1))
        .into_altrep_data_exact();
    assert_eq!(draws.get(), 0);
    assert!(!data.elt(0).is_na());
    assert!(data.elt(1).is_na());
    assert_eq!(draws.get(), 2);
    let mut region = [0.0; 3];
    assert_eq!(data.get_region(0, 3, &mut region), 3);
    assert_eq!(region[0], f64::from(i32::MIN));
    assert!(region[1].is_na());
    assert_eq!(region[2], f64::from(i32::MAX));
    assert_eq!(data.as_slice().unwrap()[0], region[0]);
    assert_eq!(draws.get(), 3);

    // Non-optional i32 still means a physical R integer slot.
    let native = std::iter::once(i32::MIN).into_altrep_data_exact();
    assert!(native.elt(0).is_na());
}

#[test]
fn optional_bool_iterator_preserves_all_three_logical_values() {
    use miniextendr_api::{AltLogicalData, AltrepIteratorExt};

    let data = [Some(false), None, Some(true)]
        .into_iter()
        .cycle()
        .into_altrep_data(4);
    let mut region = [0; 4];
    assert_eq!(data.get_region(0, 4, &mut region), 4);
    assert_eq!(region, [0, RLogical::NA.to_i32(), 1, 0]);
}
