//! Factor support for enum ↔ R factor conversions.
//!
//! R factors are integer vectors with a `levels` attribute (character vector)
//! and a `class` attribute set to `"factor"`. The integer payload uses 1-based
//! indexing into the levels, with `NA_INTEGER` for missing values.
//!
//! # Usage
//!
//! ```ignore
//! use miniextendr_api::RFactor;
//!
//! #[derive(Copy, Clone, RFactor)]
//! enum Color { Red, Green, Blue }
//!
//! // Enum values convert to/from R factors automatically
//! #[miniextendr]
//! fn describe(c: Color) -> &'static str {
//!     match c {
//!         Color::Red => "red",
//!         Color::Green => "green",
//!         Color::Blue => "blue",
//!     }
//! }
//!
//! // So do their containers: a factor with the levels Red, Green, Blue.
//! #[miniextendr]
//! fn primaries() -> Vec<Color> {
//!     vec![Color::Red, Color::Green, Color::Blue]
//! }
//! ```

use std::ops::Deref;
use std::sync::OnceLock;

use crate::altrep_traits::NA_INTEGER;
use crate::from_r::{
    SexpError, SexpLengthError, SexpNaError, SexpTypeError, TryFromSexp, charsxp_to_cow_lossy,
};
use crate::gc_protect::OwnedProtect;
use crate::into_r::IntoR;
use crate::sys::Rf_allocVector;
use crate::{IsNA, SEXP, SEXPTYPE, SexpExt};

// region: Cached "factor" class STRSXP

static FACTOR_CLASS: OnceLock<SEXP> = OnceLock::new();

pub(crate) fn factor_class_sexp() -> SEXP {
    *FACTOR_CLASS.get_or_init(|| build_levels_sexp_cached(&["factor"]))
}
// endregion

// region: RFactor trait

/// Trait for mapping Rust enums to R factors.
///
/// Typically implemented via `#[derive(RFactor)]` for C-style enums.
/// The derive macro also generates `IntoR` and `TryFromSexp` implementations,
/// and makes the containers convert as the enum does (#2365): `Vec<T>`,
/// `Box<[T]>`, `[T; N]`, `Option<T>` and `Vec<Option<T>>` read and write a
/// factor of the type's levels (`NA` for `None`).
///
/// When implementing both traits by hand, put
/// [`#[as_factor]`](crate::as_factor) on `impl MatchArg for T`
/// for those same scalar and container conversions. Without it, `Vec<T>`
/// returns a character vector of the choices by default. [`FactorVec`] and
/// [`FactorOptionVec`] let individual functions return factors either way.
pub trait RFactor: crate::match_arg::MatchArg {
    /// Convert variant to 1-based level index.
    fn to_level_index(&self) -> i32;

    /// Convert 1-based level index to variant, or `None` if out of range.
    fn from_level_index(idx: i32) -> Option<Self>;
}
// endregion

// region: Core building functions

/// Build a levels STRSXP of UTF-8 CHARSXPs.
///
/// Level names are not interned as R symbols, so names built from data stay
/// collectable. The returned STRSXP is NOT protected - caller must protect or
/// preserve it.
///
/// # Panics
///
/// If a level name contains a null byte.
pub fn build_levels_sexp(levels: &[&str]) -> SEXP {
    build_levels_sexp_protected(levels).get()
}

/// Keep the container rooted while each level's CHARSXP is allocated.
fn build_levels_sexp_protected(levels: &[&str]) -> OwnedProtect {
    // `Rf_mkCharLenCE` raises an R error on an embedded nul, which would
    // longjmp over the container's protection.
    if levels.iter().any(|level| level.as_bytes().contains(&0)) {
        panic!("level name contains null byte");
    }
    let len = isize::try_from(levels.len()).expect("a slice of strings fits in isize");
    unsafe {
        let sexp = OwnedProtect::new(Rf_allocVector(SEXPTYPE::STRSXP, len));
        for (i, level) in (0..len).zip(levels) {
            // A new CHARSXP is unrooted until it is stored in the protected
            // container. R's CHARSXP cache shares repeated names.
            sexp.set_string_elt(i, SEXP::charsxp(level));
        }
        sexp
    }
}

