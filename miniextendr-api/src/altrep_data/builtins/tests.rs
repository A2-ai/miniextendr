use super::*;
use crate::altrep_data::AltRealData;
use crate::altrep_traits::NA_REAL;

/// `NA_real_ * 1` as R computes it: arithmetic quiets the NaN, so the
/// high word differs from `NA_REAL`'s while the low word stays 1954.
const COMPUTED_NA: f64 = f64::from_bits(0x7FF8_0000_0000_07A2);

// region: NA_REAL bit pattern tests

/// Verify NA_REAL has the expected R bit pattern.
#[test]
fn na_real_bit_pattern() {
    assert_eq!(NA_REAL.to_bits(), 0x7FF0_0000_0000_07A2);
}

/// Regular NaN is NOT the same bit pattern as NA_real_.
#[test]
fn nan_is_not_na_real() {
    let nan = f64::NAN;
    assert!(nan.is_nan());
    assert_ne!(nan.to_bits(), NA_REAL.to_bits());
}

// endregion

// region: Vec<f64> no_na — NA vs NaN

/// A vector holding a regular NaN reports no_na = Some(false): R's
/// `anyNA()` trusts the hint and counts NaN as missing (`ISNAN`).
#[test]
fn vec_f64_no_na_with_regular_nan_is_false() {
    let v: Vec<f64> = vec![1.0, f64::NAN, 3.0];
    assert_eq!(AltRealData::no_na(&v), Some(false));
}

/// A computed NA (`NA_real_ * 1` quiets the NaN) is still NA.
#[test]
fn vec_f64_no_na_with_computed_na_is_false() {
    let v: Vec<f64> = vec![1.0, COMPUTED_NA, 3.0];
    assert_eq!(AltRealData::no_na(&v), Some(false));
}

/// A vector containing NA_real_ should report no_na = Some(false).
#[test]
fn vec_f64_no_na_with_na_real_is_false() {
    let v: Vec<f64> = vec![1.0, NA_REAL, 3.0];
    assert_eq!(AltRealData::no_na(&v), Some(false));
}

/// A vector with no NaN and no NA should report no_na = Some(true).
#[test]
fn vec_f64_no_na_all_finite_is_true() {
    let v: Vec<f64> = vec![1.0, 2.0, 3.0];
    assert_eq!(AltRealData::no_na(&v), Some(true));
}

// endregion

// region: Numeric summaries

#[test]
fn order_requires_a_consistent_direction_and_no_missing_values() {
    for (values, expected) in [
        (vec![], Some(Sortedness::Increasing)),
        (vec![0, 0], Some(Sortedness::Increasing)),
        (vec![1, 1, 3, 3], Some(Sortedness::Increasing)),
        (vec![3, 3, 1, 1], Some(Sortedness::Decreasing)),
        (vec![1, 2, 1], Some(Sortedness::KnownUnsorted)),
        (vec![1, i32::MIN, 3], None),
    ] {
        assert_eq!(AltIntegerData::is_sorted(&values), expected);
    }
    for missing in [f64::NAN, COMPUTED_NA, NA_REAL] {
        assert_eq!(AltRealData::is_sorted(&[missing]), None);
        assert_eq!(AltRealData::is_sorted(&[1.0, missing]), None);
    }
    for first in [0.0_f64, -0.0] {
        let pair = [first, -first];
        assert_eq!(
            AltRealData::min(&pair, false).unwrap().to_bits(),
            first.to_bits()
        );
        assert_eq!(
            AltRealData::max(&pair, false).unwrap().to_bits(),
            first.to_bits()
        );
    }
}

/// NA wins over NaN whatever the order, as in R's `rmin` / `rmax`.
#[test]
fn vec_f64_min_max_na_trumps_nan() {
    for v in [
        vec![f64::NAN, 1.0, COMPUTED_NA],
        vec![COMPUTED_NA, f64::NAN, 1.0],
        vec![1.0, f64::NAN, NA_REAL],
    ] {
        for extreme in [AltRealData::min(&v, false), AltRealData::max(&v, false)] {
            let value = extreme.expect("missing values give a result");
            assert!(value.is_na(), "{v:?} gave {:#x}", value.to_bits());
        }
        assert_eq!(AltRealData::min(&v, true), Some(1.0));
        assert_eq!(AltRealData::max(&v, true), Some(1.0));
    }
    let nan_only = vec![3.0, f64::NAN, 1.0];
    let min = AltRealData::min(&nan_only, false).expect("NaN gives a result");
    assert!(min.is_nan() && !min.is_na());
    assert_eq!(AltRealData::min(&nan_only, true), Some(1.0));
    assert_eq!(AltRealData::max(&nan_only, true), Some(3.0));
    let all_missing = vec![NA_REAL, f64::NAN];
    assert_eq!(AltRealData::min(&all_missing, true), None);
}

