//! # `#[derive(Vctrs)]` - Rust Structs ↔ vctrs S3 Classes
//!
//! This module implements the `#[derive(Vctrs)]` macro which generates
//! vctrs-compatible S3 classes from Rust structs.
//!
//! ## Usage
//!
//! ```ignore
//! #[derive(Vctrs)]
//! #[vctrs(class = "percent")]       // `base = "double"`, from the field
//! pub struct Percent {
//!     #[vctrs(data)]
//!     data: Vec<f64>,
//! }
//! ```
//!
//! ## Attributes
//!
//! ### Container-level
//!
//! - `#[vctrs(class = "name")]` - R class name (required)
//! - `#[vctrs(base = "double" | "integer" | "list" | "record" | ...)]` - Base vector
//!   type. Without it the struct decides: several fields that aren't skipped are a
//!   record, and one field has the base its type gives (`VctrsPayload`, see
//!   [`crate::vctrs_payload`]). A `base` the struct contradicts is a compile error.
//! - `#[vctrs(ptype = "integer()")]` - Element prototype of a list. Without it the
//!   element type gives it.
//! - `#[vctrs(abbr = "pct")]` - Abbreviation for `vec_ptype_abbr`
//! - `#[vctrs(inherit_base = true | false)]` - Whether to include base type in class vector
//! - `#[vctrs(coerce = "double" | "integer" | ...)]` - Additional types this class coerces with
//! - `#[vctrs(extends = "parent")]` - Parent vctrs class to inherit from. Prepends
//!   the parent into the class vector (after this class, before `vctrs_vctr`) so
//!   unhandled S3 generics fall through to the parent's methods, and generates
//!   bidirectional `vec_ptype2`/`vec_cast` stubs (parent wins as the supertype).
//!   The parent must share this type's `base` vector type. May be repeated for
//!   multiple parents.
//!
//! ### Field-level
//!
//! - `#[vctrs(data)]` - Mark field as the underlying data (required for `IntoVctrs`)
//! - `#[vctrs(skip)]` - The field is not part of the vector
//!
//! ## Generated S3 Methods
//!
//! The derive macro generates the following R S3 methods:
//!
//! - `format.<class>()` - Format for printing
//! - `vec_ptype_abbr.<class>()` - Abbreviation (if provided)
//! - `vec_ptype_full.<class>()` - Full type name
//! - `vec_proxy.<class>()` - Proxy for subsetting operations
//! - `vec_restore.<class>()` - Restore from proxy after subsetting
//! - `vec_ptype2.<class>.<class>()` - Self-coercion prototype
//! - `vec_cast.<class>.<class>()` - Self-cast (identity)
//!
//! For record types, additional field accessor methods are generated.
//!
//! ## Registration
//!
//! Types with `#[derive(Vctrs)]` are automatically registered via linkme
//! distributed slices. No manual module declaration is needed.

use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::{Data, DeriveInput, Fields, Ident};

use crate::miniextendr_impl::VctrsKind;
use crate::vctrs_payload::{Written, pick};

/// Parsed container-level `#[vctrs(...)]` attributes from a struct definition.
///
/// These control how the struct maps to a vctrs S3 class, including the
/// R class name, underlying vector type, printing abbreviation, and
/// which optional vctrs protocol methods to generate.
#[derive(Default)]
struct VctrsAttrs {
    /// R class name (e.g., `"vctrs_percent"`). Required.
    class: Option<String>,
    /// Base vector type: `"double"`, `"integer"`, `"character"`, `"list"`, `"record"`, etc.
    /// The struct's fields decide it if not specified. Kept as the literal, so
    /// an unknown or contradictory value is reported there.
    base: Option<syn::LitStr>,
    /// Short abbreviation for `vec_ptype_abbr` display (e.g., `"pct"`).
    abbr: Option<String>,
    /// Whether to include the base type in the class vector (`inherit_base_type` in `new_vctr`).
    inherit_base: Option<bool>,
    /// Additional R types to generate bidirectional coercion methods for
    /// (e.g., `"double"` generates `vec_ptype2` and `vec_cast` between class and double).
    coerce_with: Vec<String>,
    /// Parent vctrs class(es) this type inherits from (`extends = "parent"`).
    ///
    /// Each parent is prepended into the R class vector *after* this class but
    /// before `vctrs_vctr`, so unhandled S3 generics fall through to the
    /// parent's methods. Bidirectional `vec_ptype2`/`vec_cast` stubs between the
    /// child and each parent are generated so coercion resolves (parent wins —
    /// matching vctrs' rule that the supertype is the common type).
    extends: Vec<String>,
    /// For `list_of` base type: an R expression for the element prototype (e.g., `"integer()"`).
    ptype: Option<syn::LitStr>,
    /// Generate `vec_proxy_equal` S3 method for equality testing.
    proxy_equal: bool,
    /// Generate `vec_proxy_compare` S3 method for comparison and sorting.
    proxy_compare: bool,
    /// Generate `vec_proxy_order` S3 method for ordering (may differ from compare).
    proxy_order: bool,
    /// Generate `vec_arith` S3 methods for arithmetic operations (`+`, `-`, `*`, etc.).
    arith: bool,
    /// Generate `vec_math` S3 method for math functions (`abs`, `sqrt`, `log`, etc.).
    math: bool,
}

/// Parsed field-level `#[vctrs(...)]` attributes from a struct field.
#[derive(Default)]
struct VctrsFieldAttrs {
    /// When `true`, this field holds the underlying vector data used by `IntoVctrs`.
    /// Exactly one field should be marked with `#[vctrs(data)]`.
    is_data: bool,
    /// When `true`, this field is not part of the vector: a record leaves it out.
    /// Useful for internal caches or derived state that should not appear in R.
    skip: bool,
}

/// Information about a single named struct field, including its vctrs attributes.
struct FieldInfo {
    /// The field's identifier (name).
    ident: syn::Ident,
    /// The field's type, which decides `base` when the attribute doesn't.
    ty: syn::Type,
    /// Parsed `#[vctrs(...)]` attributes on this field.
    attrs: VctrsFieldAttrs,
}