/// Build a levels STRSXP and preserve it permanently (for caching).
pub fn build_levels_sexp_cached(levels: &[&str]) -> SEXP {
    unsafe {
        let sexp = build_levels_sexp_protected(levels);
        crate::sys::R_PreserveObject(sexp.get());
        sexp.get()
    }
}

/// Build a factor SEXP from indices and a levels STRSXP.
///
/// The levels and payload are rooted during construction; the returned SEXP
/// must be protected or returned to R.
pub fn build_factor(indices: &[i32], levels: SEXP) -> SEXP {
    let levels = unsafe { OwnedProtect::new(levels) };
    encode_factor(indices, &levels, |&code| code)
}

/// The input slice fixes the exact output length. Write straight into the
/// final integer vector, even for nullable columns and non-Copy enums.
fn encode_factor<T>(values: &[T], levels: &OwnedProtect, code: impl Fn(&T) -> i32) -> SEXP {
    unsafe {
        let (sexp, dst) = crate::into_r::alloc_r_vector::<i32>(values.len());
        // A hand-written encoder may itself allocate or reenter R. The
        // payload is rooted, but unpublished until every slot is initialized.
        let sexp = OwnedProtect::new(sexp);
        for (slot, value) in dst.iter_mut().zip(values) {
            slot.write(code(value));
        }
        sexp.set_levels(levels.get());
        sexp.set_class(factor_class_sexp());
        sexp.get()
    }
}

/// Build a factor SEXP from indices and level names in a single call.
///
/// Keeps the levels STRSXP rooted from allocation through the final fill,
/// so callers don't need to manage
/// the levels protection themselves. The returned factor SEXP is **not**
/// protected — caller must protect or return it.
///
/// This is the recommended path for one-shot factor construction; for
/// repeated calls with the same levels prefer caching via
/// [`build_levels_sexp_cached`] (no protection needed because the cached
/// SEXP is on R's precious list).
///
/// The levels container roots its strings; the container and the factor
/// payload are rooted while being built.
pub fn build_factor_with_levels(indices: &[i32], level_names: &[&str]) -> SEXP {
    let levels = build_levels_sexp_protected(level_names);
    encode_factor(indices, &levels, |&code| code)
}
// endregion

// region: Validation helper

/// Validate that a factor has the expected levels.
pub(crate) fn validate_factor_levels(sexp: SEXP, expected: &[&str]) -> Result<(), SexpError> {
    if !sexp.is_factor() {
        return Err(SexpError::InvalidValue("expected a factor".into()));
    }

    // An ALTREP label callback can detach the levels it is reading.
    let levels = unsafe { OwnedProtect::new(sexp.get_levels()) };
    if levels.type_of() != SEXPTYPE::STRSXP {
        return Err(SexpError::InvalidValue("levels is not STRSXP".into()));
    }

    let n = levels.len();
    if n != expected.len() {
        return Err(SexpError::InvalidValue(format!(
            "expected {} levels, got {}",
            expected.len(),
            n
        )));
    }

    let lazy = levels.is_altrep();
    for (i, exp) in expected.iter().enumerate() {
        let charsxp = levels.string_elt(isize::try_from(i).expect("index below XLENGTH"));
        let _child = lazy.then(|| unsafe { OwnedProtect::new(charsxp) });
        let actual = unsafe { charsxp_to_cow_lossy(charsxp) };
        if actual != *exp {
            return Err(SexpError::InvalidValue(format!(
                "level {}: expected '{}', got '{}'",
                i + 1,
                exp,
                actual
            )));
        }
    }

    Ok(())
}
// endregion

/// Read the underlying integers of a factor or integer vector, with
/// `NA_integer_` mapped to `None`. Factor codes are one-based. This copies
/// the stored codes without consulting or validating the levels.
///
/// Use this when the levels come from the data and their order matters.
/// For a fixed set of levels, derive [`RFactor`] instead. Ordinary
/// `Vec<i32>` and `Vec<Option<i32>>` arguments continue to reject factors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactorCodes(pub Vec<Option<i32>>);

