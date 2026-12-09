//! Tests for `#[miniextendr(as = "...")]` attribute and R's `as.<class>()` coercion methods.
//!
//! These tests verify that the `as = "..."` attribute generates proper S3 methods
//! for R's coercion generics like `as.data.frame()`, `as.list()`, `as.character()`.

use miniextendr_api::r_coerce::RCoerceError;
use miniextendr_api::{
    ExternalPtr, IntoR, List, ListBuilder, OwnedProtect, ProtectScope, SEXP, SEXPTYPE, SexpExt,
    miniextendr, sys,
};

/// Test struct for `as.<class>` coercion methods.
///
/// This struct contains sample data to test conversion to data.frame, list, and character.
#[derive(ExternalPtr)]
pub struct RCoerceTestData {
    names: Vec<String>,
    values: Vec<f64>,
}

/// Text representations offered by `as.character.RCoerceTestData`.
#[derive(Clone, Copy, miniextendr_api::MatchArg)]
pub enum CoercionTextStyle {
    Summary,
    Names,
}

/// Another test struct that returns errors for certain conversions.
#[derive(ExternalPtr)]
pub struct RCoerceErrorTest {
    is_empty: bool,
}

// region: RCoerceTestData impl

/// @title as.<class>() Coercion Test Type
/// @name RCoerceTestData
/// @description Test type for as.data.frame, as.list, and as.character methods
#[miniextendr(s3)]
impl RCoerceTestData {
    /// Create a new test data object.
    /// @param names Character vector of names.
    /// @param values Numeric vector of values.
    pub fn new(names: Vec<String>, values: Vec<f64>) -> Self {
        Self { names, values }
    }

    /// Get the number of items.
    pub fn len(&self) -> i32 {
        self.values.len() as i32
    }

    /// Convert to data.frame.
    ///
    /// Creates a data.frame with columns "name" and "value".
    #[miniextendr(as = "data.frame")]
    pub fn as_data_frame(&self) -> Result<List, RCoerceError> {
        if self.names.len() != self.values.len() {
            return Err(RCoerceError::InvalidData {
                message: "names and values must have same length".into(),
            });
        }

        // Build a data.frame with two columns of different types
        let n = self.names.len();
        unsafe {
            let scope = ProtectScope::new();
            let builder = ListBuilder::new(&scope, 2);

            // Column 1: character (names)
            let names_col = scope.protect_raw(self.names.clone().into_sexp());
            builder.set(0, names_col);

            // Column 2: numeric (values)
            let values_col = scope.protect_raw(self.values.clone().into_sexp());
            builder.set(1, values_col);

            let list = builder
                .into_list()
                .set_names_str(&["name", "value"])
                .set_class_str(&["data.frame"])
                .set_row_names_int(n);

            Ok(list)
        }
    }

    /// Convert to list.
    ///
    /// Creates a list with "names" and "values" elements.
    #[miniextendr(as = "list")]
    pub fn as_list(&self) -> Result<List, RCoerceError> {
        unsafe {
            let scope = ProtectScope::new();
            let builder = ListBuilder::new(&scope, 2);

            // Element 1: names
            let names_el = scope.protect_raw(self.names.clone().into_sexp());
            builder.set(0, names_el);

            // Element 2: values
            let values_el = scope.protect_raw(self.values.clone().into_sexp());
            builder.set(1, values_el);

            Ok(builder.into_list().set_names_str(&["names", "values"]))
        }
    }

    /// Convert to character representation.
    ///
    /// @param style Summary of the object or its names alone.
    /// @param separator Text between successive names.
    #[miniextendr(
        as = "character",
        match_arg(style),
        no_na(separator),
        defaults(separator = r#"", ""#)
    )]
    pub fn as_character(
        &self,
        style: CoercionTextStyle,
        separator: String,
    ) -> Result<SEXP, RCoerceError> {
        let names = self.names.join(&separator);
        let desc = match style {
            CoercionTextStyle::Summary => {
                format!("RCoerceTestData({} items: {names})", self.values.len())
            }
            CoercionTextStyle::Names => names,
        };

        // Create a character vector of length 1
        unsafe {
            let result = OwnedProtect::new(sys::Rf_allocVector(SEXPTYPE::STRSXP, 1));
            result.get().set_string_elt(0, SEXP::charsxp(&desc));
            Ok(result.into_sexp())
        }
    }

    /// Convert to numeric vector.
    ///
    /// Returns the values as a numeric vector.
    #[miniextendr(as = "numeric")]
    pub fn as_numeric(&self) -> Result<SEXP, RCoerceError> {
        Ok(self.values.clone().into_sexp())
    }

    /// Convert to integer vector.
    ///
    /// Returns the values truncated to integers.
    #[miniextendr(as = "integer")]
    pub fn as_integer(&self) -> Result<SEXP, RCoerceError> {
        let ints: Vec<i32> = self.values.iter().map(|&v| v as i32).collect();
        Ok(ints.into_sexp())
    }
}
// endregion

// region: RCoerceErrorTest impl - tests error handling

/// @title as.<class>() Error Test Type
/// @name RCoerceErrorTest
#[miniextendr(s3)]
impl RCoerceErrorTest {
    /// Create a new error test object.
    /// @param is_empty Logical; if TRUE, triggers error on as.data.frame.
    pub fn new(is_empty: bool) -> Self {
        Self { is_empty }
    }

    /// Convert to data.frame - fails when empty.
    #[miniextendr(as = "data.frame")]
    pub fn as_data_frame(&self) -> Result<List, RCoerceError> {
        if self.is_empty {
            return Err(RCoerceError::InvalidData {
                message: "cannot create data.frame from empty data".into(),
            });
        }

        unsafe {
            let scope = ProtectScope::new();
            let builder = ListBuilder::new(&scope, 1);

            let values_col = scope.protect_raw(vec![42.0_f64].into_sexp());
            builder.set(0, values_col);

            Ok(builder
                .into_list()
                .set_names_str(&["value"])
                .set_class_str(&["data.frame"])
                .set_row_names_int(1))
        }
    }

    /// Convert to list - always returns "not supported" error.
    #[miniextendr(as = "list")]
    pub fn as_list(&self) -> Result<List, RCoerceError> {
        Err(RCoerceError::NotSupported {
            from: "RCoerceErrorTest",
            to: "list",
        })
    }

    /// Convert to character - custom error message.
    #[miniextendr(as = "character")]
    pub fn as_character(&self) -> Result<SEXP, RCoerceError> {
        Err(RCoerceError::Custom("intentional error for testing".into()))
    }
}
// endregion