/// Parses container-level `#[vctrs(...)]` attributes from a struct's attribute list.
///
/// Extracts all recognized keys (`class`, `base`, `abbr`, `inherit_base`, `coerce`,
/// `ptype`, `proxy_equal`, `proxy_compare`, `proxy_order`, `arith`, `math`).
/// Returns an error for unrecognized attribute keys.
fn parse_vctrs_attrs(attrs: &[syn::Attribute]) -> syn::Result<VctrsAttrs> {
    let mut result = VctrsAttrs::default();

    for attr in attrs {
        if attr.path().is_ident("vctrs") {
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("class") {
                    let value: syn::LitStr = meta.value()?.parse()?;
                    result.class = Some(value.value());
                } else if meta.path.is_ident("base") {
                    result.base = Some(meta.value()?.parse()?);
                } else if meta.path.is_ident("abbr") {
                    let value: syn::LitStr = meta.value()?.parse()?;
                    result.abbr = Some(value.value());
                } else if meta.path.is_ident("inherit_base") {
                    let value: syn::LitBool = meta.value()?.parse()?;
                    result.inherit_base = Some(value.value());
                } else if meta.path.is_ident("coerce") {
                    let value: syn::LitStr = meta.value()?.parse()?;
                    result.coerce_with.push(value.value());
                } else if meta.path.is_ident("extends") {
                    let value: syn::LitStr = meta.value()?.parse()?;
                    result.extends.push(value.value());
                } else if meta.path.is_ident("ptype") {
                    result.ptype = Some(meta.value()?.parse()?);
                } else if meta.path.is_ident("proxy_equal") {
                    result.proxy_equal = true;
                } else if meta.path.is_ident("proxy_compare") {
                    result.proxy_compare = true;
                } else if meta.path.is_ident("proxy_order") {
                    result.proxy_order = true;
                } else if meta.path.is_ident("arith") {
                    result.arith = true;
                } else if meta.path.is_ident("math") {
                    result.math = true;
                } else {
                    return Err(meta.error(
                        "unknown vctrs attribute; expected one of: class, base, abbr, inherit_base, coerce, extends, ptype, proxy_equal, proxy_compare, proxy_order, arith, math",
                    ));
                }
                Ok(())
            })?;
        }
    }

    Ok(result)
}

/// Parses field-level `#[vctrs(...)]` attributes from a struct field's attribute list.
///
/// Recognizes `data` (mark as the underlying data field) and `skip` (exclude from
/// record generation). Returns an error for unrecognized field attribute keys.
fn parse_vctrs_field_attrs(attrs: &[syn::Attribute]) -> syn::Result<VctrsFieldAttrs> {
    let mut result = VctrsFieldAttrs::default();

    for attr in attrs {
        if attr.path().is_ident("vctrs") {
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("data") {
                    result.is_data = true;
                } else if meta.path.is_ident("skip") {
                    result.skip = true;
                } else {
                    return Err(meta.error("unknown vctrs field attribute; expected: data, skip"));
                }
                Ok(())
            })?;
        }
    }

    Ok(result)
}

/// Extracts field names and their vctrs attributes from a struct's `DeriveInput`.
///
/// Returns an error for tuple structs (unnamed fields). Returns an empty vec
/// for unit structs or non-struct items.
fn extract_fields(input: &DeriveInput) -> syn::Result<Vec<FieldInfo>> {
    let fields = match &input.data {
        Data::Struct(data) => &data.fields,
        _ => return Ok(Vec::new()),
    };

    match fields {
        Fields::Named(named) => {
            let mut result = Vec::new();
            for field in &named.named {
                if let Some(ident) = &field.ident {
                    let attrs = parse_vctrs_field_attrs(&field.attrs)?;
                    result.push(FieldInfo {
                        ident: ident.clone(),
                        ty: field.ty.clone(),
                        attrs,
                    });
                }
            }
            Ok(result)
        }
        Fields::Unnamed(_) => Err(syn::Error::new_spanned(
            fields,
            "vctrs types require named fields",
        )),
        Fields::Unit => Ok(Vec::new()),
    }
}

/// The vctrs constructor and the `SEXPTYPE` of a written base type
/// (`"double"`, `"list"`, ...). Returns `None` for unrecognized types.
fn parse_base(base: &str) -> Option<(VctrsKind, &'static str)> {
    Some(match base {
        "double" | "numeric" => (VctrsKind::Vctr, "REALSXP"),
        "integer" => (VctrsKind::Vctr, "INTSXP"),
        "logical" => (VctrsKind::Vctr, "LGLSXP"),
        "character" => (VctrsKind::Vctr, "STRSXP"),
        "complex" => (VctrsKind::Vctr, "CPLXSXP"),
        "raw" => (VctrsKind::Vctr, "RAWSXP"),
        "list" => (VctrsKind::ListOf, "VECSXP"),
        "record" => (VctrsKind::Rcrd, "VECSXP"),
        _ => return None,
    })
}

/// Configuration for generating R wrapper code for a vctrs S3 class.
///
/// Passed to [`generate_r_wrappers`] to control which S3 methods are emitted.
struct RWrapperOptions<'a> {
    /// R class name (e.g., `"percent"`).
    class: &'a str,
    /// Base vector type (e.g., `"double"`, `"record"`, `"list"`).
    base: &'a str,
    /// Optional abbreviation for `vec_ptype_abbr`.
    abbr: Option<&'a str>,
    /// Field names for record types (used in `format` and field accessor methods).
    record_fields: &'a [String],
    /// Additional R types to generate bidirectional coercion methods for.
    coerce_with: &'a [String],
    /// Parent vctrs class(es) this type inherits from (`extends = "parent"`).
    extends: &'a [String],
    /// Whether `inherit_base_type = TRUE` is passed to `new_vctr`.
    inherit_base: bool,
    /// For `list_of`: R expression for element prototype (e.g., `"integer()"`).
    ptype: Option<&'a str>,
    /// Whether to generate `vec_proxy_equal` method.
    proxy_equal: bool,
    /// Whether to generate `vec_proxy_compare` method.
    proxy_compare: bool,
    /// Whether to generate `vec_proxy_order` method.
    proxy_order: bool,
    /// Whether to generate `vec_arith` methods.
    arith: bool,
    /// Whether to generate `vec_math` method.
    math: bool,
}