impl TryFromSexp for FactorCodes {
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let actual = sexp.type_of();
        if actual != SEXPTYPE::INTSXP {
            return Err(SexpTypeError {
                expected: SEXPTYPE::INTSXP,
                actual,
            }
            .into());
        }
        // Physical codes need no level validation. For ordinary storage the
        // copy invokes no callbacks and the slice never escapes.
        if !sexp.is_altrep() {
            let codes = unsafe { sexp.as_slice::<i32>() };
            return Ok(Self(
                codes
                    .iter()
                    .map(|&code| (!code.is_na()).then_some(code))
                    .collect(),
            ));
        }
        let _root = unsafe { OwnedProtect::new(sexp) };
        let len = unsafe { crate::unwind_protect::call_r_callback(|| sexp.len())? };
        crate::rvector::decode_blocks(sexp, 0..len, 1, |code: i32| {
            Ok((!code.is_na()).then_some(code))
        })
        .map(Self)
    }
}

// region: Conversion helpers (used by derive macro)

/// Decode only after the ordered level set was checked at admission.
pub(crate) fn decode_code<T>(
    code: i32,
    decode: fn(i32) -> Option<T>,
) -> Result<Option<T>, SexpError> {
    if code.is_na() {
        return Ok(None);
    }
    decode(code)
        .map(Some)
        .ok_or_else(|| SexpError::InvalidValue(format!("code {code} is not a level of the factor")))
}

pub(crate) fn required_code<T>(code: i32, decode: fn(i32) -> Option<T>) -> Result<T, SexpError> {
    decode_code(code, decode)?.ok_or_else(|| {
        SexpNaError {
            sexp_type: SEXPTYPE::INTSXP,
        }
        .into()
    })
}

/// Read a length-one factor of `T`: its value, or `None` for `NA`.
fn factor_scalar_from_sexp<T: RFactor>(sexp: SEXP) -> Result<Option<T>, SexpError> {
    let _root = unsafe { OwnedProtect::new(sexp) };
    // Class and level attributes may themselves be lazy, even for an
    // ordinary integer vector. Finish all R calls before decoding the enum.
    let code = unsafe {
        crate::unwind_protect::call_r_callback(|| {
            validate_factor_levels(sexp, T::CHOICES)?;
            let len = sexp.len();
            if len != 1 {
                return Err(SexpError::from(SexpLengthError {
                    expected: 1,
                    actual: len,
                }));
            }
            Ok(sexp.integer_elt(0))
        })??
    };
    decode_code(code, T::from_level_index)
}

/// Convert an R factor SEXP to a single enum value.
#[inline]
pub fn factor_from_sexp<T: RFactor>(sexp: SEXP) -> Result<T, SexpError> {
    factor_scalar_from_sexp(sexp)?.ok_or_else(|| {
        SexpNaError {
            sexp_type: SEXPTYPE::INTSXP,
        }
        .into()
    })
}

// endregion

// region: Newtype wrappers (for orphan rule workaround)

/// Wrapper for `Vec<T: UnitEnumFactor>` enabling `IntoR`/`TryFromSexp`.
///
/// Accepts both `RFactor` types and unit-only `DataFrameRow` enums. Values are
/// moved during conversion; neither `Copy` nor `Clone` is required.
#[derive(Debug, Clone)]
pub struct FactorVec<T>(pub Vec<T>);

impl<T> FactorVec<T> {
    /// Wrap a `Vec<T>` so it can be converted to and from R factors.
    pub fn new(vec: Vec<T>) -> Self {
        Self(vec)
    }

    /// Extract the inner vector.
    pub fn into_inner(self) -> Vec<T> {
        self.0
    }
}

impl<T> From<Vec<T>> for FactorVec<T> {
    fn from(vec: Vec<T>) -> Self {
        Self(vec)
    }
}

impl<T> Deref for FactorVec<T> {
    type Target = Vec<T>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<T> std::ops::DerefMut for FactorVec<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl<T: UnitEnumFactor> IntoR for FactorVec<T> {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = true;
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        Ok(self.into_sexp())
    }
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        self.try_into_sexp()
    }
    fn into_sexp(self) -> SEXP {
        T::write_factor_column(&self.0)
    }
}

/// The array reader shares the vector's level validation and batched errors.
#[doc(hidden)]
pub fn factor_array_from_sexp<T: RFactor, const N: usize>(sexp: SEXP) -> Result<[T; N], SexpError> {
    crate::from_r::array_from_values(T::read_factor_column(sexp)?)
}

