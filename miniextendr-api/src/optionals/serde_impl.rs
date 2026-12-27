//! Integration with the `serde` crate for JSON serialization.
//!
//! Provides adapter traits for serializing Rust types to JSON and deserializing
//! from JSON strings in R.
//!
//! **`SEXPTYPE` literals here are chosen by the *runtime* JSON value (#882),**
//! not a compile-time Rust type — a `serde_json::Value` decides at runtime whether
//! it becomes `LGLSXP`/`INTSXP`/`REALSXP`/`STRSXP`/`VECSXP`. There is no `T` to
//! derive the tag from, so the literals are load-bearing — leave them.
//!
//! | Rust Trait | Adapter Trait | Use Case |
//! |------------|---------------|----------|
//! | `serde::Serialize` | `RSerialize` | Convert Rust → JSON string |
//! | `serde::Deserialize` | `RDeserialize` | Parse JSON string → Rust |
//!
//! # Features
//!
//! Enable this module with the `serde_json` feature:
//!
//! ```toml
//! [dependencies]
//! miniextendr-api = { version = "0.1", features = ["serde_json"] }
//! ```
//!
//! # Example
//!
//! ```
//! use miniextendr_api::serde_impl::{RDeserialize, RSerialize};
//! use serde::{Deserialize, Serialize};
//!
//! #[derive(Serialize, Deserialize)]
//! struct Config { name: String, enabled: bool }
//!
//! let config = Config::from_json_result(r#"{"name":"test","enabled":true}"#).unwrap();
//! assert!(config.enabled);
//! assert_eq!(config.to_json().unwrap(), r#"{"name":"test","enabled":true}"#);
//! ```
//! # Error Handling
//!
//! - `to_json()` returns `Result<String, String>` - errors include serialization failures
//! - `from_json()` returns `Option<Self>` - returns None on parse failure
//! - For more detailed error information, use `from_json_result()`

pub use serde::{Deserialize, Serialize};
pub use serde_json;
pub use serde_json::Value as JsonValue;

// region: JSON conversion options

/// How to handle NA values when converting R to JSON.
#[derive(Debug, Clone, Default)]
pub enum NaHandling {
    /// Convert NA to JSON null (default).
    #[default]
    Null,
    /// Return an error when NA is encountered.
    Error,
    /// Convert NA to a custom string value.
    String(String),
}

/// How to handle special float values (NaN, Inf) when converting R to JSON.
#[derive(Debug, Clone, Default)]
pub enum SpecialFloatHandling {
    /// Return an error (default) - JSON has no representation for these.
    #[default]
    Error,
    /// Convert to JSON null.
    Null,
    /// Convert to a string representation ("NaN", "Infinity", "-Infinity").
    String,
}

/// How to serialize R factors to JSON.
#[derive(Debug, Clone, Default)]
pub enum FactorHandling {
    /// Use the factor level label as a string (default).
    #[default]
    Label,
    /// Use the factor level index as an integer (1-based, matching R).
    Index,
    /// Return an error when a factor is encountered.
    Error,
}

/// How to write a data frame to JSON.
#[derive(Debug, Clone, Default)]
pub enum DataFrameHandling {
    /// An object with one array per column (default):
    /// `{"id":["a","b"],"dose":[1.0,2.0]}`. A column is an array for any number
    /// of rows, also for one.
    #[default]
    Columns,
    /// An array with one object per row:
    /// `[{"id":"a","dose":1.0},{"id":"b","dose":2.0}]`. A column that is itself
    /// a data frame gives each row an object, and a list column the element of
    /// the row. The row names are not written.
    Rows,
}

/// How to write a whole R double (`5`, `c(1, 2)`) to JSON.
///
/// A number typed in R without the `L` suffix is a double, so `5` becomes the
/// JSON float `5.0`. Code that wants an integer fails on that:
/// [`JsonValue::as_u64`] gives `None`, and [`serde_json::from_value`] refuses
/// it for an integer field. [`JsonOptions`] shows a struct read with
/// [`Integer`](Self::Integer).
#[derive(Debug, Clone, Default)]
pub enum WholeNumberHandling {
    /// Write every double as a float, `5` as `5.0` (default).
    #[default]
    Float,
    /// Write a double as an integer when that is exact: it has no fractional
    /// part and its magnitude is below 2^53, from where on a double can stand
    /// for more than one integer. `5` is `5` and `-5` is `-5`. Every other
    /// double stays a float: `2.5`, `1e300`, and `-0.0`, whose sign an
    /// integer would lose.
    Integer,
}

/// What a JSON array becomes in R.
#[derive(Debug, Clone, Default)]
pub enum ArrayHandling {
    /// A vector when its elements are all numbers, all strings or all booleans,
    /// else a list (default): `[1, 2]` is `c(1L, 2L)` and `[1, "a"]` is
    /// `list(1L, "a")`.
    #[default]
    Vector,
    /// Always a list, so that the type in R does not depend on the values:
    /// `[1, 2]` is `list(1L, 2L)`.
    List,
}

