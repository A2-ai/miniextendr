//! Integration with the `num-bigint` crate.
//!
//! Provides conversions between R character vectors and `BigInt` / `BigUint`.
//!
//! # Features
//!
//! Enable this module with the `num-bigint` feature:
//!
//! ```toml
//! [dependencies]
//! miniextendr-api = { version = "0.1", features = ["num-bigint"] }
//! ```

pub use num_bigint::{BigInt, BigUint};
use num_bigint::{ToBigInt, ToBigUint};
use num_integer::{Integer, Roots};

use crate::coerce::{Coerce, CoerceError, TryCoerce};
use crate::into_r::into_r_infallible;
use std::str::FromStr;

// region: Coerce/TryCoerce impls for BigInt and BigUint

/// `i32` → `BigInt`: lossless
impl Coerce<BigInt> for i32 {
    #[inline(always)]
    fn coerce(self) -> BigInt {
        BigInt::from(self)
    }
}

/// `i64` → `BigInt`: lossless
impl Coerce<BigInt> for i64 {
    #[inline(always)]
    fn coerce(self) -> BigInt {
        BigInt::from(self)
    }
}

/// `u32` → `BigUint`: lossless
impl Coerce<BigUint> for u32 {
    #[inline(always)]
    fn coerce(self) -> BigUint {
        BigUint::from(self)
    }
}

/// `u64` → `BigUint`: lossless
impl Coerce<BigUint> for u64 {
    #[inline(always)]
    fn coerce(self) -> BigUint {
        BigUint::from(self)
    }
}

/// `f64` → `BigInt`: fallible, must be integer value (no fraction) and not NaN/Inf
impl TryCoerce<BigInt> for f64 {
    type Error = CoerceError;

    #[inline]
    fn try_coerce(self) -> Result<BigInt, CoerceError> {
        if self.is_nan() {
            return Err(CoerceError::NaN);
        }
        if self.is_infinite() {
            return Err(CoerceError::Overflow);
        }
        if self.fract() != 0.0 {
            return Err(CoerceError::PrecisionLoss);
        }
        self.to_bigint().ok_or(CoerceError::Overflow)
    }
}

/// `f64` → `BigUint`: fallible, must be non-negative integer (no fraction, not NaN/Inf)
impl TryCoerce<BigUint> for f64 {
    type Error = CoerceError;

    #[inline]
    fn try_coerce(self) -> Result<BigUint, CoerceError> {
        if self.is_nan() {
            return Err(CoerceError::NaN);
        }
        if self.is_infinite() {
            return Err(CoerceError::Overflow);
        }
        if self < 0.0 {
            return Err(CoerceError::Overflow);
        }
        if self.fract() != 0.0 {
            return Err(CoerceError::PrecisionLoss);
        }
        self.to_biguint().ok_or(CoerceError::Overflow)
    }
}

/// `BigInt` → `i32`: fallible, may not fit. `i32::MIN` is R's
/// `NA_integer_`, so it is out of range (#1675).
impl TryCoerce<i32> for BigInt {
    type Error = CoerceError;

    #[inline]
    fn try_coerce(self) -> Result<i32, CoerceError> {
        match i32::try_from(self) {
            Ok(value) if value != i32::MIN => Ok(value),
            _ => Err(CoerceError::Overflow),
        }
    }
}

/// `BigInt` → `i64`: fallible, may not fit
impl TryCoerce<i64> for BigInt {
    type Error = CoerceError;

    #[inline]
    fn try_coerce(self) -> Result<i64, CoerceError> {
        use num_bigint::TryFromBigIntError;
        i64::try_from(self).map_err(|_: TryFromBigIntError<BigInt>| CoerceError::Overflow)
    }
}

/// `BigUint` → `u32`: fallible, may not fit
impl TryCoerce<u32> for BigUint {
    type Error = CoerceError;

    #[inline]
    fn try_coerce(self) -> Result<u32, CoerceError> {
        use num_bigint::TryFromBigIntError;
        u32::try_from(self).map_err(|_: TryFromBigIntError<BigUint>| CoerceError::Overflow)
    }
}

/// `BigUint` → `u64`: fallible, may not fit
impl TryCoerce<u64> for BigUint {
    type Error = CoerceError;

    #[inline]
    fn try_coerce(self) -> Result<u64, CoerceError> {
        use num_bigint::TryFromBigIntError;
        u64::try_from(self).map_err(|_: TryFromBigIntError<BigUint>| CoerceError::Overflow)
    }
}

