//! R's `difftime` and Rust's durations.
//!
//! [`std::time::Duration`] converts without a feature, `time::Duration` under
//! the `time` feature and `jiff::SignedDuration` under the `jiff` feature.
//! All three implement [`Difftime`] and get their conversions from
//! `impl_difftime!`, so they read the same input and return the same object:
//!
//! - **R to Rust**: a `difftime`, in the unit its `units` attribute names, or
//!   a number without a class, in seconds. Integer and double storage both
//!   read, and the value is rounded to the nearest nanosecond. An object of
//!   another class (`Date`, `POSIXct`, ...) is refused: its number counts
//!   something else.
//! - **Rust to R**: a double `difftime` in seconds.

use crate::cached_class::units_symbol;
use crate::from_r::{SexpError, charsxp_to_cow_lossy};
use crate::{OwnedProtect, SEXP, SEXPTYPE, SexpExt};

/// A duration type that converts to and from a `difftime`.
pub(crate) trait Difftime: Sized {
    /// The type as its users write it, for the out-of-range error.
    const NAME: &'static str;

    /// Whether the type holds negative durations.
    const SIGNED: bool;

    /// The duration of `whole` seconds and `nanos` nanoseconds, which have the
    /// same sign. `nanos` is a whole second when the fraction rounds up to
    /// one. `None` when `whole` is outside the type's range.
    fn from_parts(whole: i128, nanos: i32) -> Option<Self>;

    /// The duration in seconds.
    fn to_seconds(&self) -> f64;

    /// The duration `value` stands for in `input`'s unit. `value` is not NaN.
    fn from_difftime(value: f64, input: &DifftimeInput) -> Result<Self, SexpError> {
        let seconds = value * input.seconds_per_unit;
        if !Self::SIGNED && seconds < 0.0 {
            return Err(SexpError::InvalidValue(format!(
                "difftime must not be negative, got {seconds} seconds"
            )));
        }
        // Saturates for an infinite value, which `from_parts` then refuses.
        #[allow(clippy::cast_possible_truncation)]
        let whole = seconds.trunc() as i128;
        // Rounded, because 1.9 s has a fraction just below 900_000_000 ns.
        #[allow(clippy::cast_possible_truncation)]
        let nanos = ((seconds - seconds.trunc()) * 1_000_000_000.0).round() as i32;
        Self::from_parts(whole, nanos).ok_or_else(|| {
            SexpError::InvalidValue(format!(
                "difftime is outside the range of {}: {seconds} seconds",
                Self::NAME
            ))
        })
    }
}

/// An argument read as a `difftime`: its numbers and the unit they count.
pub(crate) struct DifftimeInput {
    values: SEXP,
    /// Roots `values` when it is a copy made to turn integers into doubles.
    _copy: Option<OwnedProtect>,
    /// The number of seconds in the unit.
    pub(crate) seconds_per_unit: f64,
}

impl DifftimeInput {
    /// Checks the class and the unit of `sexp`. The caller checks the storage
    /// of [`values`](Self::values), which only differs from `sexp` for
    /// integers: they become doubles, `NA` included.
    pub(crate) fn new(sexp: SEXP) -> Result<Self, SexpError> {
        if sexp.is_object() && !sexp.inherits_class(c"difftime") {
            let class = sexp.get_class().string_elt(0);
            return Err(SexpError::InvalidValue(format!(
                "got an object of class {:?}, not a difftime",
                unsafe { charsxp_to_cow_lossy(class) }
            )));
        }
        let seconds_per_unit = Self::seconds_per_unit(sexp)?;
        // SAFETY: argument conversion runs on R's main thread.
        let copy = (sexp.type_of() == SEXPTYPE::INTSXP)
            .then(|| unsafe { OwnedProtect::new(sexp.coerce(SEXPTYPE::REALSXP)) });
        Ok(Self {
            values: copy.as_ref().map_or(sexp, OwnedProtect::get),
            _copy: copy,
            seconds_per_unit,
        })
    }

    /// The vector to read: doubles, unless the input held no numbers.
    pub(crate) fn values(&self) -> SEXP {
        self.values
    }

    /// The number of seconds in the unit the `units` attribute names, or 1
    /// when there is none.
    fn seconds_per_unit(sexp: SEXP) -> Result<f64, SexpError> {
        let units = sexp.get_attr(units_symbol());
        if units.is_nil() {
            return Ok(1.0);
        }
        let got = if units.type_of() == SEXPTYPE::STRSXP && units.len() == 1 {
            let unit = units.string_elt(0);
            match (!unit.is_na_string())
                .then(|| unsafe { charsxp_to_cow_lossy(unit) })
                .as_deref()
            {
                Some("secs") => return Ok(1.0),
                Some("mins") => return Ok(60.0),
                Some("hours") => return Ok(3_600.0),
                Some("days") => return Ok(86_400.0),
                Some("weeks") => return Ok(604_800.0),
                Some(other) => format!("{other:?}"),
                None => "NA".to_string(),
            }
        } else {
            format!(
                "of type {} and length {}",
                crate::typed_list::sexptype_name(units.type_of()),
                units.len()
            )
        };
        Err(SexpError::InvalidValue(format!(
            "difftime has units {got}, expected \"secs\", \"mins\", \"hours\", \"days\" or \"weeks\""
        )))
    }
}

/// The conversions of a [`Difftime`] type: `T`, `Option<T>`, `Vec<T>`,
/// `Vec<Option<T>>` and `[T; N]`, in both directions.
macro_rules! impl_difftime {
    ($ty:ty) => {
        $crate::optionals::datetime_realsxp::impl_realsxp_datetime!(
            $ty,
            "difftime",
            |value: f64| <$ty as $crate::difftime::Difftime>::from_difftime(value, &input),
            |duration: $ty| $crate::difftime::Difftime::to_seconds(&duration),
            |sexp: $crate::SEXP| $crate::cached_class::set_difftime_secs(sexp),
            input = $crate::difftime::DifftimeInput::new,
            "a single difftime or number",
            "a difftime or numeric"
        );

        impl $crate::newtype::ArrayElement for $ty {
            const CHARACTER_ONLY: bool = false;

            fn array_from_sexp<const N: usize>(
                sexp: $crate::SEXP,
            ) -> Result<[Self; N], $crate::SexpError> {
                let values: Vec<Self> = $crate::TryFromSexp::try_from_sexp(sexp)?;
                $crate::from_r::array_from_values(values)
            }

            fn slice_into_sexp(values: &[Self]) -> $crate::SEXP {
                $crate::IntoR::into_sexp(values.to_vec())
            }
        }
    };
}
#[cfg(any(feature = "time", feature = "jiff"))]
pub(crate) use impl_difftime;

// region: std::time::Duration

impl Difftime for std::time::Duration {
    const NAME: &'static str = "std::time::Duration";
    const SIGNED: bool = false;

    fn from_parts(whole: i128, nanos: i32) -> Option<Self> {
        let whole = u64::try_from(whole).ok()?;
        Some(Self::new(whole, u32::try_from(nanos).ok()?))
    }

    fn to_seconds(&self) -> f64 {
        self.as_secs_f64()
    }
}

impl_difftime!(std::time::Duration);

// endregion