/// Options for converting R objects to JSON, and with
/// [`json_into_sexp_with`] for the way back.
///
/// # Example
///
/// ```rust,ignore
/// use miniextendr_api::serde_impl::{JsonOptions, NaHandling, SpecialFloatHandling};
///
/// let opts = JsonOptions::default()
///     .na(NaHandling::String("NA".into()))
///     .nan(SpecialFloatHandling::Null)
///     .inf(SpecialFloatHandling::String);
///
/// let json = json_from_sexp_with(sexp, &opts)?;
/// ```
///
/// # Whole numbers
///
/// `whole_number` applies to each double on its own, in scalars, vectors,
/// nested lists and data frame columns: `c(1, 2.5)` becomes `[1, 2.5]`. A JSON
/// array has no element type, so an element is written as it would be alone,
/// and a fraction or an `NA` elsewhere in the vector doesn't change it.
///
/// A class on a double vector is not read, with either choice. A `Date` is
/// its number of days since 1970-01-01, a `POSIXct` its number of seconds, so
/// [`WholeNumberHandling::Integer`] writes days and whole seconds as integers
/// and a time with a fraction of a second as a float.
///
/// [`json_into_sexp`] reads an integer back as an R integer when one holds it,
/// so `5` comes back as `5L`; a float stays a double.
///
/// To fill a Rust type, try [`from_r`](crate::serde::from_r) or
/// [`AsDeserialize`](crate::serde::AsDeserialize) first. They need no JSON
/// value and read whole doubles into `i32`, `i64`, `u32` and `u64` fields.
/// Inside a `#[serde(flatten)]` struct or an internally tagged enum they
/// can't, because serde stores the value there before it knows the field's
/// type. This option is for those, and for code that needs a [`JsonValue`]:
///
/// ```rust,ignore
/// #[derive(serde::Deserialize)]
/// struct Run { seed: u64, sizes: Vec<u32> }
///
/// // run(list(seed = 42, sizes = c(10, 20)))
/// #[miniextendr]
/// fn run(settings: SEXP) -> Result<String, String> {
///     let opts = JsonOptions::new().whole_number(WholeNumberHandling::Integer);
///     let json = json_from_sexp_with(settings, &opts).map_err(|e| e.to_string())?;
///     let run: Run = serde_json::from_value(json).map_err(|e| e.to_string())?;
///     Ok(format!("{} {:?}", run.seed, run.sizes))
/// }
/// ```
#[derive(Debug, Clone, Default)]
pub struct JsonOptions {
    /// How to handle NA values.
    pub na: NaHandling,
    /// How to handle NaN values.
    pub nan: SpecialFloatHandling,
    /// How to handle Inf/-Inf values.
    pub inf: SpecialFloatHandling,
    /// How to serialize factors.
    pub factor: FactorHandling,
    /// How to write whole doubles.
    pub whole_number: WholeNumberHandling,
    /// How to write data frames.
    pub data_frame: DataFrameHandling,
    /// What an array becomes in R. The one option of [`json_into_sexp_with`],
    /// which reads none of the others.
    pub array: ArrayHandling,
}

impl JsonOptions {
    /// Create new options with defaults (NA→null, NaN/Inf→error, factors→labels,
    /// doubles→floats).
    pub fn new() -> Self {
        Self::default()
    }

    /// Create strict options (all special values cause errors).
    pub fn strict() -> Self {
        Self {
            na: NaHandling::Error,
            nan: SpecialFloatHandling::Error,
            inf: SpecialFloatHandling::Error,
            factor: FactorHandling::Label,
            whole_number: WholeNumberHandling::Float,
            data_frame: DataFrameHandling::Columns,
            array: ArrayHandling::Vector,
        }
    }

    /// Create permissive options (all special values become null).
    pub fn permissive() -> Self {
        Self {
            na: NaHandling::Null,
            nan: SpecialFloatHandling::Null,
            inf: SpecialFloatHandling::Null,
            factor: FactorHandling::Label,
            whole_number: WholeNumberHandling::Float,
            data_frame: DataFrameHandling::Columns,
            array: ArrayHandling::Vector,
        }
    }

    /// Set NA handling.
    pub fn na(mut self, handling: NaHandling) -> Self {
        self.na = handling;
        self
    }

    /// Set NaN handling.
    pub fn nan(mut self, handling: SpecialFloatHandling) -> Self {
        self.nan = handling;
        self
    }

    /// Set Inf handling.
    pub fn inf(mut self, handling: SpecialFloatHandling) -> Self {
        self.inf = handling;
        self
    }

    /// Set data frame handling.
    pub fn data_frame(mut self, handling: DataFrameHandling) -> Self {
        self.data_frame = handling;
        self
    }

    /// Set what an array becomes in R.
    pub fn array(mut self, handling: ArrayHandling) -> Self {
        self.array = handling;
        self
    }

    /// Set factor handling.
    pub fn factor(mut self, handling: FactorHandling) -> Self {
        self.factor = handling;
        self
    }

    /// Set whole-number handling.
    pub fn whole_number(mut self, handling: WholeNumberHandling) -> Self {
        self.whole_number = handling;
        self
    }
}
use crate::coerce::TryCoerce;
use crate::from_r::{
    BatchedErrors, SexpClassError, SexpError, TryFromSexp, impl_option_try_from_sexp,
    impl_vec_option_try_from_sexp_list, impl_vec_try_from_sexp_list, try_charsxp_to_str,
};
use crate::gc_protect::OwnedProtect;
use crate::into_r::IntoR;
use crate::sys::Rf_allocVector;
use crate::{IsNA, SEXP, SEXPTYPE, SexpExt};

/// Adapter trait for [`serde::Serialize`].
///
/// Provides JSON serialization for R, allowing Rust types to be converted
/// to JSON strings for storage, transmission, or interop with other tools.
///
/// # Example
///
/// ```
/// use miniextendr_api::serde_impl::RSerialize;
///
/// assert_eq!([2, 3].to_json().unwrap(), "[2,3]");
/// ```
pub trait RSerialize {
    /// Serialize to a compact JSON string.
    ///
    /// Returns `Ok(json_string)` on success, `Err(error_message)` on failure.
    fn to_json(&self) -> Result<String, String>;

    /// Serialize to a pretty-printed JSON string with indentation.
    ///
    /// Returns `Ok(json_string)` on success, `Err(error_message)` on failure.
    fn to_json_pretty(&self) -> Result<String, String>;
}

