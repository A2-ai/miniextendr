//! Integration with the `jiff` crate.
//!
//! Provides conversions between R date/time types and `jiff` types.
//!
//! **`REALSXP`/`STRSXP` literals are the source of truth (#882).** `jiff` types
//! map onto R `POSIXct`/`Date`/`difftime` (`REALSXP` + class/`tzone` attributes)
//! by definition; they are not `RNativeType`, so the literals *are* the mapping,
//! not a redundant restatement of a `T::SEXP_TYPE` — leave them.
//!
//! | R Type | Rust Type | Notes |
//! |--------|-----------|-------|
//! | `POSIXct` (UTC) | `jiff::Timestamp` | Seconds since epoch, ns precision |
//! | `POSIXct` (+ `tzone`) | `jiff::Zoned` | IANA timezone round-tripped |
//! | `Date` | `jiff::civil::Date` | Days since 1970-01-01 |
//! | `difftime` | `jiff::SignedDuration` | Scaled by its `units`; returned in seconds |
//! | — | `jiff::Span` | ExternalPtr + `RSpan` adapter trait |
//! | — | `jiff::civil::DateTime` | ExternalPtr + `RDateTime` adapter trait |
//! | — | `jiff::civil::Time` | ExternalPtr + `RTime` adapter trait |
//!
//! Enable with `features = ["jiff"]`. Coexists with the `time` feature.
//!
//! # Timezone policy
//!
//! - `Zoned` → POSIXct writes the IANA name from `Zoned::time_zone()` into the `tzone` attr.
//! - POSIXct with unknown `tzone` yields an error (NOT silent UTC fallback, unlike the
//!   `time` feature — `jiff` can represent real IANA zones so we refuse to lose them).
//! - POSIXct with no `tzone` or empty `tzone` is treated as UTC.
//!
//! # Fractional seconds
//!
//! Floor-based split into whole seconds + nanoseconds — matches `time_impl.rs`. Correct
//! for negative timestamps (-1.2s → -2s + 800_000_000ns).
//!
//! # `Vec<Zoned>` timezone policy
//!
//! `Vec<Zoned>` → POSIXct uses the first element's timezone for the `tzone` attribute.
//! Heterogeneous timezones are silently handled by writing the first tz and logging a
//! warning (via `log::warn!` when the `log` feature is enabled).
//!
//! For strict single-timezone enforcement, use [`JiffZonedVec`] directly — its
//! constructor rejects heterogeneous timezones at construction time with an error.

pub use jiff::civil::{Date, DateTime, Time};
pub use jiff::{SignedDuration, Span, Timestamp, Zoned};

use super::datetime_realsxp::impl_realsxp_datetime;
use crate::altrep_traits::NA_REAL;
use crate::cached_class::{date_class_sexp, set_posixct_tz, set_posixct_utc};
use crate::from_r::{SexpError, SexpNaError, SexpTypeError, TryFromSexp, charsxp_to_string_lossy};
use crate::into_r::IntoR;
use crate::sys::Rf_allocVector;
use crate::{SEXP, SEXPTYPE, SexpExt};

/// Unix epoch as a civil::Date constant.
fn unix_epoch_date() -> Date {
    jiff::civil::date(1970, 1, 1)
}

/// Split a POSIXct `f64` (seconds since epoch) into a jiff `Timestamp`.
///
/// Uses a floor-based split so negative timestamps round toward -∞:
/// `whole = floor(secs)`, `fract = secs - whole ∈ [0, 1)`.
///
/// The two `as` casts here are deliberate and bounded:
/// - `whole = secs.floor() as i64`: a float-to-int cast in Rust saturates at
///   `i64::MIN`/`i64::MAX` (no UB). Any out-of-range value is then rejected by
///   `Timestamp::new`, which validates the second/nanosecond range.
/// - `nanos = (fract * 1e9) as i32`: `fract ∈ [0, 1)` so the product is in
///   `[0, 1e9) < i32::MAX`; the cast can never truncate.
#[allow(clippy::cast_possible_truncation)]
fn posix_secs_to_timestamp(secs: f64) -> Result<Timestamp, jiff::Error> {
    let whole = secs.floor() as i64;
    let nanos = ((secs - secs.floor()) * 1_000_000_000.0) as i32;
    Timestamp::new(whole, nanos)
}

// region: Timestamp <-> POSIXct (UTC)
//
// Floor-based split: whole = floor(secs), fract in [0, 1) — correct for negative
// timestamps (e.g. -1.2s → whole=-2, nanos=800_000_000, not -1s + 200_000_000ns).

impl_realsxp_datetime!(
    Timestamp,
    "POSIXct",
    |secs: f64| {
        posix_secs_to_timestamp(secs)
            .map_err(|e| SexpError::InvalidValue(format!("jiff Timestamp out of range: {e}")))
    },
    |ts: Timestamp| ts.as_second() as f64 + (f64::from(ts.subsec_nanosecond()) / 1_000_000_000.0),
    |sexp: SEXP| set_posixct_utc(sexp)
);

// endregion

// region: civil::Date <-> R Date
//
// R's Date class is stored as a double (days since 1970-01-01).

impl_realsxp_datetime!(
    Date,
    "Date",
    |days: f64| {
        // `days.trunc() as i64` saturates on overflow (no UB); out-of-range
        // values are then rejected by `try_days` below.
        #[allow(clippy::cast_possible_truncation)]
        let days_i64 = days.trunc() as i64;
        let span = Span::new()
            .try_days(days_i64)
            .map_err(|e| SexpError::InvalidValue(format!("jiff days out of range: {e}")))?;
        unix_epoch_date()
            .checked_add(span)
            .map_err(|e| SexpError::InvalidValue(format!("jiff Date arithmetic: {e}")))
    },
    |d: Date| {
        let span = d.since(unix_epoch_date()).unwrap_or_default();
        f64::from(span.get_days())
    },
    |sexp: SEXP| sexp.set_class(date_class_sexp())
);

// endregion