/// `BigInt` → `f64`: fallible, may lose precision for large values
impl TryCoerce<f64> for BigInt {
    type Error = CoerceError;

    #[inline]
    fn try_coerce(self) -> Result<f64, CoerceError> {
        // Check if value is within f64's exact integer representation range (2^53)
        const MAX_SAFE: i64 = 1 << 53;
        const MIN_SAFE: i64 = -(1 << 53);

        // Try to fit in i64 first for the range check
        if let Ok(i) = i64::try_from(self.clone())
            && (MIN_SAFE..=MAX_SAFE).contains(&i)
        {
            return Ok(i as f64);
        }

        // For larger values, convert and check round-trip
        let f = self
            .to_string()
            .parse::<f64>()
            .map_err(|_| CoerceError::Overflow)?;
        let roundtrip = BigInt::from_str(&format!("{:.0}", f));
        if let Ok(rt) = roundtrip
            && rt == self
        {
            return Ok(f);
        }
        Err(CoerceError::PrecisionLoss)
    }
}

crate::try_from_sexp_via_str_parse!(BigInt, "BigInt", |s| BigInt::from_str(s));
crate::try_from_sexp_via_str_parse!(BigUint, "BigUint", |s| BigUint::from_str(s));

into_r_infallible!(BigInt, |this| this.to_string().into_sexp());
into_r_infallible!(BigUint, |this| this.to_string().into_sexp());
into_r_infallible!(Option<BigInt>, |this| this
    .map(|v| v.to_string())
    .into_sexp());
into_r_infallible!(Option<BigUint>, |this| this
    .map(|v| v.to_string())
    .into_sexp());
into_r_infallible!(Vec<BigInt>, |this| this
    .into_iter()
    .map(|v| v.to_string())
    .collect::<Vec<_>>()
    .into_sexp());
into_r_infallible!(Vec<BigUint>, |this| this
    .into_iter()
    .map(|v| v.to_string())
    .collect::<Vec<_>>()
    .into_sexp());
into_r_infallible!(Vec<Option<BigInt>>, |this| this
    .into_iter()
    .map(|v| v.map(|val| val.to_string()))
    .collect::<Vec<_>>()
    .into_sexp());
into_r_infallible!(Vec<Option<BigUint>>, |this| this
    .into_iter()
    .map(|v| v.map(|val| val.to_string()))
    .collect::<Vec<_>>()
    .into_sexp());
// endregion

// region: RBigIntOps adapter trait

use num_bigint::Sign;

fn checked_integer_root<T: Roots>(value: &T, degree: u32) -> Result<T, String> {
    if degree == 0 {
        return Err("root degree must be positive".to_string());
    }
    if degree.is_even() && value < &T::zero() {
        return Err("cannot take an even root of a negative integer".to_string());
    }
    Ok(value.nth_root(degree))
}

/// Adapter trait for [`BigInt`] operations.
///
/// Provides arbitrary-precision integer arithmetic.
/// Automatically implemented for `num_bigint::BigInt`.
///
/// # Example
///
/// ```
/// use miniextendr_api::num_bigint_impl::{BigInt, RBigIntOps};
///
/// let number = BigInt::from(1_u8) << 80_u32;
/// assert_eq!(number.as_string(), "1208925819614629174706176");
/// ```
pub trait RBigIntOps {
    /// Convert to string representation.
    fn as_string(&self) -> String;

    /// Check if zero.
    fn is_zero(&self) -> bool;

    /// Check if positive (> 0).
    fn is_positive(&self) -> bool;

    /// Check if negative (< 0).
    fn is_negative(&self) -> bool;

    /// Get the sign as an integer: -1, 0, or 1.
    fn sign(&self) -> i32;

    /// Get the number of bits needed to represent this number.
    fn bit_length(&self) -> i64;

    /// Get the absolute value.
    fn abs(&self) -> BigInt;

    /// Negate the value.
    fn neg(&self) -> BigInt;

    /// Add another BigInt (passed as string).
    fn add_str(&self, other: &str) -> Result<BigInt, String>;

    /// Subtract another BigInt (passed as string).
    fn sub_str(&self, other: &str) -> Result<BigInt, String>;

    /// Multiply by another BigInt (passed as string).
    fn mul_str(&self, other: &str) -> Result<BigInt, String>;

    /// Divide by another BigInt (passed as string).
    fn div_str(&self, other: &str) -> Result<BigInt, String>;

