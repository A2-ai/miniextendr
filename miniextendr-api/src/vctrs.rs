//! vctrs class construction and trait support.
//!
//! Provides helpers for building vctrs-compatible R objects (vctr, rcrd, list_of)
//! and traits for describing vctrs class metadata from Rust types.
//!
//! No runtime initialization is required — construction helpers use only base R FFI.

use crate::SEXP;

// region: Construction helpers (Phase A)

use crate::gc_protect::{OwnedProtect, ProtectScope, Root};
use crate::list::List;
use crate::sys::Rf_allocVector;
pub use crate::vctrs_payload::{VctrsBase, VctrsElement, VctrsPayload};
use crate::{R_xlen_t, SEXPTYPE, SexpExt};

/// Error type for vctrs object construction.
///
/// # Examples
///
/// ```ignore
/// use miniextendr_api::vctrs::{new_vctr, VctrsBuildError};
///
/// match new_vctr(data, &["my_class"], &[], None) {
///     Ok(sexp) => { /* use the vctrs object */ }
///     Err(VctrsBuildError::NotAVector) => {
///         eprintln!("Data is not a vector");
///     }
///     Err(e) => eprintln!("Build error: {}", e),
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VctrsBuildError {
    /// The data is not a vector type (atomic, list, or expression).
    NotAVector,

    /// List data requires `inherit_base_type = true`.
    ///
    /// When constructing a vctr from a list, `inherit_base_type` must be `true`
    /// (or `None` to use the default) so that "list" appears in the class vector.
    ListRequiresInheritBaseType,

    /// Record fields must all have the same length.
    FieldLengthMismatch {
        /// Name of the field with mismatched length.
        field: String,
        /// Expected length (from first field).
        expected: isize,
        /// Actual length of the mismatched field.
        actual: isize,
    },

    /// Record must have at least one field.
    EmptyRecord,

    /// Record field names must be unique.
    DuplicateFieldName {
        /// The duplicate field name.
        name: String,
    },

    /// Record fields must be named.
    UnnamedFields,

    /// list_of requires at least one of ptype or size.
    MissingPtypeOrSize,

    /// Invalid size (must be non-negative).
    InvalidSize {
        /// The invalid size value.
        size: i32,
    },

    /// R raised an error for the prototype expression of a list_of
    /// ([`VctrsClass::PTYPE`]).
    Ptype {
        /// The expression.
        expr: &'static str,
        /// R's error message.
        message: String,
    },

    /// Class vector must not be empty.
    EmptyClass,
}

impl std::fmt::Display for VctrsBuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VctrsBuildError::NotAVector => {
                write!(f, "data is not a vector type (atomic, list, or expression)")
            }
            VctrsBuildError::ListRequiresInheritBaseType => {
                write!(
                    f,
                    "list data requires inherit_base_type = true (or None for default)"
                )
            }
            VctrsBuildError::FieldLengthMismatch {
                field,
                expected,
                actual,
            } => {
                write!(
                    f,
                    "field '{}' has length {} but expected {}",
                    field, actual, expected
                )
            }
            VctrsBuildError::EmptyRecord => {
                write!(f, "record must have at least one field")
            }
            VctrsBuildError::DuplicateFieldName { name } => {
                write!(f, "duplicate field name: '{}'", name)
            }
            VctrsBuildError::UnnamedFields => {
                write!(f, "record fields must be named")
            }
            VctrsBuildError::MissingPtypeOrSize => {
                write!(f, "list_of requires at least one of ptype or size")
            }
            VctrsBuildError::InvalidSize { size } => {
                write!(f, "invalid size: {} (must be non-negative)", size)
            }
            VctrsBuildError::Ptype { expr, message } => {
                write!(f, "can't evaluate the list_of's ptype `{expr}`: {message}")
            }
            VctrsBuildError::EmptyClass => {
                write!(f, "class vector must not be empty")
            }
        }
    }
}

impl std::error::Error for VctrsBuildError {}