impl<T: Serialize> RSerialize for T {
    fn to_json(&self) -> Result<String, String> {
        serde_json::to_string(self).map_err(|e| e.to_string())
    }

    fn to_json_pretty(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| e.to_string())
    }
}

/// Adapter trait for [`serde::Deserialize`].
///
/// Provides JSON deserialization for R, allowing JSON strings to be parsed
/// into Rust types.
///
/// # Methods
///
/// - `from_json(s)` - Parse JSON string, returning None on failure
/// - `from_json_result(s)` - Parse JSON string with detailed error
///
/// # Example
///
/// ```
/// use miniextendr_api::serde_impl::RDeserialize;
///
/// assert_eq!(Vec::<i32>::from_json("[2,3]"), Some(vec![2, 3]));
/// ```
pub trait RDeserialize: Sized {
    /// Parse a JSON string into this type.
    ///
    /// Returns `Some(value)` on success, `None` on parse failure.
    /// The None case maps to NULL in R.
    fn from_json(s: &str) -> Option<Self>;

    /// Parse a JSON string with detailed error information.
    ///
    /// Returns `Ok(value)` on success, `Err(error_message)` on failure.
    fn from_json_result(s: &str) -> Result<Self, String>;
}

impl<T: for<'de> Deserialize<'de>> RDeserialize for T {
    fn from_json(s: &str) -> Option<Self> {
        serde_json::from_str(s).ok()
    }

    fn from_json_result(s: &str) -> Result<Self, String> {
        serde_json::from_str(s).map_err(|e| e.to_string())
    }
}
// endregion

// region: serde_json::Value <-> R Bridge

/// Convert an R object to a JSON value with custom options.
///
/// # Example
///
/// ```rust,ignore
/// let opts = JsonOptions::default()
///     .na(NaHandling::String("NA".into()))
///     .nan(SpecialFloatHandling::Null);
/// let json = json_from_sexp_with(sexp, &opts)?;
/// ```
pub fn json_from_sexp_with(sexp: SEXP, opts: &JsonOptions) -> Result<JsonValue, SexpError> {
    sexp_to_json_value(sexp, opts, false).map_err(from_the_top)
}

/// The path of an error, without the `$` in front of its first name.
fn from_the_top(error: SexpError) -> SexpError {
    match error {
        SexpError::Entry { name, error } => SexpError::Entry {
            name: name.strip_prefix('$').unwrap_or(&name).to_owned(),
            error,
        },
        other => other,
    }
}

/// `error` one `step` further in, such as `$dose` or `[[2]]`.
fn within(mut step: String, error: SexpError) -> SexpError {
    match error {
        SexpError::Entry { name, error } => {
            step.push_str(&name);
            SexpError::Entry { name: step, error }
        }
        error => SexpError::Entry {
            name: step,
            error: Box::new(error),
        },
    }
}

/// Convert an R object to a JSON value with default options.
///
/// Mapping rules (R -> JSON):
/// - `NULL` -> `Null`
/// - Scalar `LGLSXP` -> `Bool` (NA -> `Null`)
/// - Scalar `INTSXP` -> `Number` (NA -> `Null`)
/// - Scalar `REALSXP` -> `Number`, a float also for a whole number (NA -> `Null`,
///   NaN/Inf -> error; see [`JsonOptions::whole_number`])
/// - Scalar `STRSXP` -> `String` (NA -> `Null`)
/// - Vector of any other length -> `Array`. `I(5)` is an array of one: `I()`
///   says that a vector of length one is no single value
/// - Named `VECSXP` -> `Object` (an NA name becomes `V` plus its 1-based position)
/// - Unnamed `VECSXP` -> `Array`
/// - Factor -> `String` (via levels)
/// - Data frame -> `Object` with an `Array` per column, of any length (see
///   [`JsonOptions::data_frame`])
///
/// # Errors
///
/// Returns an error for:
/// - `NaN` or `Inf` values (JSON has no representation)
/// - List names resolving to the same JSON key, including generated names
/// - Unsupported R types (e.g., CLOSXP, ENVSXP)
///
/// An error inside a list says where, as R code reaches the value: `entry
/// 'visits[[2]]$dose': NA is not allowed`.
pub fn json_from_sexp(sexp: SEXP) -> Result<JsonValue, SexpError> {
    json_from_sexp_with(sexp, &JsonOptions::default())
}

/// Convert R to JSON with strict NA handling (errors on NA).
pub fn json_from_sexp_strict(sexp: SEXP) -> Result<JsonValue, SexpError> {
    json_from_sexp_with(sexp, &JsonOptions::strict())
}

/// Convert R to JSON with permissive handling (NA/NaN/Inf -> Null).
pub fn json_from_sexp_permissive(sexp: SEXP) -> Result<JsonValue, SexpError> {
    json_from_sexp_with(sexp, &JsonOptions::permissive())
}