    /// Remainder after division (passed as string).
    fn rem_str(&self, other: &str) -> Result<BigInt, String>;

    /// Raise to a power (u32 exponent).
    fn pow(&self, exp: u32) -> BigInt;

    /// Get the greatest common divisor with another BigInt.
    fn gcd_str(&self, other: &str) -> Result<BigInt, String>;

    /// Get the nonnegative least common multiple, or zero if either input is zero.
    fn lcm_str(&self, other: &str) -> Result<BigInt, String>;

    /// Return `(gcd, x, y)` with `self * x + other * y == gcd` and `gcd >= 0`.
    fn extended_gcd_str(&self, other: &str) -> Result<(BigInt, BigInt, BigInt), String>;

    /// Take the integer root of positive degree, rounding toward zero.
    /// A negative integer requires an odd degree.
    fn integer_root(&self, degree: u32) -> Result<BigInt, String>;

    /// Compute `choose(self, k)` exactly for a nonnegative decimal integer `k`.
    /// Negative upper arguments use the generalized binomial coefficient.
    fn binomial_str(&self, k: &str) -> Result<BigInt, String>;

    /// Convert to bytes (big-endian).
    fn to_bytes_be(&self) -> Vec<u8>;

    /// Convert to bytes (little-endian).
    fn to_bytes_le(&self) -> Vec<u8>;
}

impl RBigIntOps for BigInt {
    fn as_string(&self) -> String {
        ToString::to_string(self)
    }

    fn is_zero(&self) -> bool {
        BigInt::sign(self) == Sign::NoSign
    }

    fn is_positive(&self) -> bool {
        BigInt::sign(self) == Sign::Plus
    }

    fn is_negative(&self) -> bool {
        BigInt::sign(self) == Sign::Minus
    }

    fn sign(&self) -> i32 {
        match BigInt::sign(self) {
            Sign::Minus => -1,
            Sign::NoSign => 0,
            Sign::Plus => 1,
        }
    }

    fn bit_length(&self) -> i64 {
        self.bits() as i64
    }

    fn abs(&self) -> BigInt {
        if BigInt::sign(self) == Sign::Minus {
            -self.clone()
        } else {
            self.clone()
        }
    }

    fn neg(&self) -> BigInt {
        -self.clone()
    }

    fn add_str(&self, other: &str) -> Result<BigInt, String> {
        let other = BigInt::from_str(other).map_err(|e| e.to_string())?;
        Ok(self + other)
    }

    fn sub_str(&self, other: &str) -> Result<BigInt, String> {
        let other = BigInt::from_str(other).map_err(|e| e.to_string())?;
        Ok(self - other)
    }

    fn mul_str(&self, other: &str) -> Result<BigInt, String> {
        let other = BigInt::from_str(other).map_err(|e| e.to_string())?;
        Ok(self * other)
    }

    fn div_str(&self, other: &str) -> Result<BigInt, String> {
        let other = BigInt::from_str(other).map_err(|e| e.to_string())?;
        if other.sign() == Sign::NoSign {
            return Err("division by zero".to_string());
        }
        Ok(self / other)
    }

    fn rem_str(&self, other: &str) -> Result<BigInt, String> {
        let other = BigInt::from_str(other).map_err(|e| e.to_string())?;
        if other.sign() == Sign::NoSign {
            return Err("division by zero".to_string());
        }
        Ok(self % other)
    }

    fn pow(&self, exp: u32) -> BigInt {
        num_bigint::BigInt::pow(self, exp)
    }

    fn gcd_str(&self, other: &str) -> Result<BigInt, String> {
        let other = BigInt::from_str(other).map_err(|e| e.to_string())?;
        Ok(self.gcd(&other))
    }

    fn lcm_str(&self, other: &str) -> Result<BigInt, String> {
        let other = BigInt::from_str(other).map_err(|e| e.to_string())?;
        Ok(self.lcm(&other))
    }

    fn extended_gcd_str(&self, other: &str) -> Result<(BigInt, BigInt, BigInt), String> {
        let other = BigInt::from_str(other).map_err(|e| e.to_string())?;
        let result = self.extended_gcd(&other);
        Ok((result.gcd, result.x, result.y))
    }

    fn integer_root(&self, degree: u32) -> Result<BigInt, String> {
        checked_integer_root(self, degree)
    }