impl<T: UnitEnumFactor> TryFromSexp for FactorVec<T> {
    type Error = SexpError;
    const CHARACTER_ONLY: bool = true;
    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        T::read_factor_column(sexp).map(FactorVec)
    }
}

/// Wrapper for `Vec<Option<T: RFactor>>` with NA support.
#[derive(Debug, Clone)]
pub struct FactorOptionVec<T>(pub Vec<Option<T>>);

impl<T> FactorOptionVec<T> {
    /// Wrap a `Vec<Option<T>>` so it can be converted to and from R factors with NA support.
    pub fn new(vec: Vec<Option<T>>) -> Self {
        Self(vec)
    }

    /// Extract the inner vector.
    pub fn into_inner(self) -> Vec<Option<T>> {
        self.0
    }
}

impl<T> From<Vec<Option<T>>> for FactorOptionVec<T> {
    fn from(vec: Vec<Option<T>>) -> Self {
        Self(vec)
    }
}

impl<T> Deref for FactorOptionVec<T> {
    type Target = Vec<Option<T>>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<T> std::ops::DerefMut for FactorOptionVec<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

// Blanket: every RFactor type is also a UnitEnumFactor (provides IntoR for FactorOptionVec<T>).
impl<T: RFactor> UnitEnumFactor for T {
    const FACTOR_LEVELS: &'static [&'static str] = T::CHOICES;
    fn to_factor_index(&self) -> i32 {
        self.to_level_index()
    }
    fn from_factor_index(idx: i32) -> Option<Self> {
        T::from_level_index(idx)
    }
}

impl<T: UnitEnumFactor> TryFromSexp for FactorOptionVec<T> {
    type Error = SexpError;
    const CHARACTER_ONLY: bool = true;
    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        T::read_optional_factor_column(sexp).map(FactorOptionVec)
    }
}

// region: UnitEnumFactor — factor trait for DataFrameRow unit-only enums

/// Trait implemented by unit-only enums derived via `#[derive(DataFrameRow)]`.
///
/// Provides the level names and 1-based index needed to convert enum values
/// into R factor SEXPs. Unlike `RFactor`, this trait does **not** require
/// `MatchArg`, making it usable with `DataFrameRow`-derived types
/// that only need to participate as factor columns in data frames.
///
/// Implemented automatically by `#[derive(DataFrameRow)]` on unit-only enums.
/// The derive and the `FactorVec<T>` / `FactorOptionVec<T>` wrappers share
/// these column conversions.
///
/// # Safety contract
///
/// `to_factor_index` must return a value in `1..=FACTOR_LEVELS.len() as i32`
/// (or `NA_INTEGER` for missing) to produce a valid R factor SEXP.
pub trait UnitEnumFactor: Sized {
    /// Ordered level names (in the same order as the enum variants).
    const FACTOR_LEVELS: &'static [&'static str];

    /// Convert `self` to a 1-based R factor level index.
    fn to_factor_index(&self) -> i32;

    /// Inverse: 1-based level index → variant, or `None` if out of range.
    ///
    /// Used by the enum DataFrame reader to reconstruct unit-only enum values
    /// from an R factor column. The default blanket impl delegates to the
    /// underlying `RFactor::from_level_index`.
    fn from_factor_index(idx: i32) -> Option<Self>;

    /// Check the levels and report every missing or invalid code with its position.
    fn read_factor_column(sexp: SEXP) -> Result<Vec<Self>, SexpError> {
        let _root = unsafe { OwnedProtect::new(sexp) };
        let len = unsafe {
            crate::unwind_protect::call_r_callback(|| {
                validate_factor_levels(sexp, Self::FACTOR_LEVELS).map(|()| sexp.len())
            })??
        };
        crate::rvector::decode_blocks(sexp, 0..len, 1, |idx| {
            required_code(idx, Self::from_factor_index)
        })
    }

    /// Check the levels and all codes, preserving each missing value as `None`.
    fn read_optional_factor_column(sexp: SEXP) -> Result<Vec<Option<Self>>, SexpError> {
        let _root = unsafe { OwnedProtect::new(sexp) };
        let len = unsafe {
            crate::unwind_protect::call_r_callback(|| {
                validate_factor_levels(sexp, Self::FACTOR_LEVELS).map(|()| sexp.len())
            })??
        };
        crate::rvector::decode_blocks(sexp, 0..len, 1, |idx| {
            decode_code(idx, Self::from_factor_index)
        })
    }

    /// Encode a nullable column without cloning the levels' Rust values.
    fn write_optional_factor_column(values: &[Option<Self>]) -> SEXP {
        let levels = build_levels_sexp_protected(Self::FACTOR_LEVELS);
        encode_factor(values, &levels, |value| {
            value.as_ref().map_or(NA_INTEGER, Self::to_factor_index)
        })
    }

    /// Encode a borrowed column without cloning the levels' Rust values.
    fn write_factor_column(values: &[Self]) -> SEXP {
        let levels = build_levels_sexp_protected(Self::FACTOR_LEVELS);
        encode_factor(values, &levels, Self::to_factor_index)
    }
}