/// Convert a named R list to a JSON object with custom options.
///
/// `serde_json::Map<String, JsonValue>` is also an argument type of its own,
/// read this way with the default options. The names are the keys, and the
/// elements convert as in [`json_from_sexp_with`].
///
/// - An empty list is an empty object, with or without a `names` attribute.
/// - Every element needs a name: an unnamed list and an `NA` or empty name are
///   errors. [`JsonValue`] is more lenient. It reads an unnamed list as an
///   array, `""` as a key, and an `NA` name as `V` plus its position.
/// - A repeated name is an error, as for [`JsonValue`].
/// - `NULL`, an atomic vector (a named one too) and any other object are
///   errors. `Option<serde_json::Map<..>>` reads `NULL` as `None`.
/// - A data frame gives its columns, whatever [`JsonOptions::data_frame`] says,
///   since rows are no object. The option applies to the frames inside it.
///
/// # Key order
///
/// serde_json keeps an object's keys sorted, so a list that goes through Rust
/// comes back with its elements in the sorted order of their names (by UTF-8
/// bytes, so `"B"` comes before `"a"`). With serde_json's `preserve_order`
/// feature, enabled by any crate of the build, the order of the list stays.
///
/// # Example
///
/// ```rust,ignore
/// // describe(list(name = "a", n = 3)) gives list(n = 3, name = "a", seen = TRUE)
/// #[miniextendr]
/// fn describe(mut x: serde_json::Map<String, JsonValue>) -> serde_json::Map<String, JsonValue> {
///     x.insert("seen".into(), true.into());
///     x
/// }
/// ```
pub fn json_object_from_sexp_with(
    sexp: SEXP,
    opts: &JsonOptions,
) -> Result<serde_json::Map<String, JsonValue>, SexpError> {
    let actual = sexp.type_of();
    if actual != SEXPTYPE::VECSXP {
        return Err(SexpClassError {
            expected: "a named list",
            actual,
        }
        .into());
    }
    if sexp.xlength() == 0 {
        return Ok(serde_json::Map::new());
    }
    // SAFETY: a conversion runs on R's main thread. The names that are checked
    // here are the keys, also when reading them detaches them from the list.
    let names = unsafe { OwnedProtect::new(sexp.get_names()) };
    if names.type_of() != SEXPTYPE::STRSXP {
        return Err(SexpError::InvalidValue("got a list without names".into()));
    }
    let mut unnamed = BatchedErrors::default();
    for (position, i) in (0..names.xlength()).enumerate() {
        let name = names.string_elt(i);
        if name == SEXP::na_string() || name == SEXP::blank_string() {
            unnamed.push(position, || "the name is missing".into());
        }
    }
    if !unnamed.is_empty() {
        return Err(unnamed.into_element_error());
    }
    list_to_json_object(sexp, *names, opts).map_err(from_the_top)
}

/// The elements of the list `sexp` under the keys `names`, which the caller
/// roots: converting an element can run ALTREP code that replaces them.
fn list_to_json_object(
    sexp: SEXP,
    names: SEXP,
    opts: &JsonOptions,
) -> Result<serde_json::Map<String, JsonValue>, SexpError> {
    let is_frame = sexp.is_data_frame();
    let mut map = serde_json::Map::new();
    for (position, i) in (0..sexp.xlength()).enumerate() {
        let charsxp = names.string_elt(i);
        let key = if charsxp == SEXP::na_string() {
            format!("V{}", i + 1) // Auto-name for NA keys
        } else {
            unsafe { try_charsxp_to_str(charsxp) }
                .map_err(|e| crate::from_r::name_refusal(position, &e))?
                .to_string()
        };
        match map.entry(key) {
            serde_json::map::Entry::Vacant(slot) => {
                // SAFETY: a conversion runs on R's main thread. An ALTREP list
                // need not keep an element it has returned, and the element's
                // own callbacks can take it off the list.
                let element = unsafe { OwnedProtect::new(sexp.vector_elt(i)) };
                let value = sexp_to_json_value(*element, opts, is_frame)
                    .map_err(|e| within(format!("${}", slot.key()), e))?;
                slot.insert(value);
            }
            serde_json::map::Entry::Occupied(slot) => {
                return Err(SexpError::DuplicateName(slot.key().clone()));
            }
        }
    }
    Ok(map)
}

/// Helper to handle NA values according to options.
fn handle_na(opts: &JsonOptions) -> Result<JsonValue, SexpError> {
    match &opts.na {
        NaHandling::Null => Ok(JsonValue::Null),
        NaHandling::Error => Err(SexpError::InvalidValue("NA is not allowed".into())),
        NaHandling::String(s) => Ok(JsonValue::String(s.clone())),
    }
}

/// Collect the elements of an atomic vector into a JSON array, batching every
/// element that cannot be represented (its reason and 1-based position) into
/// one error instead of stopping at the first. With `unbox`, one element stands
/// for itself.
fn json_array(
    mut elements: impl ExactSizeIterator<Item = Result<JsonValue, SexpError>>,
    unbox: bool,
) -> Result<JsonValue, SexpError> {
    if unbox
        && elements.len() == 1
        && let Some(single) = elements.next()
    {
        return single;
    }
    let mut out = Vec::with_capacity(elements.len());
    let mut errors = BatchedErrors::default();
    for (i, element) in elements.enumerate() {
        match element {
            Ok(v) => out.push(v),
            Err(e) => errors.push(i, || e.r_reason(false)),
        }
    }
    if errors.is_empty() {
        Ok(JsonValue::Array(out))
    } else {
        Err(errors.into_element_error())
    }
}

