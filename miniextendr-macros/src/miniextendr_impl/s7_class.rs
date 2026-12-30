//! S7-class R wrapper generator.
//!
//! Generates `S7::new_class(...)` with **value semantics, formal property
//! validation, and parent-based inheritance**. Property attributes
//! (`s7(getter)` / `s7(setter, prop = "...")`) compile to `S7::new_property`
//! with `@`-access semantics, including read-only computed properties and
//! read-write dynamic ones. Similar formal power to S4 with cleaner syntax,
//! but the S7 ecosystem is younger and the R-package dependency surface is
//! evolving. Pick S7 for **new** packages wanting modern formal OOP (including
//! multiple dispatch); use S4 when you need Bioconductor compatibility.

use super::{ClassSystem, ParsedImpl, ParsedMethod};
use crate::r_class_formatter::{class_ref_or_verbatim, is_bare_identifier};

/// Extract the full property documentation from a getter's `doc_tags` for use in
/// `@prop <name> <doc>` emission.
///
/// A getter's leading prose is promoted to `@description` (see
/// `roxygen::leading_prose_from_attrs`); a getter's `@title` would only ever be a
/// hand-written explicit tag. This helper collects any `@title`, `@description`, and
/// `@details` present and joins them with `\n\n` for multi-line `@prop` continuation
/// (supported by roxygen2 8.0.0+).
fn extract_prop_doc_from_tags(doc_tags: &[String]) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();

    // Look for @title (primary doc — from para 1)
    if let Some(title) = doc_tags.iter().find_map(|t| {
        if !t.starts_with('@') {
            return Some(t.clone()); // plain text before any @tag
        }
        t.strip_prefix("@title ").map(|s| s.to_string())
    }) {
        parts.push(title);
    }

    // Look for @description (para 2)
    if let Some(desc) = doc_tags
        .iter()
        .find_map(|t| t.strip_prefix("@description ").map(|s| s.to_string()))
    {
        parts.push(desc);
    }

    // Look for @details (para 3+)
    if let Some(details) = doc_tags
        .iter()
        .find_map(|t| t.strip_prefix("@details ").map(|s| s.to_string()))
    {
        parts.push(details);
    }

    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n\n"))
    }
}

/// S7-property variant of [`class_ref_or_verbatim`] that asks the resolver to
/// fall back silently to `S7::class_any` on miss (unregistered type, or a
/// registered-but-non-S7 class). Prevents the load-time `object not found`
/// noise called out in #203.
fn class_ref_or_any_or_verbatim(name: &str) -> String {
    if is_bare_identifier(name) {
        format!(
            ".__MX_CLASS_REF_OR_ANY_{}__",
            crate::naming::placeholder_name(name)
        )
    } else {
        name.to_string()
    }
}

/// Name of the S7 fast-path shortcut `<ClassName>_<method>` (#949), or `None`
/// when that name is not a syntactic R name.
///
/// A method whose R name is an operator (`r_name = "[["`, `"%op%"`) is reached
/// through R's operator syntax (`obj[[i]]`), which dispatches through the
/// generic. A shortcut named `` `Foo_[[` `` could only be called with backticks,
/// so it is not emitted at all. Spell the method `s7(generic = "[[")` on a
/// Rust method with an ordinary name to keep both the operator and a
/// `Foo_<name>` shortcut. Shared by the inherent and trait S7 generators and
/// the shortcut collision check, so all three agree on which names exist.
pub(crate) fn s7_shortcut_name(class_name: &str, method_name: &str) -> Option<String> {
    let name = format!("{class_name}_{method_name}");
    crate::naming::is_syntactic_r_name(&name).then_some(name)
}

// region: S7 generic targets and dispatch arguments

/// R's `Ops` operators with `(e1, e2)` generics. For unary `+` and `-`, `e2`
/// is missing. S7 gives `!` its own one-argument generic.
pub(crate) const S7_OPS_OPERATORS: &[&str] = &[
    "+", "-", "*", "/", "^", "%%", "%/%", "==", "!=", "<", "<=", ">=", ">", "&", "|",
];

/// Operators base R always provides and S7 dispatches on the receiver alone
/// (through the base primitive as an S3 generic).
const S7_BASE_S3_OPERATORS: &[&str] = &["[", "[[", "$"];

/// The fixed formals of S7's `Ops` and `matrixOps` generics. S7 rejects
/// methods with different formals, including an extra `...`.
pub(crate) fn s7_operator_dispatch_args(op: &str) -> Option<&'static [&'static str]> {
    match op {
        "!" => Some(&["e1"]),
        "%*%" => Some(&["x", "y"]),
        _ if S7_OPS_OPERATORS.contains(&op) => Some(&["e1", "e2"]),
        _ => None,
    }
}

/// Where an S7 instance method's generic comes from.
#[derive(Debug)]
pub(crate) enum S7GenericTarget {
    /// A base R operator (`[`, `[[`, `$`, the `Ops` group, `%*%`). It always
    /// exists, so the method attaches to it directly: the package neither
    /// defines, exports nor documents the generic.
    BaseOperator(String),
    /// Another package's generic. Its descriptor identifies the provider
    /// even when the provider loads after this package.
    External { package: String, name: String },
    /// The package's own generic (`r_name`, the Rust name, or an unqualified
    /// `s7(generic = ...)`). Reused when a usable generic already exists,
    /// otherwise defined here; exported with a standalone doc page.
    Local(String),
}

impl S7GenericTarget {
    /// The generic's bare R name (no `pkg::` prefix).
    pub(crate) fn name(&self) -> &str {
        match self {
            Self::BaseOperator(name) | Self::Local(name) => name,
            Self::External { name, .. } => name,
        }
    }

    /// A receiver-only sign method dispatches on a missing right operand.
    /// Use the R formals so a hidden parameter like `NArgs` does not count.
    pub(crate) fn missing_operand(&self, params: &str) -> bool {
        params.is_empty()
            && matches!(self, Self::BaseOperator(op) if matches!(op.as_str(), "+" | "-"))
    }

    /// The fixed operator generics never accept the dispatch `...` formal.
    pub(crate) fn method_takes_dots(&self, method: &ParsedMethod) -> bool {
        let fixed =
            matches!(self, Self::BaseOperator(op) if s7_operator_dispatch_args(op).is_some());
        !method.method_attrs.s7.no_dots && !fixed
    }
}

/// Classify a method's generic name (`ctx.generic_name()`).
pub(crate) fn s7_generic_target(generic_name: &str) -> S7GenericTarget {
    let (package, name) = match generic_name.split_once("::") {
        Some((package, name)) => (Some(package), name),
        None => (None, generic_name),
    };
    let base_operator =
        S7_BASE_S3_OPERATORS.contains(&name) || s7_operator_dispatch_args(name).is_some();
    match package {
        None | Some("base") if base_operator => S7GenericTarget::BaseOperator(name.to_string()),
        Some(package) => S7GenericTarget::External {
            package: package.to_string(),
            name: name.to_string(),
        },
        None => S7GenericTarget::Local(name.to_string()),
    }
}

/// Classify an instance method's generic: `generic = "..."`, else its R name.
pub(crate) fn s7_method_target(method: &ParsedMethod) -> S7GenericTarget {
    let generic = method
        .method_attrs
        .generic
        .clone()
        .unwrap_or_else(|| method.r_method_name());
    s7_generic_target(&generic)
}

/// The S7 dispatch arguments of an instance method: `s7(dispatch = "a, b")`,
/// else an operator generic's fixed formals, else the first formal of the
/// generic ([`ParsedMethod::receiver`]; `x` for `transform()`, whose `_data`
/// S7 can't dispatch on).
///
/// The first argument names the receiver. The others are the method's
/// leading parameters, except for a missing `e2` on unary `+` or `-`.
pub(crate) fn s7_dispatch_args(method: &ParsedMethod, target: &S7GenericTarget) -> Vec<String> {
    if let Some(dispatch) = method.method_attrs.s7.dispatch.as_deref() {
        return dispatch.split(',').map(|a| a.trim().to_string()).collect();
    }
    match s7_operator_dispatch_args(target.name()) {
        Some(args) => args.iter().map(|a| a.to_string()).collect(),
        None => {
            let receiver = method.receiver(ClassSystem::S7);
            let receiver = if crate::naming::is_syntactic_r_name(&receiver) {
                &receiver
            } else {
                "x"
            };
            vec![receiver.to_string()]
        }
    }
}