// region: Zoned <-> POSIXct (tz)
//
// Zoned stays hand-rolled: scalar decode reads the `tzone` attr from the SEXP
// itself (not just the f64 value), and Vec<Zoned>::into_sexp picks the first
// element's timezone for the tzone attribute. Neither path is a simple f64
// base-map, so impl_realsxp_datetime! does not apply. See datetime_realsxp.rs.

impl TryFromSexp for Zoned {
    const R_EXPECTATION: Option<&'static str> = Some("a single double");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let actual = sexp.type_of();
        if actual != SEXPTYPE::REALSXP {
            return Err(SexpTypeError {
                expected: SEXPTYPE::REALSXP,
                actual,
            }
            .into());
        }
        if sexp.len() != 1 {
            return Err(SexpError::InvalidValue(format!(
                "expected scalar POSIXct, got length {}",
                sexp.len()
            )));
        }
        let secs = sexp.real_elt(0);
        if secs.is_nan() {
            return Err(SexpError::Na(SexpNaError {
                sexp_type: SEXPTYPE::REALSXP,
            }));
        }

        // Read the tzone attribute.
        let tz_name: String = unsafe {
            let tzone_sym = crate::cached_class::tzone_symbol();
            let tzone_attr = sexp.get_attr(tzone_sym);
            if tzone_attr.type_of() == SEXPTYPE::STRSXP && tzone_attr.len() >= 1 {
                charsxp_to_string_lossy(tzone_attr.string_elt(0)).unwrap_or_default()
            } else {
                String::new()
            }
        };

        let tz = if tz_name.is_empty() || tz_name == "UTC" {
            jiff::tz::TimeZone::UTC
        } else {
            jiff::tz::TimeZone::get(&tz_name)
                .map_err(|e| SexpError::InvalidValue(format!("unknown IANA tz {tz_name:?}: {e}")))?
        };

        let ts = posix_secs_to_timestamp(secs)
            .map_err(|e| SexpError::InvalidValue(format!("jiff Timestamp out of range: {e}")))?;
        Ok(ts.to_zoned(tz))
    }
}

impl IntoR for Zoned {
    type Error = std::convert::Infallible;
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(self.into_sexp())
    }
    unsafe fn try_into_sexp_unchecked(self) -> Result<SEXP, Self::Error> {
        self.try_into_sexp()
    }
    fn into_sexp(self) -> SEXP {
        unsafe {
            let vec = Rf_allocVector(SEXPTYPE::REALSXP, 1);
            let _guard = crate::OwnedProtect::new(vec);
            let ts = self.timestamp();
            vec.set_real_elt(
                0,
                ts.as_second() as f64 + (f64::from(ts.subsec_nanosecond()) / 1_000_000_000.0),
            );
            let iana = self.time_zone().iana_name().unwrap_or("UTC");
            set_posixct_tz(vec, iana);
            vec
        }
    }
}

// endregion

// region: Option<Zoned>

/// `NULL`, an `NA` time and a plain `NA` (#2305) read as `None`.
impl TryFromSexp for Option<Zoned> {
    const R_EXPECTATION: Option<&'static str> = Some("NULL or a single double");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        if crate::from_r::is_null_or_plain_na(sexp) {
            return Ok(None);
        }
        let actual = sexp.type_of();
        if actual != SEXPTYPE::REALSXP {
            return Err(SexpTypeError {
                expected: SEXPTYPE::REALSXP,
                actual,
            }
            .into());
        }
        if sexp.len() != 1 {
            return Err(SexpError::InvalidValue(format!(
                "expected scalar POSIXct, got length {}",
                sexp.len()
            )));
        }
        let secs = sexp.real_elt(0);
        if secs.is_nan() {
            return Ok(None);
        }
        Zoned::try_from_sexp(sexp).map(Some)
    }
}

impl IntoR for Option<Zoned> {
    type Error = std::convert::Infallible;
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(self.into_sexp())
    }
    unsafe fn try_into_sexp_unchecked(self) -> Result<SEXP, Self::Error> {
        self.try_into_sexp()
    }
    fn into_sexp(self) -> SEXP {
        match self {
            Some(z) => z.into_sexp(),
            None => unsafe {
                let vec = Rf_allocVector(SEXPTYPE::REALSXP, 1);
                let _guard = crate::OwnedProtect::new(vec);
                vec.set_real_elt(0, NA_REAL);
                set_posixct_utc(vec);
                vec
            },
        }
    }
}

// endregion

// region: Vec<Zoned>

impl TryFromSexp for Vec<Zoned> {
    const R_EXPECTATION: Option<&'static str> = Some("double");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let actual = sexp.type_of();
        if actual != SEXPTYPE::REALSXP {
            return Err(SexpTypeError {
                expected: SEXPTYPE::REALSXP,
                actual,
            }
            .into());
        }

        // Read the tzone attribute once for the whole vector.
        let tz_name: String = unsafe {
            let tzone_sym = crate::cached_class::tzone_symbol();
            let tzone_attr = sexp.get_attr(tzone_sym);
            if tzone_attr.type_of() == SEXPTYPE::STRSXP && tzone_attr.len() >= 1 {
                charsxp_to_string_lossy(tzone_attr.string_elt(0)).unwrap_or_default()
            } else {
                String::new()
            }
        };

        let tz = if tz_name.is_empty() || tz_name == "UTC" {
            jiff::tz::TimeZone::UTC
        } else {
            jiff::tz::TimeZone::get(&tz_name)
                .map_err(|e| SexpError::InvalidValue(format!("unknown IANA tz {tz_name:?}: {e}")))?
        };

        let src: &[f64] = unsafe { sexp.as_slice() };
        let mut result = Vec::with_capacity(src.len());
        let mut errors = crate::from_r::BatchedErrors::default();
        for (i, &secs) in src.iter().enumerate() {
            if secs.is_nan() {
                errors.push(i, || "NA is not allowed".to_string());
                continue;
            }
            match posix_secs_to_timestamp(secs) {
                Ok(ts) => result.push(ts.to_zoned(tz.clone())),
                Err(e) => errors.push(i, || timestamp_out_of_range(e)),
            }
        }
        if errors.is_empty() {
            Ok(result)
        } else {
            Err(errors.into_element_error())
        }
    }
}