/// `column` says that `sexp` is a column of a data frame: an array of one value
/// per row, whatever its length and names. An error inside a list is a
/// [`SexpError::Entry`] named by the steps to it, such as `$visits[[2]]$dose`.
fn sexp_to_json_value(
    sexp: SEXP,
    opts: &JsonOptions,
    column: bool,
) -> Result<JsonValue, SexpError> {
    let sexp_type = sexp.type_of();

    // Handle NULL
    if sexp_type == SEXPTYPE::NILSXP {
        return Ok(JsonValue::Null);
    }

    let unbox = !column && !sexp.inherits_class(c"AsIs");

    if sexp.is_factor() {
        let labels = match opts.factor {
            FactorHandling::Error => {
                return Err(SexpError::InvalidValue("a factor is not allowed".into()));
            }
            FactorHandling::Index => None,
            FactorHandling::Label => {
                // SAFETY: a conversion runs on R's main thread. Reading the
                // codes or the levels can run ALTREP code that replaces the
                // levels, so take the ones the factor has now.
                let levels = unsafe { OwnedProtect::new(sexp.get_levels()) };
                if levels.type_of() != SEXPTYPE::STRSXP {
                    return Err(SexpError::InvalidValue(
                        "malformed factor: levels are not a character vector".into(),
                    ));
                }
                let valid = 1..=levels.xlength();
                Some((levels, valid))
            }
        };
        let codes: &[i32] = unsafe { sexp.as_slice() };
        let to_json = |&code: &i32| {
            if code.is_na() {
                return handle_na(opts);
            }
            let Some((levels, valid)) = &labels else {
                return Ok(JsonValue::from(code));
            };
            let index = isize::try_from(code)
                .ok()
                .filter(|i| valid.contains(i))
                .ok_or_else(|| {
                    SexpError::InvalidValue(format!("code {code} is not a level of the factor"))
                })?;
            let label = levels.string_elt(index - 1);
            if label == SEXP::na_string() {
                handle_na(opts)
            } else {
                unsafe { try_charsxp_to_str(label) }.map(|s| JsonValue::String(s.to_owned()))
            }
        };
        return json_array(codes.iter().map(to_json), unbox);
    }

    let len = sexp.xlength();

    match sexp_type {
        SEXPTYPE::LGLSXP => {
            let elements = (0..len).map(|i| {
                let val = sexp.logical_elt(i);
                if val.is_na() {
                    handle_na(opts)
                } else {
                    Ok(JsonValue::Bool(val != 0))
                }
            });
            json_array(elements, unbox)
        }
        SEXPTYPE::INTSXP => {
            let slice: &[i32] = unsafe { SexpExt::as_slice(&sexp) };
            let elements = slice.iter().map(|&val| {
                if val.is_na() {
                    handle_na(opts)
                } else {
                    Ok(JsonValue::Number(serde_json::Number::from(val)))
                }
            });
            json_array(elements, unbox)
        }
        SEXPTYPE::REALSXP => {
            let slice: &[f64] = unsafe { SexpExt::as_slice(&sexp) };
            json_array(slice.iter().map(|&val| real_to_json(val, opts)), unbox)
        }
        SEXPTYPE::STRSXP => {
            let elements = (0..len).map(|i| {
                let charsxp = sexp.string_elt(i);
                if charsxp == SEXP::na_string() {
                    handle_na(opts)
                } else {
                    unsafe { try_charsxp_to_str(charsxp) }.map(|s| JsonValue::String(s.to_string()))
                }
            });
            json_array(elements, unbox)
        }
        SEXPTYPE::VECSXP => {
            let is_frame = sexp.is_data_frame();
            // SAFETY: a conversion runs on R's main thread.
            let names = unsafe { OwnedProtect::new(sexp.get_names()) };
            let has_names = names.type_of() == SEXPTYPE::STRSXP;

            // The names of a list column name rows, not keys.
            if !has_names || (column && !is_frame) {
                let mut array = Vec::with_capacity(sexp.len());
                for i in 0..len {
                    // SAFETY: as in `list_to_json_object`.
                    let element = unsafe { OwnedProtect::new(sexp.vector_elt(i)) };
                    let value = sexp_to_json_value(*element, opts, false)
                        .map_err(|e| within(format!("[[{}]]", i + 1), e))?;
                    array.push(value);
                }
                return Ok(JsonValue::Array(array));
            }

            let map = list_to_json_object(sexp, *names, opts)?;
            if !is_frame || matches!(opts.data_frame, DataFrameHandling::Columns) {
                return Ok(JsonValue::Object(map));
            }

            let nrow = crate::dataframe::extract_nrow(sexp)?;
            let mut rows = vec![serde_json::Map::new(); nrow];
            for (key, column) in map {
                let cells = match column {
                    JsonValue::Array(cells) if cells.len() == nrow => cells,
                    _ => {
                        return Err(SexpError::InvalidValue(format!(
                            "column '{key}' does not have one value for each of the {nrow} rows"
                        )));
                    }
                };
                for (row, cell) in rows.iter_mut().zip(cells) {
                    row.insert(key.clone(), cell);
                }
            }
            Ok(JsonValue::Array(
                rows.into_iter().map(JsonValue::Object).collect(),
            ))
        }
        _ => Err(SexpError::InvalidValue(format!(
            "unsupported R type for JSON conversion: {:?}",
            sexp_type
        ))),
    }
}

fn real_to_json(val: f64, opts: &JsonOptions) -> Result<JsonValue, SexpError> {
    // NA by R's `R_IsNA` rule (a computed NA counts); other NaNs are handled below.
    if val.is_na() {
        return handle_na(opts);
    }

    // Check for NaN
    if val.is_nan() {
        return match &opts.nan {
            SpecialFloatHandling::Error => Err(SexpError::InvalidValue(
                "NaN cannot be represented in JSON".into(),
            )),
            SpecialFloatHandling::Null => Ok(JsonValue::Null),
            SpecialFloatHandling::String => Ok(JsonValue::String("NaN".into())),
        };
    }

    // Check for Inf
    if val.is_infinite() {
        return match &opts.inf {
            SpecialFloatHandling::Error => Err(SexpError::InvalidValue(
                "Infinity cannot be represented in JSON".into(),
            )),
            SpecialFloatHandling::Null => Ok(JsonValue::Null),
            SpecialFloatHandling::String => {
                if val.is_sign_positive() {
                    Ok(JsonValue::String("Infinity".into()))
                } else {
                    Ok(JsonValue::String("-Infinity".into()))
                }
            }
        };
    }

    if matches!(opts.whole_number, WholeNumberHandling::Integer)
        && let Ok(whole) = TryCoerce::<i64>::try_coerce(val)
        && whole.unsigned_abs() < 1 << f64::MANTISSA_DIGITS
        && (whole != 0 || val.is_sign_positive())
    {
        return Ok(JsonValue::from(whole));
    }

    serde_json::Number::from_f64(val)
        .map(JsonValue::Number)
        .ok_or_else(|| SexpError::InvalidValue("cannot convert f64 to JSON number".into()))
}

