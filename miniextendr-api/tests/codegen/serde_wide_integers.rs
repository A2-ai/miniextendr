//! The ordinary R representations of 64-bit integers must preserve the value.
#![cfg(feature = "serde")]

use crate::r_test_utils;

use miniextendr_api::serde::{RSerdeError, from_r, to_r, vec_to_dataframe};
use miniextendr_api::{RValue, SexpExt as _};
use serde::Serialize;

#[derive(Serialize)]
struct Row<T> {
    id: T,
}

#[test]
fn rejects_inexact_wide_integers() {
    #[derive(Copy, Clone, Serialize)]
    #[serde(untagged)]
    enum Id {
        Signed(i64),
        Unsigned(u64),
    }

    r_test_utils::with_r_thread(|| {
        for id in [
            Id::Signed((1_i64 << 53) + 1),
            Id::Signed(-(1_i64 << 53) - 1),
            Id::Signed(i64::MAX),
            Id::Signed(i64::MIN + 1),
            Id::Unsigned((1_u64 << 53) + 1),
            Id::Unsigned(u64::MAX),
        ] {
            let from = match id {
                Id::Signed(_) => "i64",
                Id::Unsigned(_) => "u64",
            };
            let rows = [Row { id }];
            for error in [
                to_r(&id).err(),
                RValue::from_serde(&id).err(),
                vec_to_dataframe(&rows).err(),
                #[cfg(feature = "rayon")]
                miniextendr_api::serde::par_iter_to_dataframe(&rows, None).err(),
            ] {
                assert!(
                    matches!(error, Some(RSerdeError::Overflow { from: source, to: "f64" }) if source == from),
                    "{error:?}"
                );
            }
        }
    });
}

#[test]
fn exact_large_integers_keep_their_values() {
    r_test_utils::with_r_thread(|| {
        for value in [i64::MIN, -(1_i64 << 53) - 2, 1_i64 << 53, (1_i64 << 53) + 2] {
            assert_eq!(from_r::<i64>(to_r(&value).unwrap()).unwrap(), value);
            let frame = vec_to_dataframe(&[Row { id: value }]).unwrap();
            assert_eq!(
                frame.as_sexp().vector_elt(0).real_elt(0) as i128,
                i128::from(value)
            );
        }
        let value = 1_u64 << 63;
        assert_eq!(from_r::<u64>(to_r(&value).unwrap()).unwrap(), value);
        assert!(
            matches!(RValue::from_serde(&value).unwrap(), RValue::Double(v) if v[0] as u128 == u128::from(value))
        );
    });
}
