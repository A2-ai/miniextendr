//! Every `#[miniextendr(as = "...")]` target that `r_coerce_tests` leaves out,
//! on one Env class, plus the `RCoerce*` trait each of them implements.

use miniextendr_api::expression::r_eval_str;
use miniextendr_api::factor::build_factor_with_levels;
use miniextendr_api::r_coerce::{
    RCoerceComplex, RCoerceDate, RCoerceEnvironment, RCoerceError, RCoerceFactor, RCoerceFunction,
    RCoerceLogical, RCoerceMatrix, RCoerceNumeric, RCoercePOSIXct, RCoerceRaw, RCoerceVector,
};
use miniextendr_api::{
    ExternalPtr, IntoR, OwnedProtect, Rcomplex, SEXP, SexpExt, miniextendr, sys,
};

/// A number of days that converts to each remaining `as.<class>()` target.
#[derive(ExternalPtr)]
pub struct CoerceTargets {
    days: i32,
}

/// Targets of `as.<class>()`.
#[miniextendr(env)]
impl CoerceTargets {
    /// Create the object.
    /// @param days A whole number of days.
    pub fn new(days: i32) -> Self {
        Self { days }
    }

    /// Whether there are any days.
    #[miniextendr(as = "logical")]
    pub fn as_logical(&self) -> Result<SEXP, RCoerceError> {
        Ok((self.days != 0).into_sexp())
    }

    /// Days and hours, which `as.double()` reads as well.
    #[miniextendr(as = "double")]
    pub fn as_double(&self) -> Result<SEXP, RCoerceError> {
        Ok(vec![f64::from(self.days), f64::from(self.days) * 24.0].into_sexp())
    }

    /// Text, returned as a `String` rather than a `SEXP`.
    #[miniextendr(as = "character")]
    pub fn as_character(&self) -> Result<String, RCoerceError> {
        Ok(format!("{} days", self.days))
    }

    /// One row of days and hours.
    #[miniextendr(as = "matrix")]
    pub fn as_matrix(&self) -> Result<SEXP, RCoerceError> {
        // SAFETY: R's main thread; both vectors are rooted while attached.
        unsafe {
            let cells = OwnedProtect::new(vec![self.days, self.days * 24].into_sexp());
            let dim = OwnedProtect::new(vec![1, 2].into_sexp());
            cells.get().set_dim(dim.get());
            Ok(cells.get())
        }
    }

    /// Days and hours without a dimension.
    #[miniextendr(as = "vector")]
    pub fn as_vector(&self) -> Result<SEXP, RCoerceError> {
        Ok(vec![self.days, self.days * 24].into_sexp())
    }

    /// The day of the week, counted from a Thursday.
    #[miniextendr(as = "factor")]
    pub fn as_factor(&self) -> Result<SEXP, RCoerceError> {
        let day = self.days.rem_euclid(7) + 1;
        Ok(build_factor_with_levels(
            &[day],
            &["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"],
        ))
    }

    /// The date that many days after 1970-01-01.
    #[miniextendr(as = "Date")]
    pub fn as_date(&self) -> Result<SEXP, RCoerceError> {
        // SAFETY: R's main thread; both vectors are rooted while attached.
        unsafe {
            let days = OwnedProtect::new(f64::from(self.days).into_sexp());
            let class = OwnedProtect::new("Date".into_sexp());
            days.get().set_class(class.get());
            Ok(days.get())
        }
    }

    /// Midnight UTC of that date.
    #[miniextendr(as = "POSIXct")]
    pub fn as_posixct(&self) -> Result<SEXP, RCoerceError> {
        // SAFETY: R's main thread; both vectors are rooted while attached.
        unsafe {
            let seconds = OwnedProtect::new((f64::from(self.days) * 86_400.0).into_sexp());
            let class = OwnedProtect::new(vec!["POSIXct", "POSIXt"].into_sexp());
            seconds.get().set_class(class.get());
            Ok(seconds.get())
        }
    }

    /// Days as the real part, hours as the imaginary part.
    #[miniextendr(as = "complex")]
    pub fn as_complex(&self) -> Result<SEXP, RCoerceError> {
        Ok(Rcomplex {
            r: f64::from(self.days),
            i: f64::from(self.days) * 24.0,
        }
        .into_sexp())
    }

    /// The days in one byte, refused when they don't fit.
    #[miniextendr(as = "raw")]
    pub fn as_raw(&self) -> Result<SEXP, RCoerceError> {
        let byte = u8::try_from(self.days).map_err(|_| RCoerceError::PrecisionLoss {
            message: format!("{} doesn't fit in a byte", self.days),
        })?;
        Ok(vec![byte].into_sexp())
    }

    /// An environment holding `days`.
    #[miniextendr(as = "environment")]
    pub fn as_environment(&self) -> Result<SEXP, RCoerceError> {
        // SAFETY: R's main thread, and the base environment is always reachable.
        unsafe {
            r_eval_str(
                &format!("list2env(list(days = {}L))", self.days),
                sys::R_BaseEnv,
            )
            .map_err(|e| RCoerceError::Custom(e.to_string()))
        }
    }

    /// A function that adds the days to its argument.
    #[miniextendr(as = "function")]
    pub fn as_function(&self) -> Result<SEXP, RCoerceError> {
        // SAFETY: R's main thread, and the base environment is always reachable.
        unsafe {
            r_eval_str(&format!("function(x) x + {}L", self.days), sys::R_BaseEnv)
                .map_err(|e| RCoerceError::Custom(e.to_string()))
        }
    }
}

/// Convert through the traits, as Rust code generic over `RCoerce*` does.
/// @param x A `CoerceTargets` object.
/// @param to The `as` target whose trait is used.
#[miniextendr]
pub fn coerce_target_through_trait(x: &CoerceTargets, to: &str) -> Result<SEXP, RCoerceError> {
    match to {
        "logical" => RCoerceLogical::as_logical(x),
        "double" => RCoerceNumeric::as_numeric(x),
        "matrix" => RCoerceMatrix::as_matrix(x),
        "vector" => RCoerceVector::as_vector(x),
        "factor" => RCoerceFactor::as_factor(x),
        "Date" => RCoerceDate::as_date(x),
        "POSIXct" => RCoercePOSIXct::as_posixct(x),
        "complex" => RCoerceComplex::as_complex(x),
        "raw" => RCoerceRaw::as_raw(x),
        "environment" => RCoerceEnvironment::as_environment(x),
        "function" => RCoerceFunction::as_function(x),
        _ => Err(RCoerceError::NotSupported {
            from: "CoerceTargets",
            to: "that class",
        }),
    }
}