    fn binomial_str(&self, k: &str) -> Result<BigInt, String> {
        let k = BigUint::from_str(k).map_err(|e| e.to_string())?;
        if self.sign() == Sign::Minus {
            // choose(-n, k) = (-1)^k * choose(n + k - 1, k)
            let sign = if k.is_odd() { Sign::Minus } else { Sign::Plus };
            let result = num_integer::binomial(self.magnitude() + &k - 1u32, k);
            return Ok(BigInt::from_biguint(sign, result));
        }
        Ok(num_integer::binomial(self.clone(), BigInt::from(k)))
    }

    fn to_bytes_be(&self) -> Vec<u8> {
        let (_, bytes) = self.to_bytes_be();
        bytes
    }

    fn to_bytes_le(&self) -> Vec<u8> {
        let (_, bytes) = self.to_bytes_le();
        bytes
    }
}
// endregion

// region: RBigUintOps adapter trait

/// Adapter trait for [`BigUint`] operations.
///
/// Provides arbitrary-precision unsigned integer arithmetic.
/// Automatically implemented for `num_bigint::BigUint`.
///
/// ```
/// use miniextendr_api::num_bigint_impl::{BigUint, RBigUintOps};
///
/// let n = BigUint::from(1_u8) << 80_u32;
/// assert_eq!(n.as_string(), "1208925819614629174706176");
/// ```
pub trait RBigUintOps {
    /// Convert to string representation.
    fn as_string(&self) -> String;

    /// Check if zero.
    fn is_zero(&self) -> bool;

    /// Check if this is one.
    fn is_one(&self) -> bool;

    /// Get the number of bits needed to represent this number.
    fn bit_length(&self) -> i64;

    /// Add another BigUint (passed as string).
    fn add_str(&self, other: &str) -> Result<BigUint, String>;

    /// Subtract another BigUint (passed as string). Returns error if result would be negative.
    fn sub_str(&self, other: &str) -> Result<BigUint, String>;

    /// Multiply by another BigUint (passed as string).
    fn mul_str(&self, other: &str) -> Result<BigUint, String>;

    /// Divide by another BigUint (passed as string).
    fn div_str(&self, other: &str) -> Result<BigUint, String>;

    /// Remainder after division (passed as string).
    fn rem_str(&self, other: &str) -> Result<BigUint, String>;

    /// Raise to a power (u32 exponent).
    fn pow(&self, exp: u32) -> BigUint;

    /// Get the greatest common divisor with another BigUint.
    fn gcd_str(&self, other: &str) -> Result<BigUint, String>;

    /// Get the least common multiple, or zero if either input is zero.
    fn lcm_str(&self, other: &str) -> Result<BigUint, String>;

    /// Return `(gcd, x, y)` with `self * x + other * y == gcd`.
    /// The coefficients can be negative even though the inputs are unsigned.
    fn extended_gcd_str(&self, other: &str) -> Result<(BigInt, BigInt, BigInt), String>;

    /// Take the integer root of positive degree, rounding down.
    fn integer_root(&self, degree: u32) -> Result<BigUint, String>;

    /// Compute `choose(self, k)` exactly for a nonnegative decimal integer `k`.
    /// Return zero when `k` exceeds `self`.
    fn binomial_str(&self, k: &str) -> Result<BigUint, String>;

    /// Convert to bytes (big-endian).
    fn to_bytes_be(&self) -> Vec<u8>;

    /// Convert to bytes (little-endian).
    fn to_bytes_le(&self) -> Vec<u8>;
}

impl RBigUintOps for BigUint {
    fn as_string(&self) -> String {
        ToString::to_string(self)
    }

    fn is_zero(&self) -> bool {
        use num_bigint::ToBigUint;
        *self == 0u32.to_biguint().expect("0 is always a valid BigUint")
    }

    fn is_one(&self) -> bool {
        use num_bigint::ToBigUint;
        *self == 1u32.to_biguint().expect("1 is always a valid BigUint")
    }

    fn bit_length(&self) -> i64 {
        self.bits() as i64
    }

    fn add_str(&self, other: &str) -> Result<BigUint, String> {
        let other = BigUint::from_str(other).map_err(|e| e.to_string())?;
        Ok(self + other)
    }

    fn sub_str(&self, other: &str) -> Result<BigUint, String> {
        let other = BigUint::from_str(other).map_err(|e| e.to_string())?;
        if self < &other {
            return Err("subtraction would result in negative number".to_string());
        }
        Ok(self - other)
    }

    fn mul_str(&self, other: &str) -> Result<BigUint, String> {
        let other = BigUint::from_str(other).map_err(|e| e.to_string())?;
        Ok(self * other)
    }

