use super::*;
#[cfg(not(miri))]
use crate::{Preserved, RCall, tests::with_r_thread};

#[test]
fn test_bitvec_from_bools() {
    let bits = bitvec_from_bools(&[true, false, true, true, false]);
    assert_eq!(bits.len(), 5);
    assert!(bits[0]);
    assert!(!bits[1]);
    assert!(bits[2]);
    assert!(bits[3]);
    assert!(!bits[4]);
}

#[test]
fn test_bitvec_to_bools() {
    let mut bits = RBitVec::new();
    bits.push(true);
    bits.push(false);
    bits.push(true);

    let bools = bitvec_to_bools(&bits);
    assert_eq!(bools, vec![true, false, true]);
}

#[test]
fn test_bitvec_count() {
    let bits = bitvec_from_bools(&[true, false, true, true, false]);
    assert_eq!(bitvec_count_ones(&bits), 3);
    assert_eq!(bitvec_count_zeros(&bits), 2);
}

#[test]
fn test_bitvec_empty() {
    let bits = RBitVec::new();
    assert_eq!(bits.len(), 0);
    assert_eq!(bitvec_count_ones(&bits), 0);
}

#[test]
fn test_bitvec_repeat() {
    let bits = RBitVec::repeat(true, 10);
    assert_eq!(bits.len(), 10);
    assert_eq!(bitvec_count_ones(&bits), 10);

    let bits = RBitVec::repeat(false, 10);
    assert_eq!(bitvec_count_zeros(&bits), 10);
}

#[test]
fn test_bitvec_msb0() {
    let mut bits = BitVec::<u8, Msb0>::new();
    bits.push(true);
    bits.push(false);
    bits.push(true);

    assert!(bits[0]);
    assert!(!bits[1]);
    assert!(bits[2]);
}

#[test]
fn nullable_bits_keep_values_and_na_mask_in_sync() {
    let mut bits = RBitVecNA::new();
    assert!(bits.is_empty());
    bits.push(Some(true));
    bits.push(None);
    bits.push(Some(false));
    assert_eq!(bits.values(), &bitvec_from_bools(&[true, false, false]));
    assert_eq!(bits.na_mask(), &bitvec_from_bools(&[false, true, false]));

    bits.set(0, None);
    bits.set(1, Some(false));
    bits.set(2, Some(true));
    let expected = [None, Some(false), Some(true)];
    assert_eq!(bits.iter().collect::<Vec<_>>(), expected);
    assert_eq!(bits, expected.into_iter().collect::<RBitVecNA>());
}

#[cfg(not(miri))]
#[test]
fn nullable_bits_roundtrip_r_logicals() {
    with_r_thread(|| {
        for src in [
            "logical(0)",
            "NA",
            "rep(NA, 17)",
            "c(TRUE, FALSE)",
            "rep(c(NA, TRUE, FALSE), length.out = 8)",
            "rep(c(FALSE, NA, TRUE), length.out = 19)",
        ] {
            let input = Preserved::new(crate::r_str!(src).unwrap());
            let bits = RBitVecNA::try_from_sexp(*input).unwrap();
            let expected = Vec::<Option<bool>>::try_from_sexp(*input).unwrap();
            assert_eq!(bits.len(), expected.len(), "{src}");
            assert_eq!(bits.__mx_has_na(), expected.contains(&None), "{src}");
            assert_eq!(bits.iter().collect::<Vec<_>>(), expected, "{src}");
            let identical = unsafe {
                RCall::new("identical")
                    .arg(*input)
                    .arg_value(bits)
                    .eval_base_as::<bool>()
            };
            assert!(identical.unwrap(), "{src}");
        }
    });
}

#[cfg(not(miri))]
#[test]
fn optional_nullable_bits_distinguish_null_and_na() {
    with_r_thread(|| {
        assert!(RBitVecNA::try_from_sexp(SEXP::nil()).is_err());
        let absent = Option::<RBitVecNA>::try_from_sexp(SEXP::nil()).unwrap();
        assert_eq!(absent, None);
        assert!(!absent.__mx_has_na());
        assert_eq!(absent.into_sexp(), SEXP::nil());

        let na = Preserved::new(crate::r_str!("NA").unwrap());
        let present = Option::<RBitVecNA>::try_from_sexp(*na).unwrap();
        assert_eq!(present, Some([None].into_iter().collect()));
        assert!(present.__mx_has_na());
        assert_eq!(
            Vec::<Option<bool>>::try_from_sexp(present.into_sexp()).unwrap(),
            [None]
        );
    });
}

#[cfg(not(miri))]
#[test]
fn bit_vectors_keep_strict_type_and_missingness_checks() {
    with_r_thread(|| {
        assert_eq!(RBitVecNA::__MX_EXPECTATION, Some("a logical vector"));
        let integers = Preserved::new(crate::r_str!("c(1L, 0L)").unwrap());
        assert!(matches!(
            RBitVecNA::try_from_sexp(*integers),
            Err(SexpError::Type(SexpTypeError {
                expected: SEXPTYPE::LGLSXP,
                actual: SEXPTYPE::INTSXP,
            }))
        ));

        let input = Preserved::new(crate::r_str!("c(TRUE, NA, FALSE, NA)").unwrap());
        for error in [
            RBitVec::try_from_sexp(*input).unwrap_err(),
            BitVec::<u8, Msb0>::try_from_sexp(*input).unwrap_err(),
        ] {
            assert!(
                matches!(error, SexpError::Elements { error, index } if index == [2, 4] && error.r_reason(false) == "NA is not allowed (elements 2, 4)")
            );
        }
    });
}