impl<T: UnitEnumFactor> IntoR for FactorOptionVec<T> {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = true;
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        Ok(self.into_sexp())
    }
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        self.try_into_sexp()
    }
    fn into_sexp(self) -> SEXP {
        T::write_optional_factor_column(&self.0)
    }
}
// endregion: UnitEnumFactor

// region: Containers of an RFactor enum (#2365)

/// The inner representation of the element impls generated by
/// `#[derive(RFactor)]` and [`#[as_factor]`](crate::as_factor).
///
/// The blankets in [`crate::newtype`] read `Vec<T>`, `Box<[T]>`, `Option<T>`
/// and `Vec<Option<T>>` through containers of `FactorValue<T>`. They write
/// `Option<T>` and `Vec<Option<T>>` the same way, mapping `None` to `NA`.
/// `Vec<T>` and `Box<[T]>` return factors through the `MatchArg` hook.
pub struct FactorValue<T>(pub T);

/// A factor of `T`'s levels; every `NA` and every code outside the levels
/// is reported, with its position.
impl<T: RFactor> TryFromSexp for Vec<FactorValue<T>> {
    type Error = SexpError;
    const CHARACTER_ONLY: bool = true;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        Ok(T::read_factor_column(sexp)?
            .into_iter()
            .map(FactorValue)
            .collect())
    }
}

/// `NULL` and a plain `NA` → `None`; otherwise a length-one factor of `T`'s
/// levels, whose `NA` is `None`.
impl<T: RFactor> TryFromSexp for Option<FactorValue<T>> {
    type Error = SexpError;
    const CHARACTER_ONLY: bool = true;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        if crate::from_r::is_null_or_plain_na(sexp) {
            return Ok(None);
        }
        Ok(factor_scalar_from_sexp::<T>(sexp)?.map(FactorValue))
    }
}

/// A factor of `T`'s levels, `NA` → `None`; every code outside the levels is
/// reported, with its position.
impl<T: RFactor> TryFromSexp for Vec<Option<FactorValue<T>>> {
    type Error = SexpError;
    const CHARACTER_ONLY: bool = true;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        Ok(T::read_optional_factor_column(sexp)?
            .into_iter()
            .map(|value| value.map(FactorValue))
            .collect())
    }
}

/// A length-one factor with all of `T`'s levels, even for an absent value.
impl<T: RFactor> IntoR for Option<FactorValue<T>> {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = true;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        let code = self.map_or(NA_INTEGER, |value| value.0.to_level_index());
        Ok(build_factor_with_levels(&[code], T::CHOICES))
    }
}

/// A factor of `T`'s levels, `None` → `NA`.
impl<T: RFactor> IntoR for Vec<Option<FactorValue<T>>> {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = true;
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(self.into_sexp())
    }
    unsafe fn try_into_sexp_unchecked(self) -> Result<SEXP, Self::Error> {
        self.try_into_sexp()
    }
    fn into_sexp(self) -> SEXP {
        let levels = build_levels_sexp_protected(T::CHOICES);
        encode_factor(&self, &levels, |value| {
            value
                .as_ref()
                .map_or(NA_INTEGER, |value| value.0.to_level_index())
        })
    }
}
// endregion

// region: Tests

#[cfg(test)]
mod tests;
// endregion