/// Generate R wrapper code for vctrs S3 methods.
///
/// This generates the following S3 methods for the vctrs class:
/// - `format.<class>()` - Format for printing
/// - `vec_ptype_abbr.<class>()` - Abbreviation (if provided)
/// - `vec_ptype_full.<class>()` - Full type name
/// - `vec_proxy.<class>()` - Proxy for subsetting operations
/// - `vec_restore.<class>()` - Restore from proxy
/// - `vec_ptype2.<class>.<class>()` - Self-coercion prototype
/// - `vec_cast.<class>.<class>()` - Self-cast (identity)
///
/// For record types, it additionally generates:
/// - Field accessor `$` methods via vctrs infrastructure
///
/// For list_of types (base = "list"):
/// - Appropriate list handling methods
///
/// Optional methods (when enabled):
/// - `vec_proxy_equal.<class>()` - For equality testing
/// - `vec_proxy_compare.<class>()` - For comparison/sorting
/// - `vec_proxy_order.<class>()` - For ordering
/// - `vec_arith.<class>.<class>()` - For arithmetic operations
/// - `vec_math.<class>()` - For math functions
fn generate_r_wrappers(opts: &RWrapperOptions) -> String {
    let class = opts.class;
    let base = opts.base;
    let abbr = opts.abbr;
    let record_fields = opts.record_fields;
    let coerce_with = opts.coerce_with;
    let extends = opts.extends;
    let inherit_base = opts.inherit_base;
    // R expression for the class vector passed to new_vctr/new_rcrd/new_list_of.
    // With `extends`, the parent class(es) are prepended after the child so that
    // S3 dispatch + vctrs coercion fall through to the parent's methods.
    let class_vec = r_class_vector(class, extends);
    let ptype = opts.ptype;
    let proxy_equal = opts.proxy_equal;
    let proxy_compare = opts.proxy_compare;
    let proxy_order = opts.proxy_order;
    let arith = opts.arith;
    let math = opts.math;
    let mut r_code = String::new();

    // region: format.<class>
    if base == "record" {
        // Record format: paste fields together with separator
        let field_formats: Vec<String> = record_fields
            .iter()
            .map(|f| format!("vctrs::field(x, \"{f}\")"))
            .collect();
        let fields_str = field_formats.join(", \"/\", ");
        r_code.push_str(&format!(
            r#"
#' @importFrom vctrs field
#' @export
format.{class} <- function(x, ...) {{
  paste0({fields_str})
}}
"#
        ));
    } else if base == "list" {
        // List-of format: show type and format each element
        r_code.push_str(&format!(
            r#"
#' @export
format.{class} <- function(x, ...) {{
  vapply(unclass(x), function(elt) {{
    if (is.null(elt)) "<NULL>" else paste0("<", vctrs::vec_ptype_abbr(elt), "[", vctrs::vec_size(elt), "]>")
  }}, character(1))
}}
"#
        ));
    } else {
        // Simple vctr format: use underlying data representation
        // Use unclass() instead of vec_data() to avoid recursion (vec_data calls vec_proxy)
        r_code.push_str(&format!(
            r#"
#' @export
format.{class} <- function(x, ...) {{
  format(unclass(x), ...)
}}
"#
        ));
    }
    // endregion

    // region: vec_ptype_abbr.<class>
    if let Some(abbr) = abbr {
        r_code.push_str(&format!(
            r#"
#' @importFrom vctrs vec_ptype_abbr
#' @export
vec_ptype_abbr.{class} <- function(x, ...) {{
  "{abbr}"
}}
"#
        ));
    }
    // endregion

    // region: vec_ptype_full.<class>
    r_code.push_str(&format!(
        r#"
#' @importFrom vctrs vec_ptype_full
#' @export
vec_ptype_full.{class} <- function(x, ...) {{
  "{class}"
}}
"#
    ));
    // endregion

    // region: vec_proxy.<class> - strip class for operations
    if base == "record" {
        // Record proxy: convert to data frame for vctrs operations
        // vctrs expects rcrd proxy to be a data frame with n = number of records
        r_code.push_str(&format!(
            r#"
#' @importFrom vctrs vec_proxy new_data_frame
#' @export
vec_proxy.{class} <- function(x, ...) {{
  .mx_fields <- unclass(x)
  vctrs::new_data_frame(.mx_fields, n = length(.mx_fields[[1L]]))
}}
"#
        ));
    } else if base == "list" {
        // List-of proxy: use list_of_proxy (wraps elements in list for df-column behavior)
        r_code.push_str(&format!(
            r#"
#' @importFrom vctrs vec_proxy new_data_frame
#' @export
vec_proxy.{class} <- function(x, ...) {{
  # Wrap each element in a list so it becomes a df column
  vctrs::new_data_frame(list(elt = unclass(x)))
}}
"#
        ));
    } else {
        // Simple vctr proxy: strip class to get underlying data
        // Use unclass() instead of vec_data() to avoid recursion (vec_data calls vec_proxy)
        r_code.push_str(&format!(
            r#"
#' @importFrom vctrs vec_proxy
#' @export
vec_proxy.{class} <- function(x, ...) {{
  unclass(x)
}}
"#
        ));
    }
    // endregion

    // region: vec_restore.<class> - restore class after subsetting
    if base == "record" {
        // Record restore: convert data frame back to rcrd
        // x is a data frame from vec_proxy, convert to list and wrap as rcrd
        r_code.push_str(&format!(
            r#"
#' @importFrom vctrs vec_restore new_rcrd
#' @export
vec_restore.{class} <- function(x, to, ...) {{
  vctrs::new_rcrd(as.list(x), class = {class_vec})
}}
"#
        ));
    } else if base == "list" {
        // List-of restore: extract elt column and wrap as list_of
        let ptype_expr = ptype.unwrap_or("NULL");
        r_code.push_str(&format!(
            r#"
#' @importFrom vctrs vec_restore new_list_of
#' @export
vec_restore.{class} <- function(x, to, ...) {{
  vctrs::new_list_of(x$elt, ptype = {ptype_expr}, class = {class_vec})
}}
"#
        ));
    } else {
        // Simple vctr restore: use new_vctr
        let inherit_str = if inherit_base { "TRUE" } else { "FALSE" };
        r_code.push_str(&format!(
            r#"
#' @importFrom vctrs vec_restore new_vctr
#' @export
vec_restore.{class} <- function(x, to, ...) {{
  vctrs::new_vctr(x, class = {class_vec}, inherit_base_type = {inherit_str})
}}
"#
        ));
    }
    // endregion

    // region: vec_ptype2.<class>.<class> - self-coercion returns empty prototype
    if base == "record" {
        // Record ptype2: extract prototype from x using vctrs::vec_ptype
        // This is the cleanest way since we don't know field types at compile time
        r_code.push_str(&format!(
            r#"
#' @importFrom vctrs vec_ptype2 vec_ptype
#' @export
vec_ptype2.{class}.{class} <- function(x, y, ...) {{
  vctrs::vec_ptype(x)
}}
"#
        ));
    } else if base == "list" {
        // List-of ptype2: use new_list_of with common ptype
        let _ptype_expr = ptype.unwrap_or("NULL");
        r_code.push_str(&format!(
            r#"
#' @importFrom vctrs vec_ptype2 new_list_of vec_ptype_common
#' @export
vec_ptype2.{class}.{class} <- function(x, y, ...) {{
  vctrs::new_list_of(list(), ptype = vctrs::vec_ptype_common(attr(x, "ptype"), attr(y, "ptype")), class = {class_vec})
}}
"#
        ));
    } else {
        // Simple vctr ptype2: return empty vector with class
        let inherit_str = if inherit_base { "TRUE" } else { "FALSE" };
        r_code.push_str(&format!(
            r#"
#' @importFrom vctrs vec_ptype2 new_vctr
#' @export
vec_ptype2.{class}.{class} <- function(x, y, ...) {{
  vctrs::new_vctr({base}(0), class = {class_vec}, inherit_base_type = {inherit_str})
}}
"#,
            base = base_to_r_constructor(base)
        ));
    }
    // endregion

    // region: vec_cast.<class>.<class> - self-cast is identity
    r_code.push_str(&format!(
        r#"
#' @importFrom vctrs vec_cast
#' @export
vec_cast.{class}.{class} <- function(x, to, ...) {{
  x
}}
"#
    ));
    // endregion

    // region: Generate coercion methods for other types (e.g., double, integer)
    for other_type in coerce_with {
        // vec_ptype2.<class>.<other> - class wins, return class prototype
        let inherit_str = if inherit_base { "TRUE" } else { "FALSE" };

        if base != "record" {
            r_code.push_str(&format!(
                r#"
#' @importFrom vctrs vec_ptype2 new_vctr
#' @export
vec_ptype2.{class}.{other_type} <- function(x, y, ...) {{
  vctrs::new_vctr({base}(0), class = {class_vec}, inherit_base_type = {inherit_str})
}}
"#,
                base = base_to_r_constructor(base)
            ));

            // vec_ptype2.<other>.<class> - symmetric
            r_code.push_str(&format!(
                r#"
#' @importFrom vctrs vec_ptype2 new_vctr
#' @export
vec_ptype2.{other_type}.{class} <- function(x, y, ...) {{
  vctrs::new_vctr({base}(0), class = {class_vec}, inherit_base_type = {inherit_str})
}}
"#,
                base = base_to_r_constructor(base)
            ));

            // vec_cast.<class>.<other> - cast other to class
            r_code.push_str(&format!(
                r#"
#' @importFrom vctrs vec_cast new_vctr
#' @export
vec_cast.{class}.{other_type} <- function(x, to, ...) {{
  vctrs::new_vctr(as.{base}(x), class = {class_vec}, inherit_base_type = {inherit_str})
}}
"#,
                base = base_to_r_as_func(base)
            ));

            // vec_cast.<other>.<class> - cast class to other (strip class)
            r_code.push_str(&format!(
                r#"
#' @importFrom vctrs vec_cast vec_data
#' @export
vec_cast.{other_type}.{class} <- function(x, to, ...) {{
  vctrs::vec_data(x)
}}
"#
            ));
        }
    }
    // endregion

    // region: extends - cross-coercion between this class and its parent(s)
    //
    // With `extends = "parent"`, the parent class already sits in the class
    // vector (see `class_vec`), so S3 generics the child does not override
    // (format, print, vec_ptype_abbr, ...) fall through to the parent's methods
    // automatically via R's NextMethod / class-vector dispatch.
    //
    // Coercion (vec_ptype2 / vec_cast), however, is double-dispatched on the
    // *exact* class pair, so it does not inherit through the class vector. We
    // therefore emit explicit child<->parent method pairs. Following vctrs'
    // rule that the common type of a subtype and its supertype is the supertype,
    // vec_ptype2 returns the PARENT prototype, and casts re-wrap the shared
    // base data (child and parent share `base` — an `extends` parent must have
    // the same base vector type).
    for parent in extends {
        if base != "record" && base != "list" {
            let inherit_str = if inherit_base { "TRUE" } else { "FALSE" };
            let ctor = base_to_r_constructor(base);

            // vec_ptype2.<class>.<parent> - parent (supertype) wins.
            r_code.push_str(&format!(
                r#"
#' @importFrom vctrs vec_ptype2 new_vctr
#' @export
vec_ptype2.{class}.{parent} <- function(x, y, ...) {{
  vctrs::new_vctr({ctor}(0), class = "{parent}", inherit_base_type = {inherit_str})
}}
"#
            ));

            // vec_ptype2.<parent>.<class> - symmetric, parent still wins.
            r_code.push_str(&format!(
                r#"
#' @importFrom vctrs vec_ptype2 new_vctr
#' @export
vec_ptype2.{parent}.{class} <- function(x, y, ...) {{
  vctrs::new_vctr({ctor}(0), class = "{parent}", inherit_base_type = {inherit_str})
}}
"#
            ));

            // vec_cast.<parent>.<class> - upcast child -> parent (re-wrap shared base).
            r_code.push_str(&format!(
                r#"
#' @importFrom vctrs vec_cast new_vctr vec_data
#' @export
vec_cast.{parent}.{class} <- function(x, to, ...) {{
  vctrs::new_vctr(vctrs::vec_data(x), class = "{parent}", inherit_base_type = {inherit_str})
}}
"#
            ));

            // vec_cast.<class>.<parent> - downcast parent -> child (re-wrap shared base).
            r_code.push_str(&format!(
                r#"
#' @importFrom vctrs vec_cast new_vctr vec_data
#' @export
vec_cast.{class}.{parent} <- function(x, to, ...) {{
  vctrs::new_vctr(vctrs::vec_data(x), class = {class_vec}, inherit_base_type = {inherit_str})
}}
"#
            ));
        }
    }
    // endregion

    // region: vec_proxy_equal.<class> - proxy for equality testing
    if proxy_equal {
        if base == "record" {
            // For records, use the data frame proxy (already suitable for equality)
            r_code.push_str(&format!(
                r#"
#' @importFrom vctrs vec_proxy_equal new_data_frame
#' @export
vec_proxy_equal.{class} <- function(x, ...) {{
  .mx_fields <- unclass(x)
  vctrs::new_data_frame(.mx_fields, n = length(.mx_fields[[1L]]))
}}
"#
            ));
        } else if base == "list" {
            // For list_of, compare element by element
            r_code.push_str(&format!(
                r#"
#' @importFrom vctrs vec_proxy_equal
#' @export
vec_proxy_equal.{class} <- function(x, ...) {{
  # For list-of, use element-wise proxy
  lapply(unclass(x), vctrs::vec_proxy_equal)
}}
"#
            ));
        } else {
            // For simple vctrs, use underlying data
            r_code.push_str(&format!(
                r#"
#' @importFrom vctrs vec_proxy_equal
#' @export
vec_proxy_equal.{class} <- function(x, ...) {{
  unclass(x)
}}
"#
            ));
        }
    }
    // endregion

    // region: vec_proxy_compare.<class> - proxy for comparison/sorting
    if proxy_compare {
        if base == "record" {
            // For records, use the data frame proxy
            r_code.push_str(&format!(
                r#"
#' @importFrom vctrs vec_proxy_compare new_data_frame
#' @export
vec_proxy_compare.{class} <- function(x, ...) {{
  .mx_fields <- unclass(x)
  vctrs::new_data_frame(.mx_fields, n = length(.mx_fields[[1L]]))
}}
"#
            ));
        } else if base == "list" {
            // List-of types generally can't be compared
            r_code.push_str(&format!(
                r#"
#' @importFrom vctrs vec_proxy_compare stop_incompatible_type
#' @export
vec_proxy_compare.{class} <- function(x, ...) {{
  vctrs::stop_incompatible_type(x, x, x_arg = "", y_arg = "", action = "compare")
}}
"#
            ));
        } else {
            // For simple vctrs, use underlying data
            r_code.push_str(&format!(
                r#"
#' @importFrom vctrs vec_proxy_compare
#' @export
vec_proxy_compare.{class} <- function(x, ...) {{
  unclass(x)
}}
"#
            ));
        }
    }
    // endregion

    // region: vec_proxy_order.<class> - proxy for ordering (may differ from compare)
    if proxy_order {
        if base == "record" {
            // For records, use the data frame proxy
            r_code.push_str(&format!(
                r#"
#' @importFrom vctrs vec_proxy_order new_data_frame
#' @export
vec_proxy_order.{class} <- function(x, ...) {{
  .mx_fields <- unclass(x)
  vctrs::new_data_frame(.mx_fields, n = length(.mx_fields[[1L]]))
}}
"#
            ));
        } else if base == "list" {
            // List-of types generally can't be ordered
            r_code.push_str(&format!(
                r#"
#' @importFrom vctrs vec_proxy_order stop_incompatible_type
#' @export
vec_proxy_order.{class} <- function(x, ...) {{
  vctrs::stop_incompatible_type(x, x, x_arg = "", y_arg = "", action = "order")
}}
"#
            ));
        } else {
            // For simple vctrs, use underlying data
            r_code.push_str(&format!(
                r#"
#' @importFrom vctrs vec_proxy_order
#' @export
vec_proxy_order.{class} <- function(x, ...) {{
  unclass(x)
}}
"#
            ));
        }
    }
    // endregion

    // region: vec_arith.<class> - arithmetic operations (double dispatch)
    if arith {
        // For numeric-backed vctrs, arithmetic returns the same class
        if base != "record" && base != "list" && base != "character" && base != "raw" {
            let inherit_str = if inherit_base { "TRUE" } else { "FALSE" };

            // Base dispatcher: vec_arith.<class> does secondary dispatch on y
            r_code.push_str(&format!(
                r#"
#' @importFrom vctrs vec_arith
#' @method vec_arith {class}
#' @export
vec_arith.{class} <- function(op, x, y, ...) {{
  UseMethod("vec_arith.{class}", y)
}}
"#
            ));

            // Default fallback for unknown y types
            // Use @method tag to tell roxygen that vec_arith.{class} is the generic
            r_code.push_str(&format!(
                r#"
#' @method vec_arith.{class} default
#' @importFrom vctrs stop_incompatible_op
#' @export
vec_arith.{class}.default <- function(op, x, y, ...) {{
  vctrs::stop_incompatible_op(op, x, y)
}}
"#
            ));

            // vec_arith.<class>.<class>
            // Use @method tag for proper S3 registration
            r_code.push_str(&format!(
                r#"
#' @method vec_arith.{class} {class}
#' @importFrom vctrs vec_arith vec_arith_base new_vctr
#' @export
vec_arith.{class}.{class} <- function(op, x, y, ...) {{
  vctrs::new_vctr(vctrs::vec_arith_base(op, x, y), class = {class_vec}, inherit_base_type = {inherit_str})
}}
"#
            ));

            // vec_arith.<class>.numeric (right-hand side)
            // Use @method tag for proper S3 registration
            r_code.push_str(&format!(
                r#"
#' @method vec_arith.{class} numeric
#' @importFrom vctrs vec_arith vec_arith_base new_vctr
#' @export
vec_arith.{class}.numeric <- function(op, x, y, ...) {{
  vctrs::new_vctr(vctrs::vec_arith_base(op, x, y), class = {class_vec}, inherit_base_type = {inherit_str})
}}
"#
            ));

            // vec_arith.numeric.<class> (left-hand side numeric op class)
            // vctrs exports vec_arith.numeric, so we import it to register methods on it.
            // Use @method tag for proper S3 registration.
            r_code.push_str(&format!(
                r#"
#' @method vec_arith.numeric {class}
#' @importFrom vctrs vec_arith.numeric vec_arith_base new_vctr
#' @export
vec_arith.numeric.{class} <- function(op, x, y, ...) {{
  vctrs::new_vctr(vctrs::vec_arith_base(op, x, y), class = {class_vec}, inherit_base_type = {inherit_str})
}}
"#
            ));

            // vec_arith.<class>.MISSING (unary operations like -x)
            // Use @method tag for proper S3 registration
            r_code.push_str(&format!(
                r#"
#' @method vec_arith.{class} MISSING
#' @importFrom vctrs vec_arith vec_arith_base new_vctr
#' @export
vec_arith.{class}.MISSING <- function(op, x, y, ...) {{
  vctrs::new_vctr(vctrs::vec_arith_base(op, x, y), class = {class_vec}, inherit_base_type = {inherit_str})
}}
"#
            ));
        }
    }
    // endregion

    // region: vec_math.<class> - math operations (abs, sqrt, log, etc.)
    if math {
        // For numeric-backed vctrs, math returns the same class
        if base != "record" && base != "list" && base != "character" && base != "raw" {
            let inherit_str = if inherit_base { "TRUE" } else { "FALSE" };
            r_code.push_str(&format!(
                r#"
#' @importFrom vctrs vec_math vec_math_base new_vctr
#' @export
vec_math.{class} <- function(.fn, .x, ...) {{
  vctrs::new_vctr(vctrs::vec_math_base(.fn, .x, ...), class = {class_vec}, inherit_base_type = {inherit_str})
}}
"#
            ));
        }
    }

    r_code
}