// endregion

// region: TryFromSexp for JsonValue

impl TryFromSexp for JsonValue {
    const R_EXPECTATION: Option<&'static str> = Some("a JSON-compatible R value");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        json_from_sexp(sexp)
    }
}
// endregion

// region: TryFromSexp for a JSON object

/// Reads a named list as [`json_object_from_sexp_with`] does with the default
/// options.
impl TryFromSexp for serde_json::Map<String, JsonValue> {
    const R_EXPECTATION: Option<&'static str> = Some("a named list");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        json_object_from_sexp_with(sexp, &JsonOptions::default())
    }
}
// endregion

// region: Option / Vec conversions

// Use macros to implement Option/Vec conversions
impl_option_try_from_sexp!(JsonValue);
impl_vec_try_from_sexp_list!(JsonValue);
impl_vec_option_try_from_sexp_list!(JsonValue);
impl_option_try_from_sexp!(serde_json::Map<String, JsonValue>);
impl_vec_try_from_sexp_list!(serde_json::Map<String, JsonValue>);
impl_vec_option_try_from_sexp_list!(serde_json::Map<String, JsonValue>);
// endregion

// region: IntoR for JsonValue

impl IntoR for JsonValue {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = true;
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        Ok(self.into_sexp())
    }
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        self.try_into_sexp()
    }
    fn into_sexp(self) -> SEXP {
        json_into_sexp(&self)
    }
}

impl IntoR for Option<JsonValue> {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = true;
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        Ok(self.into_sexp())
    }
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        self.try_into_sexp()
    }
    fn into_sexp(self) -> SEXP {
        match self {
            Some(value) => json_into_sexp(&value),
            None => crate::SEXP::nil(),
        }
    }
}

impl IntoR for Vec<JsonValue> {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = true;
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        Ok(self.into_sexp())
    }
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        self.try_into_sexp()
    }
    fn into_sexp(self) -> SEXP {
        let len = self.len();
        let sexp = unsafe {
            OwnedProtect::new(Rf_allocVector(
                SEXPTYPE::VECSXP,
                isize::try_from(len).expect("length exceeds R_xlen_t"),
            ))
        };
        for (i, value) in self.iter().enumerate() {
            sexp.get().set_vector_elt(
                isize::try_from(i).expect("index overflow"),
                json_into_sexp(value),
            )
        }
        // Return the SEXP - guard drops and unprotects
        sexp.get()
    }
}

impl IntoR for Vec<Option<JsonValue>> {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = true;
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        Ok(self.into_sexp())
    }
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        self.try_into_sexp()
    }
    fn into_sexp(self) -> SEXP {
        let len = self.len();
        let sexp = unsafe {
            OwnedProtect::new(Rf_allocVector(
                SEXPTYPE::VECSXP,
                isize::try_from(len).expect("length exceeds R_xlen_t"),
            ))
        };
        for (i, value) in self.iter().enumerate() {
            let elem = match value {
                Some(v) => json_into_sexp(v),
                None => crate::SEXP::nil(),
            };
            sexp.get()
                .set_vector_elt(isize::try_from(i).expect("index overflow"), elem)
        }
        // Return the SEXP - guard drops and unprotects
        sexp.get()
    }
}

/// A named list, the same one as for a [`JsonValue::Object`].
impl IntoR for serde_json::Map<String, JsonValue> {
    type Error = std::convert::Infallible;
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        JsonValue::Object(self).try_into_sexp()
    }
}

/// A named list, or `NULL` for `None`.
impl IntoR for Option<serde_json::Map<String, JsonValue>> {
    type Error = std::convert::Infallible;
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        self.map(JsonValue::Object).try_into_sexp()
    }
}

/// A list of named lists.
impl IntoR for Vec<serde_json::Map<String, JsonValue>> {
    type Error = std::convert::Infallible;
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        let objects: Vec<JsonValue> = self.into_iter().map(JsonValue::Object).collect();
        objects.try_into_sexp()
    }
}

/// A list of named lists, with `NULL` for `None`.
impl IntoR for Vec<Option<serde_json::Map<String, JsonValue>>> {
    type Error = std::convert::Infallible;
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        let objects: Vec<Option<JsonValue>> = self
            .into_iter()
            .map(|object| object.map(JsonValue::Object))
            .collect();
        objects.try_into_sexp()
    }
}

/// Convert a JSON value to an R object. An array whose elements are all numbers,
/// all strings or all booleans becomes a vector, any other array a list.
pub fn json_into_sexp(value: &JsonValue) -> SEXP {
    json_into_sexp_with(value, &JsonOptions::default())
}

/// Check if a JSON number fits in an R integer (i32, excluding NA_integer_).
fn json_number_fits_i32(n: &serde_json::Number) -> bool {
    if let Some(i) = n.as_i64() {
        // i32::MIN is NA_integer_ in R, so exclude it from integer range
        i > i64::from(i32::MIN) && i <= i64::from(i32::MAX)
    } else {
        false
    }
}

