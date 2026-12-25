//! Numbers wider than any R type, exchanged as text: `i128` and `u128`, and
//! `num_rational::Ratio` under the `num-rational` feature.
//!
//! To R they are always `character`, whatever the value, so the R type never
//! depends on the data. From R they read that text, and whole numbers held in
//! an integer or double vector under the rules of the checked 64-bit readers
//! (`crate::strict`): a factor, a double object R doesn't call numeric (a
//! `Date`), a fraction, `NaN` and a value outside the type's range are errors.
//! Logical and raw input is refused.
//!
//! Every `Vec` conversion reads the whole vector and reports each failing
//! element in one error, by reason and position.

/// Implement the conversions of one number type, both ways, for `T`,
/// `Option<T>`, `Vec<T>` and `Vec<Option<T>>`, and through
/// [`ArrayElement`](crate::newtype::ArrayElement) for `[T; N]` and `&[T]`.
///
/// The text form is the type's `Display` to R and its
/// [`ParseRStr`](crate::from_r::ParseRStr) from R; a number converts with
/// `i32: TryCoerce<T>` and `f64: TryCoerce<T>`. The two literals name what a
/// scalar and a vector argument must be.
macro_rules! exact_number {
    ($ty:ty, $scalar:literal, $vector:literal) => {
        impl $crate::from_r::TryFromSexp for $ty {
            const R_EXPECTATION: Option<&'static str> = Some($scalar);
            type Error = $crate::from_r::SexpError;

            $crate::owned_sexp!();
            fn try_from_sexp(sexp: $crate::SEXP) -> Result<Self, Self::Error> {
                if $crate::SexpExt::type_of(&sexp) == $crate::SEXPTYPE::STRSXP {
                    $crate::from_r::ParsedRStr::<$ty>::try_from_sexp(sexp).map(|v| v.0)
                } else {
                    $crate::strict::checked_try_from_sexp_numeric_scalar(sexp)
                }
            }
        }

        impl $crate::from_r::TryFromSexp for Option<$ty> {
            const R_EXPECTATION: Option<&'static str> = Some(concat!("NULL or ", $scalar));
            type Error = $crate::from_r::SexpError;

            $crate::owned_sexp!();
            fn try_from_sexp(sexp: $crate::SEXP) -> Result<Self, Self::Error> {
                if $crate::SexpExt::type_of(&sexp) == $crate::SEXPTYPE::STRSXP {
                    Option::<$crate::from_r::ParsedRStr<$ty>>::try_from_sexp(sexp)
                        .map(|v| v.map(|v| v.0))
                } else {
                    $crate::strict::__mx_strict_option(
                        sexp,
                        $crate::strict::checked_try_from_sexp_numeric_scalar,
                    )
                }
            }
        }

        impl $crate::from_r::TryFromSexp for Vec<$ty> {
            const R_EXPECTATION: Option<&'static str> = Some($vector);
            type Error = $crate::from_r::SexpError;

            $crate::owned_sexp!();
            fn try_from_sexp(sexp: $crate::SEXP) -> Result<Self, Self::Error> {
                if $crate::SexpExt::type_of(&sexp) == $crate::SEXPTYPE::STRSXP {
                    Vec::<$crate::from_r::ParsedRStr<$ty>>::try_from_sexp(sexp)
                        .map(|v| v.into_iter().map(|v| v.0).collect())
                } else {
                    $crate::strict::checked_vec_try_from_sexp_numeric(sexp)
                }
            }
        }

        impl $crate::from_r::TryFromSexp for Vec<Option<$ty>> {
            const R_EXPECTATION: Option<&'static str> = Some($vector);
            type Error = $crate::from_r::SexpError;

            $crate::owned_sexp!();
            fn try_from_sexp(sexp: $crate::SEXP) -> Result<Self, Self::Error> {
                if $crate::SexpExt::type_of(&sexp) == $crate::SEXPTYPE::STRSXP {
                    Vec::<Option<$crate::from_r::ParsedRStr<$ty>>>::try_from_sexp(sexp)
                        .map(|v| v.into_iter().map(|v| v.map(|v| v.0)).collect())
                } else {
                    $crate::strict::checked_vec_option_try_from_sexp_numeric(sexp)
                }
            }
        }

        impl $crate::newtype::ArrayElement for $ty {
            const CHARACTER_ONLY: bool = false;

            fn array_from_sexp<const N: usize>(
                sexp: $crate::SEXP,
            ) -> Result<[Self; N], $crate::from_r::SexpError> {
                use $crate::from_r::TryFromSexp;
                $crate::from_r::array_from_values(Vec::<$ty>::try_from_sexp(sexp)?)
            }

            fn slice_into_sexp(values: &[Self]) -> $crate::SEXP {
                use $crate::into_r::IntoR;
                let text: Vec<String> = values.iter().map(ToString::to_string).collect();
                text.into_sexp()
            }
        }

        $crate::into_r::into_r_infallible!($ty, |this| this.to_string().into_sexp());
        $crate::into_r::into_r_infallible!(Option<$ty>, |this| this
            .map(|v| v.to_string())
            .into_sexp());
        $crate::into_r::into_r_infallible!(Vec<$ty>, |this| this.as_slice().into_sexp());
        $crate::into_r::into_r_infallible!(Vec<Option<$ty>>, |this| this
            .into_iter()
            .map(|v| v.map(|v| v.to_string()))
            .collect::<Vec<_>>()
            .into_sexp());
    };
}

#[cfg(feature = "num-rational")]
pub(crate) use exact_number;

// region: i128 and u128

impl crate::from_r::ParseRStr for i128 {
    const LABEL: &'static str = "integer";

    fn parse_r_str(s: &str) -> Result<Self, impl std::fmt::Display> {
        s.parse::<i128>()
    }
}

impl crate::from_r::ParseRStr for u128 {
    const LABEL: &'static str = "non-negative integer";

    fn parse_r_str(s: &str) -> Result<Self, impl std::fmt::Display> {
        s.parse::<u128>()
    }
}

exact_number!(
    i128,
    "a single whole number or integer string",
    "integer, whole-number numeric or character"
);
exact_number!(
    u128,
    "a single non-negative whole number or integer string",
    "non-negative integer, whole-number numeric or character"
);

// endregion
