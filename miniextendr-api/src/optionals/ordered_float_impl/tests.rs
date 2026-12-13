use super::*;
use crate::IntoR;
use crate::altrep_traits::NA_REAL;
use crate::tests::with_r_thread;

#[test]
fn not_nan_scalars_round_trip_exactly() {
    with_r_thread(|| {
        for input in [
            -0.0,
            1.25,
            f64::from(f32::MAX),
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            let value = NotNan::<f32>::try_from_sexp(input.into_sexp()).unwrap();
            let output = f64::try_from_sexp(value.into_sexp()).unwrap();
            assert_eq!(output.to_bits(), input.to_bits());
        }
        let value = NotNan::<f64>::try_from_sexp(f64::MAX.into_sexp()).unwrap();
        assert_eq!(f64::try_from_sexp(value.into_sexp()).unwrap(), f64::MAX);
        assert!(matches!(
            NotNan::<f64>::try_from_sexp(1i32.into_sexp()),
            Err(SexpError::Type(_))
        ));
        assert!(matches!(
            NotNan::<f32>::try_from_sexp(vec![1.0, 2.0].into_sexp()),
            Err(SexpError::Length(_))
        ));
    });
}

#[test]
fn not_nan_distinguishes_missing_scalars_from_nan() {
    with_r_thread(|| {
        assert!(matches!(
            NotNan::<f64>::try_from_sexp(NA_REAL.into_sexp()),
            Err(SexpError::Na(_))
        ));
        let optional = Option::<NotNan<f32>>::try_from_sexp;
        assert_eq!(optional(SEXP::nil()).unwrap(), None);
        assert_eq!(optional(None::<bool>.into_sexp()).unwrap(), None);
        let missing = optional(NA_REAL.into_sexp()).unwrap();
        assert_eq!(missing, None);
        assert!(f64::try_from_sexp(missing.into_sexp()).unwrap().is_na());
        let present = Option::<NotNan<f64>>::try_from_sexp(0.1f64.into_sexp()).unwrap();
        assert_eq!(f64::try_from_sexp(present.into_sexp()).unwrap(), 0.1);

        assert_eq!(
            optional(f64::NAN.into_sexp()).unwrap_err().r_reason(false),
            "NaN cannot be converted"
        );
        assert_eq!(
            optional(0.1f64.into_sexp()).unwrap_err().r_reason(false),
            "precision loss"
        );
        let ordered = Option::<OrderedFloat<f64>>::try_from_sexp(f64::NAN.into_sexp()).unwrap();
        assert!(ordered.unwrap().is_nan());
        let rounded = OrderedFloat::<f32>::try_from_sexp(0.1f64.into_sexp()).unwrap();
        assert_eq!(rounded.0, 0.1f32);
    });
}

#[test]
fn not_nan_vectors_round_trip_doubles_and_missing_values() {
    with_r_thread(|| {
        let input = vec![1.25, f64::INFINITY, f64::NEG_INFINITY];
        let values = Vec::<NotNan<f32>>::try_from_sexp(input.clone().into_sexp()).unwrap();
        assert_eq!(
            Vec::<f64>::try_from_sexp(values.into_sexp()).unwrap(),
            input
        );
        let empty = Vec::<NotNan<f64>>::try_from_sexp(Vec::<f64>::new().into_sexp()).unwrap();
        assert!(empty.is_empty());

        // The quiet NaN produced by arithmetic on NA_real_ is still missing.
        let computed_na = f64::from_bits(0x7FF8_0000_0000_07A2);
        let input = vec![NA_REAL, 0.1, computed_na, f64::MAX];
        let values = Vec::<Option<NotNan<f64>>>::try_from_sexp(input.into_sexp()).unwrap();
        assert_eq!(
            Vec::<Option<f64>>::try_from_sexp(values.into_sexp()).unwrap(),
            vec![None, Some(0.1), None, Some(f64::MAX)]
        );
    });
}