    fn div_str(&self, other: &str) -> Result<BigUint, String> {
        use num_bigint::ToBigUint;
        let other = BigUint::from_str(other).map_err(|e| e.to_string())?;
        if other == 0u32.to_biguint().expect("0 is always a valid BigUint") {
            return Err("division by zero".to_string());
        }
        Ok(self / other)
    }

    fn rem_str(&self, other: &str) -> Result<BigUint, String> {
        use num_bigint::ToBigUint;
        let other = BigUint::from_str(other).map_err(|e| e.to_string())?;
        if other == 0u32.to_biguint().expect("0 is always a valid BigUint") {
            return Err("division by zero".to_string());
        }
        Ok(self % other)
    }

    fn pow(&self, exp: u32) -> BigUint {
        num_bigint::BigUint::pow(self, exp)
    }

    fn gcd_str(&self, other: &str) -> Result<BigUint, String> {
        let other = BigUint::from_str(other).map_err(|e| e.to_string())?;
        Ok(self.gcd(&other))
    }

    fn lcm_str(&self, other: &str) -> Result<BigUint, String> {
        let other = BigUint::from_str(other).map_err(|e| e.to_string())?;
        Ok(self.lcm(&other))
    }

    fn extended_gcd_str(&self, other: &str) -> Result<(BigInt, BigInt, BigInt), String> {
        let other = BigUint::from_str(other).map_err(|e| e.to_string())?;
        // The intermediate Bézout coefficients also need signed arithmetic.
        let result = BigInt::from(self.clone()).extended_gcd(&BigInt::from(other));
        Ok((result.gcd, result.x, result.y))
    }

    fn integer_root(&self, degree: u32) -> Result<BigUint, String> {
        checked_integer_root(self, degree)
    }

    fn binomial_str(&self, k: &str) -> Result<BigUint, String> {
        let k = BigUint::from_str(k).map_err(|e| e.to_string())?;
        Ok(num_integer::binomial(self.clone(), k))
    }

    fn to_bytes_be(&self) -> Vec<u8> {
        BigUint::to_bytes_be(self)
    }

    fn to_bytes_le(&self) -> Vec<u8> {
        BigUint::to_bytes_le(self)
    }
}
// endregion

// region: RBigIntBitOps adapter trait

/// Adapter trait for [`BigInt`] bitwise operations.
///
/// Provides bitwise operations on arbitrary-precision integers.
/// Note: Bitwise operations on negative BigInt use two's complement representation.
///
/// # Example
///
/// ```
/// use miniextendr_api::num_bigint_impl::{BigInt, RBigIntBitOps};
///
/// let number = BigInt::from(255);
/// assert_eq!(number.bit_and_str("15").unwrap(), BigInt::from(15));
/// ```
pub trait RBigIntBitOps {
    /// Bitwise AND with another BigInt (passed as string).
    fn bit_and_str(&self, other: &str) -> Result<BigInt, String>;

    /// Bitwise OR with another BigInt (passed as string).
    fn bit_or_str(&self, other: &str) -> Result<BigInt, String>;

    /// Bitwise XOR with another BigInt (passed as string).
    fn bit_xor_str(&self, other: &str) -> Result<BigInt, String>;

    /// Bitwise NOT (two's complement).
    fn bit_not(&self) -> BigInt;

    /// Left shift by n bits.
    fn shl(&self, n: u32) -> BigInt;

    /// Right shift by n bits (arithmetic shift for signed).
    fn shr(&self, n: u32) -> BigInt;

    /// Count the number of set bits (ones) in the absolute value.
    fn count_ones(&self) -> i64;

    /// Count trailing zeros in the absolute value.
    fn trailing_zeros(&self) -> Option<i64>;

    /// Get bit at position n (0-indexed from LSB), using two's complement for negative values.
    fn bit(&self, n: u64) -> bool;

    /// Set bit at position n (0-indexed from LSB).
    fn set_bit(&self, n: u64) -> BigInt;

    /// Clear bit at position n (0-indexed from LSB).
    fn clear_bit(&self, n: u64) -> BigInt;
}

impl RBigIntBitOps for BigInt {
    fn bit_and_str(&self, other: &str) -> Result<BigInt, String> {
        let other = BigInt::from_str(other).map_err(|e| e.to_string())?;
        Ok(self & &other)
    }