/// Builds the R class-vector expression for `new_vctr`/`new_rcrd`/`new_list_of`.
///
/// Without `extends`, this is a bare string `"class"`. With one or more parents
/// it becomes `c("class", "parent1", ...)`, so the parent classes sit between
/// the child and `vctrs_vctr` in the final class vector. That ordering is how
/// S3 inheritance and vctrs' `vec_ptype2` fall-through resolve to the parent's
/// methods when the child does not override them.
fn r_class_vector(class: &str, extends: &[String]) -> String {
    if extends.is_empty() {
        format!("\"{class}\"")
    } else {
        let parents = extends
            .iter()
            .map(|p| format!("\"{p}\""))
            .collect::<Vec<_>>()
            .join(", ");
        format!("c(\"{class}\", {parents})")
    }
}

/// Maps a base type string to the corresponding R constructor function name
/// (e.g., `"double"` -> `"double"`, `"record"` -> `"list"`).
/// Used when generating `new_vctr(double(0), ...)` calls in R wrapper code.
fn base_to_r_constructor(base: &str) -> &'static str {
    match base {
        "double" | "numeric" => "double",
        "integer" => "integer",
        "logical" => "logical",
        "character" => "character",
        "complex" => "complex",
        "raw" => "raw",
        "list" => "list",
        "record" => "list",
        _ => "double",
    }
}