#[test]
fn not_nan_batches_vector_errors_by_reason_and_r_position() {
    with_r_thread(|| {
        let input = || vec![1.25, NA_REAL, f64::NAN, 0.1, f64::MAX, f64::NAN, 1e-300].into_sexp();
        let error = Vec::<NotNan<f32>>::try_from_sexp(input()).unwrap_err();
        assert_eq!(
            error.r_reason(false),
            "NA is not allowed (element 2); NaN cannot be converted (elements 3, 6); \
             precision loss (elements 4, 7); value out of range (element 5)"
        );
        let error = Vec::<Option<NotNan<f32>>>::try_from_sexp(input()).unwrap_err();
        assert_eq!(
            error.r_reason(false),
            "NaN cannot be converted (elements 3, 6); precision loss (elements 4, 7); \
             value out of range (element 5)"
        );
    });
}

#[test]
fn ordered_float_basic() {
    let of = OrderedFloat(std::f64::consts::PI);
    assert!(!of.is_nan());
    assert!(of.is_finite());
    assert!(!of.is_infinite());
}

#[test]
fn rorderedfloatops_predicates() {
    let positive = OrderedFloat(std::f64::consts::PI);
    let negative = OrderedFloat(-2.5f64);
    let nan = OrderedFloat(f64::NAN);
    let inf = OrderedFloat(f64::INFINITY);

    assert!(ROrderedFloatOps::r_is_positive(&positive));
    assert!(!ROrderedFloatOps::r_is_negative(&positive));
    assert!(ROrderedFloatOps::r_is_negative(&negative));
    assert!(!ROrderedFloatOps::r_is_positive(&negative));

    assert!(ROrderedFloatOps::r_is_nan(&nan));
    assert!(!ROrderedFloatOps::r_is_finite(&nan));

    assert!(ROrderedFloatOps::r_is_infinite(&inf));
    assert!(!ROrderedFloatOps::r_is_finite(&inf));
}

#[test]
fn rorderedfloatops_rounding() {
    let of = OrderedFloat(3.7f64);
    assert_eq!(ROrderedFloatOps::r_floor(&of), 3.0);
    assert_eq!(ROrderedFloatOps::r_ceil(&of), 4.0);
    assert_eq!(ROrderedFloatOps::r_round(&of), 4.0);
    assert_eq!(ROrderedFloatOps::r_trunc(&of), 3.0);
    assert!((ROrderedFloatOps::r_fract(&of) - 0.7).abs() < 0.001);
}

#[test]
fn rorderedfloatops_abs_signum() {
    let neg = OrderedFloat(-5.0f64);
    assert_eq!(ROrderedFloatOps::r_abs(&neg), 5.0);
    assert_eq!(ROrderedFloatOps::r_signum(&neg), -1.0);

    let pos = OrderedFloat(5.0f64);
    assert_eq!(ROrderedFloatOps::r_signum(&pos), 1.0);
}

#[test]
fn rorderedfloatops_min_max_clamp() {
    let of = OrderedFloat(5.0f64);

    assert_eq!(ROrderedFloatOps::r_min_with(&of, 3.0), 3.0);
    assert_eq!(ROrderedFloatOps::r_min_with(&of, 7.0), 5.0);

    assert_eq!(ROrderedFloatOps::r_max_with(&of, 3.0), 5.0);
    assert_eq!(ROrderedFloatOps::r_max_with(&of, 7.0), 7.0);

    assert_eq!(ROrderedFloatOps::r_clamp_to(&of, 0.0, 10.0), 5.0);
    assert_eq!(ROrderedFloatOps::r_clamp_to(&of, 6.0, 10.0), 6.0);
    assert_eq!(ROrderedFloatOps::r_clamp_to(&of, 0.0, 3.0), 3.0);
}

#[test]
fn rorderedfloatops_nan_handling() {
    let nan = OrderedFloat(f64::NAN);
    let val = OrderedFloat(5.0f64);

    // In OrderedFloat's Ord impl, NaN is greater than all other values
    // So min(5.0, NaN) = 5.0, and max(NaN, 5.0) = NaN
    assert_eq!(ROrderedFloatOps::r_min_with(&val, f64::NAN), 5.0);
    assert!(ROrderedFloatOps::r_max_with(&nan, 5.0).is_nan());
}

#[test]
fn rorderedfloatops_f32() {
    let of = OrderedFloat(std::f32::consts::PI);
    assert!(!ROrderedFloatOps::r_is_nan(&of));
    assert!(ROrderedFloatOps::r_is_finite(&of));
    assert!((ROrderedFloatOps::r_floor(&of) - 3.0).abs() < 0.001);
}