/// The condition a `VctrsBuildError` raises in R: its message, no class or
/// fields. It is [`AsVctrs`](crate::convert::AsVctrs)'s `IntoR::Error`.
impl crate::condition::RConditionData for VctrsBuildError {
    fn message(&self) -> String {
        self.to_string()
    }
}
// endregion

// region: Helper functions

/// Check if a SEXPTYPE is a vector type suitable for vctrs construction.
///
/// Accepts atomic types (logical, integer, real, complex, character, raw),
/// lists (VECSXP), and expression vectors (EXPRSXP).
fn is_vector_type(sexptype: SEXPTYPE) -> bool {
    matches!(
        sexptype,
        SEXPTYPE::LGLSXP
            | SEXPTYPE::INTSXP
            | SEXPTYPE::REALSXP
            | SEXPTYPE::CPLXSXP
            | SEXPTYPE::STRSXP
            | SEXPTYPE::RAWSXP
            | SEXPTYPE::VECSXP
            | SEXPTYPE::EXPRSXP
    )
}

/// Write user classes and the constructor's suffix into one R vector.
///
/// # Safety
///
/// Must be called from R's main thread.
unsafe fn build_class_vector(classes: &[&str], suffix: &[&str]) -> OwnedProtect {
    let n = R_xlen_t::try_from(classes.len() + suffix.len())
        .expect("two slices of strings together fit in isize");
    let class_sexp = unsafe { OwnedProtect::new(Rf_allocVector(SEXPTYPE::STRSXP, n)) };
    for (i, name) in (0..n).zip(classes.iter().chain(suffix)) {
        class_sexp.get().set_string_elt(i, SEXP::charsxp(name));
    }
    class_sexp
}

/// Create an R symbol from a Rust string.
fn install_symbol(name: &str) -> SEXP {
    SEXP::symbol(name)
}

/// Get the R typeof name for a SEXP (e.g., "double", "integer", "list").
///
/// # Safety
///
fn get_typeof_name(sexp: SEXP) -> &'static str {
    sexp.type_of().type_name()
}

/// Repair NA names by replacing them with empty strings.
///
/// Returns `(repaired_sexp, Some(guard))` when a rebuild was necessary so the
/// caller can keep the allocation rooted until `set_names` (or equivalent) has
/// transferred ownership to a parent SEXP.  Returns `(original_names, None)`
/// when no NA values were found and no allocation was made.
///
/// # Safety
///
/// Must be called from R's main thread with a valid STRSXP.
#[must_use]
unsafe fn repair_na_names(names: SEXP) -> (SEXP, Option<OwnedProtect>) {
    let n = names.xlength();
    let mut has_na = false;

    // First pass: check if any NA
    for i in 0..n {
        if names.string_elt(i) == SEXP::na_string() {
            has_na = true;
            break;
        }
    }

    if !has_na {
        return (names, None);
    }

    // Second pass: create repaired copy
    let repaired = unsafe { OwnedProtect::new(Rf_allocVector(SEXPTYPE::STRSXP, n)) };
    for i in 0..n {
        let elem = names.string_elt(i);
        let new_elem = if elem == SEXP::na_string() {
            SEXP::blank_string()
        } else {
            elem
        };
        repaired.get().set_string_elt(i, new_elem);
    }

    // Return the SEXP and the guard. The caller must keep the guard alive until
    // the repaired SEXP has been rooted into its parent (via set_names, etc.).
    let sexp = repaired.get();
    (sexp, Some(repaired))
}
// endregion

// region: new_vctr