/// The `S7::method()` signature: the class (or `S7::class_any` for a
/// fallback) for the receiver, and `S7::class_any` for every other dispatch
/// argument.
///
/// The other arguments are not narrowed. The method's own argument checks and
/// Rust conversions are the type check, and they report the parameter by name.
/// No single S7 class matches what a parameter accepts in general (an
/// `ExternalPtr<T>` takes the class object, a bare external pointer or a list
/// with `.ptr`; `coerce` widens numeric parameters), so a narrower class would
/// turn accepted values into "Can't find method" errors. A more specific
/// method registered in R still wins over this one.
fn s7_method_signature(class_name: &str, n_dispatch: usize, fallback: bool) -> String {
    let receiver = if fallback {
        "S7::class_any"
    } else {
        class_name
    };
    if n_dispatch <= 1 {
        receiver.to_string()
    } else {
        let mut parts = vec![receiver];
        parts.extend(std::iter::repeat_n("S7::class_any", n_dispatch - 1));
        format!("list({})", parts.join(", "))
    }
}

/// A character vector literal: `"x"` or `c("x", "y")`.
fn r_chr_vector(values: &[String]) -> String {
    let quoted: Vec<String> = values.iter().map(|v| format!("\"{v}\"")).collect();
    match quoted.as_slice() {
        [single] => single.clone(),
        _ => format!("c({})", quoted.join(", ")),
    }
}

/// Emit the load-time definition of a package-local S7 generic: define it
/// when no binding exists, shadow a plain (non-generic) function, otherwise
/// reuse the existing generic.
///
/// The generic's formals are the dispatch arguments (plus `...` unless
/// `no_dots`); the shadow's `class_any` fallback takes the same formals and
/// forwards them, so every method S7 registers on it is signature-compatible.
fn emit_s7_local_generic(
    lines: &mut Vec<String>,
    generic_name: &str,
    dispatch_args: &[String],
    include_dots: bool,
) {
    let generic_symbol = crate::naming::r_def_name(generic_name);
    let dispatch_vec = r_chr_vector(dispatch_args);
    let mut generic_formals = dispatch_args.join(", ");
    if include_dots {
        generic_formals.push_str(", ...");
    }
    let generic_fun = format!("function({generic_formals}) S7::S7_dispatch()");
    let class_any_spec = s7_method_signature("S7::class_any", dispatch_args.len(), true);

    // Classify any existing binding of `generic_name` (#1114). A bare
    // `exists(...)` check is wrong: if the name resolves to a *plain*
    // base/stats closure (var, get, row, col, diag, reshape, ...),
    // `S7::method(<closure>, ...) <-` errors at load ("generic is a
    // function, but not an S3 generic function") and the package fails
    // to install. Only create/reuse when the existing binding is
    // something S7::method<- accepts as a generic: an S7 generic, a
    // primitive, an S3 standard generic, or an S4 generic. Otherwise
    // shadow it with a package-local S7 generic.
    //
    // Emit an `if (!base::exists(...))` / `else if ({classifier})` chain
    // rather than a top-level `.mx_gen <- ...` assignment. The leading
    // statement must NOT be an assignment: roxygen2 documents the first
    // top-level binding after the doc block, and a `.mx_gen <- ...` there
    // pollutes every S7 man page with a bogus \alias{.mx_gen}/\usage. The
    // `.mx_gen` binding used by the classifier lives inside the braced
    // `else if` condition, which roxygen2 does not descend into.
    //
    // `base::exists`/`base::get`: once we define a shadow generic named
    // e.g. `get`, a bare `get(...)` in a later generic's classifier would
    // route through our own generic. Qualify to stay robust.
    lines.push(format!(
        "if (!base::exists(\"{generic_name}\", mode = \"function\")) {{"
    ));
    lines.push("  # No existing binding; define a plain package-local S7 generic.".to_string());
    lines.push(format!(
        "  {generic_symbol} <- S7::new_generic(\"{generic_name}\", {dispatch_vec}, {generic_fun})"
    ));
    lines.push(format!(
        "}} else if (local({{ .mx_gen <- base::get(\"{generic_name}\", mode = \"function\"); !(inherits(.mx_gen, \"S7_generic\") || is.primitive(.mx_gen) || isTRUE(utils::isS3stdGeneric(.mx_gen)) || methods::isGeneric(\"{generic_name}\")) }})) {{"
    ));
    lines.push(format!(
        "  # `{generic_name}` resolves to a plain (non-generic) function S7 cannot"
    ));
    lines.push(
        "  # attach a method to. Define a package-local S7 generic that shadows it,".to_string(),
    );
    lines.push(
        "  # with a class_any fallback delegating to the masked function so ordinary".to_string(),
    );
    lines.push(
        "  # (non-S7) calls (e.g. var(1:10)) keep working. S4 generics also take this".to_string(),
    );
    lines.push("  # path; the fallback preserves their dispatch.".to_string());
    // `local()` gives the fallback closure its own environment holding an
    // eagerly-assigned `.mx_masked` (assignment forces the value now: a
    // function *argument* would stay an unforced promise and later see the
    // reused `.mx_gen`, which is why we don't pass it as one).
    lines.push(format!("  {generic_symbol} <- local({{"));
    lines.push(format!(
        "    .mx_masked <- base::get(\"{generic_name}\", mode = \"function\")"
    ));
    lines.push(format!(
        "    .mx_g <- S7::new_generic(\"{generic_name}\", {dispatch_vec}, {generic_fun})"
    ));
    lines.push(format!(
        "    S7::method(.mx_g, {class_any_spec}) <- function({generic_formals}) .mx_masked({generic_formals})"
    ));
    lines.push("    .mx_g".to_string());
    lines.push("  })".to_string());
    lines.push("}".to_string());
    lines.push("# else: existing usable generic (S7/primitive/S3/S4) — reuse as-is.".to_string());
}

// endregion

/// Roxygen prose for the fast-path dispatch shortcut advisory block.
///
/// Shared between the inherent-impl S7 generator ([`generate_s7_class`])
/// and the trait-impl S7 generator
/// (`miniextendr_impl_trait::r_wrappers::generate_trait_s7_r_wrapper`) so both
/// emit identical guidance. Returns `#'`-prefixed lines (no trailing `@param`
/// / `@name` scaffolding — the caller appends those).
pub(crate) fn shortcut_advisory_lines(method_name: &str, class_name: &str) -> Vec<String> {
    vec![
        format!(
            "#' Fast-path shortcut for the `{}` S7 method on `{}`.",
            method_name, class_name
        ),
        "#'".to_string(),
        "#' Calls the underlying Rust routine directly, bypassing `S7::S7_dispatch()`".to_string(),
        "#' (the class walk + method-table lookup). Use in hot loops where the".to_string(),
        "#' per-call dispatch overhead matters. **Footgun:** this shortcut does not".to_string(),
        // ASCII only: a standalone `tools::checkRd()` flags non-ASCII Rd text.
        "#' perform subclass dispatch: a method override defined on a child class".to_string(),
        "#' will *not* be honoured. Use the generic when subclassing is possible.".to_string(),
    ]
}

