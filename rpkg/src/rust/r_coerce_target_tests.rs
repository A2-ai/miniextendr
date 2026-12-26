//! Every `as.<class>()` target in both forms: `CoerceTargets` with
//! `#[miniextendr(as = "...")]` methods, and `CoerceTargetsByTrait` with an
//! impl of every `RCoerce*` trait.

use miniextendr_api::expression::r_eval_str;
use miniextendr_api::r_coerce::{
    RCoerceArray, RCoerceCharacter, RCoerceComplex, RCoerceDataFrame, RCoerceDataTable,
    RCoerceDate, RCoerceEnvironment, RCoerceError, RCoerceFunction, RCoerceInteger, RCoerceList,
    RCoerceLogical, RCoerceMatrix, RCoerceNumeric, RCoercePOSIXct, RCoerceRaw, RCoerceTibble,
    RCoerceTs, RCoerceVector,
};
use miniextendr_api::{
    BuiltDataFrame, DataFrameRow, ExternalPtr, IntoDataFrame, IntoR, List, OwnedProtect, Rcomplex,
    SEXP, SexpExt, miniextendr, sys,
};

/// One row of `as.data.frame()`, `as_tibble()` and `as.data.table()`.
#[derive(Clone, DataFrameRow)]
pub struct CoerceTargetRow {
    days: i32,
    hours: i32,
}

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

    /// One row of days and hours.
    #[miniextendr(as = "data.frame")]
    pub fn as_data_frame(&self) -> Result<BuiltDataFrame, RCoerceError> {
        let row = CoerceTargetRow {
            days: self.days,
            hours: self.days * 24,
        };
        vec![row]
            .into_dataframe()
            .map_err(|e| RCoerceError::Custom(e.to_string()))
    }

    /// Days and hours in a list.
    #[miniextendr(as = "list")]
    pub fn as_list(&self) -> Result<List, RCoerceError> {
        Ok(List::from_values(vec![self.days, self.days * 24]))
    }

    /// The days.
    #[miniextendr(as = "integer")]
    pub fn as_integer(&self) -> Result<i32, RCoerceError> {
        Ok(self.days)
    }

    /// Days and hours in three dimensions.
    #[miniextendr(as = "array")]
    pub fn as_array(&self) -> Result<SEXP, RCoerceError> {
        // SAFETY: R's main thread; both vectors are rooted while attached.
        unsafe {
            let cells = OwnedProtect::new(vec![self.days, self.days * 24].into_sexp());
            let dim = OwnedProtect::new(vec![1, 1, 2].into_sexp());
            cells.get().set_dim(dim.get());
            Ok(cells.get())
        }
    }

    /// Days and hours as a time series.
    #[miniextendr(as = "ts")]
    pub fn as_ts(&self) -> Result<SEXP, RCoerceError> {
        // SAFETY: R's main thread, and the base environment is always reachable.
        unsafe {
            r_eval_str(
                &format!("stats::ts(c({0}, {0} * 24))", self.days),
                sys::R_BaseEnv,
            )
            .map_err(|e| RCoerceError::Custom(e.to_string()))
        }
    }

    /// One row of days and hours.
    #[miniextendr(as = "tibble")]
    pub fn as_tibble(&self) -> Result<SEXP, RCoerceError> {
        // SAFETY: R's main thread, and the base environment is always reachable.
        unsafe {
            r_eval_str(
                &format!("tibble::tibble(days = {0}L, hours = {0}L * 24L)", self.days),
                sys::R_BaseEnv,
            )
            .map_err(|e| RCoerceError::Custom(e.to_string()))
        }
    }

    /// One row of days and hours.
    #[miniextendr(as = "data.table")]
    pub fn as_data_table(&self) -> Result<SEXP, RCoerceError> {
        // SAFETY: R's main thread, and the base environment is always reachable.
        unsafe {
            r_eval_str(
                &format!(
                    "getExportedValue(\"data.table\", \"data.table\")\
                     (days = {0}L, hours = {0}L * 24L)",
                    self.days
                ),
                sys::R_BaseEnv,
            )
            .map_err(|e| RCoerceError::Custom(e.to_string()))
        }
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

/// The same days, converted through an impl of every trait.
#[derive(ExternalPtr)]
pub struct CoerceTargetsByTrait(CoerceTargets);

/// Targets of `as.<class>()`, from the `RCoerce*` traits.
#[miniextendr(env)]
impl CoerceTargetsByTrait {
    /// Create the object.
    /// @param days A whole number of days.
    pub fn new(days: i32) -> Self {
        Self(CoerceTargets { days })
    }
}

#[miniextendr]
impl RCoerceDataFrame for CoerceTargetsByTrait {
    /// One row of days and hours.
    fn as_data_frame(&self) -> Result<BuiltDataFrame, RCoerceError> {
        self.0.as_data_frame()
    }
}

#[miniextendr]
impl RCoerceList for CoerceTargetsByTrait {
    /// Days and hours in a list.
    fn as_list(&self) -> Result<List, RCoerceError> {
        self.0.as_list()
    }
}

#[miniextendr]
impl RCoerceCharacter for CoerceTargetsByTrait {
    /// Text, returned as a `String` rather than a `SEXP`.
    fn as_character(&self) -> Result<String, RCoerceError> {
        self.0.as_character()
    }
}

#[miniextendr]
impl RCoerceNumeric for CoerceTargetsByTrait {
    /// Days and hours, which `as.double()` reads as well.
    fn as_numeric(&self) -> Result<SEXP, RCoerceError> {
        self.0.as_double()
    }
}

#[miniextendr]
impl RCoerceInteger for CoerceTargetsByTrait {
    /// The days.
    fn as_integer(&self) -> Result<i32, RCoerceError> {
        self.0.as_integer()
    }
}

#[miniextendr]
impl RCoerceLogical for CoerceTargetsByTrait {
    /// Whether there are any days.
    fn as_logical(&self) -> Result<SEXP, RCoerceError> {
        self.0.as_logical()
    }
}

#[miniextendr]
impl RCoerceMatrix for CoerceTargetsByTrait {
    /// One row of days and hours.
    fn as_matrix(&self) -> Result<SEXP, RCoerceError> {
        self.0.as_matrix()
    }
}

#[miniextendr]
impl RCoerceArray for CoerceTargetsByTrait {
    /// Days and hours in three dimensions.
    fn as_array(&self) -> Result<SEXP, RCoerceError> {
        self.0.as_array()
    }
}

#[miniextendr]
impl RCoerceVector for CoerceTargetsByTrait {
    /// Days and hours without a dimension.
    fn as_vector(&self) -> Result<SEXP, RCoerceError> {
        self.0.as_vector()
    }
}

#[miniextendr]
impl RCoerceDate for CoerceTargetsByTrait {
    /// The date that many days after 1970-01-01.
    fn as_date(&self) -> Result<SEXP, RCoerceError> {
        self.0.as_date()
    }
}

#[miniextendr]
impl RCoercePOSIXct for CoerceTargetsByTrait {
    /// Midnight UTC of that date.
    fn as_posixct(&self) -> Result<SEXP, RCoerceError> {
        self.0.as_posixct()
    }
}

#[miniextendr]
impl RCoerceComplex for CoerceTargetsByTrait {
    /// Days as the real part, hours as the imaginary part.
    fn as_complex(&self) -> Result<SEXP, RCoerceError> {
        self.0.as_complex()
    }
}

#[miniextendr]
impl RCoerceRaw for CoerceTargetsByTrait {
    /// The days in one byte, refused when they don't fit.
    fn as_raw(&self) -> Result<SEXP, RCoerceError> {
        self.0.as_raw()
    }
}

#[miniextendr]
impl RCoerceEnvironment for CoerceTargetsByTrait {
    /// An environment holding `days`.
    fn as_environment(&self) -> Result<SEXP, RCoerceError> {
        self.0.as_environment()
    }
}

#[miniextendr]
impl RCoerceFunction for CoerceTargetsByTrait {
    /// A function that adds the days to its argument.
    fn as_function(&self) -> Result<SEXP, RCoerceError> {
        self.0.as_function()
    }
}

#[miniextendr]
impl RCoerceTs for CoerceTargetsByTrait {
    /// Days and hours as a time series.
    fn as_ts(&self) -> Result<SEXP, RCoerceError> {
        self.0.as_ts()
    }
}

#[miniextendr]
impl RCoerceTibble for CoerceTargetsByTrait {
    /// One row of days and hours.
    fn as_tibble(&self) -> Result<SEXP, RCoerceError> {
        self.0.as_tibble()
    }
}

#[miniextendr]
impl RCoerceDataTable for CoerceTargetsByTrait {
    /// One row of days and hours.
    fn as_data_table(&self) -> Result<SEXP, RCoerceError> {
        self.0.as_data_table()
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
