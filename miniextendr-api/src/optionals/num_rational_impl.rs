//! Integration with the `num-rational` crate.
//!
//! Provides conversions between R character vectors and exact fractions:
//! `Ratio<i32>`, `Ratio<i64>` and, with the `num-bigint` feature,
//! `Ratio<BigInt>` (`BigRational`).
//!
//! # To R
//!
//! Always `character`, in the crate's own text form: `"p/q"`, or `"p"` when
//! the denominator is one.
//!
//! # From R
//!
//! | R input | Read as |
//! |---------|---------|
//! | `character` | `"p/q"` or `"p"`, reduced to lowest terms with a positive denominator |
//! | `integer`, whole `double` | `p/1` |
//! | `NA`, `NULL` | `None` for `Option<T>`, an error otherwise |
//!
//! A double that is not whole is refused: most fractions have no exact
//! double, so `1/3` typed in R no longer says which fraction was meant. Pass
//! it as `"1/3"`. A zero denominator and a fraction whose reduced form does
//! not fit the integer type are errors too.
//!
//! # Features
//!
//! Enable this module with the `num-rational` feature:
//!
//! ```toml
//! [dependencies]
//! miniextendr-api = { version = "0.1", features = ["num-rational"] }
//! ```
//!
//! # Example
//!
//! ```ignore
//! use miniextendr_api::{Ratio, miniextendr};
//!
//! #[miniextendr]
//! pub fn add_fractions(a: Ratio<i64>, b: Ratio<i64>) -> Ratio<i64> {
//!     a + b
//! }
//! ```
//!
//! In R, `add_fractions("1/3", "1/6")` gives `"1/2"`.

#[cfg(feature = "num-bigint")]
pub use num_rational::BigRational;
pub use num_rational::Ratio;

use crate::coerce::{Coerce, CoerceError, TryCoerce};
use crate::exact_numbers::exact_number;
use crate::from_r::ParseRStr;
#[cfg(feature = "num-bigint")]
use num_bigint::{BigInt, Sign};
use std::num::IntErrorKind;

/// Why an R double is no fraction.
///
/// [`CoerceError`] with the advice a fractional double needs: its message
/// names the text form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FractionError(pub CoerceError);

impl std::fmt::Display for FractionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            CoerceError::PrecisionLoss => {
                f.write_str("not a whole number, write a fraction as text such as \"1/3\"")
            }
            other => other.fmt(f),
        }
    }
}

impl std::error::Error for FractionError {}

/// The reason a text that is no fraction gives.
const FORM: &str = "expected \"p/q\" or \"p\" with whole numbers";
/// The reason `"p/0"` gives.
const ZERO_DENOMINATOR: &str = "zero denominator";

// region: Ratio<i32> and Ratio<i64>

/// The conversions of `Ratio` over a primitive integer.
///
/// Reducing in the type itself overflows on its least value, which has no
/// positive counterpart: `Ratio::new` panics in a debug build and gives a wrong
/// fraction in a release build. So text is reduced in the next wider type, and
/// a result that does not fit is out of range.
macro_rules! primitive_fraction {
    ($int:ty, $wide:ty) => {
        impl Coerce<Ratio<$int>> for i32 {
            #[inline]
            fn coerce(self) -> Ratio<$int> {
                Ratio::from_integer(self.into())
            }
        }

        impl TryCoerce<Ratio<$int>> for f64 {
            type Error = FractionError;

            #[inline]
            fn try_coerce(self) -> Result<Ratio<$int>, FractionError> {
                let whole: i64 = self.try_coerce().map_err(FractionError)?;
                whole
                    .try_into()
                    .map(Ratio::from_integer)
                    .map_err(|_| FractionError(CoerceError::Overflow))
            }
        }

        impl ParseRStr for Ratio<$int> {
            const LABEL: &'static str = "fraction";

            fn parse_r_str(s: &str) -> Result<Self, impl std::fmt::Display> {
                let (p, q) = s.split_once('/').unwrap_or((s, "1"));
                let integer = |text: &str| {
                    text.parse::<$int>().map_err(|e| match e.kind() {
                        IntErrorKind::PosOverflow | IntErrorKind::NegOverflow => {
                            CoerceError::Overflow.to_string()
                        }
                        _ => FORM.to_string(),
                    })
                };
                let (p, q) = (integer(p)?, integer(q)?);
                if q == 0 {
                    return Err(ZERO_DENOMINATOR.to_string());
                }
                let (p, q) = Ratio::<$wide>::new(p.into(), q.into()).into();
                match (p.try_into(), q.try_into()) {
                    (Ok(p), Ok(q)) => Ok(Ratio::new_raw(p, q)),
                    _ => Err(CoerceError::Overflow.to_string()),
                }
            }
        }

        exact_number!(
            Ratio<$int>,
            "a single whole number or \"p/q\" string",
            "integer, whole-number numeric or \"p/q\" character"
        );
    };
}

primitive_fraction!(i32, i64);
primitive_fraction!(i64, i128);

// endregion

// region: Ratio<BigInt>

#[cfg(feature = "num-bigint")]
impl Coerce<BigRational> for i32 {
    #[inline]
    fn coerce(self) -> BigRational {
        Ratio::from_integer(self.into())
    }
}

#[cfg(feature = "num-bigint")]
impl TryCoerce<BigRational> for f64 {
    type Error = FractionError;

    #[inline]
    fn try_coerce(self) -> Result<BigRational, FractionError> {
        TryCoerce::<BigInt>::try_coerce(self)
            .map(Ratio::from_integer)
            .map_err(FractionError)
    }
}

#[cfg(feature = "num-bigint")]
impl ParseRStr for BigRational {
    const LABEL: &'static str = "fraction";

    fn parse_r_str(s: &str) -> Result<Self, impl std::fmt::Display> {
        let (p, q) = s.split_once('/').unwrap_or((s, "1"));
        let (Ok(p), Ok(q)) = (p.parse::<BigInt>(), q.parse::<BigInt>()) else {
            return Err(FORM);
        };
        if q.sign() == Sign::NoSign {
            return Err(ZERO_DENOMINATOR);
        }
        Ok(Ratio::new(p, q))
    }
}

#[cfg(feature = "num-bigint")]
exact_number!(
    BigRational,
    "a single whole number or \"p/q\" string",
    "integer, whole-number numeric or \"p/q\" character"
);

// endregion

#[cfg(test)]
mod tests;