/// The reason a POSIXct value is outside jiff's `Timestamp` range.
fn timestamp_out_of_range(e: impl std::fmt::Display) -> String {
    format!("jiff Timestamp out of range: {e}")
}

impl IntoR for Vec<Zoned> {
    type Error = std::convert::Infallible;
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(self.into_sexp())
    }
    unsafe fn try_into_sexp_unchecked(self) -> Result<SEXP, Self::Error> {
        self.try_into_sexp()
    }
    fn into_sexp(self) -> SEXP {
        unsafe {
            // Use the first element's timezone for the vector attribute.
            // Heterogeneous timezones: first tz wins; log a warning if mismatched.
            let first_iana = self
                .first()
                .and_then(|z| z.time_zone().iana_name())
                .unwrap_or("UTC")
                .to_string();

            #[cfg(feature = "log")]
            {
                // Check for heterogeneous timezones.
                if self.len() > 1 {
                    for z in self.iter().skip(1) {
                        let iana = z.time_zone().iana_name().unwrap_or("UTC");
                        if iana != first_iana {
                            log::warn!(
                                "Vec<Zoned>::into_sexp: heterogeneous timezones ({:?} vs {:?}); \
                                 using {:?} for tzone attribute",
                                first_iana,
                                iana,
                                first_iana
                            );
                            break;
                        }
                    }
                }
            }

            let (vec, dst) = crate::into_r::alloc_r_vector::<f64>(self.len());
            let _guard = crate::OwnedProtect::new(vec);
            for (slot, z) in dst.iter_mut().zip(self) {
                let ts = z.timestamp();
                slot.write(
                    ts.as_second() as f64 + (f64::from(ts.subsec_nanosecond()) / 1_000_000_000.0),
                );
            }
            set_posixct_tz(vec, &first_iana);
            vec
        }
    }
}

// endregion

// region: Vec<Option<Zoned>>

impl TryFromSexp for Vec<Option<Zoned>> {
    const R_EXPECTATION: Option<&'static str> = Some("double");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let actual = sexp.type_of();
        if actual != SEXPTYPE::REALSXP {
            return Err(SexpTypeError {
                expected: SEXPTYPE::REALSXP,
                actual,
            }
            .into());
        }

        let tz_name: String = unsafe {
            let tzone_sym = crate::cached_class::tzone_symbol();
            let tzone_attr = sexp.get_attr(tzone_sym);
            if tzone_attr.type_of() == SEXPTYPE::STRSXP && tzone_attr.len() >= 1 {
                charsxp_to_string_lossy(tzone_attr.string_elt(0)).unwrap_or_default()
            } else {
                String::new()
            }
        };

        let tz = if tz_name.is_empty() || tz_name == "UTC" {
            jiff::tz::TimeZone::UTC
        } else {
            jiff::tz::TimeZone::get(&tz_name)
                .map_err(|e| SexpError::InvalidValue(format!("unknown IANA tz {tz_name:?}: {e}")))?
        };

        let src: &[f64] = unsafe { sexp.as_slice() };
        let mut result = Vec::with_capacity(src.len());
        let mut errors = crate::from_r::BatchedErrors::default();
        for (i, &secs) in src.iter().enumerate() {
            if secs.is_nan() {
                result.push(None);
                continue;
            }
            match posix_secs_to_timestamp(secs) {
                Ok(ts) => result.push(Some(ts.to_zoned(tz.clone()))),
                Err(e) => errors.push(i, || timestamp_out_of_range(e)),
            }
        }
        if errors.is_empty() {
            Ok(result)
        } else {
            Err(errors.into_element_error())
        }
    }
}

impl IntoR for Vec<Option<Zoned>> {
    type Error = std::convert::Infallible;
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(self.into_sexp())
    }
    unsafe fn try_into_sexp_unchecked(self) -> Result<SEXP, Self::Error> {
        self.try_into_sexp()
    }
    fn into_sexp(self) -> SEXP {
        unsafe {
            let first_iana = self
                .iter()
                .find_map(|opt| opt.as_ref())
                .and_then(|z| z.time_zone().iana_name())
                .unwrap_or("UTC")
                .to_string();

            let (vec, dst) = crate::into_r::alloc_r_vector::<f64>(self.len());
            let _guard = crate::OwnedProtect::new(vec);
            for (slot, opt) in dst.iter_mut().zip(self) {
                slot.write(match opt {
                    Some(z) => {
                        let ts = z.timestamp();
                        ts.as_second() as f64
                            + (f64::from(ts.subsec_nanosecond()) / 1_000_000_000.0)
                    }
                    None => NA_REAL,
                });
            }
            set_posixct_tz(vec, &first_iana);
            vec
        }
    }
}

// endregion

// region: SignedDuration <-> difftime