    fn bit_or_str(&self, other: &str) -> Result<BigInt, String> {
        let other = BigInt::from_str(other).map_err(|e| e.to_string())?;
        Ok(self | &other)
    }

    fn bit_xor_str(&self, other: &str) -> Result<BigInt, String> {
        let other = BigInt::from_str(other).map_err(|e| e.to_string())?;
        Ok(self ^ &other)
    }

    fn bit_not(&self) -> BigInt {
        !self.clone()
    }

    fn shl(&self, n: u32) -> BigInt {
        self << n
    }

    fn shr(&self, n: u32) -> BigInt {
        self >> n
    }

    fn count_ones(&self) -> i64 {
        i64::try_from(BigUint::count_ones(self.magnitude())).expect("bit count exceeds i64")
    }

    fn trailing_zeros(&self) -> Option<i64> {
        BigInt::trailing_zeros(self)
            .map(|zeros| i64::try_from(zeros).expect("bit count exceeds i64"))
    }

    fn bit(&self, n: u64) -> bool {
        BigInt::bit(self, n)
    }

    fn set_bit(&self, n: u64) -> BigInt {
        self | (BigInt::from(1) << n)
    }

    fn clear_bit(&self, n: u64) -> BigInt {
        self & !(BigInt::from(1) << n)
    }
}

/// Adapter trait for [`BigUint`] bitwise operations.
///
/// Provides bitwise operations on arbitrary-precision unsigned integers.
///
/// ```
/// use miniextendr_api::num_bigint_impl::{BigUint, RBigUintBitOps};
///
/// let n = BigUint::from(12_u32);
/// assert_eq!(n.bit_and_str("6").unwrap(), BigUint::from(4_u32));
/// ```
pub trait RBigUintBitOps {
    /// Bitwise AND with another BigUint (passed as string).
    fn bit_and_str(&self, other: &str) -> Result<BigUint, String>;

    /// Bitwise OR with another BigUint (passed as string).
    fn bit_or_str(&self, other: &str) -> Result<BigUint, String>;

    /// Bitwise XOR with another BigUint (passed as string).
    fn bit_xor_str(&self, other: &str) -> Result<BigUint, String>;

    /// Left shift by n bits.
    fn shl(&self, n: u32) -> BigUint;

    /// Right shift by n bits.
    fn shr(&self, n: u32) -> BigUint;

    /// Count the number of set bits (ones).
    fn count_ones(&self) -> i64;

    /// Count trailing zeros.
    fn trailing_zeros(&self) -> Option<i64>;

    /// Get bit at position n (0-indexed from LSB).
    fn bit(&self, n: u64) -> bool;

    /// Set bit at position n (0-indexed from LSB).
    fn set_bit(&self, n: u64) -> BigUint;

    /// Clear bit at position n (0-indexed from LSB).
    fn clear_bit(&self, n: u64) -> BigUint;
}

impl RBigUintBitOps for BigUint {
    fn bit_and_str(&self, other: &str) -> Result<BigUint, String> {
        let other = BigUint::from_str(other).map_err(|e| e.to_string())?;
        Ok(self & &other)
    }

    fn bit_or_str(&self, other: &str) -> Result<BigUint, String> {
        let other = BigUint::from_str(other).map_err(|e| e.to_string())?;
        Ok(self | &other)
    }

    fn bit_xor_str(&self, other: &str) -> Result<BigUint, String> {
        let other = BigUint::from_str(other).map_err(|e| e.to_string())?;
        Ok(self ^ &other)
    }

    fn shl(&self, n: u32) -> BigUint {
        self << n
    }

    fn shr(&self, n: u32) -> BigUint {
        self >> n
    }

    fn count_ones(&self) -> i64 {
        i64::try_from(BigUint::count_ones(self)).expect("bit count exceeds i64")
    }

    fn trailing_zeros(&self) -> Option<i64> {
        BigUint::trailing_zeros(self)
            .map(|zeros| i64::try_from(zeros).expect("bit count exceeds i64"))
    }

    fn bit(&self, n: u64) -> bool {
        BigUint::bit(self, n)
    }

    fn set_bit(&self, n: u64) -> BigUint {
        self | (BigUint::from(1u32) << n)
    }

    fn clear_bit(&self, n: u64) -> BigUint {
        // BigUint doesn't have NOT, so we compute it differently
        if !RBigUintBitOps::bit(self, n) {
            self.clone()
        } else {
            self ^ (BigUint::from(1u32) << n)
        }
    }
}

#[cfg(test)]
mod tests;
// endregion