/// [`json_into_sexp`] with [`JsonOptions::array`], the option that applies in
/// this direction.
pub fn json_into_sexp_with(value: &JsonValue, opts: &JsonOptions) -> SEXP {
    match value {
        JsonValue::Null => crate::SEXP::nil(),
        JsonValue::Bool(b) => {
            let sexp = unsafe { Rf_allocVector(SEXPTYPE::LGLSXP, 1) };
            sexp.set_logical_elt(0, if *b { 1 } else { 0 });
            sexp
        }
        JsonValue::Number(n) => {
            if json_number_fits_i32(n) {
                let sexp = unsafe { Rf_allocVector(SEXPTYPE::INTSXP, 1) };
                let i = n.as_i64().expect("json_number_fits_i32 verified this");

                sexp.set_integer_elt(
                    0,
                    i32::try_from(i).expect("json_number_fits_i32 verified range"),
                );
                return sexp;
            }
            // Fall back to f64
            let f = n.as_f64().unwrap_or(f64::NAN);
            let sexp = unsafe { Rf_allocVector(SEXPTYPE::REALSXP, 1) };
            sexp.set_real_elt(0, f);
            sexp
        }
        JsonValue::String(s) => s.as_str().into_sexp(),
        JsonValue::Array(arr) => json_array_to_sexp(arr, opts),
        JsonValue::Object(map) => {
            let len = map.len();
            // Protect both sexp and names before recursive calls that may trigger GC
            let sexp = unsafe {
                OwnedProtect::new(Rf_allocVector(
                    SEXPTYPE::VECSXP,
                    isize::try_from(len).expect("length exceeds R_xlen_t"),
                ))
            };
            let names = unsafe {
                OwnedProtect::new(Rf_allocVector(
                    SEXPTYPE::STRSXP,
                    isize::try_from(len).expect("length exceeds R_xlen_t"),
                ))
            };

            for (i, (key, val)) in map.iter().enumerate() {
                let charsxp = SEXP::charsxp(key);
                names
                    .get()
                    .set_string_elt(isize::try_from(i).expect("index overflow"), charsxp);

                sexp.get().set_vector_elt(
                    isize::try_from(i).expect("index overflow"),
                    json_into_sexp_with(val, opts),
                );
            }

            sexp.get().set_names(names.get());
            // Return the SEXP - guards drop and unprotect
            sexp.get()
        }
    }
}

/// Convert a JSON array to an R object, using homogeneous native vectors when possible.
///
/// If all elements share the same JSON type, produces a native R vector:
/// - All bools -> LGLSXP (logical vector)
/// - All integers (fitting i32) -> INTSXP (integer vector)
/// - All numbers -> REALSXP (numeric vector)
/// - All strings -> STRSXP (character vector)
///
/// Mixed-type or nested arrays fall back to VECSXP (R list), and so does every
/// array with [`ArrayHandling::List`].
fn json_array_to_sexp(arr: &[JsonValue], opts: &JsonOptions) -> SEXP {
    if arr.is_empty() {
        return unsafe { Rf_allocVector(SEXPTYPE::VECSXP, 0) };
    }

    let kind = std::mem::discriminant(&arr[0]);
    if matches!(opts.array, ArrayHandling::Vector)
        && arr[1..].iter().all(|v| std::mem::discriminant(v) == kind)
    {
        match &arr[0] {
            JsonValue::Bool(_) => {
                let sexp = unsafe {
                    Rf_allocVector(
                        SEXPTYPE::LGLSXP,
                        isize::try_from(arr.len()).expect("length exceeds R_xlen_t"),
                    )
                };
                for (i, v) in arr.iter().enumerate() {
                    if let JsonValue::Bool(b) = v {
                        sexp.set_logical_elt(
                            isize::try_from(i).expect("index overflow"),
                            if *b { 1 } else { 0 },
                        )
                    }
                }
                return sexp;
            }
            JsonValue::Number(_) => {
                // Check if all fit in i32 (excluding NA_integer_)
                let all_i32 = arr.iter().all(|v| {
                    if let JsonValue::Number(n) = v {
                        json_number_fits_i32(n)
                    } else {
                        false
                    }
                });

                if all_i32 {
                    let (sexp, dst) = unsafe { crate::into_r::alloc_r_vector::<i32>(arr.len()) };
                    for (slot, v) in dst.iter_mut().zip(arr) {
                        if let JsonValue::Number(n) = v {
                            let i64_val = n.as_i64().expect("all_i32 check verified this");
                            slot.write(
                                i32::try_from(i64_val).expect("all_i32 check verified range"),
                            );
                        }
                    }
                    return sexp;
                }

                // Fall back to f64
                let (sexp, dst) = unsafe { crate::into_r::alloc_r_vector::<f64>(arr.len()) };
                for (slot, v) in dst.iter_mut().zip(arr) {
                    if let JsonValue::Number(n) = v {
                        slot.write(n.as_f64().unwrap_or(f64::NAN));
                    }
                }
                return sexp;
            }
            JsonValue::String(_) => {
                return crate::into_r::str_iter_to_strsxp(
                    arr.iter()
                        .map(|value| value.as_str().expect("homogeneous string array")),
                );
            }
            _ => {
                // Null, Array, Object - fall through to generic list
            }
        }
    }

    // Heterogeneous or complex types -> list
    let sexp = unsafe {
        OwnedProtect::new(Rf_allocVector(
            SEXPTYPE::VECSXP,
            isize::try_from(arr.len()).expect("length exceeds R_xlen_t"),
        ))
    };
    for (i, elem) in arr.iter().enumerate() {
        sexp.get().set_vector_elt(
            isize::try_from(i).expect("index overflow"),
            json_into_sexp_with(elem, opts),
        )
    }
    sexp.get()
}