/// Maps a base type string to the corresponding R `as.*` coercion function name
/// (e.g., `"integer"` -> `"integer"` for `as.integer()`).
/// Used in `vec_cast` coercion methods.
fn base_to_r_as_func(base: &str) -> &'static str {
    match base {
        "double" | "numeric" => "double",
        "integer" => "integer",
        "logical" => "logical",
        "character" => "character",
        "complex" => "complex",
        "raw" => "raw",
        _ => "double",
    }
}

/// Main entry point for `#[derive(Vctrs)]`.
///
/// Parses the struct's `#[vctrs(...)]` attributes and fields, validates constraints
/// (must be a non-generic struct with at least one named field and a `class` attribute),
/// and generates:
///
/// - `impl VctrsClass` -- class metadata (name, kind, base type, prototype, abbreviation)
/// - `impl IntoVctrs` -- if a `#[vctrs(data)]` field is present
/// - `impl VctrsRecord` -- if the class is a record (provides field names)
/// - `R_WRAPPERS_VCTRS_{Type}` static -- R S3 method wrapper registration
///
/// All of it sits in a `const _`, next to the check of `base` and `ptype`
/// against the field's type. When one of them is left out, that `const _` has
/// the constant `__MX_PAYLOAD`, the field's `VctrsBase`, and everything that
/// depends on the base reads it.
pub fn derive_vctrs(input: DeriveInput) -> syn::Result<TokenStream> {
    let name = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();

    // Parse struct-level attributes
    let attrs = parse_vctrs_attrs(&input.attrs)?;

    // Validate: must be a struct
    match &input.data {
        Data::Struct(_) => {}
        Data::Enum(_) => {
            return Err(syn::Error::new(
                crate::util::data_keyword_span(&input.data),
                "#[derive(Vctrs)] can only be applied to structs (use #[derive(RFactor)] for enums)",
            ));
        }
        Data::Union(_) => {
            return Err(syn::Error::new(
                crate::util::data_keyword_span(&input.data),
                "#[derive(Vctrs)] can only be applied to structs",
            ));
        }
    };

    // Extract field information
    let fields = extract_fields(&input)?;

    // Reject generic structs — generated R code cannot be generic
    if !input.generics.params.is_empty() {
        return Err(syn::Error::new_spanned(
            &input.generics,
            "Vctrs does not support generic structs",
        ));
    }

    // Reject empty structs
    if fields.is_empty() {
        return Err(syn::Error::new_spanned(
            &input.ident,
            "Vctrs requires at least one field",
        ));
    }

    // Require class attribute
    let class_name = attrs.class.ok_or_else(|| {
        syn::Error::new_spanned(
            &input.ident,
            "#[derive(Vctrs)] requires #[vctrs(class = \"name\")] attribute",
        )
    })?;

    let written_base = attrs
        .base
        .as_ref()
        .map(|lit| {
            let (kind, sexptype) = parse_base(&lit.value()).ok_or_else(|| {
                syn::Error::new(
                    lit.span(),
                    format!(
                        "unknown base type '{}'; expected one of: double, integer, logical, \
                         character, complex, raw, list, record",
                        lit.value()
                    ),
                )
            })?;
            syn::Result::Ok((lit, kind, Ident::new(sexptype, Span::call_site())))
        })
        .transpose()?;

    // Every field that isn't skipped is part of the vector, so several make a
    // record, and only `base = "record"` makes one of a single field.
    let vector_fields: Vec<&FieldInfo> = fields.iter().filter(|f| !f.attrs.skip).collect();
    let is_record = match &written_base {
        Some((_, VctrsKind::Rcrd, _)) => true,
        Some((lit, ..)) if vector_fields.len() > 1 => {
            let names: Vec<String> = vector_fields
                .iter()
                .map(|f| format!("`{}`", crate::naming::ident_name(&f.ident)))
                .collect();
            return Err(syn::Error::new(
                lit.span(),
                format!(
                    "`base = {:?}` makes a vector of one field, but `{name}` has {} that aren't \
                     skipped ({}), which make a record. Mark each field that is not part of the \
                     vector `#[vctrs(skip)]`, or write `base = \"record\"`",
                    lit.value(),
                    names.len(),
                    names.join(", "),
                ),
            ));
        }
        Some(_) => false,
        None => vector_fields.len() > 1,
    };

    // The field that is the vector of a class that isn't a record.
    let data_field = fields.iter().find(|f| f.attrs.is_data);
    let payload_field = data_field.or(vector_fields.first().copied());
    let mut written = Written {
        ptype: attrs.ptype.clone(),
        ..Default::default()
    };
    match written_base {
        Some((lit, VctrsKind::Vctr, _)) => written.base = Some(lit.clone()),
        Some((lit, kind, _)) => written.kind = Some((kind, "base", lit.clone())),
        None => {}
    }
    // Whether the field's type picks something: `__MX_PAYLOAD` is in scope.
    let by_type = !is_record && !written.is_complete();
    let payload_items = if is_record {
        if let (None, Some(ptype)) = (&written_base, &attrs.ptype) {
            return Err(syn::Error::new(
                ptype.span(),
                format!(
                    "`ptype` is the prototype of a list_of's elements, but `{name}` has {} fields \
                     that aren't skipped, which make a record",
                    vector_fields.len(),
                ),
            ));
        }
        // `base = "record"` takes any field. Without it, the fields say it is
        // one, so each has to be a vector.
        let types = written_base
            .is_none()
            .then(|| vector_fields.iter().map(|f| &f.ty))
            .into_iter()
            .flatten();
        quote! {
            #(const _: ::miniextendr_api::VctrsBase = <#types as ::miniextendr_api::VctrsPayload>::BASE;)*
        }
    } else {
        let Some(FieldInfo { ident, ty, .. }) = payload_field else {
            return Err(syn::Error::new_spanned(
                name,
                "every field is `#[vctrs(skip)]`, so nothing is left for the vector",
            ));
        };
        let field = crate::naming::ident_name(ident);
        let conflicts = written.conflicts(&format!("the field `{field}`"));
        if by_type {
            // With `ptype`, the conflicts have an arm for a record.
            let nested = (written.kind.is_none() && written.ptype.is_none()).then(|| {
                let message = format!(
                    "the field `{field}` is itself a record in R: give `{name}` the record's \
                     fields, one each"
                );
                quote::quote_spanned! {ident.span()=>
                    ::core::option::Option::Some(::miniextendr_api::VctrsBase::Record) => {
                        ::core::panic!(#message)
                    }
                }
            });
            quote! {
                const __MX_PAYLOAD: ::miniextendr_api::VctrsBase = {
                    let base = <#ty as ::miniextendr_api::VctrsPayload>::BASE;
                    match ::core::option::Option::Some(base) {
                        #nested
                        #conflicts
                        _ => base,
                    }
                };
            }
        } else {
            quote! {
                const _: () = {
                    #[allow(unused_imports)]
                    use ::miniextendr_api::vctrs_payload::NoPayload as _;
                    match <::miniextendr_api::vctrs_payload::PayloadOf<#ty>>::__MX_BASE {
                        #conflicts
                        _ => (),
                    }
                };
            }
        }
    };

    // The class metadata: written here, or read from the field's type.
    let kind = match &written_base {
        Some((_, VctrsKind::Vctr, _)) => quote! { ::miniextendr_api::vctrs::VctrsKind::Vctr },
        Some((_, VctrsKind::ListOf, _)) => quote! { ::miniextendr_api::vctrs::VctrsKind::ListOf },
        _ if is_record => quote! { ::miniextendr_api::vctrs::VctrsKind::Rcrd },
        _ => quote! { __MX_PAYLOAD.kind() },
    };
    let sexptype = match &written_base {
        Some((.., sexptype)) => quote! { ::miniextendr_api::SEXPTYPE::#sexptype },
        None if is_record => quote! { ::miniextendr_api::SEXPTYPE::VECSXP },
        None => quote! { __MX_PAYLOAD.sexptype() },
    };
    // Default: true for list/record, false for others
    let inherit_base = match attrs.inherit_base {
        Some(inherit) => quote! { #inherit },
        None => quote! {
            !::core::matches!(#kind, ::miniextendr_api::vctrs::VctrsKind::Vctr)
        },
    };
    let ptype_impl = match (&attrs.ptype, by_type) {
        (Some(ptype), _) if by_type || matches!(written.kind, Some((VctrsKind::ListOf, ..))) => {
            quote! { const PTYPE: ::core::option::Option<&'static str> = ::core::option::Option::Some(#ptype); }
        }
        (None, true) => {
            quote! { const PTYPE: ::core::option::Option<&'static str> = __MX_PAYLOAD.ptype(); }
        }
        _ => TokenStream::new(),
    };

    // Get abbreviation
    let abbr = match &attrs.abbr {
        Some(a) => quote! { ::core::option::Option::Some(#a) },
        None => quote! { ::core::option::Option::None },
    };

    // `extends = "parent"` parents become the type's additional classes, sitting
    // between CLASS_NAME and "vctrs_vctr" in the constructed class vector. This is
    // the Rust-construction side of inheritance; the R-side methods prepend the
    // same parents (see `r_class_vector`) so subset/coerce results carry them too.
    let extends = &attrs.extends;
    let additional_classes_impl = if extends.is_empty() {
        TokenStream::new()
    } else {
        quote! {
            fn additional_classes() -> &'static [&'static str] {
                &[#(#extends),*]
            }
        }
    };

    // Generate VctrsClass implementation
    let vctrs_class_impl = quote! {
        impl #impl_generics ::miniextendr_api::vctrs::VctrsClass for #name #ty_generics #where_clause {
            const CLASS_NAME: &'static str = #class_name;
            const KIND: ::miniextendr_api::vctrs::VctrsKind = #kind;
            const BASE_TYPE: ::core::option::Option<::miniextendr_api::SEXPTYPE> = ::core::option::Option::Some(#sexptype);
            const INHERIT_BASE_TYPE: bool = #inherit_base;
            #ptype_impl
            const ABBR: ::core::option::Option<&'static str> = #abbr;
            #additional_classes_impl
        }
    };

    // The derive already knows the parent classes in R dispatch order.
    let class_slice_expr = quote! {
        &[<Self as ::miniextendr_api::vctrs::VctrsClass>::CLASS_NAME #(, #extends)*]
    };

    // Empty for a class that isn't a record.
    let record_field_names: Vec<String> = vector_fields
        .iter()
        .filter(|_| is_record)
        .map(|f| crate::naming::ident_name(&f.ident))
        .collect();

    // Generate IntoVctrs implementation if data field is marked
    let into_vctrs_impl = if let Some(data_field) = data_field {
        let data_ident = &data_field.ident;
        let rooted_attrs = quote! {
            // SAFETY: into_vctrs runs on R's main thread.
            let __scope = unsafe { ::miniextendr_api::gc_protect::ProtectScope::new() };
            let attrs = <Self as ::miniextendr_api::vctrs::VctrsClass>::attrs(&self, &__scope);
        };

        let body = if is_record {
            let values: Vec<_> = vector_fields
                .iter()
                .map(|field| {
                    let name = &field.ident;
                    quote! { self.#name }
                })
                .collect();
            let fields = crate::list_macro::fixed_list(
                TokenStream::new(),
                &values,
                Some(&record_field_names),
                None,
            );
            quote! {
                // new_rcrd roots the list on entry. Only the literal class
                // slice and the borrowed attributes follow the fill.
                ::miniextendr_api::vctrs::new_rcrd(*#fields, #class_slice_expr, &attrs)
            }
        } else {
            let list = quote! {{
                // Hold the list while the prototype is evaluated on first use.
                let data = unsafe { __scope.protect(::miniextendr_api::IntoR::into_sexp(self.#data_ident)) };
                static PTYPE: ::std::sync::OnceLock<::miniextendr_api::SEXP> = ::std::sync::OnceLock::new();
                let ptype = <Self as ::miniextendr_api::vctrs::VctrsClass>::PTYPE
                    .map(|expr| ::miniextendr_api::vctrs::__mx_ptype(&PTYPE, expr))
                    .transpose()?;
                ::miniextendr_api::vctrs::new_list_of(
                    unsafe { ::miniextendr_api::list::List::from_raw(data.get()) },
                    ptype,
                    <Self as ::miniextendr_api::vctrs::VctrsClass>::SIZE,
                    #class_slice_expr,
                    &attrs,
                )
            }};
            let vctr = quote! {{
                // `new_vctr` roots `data` on entry; nothing allocates in between (#1759).
                let data = ::miniextendr_api::IntoR::into_sexp(self.#data_ident);
                ::miniextendr_api::vctrs::new_vctr(
                    data,
                    #class_slice_expr,
                    &attrs,
                    ::core::option::Option::Some(<Self as ::miniextendr_api::vctrs::VctrsClass>::INHERIT_BASE_TYPE),
                )
            }};
            match written_base {
                Some((_, VctrsKind::ListOf, _)) => list,
                Some(_) => vctr,
                None => quote! {
                    match <Self as ::miniextendr_api::vctrs::VctrsClass>::KIND {
                        ::miniextendr_api::vctrs::VctrsKind::ListOf => #list,
                        _ => #vctr,
                    }
                },
            }
        };
        quote! {
            impl #impl_generics ::miniextendr_api::vctrs::IntoVctrs for #name #ty_generics #where_clause {
                fn into_vctrs(self) -> ::core::result::Result<::miniextendr_api::SEXP, ::miniextendr_api::vctrs::VctrsBuildError> {
                    #rooted_attrs
                    #body
                }
            }
        }
    } else {
        TokenStream::new()
    };

    // Generate VctrsRecord implementation for a record
    let record_impl = is_record.then(|| {
        quote! {
            impl #impl_generics ::miniextendr_api::vctrs::VctrsRecord for #name #ty_generics #where_clause {
                fn field_names() -> &'static [&'static str] {
                    &[#(#record_field_names),*]
                }
            }
        }
    });

    let type_start = name.span().start();
    let source_line_lit = syn::LitInt::new(&type_start.line.to_string(), name.span());
    let source_col_lit = syn::LitInt::new(&(type_start.column + 1).to_string(), name.span());

    // Preserve the Rust type spelling in the wrapper registration name.
    let type_name = crate::naming::ident_name(name);
    let r_wrappers_const_ident = Ident::new(
        &format!("R_WRAPPERS_VCTRS_{}", type_name),
        Span::call_site(),
    );
    let source_location_doc = crate::source_location_doc(name.span());

    // The R code for a base, under a header that says where it comes from.
    let r_wrappers = |base: &str, ptype: Option<&str>, kind: VctrsKind| {
        let r_code = generate_r_wrappers(&RWrapperOptions {
            class: &class_name,
            base,
            abbr: attrs.abbr.as_deref(),
            record_fields: &record_field_names,
            coerce_with: &attrs.coerce_with,
            extends: &attrs.extends,
            inherit_base: attrs.inherit_base.unwrap_or(kind != VctrsKind::Vctr),
            ptype,
            proxy_equal: attrs.proxy_equal,
            proxy_compare: attrs.proxy_compare,
            proxy_order: attrs.proxy_order,
            arith: attrs.arith,
            math: attrs.math,
        });
        quote! {
            ::core::concat!(
                "# Generated from Rust derive(Vctrs) on `",
                ::core::stringify!(#name),
                "` (",
                ::core::file!(),
                ":",
                #source_line_lit,
                ":",
                #source_col_lit,
                ")",
                #r_code
            )
        }
    };
    let content = if by_type {
        let mut renderings = written.renderings(|shape| {
            let base = match shape.kind {
                VctrsKind::ListOf => "list",
                VctrsKind::Rcrd => return None,
                VctrsKind::Vctr => shape.base.as_deref().unwrap_or_default(),
            };
            Some(r_wrappers(base, shape.ptype.as_deref(), shape.kind))
        });
        renderings.retain(|(_, content)| content.is_some());
        pick(&renderings, |content| quote! { #content })
    } else {
        let ptype = attrs.ptype.as_ref().map(syn::LitStr::value);
        let (base, kind) = match &written_base {
            Some((lit, kind, _)) => (lit.value(), *kind),
            None => ("record".to_string(), VctrsKind::Rcrd),
        };
        Some(r_wrappers(&base, ptype.as_deref(), kind))
    };

    Ok(quote! {
        const _: () = {
        #payload_items

        #vctrs_class_impl
        #record_impl
        #into_vctrs_impl

        /// Generated R wrapper code for vctrs S3 methods (distributed slice).
        #[doc = #source_location_doc]
        #[doc = ::core::concat!("Generated from source file `", ::core::file!(), "`.")]
        #[cfg_attr(not(target_arch = "wasm32"), ::miniextendr_api::linkme::distributed_slice(::miniextendr_api::registry::MX_R_WRAPPERS), linkme(crate = ::miniextendr_api::linkme))]
        #[allow(non_upper_case_globals, non_snake_case)]
        static #r_wrappers_const_ident: ::miniextendr_api::registry::RWrapperEntry =
            ::miniextendr_api::registry::RWrapperEntry {
                priority: ::miniextendr_api::registry::RWrapperPriority::Vctrs,
                source_file: ::core::file!(),
                source_line: #source_line_lit,
                content: #content,
            };
        };
    })
}

#[cfg(test)]
mod tests;
