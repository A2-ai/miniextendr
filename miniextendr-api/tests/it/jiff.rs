#![cfg(feature = "jiff")]

use crate::r_test_utils;

use miniextendr_api::from_r::TryFromSexp;
use miniextendr_api::{Preserved, SignedDuration};

#[test]
fn duration_seconds_bounds() {
    r_test_utils::with_r_thread(|| {
        let limit = 2.0_f64.powi(63);
        for seconds in [
            limit,
            (-limit).next_down(),
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            let input = Preserved::new(seconds);
            assert!(
                SignedDuration::try_from_sexp(input.as_sexp()).is_err(),
                "{seconds}"
            );
        }
        for seconds in [-limit, limit.next_down(), -0.5, 0.5] {
            let input = Preserved::new(seconds);
            let duration = SignedDuration::try_from_sexp(input.as_sexp()).unwrap();
            assert_eq!(duration.as_secs_f64(), seconds);
        }
    });
}