/// Adapter trait for JSON value inspection.
///
/// Import the trait to call these methods on a [`JsonValue`].
pub trait RJsonValueOps {
    /// Check if this is a null value.
    fn is_null(&self) -> bool;
    /// Check if this is a boolean.
    fn is_boolean(&self) -> bool;
    /// Check if this is a number.
    fn is_number(&self) -> bool;
    /// Check if this is a string.
    fn is_string(&self) -> bool;
    /// Check if this is an array.
    fn is_array(&self) -> bool;
    /// Check if this is an object.
    fn is_object(&self) -> bool;
    /// Get the type name.
    fn type_name(&self) -> String;
    /// Serialize to compact JSON string.
    fn to_json_string(&self) -> String;
    /// Serialize to pretty JSON string.
    fn to_json_string_pretty(&self) -> String;
    /// Get as boolean if this is a boolean.
    fn as_bool(&self) -> Option<bool>;
    /// Get as integer if this is an integer.
    fn as_i64(&self) -> Option<i64>;
    /// Get as float if this is a number.
    fn as_f64(&self) -> Option<f64>;
    /// Get as string if this is a string.
    fn as_str(&self) -> Option<String>;
    /// Get array length if this is an array.
    fn array_len(&self) -> Option<usize>;
    /// Get object keys if this is an object.
    fn object_keys(&self) -> Vec<String>;
}

impl RJsonValueOps for JsonValue {
    fn is_null(&self) -> bool {
        JsonValue::is_null(self)
    }
    fn is_boolean(&self) -> bool {
        JsonValue::is_boolean(self)
    }
    fn is_number(&self) -> bool {
        JsonValue::is_number(self)
    }
    fn is_string(&self) -> bool {
        JsonValue::is_string(self)
    }
    fn is_array(&self) -> bool {
        JsonValue::is_array(self)
    }
    fn is_object(&self) -> bool {
        JsonValue::is_object(self)
    }
    fn type_name(&self) -> String {
        match self {
            JsonValue::Null => "null".to_string(),
            JsonValue::Bool(_) => "boolean".to_string(),
            JsonValue::Number(_) => "number".to_string(),
            JsonValue::String(_) => "string".to_string(),
            JsonValue::Array(_) => "array".to_string(),
            JsonValue::Object(_) => "object".to_string(),
        }
    }
    fn to_json_string(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
    fn to_json_string_pretty(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
    fn as_bool(&self) -> Option<bool> {
        JsonValue::as_bool(self)
    }
    fn as_i64(&self) -> Option<i64> {
        JsonValue::as_i64(self)
    }
    fn as_f64(&self) -> Option<f64> {
        JsonValue::as_f64(self)
    }
    fn as_str(&self) -> Option<String> {
        JsonValue::as_str(self).map(|s| s.to_string())
    }
    fn array_len(&self) -> Option<usize> {
        JsonValue::as_array(self).map(Vec::len)
    }
    fn object_keys(&self) -> Vec<String> {
        JsonValue::as_object(self)
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default()
    }
}
// endregion

// region: RJsonBridge: Direct struct <-> R list via serde_json::Value

/// Bridge trait for direct Rust struct to R list conversion via `serde_json::Value`.
///
/// This converts Rust types to/from native R lists without going through
/// a JSON string intermediate. The path is: `Rust struct -> serde_json::Value -> R SEXP`
/// (and vice versa), which avoids the overhead of serializing to and parsing
/// from a JSON string.
///
/// # Example
///
/// ```rust,ignore
/// use serde::{Serialize, Deserialize};
/// use miniextendr_api::serde_impl::RJsonBridge;
///
/// #[derive(Serialize, Deserialize)]
/// struct Config {
///     name: String,
///     value: i32,
///     tags: Vec<String>,
/// }
///
/// // The blanket impl provides to_r_list() and from_r_list() automatically.
/// fn export_config(cfg: &Config) -> Result<SEXP, String> {
///     cfg.to_r_list()
/// }
///
/// fn import_config(sexp: SEXP) -> Result<Config, String> {
///     Config::from_r_list(sexp)
/// }
/// ```
///
/// In R, the result is a native named list:
/// ```r
/// cfg <- export_config(cfg_ptr)
/// cfg$name   # "my-app"
/// cfg$value  # 42L
/// cfg$tags   # c("alpha", "beta")
/// ```
pub trait RJsonBridge: Serialize + for<'de> Deserialize<'de> {
    /// Convert this value to a native R list/vector via `serde_json::Value`.
    ///
    /// The struct is first serialized to a `serde_json::Value` (no string
    /// intermediate), then that value is converted to the appropriate R type.
    /// Serialization errors, including map keys JSON cannot represent, return
    /// the serializer's message before any R object is allocated.
    fn to_r_list(&self) -> Result<SEXP, String>;

    /// Create a value of this type from an R object via `serde_json::Value`.
    ///
    /// The R object is first converted to a `serde_json::Value` with the
    /// default [`JsonOptions`], then deserialized into the target type. An R
    /// double is a JSON float there, so `5` does not fill an integer field
    /// and `5L` does. [`JsonOptions`] shows how to read whole doubles.
    fn from_r_list(sexp: SEXP) -> Result<Self, String>;
}

impl<T: Serialize + for<'de> Deserialize<'de>> RJsonBridge for T {
    fn to_r_list(&self) -> Result<SEXP, String> {
        let value = serde_json::to_value(self).map_err(|e| e.to_string())?;
        Ok(json_into_sexp(&value))
    }

    fn from_r_list(sexp: SEXP) -> Result<Self, String> {
        // Convert R SEXP to serde_json::Value
        let value = json_from_sexp(sexp).map_err(|e| format!("{}", e))?;
        // Deserialize from the Value (no string intermediate)
        serde_json::from_value(value).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests;
// endregion