/// Map a Rust return type to an S7 class name.
///
/// Returns `None` if the type doesn't map to any S7 class — the caller
/// then omits the `class = …` constraint (so S7 uses `class_any`).
///
/// # S7 Class Mapping
///
/// | Rust Type | S7 Class |
/// |-----------|----------|
/// | `i32`, `i16`, `i8` | `class_integer` |
/// | `f64`, `f32` | `class_double` |
/// | `bool` | `class_logical` |
/// | `u8` | `class_raw` |
/// | `String`, `&str` | `class_character` |
/// | `Vec<i32>` | `class_integer` |
/// | `Vec<f64>` | `class_double` |
/// | `Vec<bool>` | `class_logical` |
/// | `Vec<String>` | `class_character` |
/// | `Option<T>` | `NULL \| class_T` (union) |
/// | `SomeUserType` (bare ident) | `.__MX_CLASS_REF_SomeUserType__` |
///
/// For bare user-defined path types the macro emits the same
/// `.__MX_CLASS_REF_<Type>__` placeholder used for parent-class and
/// `convert_from`/`convert_to` references (see [`#154`]). The resolver in
/// `miniextendr_api::registry::write_r_wrappers_to_file` swaps the
/// placeholder for the R-visible class name recorded in `MX_CLASS_BLOCKS`
/// — so `class = "Override"` on an S7 impl block is honored, and child
/// class properties tighten from `class_any` to the real class.
///
/// Unresolved types fall through the existing CLASS_REF mechanism:
/// the bare Rust name is emitted with a compile-time warning. If the
/// user returns a type that isn't a registered class at all, they'll
/// see that warning + a `object '…' not found` at R load time.
pub(super) fn rust_type_to_s7_class(ty: &syn::Type) -> Option<String> {
    match ty {
        syn::Type::Path(type_path) => {
            let seg = type_path.path.segments.last()?;
            let ident = seg.ident.to_string();

            match ident.as_str() {
                // Scalar types
                "i32" | "i16" | "i8" | "isize" => Some("S7::class_integer".to_string()),
                "f64" | "f32" => Some("S7::class_double".to_string()),
                "bool" => Some("S7::class_logical".to_string()),
                "u8" => Some("S7::class_raw".to_string()),
                "String" => Some("S7::class_character".to_string()),

                // Vec types - check inner type
                "Vec" => {
                    if let syn::PathArguments::AngleBracketed(args) = &seg.arguments
                        && let Some(syn::GenericArgument::Type(inner)) = args.args.first()
                    {
                        // Recursively get the inner type's class
                        return rust_type_to_s7_class(inner);
                    }
                    None
                }

                // Option types - create union with NULL
                "Option" => {
                    if let syn::PathArguments::AngleBracketed(args) = &seg.arguments
                        && let Some(syn::GenericArgument::Type(inner)) = args.args.first()
                        && let Some(inner_class) = rust_type_to_s7_class(inner)
                    {
                        return Some(format!("NULL | {}", inner_class));
                    }
                    None
                }

                // Result types - use the Ok type
                "Result" => {
                    if let syn::PathArguments::AngleBracketed(args) = &seg.arguments
                        && let Some(syn::GenericArgument::Type(inner)) = args.args.first()
                    {
                        return rust_type_to_s7_class(inner);
                    }
                    None
                }

                // Bare, un-generic single-segment identifier — reuse the
                // CLASS_REF write-time placeholder so the resolver swaps
                // in the registered R-visible class name (honoring any
                // `class = "Override"` on the referenced impl block).
                // Paths with `::`, generics, or a lowercase leading char
                // are rejected to avoid matching crate-local aliases,
                // primitives, or type parameters — those fall through
                // to `None` and the caller omits the `class =` entirely.
                _ if type_path.path.segments.len() == 1
                    && matches!(seg.arguments, syn::PathArguments::None)
                    && is_bare_identifier(&ident)
                    && ident.chars().next().is_some_and(|c| c.is_ascii_uppercase()) =>
                {
                    // S7 property class constraint: use the OR_ANY variant so
                    // an unregistered type (or a registered-but-non-S7 class)
                    // falls back silently to `class_any`, restoring pre-#154
                    // behavior for those edge cases (#203).
                    Some(class_ref_or_any_or_verbatim(&ident))
                }

                _ => None,
            }
        }
        syn::Type::Reference(type_ref) => {
            // Handle &str
            if let syn::Type::Path(type_path) = type_ref.elem.as_ref()
                && let Some(seg) = type_path.path.segments.last()
                && seg.ident == "str"
            {
                return Some("S7::class_character".to_string());
            }
            // Recurse for other reference types
            rust_type_to_s7_class(&type_ref.elem)
        }
        _ => None,
    }
}

