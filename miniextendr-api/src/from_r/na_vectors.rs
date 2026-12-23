//! NA-aware vector conversions (`Vec<Option<T>>`, `Box<[Option<T>]>`).
//!
//! Maps R's NA values to `None` and non-NA values to `Some(v)`.
//! Covers native types (i32, f64, u8), logical (bool, Rboolean, RLogical),
//! string (`Option<String>`), complex (`Option<Rcomplex>`), and coerced
//! numeric types (`Option<i64>`, `Option<u64>`, etc.).
//!
//! # Tradeoff
//!
//! Native slots such as `i32` keep R's missing sentinel. A non-native
//! integer conversion rejects missing elements rather than turning the
//! sentinel into a number. Use `Option<T>` to distinguish them explicitly.
//!
//! Outbound counterpart: `Vec<Option<T>>` impls in [`crate::into_r`].

use crate::coerce::{Coerce, TryCoerce};
use crate::from_r::{
    SexpError, SexpNaError, TryFromSexp, coerce_value, from_numeric_vec_with, map_strsxp_with,
    numeric_slots, try_charsxp_to_str,
};
use crate::{IsNA, RLogical, Rboolean, SEXP, SEXPTYPE};

// Bare inputs always require their declared storage type. Only explicit
// coercion and RVector<Option<i32>> accept widened double storage.
macro_rules! slot_vec {
    ($target:ty, $source:ty, $decode:expr) => {
        impl TryFromSexp for Vec<$target> {
            const R_EXPECTATION: Option<&'static str> =
                <Vec<$source> as TryFromSexp>::R_EXPECTATION;
            type Error = SexpError;
            crate::owned_sexp!();

            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                numeric_slots::<$source, _>(sexp, $decode)
            }
        }
    };
}

slot_vec!(Option<i32>, i32, |v| Ok((!v.is_na()).then_some(v)));
slot_vec!(Option<f64>, f64, |v| Ok((!v.is_na()).then_some(v)));
slot_vec!(Option<u8>, u8, |v| Ok(Some(v)));
slot_vec!(
    Option<RLogical>,
    RLogical,
    |v| Ok((!v.is_na()).then_some(v))
);
slot_vec!(Option<bool>, RLogical, |v| Ok(v.to_option_bool()));
slot_vec!(crate::altrep_data::Logical, RLogical, |v| Ok(v.into()));
slot_vec!(Option<Rboolean>, RLogical, |v| Ok(v
    .to_option_bool()
    .map(Coerce::coerce)));
slot_vec!(Rboolean, RLogical, |v| v
    .to_option_bool()
    .map(Coerce::coerce)
    .ok_or_else(|| SexpNaError {
        sexp_type: SEXPTYPE::LGLSXP
    }
    .into()));

/// Convert R character vector (STRSXP) to `Vec<Option<String>>` with NA support.
///
/// `NA_character_` elements are converted to `None`.
impl TryFromSexp for Vec<Option<String>> {
    const R_EXPECTATION: Option<&'static str> = <Vec<String> as TryFromSexp>::R_EXPECTATION;
    type Error = SexpError;
    const CHARACTER_ONLY: bool = true;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        map_strsxp_with(sexp, |charsxp, _i| {
            if charsxp == SEXP::na_string() {
                Ok(None)
            } else {
                unsafe { try_charsxp_to_str(charsxp) }.map(|s| Some(s.to_owned()))
            }
        })
    }
}

// region: Coerced optional numeric inputs
fn try_from_sexp_numeric_option_vec<T>(sexp: SEXP) -> Result<Vec<Option<T>>, SexpError>
where
    i32: TryCoerce<T>,
    f64: TryCoerce<T>,
    u8: TryCoerce<T>,
    <i32 as TryCoerce<T>>::Error: std::fmt::Display,
    <f64 as TryCoerce<T>>::Error: std::fmt::Display,
    <u8 as TryCoerce<T>>::Error: std::fmt::Display,
{
    from_numeric_vec_with(
        sexp,
        |v: i32| {
            if v.is_na() {
                Ok(None)
            } else {
                coerce_value(v).map(Some)
            }
        },
        |v: f64| {
            if v.is_na() {
                Ok(None)
            } else {
                coerce_value(v).map(Some)
            }
        },
        // RAWSXP has no NA in R: every byte is a value.
        |v: u8| coerce_value(v).map(Some),
        |v: RLogical| {
            if v.is_na() {
                Ok(None)
            } else {
                coerce_value(v.to_i32()).map(Some)
            }
        },
    )
}

macro_rules! impl_vec_option_try_from_sexp_numeric {
    ($t:ty) => {
        impl TryFromSexp for Vec<Option<$t>> {
            const R_EXPECTATION: Option<&'static str> = <Vec<$t> as TryFromSexp>::R_EXPECTATION;
            type Error = SexpError;

            crate::owned_sexp!();
            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                try_from_sexp_numeric_option_vec(sexp)
            }
        }
    };
}

impl_vec_option_try_from_sexp_numeric!(i8);
impl_vec_option_try_from_sexp_numeric!(i16);
impl_vec_option_try_from_sexp_numeric!(u16);
impl_vec_option_try_from_sexp_numeric!(u32);
impl_vec_option_try_from_sexp_numeric!(i64);
impl_vec_option_try_from_sexp_numeric!(u64);
impl_vec_option_try_from_sexp_numeric!(isize);
impl_vec_option_try_from_sexp_numeric!(usize);
impl_vec_option_try_from_sexp_numeric!(f32);
// endregion