// endregion

// region: Box<[f64]> no_na — NA vs NaN

#[test]
fn box_f64_no_na_with_regular_nan_is_false() {
    let v: Box<[f64]> = vec![1.0, f64::NAN, 3.0].into_boxed_slice();
    assert_eq!(AltRealData::no_na(&v), Some(false));
}

#[test]
fn box_f64_no_na_with_na_real_is_false() {
    let v: Box<[f64]> = vec![1.0, NA_REAL, 3.0].into_boxed_slice();
    assert_eq!(AltRealData::no_na(&v), Some(false));
}

// endregion

// region: &[f64] no_na — NA vs NaN

#[test]
fn slice_f64_no_na_with_regular_nan_is_false() {
    let data: &[f64] = &[1.0, f64::NAN, 3.0];
    assert_eq!(AltRealData::no_na(&data), Some(false));
}

#[test]
fn slice_f64_no_na_with_na_real_is_false() {
    let data: &[f64] = &[1.0, NA_REAL, 3.0];
    assert_eq!(AltRealData::no_na(&data), Some(false));
}

// endregion

// region: [f64; N] no_na — NA vs NaN

#[test]
fn array_f64_no_na_with_regular_nan_is_false() {
    let arr: [f64; 3] = [1.0, f64::NAN, 3.0];
    assert_eq!(AltRealData::no_na(&arr), Some(false));
}

#[test]
fn array_f64_no_na_with_na_real_is_false() {
    let arr: [f64; 3] = [1.0, NA_REAL, 3.0];
    assert_eq!(AltRealData::no_na(&arr), Some(false));
}

// endregion

// region: Cow<'static, [f64]> no_na — NA vs NaN

#[test]
fn cow_f64_no_na_with_regular_nan_is_false() {
    let v: Cow<'static, [f64]> = Cow::Owned(vec![1.0, f64::NAN, 3.0]);
    assert_eq!(AltRealData::no_na(&v), Some(false));
}

#[test]
fn cow_f64_no_na_with_na_real_is_false() {
    let v: Cow<'static, [f64]> = Cow::Owned(vec![1.0, NA_REAL, 3.0]);
    assert_eq!(AltRealData::no_na(&v), Some(false));
}

// endregion

#[test]
fn integer_range_metadata_describes_missing_elements() {
    let na = i32::MIN;
    let lo = i64::from(na);
    let hi = i64::from(i32::MAX);
    assert_eq!(AltIntegerData::no_na(&(i64::MIN..i64::MIN)), Some(true));
    assert_eq!(
        AltIntegerData::is_sorted(&(na..na + 3)),
        Some(Sortedness::IncreasingNaFirst)
    );
    assert_eq!(
        AltIntegerData::is_sorted(&(lo - 1..lo + 3)),
        Some(Sortedness::IncreasingNaFirst)
    );
    assert_eq!(
        AltIntegerData::is_sorted(&(hi - 1..hi + 2)),
        Some(Sortedness::Increasing)
    );
    assert_eq!(AltIntegerData::is_sorted(&(lo..hi + 2)), None);
    assert_eq!(AltIntegerData::max(&(na..na + 1), true), None);
}

#[test]
fn lazy_range_lengths_respect_r_vector_limits() {
    let max = if usize::BITS == 64 {
        1_i64 << 52
    } else {
        i64::from(i32::MAX)
    };
    assert_eq!(
        AltrepLen::altrep_len(&(0_i64..max)),
        usize::try_from(max).unwrap()
    );
    assert_eq!(
        AltrepLen::altrep_len(&(0.0..max as f64)),
        usize::try_from(max).unwrap()
    );
    for r in [0_i64..(max + 1), i64::MIN..i64::MAX] {
        assert!(std::panic::catch_unwind(|| r.altrep_len()).is_err());
    }
    for end in [(max + 1) as f64, f64::INFINITY] {
        assert!(std::panic::catch_unwind(|| (0.0..end).altrep_len()).is_err());
    }
}