/// Create a new vctrs vector object.
///
/// This mirrors `vctrs::new_vctr()` in R, creating an object with the
/// appropriate class structure for vctrs compatibility.
///
/// # Arguments
///
/// * `data` - The underlying data (must be a vector according to vctrs)
/// * `class` - User class names (will be prepended to "vctrs_vctr")
/// * `attrs` - Additional attributes as (name, value) pairs
/// * `inherit_base_type` - Whether to include the base type in the class vector.
///   - `None`: Use default (true for lists, false otherwise)
///   - `Some(true)`: Include base type (e.g., "double", "list")
///   - `Some(false)`: Don't include base type (error for lists)
///
/// # Class Structure
///
/// The resulting class vector will be:
/// - `c(class..., "vctrs_vctr")` if `inherit_base_type` is false
/// - `c(class..., "vctrs_vctr", typeof(data))` if `inherit_base_type` is true
///
/// # Names Repair
///
/// If `data` has a names attribute with NA values, they are replaced with "".
///
/// # GC protection
///
/// This function roots `data` on entry. Pass attribute values as [`Root`]s
/// obtained as each value is created. Protect the returned object before
/// the next allocation.
///
/// A raw attribute value can be collected while another attribute or the
/// payload is being built:
///
/// ```compile_fail,E0308
/// use miniextendr_api::{SEXP, vctrs::new_vctr};
///
/// let attrs = [("units", SEXP::scalar_string_from_str("m"))];
/// let result = new_vctr(SEXP::scalar_real(1.0), &["length"], &attrs, None);
/// ```
///
/// # Example
///
/// ```ignore
/// // Create a "percent" class backed by doubles
/// let data = vec![0.1, 0.2, 0.3].into_sexp();
/// let obj = new_vctr(data, &["vctrs_percent"], &[], None)?;
/// // class(obj) == c("vctrs_percent", "vctrs_vctr", "double")
/// ```
pub fn new_vctr(
    data: SEXP,
    class: &[&str],
    attrs: &[(&str, Root<'_>)],
    inherit_base_type: Option<bool>,
) -> Result<SEXP, VctrsBuildError> {
    // SAFETY: vctrs objects are built on R's main thread.
    let _data = unsafe { OwnedProtect::new(data) };

    // Validate: data must be a vector type
    let data_type = data.type_of();
    if !is_vector_type(data_type) {
        return Err(VctrsBuildError::NotAVector);
    }
    let is_list = data_type == SEXPTYPE::VECSXP;

    let inherit = match inherit_base_type {
        Some(false) if is_list => return Err(VctrsBuildError::ListRequiresInheritBaseType),
        Some(v) => v,
        None => is_list, // Default: true for lists, false otherwise
    };

    let class_sexp = unsafe {
        if inherit {
            build_class_vector(class, &["vctrs_vctr", get_typeof_name(data)])
        } else {
            build_class_vector(class, &["vctrs_vctr"])
        }
    };
    data.set_class(class_sexp.get());

    // Repair NA names if present.
    // _guard keeps the repaired allocation rooted until set_names transfers
    // ownership; it drops (unprotects) immediately after.
    let names = data.get_names();
    if names != SEXP::nil() {
        let (repaired, _guard) = unsafe { repair_na_names(names) };
        if repaired != names {
            data.set_names(repaired);
        }
        // _guard drops here, after set_names has rooted the SEXP
    }

    // Set additional attributes
    for (name, value) in attrs {
        let name_sym = install_symbol(name);
        data.set_attr(name_sym, value.get());
    }

    Ok(data)
}
// endregion

// region: new_rcrd

/// Create a new vctrs record object.
///
/// This mirrors `vctrs::new_rcrd()` in R, creating a record type where
/// each element is a collection of fields (like a row in a data frame).
///
/// # Arguments
///
/// * `fields` - A named list where all elements have the same length
/// * `class` - User class names (will be prepended to "vctrs_rcrd")
/// * `attrs` - Additional attributes as (name, value) pairs
///
/// # Class Structure
///
/// The resulting class vector will be:
/// - `c(class..., "vctrs_rcrd", "vctrs_vctr")`
///
/// # Requirements
///
/// - `fields` must be a named list
/// - All fields must have the same length
/// - Field names must be unique
///
/// # GC protection
///
/// This function roots `fields` on entry. Root each attribute in its producer,
/// as for [`new_vctr`]. Protect the returned object before the next allocation.
///
/// # Example
///
/// ```ignore
/// // Create a "rational" record with numerator and denominator
/// let fields = list!(n = vec![1, 2, 3], d = vec![2, 3, 4]);
/// let obj = new_rcrd(fields, &["vctrs_rational"], &[])?;
/// // class(obj) == c("vctrs_rational", "vctrs_rcrd", "vctrs_vctr")
/// ```
pub fn new_rcrd(
    fields: List,
    class: &[&str],
    attrs: &[(&str, Root<'_>)],
) -> Result<SEXP, VctrsBuildError> {
    // SAFETY: vctrs objects are built on R's main thread.
    let _fields = unsafe { OwnedProtect::new(fields.as_sexp()) };

    let n_fields = fields.len();

    // Validate: must have at least one field
    if n_fields == 0 {
        return Err(VctrsBuildError::EmptyRecord);
    }

    // Validate: fields must be named
    let names_sexp = fields.names().ok_or(VctrsBuildError::UnnamedFields)?;

    // Validate: check for duplicate names and get expected length from first field
    let mut seen_names = std::collections::HashSet::new();
    let first_field = fields
        .get(0)
        .expect("a record without fields was refused above");
    let expected_len = first_field.xlength();

    for i in 0..n_fields {
        // Check name
        let name_charsxp = names_sexp.string_elt(i);
        if name_charsxp == SEXP::na_string() || name_charsxp == SEXP::nil() {
            return Err(VctrsBuildError::UnnamedFields);
        }

        let name = name_charsxp.r_char_str().unwrap_or("");
        if name.is_empty() {
            return Err(VctrsBuildError::UnnamedFields);
        }

        if !seen_names.insert(name.to_string()) {
            return Err(VctrsBuildError::DuplicateFieldName {
                name: name.to_string(),
            });
        }

        // Check length (skip first, already used for expected_len)
        if i > 0 {
            let field = fields.as_sexp().vector_elt(i);
            let field_len = field.xlength();
            if field_len != expected_len {
                return Err(VctrsBuildError::FieldLengthMismatch {
                    field: name.to_string(),
                    expected: expected_len,
                    actual: field_len,
                });
            }
        }
    }

    let class_sexp = unsafe { build_class_vector(class, &["vctrs_rcrd", "vctrs_vctr"]) };
    let data = fields.as_sexp();
    data.set_class(class_sexp.get());

    // Set additional attributes
    for (name, value) in attrs {
        let name_sym = install_symbol(name);
        data.set_attr(name_sym, value.get());
    }

    Ok(data)
}
// endregion

// region: new_list_of

/// Create a new vctrs list_of object.
///
/// This mirrors `vctrs::new_list_of()` in R, creating a list where each
/// element is expected to be of a consistent type (the prototype).
///
/// # Arguments
///
/// * `x` - A list of elements
/// * `ptype` - The prototype (empty vector defining the element type)
/// * `size` - Optional fixed size for elements
/// * `class` - User class names (will be prepended to "vctrs_list_of")
/// * `attrs` - Additional attributes as (name, value) pairs
///
/// # Class Structure
///
/// The resulting class vector will be:
/// - `c(class..., "vctrs_list_of", "vctrs_vctr", "list")`
///
/// # Requirements
///
/// - At least one of `ptype` or `size` must be provided
/// - `size` must be non-negative if provided
///
/// # GC protection
///
/// This function roots `x` and `ptype` on entry. When building both, root the
/// first before allocating the second. Root each attribute in its producer, as
/// for [`new_vctr`]. Protect the returned object before the next allocation.
///
/// # Example
///
/// ```ignore
/// // Create a list_of<integer>
/// let scope = unsafe { ProtectScope::new() };
/// let ptype = unsafe { scope.protect(Vec::<i32>::new().into_sexp()) };
/// let x = list!(vec![1, 2], vec![3, 4, 5]);
/// let obj = new_list_of(x, Some(ptype.get()), None, &[], &[])?;
/// // class(obj) == c("vctrs_list_of", "vctrs_vctr", "list")
/// ```
pub fn new_list_of(
    x: List,
    ptype: Option<SEXP>,
    size: Option<i32>,
    class: &[&str],
    attrs: &[(&str, Root<'_>)],
) -> Result<SEXP, VctrsBuildError> {
    // SAFETY: vctrs objects are built on R's main thread.
    let _x = unsafe { OwnedProtect::new(x.as_sexp()) };
    let ptype = ptype.map(|p| unsafe { OwnedProtect::new(p) });

    // Validate: at least one of ptype or size
    if ptype.is_none() && size.is_none() {
        return Err(VctrsBuildError::MissingPtypeOrSize);
    }

    // Validate size if provided
    if let Some(s) = size
        && s < 0
    {
        return Err(VctrsBuildError::InvalidSize { size: s });
    }

    let class_sexp = unsafe { build_class_vector(class, &["vctrs_list_of", "vctrs_vctr", "list"]) };
    let data = x.as_sexp();
    data.set_class(class_sexp.get());

    // Set ptype attribute if provided
    if let Some(p) = &ptype {
        data.set_attr(crate::cached_class::ptype_symbol(), p.get());
    }

    // Set size attribute if provided. Install the symbol first: on first use
    // it allocates, which must not happen while the scalar is unrooted.
    if let Some(s) = size {
        let size_sym = crate::cached_class::size_symbol();
        data.set_attr(size_sym, crate::SEXP::scalar_integer(s));
    }

    // Set additional attributes
    for (name, value) in attrs {
        let name_sym = install_symbol(name);
        data.set_attr(name_sym, value.get());
    }

    Ok(data)
}

/// The value of a list_of's prototype expression ([`VctrsClass::PTYPE`]),
/// evaluated in the package's namespace on first use and kept in `cell` for
/// the session. `#[derive(Vctrs)]` calls it with one cell per type.
#[doc(hidden)]
pub fn __mx_ptype(
    cell: &'static std::sync::OnceLock<SEXP>,
    expr: &'static str,
) -> Result<SEXP, VctrsBuildError> {
    use crate::expression::{REnv, r_eval_str};

    if let Some(&ptype) = cell.get() {
        return Ok(ptype);
    }
    // SAFETY: vctrs objects are built on R's main thread, and the package name
    // is a C string that lives for the session. A prototype such as
    // `integer()` needs only base R, so code that runs outside a loaded
    // package (an embedded R) evaluates it in the global environment.
    let ptype = unsafe {
        let package = core::ffi::CStr::from_ptr(crate::AltrepPkgName::as_ptr()).to_string_lossy();
        let env = REnv::package_namespace(&package).unwrap_or_else(|_| REnv::global());
        r_eval_str(expr, env.as_sexp())
    }
    .map_err(|error| VctrsBuildError::Ptype {
        expr,
        message: error.message().to_owned(),
    })?;
    // SAFETY: on R's main thread, right after the evaluation.
    unsafe { crate::sys::R_PreserveObject(ptype) };
    // The expression may itself have built an object of the class.
    Ok(*cell.get_or_init(|| ptype))
}
// endregion

// region: Phase C: Traits for ergonomic vctrs type creation

/// The kind of vctrs class being created.
///
/// This corresponds to the different vctrs constructors:
/// - [`Vctr`](VctrsKind::Vctr): Simple vector backed by a base type (`vctrs::new_vctr`)
/// - [`Rcrd`](VctrsKind::Rcrd): Record type with named fields (`vctrs::new_rcrd`)
/// - [`ListOf`](VctrsKind::ListOf): Homogeneous list with prototype (`vctrs::new_list_of`)
///
/// # Examples
///
/// ```ignore
/// use miniextendr_api::vctrs::VctrsKind;
///
/// // VctrsKind defaults to Vctr
/// let kind = VctrsKind::default();
/// assert_eq!(kind, VctrsKind::Vctr);
///
/// // Use in a VctrsClass implementation to select the constructor
/// const KIND: VctrsKind = VctrsKind::Rcrd;
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VctrsKind {
    /// Simple vctr backed by a base vector (double, integer, character, etc.).
    ///
    /// Created with [`new_vctr`]. The class structure is:
    /// `c(user_class, "vctrs_vctr", base_type?)`
    #[default]
    Vctr,

    /// Record type with named fields of equal length.
    ///
    /// Created with [`new_rcrd`]. The class structure is:
    /// `c(user_class, "vctrs_rcrd", "vctrs_vctr")`
    ///
    /// Record types are useful for compound objects like rational numbers,
    /// date-times with timezone, or any data with multiple parallel fields.
    Rcrd,

    /// Homogeneous list where all elements share a common prototype.
    ///
    /// Created with [`new_list_of`]. The class structure is:
    /// `c(user_class, "vctrs_list_of", "vctrs_vctr", "list")`
    ///
    /// Useful for storing lists of vectors of the same type.
    ListOf,
}

impl VctrsBase {
    /// The vctrs constructor for a payload of this base.
    pub const fn kind(self) -> VctrsKind {
        match self {
            Self::ListOf(_) => VctrsKind::ListOf,
            Self::Record => VctrsKind::Rcrd,
            _ => VctrsKind::Vctr,
        }
    }
}

/// Trait for types that can describe their vctrs class metadata.
///
/// Implement this trait to define how a Rust type should be represented
/// as a vctrs-compatible R object.
///
/// # Example
///
/// ```ignore
/// struct Percent(Vec<f64>);
///
/// impl VctrsClass for Percent {
///     const CLASS_NAME: &'static str = "vctrs_percent";
///     const KIND: VctrsKind = VctrsKind::Vctr;
///     const BASE_TYPE: Option<SEXPTYPE> = Some(SEXPTYPE::REALSXP);
///     const INHERIT_BASE_TYPE: bool = false;
/// }
///
/// /// A list of integer vectors, each of size 2.
/// struct Pairs(Vec<Vec<i32>>);
///
/// impl VctrsClass for Pairs {
///     const CLASS_NAME: &'static str = "vctrs_pairs";
///     const KIND: VctrsKind = VctrsKind::ListOf;
///     const INHERIT_BASE_TYPE: bool = true;
///     const PTYPE: Option<&'static str> = Some("integer()");
///     const SIZE: Option<i32> = Some(2);
/// }
/// ```
pub trait VctrsClass {
    /// The primary class name for this type.
    ///
    /// This becomes the first element in the R class vector.
    /// Convention: use snake_case with a "vctrs_" prefix for custom classes.
    const CLASS_NAME: &'static str;

    /// The kind of vctrs class (vctr, rcrd, or list_of).
    const KIND: VctrsKind;

    /// The base R SEXP type for vctr kinds.
    ///
    /// - For `Vctr`: The underlying vector type (e.g., `REALSXP` for doubles)
    /// - For `Rcrd` and `ListOf`: Usually `None` (they use list internally)
    const BASE_TYPE: Option<SEXPTYPE> = None;

    /// Whether to include the base type in the class vector.
    ///
    /// - `true`: Class is `c("my_class", "vctrs_vctr", "double")`
    /// - `false`: Class is `c("my_class", "vctrs_vctr")`
    ///
    /// For list-backed types, this must be `true`.
    const INHERIT_BASE_TYPE: bool = false;

    /// Optional abbreviation for `vec_ptype_abbr` (used in printing).
    ///
    /// If `None`, vctrs will use a default based on the class name.
    const ABBR: Option<&'static str> = None;

    /// For a `ListOf`: an R expression for the prototype every element has,
    /// such as `"integer()"`.
    ///
    /// `#[derive(Vctrs)]` sets it from the element type or from
    /// `ptype = "..."`, and passes its value to [`new_list_of`].
    const PTYPE: Option<&'static str> = None;

    /// For a `ListOf`: the size every element has, `None` when they may differ.
    ///
    /// A hand-written [`IntoVctrs`] passes it to [`new_list_of`]. It is not the
    /// number of elements.
    const SIZE: Option<i32> = None;

    /// Additional class names to include (after the primary class).
    ///
    /// Useful for inheritance hierarchies. These appear between the
    /// primary class and "vctrs_vctr" in the class vector.
    fn additional_classes() -> &'static [&'static str] {
        &[]
    }

    /// Additional attributes to set on the object.
    ///
    /// Root each attribute in `scope` as it is created, before constructing the
    /// next one. Its root keeps it available while the payload is built and
    /// the constructor attaches the attributes. The default has no attributes.
    fn attrs<'scope>(&self, _scope: &'scope ProtectScope) -> Vec<(&'static str, Root<'scope>)> {
        Vec::new()
    }
}

/// Trait for converting Rust types into vctrs-compatible R objects.
///
/// This trait provides the `into_vctrs()` method which converts a Rust
/// value into an R SEXP with proper vctrs class structure.
///
/// # Implementation
///
/// Types implementing this trait should:
/// 1. Convert their data to the appropriate R SEXP type
/// 2. Apply the vctrs class structure using [`new_vctr`], [`new_rcrd`], or [`new_list_of`]
///
/// # Example
///
/// ```ignore
/// struct Percent(Vec<f64>);
///
/// impl VctrsClass for Percent {
///     const CLASS_NAME: &'static str = "vctrs_percent";
///     const KIND: VctrsKind = VctrsKind::Vctr;
///     const BASE_TYPE: Option<SEXPTYPE> = Some(SEXPTYPE::REALSXP);
/// }
///
/// impl IntoVctrs for Percent {
///     fn into_vctrs(self) -> Result<SEXP, VctrsBuildError> {
///         use miniextendr_api::IntoR;
///         // SAFETY: this conversion runs on R's main thread.
///         let scope = unsafe { ProtectScope::new() };
///         let attrs = self.attrs(&scope);
///         // `new_vctr` roots `data` on entry; nothing allocates in between.
///         let data = self.0.into_sexp();
///         new_vctr(
///             data,
///             &[Self::CLASS_NAME],
///             &attrs,
///             Some(Self::INHERIT_BASE_TYPE),
///         )
///     }
/// }
/// ```
pub trait IntoVctrs: VctrsClass {
    /// Convert this value into a vctrs-compatible R object.
    ///
    /// # Errors
    ///
    /// Returns [`VctrsBuildError`] if:
    /// - vctrs is not initialized
    /// - The data is not a valid vector
    /// - Other construction errors occur
    fn into_vctrs(self) -> Result<SEXP, VctrsBuildError>;
}

/// Marker trait for vctrs record types.
///
/// Record types are vctrs classes backed by named lists where all fields
/// have equal length. Each "element" of the record is a row across all fields.
///
/// # Example
///
/// ```ignore
/// /// A rational number represented as numerator/denominator
/// struct Rational {
///     n: Vec<i32>,  // numerators
///     d: Vec<i32>,  // denominators
/// }
///
/// impl VctrsClass for Rational {
///     const CLASS_NAME: &'static str = "vctrs_rational";
///     const KIND: VctrsKind = VctrsKind::Rcrd;
/// }
///
/// impl VctrsRecord for Rational {
///     fn field_names() -> &'static [&'static str] {
///         &["n", "d"]
///     }
/// }
/// ```
pub trait VctrsRecord: VctrsClass {
    /// The names of the record fields.
    ///
    /// These must match the order in which fields are added to the
    /// underlying list when implementing [`IntoVctrs`].
    fn field_names() -> &'static [&'static str];
}
// endregion

// region: Unit tests

#[cfg(test)]
mod tests;
// endregion