/// Generates the R wrapper of an S7-style class, in the parts the wrapper
/// writer merges per type ([`super::ClassWrapper`], #1776).
///
/// Produces the following R code:
/// - Class definition: `ClassName <- S7::new_class("ClassName", ...)` with a `.ptr` property
///   of `class_any` holding the `ExternalPtr`, plus optional computed properties
/// - Constructor: inline in `new_class(constructor = function(...) ...)`, supports
///   `.ptr` shortcut parameter for wrapping pre-built ExternalPtr returns; a
///   subclass's `new_object()` calls its parent initializer with that pointer.
///   Explicit `parent_args` override the automatic choice of constructor arguments.
/// - Properties: `S7::new_property(...)` for each getter/setter/validator annotated
///   with `#[miniextendr(s7(getter))]` etc., with support for class constraints,
///   defaults, required, frozen, and deprecated modifiers
/// - Instance methods: `S7::new_generic(...)` + `S7::method(generic, class)` pairs
///   dispatching to Rust `.Call()` wrappers via `x@.ptr` (see
///   [`S7GenericTarget`] for where the generic comes from)
/// - External generics: `S7::new_external_generic("pkg", "name", dispatch_args)`
///   for `s7(generic = "pkg::name")`
/// - Multiple dispatch: via `#[miniextendr(s7(dispatch = "x, other"))]`, and on
///   `(e1, e2)` for `Ops` except `!` (which dispatches on `e1` alone)
/// - Fallback methods: `S7::method(generic, S7::class_any)` with `tryCatch` for
///   safe slot access on non-S7 objects
/// - Static methods: regular functions named `ClassName_method(...)`
/// - Convert methods: `S7::method(convert, list(From, To))` for `convert_from`
///   and `convert_to` annotations
/// - S7 parent/abstract: optional `parent` and `abstract = TRUE` in class definition
///
/// Roxygen2 documentation and `@importFrom S7 ...` tags are generated automatically.
///
/// The class definition, with its properties and constructor, is the head; the
/// methods, static methods and `convert()` methods are the members.
pub fn generate_s7_class(parsed_impl: &ParsedImpl) -> super::ClassWrapper {
    use crate::r_class_formatter::{
        ClassDocBuilder, MethodContext, MethodDocBuilder, ParsedImplExt, should_export_from_tags,
    };

    let class_name = parsed_impl.class_name();
    let type_ident = &parsed_impl.type_ident;
    let class_doc_tags = &parsed_impl.doc_tags;
    // Check if class has @noRd - if so, skip method documentation and exports. A
    // plain `noexport` (without `internal`) is folded in too — it must suppress
    // Rd contribution entirely, matching `ClassDocBuilder::build`'s `suppress_rd`
    // gate. `should_export` (below) already independently gates @export/@exportMethod.
    let class_has_no_rd = crate::roxygen::has_roxygen_tag(class_doc_tags, "noRd")
        || (parsed_impl.noexport && !parsed_impl.internal);
    let should_export =
        should_export_from_tags(class_doc_tags, parsed_impl.noexport || parsed_impl.internal);

    let mut w = super::ClassWrapper::default();
    let mut lines = Vec::new();

    // Collect S7 property getters, setters, and validators
    // Property name is: s7_prop if specified, else method name
    // We store method idents so we can look them up later
    /// Accumulated metadata for a single S7 property, built up from getter,
    /// setter, and validator method annotations during the first pass over methods.
    struct S7Property {
        /// Property name (from `#[miniextendr(s7(prop = "..."))]` or the method ident).
        name: String,
        /// Ident of the method annotated with `#[miniextendr(s7(getter))]`.
        getter_method_ident: Option<String>,
        /// Ident of the method annotated with `#[miniextendr(s7(setter))]`.
        setter_method_ident: Option<String>,
        /// Ident of the method annotated with `#[miniextendr(s7(validate))]`.
        validator_method_ident: Option<String>,
        /// S7 class type inferred from the getter's return type (e.g., `"S7::class_double"`).
        class_type: Option<String>,
        /// Default value as an R expression string (from `#[miniextendr(s7(default = "..."))]`).
        default_value: Option<String>,
        /// When `true`, the property errors if not provided during construction.
        required: bool,
        /// When `true`, the property can only be set once (subsequent sets error).
        frozen: bool,
        /// If set, a deprecation warning is emitted when the property is accessed or set.
        deprecated: Option<String>,
        /// Documentation extracted from the getter method's first doc line.
        /// Used to emit `#' @prop name doc` in the class-level roxygen block.
        doc: Option<String>,
    }

    // In declaration order, which R shows and `x[[1]]` counts in.
    let mut properties: Vec<S7Property> = Vec::new();
    let mut property_method_idents: std::collections::HashSet<String> =
        std::collections::HashSet::new();

    // First pass: collect all property methods (getters, setters, validators)
    for method in &parsed_impl.methods {
        if !method.should_include() {
            continue;
        }
        let attrs = &method.method_attrs;

        if attrs.s7.getter || attrs.s7.setter || attrs.s7.validate {
            let method_ident = crate::naming::ident_name(&method.ident);
            let prop_name = attrs
                .s7
                .prop
                .clone()
                .unwrap_or_else(|| method_ident.clone());

            property_method_idents.insert(method_ident.clone());

            let index = properties
                .iter()
                .position(|p| p.name == prop_name)
                .unwrap_or_else(|| {
                    properties.push(S7Property {
                        name: prop_name,
                        getter_method_ident: None,
                        setter_method_ident: None,
                        validator_method_ident: None,
                        class_type: None,
                        default_value: None,
                        required: false,
                        frozen: false,
                        deprecated: None,
                        doc: None,
                    });
                    properties.len() - 1
                });
            let entry = &mut properties[index];

            if attrs.s7.getter {
                entry.getter_method_ident = Some(method_ident.clone());
                // Extract S7 class type from getter's return type
                if let syn::ReturnType::Type(_, ret_type) = &method.sig.output {
                    entry.class_type = rust_type_to_s7_class(ret_type);
                }
                // Capture property attributes from getter
                if let Some(ref default) = attrs.s7.default {
                    entry.default_value = Some(default.clone());
                }
                if attrs.s7.required {
                    entry.required = true;
                }
                if attrs.s7.frozen {
                    entry.frozen = true;
                }
                if let Some(ref msg) = attrs.s7.deprecated {
                    entry.deprecated = Some(msg.clone());
                }
                // Extract full doc from getter's doc comment for @prop documentation
                // in the class-level roxygen block.  After #578 the auto_description
                // path emits @title (para 1), @description (para 2), @details (para 3+).
                // We collect all three to surface the complete doc under @prop.
                // Multi-line @prop is supported by roxygen2 8.0.0 (continuation lines
                // indented with two spaces).
                entry.doc = extract_prop_doc_from_tags(&method.doc_tags);
            }
            if attrs.s7.setter {
                entry.setter_method_ident = Some(method_ident.clone());
            }
            if attrs.s7.validate {
                entry.validator_method_ident = Some(method_ident);
            }
        }
    }

    // Helper to find method by ident
    let find_method = |ident: &str| -> Option<&ParsedMethod> {
        parsed_impl.methods.iter().find(|m| m.ident == ident)
    };

    // Determine imports based on whether we have properties and what class types are used
    let base_imports = "new_class class_any new_object S7_object new_generic method";
    let mut import_parts: Vec<&str> = vec![base_imports];

    if !properties.is_empty() {
        import_parts.push("new_property");
    }

    // The `convert()` methods bind S7's `convert` by name: the class docs
    // import it for whichever impl block of the type has them.
    let has_convert_methods = parsed_impl.methods.iter().any(|m| {
        m.should_include()
            && (m.method_attrs.s7.convert_from.is_some() || m.method_attrs.s7.convert_to.is_some())
    });
    if has_convert_methods {
        w.class_doc_lines
            .push("#' @importFrom S7 convert".to_string());
    }

    // Collect unique S7 class types used in properties
    let mut class_imports: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for prop in &properties {
        if let Some(ref class_type) = prop.class_type {
            // Extract class name from "S7::class_xxx" or "NULL | S7::class_xxx"
            for part in class_type.split('|') {
                let part = part.trim();
                if let Some(class_name) = part.strip_prefix("S7::") {
                    class_imports.insert(class_name);
                }
            }
        }
    }
    // Sort for deterministic output
    let mut sorted_imports: Vec<&str> = class_imports.into_iter().collect();
    sorted_imports.sort();
    for class_name in sorted_imports {
        import_parts.push(class_name);
    }

    let imports = format!("@importFrom S7 {}", import_parts.join(" "));

    // Inline constructors share the class roxygen block. Give the block
    // both source locations, just as a standalone constructor has its own.
    let ctor = parsed_impl.constructor_context();
    if let Some(ctx) = &ctor {
        lines.push(ctx.source_comment(type_ident));
    }

    // Class definition with documentation
    let class_docs = ClassDocBuilder::new(&class_name, type_ident, class_doc_tags, "S7")
        .with_imports(&imports)
        .with_export_control(parsed_impl.internal, parsed_impl.noexport);
    lines.extend(class_docs.build());
    w.class_docs = class_docs.docs();
    w.mark_class_doc_lines(&mut lines, parsed_impl);

    // Document constructor params — include constructor @param tags and auto-generate
    // for undocumented ones. Class-level @param tags are already emitted by ClassDocBuilder;
    // constructor-level @param tags must be explicitly pushed here since S7 inlines the
    // constructor inside new_class().
    // Skip if class has @noRd
    if !class_has_no_rd {
        if let Some(ctx) = &ctor {
            // The inline constructor has no roxygen block of its own. Keep
            // the class description and page tags; describe construction in
            // Details. Parameters still follow the class-first policy below.
            for tag in &ctx.method.doc_tags {
                match crate::roxygen::roxygen_tag_name(tag) {
                    Some("description") => {
                        let details = tag.replacen(
                            "@description",
                            &format!("@details \\code{{{class_name}()}}:"),
                            1,
                        );
                        crate::roxygen::push_roxygen_tags_str(&mut lines, &[&details]);
                    }
                    Some(
                        "details" | "return" | "returns" | "examples" | "examplesIf" | "example",
                    ) => {
                        crate::roxygen::push_roxygen_tags_str(&mut lines, &[tag]);
                    }
                    _ => {}
                }
            }
            let mx_doc = ctx.choice_param_docs();
            for formal in crate::roxygen::split_r_formals(&ctx.params) {
                let param_name = crate::roxygen::formal_name(formal);
                if param_name == ".ptr" || param_name == "..." {
                    continue;
                }
                // Check if already documented at the class level (impl block doc_tags)
                let in_class_docs = crate::roxygen::param_documented(class_doc_tags, param_name);
                if in_class_docs {
                    continue; // Already emitted by ClassDocBuilder
                }
                // Check if documented in the constructor method's doc_tags
                let ctor_tag = crate::roxygen::find_param_tag(&ctx.method.doc_tags, param_name);
                if let Some(tag) = ctor_tag {
                    // Record authored arguments with the class docs so the
                    // writer suppresses later member defaults on this page.
                    crate::roxygen::push_roxygen_tags_str(&mut w.class_docs, &[tag.as_str()]);
                } else if crate::roxygen::params_documented_elsewhere(
                    class_doc_tags,
                    Some(&class_name),
                ) {
                    // The class block joins (`@rdname`) or inherits from a
                    // topic that documents the argument (#1590).
                    continue;
                } else if let Some(doc) = mx_doc.get(param_name) {
                    // Choice param: the literal `choices(...)` line, or a
                    // match_arg placeholder rewritten at wrapper write time to
                    // the rendered choice description (#210).
                    lines.push(super::class_default(format!(
                        "#' @param {} {}",
                        param_name, doc
                    )));
                } else {
                    lines.push(super::class_default(format!(
                        "#' @param {} (undocumented)",
                        param_name
                    )));
                }
            }
        }
        // .ptr is always a constructor param. On an author topic (impl-level
        // `@rdname other`) the topic's own block documents it: the class block
        // sorts after that block, and roxygen2 keeps the later `@param` (#1590).
        if !crate::roxygen::has_roxygen_tag(class_doc_tags, "param .ptr")
            && !crate::roxygen::joins_author_topic(class_doc_tags, Some(&class_name))
        {
            lines.push(super::class_default(
                "#' @param .ptr Internal pointer (used by static methods, not for direct use).",
            ));
        }

        // @prop tags for impl-block S7 properties (getter/setter pairs).
        // These appear in the class-level @rdname page via roxygen2's @prop tag.
        //
        // Properties that ARE constructor formals are already documented above via
        // @param and must NOT also receive @prop — roxygen2 8.0.0 treats @param /
        // @prop as disjoint sets (constructor formals → @param; getter/setter-only
        // props → @prop). Collect the constructor-formal names and skip them here.
        let constructor_param_names: std::collections::HashSet<String> = if let Some(ctx) = &ctor {
            ctx.params
                .split(", ")
                .filter(|p| !p.is_empty())
                .map(|p| p.split('=').next().unwrap_or(p).trim().to_string())
                .filter(|n| n != ".ptr" && n != "...")
                .collect()
        } else {
            std::collections::HashSet::new()
        };
        for prop in &properties {
            if constructor_param_names.contains(&prop.name) {
                continue; // already documented as @param above
            }
            let doc = prop.doc.as_deref().unwrap_or("(undocumented property)");
            // Emit @prop with multi-line continuation support (roxygen2 8.0.0+).
            // First line: `#' @prop <name> <para1>`.
            // Additional paragraphs: `#'   <continuation>` (two-space indent),
            // a bare `#'` between them.
            let mut prop_lines = doc.lines();
            if let Some(first_line) = prop_lines.next() {
                lines.push(format!("#' @prop {} {}", prop.name, first_line));
                for continuation in prop_lines {
                    lines.push(if continuation.trim().is_empty() {
                        "#'".to_string()
                    } else {
                        format!("#'   {}", continuation)
                    });
                }
            } else {
                lines.push(format!("#' @prop {} {}", prop.name, doc));
            }
        }

        // @prop tags for sidecar (r_data_accessors) properties.
        // Emitted via a write-time placeholder that MX_S7_SIDECAR_PROPS resolves.
        // The placeholder is replaced in `write_r_wrappers_to_file` with one
        // `#' @prop field doc` line per registered sidecar field.
        if parsed_impl.r_data_accessors.enabled() {
            lines.push(format!(
                ".__MX_S7_SIDECAR_PROP_DOCS_{}__",
                crate::naming::placeholder_name(&type_ident.to_string())
            ));
        }
    }

    // S7::new_class — optionally include parent and abstract
    if let Some(ref parent) = parsed_impl.s7_parent {
        // Use a placeholder so the resolver can look up the actual R class name
        // at wrapper write time (handles `class = "Override"` on the parent).
        let parent_ref = class_ref_or_verbatim(parent);
        lines.push(format!(
            "{} <- S7::new_class(\"{}\", parent = {},",
            class_name, class_name, parent_ref
        ));
    } else {
        lines.push(format!(
            "{} <- S7::new_class(\"{}\",",
            class_name, class_name
        ));
    }

    if parsed_impl.s7_unqualified_class {
        lines.push("  package = NULL,".to_string());
    }
    if parsed_impl.s7_abstract {
        lines.push("  abstract = TRUE,".to_string());
    }

    // Properties - .ptr holds the ExternalPtr, plus computed/dynamic properties
    // When r_data_accessors is set, merge with sidecar properties from #[derive(ExternalPtr)]
    // Collect property items into a vec, then join with ",\n" to avoid bare commas on standalone lines
    let mut prop_items: Vec<String> = Vec::new();
    prop_items.push("    .ptr = S7::class_any".to_string());

    // Every lambda below keeps the `.Call()` result in `.val` and raises a
    // tagged condition before using it: a lambda that returned or discarded it
    // would hand R the condition object as the property value, or drop the
    // setter's refusal, and S7 calls a property's setter without checking the
    // value's class first (#1675). Neither NULL nor FALSE names a call.
    let raise = crate::method_return_builder::condition_check_lines_with_default(
        "",
        crate::r_wrapper_builder::CallAttribution::NoCall.raise_default(),
    )
    .concat();

    let value = crate::method_return_builder::plain_return("", "NULL");
    // Constructor lines that check the properties of the new object.
    let mut validate_new = Vec::new();

    // Generate computed/dynamic properties
    for prop in &properties {
        // Generate property definition
        let mut prop_parts = Vec::new();

        // Add class constraint if known (inferred from getter return type)
        if let Some(ref class_type) = prop.class_type {
            prop_parts.push(format!("class = {}", class_type));
        }

        // Handle default value or required pattern
        if prop.required {
            // Required pattern: error if not provided
            prop_parts.push(format!(
                "default = quote(stop(\"@{} is required\"))",
                prop.name
            ));
        } else if let Some(ref default) = prop.default_value {
            // Explicit default value (R expression)
            prop_parts.push(format!("default = {}", default));
        }

        // S7 never validates a property with a getter. Its setter below and
        // the constructor call the validator instead.
        let mut validate = String::new();
        if let Some(ref validator_ident) = prop.validator_method_ident
            && let Some(validator_method) = find_method(validator_ident)
        {
            let ctx = MethodContext::new(validator_method, type_ident);
            // Validator is called with just the value, not self.
            // sys.call() would name S7 internals here.
            let call = |value: &str| {
                crate::r_wrapper_builder::DotCallBuilder::new(&ctx.c_ident)
                    .with_lambda_call_attribution(ctx.call_attribution)
                    .with_args(&[value])
                    .build()
            };
            let validator_call = call("value");
            if let Some(getter) = prop.getter_method_ident.as_deref().and_then(find_method) {
                validate = format!(".val <- {validator_call}; {raise}; ");
                let get = MethodContext::new(getter, type_ident)
                    .without_prelude()
                    .instance_lambda_call(".mx_ptr");
                for step in [get, call(".val")] {
                    validate_new.push(format!("    .val <- {step}"));
                    validate_new.push(format!("    {raise}"));
                }
            } else {
                prop_parts.push(format!(
                    "validator = function(value) {{ .val <- {validator_call}; {value} }}"
                ));
            }
        }

        // Generate getter (with optional deprecation warning)
        if let Some(ref getter_ident) = prop.getter_method_ident
            && let Some(getter_method) = find_method(getter_ident)
        {
            // The lambda runs no prelude (`without_prelude`).
            let ctx = MethodContext::new(getter_method, type_ident).without_prelude();
            let getter_call = ctx.instance_lambda_call("self@.ptr");
            let get = format!(".val <- {getter_call}; {value}");
            if let Some(ref msg) = prop.deprecated {
                // Deprecated getter: emit warning then return value
                prop_parts.push(format!(
                    "getter = function(self) {{ warning(\"Property @{} is deprecated: {}\"); {} }}",
                    prop.name, msg, get
                ));
            } else {
                prop_parts.push(format!("getter = function(self) {{ {get} }}"));
            }
        }

        // Generate setter (with optional frozen/deprecation handling)
        if let Some(ref setter_ident) = prop.setter_method_ident
            && let Some(setter_method) = find_method(setter_ident)
        {
            // The lambda runs no prelude (`without_prelude`). Its formal is
            // `value`, whatever the Rust parameter is called.
            let ctx = MethodContext::new(setter_method, type_ident).without_prelude();
            let mut sig = setter_method.sig.clone();
            for arg in &mut sig.inputs {
                if let syn::FnArg::Typed(arg) = arg
                    && !matches!(&*arg.pat, syn::Pat::Ident(p) if p.ident == "self")
                {
                    *arg.pat = syn::parse_quote!(value);
                }
            }
            let args = crate::r_wrapper_builder::build_r_call_args_from_sig(
                &sig,
                &Default::default(),
                Default::default(),
            );
            let setter_call = crate::r_wrapper_builder::DotCallBuilder::new(&ctx.c_ident)
                .with_lambda_call_attribution(ctx.call_attribution)
                .with_self("self@.ptr")
                .with_args_str(&args)
                .build();
            let mut set = format!("{validate}.val <- {setter_call}; {raise}");
            if setter_method.setter_effect(type_ident) == Some(super::SetterEffect::Replace) {
                // Only this object gets the new value; its copies keep theirs.
                set.push_str("; self@.ptr <- .val");
            }

            if prop.frozen {
                // Frozen pattern: error if property was already set (non-NULL)
                // Note: This is a simplified check; true frozen behavior would need
                // a separate flag in the object to track if ever set
                if let Some(ref msg) = prop.deprecated {
                    prop_parts.push(format!(
                        "setter = function(self, value) {{ warning(\"Property @{} is deprecated: {}\"); if (!is.null(self@{})) stop(\"Property @{} is frozen and cannot be modified\"); {}; self }}",
                        prop.name, msg, prop.name, prop.name, set
                    ));
                } else {
                    prop_parts.push(format!(
                        "setter = function(self, value) {{ if (!is.null(self@{})) stop(\"Property @{} is frozen and cannot be modified\"); {}; self }}",
                        prop.name, prop.name, set
                    ));
                }
            } else if let Some(ref msg) = prop.deprecated {
                // Deprecated setter: emit warning then set value
                prop_parts.push(format!(
                    "setter = function(self, value) {{ warning(\"Property @{} is deprecated: {}\"); {}; self }}",
                    prop.name, msg, set
                ));
            } else {
                // Normal setter
                prop_parts.push(format!("setter = function(self, value) {{ {set}; self }}"));
            }
        }

        if prop_parts.is_empty() {
            // This shouldn't happen, but handle gracefully
            prop_items.push(format!("    {} = S7::new_property()", prop.name));
        } else {
            prop_items.push(format!(
                "    {} = S7::new_property({})",
                prop.name,
                prop_parts.join(", ")
            ));
        }
    }

    if parsed_impl.r_data_accessors.enabled() {
        lines.push("  properties = c(list(".to_string());
    } else {
        lines.push("  properties = list(".to_string());
    }
    lines.push(prop_items.join(",\n"));

    // Close the properties list (or merge with sidecar properties)
    if parsed_impl.r_data_accessors.enabled() {
        let type_name = type_ident.to_string();
        lines.push(format!("  ), .rdata_properties_{}),", type_name));
    } else {
        lines.push("  ),".to_string());
    }

    let mut constructor = Vec::new();
    let parent_object = |ptr: &str| {
        if parsed_impl.s7_parent.is_some() {
            format!(".mx_parent_part(.ptr = {ptr})")
        } else {
            "S7::S7_object()".to_string()
        }
    };

    if let Some(ctx) = &ctor {
        let ctor_preconditions = ctx.precondition_checks();
        let ctor_match_arg = ctx.match_arg_prelude();
        let params_with_ptr = if ctx.params.is_empty() {
            ".ptr = NULL".to_string()
        } else {
            format!("{}, .ptr = NULL", ctx.params)
        };
        constructor.push(format!("function({}) {{", params_with_ptr));
        // Preconditions + match.arg only when not using .ptr shortcut
        if !ctor_preconditions.is_empty() || !ctor_match_arg.is_empty() {
            constructor.push("  if (is.null(.ptr)) {".to_string());
            for check in &ctor_preconditions {
                constructor.push(format!("    {}", check));
            }
            for line in &ctor_match_arg {
                constructor.push(format!("    {}", line));
            }
            constructor.push("  }".to_string());
        }
        constructor.push("  if (!is.null(.ptr)) {".to_string());
        constructor.push(format!(
            "    S7::new_object({}, .ptr = .ptr)",
            parent_object(".ptr")
        ));
        constructor.push("  } else {".to_string());
        constructor.push(format!("    .val <- {}", ctx.static_call()));
        constructor.extend(ctx.condition_check_lines("    "));
        let ptr = if validate_new.is_empty() {
            ".val"
        } else {
            constructor.push("    .mx_ptr <- .val".to_string());
            constructor.append(&mut validate_new);
            ".mx_ptr"
        };
        constructor.push(format!(
            "    S7::new_object({}, .ptr = {ptr})",
            parent_object(ptr)
        ));
        constructor.push("  }".to_string());
        constructor.push("}".to_string());
    } else {
        // No constructor: the factories and cross-class returns wrap their
        // pointer with `Class(.ptr = val)`, and `Class()` raises an error
        // rather than build an object without a pointer. An abstract class
        // keeps S7's own refusal ("Can't construct an object from abstract
        // class"). S7 requires `new_object()` in the body.
        constructor.push("function(.ptr = NULL) {".to_string());
        if !parsed_impl.s7_abstract {
            constructor.push(format!("  {}", super::no_constructor_guard(&class_name)));
        }
        constructor.push(format!(
            "  S7::new_object({}, .ptr = .ptr)",
            parent_object(".ptr")
        ));
        constructor.push("}".to_string());
    }

    if let Some(parent) = &parsed_impl.s7_parent {
        // Choose the initializer once, in the constructor's private environment.
        // Its call must stay inside new_object(): S7 permits an abstract parent
        // constructor to run while it is building its child's parent part.
        lines.push("  constructor = local({".to_string());
        let parent_ref = if is_bare_identifier(parent) {
            crate::r_class_formatter::constructor_ref(&class_ref_or_verbatim(parent))
        } else if crate::naming::is_syntactic_r_name(parent) {
            // A dotted R name can be imported from the parent namespace.
            format!(r#"base::get("{parent}", envir = .miniextendr_namespace)"#)
        } else {
            parent.clone()
        };
        lines.push(format!("    .mx_class <- {parent_ref}"));
        if let Some(args) = &parsed_impl.s7_parent_args {
            // The initializer sees the same .ptr on both paths. A returned
            // object has no Rust constructor arguments to forward.
            lines.push(format!(
                "    .mx_parent_part <- function(.ptr) .mx_class@constructor({})",
                args.value()
            ));
        } else {
            lines.extend([
                "    .mx_props <- S7::prop_info(.mx_class)",
                "    .mx_parent_part <- if (.mx_class@abstract && !any(.mx_props$name != \".ptr\" & (!.mx_props$getter | .mx_props$setter))) {",
                "      function(.ptr) S7::S7_object()",
                "    } else if (\".ptr\" %in% names(formals(.mx_class@constructor))) {",
                "      .mx_class@constructor",
                "    } else {",
                "      function(.ptr) .mx_class@constructor()",
                "    }",
            ].map(str::to_string));
        }
        lines.extend(constructor.into_iter().map(|line| format!("    {line}")));
        lines.push("  })".to_string());
    } else {
        constructor[0].insert_str(0, "constructor = ");
        lines.extend(constructor.into_iter().map(|line| format!("  {line}")));
    }

    lines.push(")".to_string());
    lines.push(String::new());
    if parsed_impl.s7_field_syntax {
        lines.extend(super::field_syntax::s7_field_methods(
            parsed_impl,
            !class_has_no_rd,
        ));
    }
    w.head = std::mem::take(&mut lines);

    // Instance methods as S7 generics + methods
    // Skip methods that are property getters/setters (they're handled as S7 properties)
    for ctx in parsed_impl.instance_method_contexts() {
        let method_ident = crate::naming::ident_name(&ctx.method.ident);
        if property_method_idents.contains(&method_ident) {
            continue;
        }

        let method_attrs = &ctx.method.method_attrs;
        let target = s7_generic_target(&ctx.generic_name());
        // The bare generic name (a `pkg::` qualifier only picks the target).
        let generic_name = target.name().to_string();
        // Quote operator names when they appear as R symbols.
        let generic_symbol = crate::naming::r_def_name(&generic_name);

        let dispatch_args = s7_dispatch_args(ctx.method, &target);
        let receiver = dispatch_args[0].as_str();
        let include_dots = target.method_takes_dots(ctx.method);
        let (method_formals, signature) = if target.missing_operand(&ctx.params) {
            // S7 requires the binary generic's formals even for unary signs.
            // Only dispatch sees the missing e2. The Rust call takes no operand.
            (
                dispatch_args.join(", "),
                format!("list({class_name}, S7::class_missing)"),
            )
        } else {
            (
                ctx.instance_formals_with_receiver(receiver, include_dots),
                s7_method_signature(&class_name, dispatch_args.len(), method_attrs.s7.fallback),
            )
        };
        w.member_names.push(format!(
            "the S7 method of `{generic_name}` for `{signature}`"
        ));

        // Emit the generic-doc marker BEFORE the source comment so that the
        // write-time pass can place the standalone Rd page before the method block.
        // This ensures the synthesised doc block (ending with NULL) is always
        // separated from the method's roxygen comment by the source `# comment` line,
        // preventing roxygen2 from merging the two blocks into one.
        //
        // Only package-owned generics get a marker; fallback methods dispatch on
        // S7::class_any, and base operators / external generics belong elsewhere.
        if matches!(target, S7GenericTarget::Local(_))
            && !method_attrs.s7.fallback
            && !class_has_no_rd
        {
            let no_dots_str = if include_dots { "false" } else { "true" };
            lines.push(format!(
                ".__MX_GENERIC_DOC__(kind=\"S7\", generic=\"{generic_name}\", class=\"{class_name}\", export={should_export}, dispatch=\"{}\", no_dots={no_dots_str})",
                dispatch_args.join(",")
            ));
        }

        lines.push(ctx.source_comment(type_ident));

        // For fallback methods (class_any), check class before using @ to extract
        // the pointer. Non-S7 objects can't have @.ptr: error in R rather than
        // passing a wrong type to Rust (which would segfault). The error is the
        // shared argument error on the receiver (#1591), attributed like
        // `stop()` was to the method's call.
        let self_expr = if method_attrs.s7.fallback {
            format!(
                "if (inherits({receiver}, \"S7_object\")) {receiver}@.ptr else .miniextendr_arg_error(\"{receiver}\", paste0(\"must be an S7 object, got \", class({receiver})[[1L]]))"
            )
        } else {
            format!("{receiver}@.ptr")
        };
        let call = ctx.instance_call(&self_expr);

        // Fallback methods dispatch on `S7::class_any`, so a per-class shortcut
        // is meaningless. Skip them. `s7(no_shortcut)` opts a method out
        // explicitly (e.g. to avoid a name collision with a sidecar accessor).
        // An operator R name (`r_name = "[["`) has no syntactic shortcut name,
        // so it gets none (see `s7_shortcut_name`).
        let method_name = ctx.method.r_method_name();
        let shortcut_name = if method_attrs.s7.fallback || method_attrs.s7.no_shortcut {
            None
        } else {
            s7_shortcut_name(&class_name, &method_name)
        };

        // Documentation - skip if class has @noRd.
        // Use class-qualified @name to avoid duplicate \alias{generic} warnings
        // when multiple S7 classes share the same generic (e.g., get_value on both
        // S7TraitCounter and CounterTraitS7). The @export is replaced with
        // a namespace directive for the package-owned generic.
        if !class_has_no_rd {
            let qualified_name = format!("{}-{}", class_name, generic_name);
            let method_doc =
                MethodDocBuilder::new(&class_name, &generic_name, type_ident, &ctx.method.doc_tags)
                    .with_source_method(&ctx.method.ident)
                    .with_suppress_params()
                    .with_r_name(qualified_name);
            let mut doc_lines = method_doc.build();
            if shortcut_name.is_none() {
                crate::r_class_formatter::push_method_param_details(
                    &mut doc_lines,
                    &generic_name,
                    &method_formals,
                    &ctx.method.doc_tags,
                );
            }
            doc_lines.push(format!("#' @aliases {}${}", class_name, generic_name));
            // Operator registrations share the class page and have no usage of their own.
            if matches!(target, S7GenericTarget::BaseOperator(_)) {
                doc_lines.push("#' @usage NULL".to_string());
            }
            lines.extend(doc_lines);
        }

        // A replacement assignment binds the generic in this namespace. R then
        // registers its S3 methods here even when the generic belongs to base.
        let registration_generic = match &target {
            S7GenericTarget::BaseOperator(_) => generic_symbol,
            S7GenericTarget::External { package, name } => format!(
                "S7::new_external_generic(\"{package}\", \"{name}\", {})",
                r_chr_vector(&dispatch_args)
            ),
            S7GenericTarget::Local(_) => {
                // Only a package-owned generic belongs in its exports. The guard
                // below decides ownership when R sources the package.
                if should_export {
                    let name = crate::naming::r_string_escape(&generic_name);
                    let directive =
                        format!("export({})", crate::naming::r_namespace_name(&generic_name));
                    lines.push(format!(
                        "#' @evalNamespace if (base::exists(\"{name}\", inherits = FALSE)) \"{}\" else base::character()",
                        crate::naming::r_string_escape(&directive)
                    ));
                }
                emit_s7_local_generic(&mut lines, &generic_name, &dispatch_args, include_dots);
                generic_symbol
            }
        };

        let strategy = crate::ReturnStrategy::for_method(ctx.method);
        let body_lines = ctx
            .return_builder(call)
            .with_strategy(strategy)
            .with_invisible(ctx.method.is_invisible())
            .with_class_name(class_name.clone())
            .with_return_class_from_method(ctx.method, &type_ident.to_string())
            .with_chain_var(receiver.to_string())
            .build_s7_body();

        let what = format!("{}.{}", generic_name, class_name);
        lines.push(format!(
            "S7::`method<-`({registration_generic}, {signature}, value = function({method_formals}) {{"
        ));
        ctx.emit_method_prelude(&mut lines, "  ", &what, &method_formals);
        lines.extend(body_lines);
        lines.push("})".to_string());
        lines.push(String::new());

        // Per-class fast-path dispatch shortcut (#949).
        //
        // Alongside the S7 generic, emit a plain non-generic function
        // `<ClassName>_<method_name>(self, ...)` whose body is identical to the
        // generic's method but calls `.Call` directly — bypassing
        // `S7::S7_dispatch()` (class-walk + method-table lookup). On hot loops
        // this is several times faster than the generic. The receiver is named
        // `.mx_self` here and is wired through `.mx_self@.ptr`.
        if let Some(shortcut_name) = shortcut_name {
            let shortcut_call = ctx.instance_call(".mx_self@.ptr");
            let shortcut_formals =
                ctx.instance_formals_with_receiver(".mx_self", !method_attrs.s7.no_dots);

            // Document the shortcut as a standalone function merged onto the
            // class @rdname page (same shape as static methods). Prepend a
            // fast-path advisory describing the dispatch bypass and the
            // subclass-override footgun, then reuse MethodDocBuilder for the
            // @name / @rdname / @source / @param scaffolding so roxygen2 emits a
            // complete \usage + \arguments block (no "undocumented argument"
            // warning). `@param .mx_self` is documented explicitly because
            // MethodDocBuilder skips the receiver.
            if !class_has_no_rd {
                lines.extend(shortcut_advisory_lines(&method_name, &class_name));
                lines.push(super::member_default(format!(
                    "#' @param .mx_self A `{}` object.",
                    class_name
                )));
                // `...` appears in the shortcut signature for parity with the S7
                // generic but MethodDocBuilder doesn't document it, so emit it
                // here to avoid an "Undocumented arguments" R CMD check warning.
                if !method_attrs.s7.no_dots {
                    lines.push(super::member_default(
                        "#' @param ... Additional arguments; ignored by the fast-path shortcut.",
                    ));
                }
                // Pass the method's parameter and page tags: its prose
                // (@title/description) is already rendered on the shared @rdname
                // page by the generic block above, and re-emitting it here would
                // duplicate it. Not its `@noRd`: the shortcut is exported with the
                // class (below), and an exported function without a page is an
                // undocumented code object. The generic block suppresses `@param`
                // (an S7 method assignment has no \usage), so the shortcut's \usage is
                // the only place those formals are documented; without them each
                // one fell back to `(undocumented)`. Mirrors the trait shortcut,
                // which forwards `param_tags`.
                let mx_doc = ctx.choice_param_docs();
                let param_tags: Vec<String> = ctx
                    .method
                    .doc_tags
                    .iter()
                    .filter(|tag| {
                        matches!(
                            crate::roxygen::roxygen_tag_name(tag),
                            Some("param" | "rdname" | "order" | "inheritParams" | "inherit")
                        )
                    })
                    .cloned()
                    .collect();
                let method_doc =
                    MethodDocBuilder::new(&class_name, &method_name, type_ident, &param_tags)
                        .with_source_method(&ctx.method.ident)
                        .with_r_params(&shortcut_formals)
                        .with_choice_param_docs(&mx_doc)
                        .with_r_name(shortcut_name.clone());
                lines.extend(method_doc.build());
            }
            // Export the shortcut when the class is exported, so users can reach it.
            if should_export {
                lines.push(format!("#' @export {}", shortcut_name));
            }

            let strategy = crate::ReturnStrategy::for_method(ctx.method);
            let shortcut_body = ctx
                .return_builder(shortcut_call)
                .with_strategy(strategy)
                .with_invisible(ctx.method.is_invisible())
                .with_class_name(class_name.clone())
                .with_return_class_from_method(ctx.method, &type_ident.to_string())
                .with_chain_var(".mx_self".to_string())
                .build_s7_body();

            let what = format!("{}.{}", generic_name, class_name);
            lines.push(format!(
                "{shortcut_name} <- function({shortcut_formals}) {{"
            ));
            ctx.emit_method_prelude(&mut lines, "  ", &what, &shortcut_formals);
            lines.extend(shortcut_body);
            lines.push("}".to_string());
            lines.push(String::new());
        }
    }

    // Static methods as regular functions
    for ctx in parsed_impl.static_method_contexts() {
        lines.push(ctx.source_comment(type_ident));
        let method_name = ctx.method.r_method_name();
        let fn_name = format!("{}_{}", class_name, method_name);

        // Skip documentation if class has @noRd
        if !class_has_no_rd {
            let mx_doc = ctx.choice_param_docs();
            let doc_tags = parsed_impl.static_doc_tags(
                ctx.method,
                &format!("{fn_name}()"),
                &format!("{class_name}()"),
                true,
            );
            let method_doc =
                MethodDocBuilder::new(&class_name, &method_name, type_ident, &doc_tags)
                    .with_source_method(&ctx.method.ident)
                    .with_r_params(&ctx.params)
                    .with_choice_param_docs(&mx_doc)
                    .with_r_name(fn_name.clone());
            lines.extend(method_doc.build());
        }
        // Export static methods so users can call them (if class should be exported)
        if should_export {
            lines.push("#' @export".to_string());
        }

        // A static method's R name is its only access path, so an operator
        // `r_name` is kept and backtick-quoted rather than dropped (#1475).
        lines.push(format!(
            "{} <- function({}) {{",
            crate::naming::r_def_name(&fn_name),
            ctx.params
        ));

        ctx.emit_method_prelude(&mut lines, "  ", &fn_name, &ctx.params);

        let strategy = crate::ReturnStrategy::for_method(ctx.method);
        let return_expr = ctx
            .return_builder(ctx.static_call())
            .with_strategy(strategy)
            .with_invisible(ctx.method.is_invisible())
            .with_class_name(class_name.clone())
            .with_return_class_from_method(ctx.method, &type_ident.to_string())
            .build_s7_inline();
        lines.push(format!("  {}", return_expr));

        lines.push("}".to_string());
        lines.push(String::new());
    }

    // Phase 4: S7 convert() methods from Rust From/TryFrom patterns
    // Convert methods enable type coercion between S7 classes using S7::convert()
    //
    // Two patterns:
    // 1. convert_from = "OtherType" on static method: converts FROM OtherType TO this class
    //    Rust: fn from_other(other: OtherType) -> Self
    //    R: S7::method(S7::convert, list(OtherType, ThisClass)) <- function(from, to) ...
    //
    // 2. convert_to = "OtherType" on instance method: converts FROM this class TO OtherType
    //    Rust: fn to_other(&self) -> OtherType
    //    R: S7::method(S7::convert, list(ThisClass, OtherType)) <- function(from, to) ...
    //
    // R evaluates both classes when it registers the method, so the
    // registration goes to `conversions`, which the wrapper writer puts after
    // every class (#3023). The documentation stays with the class.

    for method in &parsed_impl.methods {
        if !method.should_include() {
            continue;
        }
        let attrs = &method.method_attrs;

        // Handle convert_from (static method pattern)
        // S7 convert signature is function(from, to) - one parameter for the source object
        if let Some(ref from_type) = attrs.s7.convert_from {
            w.member_names.push(format!(
                "the S7 `convert()` method from `{from_type}` to `{class_name}`"
            ));
            let ctx = MethodContext::new(method, type_ident)
                .with_impl_preconditions(parsed_impl.preconditions);

            // Documentation for convert method (skip if class has @noRd)
            if !class_has_no_rd {
                lines.push(format!("#' @name convert-{}-to-{}", from_type, class_name));
                // Convert methods emit scaffolding only (no method prose), but a
                // method-level `@rdname` still decides which page they land on;
                // a split page needs its own `@title` (see `MethodDocBuilder`).
                super::push_member_rdname(&mut lines, &method.doc_tags, &class_name);
                if crate::roxygen::rdname_value(&method.doc_tags).is_some()
                    && !crate::roxygen::has_roxygen_tag(&method.doc_tags, "title")
                {
                    lines.push(format!("#' @title convert-{}-to-{}", from_type, class_name));
                }
                crate::roxygen::push_order_after_topic_blocks(
                    &mut lines,
                    &method.doc_tags,
                    &class_name,
                );
                lines.extend(crate::roxygen::method_source_tag(type_ident, &method.ident));
                // The generic belongs to S7. Giving every class page its
                // `convert` alias duplicates that alias across the package.
                // Describe the registration here; ordinary Rust shortcuts
                // retain their own usage and argument documentation.
                lines.push("#' @usage NULL".to_string());
                lines.push(format!(
                    "#' @section Conversion from `{}`:",
                    class_ref_or_verbatim(from_type)
                ));
                lines.push(format!(
                    "#' `S7::convert(from, {})` converts a source object to this class.",
                    class_name
                ));
                lines.push("#' See [S7::convert()] for the generic's arguments.".to_string());
                lines.push("NULL".to_string());
                lines.push(String::new());
            }

            // Generate: S7::method(S7::convert, list(FromType, ThisClass)) <- function(from, to, ...) ...
            // The convert_from method takes the source object as its sole parameter
            // We pass from@.ptr to extract the ExternalPtr from the S7 object
            let call_with_from = ctx.dot_call_builder().with_self("from@.ptr").build();

            let strategy = crate::ReturnStrategy::for_method(method);
            let return_expr = ctx
                .return_builder(call_with_from)
                .with_strategy(strategy)
                .with_invisible(method.is_invisible())
                .with_class_name(class_name.clone())
                .with_return_class_from_method(method, &type_ident.to_string())
                .build_s7_inline();

            // from_type is a cross-reference → placeholder so the resolver can look it up.
            // Method signature includes `...` to match the S7 `convert` generic
            // (function(from, to, ...)) and silence R CMD check codoc warnings.
            let from_type_ref = class_ref_or_verbatim(from_type);
            w.conversions.push(format!(
                "S7::`method<-`(S7::convert, list({}, {}), value = function(from, to, ...) {})",
                from_type_ref, class_name, return_expr
            ));
        }

        // Handle convert_to (instance method pattern)
        // S7 convert signature is function(from, to) - self becomes from
        if let Some(ref to_type) = attrs.s7.convert_to {
            w.member_names.push(format!(
                "the S7 `convert()` method from `{class_name}` to `{to_type}`"
            ));
            let ctx = MethodContext::new(method, type_ident)
                .with_impl_preconditions(parsed_impl.preconditions);

            // Documentation for convert method (skip if class has @noRd)
            if !class_has_no_rd {
                lines.push(format!("#' @name convert-{}-to-{}", class_name, to_type));
                super::push_member_rdname(&mut lines, &method.doc_tags, &class_name);
                if crate::roxygen::rdname_value(&method.doc_tags).is_some()
                    && !crate::roxygen::has_roxygen_tag(&method.doc_tags, "title")
                {
                    lines.push(format!("#' @title convert-{}-to-{}", class_name, to_type));
                }
                crate::roxygen::push_order_after_topic_blocks(
                    &mut lines,
                    &method.doc_tags,
                    &class_name,
                );
                lines.extend(crate::roxygen::method_source_tag(type_ident, &method.ident));
                lines.push("#' @usage NULL".to_string());
                lines.push(format!(
                    "#' @section Conversion to `{}`:",
                    class_ref_or_verbatim(to_type)
                ));
                lines.push(format!(
                    "#' `S7::convert(from, {})` converts an object of this class to the target class.",
                    class_ref_or_verbatim(to_type)
                ));
                lines.push("#' See [S7::convert()] for the generic's arguments.".to_string());
                lines.push("NULL".to_string());
                lines.push(String::new());
            }

            // Generate: S7::method(convert, list(ThisClass, ToType)) <- function(from, to, ...) ...
            // The convert_to method is an instance method where self is mapped to from@.ptr
            let call = ctx.dot_call_builder().with_self("from@.ptr").build();

            // to_type is a cross-reference → placeholder for resolver.
            // We also pass the placeholder to MethodReturnBuilder so the
            // emitted `ToType(.ptr = <result>)` uses the resolved name.
            let to_type_ref = class_ref_or_verbatim(to_type);

            // Force ReturnSelf strategy for convert methods since they return S7 class types
            // that need to be wrapped: ToType(.ptr = <result>)
            let return_expr = ctx
                .return_builder(call)
                .with_strategy(crate::ReturnStrategy::ReturnSelf)
                .with_class_name(to_type_ref.clone())
                .with_invisible(method.is_invisible())
                .with_return_class_from_method(method, &type_ident.to_string())
                .build_s7_inline();

            // Method signature includes `...` to match the S7 `convert` generic
            // (function(from, to, ...)) and silence R CMD check codoc warnings.
            w.conversions.push(format!(
                "S7::`method<-`(S7::convert, list({}, {}), value = function(from, to, ...) {})",
                class_name, to_type_ref, return_expr
            ));
        }
    }

    w.members = lines;
    w
}

/// The S7 class as one string: [`generate_s7_class`], rendered.
#[cfg(test)]
pub fn generate_s7_r_wrapper(parsed_impl: &ParsedImpl) -> String {
    generate_s7_class(parsed_impl).render()
}