/// The number of seconds in the unit a `difftime` counts: its `units`
/// attribute, or seconds when it has none.
fn difftime_unit_seconds(sexp: SEXP) -> Result<f64, SexpError> {
    let units = sexp.get_attr(crate::cached_class::units_symbol());
    if units.is_nil() {
        return Ok(1.0);
    }
    let got = if units.type_of() == SEXPTYPE::STRSXP && units.len() == 1 {
        let unit = units.string_elt(0);
        match (!unit.is_na_string())
            .then(|| unsafe { crate::from_r::charsxp_to_cow_lossy(unit) })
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

fn set_difftime_secs_class(sexp: SEXP) {
    unsafe {
        use crate::SexpExt as _;
        // Build class = "difftime"
        {
            let class_sexp = Rf_allocVector(SEXPTYPE::STRSXP, 1);
            let _guard = crate::OwnedProtect::new(class_sexp);
            class_sexp.set_string_elt(0, SEXP::charsxp("difftime"));
            sexp.set_class(class_sexp);
        }

        // Set units = "secs"
        {
            let units_sym = SEXP::symbol("units");
            let units_sexp = Rf_allocVector(SEXPTYPE::STRSXP, 1);
            let _guard = crate::OwnedProtect::new(units_sexp);
            units_sexp.set_string_elt(0, SEXP::charsxp("secs"));
            sexp.set_attr(units_sym, units_sexp);
        }
    }
}

impl_realsxp_datetime!(
    SignedDuration,
    "difftime",
    |value: f64| {
        let secs = value * seconds_per_unit;
        // i64::MAX rounds up to 2^63 as an f64. Only the lower bound is inclusive.
        const LIMIT: f64 = 9_223_372_036_854_775_808.0;
        if !(-LIMIT..LIMIT).contains(&secs) {
            return Err(SexpError::InvalidValue(format!(
                "difftime is outside the range of jiff::SignedDuration: {secs} seconds"
            )));
        }
        #[allow(clippy::cast_possible_truncation)]
        let whole = secs.trunc() as i64;
        // Rounded, because 1.9 s has a fraction just below 900_000_000 ns. A
        // fraction that rounds up to a whole second is carried by `new`.
        #[allow(clippy::cast_possible_truncation)]
        let frac_nanos = ((secs - secs.trunc()) * 1_000_000_000.0).round() as i32;
        Ok::<SignedDuration, SexpError>(SignedDuration::new(whole, frac_nanos))
    },
    |d: SignedDuration| d.as_secs_f64(),
    |sexp: SEXP| set_difftime_secs_class(sexp),
    seconds_per_unit = difftime_unit_seconds
);

// endregion

// region: RSignedDuration adapter trait

/// Adapter trait for [`jiff::SignedDuration`].
///
/// Provides methods to inspect and manipulate signed durations from R.
pub trait RSignedDuration {
    /// Get the total duration as floating-point seconds.
    fn as_seconds_f64(&self) -> f64;
    /// Get the total duration in milliseconds (truncated to i64).
    fn as_milliseconds(&self) -> i64;
    /// Get the number of whole seconds.
    fn whole_seconds(&self) -> i64;
    /// Get the number of whole minutes.
    fn whole_minutes(&self) -> i64;
    /// Get the number of whole hours.
    fn whole_hours(&self) -> i64;
    /// Get the number of whole days.
    fn whole_days(&self) -> i64;
    /// Get the subsecond nanoseconds component.
    fn subsec_nanoseconds(&self) -> i32;
    /// Check if the duration is negative.
    fn is_negative(&self) -> bool;
    /// Check if the duration is zero.
    fn is_zero(&self) -> bool;
    /// Get the absolute value of this duration.
    fn abs(&self) -> SignedDuration;
}

impl RSignedDuration for SignedDuration {
    fn as_seconds_f64(&self) -> f64 {
        self.as_secs_f64()
    }
    fn as_milliseconds(&self) -> i64 {
        // as_millis() returns i128; clamp to i64 range (saturating, not truncating).
        // SAFETY (lint): after clamping into `[i64::MIN, i64::MAX]` the value is
        // by construction representable as `i64`, so the narrowing cannot truncate.
        #[allow(clippy::cast_possible_truncation)]
        let ms = self
            .as_millis()
            .clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64;
        ms
    }
    fn whole_seconds(&self) -> i64 {
        self.as_secs()
    }
    fn whole_minutes(&self) -> i64 {
        self.as_secs() / 60
    }
    fn whole_hours(&self) -> i64 {
        self.as_secs() / 3_600
    }
    fn whole_days(&self) -> i64 {
        self.as_secs() / 86_400
    }
    fn subsec_nanoseconds(&self) -> i32 {
        self.subsec_nanos()
    }
    fn is_negative(&self) -> bool {
        SignedDuration::is_negative(self)
    }
    fn is_zero(&self) -> bool {
        SignedDuration::is_zero(self)
    }
    fn abs(&self) -> SignedDuration {
        SignedDuration::abs(*self)
    }
}

// endregion

// region: RSpan adapter trait

/// Adapter trait for [`jiff::Span`].
///
/// Provides component accessors and arithmetic helpers for `Span` values from R.
pub trait RSpan {
    fn get_years(&self) -> i64;
    fn get_months(&self) -> i64;
    fn get_weeks(&self) -> i64;
    fn get_days(&self) -> i64;
    fn get_hours(&self) -> i64;
    fn get_minutes(&self) -> i64;
    fn get_seconds(&self) -> i64;
    fn get_milliseconds(&self) -> i64;
    fn get_microseconds(&self) -> i64;
    fn get_nanoseconds(&self) -> i64;
    fn is_zero(&self) -> bool;
    fn is_negative(&self) -> bool;
    fn negate(&self) -> Span;
    fn abs(&self) -> Span;
}

impl RSpan for Span {
    // Return types from jiff 0.2:
    //   get_years → i16; get_months/weeks/days/hours → i32
    //   get_minutes/seconds/milliseconds/microseconds/nanoseconds → i64
    fn get_years(&self) -> i64 {
        i64::from(self.get_years())
    }
    fn get_months(&self) -> i64 {
        i64::from(self.get_months())
    }
    fn get_weeks(&self) -> i64 {
        i64::from(self.get_weeks())
    }
    fn get_days(&self) -> i64 {
        i64::from(self.get_days())
    }
    fn get_hours(&self) -> i64 {
        i64::from(self.get_hours())
    }
    fn get_minutes(&self) -> i64 {
        self.get_minutes()
    }
    fn get_seconds(&self) -> i64 {
        self.get_seconds()
    }
    fn get_milliseconds(&self) -> i64 {
        self.get_milliseconds()
    }
    fn get_microseconds(&self) -> i64 {
        self.get_microseconds()
    }
    fn get_nanoseconds(&self) -> i64 {
        self.get_nanoseconds()
    }
    fn is_zero(&self) -> bool {
        Span::is_zero(*self)
    }
    fn is_negative(&self) -> bool {
        Span::is_negative(*self)
    }
    fn negate(&self) -> Span {
        Span::negate(*self)
    }
    fn abs(&self) -> Span {
        Span::abs(*self)
    }
}

// endregion

// region: RDateTime adapter trait

/// Adapter trait for [`jiff::civil::DateTime`].
///
/// Provides component accessors and tz-conversion for civil datetimes from R.
pub trait RDateTime {
    fn year(&self) -> i32;
    fn month(&self) -> i32;
    fn day(&self) -> i32;
    fn hour(&self) -> i32;
    fn minute(&self) -> i32;
    fn second(&self) -> i32;
    fn subsec_nanosecond(&self) -> i32;
    fn to_date(&self) -> Date;
    fn to_time(&self) -> Time;
    fn in_tz(&self, iana: &str) -> Result<Zoned, String>;
}

impl RDateTime for DateTime {
    fn year(&self) -> i32 {
        i32::from(DateTime::year(*self))
    }
    fn month(&self) -> i32 {
        i32::from(DateTime::month(*self))
    }
    fn day(&self) -> i32 {
        i32::from(DateTime::day(*self))
    }
    fn hour(&self) -> i32 {
        i32::from(DateTime::hour(*self))
    }
    fn minute(&self) -> i32 {
        i32::from(DateTime::minute(*self))
    }
    fn second(&self) -> i32 {
        i32::from(DateTime::second(*self))
    }
    fn subsec_nanosecond(&self) -> i32 {
        DateTime::subsec_nanosecond(*self)
    }
    fn to_date(&self) -> Date {
        DateTime::date(*self)
    }
    fn to_time(&self) -> Time {
        DateTime::time(*self)
    }
    fn in_tz(&self, iana: &str) -> Result<Zoned, String> {
        DateTime::in_tz(*self, iana).map_err(|e| e.to_string())
    }
}

// endregion

// region: RTime adapter trait

/// Adapter trait for [`jiff::civil::Time`].
///
/// Provides component accessors and date-combination for civil times from R.
pub trait RTime {
    fn hour(&self) -> i32;
    fn minute(&self) -> i32;
    fn second(&self) -> i32;
    fn subsec_nanosecond(&self) -> i32;
    fn on(&self, year: i16, month: i8, day: i8) -> DateTime;
}

impl RTime for Time {
    fn hour(&self) -> i32 {
        i32::from(Time::hour(*self))
    }
    fn minute(&self) -> i32 {
        i32::from(Time::minute(*self))
    }
    fn second(&self) -> i32 {
        i32::from(Time::second(*self))
    }
    fn subsec_nanosecond(&self) -> i32 {
        Time::subsec_nanosecond(*self)
    }
    fn on(&self, year: i16, month: i8, day: i8) -> DateTime {
        Time::on(*self, year, month, day)
    }
}

// endregion

// region: RTimestamp adapter trait

/// Adapter trait for [`jiff::Timestamp`].
///
/// Provides component accessors and tz conversion for timestamps from R.
pub trait RTimestamp {
    fn as_second(&self) -> i64;
    fn as_millisecond(&self) -> i64;
    fn subsec_nanosecond(&self) -> i32;
    fn to_zoned_in(&self, iana: &str) -> Result<Zoned, String>;
    fn strftime(&self, fmt: &str) -> String;
}

impl RTimestamp for Timestamp {
    fn as_second(&self) -> i64 {
        Timestamp::as_second(*self)
    }
    fn as_millisecond(&self) -> i64 {
        Timestamp::as_millisecond(*self)
    }
    fn subsec_nanosecond(&self) -> i32 {
        Timestamp::subsec_nanosecond(*self)
    }
    fn to_zoned_in(&self, iana: &str) -> Result<Zoned, String> {
        Timestamp::in_tz(*self, iana).map_err(|e| e.to_string())
    }
    fn strftime(&self, fmt: &str) -> String {
        Timestamp::strftime(self, fmt).to_string()
    }
}

// endregion

// region: RZoned adapter trait

/// Adapter trait for [`jiff::Zoned`].
///
/// Provides component accessors, tz conversion, and formatting for zoned datetimes from R.
pub trait RZoned {
    fn iana_name(&self) -> Option<String>;
    fn year(&self) -> i32;
    fn month(&self) -> i32;
    fn day(&self) -> i32;
    fn hour(&self) -> i32;
    fn minute(&self) -> i32;
    fn second(&self) -> i32;
    fn in_tz(&self, iana: &str) -> Result<Zoned, String>;
    fn start_of_day(&self) -> Result<Zoned, String>;
    fn strftime(&self, fmt: &str) -> String;
}

impl RZoned for Zoned {
    fn iana_name(&self) -> Option<String> {
        self.time_zone().iana_name().map(str::to_string)
    }
    fn year(&self) -> i32 {
        i32::from(Zoned::year(self))
    }
    fn month(&self) -> i32 {
        i32::from(Zoned::month(self))
    }
    fn day(&self) -> i32 {
        i32::from(Zoned::day(self))
    }
    fn hour(&self) -> i32 {
        i32::from(Zoned::hour(self))
    }
    fn minute(&self) -> i32 {
        i32::from(Zoned::minute(self))
    }
    fn second(&self) -> i32 {
        i32::from(Zoned::second(self))
    }
    fn in_tz(&self, iana: &str) -> Result<Zoned, String> {
        // Calling the inherent method directly to avoid confusion with the trait method.
        <Zoned>::in_tz(self, iana).map_err(|e| e.to_string())
    }
    fn start_of_day(&self) -> Result<Zoned, String> {
        <Zoned>::start_of_day(self).map_err(|e| e.to_string())
    }
    fn strftime(&self, fmt: &str) -> String {
        Zoned::strftime(self, fmt).to_string()
    }
}

// endregion

// region: RDate adapter trait

/// Adapter trait for [`jiff::civil::Date`].
///
/// Provides component accessors, calendar helpers, and formatting for civil dates from R.
pub trait RDate {
    fn year(&self) -> i32;
    fn month(&self) -> i32;
    fn day(&self) -> i32;
    fn weekday(&self) -> i32;
    fn day_of_year(&self) -> i32;
    fn first_of_month(&self) -> Date;
    fn last_of_month(&self) -> Date;
    fn tomorrow(&self) -> Result<Date, String>;
    fn yesterday(&self) -> Result<Date, String>;
    fn strftime(&self, fmt: &str) -> String;
}

impl RDate for Date {
    fn year(&self) -> i32 {
        i32::from(Date::year(*self))
    }
    fn month(&self) -> i32 {
        i32::from(Date::month(*self))
    }
    fn day(&self) -> i32 {
        i32::from(Date::day(*self))
    }
    /// Day of week as 1 = Monday … 7 = Sunday (ISO 8601).
    fn weekday(&self) -> i32 {
        i32::from(Date::weekday(*self).to_monday_one_offset())
    }
    fn day_of_year(&self) -> i32 {
        i32::from(Date::day_of_year(*self))
    }
    fn first_of_month(&self) -> Date {
        Date::first_of_month(*self)
    }
    fn last_of_month(&self) -> Date {
        Date::last_of_month(*self)
    }
    fn tomorrow(&self) -> Result<Date, String> {
        Date::tomorrow(*self).map_err(|e| e.to_string())
    }
    fn yesterday(&self) -> Result<Date, String> {
        Date::yesterday(*self).map_err(|e| e.to_string())
    }
    fn strftime(&self, fmt: &str) -> String {
        Date::strftime(self, fmt).to_string()
    }
}

// endregion

// region: ALTREP lazy vector for Vec<Timestamp>

use crate::altrep_data::{AltRealData, AltrepLen};

/// ALTREP-backed lazy vector of `Timestamp`s.
///
/// Materialized on element access as seconds-since-epoch f64. Registered as a
/// `REALSXP` ALTREP vector with class `"JiffTimestampVec"`.
#[derive(miniextendr_macros::AltrepReal)]
#[altrep(class = "JiffTimestampVec", manual)]
pub struct JiffTimestampVec {
    /// The timestamps.
    pub data: Vec<Timestamp>,
}

impl JiffTimestampVec {
    /// Create a new ALTREP-backed timestamp vector.
    pub fn new(data: Vec<Timestamp>) -> Self {
        Self { data }
    }
}

impl AltrepLen for JiffTimestampVec {
    fn altrep_len(&self) -> usize {
        self.data.len()
    }
}

impl AltRealData for JiffTimestampVec {
    fn elt(&self, i: usize) -> f64 {
        let ts = &self.data[i];
        ts.as_second() as f64 + (f64::from(ts.subsec_nanosecond()) / 1_000_000_000.0)
    }
}

// endregion

// region: ALTREP lazy vector for Vec<Zoned> (single-timezone strict)

/// ALTREP-backed lazy vector of `Zoned` datetimes, single-timezone strict.
///
/// All elements must share the same IANA timezone (verified at construction
/// time). Elements are materialized on access as seconds-since-epoch f64.
/// Registered as a `REALSXP` ALTREP vector with class `"JiffZonedVec"`.
///
/// The `tzone` attribute on the resulting SEXP carries the canonical IANA name
/// (e.g. `"America/New_York"`), matching R's POSIXct convention.
#[derive(miniextendr_macros::AltrepReal)]
#[altrep(class = "JiffZonedVec", manual)]
pub struct JiffZonedVec {
    /// The zoned datetimes.
    pub data: Vec<Zoned>,
    /// Canonical IANA timezone name shared by every element.
    pub tzone: String,
}

impl JiffZonedVec {
    /// Construct a `JiffZonedVec`, enforcing single-timezone invariant.
    ///
    /// Returns an error if any element's IANA timezone name differs from
    /// `data[0]`'s timezone. An empty vector succeeds with `tzone = "UTC"`.
    pub fn new(data: Vec<Zoned>) -> Result<Self, String> {
        let tzone = if data.is_empty() {
            "UTC".to_string()
        } else {
            let first = data[0].time_zone().iana_name().unwrap_or("UTC").to_string();
            for (i, z) in data.iter().enumerate().skip(1) {
                let iana = z.time_zone().iana_name().unwrap_or("UTC");
                if iana != first {
                    return Err(format!(
                        "JiffZonedVec: heterogeneous timezone at index {i}: \
                         expected {first:?}, got {iana:?}. \
                         All elements must share the same timezone."
                    ));
                }
            }
            first
        };
        Ok(Self { data, tzone })
    }
}

impl AltrepLen for JiffZonedVec {
    fn altrep_len(&self) -> usize {
        self.data.len()
    }
}

impl AltRealData for JiffZonedVec {
    fn elt(&self, i: usize) -> f64 {
        let ts = self.data[i].timestamp();
        ts.as_second() as f64 + (f64::from(ts.subsec_nanosecond()) / 1_000_000_000.0)
    }
}

impl JiffZonedVec {
    /// Convert to a `POSIXct` ALTREP SEXP with the correct `class` and `tzone`
    /// attributes.
    ///
    /// This is the primary conversion path. The derive-generated [`IntoR`] impl
    /// produces a raw ALTREP without class/tzone; use this method instead when
    /// you want a fully-formed R POSIXct.
    pub fn into_posixct_sexp(self) -> crate::SEXP {
        use crate::into_r::IntoRAltrep;
        let tzone = self.tzone.clone();
        let altrep = self.into_sexp_altrep();
        unsafe {
            let _guard = crate::OwnedProtect::new(altrep);
            set_posixct_tz(altrep, &tzone);
        }
        altrep
    }
}

impl crate::from_r::TryFromSexp for JiffZonedVec {
    const R_EXPECTATION: Option<&'static str> = Some("double");
    type Error = crate::from_r::SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: crate::SEXP) -> Result<Self, Self::Error> {
        use crate::SexpExt as _;
        let actual = sexp.type_of();
        if actual != crate::SEXPTYPE::REALSXP {
            return Err(crate::from_r::SexpTypeError {
                expected: crate::SEXPTYPE::REALSXP,
                actual,
            }
            .into());
        }

        // Read the tzone attribute.
        let tz_name: String = unsafe {
            let tzone_sym = crate::cached_class::tzone_symbol();
            let tzone_attr = sexp.get_attr(tzone_sym);
            if tzone_attr.type_of() == crate::SEXPTYPE::STRSXP && tzone_attr.len() >= 1 {
                charsxp_to_string_lossy(tzone_attr.string_elt(0)).unwrap_or_default()
            } else {
                String::new()
            }
        };

        let tz = if tz_name.is_empty() || tz_name == "UTC" {
            jiff::tz::TimeZone::UTC
        } else {
            jiff::tz::TimeZone::get(&tz_name).map_err(|e| {
                crate::from_r::SexpError::InvalidValue(format!("unknown IANA tz {tz_name:?}: {e}"))
            })?
        };

        let canonical = tz.iana_name().unwrap_or("UTC").to_string();
        let src: &[f64] = unsafe { sexp.as_slice() };
        let mut result = Vec::with_capacity(src.len());
        let mut errors = crate::from_r::BatchedErrors::default();
        for (i, &secs) in src.iter().enumerate() {
            if secs.is_nan() {
                errors.push(i, || "NA is not allowed".to_string());
                continue;
            }
            match posix_secs_to_timestamp(secs) {
                Ok(ts) => result.push(ts.to_zoned(tz.clone())),
                Err(e) => errors.push(i, || timestamp_out_of_range(e)),
            }
        }
        if !errors.is_empty() {
            return Err(errors.into_element_error());
        }
        Ok(Self {
            data: result,
            tzone: canonical,
        })
    }
}

// endregion

// region: vctrs rcrd constructors

#[cfg(feature = "vctrs")]
pub mod vctrs_support {
    use super::*;
    use crate::list::List;
    use crate::vctrs::new_rcrd;

    /// Helper: allocate an INTSXP column of length `n`, fill it, and return an
    /// `OwnedProtect` guard that keeps the SEXP protected until the caller
    /// drops it.  The caller **must** hold every guard alive until after
    /// `List::from_raw_values` returns, because `from_raw_values` calls
    /// `Rf_allocVector(VECSXP, …)` which can trigger GC.
    unsafe fn alloc_int_col(
        n: usize,
        extract: impl Fn(usize) -> i32,
    ) -> crate::gc_protect::OwnedProtect {
        let (col, dst) = unsafe { crate::into_r::alloc_r_vector::<i32>(n) };
        // SAFETY: col was just allocated on the R thread; guard keeps it
        // rooted for the caller's entire alloc-and-list-build sequence.
        let guard = unsafe { crate::gc_protect::OwnedProtect::new(col) };
        for (i, slot) in dst.iter_mut().enumerate() {
            slot.write(extract(i));
        }
        guard
    }

    /// Convert a slice of `Span`s into a vctrs `jiff_span` rcrd SEXP.
    ///
    /// Fields: `years`, `months`, `weeks`, `days`, `hours`, `minutes`, `seconds`,
    /// `milliseconds`, `microseconds`, `nanoseconds` — all as integer (`INTSXP`).
    pub fn span_vec_to_rcrd(spans: &[Span]) -> SEXP {
        let n = spans.len();
        // get_years → i16; get_months/weeks/days/hours → i32 (lossless)
        // get_minutes/seconds/ms/us/ns → i64; these are emitted to R's INTSXP
        // columns, so saturate at i32::MAX rather than silently wrapping for an
        // (in practice never observed) unbalanced span with a >2^31 field.
        //
        // GC-SAFETY: each column guard (`g_*`) lives until this function
        // returns, so the columns stay rooted through `from_raw_values`,
        // `set_names_str` and `new_rcrd`, which all allocate. The field list
        // itself is never rooted here: `set_names_str` and `new_rcrd` each
        // protect it on entry, and nothing allocates between
        // `from_raw_values` returning it and those calls (#1759).
        let g_years = unsafe { alloc_int_col(n, |i| i32::from(spans[i].get_years())) };
        let g_months = unsafe { alloc_int_col(n, |i| spans[i].get_months()) };
        let g_weeks = unsafe { alloc_int_col(n, |i| spans[i].get_weeks()) };
        let g_days = unsafe { alloc_int_col(n, |i| spans[i].get_days()) };
        let g_hours = unsafe { alloc_int_col(n, |i| spans[i].get_hours()) };
        let g_minutes = unsafe {
            alloc_int_col(n, |i| {
                i32::try_from(spans[i].get_minutes()).unwrap_or(i32::MAX)
            })
        };
        let g_seconds = unsafe {
            alloc_int_col(n, |i| {
                i32::try_from(spans[i].get_seconds()).unwrap_or(i32::MAX)
            })
        };
        let g_milliseconds = unsafe {
            alloc_int_col(n, |i| {
                i32::try_from(spans[i].get_milliseconds()).unwrap_or(i32::MAX)
            })
        };
        let g_microseconds = unsafe {
            alloc_int_col(n, |i| {
                i32::try_from(spans[i].get_microseconds()).unwrap_or(i32::MAX)
            })
        };
        let g_nanoseconds = unsafe {
            alloc_int_col(n, |i| {
                i32::try_from(spans[i].get_nanoseconds()).unwrap_or(i32::MAX)
            })
        };

        // SAFETY: the column guards keep all ten fields rooted.
        let list = unsafe {
            List::from_raw_values(vec![
                g_years.get(),
                g_months.get(),
                g_weeks.get(),
                g_days.get(),
                g_hours.get(),
                g_minutes.get(),
                g_seconds.get(),
                g_milliseconds.get(),
                g_microseconds.get(),
                g_nanoseconds.get(),
            ])
        }
        .set_names_str(&[
            "years",
            "months",
            "weeks",
            "days",
            "hours",
            "minutes",
            "seconds",
            "milliseconds",
            "microseconds",
            "nanoseconds",
        ]);

        new_rcrd(list, &["jiff_span"], &[])
            .expect("new_rcrd should not fail for well-formed span fields")
    }

    /// Convert a slice of `Zoned`s into a vctrs `jiff_zoned` rcrd SEXP.
    ///
    /// Fields: `timestamp` (REALSXP, seconds since epoch), `tz` (STRSXP, IANA name).
    pub fn zoned_vec_to_rcrd(zones: &[Zoned]) -> SEXP {
        let n = zones.len();
        let (ts_col, ts_dst) = unsafe { crate::into_r::alloc_r_vector::<f64>(n) };
        // GC-SAFETY: _ts_guard keeps ts_col rooted until this function returns.
        let _ts_guard = unsafe { crate::gc_protect::OwnedProtect::new(ts_col) };

        // STRSXP column — allocate and protect via OwnedProtect so it survives
        // the per-element CHARSXP allocations and every allocation below.
        let tz_col = unsafe { Rf_allocVector(SEXPTYPE::STRSXP, n as crate::R_xlen_t) };
        // GC-SAFETY: _tz_guard keeps tz_col rooted until this function returns.
        let _tz_guard = unsafe { crate::gc_protect::OwnedProtect::new(tz_col) };

        for (i, z) in zones.iter().enumerate() {
            let ts = z.timestamp();
            ts_dst[i].write(
                ts.as_second() as f64 + (f64::from(ts.subsec_nanosecond()) / 1_000_000_000.0),
            );
            let iana = z.time_zone().iana_name().unwrap_or("UTC");
            tz_col.set_string_elt(i as crate::R_xlen_t, SEXP::charsxp(iana));
        }
        // The column guards stay alive through `new_rcrd`. The field list is
        // rooted on entry by `set_names_str` and by `new_rcrd`, with no
        // allocation in between (see span_vec_to_rcrd).
        // SAFETY: the timestamp and timezone guards root both columns.
        let list = unsafe { List::from_raw_values(vec![ts_col, tz_col]) }
            .set_names_str(&["timestamp", "tz"]);

        new_rcrd(list, &["jiff_zoned"], &[])
            .expect("new_rcrd should not fail for well-formed zoned fields")
    }

    /// Convert a slice of `DateTime`s into a vctrs `jiff_datetime` rcrd SEXP.
    ///
    /// Fields: `year`, `month`, `day`, `hour`, `minute`, `second`, `nanosecond`.
    pub fn datetime_vec_to_rcrd(dts: &[DateTime]) -> SEXP {
        let n = dts.len();
        // GC-SAFETY: column guards live until this function returns; the field
        // list is rooted by `set_names_str` and `new_rcrd` (see span_vec_to_rcrd).
        let g_year = unsafe { alloc_int_col(n, |i| i32::from(dts[i].year())) };
        let g_month = unsafe { alloc_int_col(n, |i| i32::from(dts[i].month())) };
        let g_day = unsafe { alloc_int_col(n, |i| i32::from(dts[i].day())) };
        let g_hour = unsafe { alloc_int_col(n, |i| i32::from(dts[i].hour())) };
        let g_minute = unsafe { alloc_int_col(n, |i| i32::from(dts[i].minute())) };
        let g_second = unsafe { alloc_int_col(n, |i| i32::from(dts[i].second())) };
        let g_nanosecond = unsafe { alloc_int_col(n, |i| dts[i].subsec_nanosecond()) };

        // SAFETY: the column guards keep all seven fields rooted.
        let list = unsafe {
            List::from_raw_values(vec![
                g_year.get(),
                g_month.get(),
                g_day.get(),
                g_hour.get(),
                g_minute.get(),
                g_second.get(),
                g_nanosecond.get(),
            ])
        }
        .set_names_str(&[
            "year",
            "month",
            "day",
            "hour",
            "minute",
            "second",
            "nanosecond",
        ]);

        new_rcrd(list, &["jiff_datetime"], &[])
            .expect("new_rcrd should not fail for well-formed datetime fields")
    }

    /// Convert a slice of `Time`s into a vctrs `jiff_time` rcrd SEXP.
    ///
    /// Fields: `hour`, `minute`, `second`, `nanosecond`.
    pub fn time_vec_to_rcrd(times: &[Time]) -> SEXP {
        let n = times.len();
        // GC-SAFETY: column guards live until this function returns; the field
        // list is rooted by `set_names_str` and `new_rcrd` (see span_vec_to_rcrd).
        let g_hour = unsafe { alloc_int_col(n, |i| i32::from(times[i].hour())) };
        let g_minute = unsafe { alloc_int_col(n, |i| i32::from(times[i].minute())) };
        let g_second = unsafe { alloc_int_col(n, |i| i32::from(times[i].second())) };
        let g_nanosecond = unsafe { alloc_int_col(n, |i| times[i].subsec_nanosecond()) };

        // SAFETY: the column guards keep all four fields rooted.
        let list = unsafe {
            List::from_raw_values(vec![
                g_hour.get(),
                g_minute.get(),
                g_second.get(),
                g_nanosecond.get(),
            ])
        }
        .set_names_str(&["hour", "minute", "second", "nanosecond"]);

        new_rcrd(list, &["jiff_time"], &[])
            .expect("new_rcrd should not fail for well-formed time fields")
    }
}

/// Convert a slice of `Span`s into a vctrs `jiff_span` rcrd SEXP.
#[cfg(feature = "vctrs")]
pub fn span_vec_to_rcrd(spans: &[Span]) -> SEXP {
    vctrs_support::span_vec_to_rcrd(spans)
}

/// Convert a slice of `Zoned`s into a vctrs `jiff_zoned` rcrd SEXP.
#[cfg(feature = "vctrs")]
pub fn zoned_vec_to_rcrd(zones: &[Zoned]) -> SEXP {
    vctrs_support::zoned_vec_to_rcrd(zones)
}

/// Convert a slice of `DateTime`s into a vctrs `jiff_datetime` rcrd SEXP.
#[cfg(feature = "vctrs")]
pub fn datetime_vec_to_rcrd(dts: &[DateTime]) -> SEXP {
    vctrs_support::datetime_vec_to_rcrd(dts)
}

/// Convert a slice of `Time`s into a vctrs `jiff_time` rcrd SEXP.
#[cfg(feature = "vctrs")]
pub fn time_vec_to_rcrd(times: &[Time]) -> SEXP {
    vctrs_support::time_vec_to_rcrd(times)
}

// endregion
