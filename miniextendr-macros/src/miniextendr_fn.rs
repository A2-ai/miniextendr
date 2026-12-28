//! Function signature parsing for `#[miniextendr]`.
//!
//! This module handles parsing and normalizing Rust function signatures for the
//! `#[miniextendr]` attribute macro. It provides:
//!
//! - [`MiniextendrFunctionParsed`]: Parsed function with normalization and codegen helpers
//! - [`MiniextendrFnAttrs`]: Parsed `#[miniextendr(...)]` attribute options
//! - [`CoercionMapping`]: Type coercion analysis for automatic R→Rust conversion

use crate::r_wrapper_const_ident_for;

use crate::conversion_policy::Conversion;

// region: Coercion analysis

/// Conversion selected by `coerce`, shared by Rust conversion and R checks.
pub(crate) enum CoercionMapping {
    /// Non-native numeric inputs already use checked, multi-source `TryFromSexp`.
    Numeric,
    Native {
        element: &'static str,
        shape: CoercionShape,
        optional: bool,
    },
}

/// The two vector shapes differ both in validation timing and source aliasing.
#[derive(Clone, Copy)]
pub(crate) enum CoercionShape {
    Scalar,
    Vec,
    RVector,
}

impl CoercionMapping {
    /// `Missing` wraps the entire argument. `Option` wraps a scalar or one
    /// element, never the vector itself. `Nullable` is scalar-only (#2294).
    pub(crate) fn from_type(ty: &syn::Type) -> Option<Self> {
        let ty = get_missing_inner_type(ty).unwrap_or(ty);
        let (ty, mut optional) = match crate::type_inspect::optional_inner_type(ty) {
            Some(inner) => (inner, true),
            None => (ty, false),
        };
        let syn::Type::Path(path) = ty else {
            return None;
        };
        let mut seg = path.path.segments.last()?;
        let shape = if !optional && seg.ident == "Vec" {
            CoercionShape::Vec
        } else if !optional && seg.ident == "RVector" {
            CoercionShape::RVector
        } else {
            CoercionShape::Scalar
        };
        if !matches!(shape, CoercionShape::Scalar) {
            seg = type_argument_segment(seg)?;
            if seg.ident == "Option" {
                optional = true;
                seg = type_argument_segment(seg)?;
            }
        }
        let element = match seg.ident.to_string().as_str() {
            "f64" => "f64",
            "i32" => "i32",
            "bool" => "bool",
            "i8" | "i16" | "u16" | "u32" | "i64" | "u64" | "isize" | "usize" | "f32"
                if !matches!(shape, CoercionShape::RVector) =>
            {
                return Some(Self::Numeric);
            }
            _ => return None,
        };
        Some(Self::Native {
            element,
            shape,
            optional,
        })
    }

    /// Name the canonical converter even with qualified paths or `Nullable<T>`.
    pub(crate) fn coerced_type(&self) -> Option<proc_macro2::TokenStream> {
        let Self::Native {
            element,
            shape,
            optional,
        } = self
        else {
            return None;
        };
        let element = quote::format_ident!("{element}");
        let mut ty = quote::quote!(::core::primitive::#element);
        if *optional {
            ty = quote::quote!(::core::option::Option<#ty>);
        }
        Some(match shape {
            CoercionShape::Scalar => ty,
            CoercionShape::Vec => quote::quote!(::std::vec::Vec<#ty>),
            CoercionShape::RVector => quote::quote!(::miniextendr_api::RVector<#ty>),
        })
    }
}

/// The last path segment of a segment's first type argument: `i32` for
/// `Vec<i32>` or `Option<::core::primitive::i32>`.
fn type_argument_segment(seg: &syn::PathSegment) -> Option<&syn::PathSegment> {
    let syn::PathArguments::AngleBracketed(args) = &seg.arguments else {
        return None;
    };
    let syn::GenericArgument::Type(syn::Type::Path(inner)) = args.args.first()? else {
        return None;
    };
    inner.path.segments.last()
}

/// The error for a per-parameter `coerce` on a type it has no conversion for
/// (#2274), spanned on the parameter. A function-wide or feature-default
/// `coerce` skips such a parameter; one that names the parameter would
/// otherwise do nothing.
pub(crate) fn unmapped_coerce_error(pat_type: &syn::PatType, param_name: &str) -> syn::Error {
    let slice_hint = match pat_type.ty.as_ref() {
        syn::Type::Reference(r) if matches!(r.elem.as_ref(), syn::Type::Slice(_)) => {
            " A borrowed slice reads R's storage as it is and cannot hold a converted \
             copy; take `Vec<T>`."
        }
        syn::Type::Reference(_) if !is_dots_type(&pat_type.ty) => {
            " This reference already converts through its own `TryFromSexp`."
        }
        _ => "",
    };
    syn::Error::new_spanned(
        pat_type,
        format!(
            "`coerce` on parameter `{param_name}` has no conversion for `{}`: it widens \
             `i32`, `f64`, `bool` and the other numeric scalars (`i8`, `i16`, `u16`, `u32`, \
             `i64`, `u64`, `isize`, `usize`, `f32`), as `T`, `Vec<T>`, `Option<T>` (or \
             `Nullable<T>`) or `Vec<Option<T>>`. `RVector<T>` and `RVector<Option<T>>` support \
             `i32`, `f64` and `bool`. Each form also works under `Missing<..>`. On a custom \
             reference it uses the type's own `TryFromSexp`. Remove \
             `coerce` from this parameter.{slice_hint}",
            crate::type_inspect::type_display(&pat_type.ty)
        ),
    )
}

// endregion

// region: Type inspection helpers

/// Raw entry points have no Rust wrapper in which to drive a future.
pub(crate) fn check_async_export(sig: &syn::Signature) -> syn::Result<()> {
    if let Some(token) = sig.asyncness {
        if sig.abi.is_some() {
            return Err(syn::Error::new_spanned(
                token,
                "an extern entry point cannot be async",
            ));
        }
        if !cfg!(feature = "tokio") {
            return Err(syn::Error::new_spanned(
                token,
                "async exports require the `tokio` feature on `miniextendr-api`",
            ));
        }
    }
    Ok(())
}

/// Resolve the future before applying any return markers or receiver write-back.
pub(crate) fn resolve_call(
    sig: &syn::Signature,
    call: proc_macro2::TokenStream,
) -> proc_macro2::TokenStream {
    if sig.asyncness.is_some() {
        quote::quote! { ::miniextendr_api::tokio_bridge::block_on(#call) }
    } else {
        call
    }
}

/// Rejects an `unsafe fn` that would get a generated wrapper (#2124): its R
/// callers cannot uphold Rust safety preconditions. `rust_only` says how this
/// kind of item stays out of R instead. Raw `extern "C-unwind"` registration
/// has its own explicit contract and is not checked here.
pub(crate) fn require_safe_wrapper(sig: &syn::Signature, rust_only: &str) -> syn::Result<()> {
    if let Some(unsafety) = sig.unsafety {
        return Err(syn::Error::new_spanned(
            unsafety,
            format!(
                "an `unsafe fn` cannot get a generated R wrapper: its R callers cannot uphold \
                 its safety preconditions. Expose a safe fn that checks them and calls this one \
                 in an `unsafe` block, or {rust_only} to keep it Rust-only"
            ),
        ));
    }
    Ok(())
}

/// Check if a type path ends with the given identifier (e.g., "Dots", "Missing").
///
/// Handles fully-qualified paths like `miniextendr_api::dots::Dots` as well as
/// bare `Dots`.
fn type_ends_with(ty: &syn::Type, name: &str) -> bool {
    match ty {
        syn::Type::Path(tp) => tp
            .path
            .segments
            .last()
            .map(|s| s.ident == name)
            .unwrap_or(false),
        syn::Type::Reference(r) => type_ends_with(&r.elem, name),
        _ => false,
    }
}

/// Which `...` parameter type a parameter takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DotsKind {
    /// `&Dots`: the wrapper passes `list(...)`, every element forced.
    Forced,
    /// `LazyDots`: the wrapper passes its own frame, `environment()`, and
    /// nothing is forced (#1892).
    Lazy,
}

impl DotsKind {
    /// The parameter type as written, for diagnostics.
    pub(crate) fn type_name(self) -> &'static str {
        match self {
            Self::Forced => "&Dots",
            Self::Lazy => "LazyDots",
        }
    }

    /// The `.Call()` argument the R wrapper passes for the dots.
    pub(crate) fn r_call_arg(self) -> &'static str {
        match self {
            Self::Forced => "list(...)",
            Self::Lazy => "environment()",
        }
    }
}

/// The `...` parameter type `ty` is, if any: `Dots` / `&Dots`
/// ([`DotsKind::Forced`]), or `LazyDots` taken by value ([`DotsKind::Lazy`],
/// [`crate::type_inspect::is_lazy_dots_marker`]). `&LazyDots` and other
/// shapes are none; the callers refuse them by name.
pub(crate) fn dots_kind(ty: &syn::Type) -> Option<DotsKind> {
    if crate::type_inspect::is_lazy_dots_marker(ty) {
        Some(DotsKind::Lazy)
    } else if type_ends_with(ty, "Dots") {
        Some(DotsKind::Forced)
    } else {
        None
    }
}

/// Check if a type is a `...` parameter type: `Dots` / `&Dots` or `LazyDots`
/// (see [`dots_kind`]).
pub(crate) fn is_dots_type(ty: &syn::Type) -> bool {
    dots_kind(ty).is_some()
}

/// Replace Rust variadic syntax (`name: ...` / `_: ...`) with a trailing
/// `&miniextendr_api::dots::Dots` parameter, so downstream codegen never
/// emits a non-extern variadic Rust fn. Named dots keep the user's
/// identifier; `_: ...` binds `__miniextendr_dots`.
///
/// A bare `...` binds `__miniextendr_dots` too, but rustc rejects it before
/// the macro runs (the deny-by-default `varargs_without_pattern` lint,
/// rust-lang/rust#145544) unless the crate allows that lint, and its fix is
/// `_: ...` (#1743).
///
/// syn parses the variadic only in last position, so a formal after the dots
/// is spelled with an explicit `rest: &Dots` parameter instead. A signature
/// with both is an error: a function takes at most one `...`.
pub(crate) fn rewrite_variadic_dots(sig: &mut syn::Signature) -> syn::Result<()> {
    use syn::spanned::Spanned;

    let Some(variadic) = sig.variadic.take() else {
        return Ok(());
    };
    if let Some(syn::FnArg::Typed(existing)) = dots_index(&sig.inputs).map(|idx| &sig.inputs[idx]) {
        let kind = dots_kind(existing.ty.as_ref()).map_or("&Dots", DotsKind::type_name);
        let existing = match existing.pat.as_ref() {
            syn::Pat::Ident(pat_ident) => format!("`{}: {kind}`", pat_ident.ident),
            _ => format!("a `{kind}` parameter"),
        };
        return Err(syn::Error::new(
            variadic.span(),
            format!("this function already takes `...` as {existing}; remove one of them"),
        ));
    }
    let ident = match variadic.pat.map(|(pat, _)| *pat) {
        Some(syn::Pat::Ident(pat_ident)) => pat_ident.ident,
        // `_: ...` (rustc's fix for a bare `...`) and a bare `...`.
        Some(syn::Pat::Wild(_)) | None => {
            // Cannot use `_` as a variable name, so unnamed dots need a
            // synthetic binding. No parameter can have this name
            // (`naming::check_parameter_name`).
            syn::Ident::new("__miniextendr_dots", proc_macro2::Span::call_site())
        }
        Some(pat) => {
            return Err(syn::Error::new(
                pat.span(),
                "variadic pattern must be a simple identifier (`args: ...`) or `_` (`_: ...`)",
            ));
        }
    };
    sig.inputs
        .push(syn::parse_quote!(#ident: &::miniextendr_api::dots::Dots));
    Ok(())
}

/// Position of the first `...` parameter (`&Dots` or `LazyDots`) in `inputs`
/// (receiver included, as
/// [`RArgumentBuilder`](crate::r_wrapper_builder::RArgumentBuilder) counts
/// them), without validation: for code that runs after [`find_dots_param`]
/// has accepted the signature.
pub(crate) fn dots_index(
    inputs: &syn::punctuated::Punctuated<syn::FnArg, syn::token::Comma>,
) -> Option<usize> {
    inputs
        .iter()
        .position(|arg| matches!(arg, syn::FnArg::Typed(pt) if is_dots_type(pt.ty.as_ref())))
}

/// Find the dots parameter of a signature by type, at any position, and
/// return its Rust binding.
///
/// The parameter of type `&Dots` or `LazyDots` is R's `...` at its own
/// position: the R formals and the `.Call()` arguments follow the Rust
/// signature order, with `...` where it sits (`list(...)` or `environment()`
/// in the call, [`DotsKind::r_call_arg`]), and every formal after it is
/// matched by exact name only, as R does for any formal after `...`.
///
/// A function takes at most one `...`, so a second `&Dots` / `LazyDots`
/// parameter is an error spanned on it. The parameter needs a plain name: the
/// body reads the dots through it.
pub(crate) fn find_dots_param(
    inputs: &syn::punctuated::Punctuated<syn::FnArg, syn::token::Comma>,
) -> syn::Result<Option<syn::Ident>> {
    use syn::spanned::Spanned;

    let mut found: Option<(syn::Ident, DotsKind)> = None;
    for arg in inputs {
        let syn::FnArg::Typed(pat_type) = arg else {
            continue;
        };
        let Some(kind) = dots_kind(pat_type.ty.as_ref()) else {
            continue;
        };
        let syn::Pat::Ident(pat_ident) = pat_type.pat.as_ref() else {
            return Err(syn::Error::new(
                pat_type.pat.span(),
                format!(
                    "the `...` parameter needs a plain name, for example `rest: {}`",
                    kind.type_name()
                ),
            ));
        };
        let ident = &pat_ident.ident;
        if let Some((first, first_kind)) = &found {
            let msg = if (*first_kind, kind) == (DotsKind::Forced, DotsKind::Forced) {
                format!(
                    "a function takes at most one `...`: `{first}` and `{ident}` both have type \
                     `&Dots`; keep one"
                )
            } else {
                format!(
                    "a function takes at most one `...`: `{first}` (`{}`) and `{ident}` (`{}`) \
                     are both R's `...`; keep one",
                    first_kind.type_name(),
                    kind.type_name()
                )
            };
            return Err(syn::Error::new(ident.span(), msg));
        }
        found = Some((ident.clone(), kind));
    }
    Ok(found.map(|(ident, _)| ident))
}

/// Check if a type is `Missing<T>`.
pub(crate) fn is_missing_type(ty: &syn::Type) -> bool {
    type_ends_with(ty, "Missing")
}

/// Check if a type is a vector-like type that `several_ok` can populate.
///
/// Accepts `Vec<T>`, `Box<[T]>`, `&[T]` / `&mut [T]`, and `[T; N]`. Rejects
/// scalar types (like `Mode`, `String`, `&str`) so `several_ok` — which
/// produces a multi-element R character vector via
/// `match.arg(..., several.ok = TRUE)` — fails at compile time instead of
/// deserialization time.
pub(crate) fn is_vector_like_type(ty: &syn::Type) -> bool {
    match ty {
        syn::Type::Path(tp) => {
            let Some(seg) = tp.path.segments.last() else {
                return false;
            };
            if seg.ident == "Vec" {
                return true;
            }
            if seg.ident == "Box" {
                let syn::PathArguments::AngleBracketed(args) = &seg.arguments else {
                    return false;
                };
                return matches!(
                    args.args.first(),
                    Some(syn::GenericArgument::Type(syn::Type::Slice(_)))
                );
            }
            false
        }
        syn::Type::Reference(r) => matches!(&*r.elem, syn::Type::Slice(_)),
        syn::Type::Slice(_) => true,
        syn::Type::Array(_) => true,
        _ => false,
    }
}

/// Extract the inner type `T` from `Missing<T>`, if the type is `Missing<T>`.
///
/// Returns `None` if the type is not `Missing<T>` or has no generic argument.
pub(crate) fn get_missing_inner_type(ty: &syn::Type) -> Option<&syn::Type> {
    let syn::Type::Path(tp) = ty else {
        return None;
    };
    let seg = tp.path.segments.last()?;
    if seg.ident != "Missing" {
        return None;
    }
    let syn::PathArguments::AngleBracketed(args) = &seg.arguments else {
        return None;
    };
    if let Some(syn::GenericArgument::Type(inner)) = args.args.first() {
        Some(inner)
    } else {
        None
    }
}

/// Validate a parameter's type for `Missing` and `Dots` conflicts.
///
/// Returns `Err` if:
/// - `Missing<Missing<T>>` (nested Missing)
/// - `Missing<Dots>` or `Missing<&Dots>`
pub(crate) fn validate_param_type(ty: &syn::Type, span: proc_macro2::Span) -> syn::Result<()> {
    if crate::return_wrap::contains_marker(ty) {
        return Err(syn::Error::new_spanned(
            ty,
            "class return markers are return-position only",
        ));
    }
    if let Some(err) = crate::type_inspect::visibility_marker_argument(ty) {
        return Err(err);
    }
    if let Some(inner) = get_missing_inner_type(ty) {
        if is_missing_type(inner) {
            return Err(syn::Error::new(
                span,
                "Missing<T> cannot be nested; use Missing<T> with the inner type directly",
            ));
        }
        if crate::type_inspect::is_lazy_dots_marker(inner) {
            return Err(syn::Error::new(
                span,
                "`Missing<LazyDots>` is not a parameter type: the dots are always present \
                 (`len()` is 0 when the call passes none); take `LazyDots`",
            ));
        }
        if is_dots_type(inner) {
            return Err(syn::Error::new(
                span,
                "Missing<T> cannot wrap Dots; variadic parameters (...) are always present when called",
            ));
        }
    }
    Ok(())
}

/// Validate per-parameter attribute conflicts.
///
/// Returns `Err` if:
/// - `coerce` + `match_arg` on the same parameter
/// - `coerce` + `choices(...)` on the same parameter
/// - `choices(...)` + explicit `default` on the same parameter
/// - `match_arg` + `choices(...)` on the same parameter (two sources for one
///   choice list; the `match_arg` placeholder would shadow the literal list
///   and, with no `MatchArg` entry to resolve it, dangle in the R formals)
/// - `no_default` on a parameter that is neither `match_arg` nor `choices`,
///   or together with `default` (#1828)
/// - `default` or `r_name` on a `&Dots` parameter
///
/// The type-dependent checks of a choice parameter live in
/// [`classify_choice_param`], shared with the method paths.
fn validate_per_param_attr_conflicts(
    attr: &ParamAttrs,
    param_name: &str,
    is_dots: bool,
    ty: &syn::Type,
    span: proc_macro2::Span,
) -> syn::Result<()> {
    attr.conversion.validate_strict(ty, attr.is_choice())?;
    if attr.no_default
        && let Some(msg) =
            no_default_conflict(param_name, attr.is_choice(), attr.default.is_some(), false)
    {
        return Err(syn::Error::new(span, msg));
    }
    if attr.conversion.explicit_coerce() && attr.match_arg {
        return Err(syn::Error::new(
            span,
            format!(
                "cannot combine coerce and match_arg on parameter `{}`; \
                 coerce converts the R type while match_arg validates string values",
                param_name
            ),
        ));
    }
    if attr.conversion.explicit_coerce() && attr.choices.is_some() {
        return Err(syn::Error::new(
            span,
            format!(
                "cannot combine coerce and choices on parameter `{}`; \
                 coerce converts the R type while choices validates string values",
                param_name
            ),
        ));
    }
    if attr.choices.is_some() && attr.default.is_some() {
        return Err(syn::Error::new(
            span,
            format!(
                "cannot combine choices() and default on parameter `{}`; \
                 choices auto-generates its default from the first choice value",
                param_name
            ),
        ));
    }
    if attr.match_arg && attr.choices.is_some() {
        return Err(syn::Error::new(
            span,
            format!(
                "cannot combine match_arg and choices() on parameter `{}`; \
                 match_arg takes the choice list from the parameter type's `MatchArg` impl, \
                 choices() supplies a literal list for a string parameter; use one of them",
                param_name
            ),
        ));
    }
    if attr.several_ok && !attr.is_choice() {
        return Err(syn::Error::new(
            span,
            format!(
                "several_ok requires choices() or match_arg on parameter `{}`; \
                 several_ok enables multi-value match.arg which needs a choice list",
                param_name
            ),
        ));
    }
    if is_dots && (!attr.checks.is_empty() || attr.limits.is_set()) {
        return Err(syn::Error::new(
            span,
            format!(
                "`inherits` / `not_inherits` / `no_na` / `range` / `finite` cannot apply to the variadic (...) \
                 parameter `{}`; use `dots = typed_list!(...)` to check the entries",
                param_name
            ),
        ));
    }
    for check in [ClassCheck::Inherits, ClassCheck::NotInherits] {
        if let Some(classes) = check.classes(&attr.checks)
            && (classes.is_empty() || classes.iter().any(String::is_empty))
        {
            let key = check.keyword();
            return Err(syn::Error::new(
                span,
                format!(
                    "`{key}` on parameter `{param_name}` needs one or more non-empty class \
                     names, e.g. `{key} = \"pkg_obj\"` or `{key}(\"pkg_a\", \"pkg_b\")`"
                ),
            ));
        }
    }
    if let Some(msg) = attr.checks.class_conflict(param_name) {
        return Err(syn::Error::new(span, msg));
    }
    if is_dots && attr.default.is_some() {
        return Err(syn::Error::new(
            span,
            format!(
                "variadic (...) parameter `{}` cannot have a default value",
                param_name
            ),
        ));
    }
    if is_dots && let Some(formal) = &attr.formal {
        return Err(dots_formal_error(formal, param_name));
    }
    Ok(())
}

/// The error of a `no_default` that cannot apply (#1828), or `None`: on a
/// parameter that is neither `match_arg` nor `choices` (only a choice
/// parameter gets a generated default to drop), or together with a default.
/// `method_list` picks the spellings named: the method-level
/// `no_default(p)` / `defaults(p = ...)`, else the parameter's own
/// `no_default` / `default = "..."`.
pub(crate) fn no_default_conflict(
    param: &str,
    is_choice: bool,
    has_default: bool,
    method_list: bool,
) -> Option<String> {
    let (no_default, default) = if method_list {
        (
            format!("`no_default({param})`"),
            format!("`defaults({param} = ...)`"),
        )
    } else {
        (
            "`no_default`".to_string(),
            "`default = \"...\"`".to_string(),
        )
    };
    if !is_choice {
        return Some(format!(
            "{no_default} on parameter `{param}`, which is neither `match_arg` nor `choices`; \
             only a choice parameter gets a generated default to drop, and any other \
             parameter without a default already has a bare formal"
        ));
    }
    if has_default {
        return Some(format!(
            "cannot combine {no_default} and {default} on parameter `{param}`; \
             `no_default` leaves the R formal without a default, so drop one of them"
        ));
    }
    None
}

/// The error of an `r_name` on the dots parameter (#1842), at the literal.
pub(crate) fn dots_formal_error(formal: &syn::LitStr, param_name: &str) -> syn::Error {
    syn::Error::new(
        formal.span(),
        format!(
            "`r_name` on the variadic (...) parameter `{param_name}`: its R formal is always \
             `...`. Declare a named parameter for an argument with a dotted name"
        ),
    )
}

// endregion

// region: Per-parameter attribute parsing

/// The error of an `r_name` for a parameter of a trait method (#1842), declared or
/// implemented. A trait method's R formals are its declaration's parameter
/// names, shared by every implementing type and the trait ABI's metadata;
/// declared formals cover standalone functions and inherent impl methods.
pub(crate) const TRAIT_FORMAL_UNSUPPORTED: &str = "`r_name` cannot rename a trait \
     method's parameter: a trait method's R formals are the trait declaration's parameter names, which \
     every implementing type shares. Declare the dotted name on a standalone function or an \
     inherent impl method instead";

/// The error of an `r_name` whose value is no string literal (#1842).
const FORMAL_NOT_STRING: &str =
    "`r_name` takes the R argument name as a string, e.g. `r_name = \"conf.int\"`";

/// The error of a second `r_name` on one parameter (#1842).
const FORMAL_TWICE: &str = "`r_name` is given twice on this parameter; a parameter has one R \
                            formal, so keep one of them";

/// The error of a parameter option on a trait declaration other than the
/// `coerce` of a reference, the one that changes how the argument crosses the
/// ABI (#2134).
pub(crate) const TRAIT_DECLARATION_OPTION: &str = "only `coerce` on a custom reference (`&T`, \
     `&mut T`, or an `Option` or `Nullable` of either) applies to a trait declaration parameter. \
     Put R wrapper options on the impl method";

const OPTION_TWICE: &str = "a choice parameter can read only one R option";
const OPTION_SYNTAX: &str = "expected `option = \"pkg.name\"` on a choice parameter";

fn set_choice_option(slot: &mut Option<String>, literal: &syn::LitStr) -> syn::Result<()> {
    let name = literal.value();
    if name.is_empty() || name.contains('\0') {
        return Err(syn::Error::new(
            literal.span(),
            "an R option name must be nonempty and contain no NUL",
        ));
    }
    if slot.replace(name).is_some() {
        return Err(syn::Error::new(literal.span(), OPTION_TWICE));
    }
    Ok(())
}

/// Parsed per-parameter `#[miniextendr(...)]` attribute content.
///
/// A single attribute can contain multiple items, e.g.
/// `#[miniextendr(match_arg, default = "Safe")]`; a parameter carrying
/// several attributes gets them merged ([`PerParamMiniextendrAttr::merge`]).
#[derive(Default)]
pub(crate) struct PerParamMiniextendrAttr {
    /// One parameter's strict / coercing conversion overrides.
    pub conversion: Conversion,
    /// Whether `match_arg` was present, generating R `match.arg()` validation for
    /// string parameters against a set of allowed values.
    pub has_match_arg: bool,
    /// Default value from `default = "..."`, if present. The tuple contains the default
    /// value string and the attribute span (for error reporting).
    pub default_value: Option<(String, proc_macro2::Span)>,
    /// Choices for string parameters: `#[miniextendr(choices("a", "b", "c"))]`.
    pub choices: Option<Vec<String>>,
    /// Exact alternatives to the literal choices, never part of the formal.
    pub aliases: Vec<crate::choice_aliases::Alias>,
    /// Whether `several_ok` was present, enabling multi-value `match.arg(several.ok = TRUE)`.
    /// Only valid with `choices(...)` or `match_arg`.
    pub has_several_ok: bool,
    /// Whether `no_default` was present: the choice parameter's R formal has
    /// no default (#1828). Only valid with `choices(...)` or `match_arg`, and
    /// not together with `default`.
    pub has_no_default: bool,
    /// R option supplying an omitted or NULL choice.
    pub option: Option<String>,
    /// `inherits = "cls"` / `inherits("a", "b")`, `not_inherits` (the same
    /// spellings) and `no_na`, each with an optional `message = "..."`: R-side
    /// checks named by the author (see
    /// [`crate::r_preconditions::ExplicitChecks`]).
    pub checks: crate::r_preconditions::ExplicitChecks,
    /// `range = 1..=24` and `finite`, each with an optional `message`.
    pub limits: Limits,
    /// `preconditions` / `no_preconditions` on the parameter (#1566):
    /// `Some(true)` keeps its type-derived R-side checks, `Some(false)` drops
    /// them. The last one written wins.
    pub preconditions: Option<bool>,
    /// `r_name = "conf.int"`: the parameter's R formal (#1842), checked by
    /// [`crate::r_wrapper_builder::check_r_formals`].
    pub formal: Option<syn::LitStr>,
}

impl PerParamMiniextendrAttr {
    /// Merge the options of another attribute on the same parameter: flags
    /// add up, the first `default` / `choices(...)` wins, the last
    /// `preconditions` / `no_preconditions` wins, and the checks merge (one
    /// `message` per check; the error says which). A second `r_name` is an
    /// error.
    pub(crate) fn merge(&mut self, other: PerParamMiniextendrAttr) -> Result<(), String> {
        if let Some(option) = other.option
            && self.option.replace(option).is_some()
        {
            return Err(OPTION_TWICE.to_string());
        }
        if let Some(formal) = other.formal {
            if self.formal.is_some() {
                return Err(FORMAL_TWICE.to_string());
            }
            self.formal = Some(formal);
        }
        if other.preconditions.is_some() {
            self.preconditions = other.preconditions;
        }
        self.conversion.merge(other.conversion)?;
        self.has_match_arg |= other.has_match_arg;
        self.has_several_ok |= other.has_several_ok;
        self.has_no_default |= other.has_no_default;
        if self.default_value.is_none() {
            self.default_value = other.default_value;
        }
        if self.choices.is_none() {
            self.choices = other.choices;
        }
        self.aliases.extend(other.aliases);
        self.limits.merge(other.limits)?;
        self.checks.merge(other.checks)
    }

    /// Whether any option is set. On a trait declaration only a reference's
    /// `coerce` belongs to the ABI; the others control the generated R wrapper
    /// of an implementation.
    fn has_wrapper_options(&self) -> bool {
        self.conversion.is_set()
            || self.has_match_arg
            || self.has_several_ok
            || self.has_no_default
            || self.option.is_some()
            || self.choices.is_some()
            || !self.aliases.is_empty()
            || self.default_value.is_some()
            || !self.checks.is_empty()
            || self.limits.is_set()
            || self.preconditions.is_some()
            || self.formal.is_some()
    }

    fn into_param_attrs(self) -> ParamAttrs {
        ParamAttrs {
            conversion: self.conversion,
            match_arg: self.has_match_arg,
            several_ok: self.has_several_ok,
            no_default: self.has_no_default,
            option: self.option,
            choices: self.choices,
            aliases: self.aliases,
            default: self.default_value.map(|(value, _)| value),
            checks: self.checks,
            limits: self.limits,
            preconditions: self.preconditions,
            formal: self.formal,
            ..Default::default()
        }
    }
}

/// The limits of a number parameter, checked in the C wrapper after the
/// conversion (`miniextendr_api::limits`).
#[derive(Clone, Debug, Default)]
pub(crate) struct Limits {
    /// `range = 1..=24`: any expression that is a range of the parameter's
    /// number type.
    pub range: Option<syn::Expr>,
    /// `range(1..=24, message = "...")`: the condition message of a number
    /// outside the range, verbatim.
    pub range_message: Option<String>,
    /// `finite`: no infinite number and no `NaN`.
    pub finite: bool,
    /// `finite(message = "...")`, for a number that is not finite.
    pub finite_message: Option<String>,
}

const RANGE_SYNTAX: &str = "`range` needs the numbers the parameter takes: `range = 1..=24`, \
     `range = 0.0..` or `range(1..=24, message = \"...\")`";
const RANGE_TWICE: &str = "a parameter has one `range`";

impl Limits {
    fn range(range: syn::Expr) -> Self {
        Self {
            range: Some(range),
            ..Self::default()
        }
    }

    fn finite(message: Option<String>) -> Self {
        Self {
            finite: true,
            finite_message: message,
            ..Self::default()
        }
    }

    /// The inside of `range(1..=24, message = "...")` (parameter level) or
    /// `range(p(1..=24, message = "..."))` (method level).
    fn parse_range_list(input: syn::parse::ParseStream) -> syn::Result<Self> {
        let mut limits = Self::default();
        while !input.is_empty() {
            // `name = ..` is an option; `=` followed by `=` belongs to a range.
            if input.peek(syn::Ident)
                && input.peek2(syn::Token![=])
                && !input.peek2(syn::Token![==])
            {
                let key: syn::Ident = input.parse()?;
                if key != "message" {
                    return Err(syn::Error::new(
                        key.span(),
                        format!(
                            "unknown `range` option `{key}`; expected the range and \
                             `message = \"...\"`"
                        ),
                    ));
                }
                input.parse::<syn::Token![=]>()?;
                set_check_message(&mut limits.range_message, &input.parse()?, "range")?;
            } else {
                let range: syn::Expr = input.parse()?;
                if limits.range.is_some() {
                    return Err(syn::Error::new_spanned(range, RANGE_TWICE));
                }
                limits.range = Some(range);
            }
            if !input.is_empty() {
                input.parse::<syn::Token![,]>()?;
            }
        }
        if limits.range.is_none() {
            return Err(syn::Error::new(input.span(), RANGE_SYNTAX));
        }
        Ok(limits)
    }

    pub(crate) fn is_set(&self) -> bool {
        self.range.is_some() || self.finite
    }

    fn merge(&mut self, other: Limits) -> Result<(), String> {
        self.finite |= other.finite;
        crate::r_preconditions::merge_message(
            &mut self.finite_message,
            other.finite_message,
            "finite",
        )?;
        if let Some(range) = other.range {
            if self.range.replace(range).is_some() {
                return Err(RANGE_TWICE.to_string());
            }
            self.range_message = other.range_message;
        }
        Ok(())
    }
}

/// Method-level `range(p = 1..=24, q(0.0.., message = "..."))` and
/// `finite(p, q(message = "..."))`, shared by the inherent-impl and trait-impl
/// method parsers.
pub(crate) fn parse_method_limits(
    meta: &syn::meta::ParseNestedMeta,
    per_param: &mut std::collections::HashMap<String, ParamAttrs>,
) -> syn::Result<()> {
    let finite = meta.path.is_ident("finite");
    meta.parse_nested_meta(|entry| {
        let name = method_check_param(&entry)?;
        let limits = if finite {
            let mut message = None;
            if entry.input.peek(syn::token::Paren) {
                entry
                    .parse_nested_meta(|opt| parse_message_option(&opt, &mut message, "finite"))?;
            }
            Limits::finite(message)
        } else if entry.input.peek(syn::token::Paren) {
            let content;
            syn::parenthesized!(content in entry.input);
            Limits::parse_range_list(&content)?
        } else {
            Limits::range(entry.value()?.parse()?)
        };
        per_param
            .entry(name)
            .or_default()
            .limits
            .merge(limits)
            .map_err(|msg| entry.error(msg))
    })
}

/// Read all attributes on one function or method parameter. Keep attributes
/// belonging to Rust or another macro on the emitted signature.
fn parameter_options(attrs: &[syn::Attribute]) -> syn::Result<PerParamMiniextendrAttr> {
    let mut options = PerParamMiniextendrAttr::default();
    for attr in attrs.iter().filter(|a| a.path().is_ident("miniextendr")) {
        options
            .merge(parse_per_param_attr(attr)?)
            .map_err(|msg| syn::Error::new_spanned(attr, msg))?;
    }
    Ok(options)
}

/// Types R's values arrive in that a parameter takes by value only: the
/// wrapper converts the argument into a new handle, and a `&` of one is no
/// parameter type.
const HANDLES: &[&str] = &[
    "DataFrame",
    "GroupedDataFrame",
    "LazyDots",
    "NamedList",
    "Quosure",
    "RArray",
    "RMatrix",
    "RObject",
    "RString",
    "RVector",
];

/// Whether `ty` is a handle, or an `Option`, `Missing` or marker of one.
fn takes_handle(ty: &syn::Type) -> bool {
    let syn::Type::Path(path) = ty else {
        return false;
    };
    path.path.segments.last().is_some_and(|seg| {
        HANDLES.iter().any(|name| seg.ident == name)
            || crate::type_inspect::first_type_argument(seg).is_some_and(takes_handle)
    })
}

/// Allow what a function has because R calls it, and clippy asks to change:
/// as many arguments as its R interface has (`too_many_arguments` wants a
/// struct), and a handle taken by value (`needless_pass_by_value` wants a
/// reference). In front of the author's attributes, so that one of theirs
/// wins.
pub(crate) fn allow_interface_lints(attrs: &mut Vec<syn::Attribute>, sig: &syn::Signature) {
    // Clippy's limit unless a `clippy.toml` lowers it.
    if sig.inputs.len() > 7 {
        attrs.insert(0, syn::parse_quote!(#[allow(clippy::too_many_arguments)]));
    }
    let handle =
        |arg: &syn::FnArg| matches!(arg, syn::FnArg::Typed(param) if takes_handle(&param.ty));
    if sig.inputs.iter().any(handle) {
        attrs.insert(
            0,
            syn::parse_quote!(#[allow(clippy::needless_pass_by_value)]),
        );
    }
}

pub(crate) fn strip_parameter_options(sig: &mut syn::Signature) {
    for input in &mut sig.inputs {
        if let syn::FnArg::Typed(pt) = input {
            pt.attrs.retain(|a| !a.path().is_ident("miniextendr"));
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MethodKind {
    Inherent,
    TraitImpl,
    TraitDeclaration,
}

/// Add options written directly on parameters to the existing method maps.
/// On a trait impl this runs after renaming: both spellings of a parameter
/// in a method list must collide with an inline attribute at that position.
pub(crate) fn method_parameter_options(
    sig: &syn::Signature,
    kind: MethodKind,
    per_param: &mut std::collections::HashMap<String, ParamAttrs>,
    defaults: &mut std::collections::HashMap<String, String>,
) -> syn::Result<()> {
    for arg in &sig.inputs {
        let pt = match arg {
            syn::FnArg::Typed(pt) => pt,
            syn::FnArg::Receiver(receiver) => {
                if let Some(attr) = receiver
                    .attrs
                    .iter()
                    .find(|a| a.path().is_ident("miniextendr"))
                {
                    return Err(syn::Error::new_spanned(
                        attr,
                        "parameter options cannot apply to the method receiver",
                    ));
                }
                continue;
            }
        };
        let Some(attr) = pt.attrs.iter().find(|a| a.path().is_ident("miniextendr")) else {
            continue;
        };
        let syn::Pat::Ident(ident) = pt.pat.as_ref() else {
            return Err(syn::Error::new_spanned(
                &pt.pat,
                "name the method parameter to give it options",
            ));
        };
        let name = crate::naming::ident_name(&ident.ident);
        if per_param.contains_key(&name) || defaults.contains_key(&name) {
            return Err(syn::Error::new_spanned(
                attr,
                format!(
                    "parameter `{name}` is configured both here and on the method. Put its options in one place"
                ),
            ));
        }
        let mut options = parameter_options(&pt.attrs)?;
        if kind != MethodKind::Inherent
            && let Some(formal) = &options.formal
        {
            return Err(syn::Error::new_spanned(formal, TRAIT_FORMAL_UNSUPPORTED));
        }
        if kind == MethodKind::TraitDeclaration {
            let conversion = std::mem::take(&mut options.conversion);
            if conversion != Conversion::COERCE || options.has_wrapper_options() {
                return Err(syn::Error::new_spanned(attr, TRAIT_DECLARATION_OPTION));
            }
            options.conversion = conversion;
        }
        if kind == MethodKind::TraitImpl && options.has_match_arg {
            return Err(syn::Error::new_spanned(
                attr,
                "trait impl methods support literal `choices(\"a\", \"b\")`. Enum `match_arg` requires a function or inherent method",
            ));
        }
        let (_, ty) = crate::type_inspect::peel_param_markers(&pt.ty)?;
        let mut entry = options.into_param_attrs();
        validate_per_param_attr_conflicts(
            &entry,
            &name,
            is_dots_type(&ty),
            &ty,
            ident.ident.span(),
        )?;
        if let Some(default) = entry.default.take() {
            defaults.insert(name.clone(), default);
        }
        per_param.insert(name, entry);
    }
    Ok(())
}

/// Parse one `#[miniextendr(...)]` attribute on a parameter. Reject unknown
/// options even alongside a recognized one, since we remove the attribute.
fn parse_per_param_attr(attr: &syn::Attribute) -> syn::Result<PerParamMiniextendrAttr> {
    use syn::spanned::Spanned;
    let mut result = PerParamMiniextendrAttr::default();
    let metas = attr.parse_args_with(
        syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
    )?;
    if metas.is_empty() {
        return Err(syn::Error::new_spanned(attr, "expected a parameter option"));
    }

    for meta in &metas {
        if !matches!(meta, syn::Meta::Path(_)) && Conversion::from_path(meta.path()).is_some() {
            return Err(syn::Error::new_spanned(
                meta,
                "on a parameter write a bare conversion key: `strict`, `no_strict`, `coerce` or `no_coerce`",
            ));
        }
        let unknown = || syn::Error::new_spanned(meta, "unknown or malformed parameter option");
        match meta {
            syn::Meta::List(list) if list.path.is_ident("aliases") => {
                result
                    .aliases
                    .extend(list.parse_args_with(crate::choice_aliases::parse)?);
            }
            _ if meta.path().is_ident("aliases") => {
                return Err(syn::Error::new_spanned(
                    meta,
                    "write `aliases(grey = \"gray\")`",
                ));
            }
            syn::Meta::NameValue(nv) if nv.path.is_ident("option") => {
                let syn::Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(name),
                    ..
                }) = &nv.value
                else {
                    return Err(syn::Error::new_spanned(&nv.value, OPTION_SYNTAX));
                };
                set_choice_option(&mut result.option, name)?;
            }
            _ if meta.path().is_ident("option") => {
                return Err(syn::Error::new_spanned(meta, OPTION_SYNTAX));
            }
            syn::Meta::Path(path) => {
                if let Some(policy) = Conversion::from_path(path) {
                    result
                        .conversion
                        .merge(policy)
                        .map_err(|msg| syn::Error::new_spanned(path, msg))?;
                } else if path.is_ident("match_arg") {
                    result.has_match_arg = true;
                } else if path.is_ident("several_ok") {
                    result.has_several_ok = true;
                } else if path.is_ident("no_default") {
                    result.has_no_default = true;
                } else if path.is_ident("no_na") {
                    result.checks.no_na = true;
                } else if path.is_ident("finite") {
                    result.limits.finite = true;
                } else if path.is_ident("range") {
                    return Err(syn::Error::new_spanned(path, RANGE_SYNTAX));
                } else if path.is_ident("preconditions") {
                    result.preconditions = Some(true);
                } else if path.is_ident("no_preconditions") {
                    result.preconditions = Some(false);
                } else {
                    return Err(unknown());
                }
            }
            syn::Meta::NameValue(nv) => {
                if nv.path.is_ident("default")
                    && let syn::Expr::Lit(syn::ExprLit {
                        lit: syn::Lit::Str(lit_str),
                        ..
                    }) = &nv.value
                {
                    result.default_value = Some((lit_str.value(), attr.span()));
                } else if nv.path.is_ident("r_name") {
                    // r_name = "conf.int" (#1842): the parameter's R formal.
                    let syn::Expr::Lit(syn::ExprLit {
                        lit: syn::Lit::Str(lit_str),
                        ..
                    }) = &nv.value
                    else {
                        return Err(syn::Error::new_spanned(&nv.value, FORMAL_NOT_STRING));
                    };
                    if result.formal.replace(lit_str.clone()).is_some() {
                        return Err(syn::Error::new_spanned(nv, FORMAL_TWICE));
                    }
                } else if nv.path.is_ident("range") {
                    result
                        .limits
                        .merge(Limits::range(nv.value.clone()))
                        .map_err(|msg| syn::Error::new_spanned(nv, msg))?;
                } else if let Some(check) = ClassCheck::of(&nv.path)
                    && let syn::Expr::Lit(syn::ExprLit {
                        lit: syn::Lit::Str(lit_str),
                        ..
                    }) = &nv.value
                {
                    check
                        .classes_mut(&mut result.checks)
                        .get_or_insert_with(Vec::new)
                        .push(lit_str.value());
                } else if let Some(key) = ["preconditions", "no_preconditions"]
                    .into_iter()
                    .find(|key| nv.path.is_ident(key))
                {
                    return Err(syn::Error::new_spanned(
                        nv,
                        format!(
                            "`{key} = ...` on a parameter: write the bare `preconditions` or \
                             `no_preconditions` (or the `Checked<T>` / `Unchecked<T>` marker); \
                             the `= true | false` form is the function attribute's"
                        ),
                    ));
                } else {
                    return Err(unknown());
                }
            }
            syn::Meta::List(list) => {
                if list.path.is_ident("choices") {
                    // Parse choices("a", "b", "c") — a comma-separated list of string literals
                    let choice_lits = list.parse_args_with(
                        syn::punctuated::Punctuated::<syn::LitStr, syn::Token![,]>::parse_terminated,
                    )?;
                    let choices: Vec<String> = choice_lits.iter().map(|l| l.value()).collect();
                    result.choices = Some(choices);
                } else if let Some(check) = ClassCheck::of(&list.path) {
                    // inherits("a", "b"[, message = "..."]) / inherits(class = "a", ...),
                    // and the same for not_inherits.
                    let checks = parse_class_check_list(list, check)?;
                    result
                        .checks
                        .merge(checks)
                        .map_err(|msg| syn::Error::new_spanned(list, msg))?;
                } else if list.path.is_ident("no_na") {
                    // no_na(message = "...")
                    let checks = parse_no_na_list(list)?;
                    result
                        .checks
                        .merge(checks)
                        .map_err(|msg| syn::Error::new_spanned(list, msg))?;
                } else if list.path.is_ident("range") || list.path.is_ident("finite") {
                    // range(1..=24, message = "...") / finite(message = "...")
                    let limits = if list.path.is_ident("range") {
                        if list.tokens.is_empty() {
                            return Err(syn::Error::new_spanned(list, RANGE_SYNTAX));
                        }
                        list.parse_args_with(Limits::parse_range_list)?
                    } else {
                        let mut message = None;
                        list.parse_nested_meta(|opt| {
                            parse_message_option(&opt, &mut message, "finite")
                        })?;
                        Limits::finite(message)
                    };
                    result
                        .limits
                        .merge(limits)
                        .map_err(|msg| syn::Error::new_spanned(list, msg))?;
                } else {
                    return Err(unknown());
                }
            }
        }
    }

    Ok(result)
}

/// The two class checks a parameter can name: `inherits` (the argument must
/// inherit from one of the classes) and `not_inherits` (from none of them,
/// #1815). Both take the same spellings at parameter and method level; this
/// says which one a spelling is, and words its errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClassCheck {
    Inherits,
    NotInherits,
}

impl ClassCheck {
    /// The check `path` names, if it is `inherits` or `not_inherits`.
    pub(crate) fn of(path: &syn::Path) -> Option<Self> {
        if path.is_ident("inherits") {
            Some(Self::Inherits)
        } else if path.is_ident("not_inherits") {
            Some(Self::NotInherits)
        } else {
            None
        }
    }

    /// The attribute keyword, for error messages.
    fn keyword(self) -> &'static str {
        match self {
            Self::Inherits => "inherits",
            Self::NotInherits => "not_inherits",
        }
    }

    /// The `when(...)` hints in this check's list of options, for errors:
    /// only `inherits` takes them.
    fn hints_option(self) -> &'static str {
        match self {
            Self::Inherits => ", `when(...)` hints",
            Self::NotInherits => "",
        }
    }

    /// The error for an unknown option `key` in a parameter-level
    /// `inherits(...)` / `not_inherits(...)`.
    fn unknown_option(self, key: &syn::Ident) -> String {
        format!(
            "unknown `{}` option `{key}`; expected class names \
             (`\"cls\"` or `class = \"cls\"`){} and an optional `message = \"...\"`",
            self.keyword(),
            self.hints_option()
        )
    }

    /// The error for an unknown option in a method-level
    /// `inherits(p(...))` / `not_inherits(p(...))`.
    fn unknown_method_option(self) -> String {
        format!(
            "unknown `{}` option; expected `class = \"...\"`{} and an optional \
             `message = \"...\"`",
            self.keyword(),
            self.hints_option()
        )
    }

    /// This check's classes in `checks`, if it is requested.
    fn classes(self, checks: &crate::r_preconditions::ExplicitChecks) -> Option<&[String]> {
        match self {
            Self::Inherits => checks.inherits.as_deref(),
            Self::NotInherits => checks.not_inherits.as_deref(),
        }
    }

    /// This check's classes in `checks`, to add to.
    fn classes_mut(
        self,
        checks: &mut crate::r_preconditions::ExplicitChecks,
    ) -> &mut Option<Vec<String>> {
        match self {
            Self::Inherits => &mut checks.inherits,
            Self::NotInherits => &mut checks.not_inherits,
        }
    }

    /// The checks holding this check with `classes` and `message`.
    fn checks(
        self,
        classes: Vec<String>,
        message: Option<String>,
    ) -> crate::r_preconditions::ExplicitChecks {
        let mut checks = crate::r_preconditions::ExplicitChecks::default();
        *self.classes_mut(&mut checks) = Some(classes);
        match self {
            Self::Inherits => checks.inherits_message = message,
            Self::NotInherits => checks.not_inherits_message = message,
        }
        checks
    }
}

/// `inherits(...)` / `not_inherits(...)` on a parameter (`check` says
/// which): each string literal, and each `class = "..."`, names one class
/// (the argument must inherit from one of them, or from none of them);
/// `message = "..."` gives the condition message of a failure, for all of
/// them. No string is split on commas, as with `inherits = "cls"` (the
/// method-level `class = "a, b"` is split, see [`parse_method_class_check`]).
///
/// `inherits(...)` also takes `when(...)` hints (#1824), each with its
/// classes spelled the same way and a required `message = "..."`
/// ([`parse_when_list`]).
fn parse_class_check_list(
    list: &syn::MetaList,
    check: ClassCheck,
) -> syn::Result<crate::r_preconditions::ExplicitChecks> {
    use syn::parse::Parser as _;
    let key_word = check.keyword();
    let mut classes = Vec::new();
    let mut message = None;
    let mut hints = Vec::new();
    let parser = |input: syn::parse::ParseStream| -> syn::Result<()> {
        while !input.is_empty() {
            if input.peek(syn::LitStr) {
                let class: syn::LitStr = input.parse()?;
                classes.push(class.value());
            } else {
                let key: syn::Ident = input.parse()?;
                if key == "when" && input.peek(syn::token::Paren) {
                    if check != ClassCheck::Inherits {
                        return Err(syn::Error::new_spanned(&key, WHEN_ON_NOT_INHERITS));
                    }
                    let content;
                    syn::parenthesized!(content in input);
                    hints.push(parse_when_list(&key, &content)?);
                } else {
                    input.parse::<syn::Token![=]>()?;
                    let value: syn::LitStr = input.parse()?;
                    if key == "class" {
                        classes.push(value.value());
                    } else if key == "message" {
                        set_check_message(&mut message, &value, key_word)?;
                    } else {
                        return Err(syn::Error::new_spanned(&key, check.unknown_option(&key)));
                    }
                }
            }
            if input.is_empty() {
                break;
            }
            input.parse::<syn::Token![,]>()?;
        }
        Ok(())
    };
    parser.parse2(list.tokens.clone())?;
    if message.is_some() && classes.is_empty() {
        return Err(syn::Error::new_spanned(
            list,
            format!(
                "`message` in `{key_word}(...)` needs a class to check, \
                 e.g. `{key_word}(class = \"pkg_obj\", message = \"...\")`"
            ),
        ));
    }
    if !hints.is_empty() && classes.is_empty() {
        return Err(syn::Error::new_spanned(
            list,
            "`when(...)` in `inherits(...)` needs a class to check, e.g. \
             `inherits(class = \"pkg_obj\", when(class = \"data.frame\", message = \"...\"))`",
        ));
    }
    let mut checks = check.checks(classes, message);
    checks.inherits_hints = hints;
    Ok(checks)
}

/// The error for `when(...)` in `not_inherits(...)`.
const WHEN_ON_NOT_INHERITS: &str = "`when(...)` is an `inherits` option: it gives a value that \
     fails `inherits` a message for its class; `not_inherits` has one `message` for every \
     class it refuses";

/// The content of a parameter-level `when(...)` hint in `inherits(...)`
/// (`key` is the `when` keyword, for error spans): its classes, spelled as in
/// `inherits(...)` (each string literal and each `class = "..."` names one
/// class, none split on commas), and its required `message = "..."`.
fn parse_when_list(
    key: &syn::Ident,
    content: syn::parse::ParseStream,
) -> syn::Result<crate::r_preconditions::InheritsHint> {
    let mut classes = Vec::new();
    let mut message = None;
    while !content.is_empty() {
        if content.peek(syn::LitStr) {
            let class: syn::LitStr = content.parse()?;
            classes.push(hint_class(&class)?);
        } else {
            let opt: syn::Ident = content.parse()?;
            content.parse::<syn::Token![=]>()?;
            let value: syn::LitStr = content.parse()?;
            if opt == "class" {
                classes.push(hint_class(&value)?);
            } else if opt == "message" {
                set_hint_message(&mut message, &value)?;
            } else {
                return Err(syn::Error::new_spanned(
                    &opt,
                    format!(
                        "unknown `when` option `{opt}`; expected class names (`\"cls\"` or \
                         `class = \"cls\"`) and `message = \"...\"`"
                    ),
                ));
            }
        }
        if content.is_empty() {
            break;
        }
        content.parse::<syn::Token![,]>()?;
    }
    inherits_hint(classes, message).map_err(|msg| syn::Error::new_spanned(key, msg))
}

/// One class name of a parameter-level `when(...)` hint: not empty.
fn hint_class(value: &syn::LitStr) -> syn::Result<String> {
    let class = value.value();
    if class.is_empty() {
        return Err(syn::Error::new(
            value.span(),
            "a class name in `when(...)` must not be empty",
        ));
    }
    Ok(class)
}

/// A parsed `when(...)` hint, which needs both its classes and its message.
fn inherits_hint(
    classes: Vec<String>,
    message: Option<String>,
) -> Result<crate::r_preconditions::InheritsHint, &'static str> {
    if classes.is_empty() {
        return Err("`when(...)` needs the classes it is for, e.g. \
             `when(class = \"data.frame\", message = \"...\")`");
    }
    let Some(message) = message else {
        return Err(
            "`when(...)` needs a `message = \"...\"`: the hint a value of its classes gets, \
             e.g. `when(class = \"data.frame\", message = \"...\")`",
        );
    };
    Ok(crate::r_preconditions::InheritsHint { classes, message })
}

/// `no_na(message = "...")` on a parameter: `no_na` with the condition
/// message of a failure.
fn parse_no_na_list(list: &syn::MetaList) -> syn::Result<crate::r_preconditions::ExplicitChecks> {
    let mut message = None;
    list.parse_nested_meta(|opt| parse_message_option(&opt, &mut message, "no_na"))?;
    Ok(crate::r_preconditions::ExplicitChecks {
        no_na: true,
        no_na_message: message,
        ..Default::default()
    })
}

/// One option inside `no_na(...)` / `finite(...)` (parameter level) or
/// `no_na(p(...))` / `finite(p(...))` (method level): only `message = "..."`.
fn parse_message_option(
    opt: &syn::meta::ParseNestedMeta,
    message: &mut Option<String>,
    check: &str,
) -> syn::Result<()> {
    if opt.path.is_ident("message") {
        let value: syn::LitStr = opt.value()?.parse()?;
        set_check_message(message, &value, check)
    } else {
        Err(opt.error(format!(
            "unknown `{check}` option; expected `message = \"...\"`"
        )))
    }
}

/// Record the `message = "..."` of an `inherits` / `not_inherits` / `no_na` /
/// `range` / `finite` check: the condition message of a failure, used
/// verbatim. It is given once, is not empty, and holds no NUL (an R string
/// cannot).
fn set_check_message(
    slot: &mut Option<String>,
    value: &syn::LitStr,
    check: &str,
) -> syn::Result<()> {
    set_message(
        slot,
        value,
        check,
        "leave it out to get the generated message",
    )
}

/// Record the `message = "..."` of a `when(...)` hint in `inherits(...)`,
/// under the rules of [`set_check_message`]; unlike a check's message, the
/// hint's is required.
fn set_hint_message(slot: &mut Option<String>, value: &syn::LitStr) -> syn::Result<()> {
    set_message(
        slot,
        value,
        "when",
        "it is the message a value of those classes gets",
    )
}

/// Record `value` as the message in `slot` of `check(...)`; `if_empty`
/// ends the error for an empty message.
fn set_message(
    slot: &mut Option<String>,
    value: &syn::LitStr,
    check: &str,
    if_empty: &str,
) -> syn::Result<()> {
    let text = value.value();
    if slot.is_some() {
        return Err(syn::Error::new(
            value.span(),
            format!("`message` is given more than once in `{check}(...)`"),
        ));
    }
    if text.trim().is_empty() {
        return Err(syn::Error::new(
            value.span(),
            format!("`message` in `{check}(...)` must not be empty; {if_empty}"),
        ));
    }
    if text.contains('\0') {
        return Err(syn::Error::new(
            value.span(),
            "`message` must not contain a NUL character: an R string cannot hold one",
        ));
    }
    *slot = Some(text);
    Ok(())
}

/// The parameter an entry of a method-level `match_arg(...)` / `choices(...)`
/// / `no_na(...)` / `inherits(...)` / `not_inherits(...)` names, spelled as
/// the signature's [`crate::naming::ident_name`] (`r#type` names `type`), so
/// [`finalize_method_param_attrs`] finds it.
pub(crate) fn method_check_param(entry: &syn::meta::ParseNestedMeta) -> syn::Result<String> {
    Ok(crate::naming::ident_name(
        entry
            .path
            .get_ident()
            .ok_or_else(|| entry.error("expected parameter name"))?,
    ))
}

/// Method-level `no_na(p, q(message = "..."))` names each parameter,
/// optionally with the condition message of its NA check. Shared by the
/// inherent-impl and trait-impl method parsers.
pub(crate) fn parse_method_no_na(
    meta: &syn::meta::ParseNestedMeta,
    per_param: &mut std::collections::HashMap<String, ParamAttrs>,
) -> syn::Result<()> {
    meta.parse_nested_meta(|entry| {
        let name = method_check_param(&entry)?;
        let mut message = None;
        if entry.input.peek(syn::token::Paren) {
            entry.parse_nested_meta(|opt| parse_message_option(&opt, &mut message, "no_na"))?;
        }
        let checks = crate::r_preconditions::ExplicitChecks {
            no_na: true,
            no_na_message: message,
            ..Default::default()
        };
        per_param
            .entry(name)
            .or_default()
            .checks
            .merge(checks)
            .map_err(|msg| entry.error(msg))
    })
}

/// Method-level `inherits(p = "a, b", q(class = "a, b", message = "..."))` /
/// `not_inherits(...)` (the same shape, `check` says which) on an impl or
/// trait method: each entry names a parameter and the classes it must
/// inherit from (one of) or must not inherit from (any of), optionally with
/// the condition message of the class check. A nested value cannot be a bare
/// list of literals, so the classes are one comma-separated string, as in
/// `choices(p = "a, b")`. `inherits(q(class = "a", when(class = "b, c",
/// message = "...")))` adds a hint (#1824; [`parse_method_when`]). Shared by
/// the inherent-impl and trait-impl method parsers.
pub(crate) fn parse_method_class_check(
    meta: &syn::meta::ParseNestedMeta,
    per_param: &mut std::collections::HashMap<String, ParamAttrs>,
    check: ClassCheck,
) -> syn::Result<()> {
    let key_word = check.keyword();
    meta.parse_nested_meta(|entry| {
        let name = method_check_param(&entry)?;
        let mut classes = Vec::new();
        let mut message = None;
        let mut hints = Vec::new();
        if entry.input.peek(syn::Token![=]) {
            let value: syn::LitStr = entry.value()?.parse()?;
            classes = method_class_list(&value, check)?;
        } else if entry.input.peek(syn::token::Paren) {
            entry.parse_nested_meta(|opt| {
                if opt.path.is_ident("class") {
                    let value: syn::LitStr = opt.value()?.parse()?;
                    classes.extend(method_class_list(&value, check)?);
                    Ok(())
                } else if opt.path.is_ident("message") {
                    let value: syn::LitStr = opt.value()?.parse()?;
                    set_check_message(&mut message, &value, key_word)
                } else if opt.path.is_ident("when") {
                    if check != ClassCheck::Inherits {
                        return Err(opt.error(WHEN_ON_NOT_INHERITS));
                    }
                    hints.push(parse_method_when(&opt)?);
                    Ok(())
                } else {
                    Err(opt.error(check.unknown_method_option()))
                }
            })?;
            if classes.is_empty() {
                return Err(entry.error(format!(
                    "`{key_word}({name}(...))` needs `class = \"...\"`, \
                     e.g. `{key_word}({name}(class = \"pkg_obj\", message = \"...\"))`"
                )));
            }
        } else {
            return Err(entry.error(format!(
                "expected `{name} = \"cls\"` or `{name}(class = \"cls\", message = \"...\")`"
            )));
        }
        let mut checks = check.checks(classes, message);
        checks.inherits_hints = hints;
        per_param
            .entry(name)
            .or_default()
            .checks
            .merge(checks)
            .map_err(|msg| entry.error(msg))
    })
}

/// A method-level `when(class = "a, b", message = "...")` hint in
/// `inherits(p(...))`: its classes are one comma-separated string, as the
/// entry's own `class`, and its message is required.
fn parse_method_when(
    opt: &syn::meta::ParseNestedMeta,
) -> syn::Result<crate::r_preconditions::InheritsHint> {
    let mut classes = Vec::new();
    let mut message = None;
    opt.parse_nested_meta(|hint| {
        if hint.path.is_ident("class") {
            let value: syn::LitStr = hint.value()?.parse()?;
            let names = crate::r_wrapper_builder::split_choice_list(&value.value());
            if names.is_empty() {
                return Err(syn::Error::new(
                    value.span(),
                    "`when(class = \"...\")` needs one or more class names",
                ));
            }
            classes.extend(names);
            Ok(())
        } else if hint.path.is_ident("message") {
            let value: syn::LitStr = hint.value()?.parse()?;
            set_hint_message(&mut message, &value)
        } else {
            Err(hint
                .error("unknown `when` option; expected `class = \"...\"` and `message = \"...\"`"))
        }
    })?;
    inherits_hint(classes, message).map_err(|msg| opt.error(msg))
}

/// `aliases(color(grey = "gray"))` on an inherent or trait method.
pub(crate) fn parse_method_aliases(
    meta: &syn::meta::ParseNestedMeta,
    per_param: &mut std::collections::HashMap<String, ParamAttrs>,
) -> syn::Result<()> {
    meta.parse_nested_meta(|entry| {
        let name = method_check_param(&entry)?;
        let content;
        syn::parenthesized!(content in entry.input);
        per_param
            .entry(name)
            .or_default()
            .aliases
            .extend(crate::choice_aliases::parse(&content)?);
        Ok(())
    })
}

/// `option(mode = "pkg.mode")` for inherent and trait methods.
pub(crate) fn parse_method_option(
    meta: &syn::meta::ParseNestedMeta,
    per_param: &mut std::collections::HashMap<String, ParamAttrs>,
) -> syn::Result<()> {
    meta.parse_nested_meta(|entry| {
        let name = method_check_param(&entry)?;
        let value: syn::LitStr = entry.value()?.parse()?;
        set_choice_option(&mut per_param.entry(name).or_default().option, &value)
    })
}

/// Method-level `no_default(p, q)` names a `match_arg` /
/// `choices` parameter whose R formal has no default (#1828). Shared by the
/// inherent-impl and trait-impl method parsers; [`finalize_method_param_attrs`]
/// refuses a name that is no parameter, no choice or has a default.
pub(crate) fn parse_method_no_default(
    meta: &syn::meta::ParseNestedMeta,
    per_param: &mut std::collections::HashMap<String, ParamAttrs>,
) -> syn::Result<()> {
    meta.parse_nested_meta(|entry| {
        let name = method_check_param(&entry)?;
        per_param.entry(name).or_default().no_default = true;
        Ok(())
    })
}

/// Parse a method-level `r_name(conf_int = "conf.int", ...)` (#1842): the R
/// formal of each named parameter, the method form of a standalone function's
/// per-parameter `r_name = ".."`. Shared by the inherent-impl parser only:
/// trait methods take their formals from the trait declaration, and the
/// trait parsers refuse it. A parameter named twice is an error;
/// [`finalize_method_param_attrs`] refuses a name that is no parameter, and
/// [`crate::r_wrapper_builder::check_r_formals`] checks each formal.
pub(crate) fn parse_method_formal(
    meta: &syn::meta::ParseNestedMeta,
    per_param: &mut std::collections::HashMap<String, ParamAttrs>,
) -> syn::Result<()> {
    meta.parse_nested_meta(|entry| {
        let name = method_check_param(&entry)?;
        let value = entry.value()?;
        let value: syn::LitStr = value
            .parse()
            .map_err(|e| syn::Error::new(e.span(), FORMAL_NOT_STRING))?;
        let attrs = per_param.entry(name).or_default();
        if attrs.formal.replace(value).is_some() {
            return Err(entry.error(FORMAL_TWICE));
        }
        Ok(())
    })
}

/// The classes of a method-level `inherits` / `not_inherits` entry: a
/// comma-separated, non-empty list.
fn method_class_list(value: &syn::LitStr, check: ClassCheck) -> syn::Result<Vec<String>> {
    let classes = crate::r_wrapper_builder::split_choice_list(&value.value());
    if classes.is_empty() {
        return Err(syn::Error::new(
            value.span(),
            format!(
                "`{}(param = \"...\")` needs one or more class names",
                check.keyword()
            ),
        ));
    }
    Ok(classes)
}
// endregion

// region: condition call attribution

/// The bare and quoted spellings accepted by `call = ...`.
fn call_value(value: &syn::Expr) -> Option<crate::r_wrapper_builder::CallAttribution> {
    let name = match value {
        syn::Expr::Path(p) => p.path.get_ident()?.to_string(),
        syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(s),
            ..
        }) => s.value(),
        _ => return None,
    };
    crate::r_wrapper_builder::CallAttribution::parse_name(&name)
}

/// Parse the value after `call =` on an inherent or trait impl or method.
pub(crate) fn parse_method_call(
    input: syn::parse::ParseStream,
    no_call: &mut bool,
) -> syn::Result<()> {
    let value: syn::Expr = input.parse()?;
    if call_value(&value) != Some(crate::r_wrapper_builder::CallAttribution::NoCall) {
        return Err(syn::Error::new_spanned(
            value,
            "`call = wrapper` and `call = caller` are only supported on standalone functions. \
             Use `call = none` on a class or trait method or omit `call` for normal dispatch attribution",
        ));
    }
    if *no_call {
        return Err(syn::Error::new_spanned(
            value,
            "`call = ...` is set more than once",
        ));
    }
    *no_call = true;
    Ok(())
}

// endregion

// region: per-parameter preconditions (#1566 §2)

/// Each entry in method-level `preconditions(p, q)` / `no_preconditions(p)` names a
/// parameter that keeps (`keep`) or drops its type-derived R-side checks.
/// Naming one parameter twice follows the pair rule: the last one written
/// wins. Shared by the inherent-impl and trait-impl method parsers; the bare
/// `preconditions` / `no_preconditions` (the whole method) is theirs to read.
pub(crate) fn parse_method_preconditions(
    meta: &syn::meta::ParseNestedMeta,
    per_param: &mut std::collections::HashMap<String, ParamAttrs>,
    keep: bool,
) -> syn::Result<()> {
    meta.parse_nested_meta(|entry| {
        let name = method_check_param(&entry)?;
        per_param.entry(name).or_default().preconditions = Some(keep);
        Ok(())
    })
}

/// The keyword spelling of a rank-1 precondition decision, for messages:
/// the per-parameter attribute on a function parameter, the method-level
/// list on a method.
fn preconditions_keyword(keep: bool, param: &str, method_list: bool) -> String {
    let key = if keep {
        "preconditions"
    } else {
        "no_preconditions"
    };
    if method_list {
        format!("`{key}({param})`")
    } else {
        format!("`#[miniextendr({key})]`")
    }
}

impl ParamAttrs {
    /// Both functions and methods merge marker decisions into the same
    /// per-parameter options. Explicit policies must agree with the type.
    pub(crate) fn merge_markers(
        &mut self,
        markers: &[crate::type_inspect::ParamMarker],
        param: &str,
        method_list: bool,
        ty: &syn::Type,
    ) -> syn::Result<()> {
        self.conversion.merge_markers(markers, ty)?;
        self.checks.no_na |= markers.contains(&crate::type_inspect::ParamMarker::NonNa);
        if self.limits.is_set()
            && let Some(marker) = crate::type_inspect::marker_in_family(
                markers,
                crate::type_inspect::ParamMarkerFamily::Limits,
            )
        {
            return Err(syn::Error::new_spanned(
                ty,
                format!(
                    "`{}` already limits the parameter `{param}`: write its limits in the type \
                     or with `range` / `finite`, not both",
                    marker.name()
                ),
            ));
        }
        let marker = crate::type_inspect::marker_in_family(
            markers,
            crate::type_inspect::ParamMarkerFamily::Preconditions,
        );
        let Some(marker) = marker else {
            return Ok(());
        };
        let from_marker = marker.preconditions();
        if let Some(keep) = self.preconditions
            && Some(keep) != from_marker
        {
            let (marker_does, keyword_does) = if keep {
                ("drops", "keeps")
            } else {
                ("keeps", "drops")
            };
            return Err(syn::Error::new_spanned(
                ty,
                format!(
                    "the `{}` parameter `{param}` {marker_does} the R-side type checks but {} \
                     {keyword_does} them; keep one of them (or make them agree)",
                    marker.name(),
                    preconditions_keyword(keep, param, method_list),
                ),
            ));
        }
        self.preconditions = from_marker;
        Ok(())
    }
}

/// Reject a parameter's rank-1 precondition decision where it has nothing to
/// act on: a `match_arg` / `choices` parameter (validated by `match.arg()`,
/// never by type checks) and a type without type-derived checks (`SEXP`,
/// `Missing<T>`, `ExternalPtr<T>`, `&Dots`, a type the check table does not
/// know). `ty` is the parameter's type with the markers peeled, which the
/// errors point at; `markers` are the ones it carried. A no-op when the
/// parameter decides nothing itself.
pub(crate) fn check_param_preconditions(
    attrs: &ParamAttrs,
    markers: &[crate::type_inspect::ParamMarker],
    param: &str,
    ty: &syn::Type,
    method_list: bool,
    coerce_all: bool,
) -> syn::Result<()> {
    let Some(keep) = attrs.preconditions else {
        return Ok(());
    };
    let marker = crate::type_inspect::marker_in_family(
        markers,
        crate::type_inspect::ParamMarkerFamily::Preconditions,
    );
    let spelling = match marker {
        Some(m) => format!("`{}<{}>`", m.name(), crate::type_inspect::type_display(ty)),
        None => preconditions_keyword(keep, param, method_list),
    };
    if attrs.is_choice() {
        return Err(syn::Error::new_spanned(
            ty,
            format!(
                "{spelling} on parameter `{param}`: a match_arg/choices parameter is validated by \
                 `match.arg()`, not by type checks; `Checked` / `Unchecked` and \
                 `preconditions` / `no_preconditions` do not apply to it"
            ),
        ));
    }
    if !crate::r_preconditions::has_type_check(ty, attrs.conversion.coerce(coerce_all)) {
        return Err(syn::Error::new_spanned(
            ty,
            format!(
                "{spelling} on parameter `{param}`: `{}` has no R-side type check to keep or drop",
                crate::type_inspect::type_display(ty)
            ),
        ));
    }
    Ok(())
}

// endregion

// region: Function parsing

/// Parsed + normalized Rust function item for `#[miniextendr]`.
///
/// This performs signature normalization that the wrapper generator depends on:
/// - `...` → a final `&miniextendr_api::dots::Dots` argument
/// - `_` wildcard patterns → synthetic identifiers (`__unused0`, `__unused1`, ...)
/// - Destructuring patterns (tuple, struct) → synthetic identifiers with let-binding in body
/// - consumes `#[miniextendr(coerce)]` parameter attributes and records which params had it
pub(crate) struct MiniextendrFunctionParsed {
    /// The normalized function item (with dots transformed, wildcards renamed).
    /// Re-emitted for the user, so it keeps the parameter markers.
    item: syn::ItemFn,
    /// `item`'s parameters with the parameter markers (`Checked<T>` /
    /// `Unchecked<T>`, #1566) peeled: what the R wrapper, the preconditions
    /// and the C wrapper's conversions see.
    inputs: syn::punctuated::Punctuated<syn::FnArg, syn::Token![,]>,
    /// The markers peeled off each marked parameter (Rust name), in
    /// signature order: the C wrapper wraps the converted value in them.
    param_markers: Vec<(String, Vec<crate::type_inspect::ParamMarker>)>,
    /// Rust binding of the `&Dots` parameter (R's `...`), from Rust `...` or
    /// an explicit `&Dots` parameter at any position (see
    /// [`find_dots_param`]).
    dots: Option<syn::Ident>,
    /// All per-parameter `#[miniextendr(...)]` options (coerce, match_arg,
    /// default, choices, several_ok), keyed by the (possibly synthesized) Rust
    /// parameter name. Replaces five parallel `HashSet` / `HashMap` fields.
    per_param: std::collections::HashMap<String, ParamAttrs>,
}

/// Collapsed per-parameter attribute state for a single function parameter.
///
/// Built during parsing from `#[miniextendr(coerce | match_arg | several_ok |
/// no_default | default = "…" | choices("…"))]` on the argument. Accessors on
/// [`MiniextendrFunctionParsed`] query this struct rather than looking
/// through multiple side-tables.
#[derive(Default, Debug, Clone)]
pub(crate) struct ParamAttrs {
    pub conversion: Conversion,
    /// Read this reference through its own converter instead of borrowing an
    /// external value (#2110). Set by the parameter's own `coerce` on a type
    /// [`coerce_selects_converter`](crate::externalptr_args::coerce_selects_converter)
    /// accepts, or inherited from the trait declaration's (#2134). Never by a
    /// function, impl or crate-wide `coerce`.
    pub convert: bool,
    pub match_arg: bool,
    pub several_ok: bool,
    pub choices: Option<Vec<String>>,
    /// Exact alternatives to the literal choices, never part of the formal.
    pub aliases: Vec<crate::choice_aliases::Alias>,
    pub default: Option<String>,
    /// `Option<..>` layer of a `match_arg` / `choices` parameter (#1473):
    /// `NULL` means no choice, so the prelude skips the check for it and Rust
    /// sees `None`. Unless [`Self::omittable`] is set too, the R formal is
    /// `NULL` instead of the choice vector. Set from the parameter type by
    /// [`classify_choice_param`]; together with `several_ok` only under an
    /// `Either` layer (`Option<Either<Vec<T>, R>>`), since a plain
    /// `several_ok` list already reads `NULL` as every choice.
    pub optional: bool,
    /// `Missing<..>` layer of a `match_arg` / `choices` parameter (#1551): the
    /// R formal keeps the choice vector, the prelude skips the check for an
    /// omitted argument, and Rust sees `Missing::Absent`; a single choice reads
    /// its formal passed whole the same way ([`Self::reads_formal_as_absent`], #2152).
    /// Set by [`classify_choice_param`].
    pub omittable: bool,
    /// `no_default` on a `match_arg` / `choices` parameter (#1828): the R
    /// formal is the bare name instead of the choice vector (or `NULL`), so
    /// an omitted argument is `Missing::Absent` under `Missing<..>` and R's
    /// missing-argument error otherwise. The prelude and the choice list do
    /// not change. Set from the parameter's `no_default` or the method's
    /// `no_default(p)`.
    pub no_default: bool,
    /// The R option read for an omitted or NULL choice, where the parameter
    /// is first evaluated: in front of its first explicit guard, or of its
    /// choice check when it has none
    /// ([`crate::r_wrapper_builder::option_read_lines`]).
    pub option: Option<String>,
    /// `Either<.., R>` layer of a `match_arg` / `choices` parameter, over a
    /// scalar choice (`Either<T, R>`) or a `several_ok` list
    /// (`Either<Vec<T>, R>` / `Either<Box<[T]>, R>`): the R-facing name of the
    /// `R` arm (`"a data frame"`, see [`crate::type_inspect::r_value_noun`])
    /// for the `@param` line. The prelude checks only character or factor
    /// input; anything else, `NULL` included, reaches Rust unchanged and
    /// decodes as `R`. Set by [`classify_choice_param`].
    pub either_noun: Option<String>,
    /// R-side checks named by the author: `inherits` / `not_inherits` /
    /// `no_na`.
    pub checks: crate::r_preconditions::ExplicitChecks,
    /// `range` and `finite`, checked in Rust after the conversion.
    pub limits: Limits,
    /// This parameter's own decision on its type-derived R-side checks
    /// (#1566), rank 1 of [`crate::r_preconditions::resolve_type_checks`]:
    /// a `Checked<T>` / `Unchecked<T>` marker, the per-parameter
    /// `preconditions` / `no_preconditions`, or a method's
    /// `preconditions(x)` / `no_preconditions(x)`. `Some(true)` keeps them;
    /// `None` defers to the function, impl and crate defaults.
    pub preconditions: Option<bool>,
    /// The declared R formal (#1842): a standalone function's
    /// `r_name = "conf.int"` or a method's `r_name(conf_int = "conf.int")`,
    /// with the literal that declared it. Read through
    /// [`crate::r_wrapper_builder::Formals`], never directly.
    pub formal: Option<syn::LitStr>,
}

fn choice_doc_literal(text: &str) -> String {
    // Keep punctuation literal under both Rd and roxygen Markdown.
    let escaped = text
        .replace('\\', "\\\\")
        .replace('{', "\\{")
        .replace('}', "\\}")
        .replace('%', "\\%");
    format!("\\verb{{{escaped}}}")
}

impl ParamAttrs {
    /// Whether this parameter's options leave its argument unforced, as a
    /// `Quoted` / `Quosure` parameter needs (#1835): none but `r_name`, which
    /// only names it (#1842), and `default` when `default_ok` (a
    /// `Missing<Quoted>` / `Missing<Quosure>` parameter, whose default only
    /// writes the formal).
    pub(crate) fn leaves_argument_unforced(&self, default_ok: bool) -> bool {
        let ParamAttrs {
            conversion,
            convert,
            match_arg,
            several_ok,
            choices,
            aliases,
            default,
            optional,
            omittable,
            no_default,
            option,
            either_noun,
            checks,
            limits,
            preconditions,
            formal: _,
        } = self;
        (default_ok || default.is_none())
            && !conversion.is_set()
            && !convert
            && !match_arg
            && !several_ok
            && choices.is_none()
            && aliases.is_empty()
            && !optional
            && !omittable
            && !no_default
            && option.is_none()
            && either_noun.is_none()
            && checks.is_empty()
            && !limits.is_set()
            && preconditions.is_none()
    }

    /// Whether this is a `match_arg` / `choices` parameter.
    pub(crate) fn is_choice(&self) -> bool {
        self.match_arg || self.choices.is_some()
    }

    /// The R formal default of a choice parameter, given its choice list
    /// (`c("a", "b")` or the write-time placeholder): `NULL` for the
    /// `Option<T>` form (#1473), the choice list otherwise, including
    /// `Missing<Option<T>>`, whose omission is reported by `Missing` (#1551).
    /// `None` under `no_default` (#1828): the formal is the bare name. The
    /// prelude spells the choice list out either way, so a `match_arg`
    /// placeholder then lives in the prelude only.
    pub(crate) fn choice_formal(&self, choices: &str) -> Option<String> {
        if self.no_default {
            None
        } else if self.optional && !self.omittable {
            Some("NULL".to_string())
        } else {
            Some(choices.to_string())
        }
    }

    /// Whether a value `identical()` to this parameter's formal reads as
    /// omitted (#2152): a single-choice `Missing<..>` parameter, whose formal
    /// is its choice list ([`Self::choice_formal`]). Its wrapper compares the
    /// argument with that list once, before the check, and keeps the answer
    /// in a flag (`.mx_absent_<p>`, #2182; see
    /// [`crate::r_wrapper_builder::CallAttribution::match_arg_lines`]). For a
    /// flagged value it skips the check and forwards the missing-argument
    /// sentinel, so passing the default shown in the usage line reaches Rust
    /// as `Missing::Absent`, like leaving it out. `false` for every other
    /// parameter: a `several_ok` list reads the whole vector as every choice,
    /// a parameter without `Missing` reads it as the first choice, and a
    /// `no_default` one has no vector in its formal.
    pub(crate) fn reads_formal_as_absent(&self) -> bool {
        self.is_choice() && self.omittable && !self.several_ok && !self.no_default
    }

    /// The text after the quoted choice list in the auto-generated `@param`
    /// line (`One of "a", "b"<suffix>.`): the other accepted values, then an
    /// omission note. `, or NULL for no choice` for `Option<T>`,
    /// `, or a data frame` for `Either<T, DataFrame>`,
    /// `, a data frame, or NULL for no choice` for both,
    /// `, or NULL; omitting the argument or passing the whole list means no
    /// choice` for `Missing<Option<T>>`, `; omitting the argument or passing
    /// the whole list means no choice` for `Missing<T>` (#2152; see
    /// [`Self::reads_formal_as_absent`]), and nothing for a plain choice. A
    /// `Missing<Vec<T>>` `several_ok` list, whose whole vector selects every
    /// choice, says only `; omitting the argument means no choice`. Under
    /// `no_default` (#1828) the omission note goes (the author documents what
    /// omission means) and the rest stays.
    pub(crate) fn choice_doc_suffix(&self) -> String {
        let null_word = if self.omittable {
            "NULL"
        } else {
            "NULL for no choice"
        };
        let mut suffix =
            choice_alternatives_suffix(self.either_noun.as_deref(), self.optional, null_word);
        if self.omittable && !self.no_default {
            suffix.push_str(if self.several_ok {
                "; omitting the argument means no choice"
            } else {
                "; omitting the argument or passing the whole list means no choice"
            });
        }
        if let Some(option) = &self.option {
            let lookup = choice_doc_literal(&format!(
                "getOption(\"{}\")",
                crate::naming::r_string_escape(option)
            ));
            suffix.push_str(&format!(
                ". When set, {lookup} supplies an omitted or NULL argument"
            ));
        }
        suffix
    }

    /// The auto-generated `@param` text of a `choices(...)` parameter:
    /// `One of "a", "b"<suffix>.` (`One or more of` for `several_ok`), with
    /// [`Self::choice_doc_suffix`]. `None` without a literal choice list; a
    /// `match_arg` parameter's text is only known at write time (its
    /// placeholder, #210).
    pub(crate) fn literal_choices_doc(&self) -> Option<String> {
        let choices = self.choices.as_ref()?;
        let quoted: Vec<String> = choices
            .iter()
            .map(|label| {
                let quoted = format!("{label:?}");
                if label
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'))
                {
                    return quoted;
                }
                choice_doc_literal(&quoted)
            })
            .collect();
        let prefix = if self.several_ok {
            "One or more of"
        } else {
            "One of"
        };
        Some(format!(
            "{prefix} {}{}.",
            quoted.join(", "),
            self.choice_doc_suffix()
        ))
    }

    /// How the C wrapper decodes this parameter when a plain `TryFromSexp`
    /// cannot: a `match_arg` parameter with a `Missing` / `Option` / `Either`
    /// layer (`MatchArgSeveral` for a `several_ok` list, `Either<Vec<T>, R>`
    /// included), or a `choices` parameter with an `Either` layer (its string
    /// type or `several_ok` string list on the left). `None` for every other
    /// parameter (a `choices` string type converts through `TryFromSexp` with
    /// its `Missing` / `Option` layers; a plain `several_ok` container has its
    /// own path).
    pub(crate) fn layered_leaf(&self) -> Option<crate::rust_conversion_builder::ChoiceLeaf> {
        use crate::rust_conversion_builder::ChoiceLeaf;
        let either = self.either_noun.is_some();
        if self.match_arg && (self.optional || self.omittable || either) {
            return Some(if self.several_ok {
                ChoiceLeaf::MatchArgSeveral
            } else {
                ChoiceLeaf::MatchArg
            });
        }
        let choices = self.choices.as_ref().filter(|_| either)?;
        Some(ChoiceLeaf::Literal {
            choices: choices.clone(),
            aliases: self.aliases.clone(),
            several: self.several_ok,
        })
    }
}

/// The other values a choice parameter accepts, after its quoted choices:
/// `, or a data frame` for an `Either<.., R>` layer (`noun`, the `R` arm),
/// `, or <null_word>` for an `Option<..>` layer (`optional`), `, a data frame,
/// or <null_word>` for both, nothing for neither. Shared by the parameter's
/// `@param` line ([`ParamAttrs::choice_doc_suffix`], which passes
/// `NULL for no choice`) and the argument error of an `Either` choice
/// parameter (which passes `NULL`), so the two word the alternatives alike.
pub(crate) fn choice_alternatives_suffix(
    noun: Option<&str>,
    optional: bool,
    null_word: &str,
) -> String {
    match (noun, optional) {
        (None, false) => String::new(),
        (Some(only), false) => format!(", or {only}"),
        (None, true) => format!(", or {null_word}"),
        (Some(noun), true) => format!(", {noun}, or {null_word}"),
    }
}

/// Record the layers of a `match_arg` / `choices` parameter's type on its
/// [`ParamAttrs`] (`optional`, `omittable`, `either_noun`) and reject the
/// shapes the codegen cannot serve, now that the type is known. Shared by the
/// standalone-fn parser and [`finalize_method_param_attrs`] so the two cannot
/// classify a type differently. A no-op for other parameters.
///
/// Accepted, outermost layer first: an optional `Missing<..>` (#1551), an
/// optional `Option<..>` (#1473), an optional `Either<.., R>`, then the
/// scalar choice type (so `T`, `Option<T>`, `Missing<Option<T>>`,
/// `Either<T, R>`, `Option<Either<T, R>>`, ...). A `several_ok` parameter
/// takes any container (`Vec<T>`, `Box<[T]>`, `&[T]`, `[T; N]`) bare, and
/// only the owned `Vec<T>` / `Box<[T]>` under a layer: `Missing<Vec<T>>`,
/// `Either<Vec<T>, R>` (#1612) and the `Missing` / `Option` stacks over that
/// `Either`, which follow the scalar `Either` rule. A bare
/// `Option<Vec<T>>` stays rejected: its `NULL` already means every choice,
/// while under `Either` it goes to `R`. `has_default` says whether the
/// parameter carries a `default`, which a choice with a `NULL` formal
/// (`Option<..>` without `Missing`) cannot, nor one under `Missing<..>`
/// ([`missing_choice_default_msg`]).
pub(crate) fn classify_choice_param(
    attrs: &mut ParamAttrs,
    param_name: &str,
    ty: &syn::Type,
    has_default: bool,
) -> syn::Result<()> {
    use syn::spanned::Spanned;
    if let Some(first) = attrs.aliases.first() {
        let Some(choices) = attrs.choices.as_deref().filter(|_| !attrs.match_arg) else {
            return Err(syn::Error::new_spanned(
                &first.spelling,
                format!(
                    "`aliases` on parameter `{param_name}` requires literal `choices(...)` without `match_arg`"
                ),
            ));
        };
        crate::choice_aliases::check_aliases(choices, &mut attrs.aliases)?;
    }
    if !attrs.is_choice() {
        if attrs.option.is_some() {
            return Err(syn::Error::new_spanned(
                ty,
                format!(
                    "`option` on parameter `{param_name}` requires `match_arg` or `choices(...)`"
                ),
            ));
        }
        return Ok(());
    }
    if attrs
        .choices
        .as_ref()
        .is_some_and(|choices| choices.iter().any(|label| label.contains('\0')))
    {
        return Err(syn::Error::new(
            ty.span(),
            format!("choices for parameter `{param_name}` cannot contain NUL"),
        ));
    }
    let layers = crate::type_inspect::choice_layers(ty);
    if let Some(layer) = crate::type_inspect::choice_layer_name(layers.value) {
        return Err(syn::Error::new(
            ty.span(),
            format!(
                "match_arg/choices parameter `{param_name}` has `{layer}<..>` in an unsupported \
                 position; the wrappers go outermost first as `Missing<Option<Either<T, R>>>` \
                 (each one optional, the choice type `T` on the left of `Either`)"
            ),
        ));
    }
    if attrs.several_ok {
        let either = layers.either_right.is_some();
        // Under `Either`, `NULL` goes to the `R` arm, so `Option<Either<Vec<T>, R>>`
        // has a `None` of its own; a bare `Option<Vec<T>>` does not.
        if let Some(spelling) = layers.nullable
            && !either
        {
            return Err(syn::Error::new(
                ty.span(),
                format!(
                    "several_ok parameter `{param_name}` cannot be `{}<..>`; an omitted \
                     argument and NULL both select every choice. Use `Missing<Vec<T>>` to \
                     tell an omitted argument apart",
                    spelling.name()
                ),
            ));
        }
        if !is_vector_like_type(layers.value) {
            // Under `Missing` / `Either` only the owned containers decode.
            let containers = if layers.missing || either {
                "`Vec<T>` or `Box<[T]>`"
            } else {
                "`Vec<T>`, `Box<[T]>`, `&[T]`, or `[T; N]`"
            };
            return Err(syn::Error::new(
                ty.span(),
                format!(
                    "several_ok requires a vector type on parameter `{param_name}`; \
                     several_ok enables multi-value match.arg which returns a character vector. \
                     Use {containers} instead of a scalar type"
                ),
            ));
        }
        let owned = matches!(
            crate::classify_several_ok_container(layers.value),
            Some((
                crate::SeveralOkContainer::Vec | crate::SeveralOkContainer::BoxedSlice,
                _
            ))
        );
        if either && !owned {
            return Err(syn::Error::new(
                ty.span(),
                format!(
                    "several_ok parameter `{param_name}` can take another kind of value only \
                     as `Either<Vec<T>, R>` or `Either<Box<[T]>, R>`"
                ),
            ));
        }
        if layers.missing && !owned {
            return Err(syn::Error::new(
                ty.span(),
                format!(
                    "several_ok parameter `{param_name}` can be omittable only as \
                     `Missing<Vec<T>>` or `Missing<Box<[T]>>`"
                ),
            ));
        }
    }
    // A `NULL` formal (`Option<..>` without `Missing`) makes a `default`
    // meaningless, for a scalar choice and for `Option<Either<Vec<T>, R>>`.
    if let Some(spelling) = layers.nullable
        && !layers.missing
        && has_default
    {
        return Err(syn::Error::new(
            ty.span(),
            optional_choice_default_msg(param_name, spelling.name()),
        ));
    }
    if layers.missing && has_default {
        return Err(syn::Error::new(
            ty.span(),
            missing_choice_default_msg(param_name),
        ));
    }
    attrs.optional = layers.nullable.is_some();
    attrs.omittable = layers.missing;
    attrs.either_noun = layers.either_right.map(crate::type_inspect::r_value_noun);
    Ok(())
}

/// The entries of `per_param` in the order their parameters appear in
/// `inputs`. Code that emits one line or item per parameter walks this, never
/// the map itself: a `HashMap`'s order differs between maps and between
/// compiler runs, so the generated R wrapper (and the Rust items) would too.
pub(crate) fn per_param_in_signature_order<'a>(
    inputs: &'a syn::punctuated::Punctuated<syn::FnArg, syn::Token![,]>,
    per_param: &'a std::collections::HashMap<String, ParamAttrs>,
) -> impl Iterator<Item = (&'a String, &'a ParamAttrs)> {
    inputs.iter().filter_map(|arg| {
        let syn::FnArg::Typed(pt) = arg else {
            return None;
        };
        let syn::Pat::Ident(pat_ident) = pt.pat.as_ref() else {
            return None;
        };
        per_param.get_key_value(&crate::naming::ident_name(&pat_ident.ident))
    })
}

/// The option of each choice parameter that has one, in signature order,
/// keyed by the R name its guards and choice check use. The guards read the
/// option of a parameter they have a block for
/// ([`crate::r_preconditions::PreconditionOutput::guards_with_options`]).
pub(crate) fn choice_options(
    inputs: &syn::punctuated::Punctuated<syn::FnArg, syn::Token![,]>,
    per_param: &std::collections::HashMap<String, ParamAttrs>,
    formals: &crate::r_wrapper_builder::Formals,
) -> Vec<(String, String)> {
    per_param_in_signature_order(inputs, per_param)
        .filter_map(|(name, attrs)| Some((formals.of(name), attrs.option.clone()?)))
        .collect()
}

/// The non-empty [`ParamAttrs::checks`] of `per_param` (keyed by Rust name),
/// re-keyed by R formal ([`crate::r_wrapper_builder::Formals::of`]) for
/// [`crate::r_preconditions::PreconditionOptions::explicit`].
pub(crate) fn explicit_checks_by_r_name(
    per_param: &std::collections::HashMap<String, ParamAttrs>,
) -> std::collections::HashMap<String, crate::r_preconditions::ExplicitChecks> {
    let formals = crate::r_wrapper_builder::Formals::from_param_attrs(per_param);
    per_param
        .iter()
        .filter(|(_, a)| !a.checks.is_empty())
        .map(|(name, a)| (formals.of(name), a.checks.clone()))
        .collect()
}

/// The generated `@param` text of an undocumented `Missing<..>` parameter
/// with a formal default (#2161): the default only shows in the usage line,
/// and an omitted argument still reaches Rust as `Missing::Absent`.
pub(crate) const MISSING_DEFAULT_PARAM_DOC: &str =
    "Omitting the argument means the function's own handling.";

/// R formal → [`MISSING_DEFAULT_PARAM_DOC`] for each `Missing<..>` parameter
/// of `inputs` that has a formal default in `defaults` (keyed by Rust name,
/// as the per-parameter options are) and is no choice parameter of
/// `per_param`, whose own line names the choices. The key is the formal
/// `formals` gives the parameter, a declared `r_name` included (#1842).
/// `Missing<Quoted>` / `Missing<Quosure>` count too: their default is never
/// evaluated either.
pub(crate) fn missing_default_param_docs(
    inputs: &syn::punctuated::Punctuated<syn::FnArg, syn::Token![,]>,
    per_param: &std::collections::HashMap<String, ParamAttrs>,
    defaults: &std::collections::HashMap<String, String>,
    formals: &crate::r_wrapper_builder::Formals,
) -> std::collections::HashMap<String, String> {
    inputs
        .iter()
        .filter_map(|arg| {
            let syn::FnArg::Typed(pt) = arg else {
                return None;
            };
            let syn::Pat::Ident(pat_ident) = pt.pat.as_ref() else {
                return None;
            };
            let rust_name = crate::naming::ident_name(&pat_ident.ident);
            if !is_missing_type(pt.ty.as_ref())
                || per_param.get(&rust_name).is_some_and(ParamAttrs::is_choice)
            {
                return None;
            }
            defaults.contains_key(&rust_name).then(|| {
                (
                    formals.of(&rust_name),
                    MISSING_DEFAULT_PARAM_DOC.to_string(),
                )
            })
        })
        .collect()
}

/// The R formals of the parameters of `per_param` (keyed by Rust name) whose
/// wrapper reads a value `identical()` to the formal as omitted
/// ([`ParamAttrs::reads_formal_as_absent`], #2152). For
/// [`crate::r_wrapper_builder::RArgumentBuilder::with_absent_formals`].
pub(crate) fn absent_formals_by_r_name(
    per_param: &std::collections::HashMap<String, ParamAttrs>,
) -> std::collections::HashSet<String> {
    let formals = crate::r_wrapper_builder::Formals::from_param_attrs(per_param);
    per_param
        .iter()
        .filter(|(_, a)| a.reads_formal_as_absent())
        .map(|(name, _)| formals.of(name))
        .collect()
}

/// Check a reference that converts through its own converter
/// ([`ParamAttrs::convert`]). Receivers and `Self` parameters retain the trait
/// ABI's external-owner protocol. `conflicting` is a choice list or `strict`
/// on an impl whose trait declaration selected the converter.
fn validate_convert_param(ty: &syn::Type, conflicting: bool) -> syn::Result<()> {
    let reference = crate::externalptr_args::conversion_reference(ty).ok_or_else(|| {
        syn::Error::new_spanned(
            ty,
            "`coerce` on the trait declaration's parameter requires `&T`, `&mut T`, or an \
             Option or Nullable of either",
        )
    })?;
    if matches!(reference.elem.as_ref(), syn::Type::Path(p) if p.path.is_ident("Self")) {
        return Err(syn::Error::new_spanned(
            ty,
            "`coerce` cannot override how a `Self` argument is borrowed",
        ));
    }
    if let Some(lifetime) = crate::type_inspect::static_lifetime(ty) {
        return Err(syn::Error::new_spanned(
            lifetime,
            "`coerce` on a reference borrows only for the call; remove the `'static` lifetime",
        ));
    }
    if conflicting {
        return Err(syn::Error::new_spanned(
            ty,
            "`coerce` on a reference cannot be combined with strict, match_arg, or choices on \
             the same parameter",
        ));
    }
    Ok(())
}

/// Check the capture shape and reject options which could force a promise.
/// Method defaults arrive separately from the other parameter attributes.
/// Return true for a capture, so the standalone seed check can skip it.
pub(crate) fn check_unevaluated_param(
    pt: &syn::PatType,
    attrs: Option<&ParamAttrs>,
    method_default: bool,
) -> syn::Result<bool> {
    let Some(param) = crate::type_inspect::unevaluated_param(&pt.ty) else {
        if crate::type_inspect::mentions_unevaluated_marker(&pt.ty) {
            return Err(syn::Error::new_spanned(
                &pt.ty,
                "`Quoted` / `Quosure` must be the parameter's whole type, or the type \
                 argument of `Missing<..>`: the wrapper passes the argument unevaluated \
                 only for those shapes",
            ));
        }
        return Ok(false);
    };
    let marker = param.kind.name();
    // `r_name` only names the argument (#1842), so it applies.
    if (method_default && !param.optional)
        || attrs.is_some_and(|attrs| !attrs.leaves_argument_unforced(param.optional))
    {
        let hint = if param.optional {
            format!(
                "`Missing<{marker}>` takes `default` alone, which only writes the \
                 formal and is never evaluated"
            )
        } else {
            format!("Use `Missing<{marker}>` for an optional argument")
        };
        return Err(syn::Error::new_spanned(
            pt,
            format!(
                "per-parameter options (`coerce`, `match_arg`, `choices`, `several_ok`, \
                 `default`, `no_na`, `inherits`, `not_inherits`, `range`, `finite`, \
                 `preconditions`) do not \
                 apply to a `{marker}` parameter: the wrapper passes the argument \
                 unevaluated, and each of them would force it (`r_name`, which only \
                 names it, does apply). {hint}"
            ),
        ));
    }
    Ok(true)
}

/// Check an impl or trait method's per-parameter attributes against its
/// signature, now that it is known. Every parameter a method-level
/// `match_arg(...)` / `choices(...)` / `no_default(...)` / `inherits(...)` /
/// `not_inherits(...)` / `no_na(...)` / `preconditions(...)` /
/// `no_preconditions(...)` / `r_name(...)` names must exist (a typo would
/// otherwise drop the option without a word); then an `r_name` is refused on
/// the `&Dots` parameter, whose formal is `...`, a `no_default(p)` on a parameter
/// that is no choice or has a default ([`no_default_conflict`]), the
/// choice parameters are classified (see [`classify_choice_param`]), a class
/// in both `inherits` and `not_inherits` is refused
/// ([`crate::r_preconditions::ExplicitChecks::class_conflict`]), and each
/// parameter's own precondition decision is checked
/// ([`check_param_preconditions`]). The standalone-fn path does the same
/// while parsing; this is the twin for method-level attributes, whose
/// parameter names arrive before the types. The inherent-impl and trait-impl
/// parsers both call it, so they reject an unknown name the same way.
/// `inputs` has the parameter markers peeled; `markers` are the ones peeled
/// (empty on a trait impl, whose signature is the trait's). `span` is where
/// the errors point: the first such attribute, else the method name.
pub(crate) fn finalize_method_param_attrs(
    per_param: &mut std::collections::HashMap<String, ParamAttrs>,
    inputs: &syn::punctuated::Punctuated<syn::FnArg, syn::Token![,]>,
    markers: &[(String, Vec<crate::type_inspect::ParamMarker>)],
    defaults: &std::collections::HashMap<String, String>,
    coerce_all: bool,
    span: proc_macro2::Span,
) -> syn::Result<()> {
    let sig_names: std::collections::HashSet<String> = inputs
        .iter()
        .filter_map(|arg| match arg {
            syn::FnArg::Typed(pt) => match pt.pat.as_ref() {
                syn::Pat::Ident(pat_ident) => Some(crate::naming::ident_name(&pat_ident.ident)),
                _ => None,
            },
            syn::FnArg::Receiver(_) => None,
        })
        .collect();
    let mut unknown: Vec<&String> = per_param
        .iter()
        .filter(|(name, a)| {
            (a.conversion.is_set()
                || a.match_arg
                || a.choices.is_some()
                || a.no_default
                || a.option.is_some()
                || !a.aliases.is_empty()
                || !a.checks.is_empty()
                || a.limits.is_set()
                || a.preconditions.is_some())
                && !sig_names.contains(name.as_str())
        })
        .map(|(name, _)| name)
        .collect();
    unknown.sort();
    if let Some(first) = unknown.first() {
        if per_param[*first].conversion.is_set() {
            return Err(syn::Error::new(
                span,
                format!("conversion policy references non-existent parameter `{first}`"),
            ));
        }
        if let Some(alias) = per_param[*first].aliases.first() {
            return Err(syn::Error::new_spanned(
                &alias.spelling,
                format!("aliases references non-existent parameter `{first}`"),
            ));
        }
        if per_param[*first].option.is_some() {
            return Err(syn::Error::new(
                span,
                format!("option references non-existent parameter `{first}`"),
            ));
        }
        return Err(syn::Error::new(
            span,
            format!(
                "match_arg/choices/no_default/inherits/not_inherits/no_na/range/finite/(no_)preconditions \
                 references non-existent parameter `{first}`"
            ),
        ));
    }
    let mut unknown_formals: Vec<(&String, &syn::LitStr)> = per_param
        .iter()
        .filter(|(name, _)| !sig_names.contains(name.as_str()))
        .filter_map(|(name, a)| Some((name, a.formal.as_ref()?)))
        .collect();
    unknown_formals.sort_by_key(|(name, _)| *name);
    if let Some((name, formal)) = unknown_formals.first() {
        return Err(syn::Error::new(
            formal.span(),
            format!(
                "`r_name({name} = {:?})` names a parameter this method doesn't have: there is \
                 no `{name}`",
                formal.value()
            ),
        ));
    }
    // An `NArgs` parameter (#1860) takes no option: the method-level forms
    // name it like any parameter, and the wrapper, which never makes it a
    // formal, would silently drop them.
    check_nargs_params(inputs, |name| {
        per_param.contains_key(name) || defaults.contains_key(name)
    })?;
    // Nor does a `LazyDots` parameter (#1892), R's `...` passed unforced.
    check_lazy_dots_params(inputs, |name| {
        per_param.contains_key(name) || defaults.contains_key(name)
    })?;
    for arg in inputs {
        let syn::FnArg::Typed(pt) = arg else {
            continue;
        };
        let syn::Pat::Ident(pat_ident) = pt.pat.as_ref() else {
            continue;
        };
        let name = crate::naming::ident_name(&pat_ident.ident);
        check_unevaluated_param(pt, per_param.get(&name), defaults.contains_key(&name))?;
        let Some(attrs) = per_param.get_mut(&name) else {
            continue;
        };
        if let Some(formal) = &attrs.formal
            && is_dots_type(pt.ty.as_ref())
        {
            return Err(dots_formal_error(formal, &name));
        }
        let policy = attrs.conversion;
        policy.validate_strict(&pt.ty, attrs.is_choice())?;
        if policy.explicit_coerce() {
            if attrs.is_choice() {
                return Err(syn::Error::new_spanned(
                    pt,
                    "cannot combine `coerce` with `match_arg` or `choices` on one parameter",
                ));
            }
            if crate::externalptr_args::coerce_selects_converter(&pt.ty) {
                attrs.convert = true;
            } else if CoercionMapping::from_type(&pt.ty).is_none() {
                return Err(unmapped_coerce_error(pt, &name));
            }
        }
        if attrs.convert {
            validate_convert_param(&pt.ty, policy.explicit_strict() || attrs.is_choice())?;
        }
        let has_default = attrs.default.is_some() || defaults.contains_key(&name);
        if attrs.no_default
            && let Some(msg) = no_default_conflict(&name, attrs.is_choice(), has_default, true)
        {
            return Err(syn::Error::new(span, msg));
        }
        classify_choice_param(attrs, &name, pt.ty.as_ref(), has_default)?;
        if let Some(msg) = attrs.checks.class_conflict(&name) {
            return Err(syn::Error::new(span, msg));
        }
        let param_markers = markers
            .iter()
            .find(|(n, _)| *n == name)
            .map_or(&[][..], |(_, m)| m.as_slice());
        check_param_preconditions(attrs, param_markers, &name, &pt.ty, true, coerce_all)?;
    }
    Ok(())
}

/// A `default` on a choice parameter under `Missing<..>` (#2161). An omitted
/// argument reaches Rust as `Missing::Absent`, so the default would pick no
/// choice; on a `choices(...)` list it would also replace the formal, the
/// choice vector that [`ParamAttrs::reads_formal_as_absent`] compares a supplied value
/// with (#2152).
fn missing_choice_default_msg(param_name: &str) -> String {
    format!(
        "`Missing<..>` parameter `{param_name}` with match_arg/choices cannot have a default; \
         an omitted argument reaches Rust as `Missing::Absent`, so a default picks no choice, \
         and the formal already shows the choices. Drop the `Missing` to make a choice the \
         default, or drop the default"
    )
}

/// The refusal of a `default` on a choice parameter under `Option<..>` (or
/// `Nullable<..>`, `layer`) without `Missing`.
fn optional_choice_default_msg(param_name: &str, layer: &str) -> String {
    format!(
        "`{layer}<T>` parameter `{param_name}` with match_arg/choices cannot have a default; \
         its R formal defaults to NULL, which means no choice. Drop the `{layer}` to make a \
         choice the default, or drop the default"
    )
}

/// Parses a Rust `fn` item from a token stream, performing all normalizations
/// required by the `#[miniextendr]` codegen pipeline.
///
/// # Normalizations performed
///
/// 1. **Variadic (`...`) rewriting**: Replaces Rust variadic syntax with a typed
///    `&miniextendr_api::dots::Dots` parameter. Named dots (`my_dots: ...`) preserve
///    the user's identifier; `_: ...` becomes `__miniextendr_dots`.
/// 2. **Wildcard pattern renaming**: `_` parameter patterns become `__unused0`,
///    `__unused1`, etc., so they can be passed by name to the C wrapper.
/// 3. **Destructuring expansion**: Tuple/struct destructuring patterns are replaced
///    with synthetic identifiers (`__param_0`, ...) and a `let` binding is prepended
///    to the function body.
/// 4. **Per-parameter attribute consumption**: `#[miniextendr(coerce)]`,
///    `#[miniextendr(match_arg)]`, `#[miniextendr(default = "...")]`, and
///    `#[miniextendr(choices(...))]` are consumed from parameters and recorded in
///    the corresponding `per_param_*` fields.
/// 5. **Validation**: Rejects `#[export_name]` on non-extern functions, rejects
///    unsupported parameter patterns, and validates that defaults reference existing
///    parameter names.
impl MiniextendrFunctionParsed {
    pub(crate) fn from_item(mut item: syn::ItemFn, coerce_all: bool) -> syn::Result<Self> {
        use syn::spanned::Spanned;

        // dots support: replace `...` with `&Dots` (the dots parameter itself
        // is found by type once wildcard patterns have their names).
        rewrite_variadic_dots(&mut item.sig)?;

        // Reject #[export_name] for regular functions (not extern "C-unwind").
        // For extern functions, #[export_name] can be used as an alternative to #[no_mangle].
        let is_extern = item.sig.abi.is_some();
        if !is_extern {
            require_safe_wrapper(&item.sig, "drop `#[miniextendr]`")?;
            for attr in &item.attrs {
                if attr.path().is_ident("export_name") {
                    return Err(syn::Error::new_spanned(
                        attr,
                        "#[export_name] is not supported with #[miniextendr] on regular functions; \
                         use `#[miniextendr(c_symbol = \"...\")]` to customize the C symbol name. \
                         For extern \"C-unwind\" functions, #[export_name] is allowed.",
                    ));
                }
            }
        }

        // Transform `_` wildcard patterns to synthetic identifiers, and consume
        // per-parameter `#[miniextendr(coerce)]`, `#[miniextendr(default = "...")]`,
        // and `#[miniextendr(choices(...))]` attributes.
        let mut per_param: std::collections::HashMap<String, ParamAttrs> =
            std::collections::HashMap::new();
        let mut per_param_default_spans: std::collections::HashMap<String, proc_macro2::Span> =
            std::collections::HashMap::new();
        let mut unused_counter = 0usize;
        let mut pattern_destructures: Vec<(Box<syn::Pat>, syn::Ident)> = Vec::new();
        let mut param_markers: Vec<(String, Vec<crate::type_inspect::ParamMarker>)> = Vec::new();
        let mut inputs = syn::punctuated::Punctuated::new();
        for arg in &mut item.sig.inputs {
            let syn::FnArg::Typed(pat_type) = arg else {
                // Self parameters are not allowed in standalone functions.
                // Users should use #[miniextendr(env|r6|s3|s4|s7)] on impl blocks instead.
                // The error is raised in lib.rs c_wrapper_inputs generation.
                inputs.push(arg.clone());
                continue;
            };

            let options = parameter_options(&pat_type.attrs)?;
            pat_type.attrs.retain(|a| !a.path().is_ident("miniextendr"));

            if is_extern && !options.aliases.is_empty() {
                return Err(syn::Error::new_spanned(
                    &pat_type.ty,
                    "`aliases` requires a generated R wrapper",
                ));
            }
            if is_extern && options.option.is_some() {
                return Err(syn::Error::new_spanned(
                    &pat_type.ty,
                    "`option` requires a generated R wrapper",
                ));
            }
            if is_extern && options.limits.is_set() {
                return Err(syn::Error::new_spanned(
                    &pat_type.ty,
                    "`range` and `finite` require a generated wrapper",
                ));
            }
            // Parameter markers (`Checked<T>` / `Unchecked<T>`, #1566): the
            // parameter converts as the inner type, which every check below
            // and every R-side consumer sees; the item keeps the marker, and
            // the C wrapper wraps the converted value before the call.
            let (markers, inner_ty) =
                crate::type_inspect::peel_param_markers(pat_type.ty.as_ref())?;
            if is_extern && let Some(marker) = markers.first() {
                return Err(syn::Error::new_spanned(
                    &pat_type.ty,
                    format!(
                        "`{}<T>` on an `extern \"C-unwind\"` function: it takes the R values \
                         as they are, with no generated conversion to unwrap the marker; take \
                         the inner type",
                        marker.name()
                    ),
                ));
            }
            let convert = options.conversion.explicit_coerce()
                && crate::externalptr_args::coerce_selects_converter(&inner_ty);
            if is_extern && convert {
                return Err(syn::Error::new_spanned(
                    &pat_type.ty,
                    "`coerce` on a reference requires a generated wrapper; remove \
                     `extern \"C-unwind\"`",
                ));
            }
            // `NArgs` (#1860) is filled by the generated R wrapper, which an
            // extern function does not have.
            if is_extern && crate::type_inspect::is_nargs_marker(&inner_ty) {
                return Err(syn::Error::new_spanned(
                    &pat_type.ty,
                    "`NArgs` on an `extern \"C-unwind\"` function: the generated R wrapper \
                     passes `nargs()` for it, and an extern function has none (`.Call()` reaches \
                     it directly). Drop the `extern \"C-unwind\"` to let the macro generate the \
                     wrapper, or take a `SEXP` and pass the count yourself",
                ));
            }

            // Validate type-based constraints (Missing nesting, Missing<Dots>)
            validate_param_type(&inner_ty, pat_type.ty.span())?;

            // Resolve the Rust parameter name — either the user's identifier,
            // or a synthesized one for wildcard / destructuring patterns.
            let param_name: String = match pat_type.pat.as_ref() {
                syn::Pat::Ident(pat_ident) => crate::naming::ident_name(&pat_ident.ident),
                syn::Pat::Wild(_) => {
                    let synthetic_name = format!("__unused{}", unused_counter);
                    unused_counter += 1;
                    let synthetic_ident = syn::Ident::new(&synthetic_name, pat_type.pat.span());
                    *pat_type.pat = syn::Pat::Ident(syn::PatIdent {
                        attrs: vec![],
                        by_ref: None,
                        mutability: None,
                        ident: synthetic_ident,
                        subpat: None,
                    });
                    synthetic_name
                }
                syn::Pat::Tuple(_) | syn::Pat::TupleStruct(_) | syn::Pat::Struct(_) => {
                    let synthetic_name = format!("__param_{}", unused_counter);
                    unused_counter += 1;
                    let synthetic_ident = syn::Ident::new(&synthetic_name, pat_type.pat.span());
                    let original_pat = pat_type.pat.clone();
                    *pat_type.pat = syn::Pat::Ident(syn::PatIdent {
                        attrs: vec![],
                        by_ref: None,
                        mutability: None,
                        ident: synthetic_ident.clone(),
                        subpat: None,
                    });
                    pattern_destructures.push((original_pat, synthetic_ident));
                    synthetic_name
                }
                _ => {
                    return Err(syn::Error::new(
                        pat_type.pat.span(),
                        "miniextendr parameters must be identifiers or destructuring patterns (tuple, struct)",
                    ));
                }
            };
            if !markers.is_empty() || options.has_wrapper_options() {
                if let Some((_, span)) = &options.default_value {
                    per_param_default_spans.insert(param_name.clone(), *span);
                }
                let mut entry = options.into_param_attrs();
                entry.merge_markers(&markers, &param_name, false, &pat_type.ty)?;
                validate_per_param_attr_conflicts(
                    &entry,
                    &param_name,
                    is_dots_type(&inner_ty),
                    &inner_ty,
                    pat_type.ty.span(),
                )?;
                if convert {
                    entry.convert = true;
                    validate_convert_param(&inner_ty, false)?;
                }
                let has_default = entry.default.is_some();
                classify_choice_param(&mut entry, &param_name, &inner_ty, has_default)?;
                check_param_preconditions(
                    &entry,
                    &markers,
                    &param_name,
                    &inner_ty,
                    false,
                    coerce_all,
                )?;
                per_param.insert(param_name.clone(), entry);
            }
            // Reuse the type we validated. The Rust item keeps the marked type.
            inputs.push(syn::FnArg::Typed(syn::PatType {
                attrs: pat_type.attrs.clone(),
                pat: pat_type.pat.clone(),
                colon_token: pat_type.colon_token,
                ty: Box::new(inner_ty.into_owned()),
            }));
            if !markers.is_empty() {
                param_markers.push((param_name, markers));
            }
        }

        // Insert destructuring let-bindings for pattern parameters at the start of the function body
        for (pat, ident) in pattern_destructures.iter().rev() {
            item.block.stmts.insert(
                0,
                syn::parse_quote! {
                    let #pat = #ident;
                },
            );
        }

        // Validate: all defaults reference existing parameters
        let param_names: std::collections::HashSet<String> = item
            .sig
            .inputs
            .iter()
            .filter_map(|input| {
                if let syn::FnArg::Typed(pat_type) = input
                    && let syn::Pat::Ident(pat_ident) = pat_type.pat.as_ref()
                {
                    Some(crate::naming::ident_name(&pat_ident.ident))
                } else {
                    None
                }
            })
            .collect();

        let mut invalid_params: Vec<String> = per_param
            .iter()
            .filter_map(|(name, attrs)| {
                if attrs.default.is_some() && !param_names.contains(name) {
                    Some(name.clone())
                } else {
                    None
                }
            })
            .collect();
        invalid_params.sort();

        if !invalid_params.is_empty() {
            // Use the span of the first invalid param's attribute for the error
            let error_span = invalid_params
                .first()
                .and_then(|p| per_param_default_spans.get(p).copied())
                .unwrap_or_else(|| item.sig.ident.span());
            return Err(syn::Error::new(
                error_span,
                format!(
                    "default attribute(s) reference non-existent parameter(s): {}",
                    invalid_params.join(", ")
                ),
            ));
        }

        let dots = find_dots_param(&item.sig.inputs)?;
        crate::r_wrapper_builder::check_r_formals(
            &item.sig.inputs,
            &crate::r_wrapper_builder::Formals::from_param_attrs(&per_param),
            &[],
        )?;
        if item.sig.inputs.trailing_punct() {
            inputs.push_punct(Default::default());
        }

        Ok(Self {
            item,
            inputs,
            param_markers,
            dots,
            per_param,
        })
    }
}

#[cfg(test)]
impl syn::parse::Parse for MiniextendrFunctionParsed {
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        Self::from_item(input.parse()?, cfg!(feature = "coerce-default"))
    }
}

/// Accessors and codegen helpers for [`MiniextendrFunctionParsed`].
///
/// Accessors are split into two groups:
/// - **Parsed metadata**: dots, coerce, match_arg, choices, and defaults from
///   per-parameter `#[miniextendr(...)]` attributes.
/// - **Signature components**: attrs, vis, abi, ident, generics, inputs, output
///   from the normalized `syn::ItemFn`.
///
/// Codegen helpers produce identifiers and perform mutations needed by the
/// `#[miniextendr]` expansion pipeline.
impl MiniextendrFunctionParsed {
    // region: Accessors for parsed metadata

    /// Whether the function takes `...`: Rust `...` or an explicit `&Dots`
    /// parameter, at any position.
    pub(crate) fn has_dots(&self) -> bool {
        self.dots.is_some()
    }

    /// The Rust binding of the dots: the user's name (`args: ...`,
    /// `rest: &Dots`), or `__miniextendr_dots` for `_: ...`.
    pub(crate) fn dots_ident(&self) -> Option<&syn::Ident> {
        self.dots.as_ref()
    }

    /// Check if a parameter is the dots (`...`) param, whose R formal is `...`.
    pub(crate) fn is_dots_param(&self, ident: &syn::Ident) -> bool {
        self.dots_ident() == Some(ident)
    }

    /// Whether a parameter carried any per-parameter `#[miniextendr(...)]`
    /// option. A `Call` / `CallerCall` marker (#1566) is bound from the call
    /// slot, not from an R argument, so none of them apply to it.
    pub(crate) fn has_param_attrs(&self, param_name: &str) -> bool {
        self.per_param.contains_key(param_name)
    }

    /// Check if a parameter name had `#[miniextendr(coerce)]` attribute.
    pub(crate) fn has_coerce_attr(&self, param_name: &str) -> bool {
        self.per_param
            .get(param_name)
            .is_some_and(|a| a.conversion.explicit_coerce())
    }

    /// Check if a parameter name had `#[miniextendr(match_arg)]` attribute.
    pub(crate) fn has_match_arg_attr(&self, param_name: &str) -> bool {
        self.per_param.get(param_name).is_some_and(|a| a.match_arg)
    }

    /// Iterator over parameter names annotated with `#[miniextendr(match_arg)]`,
    /// in signature order.
    pub(crate) fn match_arg_params(&self) -> impl Iterator<Item = &String> {
        per_param_in_signature_order(&self.item.sig.inputs, &self.per_param)
            .filter_map(|(name, a)| if a.match_arg { Some(name) } else { None })
    }

    /// Iterator over parameter names annotated with `#[miniextendr(choices(…))]`,
    /// together with their choice lists, in signature order.
    pub(crate) fn choices_params(&self) -> impl Iterator<Item = (&String, &Vec<String>)> {
        per_param_in_signature_order(&self.item.sig.inputs, &self.per_param)
            .filter_map(|(name, a)| a.choices.as_ref().map(|c| (name, c)))
    }

    /// Check if a parameter has `several_ok` (multi-value match.arg).
    pub(crate) fn has_several_ok(&self, param_name: &str) -> bool {
        self.per_param.get(param_name).is_some_and(|a| a.several_ok)
    }

    /// The per-parameter attribute state of `param_name`, if it carried any
    /// `#[miniextendr(...)]` option. Choice parameters read their layers
    /// (`Option` / `Missing`, #1473 / #1551) from here.
    pub(crate) fn param_attrs(&self, param_name: &str) -> Option<&ParamAttrs> {
        self.per_param.get(param_name)
    }

    /// The R formal of each parameter (#1842), from the declared
    /// `r_name = ".."` options.
    pub(crate) fn formals(&self) -> crate::r_wrapper_builder::Formals {
        crate::r_wrapper_builder::Formals::from_param_attrs(&self.per_param)
    }

    /// The R formals of the parameters that read a value `identical()` to
    /// their formal as omitted (see [`absent_formals_by_r_name`]).
    pub(crate) fn absent_formals(&self) -> std::collections::HashSet<String> {
        absent_formals_by_r_name(&self.per_param)
    }

    /// The generated `@param` text of each `Missing<..>` parameter with a
    /// default, keyed by R formal (see [`missing_default_param_docs`]).
    pub(crate) fn missing_default_param_docs(&self) -> std::collections::HashMap<String, String> {
        missing_default_param_docs(
            &self.item.sig.inputs,
            &self.per_param,
            &self.param_defaults(),
            &self.formals(),
        )
    }

    pub(crate) fn choice_options(&self) -> Vec<(String, String)> {
        choice_options(&self.item.sig.inputs, &self.per_param, &self.formals())
    }

    /// The `inherits` / `not_inherits` / `no_na` checks of every parameter,
    /// keyed by R name (see [`explicit_checks_by_r_name`]).
    pub(crate) fn explicit_checks(
        &self,
    ) -> std::collections::HashMap<String, crate::r_preconditions::ExplicitChecks> {
        explicit_checks_by_r_name(&self.per_param)
    }

    /// R names of the `match_arg` and `choices(...)` parameters, whose
    /// type-derived preconditions are skipped because `match.arg()` already
    /// validates them. The method paths build the same set.
    pub(crate) fn precondition_skip_params(&self) -> std::collections::HashSet<String> {
        crate::r_class_formatter::match_arg_skip_set(&self.per_param)
    }

    /// Returns all parameter defaults as an owned map from Rust parameter
    /// name to default value string (the raw R expression used in the wrapper
    /// formals, e.g. `"NULL"`, `"TRUE"`, `"\"Safe\""`). The R wrapper keys
    /// them by formal ([`crate::r_wrapper_builder::Formals::rekey`]), so a
    /// default on `_seed` is the formal `seed`'s.
    pub(crate) fn param_defaults(&self) -> std::collections::HashMap<String, String> {
        self.per_param
            .iter()
            .filter_map(|(name, a)| a.default.as_ref().map(|d| (name.clone(), d.clone())))
            .collect()
    }
    // endregion

    // region: Accessors for signature components

    /// Original attributes on the function item (doc comments, cfgs, etc.).
    pub(crate) fn attrs(&self) -> &[syn::Attribute] {
        &self.item.attrs
    }

    /// Visibility of the function (`pub`, `pub(crate)`, or private).
    pub(crate) fn vis(&self) -> &syn::Visibility {
        &self.item.vis
    }

    /// Explicit ABI, if the function was declared `extern "C-unwind"`.
    pub(crate) fn abi(&self) -> Option<&syn::Abi> {
        self.item.sig.abi.as_ref()
    }

    /// Function identifier after normalization.
    pub(crate) fn ident(&self) -> &syn::Ident {
        &self.item.sig.ident
    }

    /// Generic parameters on the function signature.
    pub(crate) fn generics(&self) -> &syn::Generics {
        &self.item.sig.generics
    }

    /// Function inputs after normalization (dots rewritten, wildcards
    /// renamed), with the parameter markers peeled (see [`Self::param_markers`]).
    pub(crate) fn inputs(&self) -> &syn::punctuated::Punctuated<syn::FnArg, syn::Token![,]> {
        &self.inputs
    }

    /// The `Checked<T>` / `Unchecked<T>` markers peeled off the parameters
    /// (Rust name → markers, outermost first), in signature order.
    pub(crate) fn param_markers(&self) -> &[(String, Vec<crate::type_inspect::ParamMarker>)] {
        &self.param_markers
    }

    /// Function return type.
    pub(crate) fn output(&self) -> &syn::ReturnType {
        &self.item.sig.output
    }

    /// The normalized function item (with original doc comments).
    pub(crate) fn item(&self) -> &syn::ItemFn {
        &self.item
    }

    /// The normalized function item with roxygen tags stripped from doc comments.
    ///
    /// This is used for emitting the Rust function without R-specific documentation
    /// tags (e.g., `@param`, `@examples`) that don't belong in rustdoc.
    pub(crate) fn item_without_roxygen(&self) -> syn::ItemFn {
        let mut item = self.item.clone();
        item.attrs = crate::roxygen::strip_roxygen_from_attrs(&item.attrs);
        allow_interface_lints(&mut item.attrs, &item.sig);
        item
    }
    // endregion

    // region: Codegen helpers

    /// Returns `true` if this function needs an internal C wrapper (`C_<crate>_<name>` function).
    ///
    /// Rust-ABI functions (no explicit `extern`) need a generated `extern "C-unwind"` wrapper
    /// that handles SEXP conversion and error propagation. Functions already declared as
    /// `extern "C-unwind"` are passed through directly without wrapping.
    pub(crate) fn uses_internal_c_wrapper(&self) -> bool {
        self.abi().is_none()
    }

    /// Returns the identifier for the generated `const &str` holding the R wrapper code.
    ///
    /// The R wrapper is a string constant containing the R function definition that
    /// calls `.Call(C_<crate>_<name>, ...)`. It is collected via linkme distributed slices to
    /// produce the `R/miniextendr-wrappers.R` file.
    pub(crate) fn r_wrapper_const_ident(&self) -> syn::Ident {
        r_wrapper_const_ident_for(self.ident())
    }

    /// Returns the identifier for the C-callable entry point.
    ///
    /// - **Rust ABI functions**: Returns `C_<crate>_<name>` (the generated wrapper
    ///   function, crate-prefixed for webR cross-package symbol uniqueness — #1273).
    /// - **`extern "C-unwind"` functions**: Returns the function's own name, or the
    ///   value from `#[export_name = "..."]` if present. The user owns these symbols,
    ///   including their cross-package uniqueness under webR.
    pub(crate) fn c_wrapper_ident(&self) -> syn::Ident {
        if self.uses_internal_c_wrapper() {
            crate::naming::bare_fn_c_wrapper_ident(self.ident())
        } else {
            // For extern functions, check for #[export_name = "..."]
            self.export_name_ident()
                .unwrap_or_else(|| self.ident().clone())
        }
    }

    /// Extracts the custom symbol name from `#[export_name = "..."]`, if present.
    ///
    /// Only meaningful for `extern "C-unwind"` functions, where `#[export_name]` is
    /// allowed as an alternative to `#[no_mangle]`. Returns `None` if no such attribute exists.
    pub(crate) fn export_name_ident(&self) -> Option<syn::Ident> {
        for attr in &self.item.attrs {
            if attr.path().is_ident("export_name")
                && let syn::Meta::NameValue(meta) = &attr.meta
                && let syn::Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(lit_str),
                    ..
                }) = &meta.value
            {
                return Some(syn::Ident::new(&lit_str.value(), lit_str.span()));
            }
        }
        None
    }

    /// Add `#[inline(never)]` if no `#[inline(...)]` attribute is present.
    /// Only for Rust ABI functions - extern "C-unwind" functions are passed through as-is.
    ///
    /// Preventing inlining ensures:
    /// - Worker-dispatched functions retain a distinct call frame
    /// - Panic handling and unwinding retain the intended boundary
    /// - Stack traces show the actual function name
    pub(crate) fn add_inline_never_if_needed(&mut self) {
        let has_explicit_abi = self.item.sig.abi.is_some();
        let has_inline = self
            .item
            .attrs
            .iter()
            .any(|attr| attr.path().is_ident("inline"));
        if !has_inline && !has_explicit_abi {
            self.item.attrs.push(syn::parse_quote!(#[inline(never)]));
        }
    }
    // endregion
}
// endregion

// region: Attribute parsing

/// Parse the value of a `name = "..."` meta item as a string literal.
///
/// Returns a compile error spanning the offending token when the RHS is not a
/// `&str` literal. `field` is used in the diagnostic (e.g. `"c_symbol"`).
/// `postfix = "..."` must be a non-empty R identifier fragment: it is appended
/// verbatim to the Rust name, so anything outside letters, digits, `_` and `.`
/// would produce an R name that needs backticks.
pub(crate) fn validate_postfix(val: &str, span: &dyn quote::ToTokens) -> syn::Result<()> {
    if val.is_empty() {
        return Err(syn::Error::new_spanned(span, "postfix must not be empty"));
    }
    if !val
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
    {
        return Err(syn::Error::new_spanned(
            span,
            "postfix must be a valid R identifier fragment (letters, digits, `_`, `.`)",
        ));
    }
    Ok(())
}

fn parse_lit_str(nv: &syn::MetaNameValue, field: &str) -> syn::Result<String> {
    match &nv.value {
        syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(lit),
            ..
        }) => Ok(lit.value()),
        syn::Expr::Lit(expr_lit) => Err(syn::Error::new_spanned(
            &expr_lit.lit,
            format!("{field} expects a string literal"),
        )),
        other => Err(syn::Error::new_spanned(
            other,
            format!("{field} expects a string literal"),
        )),
    }
}

/// Comma-separated list of all fn-level boolean flags, for error messages.
///
/// Kept as a single constant so the three "unknown option" error paths (Path,
/// NameValue bool, parenthesized bool) all read from the same list and can't
/// drift.
const FN_BOOL_FLAGS_HELP: &str = "invisible, visible, check_interrupt, coerce, no_coerce, \
     rng, unwrap_in_r, serialize, serde_error, strict, no_strict, \
     preconditions, no_preconditions, internal, noexport, export, call_arg";

/// Comma-separated list of fn-level nested options, for error messages.
const FN_NESTED_OPTIONS_HELP: &str = "`s3(...)`, `lifecycle(...)`, `r_on_exit(...)`, \
     `serde_error(...)`, `rng(seed = ...)`";

/// The error for `internal` next to `noexport`, on a function or an impl block.
pub(crate) const INTERNAL_WITH_NOEXPORT: &str = "`internal` and `noexport` cannot be used \
     together: `internal` already suppresses the export, and keeps the help page out of the \
     package index. Remove `noexport`, or keep `noexport` alone to have no help page.";

/// Parsed arguments for the `#[miniextendr(...)]` attribute on functions.
///
/// This is intentionally a small, "data-only" struct that:
/// - Owns the parsing rules for the attribute
/// - Produces a normalized, easy-to-consume representation for codegen
///
/// # Accepted flags
///
/// - `invisible` / `visible`: control whether the generated R wrapper returns invisibly
/// - `check_interrupt`: insert `R_CheckUserInterrupt()` before calling Rust
/// - `coerce`: enable automatic coercion for supported parameter types
/// - `rng`: enable RNG state management (GetRNGstate/PutRNGstate)
/// - `rng(seed = <param>)`: `rng`, plus the seed contract of `stats::simulate()`
///   in the R wrapper (#2198); `<param>` names the parameter, by its Rust
///   name, whose value goes to `set.seed()`
/// - `unwrap_in_r`: return `Result<T, E>` to R without unwrapping
/// - `prefer = "auto" | "list" | "externalptr" | "vector" | "native" | "lazy"`: prefer a specific `IntoR` path
/// - `no_preconditions` / `preconditions` (bare or `= true/false`): drop or
///   keep the R-side type checks. Without them `TryFromSexp` still raises on
///   bad input, with the same argument-error condition (#1591); the message
///   comes from the conversion. Saves one guard per check.
///   Hot-path opt-in. The last one written wins. A parameter decides for
///   itself first (`Checked<T>` / `Unchecked<T>`, or the per-parameter
///   `#[miniextendr(preconditions)]` / `#[miniextendr(no_preconditions)]`);
///   below the function come the crate's `[package.metadata.miniextendr]
///   preconditions = true | false` and then the `no-preconditions-default`
///   feature (`crate::r_preconditions::resolve_type_checks`).
/// - `call = wrapper | caller | none`: which call the wrapper attributes
///   conditions to (#1566), always as written. `wrapper` (the framework
///   default) passes `.call = sys.call()`; `caller` binds the caller's call
///   first and passes that (internal entry points behind a hand-written R
///   function; needs `noexport` / `internal`); `none` passes no call, so
///   every condition, the argument errors included, has a NULL call (#1851;
///   not with a `Call` / `CallerCall` parameter or `call_arg`). A `Call` /
///   `CallerCall` parameter is the marker spelling of `wrapper` / `caller`,
///   and `[package.metadata.miniextendr] call_attribution` the crate default;
///   see `CallAttribution::resolve`. On an S3 method `wrapper` reports the
///   generic's call (`CallAttribution::for_s3_method`).
/// - `call_arg`: the wrapper takes a trailing `.call = NULL` formal (#1834),
///   exported or not. `NULL` is the wrapper's own call; an R function
///   composing the function passes `.call = environment()` (or a call
///   object) and its conditions name that function's call instead. Not with
///   `call = caller` (whose wrapper already takes `.call`) or `s3(...)`.
///
/// # Note
///
/// Unknown flags are rejected with a compile error to avoid silently ignoring typos.
#[derive(Default)]
pub(crate) struct MiniextendrFnAttrs {
    /// Override visibility; `Some(true)` makes the wrapper return invisibly, `Some(false)` forces visibility.
    pub(crate) force_invisible: Option<bool>,
    /// Insert `R_CheckUserInterrupt()` before calling the Rust function.
    pub(crate) check_interrupt: bool,
    /// Enable automatic coercion for all parameters that support it.
    pub(crate) coerce_all: bool,
    /// RNG state management (GetRNGstate/PutRNGstate) as the option says. Also
    /// set by `rng(seed = ..)`; a `&RngGuard` parameter turns it on without
    /// the option ([`manages_rng`]).
    pub(crate) rng: Option<bool>,
    /// `rng(seed = <param>)` (#2198): the parameter, by its Rust name, whose
    /// value the R wrapper passes to `set.seed()` before the call and records
    /// in the result's `seed` attribute, as `stats:::simulate.lm` does
    /// ([`check_rng_seed`] checks it against the signature).
    pub(crate) rng_seed: Option<syn::Ident>,
    /// Return `Result<T, E>` to R without unwrapping.
    pub(crate) unwrap_in_r: bool,
    /// Serialize the complete return value through `AsSerialize<T>`.
    pub(crate) serialize: bool,
    pub(crate) wrap: Option<crate::miniextendr_impl::ClassSystem>,
    /// Build the `Err` arm's condition from the error's serde output
    /// (`#[miniextendr(serde_error(shape = .., tag = .., prefix = .., ..))]`).
    pub(crate) serde_error: Option<SerdeErrorSpec>,
    /// Keep (`Some(true)`) or drop (`Some(false)`) the R-side type-check
    /// guards of the parameters that do not decide for themselves.
    ///
    /// `TryFromSexp` already raises the same argument-error condition on
    /// mismatched input (#1591), so the information isn't lost: it is
    /// worded by the conversion rather than by the R check. Useful for hot
    /// paths where the per-call checks dominate the work.
    ///
    /// `Some(true)` from `#[miniextendr(preconditions)]` (or
    /// `preconditions = true`, `no_preconditions = false`), `Some(false)` from
    /// `no_preconditions` (or `no_preconditions = true`, `preconditions =
    /// false`); the last one written wins. `None`: the crate default, then the
    /// `no-preconditions-default` feature decide, at codegen
    /// (`crate::r_preconditions::resolve_type_checks`).
    pub(crate) preconditions: Option<bool>,
    /// The attribution the attribute asked for, if any (#1566):
    /// `call = wrapper | caller | none`. `None` here means the attribute said
    /// nothing; the codegen then falls back to a `Call` / `CallerCall`
    /// parameter marker, the crate default and finally `wrapper`
    /// (`crate::r_wrapper_builder::CallAttribution::resolve`).
    pub(crate) call_attribution: Option<crate::r_wrapper_builder::CallAttribution>,
    /// `call_arg` (#1834): the wrapper takes a trailing `.call = NULL` formal,
    /// whose `NULL` is the wrapper's own call and through which an R function
    /// composing it passes another (`environment()`, a call object). Turns
    /// `wrapper` attribution into
    /// `crate::r_wrapper_builder::CallAttribution::Argument`.
    pub(crate) call_arg: bool,
    /// Conversion requested for the successful return value.
    pub(crate) return_pref: ReturnPref,
    /// Span of the `prefer = ...` attribute, for error reporting when the return type
    /// falls into a codegen category (`Option<T>`, `Result<T, E>`, `()`, `Self`, raw
    /// `SEXP`, ...) that can't honor it.
    pub(crate) return_pref_span: Option<proc_macro2::Span>,
    /// S3 generic name (if this function is an S3 method).
    ///
    /// Use `#[miniextendr(s3(generic = "vec_proxy", class = "my_vctr"))]` to mark a function
    /// as an S3 method for an existing generic. `pkg::generic` registers the
    /// method lazily, for a generic of a suggested package (#2154).
    pub(crate) s3_generic: Option<String>,
    /// S3 class suffix for the method (e.g., "my_vctr" or "my_vctr.my_vctr" for double-dispatch).
    pub(crate) s3_class: Option<String>,
    /// `s3(generic = "format", class = "...", print)`: the wrapper of the
    /// `format` method also writes the class's `print` method.
    pub(crate) s3_print: Option<proc_macro2::Span>,
    /// Typed list validation spec for dots parameter.
    ///
    /// Use `#[miniextendr(dots = typed_list!(...))]` to automatically validate dots
    /// at the start of the function and bind the result to `dots_typed`.
    pub(crate) dots_spec: Option<proc_macro2::TokenStream>,
    /// What the function's `...` takes: `dots = empty | empty(allow = [..]) |
    /// forward(allow = [..]) | data` (#2157, [`crate::dots_policy`]).
    pub(crate) dots_policy: Option<crate::dots_policy::DotsPolicy>,
    /// Span of the `dots = ...` attribute for error reporting.
    pub(crate) dots_span: Option<proc_macro2::Span>,
    /// Lifecycle specification for deprecation/experimental status.
    pub(crate) lifecycle: Option<crate::lifecycle::LifecycleSpec>,
    /// Strict output conversion: panic instead of lossy widening for i64/u64/isize/usize.
    pub(crate) strict: bool,
    /// Mark as internal: adds `@keywords internal`, suppresses `@export`.
    pub(crate) internal: bool,
    /// Suppress `@export` without adding `@keywords internal`.
    pub(crate) noexport: bool,
    /// Force `@export` even on non-pub functions. Antidote to `noexport`.
    pub(crate) export: bool,
    /// Custom roxygen documentation override.
    ///
    /// When set, replaces auto-extracted roxygen from Rust doc comments.
    /// Each `\n` in the string becomes a separate `#'` line.
    pub(crate) doc: Option<String>,
    /// Custom C symbol name for the generated wrapper.
    ///
    /// Overrides the default `C_<crate>_<fn_name>` naming convention. The value is used
    /// verbatim (no crate prefix) — the author owns cross-package uniqueness on webR (#1273).
    /// Must be a valid C identifier (alphanumeric + underscore, starting with letter or underscore).
    pub(crate) c_symbol: Option<String>,
    /// Override R wrapper function name.
    ///
    /// Use `#[miniextendr(r_name = "is.my_type")]` to give the R wrapper a different name
    /// than the Rust function. The C symbol is still derived from the Rust name.
    /// Cannot be combined with `s3(generic/class)` — use `generic`/`class` for S3 naming.
    pub(crate) r_name: Option<String>,
    /// Append a fixed suffix to the Rust name for the R wrapper
    /// (`#[miniextendr(noexport, postfix = "_impl")]` on `fn f` yields `f_impl`).
    /// States the "hand-written `f()` delegates to generated `f_impl()`"
    /// convention without repeating the name in `r_name`. Exclusive with
    /// `r_name` and `s3(...)`; the C symbol is unchanged.
    pub(crate) postfix: Option<String>,
    /// R code to inject at the very top of the wrapper body (before all built-in checks).
    ///
    /// Use `#[miniextendr(r_entry = "x <- as.integer(x)")]` to run R code before
    /// missing-default handling, lifecycle checks, preconditions, and match.arg.
    /// Multi-line via `\n`. No validation of R syntax.
    pub(crate) r_entry: Option<String>,
    /// R code to inject after all built-in checks, immediately before `.Call()`.
    ///
    /// Use `#[miniextendr(r_post_checks = "message('calling rust')")]` to run R code
    /// after all precondition checks but before the Rust function is invoked.
    /// Multi-line via `\n`. No validation of R syntax.
    pub(crate) r_post_checks: Option<String>,
    /// Register `on.exit()` cleanup code in the R wrapper.
    ///
    /// Short form: `#[miniextendr(r_on_exit = "close(con)")]` → `on.exit(close(con), add = TRUE)`
    ///
    /// Long form: `#[miniextendr(r_on_exit(expr = "close(con)", add = false))]`
    ///
    /// Defaults: `add = TRUE`, `after = TRUE`. Injected after `r_entry`, before other checks.
    pub(crate) r_on_exit: Option<ROnExit>,
}

/// Parsed `r_on_exit` attribute for `on.exit()` cleanup code in R wrappers.
///
/// Two forms:
/// - Short: `r_on_exit = "expr"` → `ROnExit { expr, add: true, after: true }`
/// - Long: `r_on_exit(expr = "...", add = false, after = false)`
///
/// Defaults match R conventions for composable code: `add = TRUE`, `after = TRUE`.
#[derive(Debug, Clone)]
pub(crate) struct ROnExit {
    pub expr: String,
    pub add: bool,
    pub after: bool,
}

impl ROnExit {
    /// Generate the R `on.exit(...)` call string.
    ///
    /// - `add = FALSE` (R default): `on.exit(expr)`
    /// - `add = TRUE, after = TRUE`: `on.exit(expr, add = TRUE)`
    /// - `add = TRUE, after = FALSE`: `on.exit(expr, add = TRUE, after = FALSE)`
    pub fn to_r_code(&self) -> String {
        let expr = crate::r_shadowing::author_code(&self.expr);
        if !self.add {
            format!("on.exit({})", expr)
        } else if !self.after {
            format!("on.exit({}, add = TRUE, after = FALSE)", expr)
        } else {
            format!("on.exit({}, add = TRUE)", expr)
        }
    }
}

/// `#[miniextendr(serde_error)]`: derive the `Err` arm's condition class and
/// data from the error type's `serde::Serialize` output instead of the
/// `RConditionData`/`Debug` probe.
///
/// The enum variant (external tagging, or the `tag` field of an internally
/// tagged enum) becomes the member class `<prefix>_<variant>`; the payload
/// fields become the condition's data. Defaults: `tag = "kind"`,
/// `prefix = "<crate>_error"` (from `CARGO_CRATE_NAME` at expansion time).
///
/// Field control (#1457, #2207): `skip("a", "b")` drops payload fields by
/// name, `rename(a = "b")` splices field `a` as `b`, and `as_character("a")`,
/// `as_integer(..)`, `as_double(..)`, `as_logical(..)` give a field that atomic
/// R type. All name the field as it serializes, before any rename; a variant
/// that lacks the field is unaffected. The macro cannot see the error type's
/// fields, so only the option grammar is checked here; a `rename` target may
/// not be one of the reserved condition slots, and a field takes one of `skip`
/// and the `as_*` options.
///
/// `shape = PATH` names a `miniextendr_api::condition::SerdeErrorShape` const
/// holding these options, applied before the function's own (#2207). The
/// generated code passes both to `serde_err_parts` as runtime data: the named
/// shape, then the function's options as an inline const shape.
///
/// The serde path itself needs no attribute: under the `serde` feature every
/// `Result<T, E>` with `E: Serialize + Display` takes it through the runtime
/// probe. A spec only exists to carry options, so the bare flag and the
/// boolean forms are rejected with [`SERDE_ERROR_BARE_HELP`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SerdeErrorSpec {
    /// A named `SerdeErrorShape` (`shape = PATH`), applied before the options
    /// below.
    pub shape: Option<syn::Path>,
    /// Internally-tagged discriminator field name (`#[serde(tag = "...")]`).
    pub tag: Option<String>,
    /// Condition class prefix (family class).
    pub prefix: Option<String>,
    /// Payload fields dropped from the condition data.
    pub skip: Vec<String>,
    /// Payload fields spliced under another name: `(from, to)`.
    pub rename: Vec<(String, String)>,
    /// Payload fields given an atomic R type (`as_character(..)` & co.), in
    /// written order.
    pub types: Vec<(FieldType, String)>,
}

/// The R type an `as_*` option gives a payload field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FieldType {
    Logical,
    Integer,
    Double,
    Character,
}

impl FieldType {
    const ALL: [FieldType; 4] = [
        FieldType::Logical,
        FieldType::Integer,
        FieldType::Double,
        FieldType::Character,
    ];

    /// The option's name, which is also the `SerdeErrorShape` method's.
    pub(crate) fn option(self) -> &'static str {
        match self {
            FieldType::Logical => "as_logical",
            FieldType::Integer => "as_integer",
            FieldType::Double => "as_double",
            FieldType::Character => "as_character",
        }
    }

    fn from_path(path: &syn::Path) -> Option<Self> {
        Self::ALL.into_iter().find(|ty| path.is_ident(ty.option()))
    }
}

/// The condition's own slots, mirrored from
/// `miniextendr_api::condition::RESERVED_CONDITION_FIELDS` (the macros crate
/// cannot depend on the API crate). The runtime check remains the backstop.
const RESERVED_CONDITION_FIELDS: &[&str] = &["message", "call", "kind"];

const SERDE_ERROR_OPTIONS_HELP: &str = "unknown serde_error option; expected `shape`, `tag`, \
    `prefix`, `skip(...)`, `rename(...)`, `as_character(...)`, `as_integer(...)`, \
    `as_double(...)` or `as_logical(...)`";

const SERDE_ERROR_SHAPE_HELP: &str = "serde_error shape takes the path of a `SerdeErrorShape` \
    const: `shape = ENGINE`";

/// The bare flag / boolean forms: the serde path is not something to switch
/// on per function.
pub(crate) const SERDE_ERROR_BARE_HELP: &str = "`serde_error` is not a switch: with the `serde` \
    feature every `Result<T, E>` whose `E: Serialize + Display` is already classed from its \
    serde shape. The attribute only carries options; write `serde_error(shape = ENGINE)`, \
    options such as `serde_error(prefix = \"..\", skip(..), as_character(..))`, or drop it";

impl SerdeErrorSpec {
    /// Parse `serde_error(...)` contents: a comma-separated list of options.
    /// Every problem is reported at once.
    fn from_metas<'a>(
        metas: impl IntoIterator<Item = &'a syn::Meta>,
        span: proc_macro2::Span,
    ) -> syn::Result<Self> {
        let mut spec = SerdeErrorSpec::default();
        let mut errors = Vec::new();
        let mut any = false;
        for meta in metas {
            any = true;
            spec.apply(meta, &mut errors);
        }
        if !any {
            return Err(syn::Error::new(span, SERDE_ERROR_BARE_HELP));
        }
        let mut errors = errors.into_iter();
        match errors.next() {
            None => Ok(spec),
            Some(mut first) => {
                first.extend(errors);
                Err(first)
            }
        }
    }

    fn apply(&mut self, meta: &syn::Meta, errors: &mut Vec<syn::Error>) {
        match meta {
            syn::Meta::NameValue(nv) if nv.path.is_ident("shape") => match &nv.value {
                syn::Expr::Path(syn::ExprPath {
                    qself: None, path, ..
                }) if self.shape.is_none() => self.shape = Some(path.clone()),
                syn::Expr::Path(syn::ExprPath { qself: None, .. }) => errors.push(
                    syn::Error::new_spanned(&nv.value, "serde_error shape is given twice"),
                ),
                other => errors.push(syn::Error::new_spanned(other, SERDE_ERROR_SHAPE_HELP)),
            },
            syn::Meta::NameValue(nv) if nv.path.is_ident("tag") => {
                match non_empty_lit_str(nv, "tag") {
                    Ok(tag) => self.tag = Some(tag),
                    Err(err) => errors.push(err),
                }
            }
            syn::Meta::NameValue(nv) if nv.path.is_ident("prefix") => {
                match non_empty_lit_str(nv, "prefix") {
                    Ok(prefix) => self.prefix = Some(prefix),
                    Err(err) => errors.push(err),
                }
            }
            syn::Meta::List(list) if list.path.is_ident("skip") => {
                for lit in field_names(list, "skip", errors) {
                    let name = lit.value();
                    if self.skip.contains(&name) {
                        errors.push(syn::Error::new_spanned(
                            &lit,
                            format!("serde_error skip names `{name}` twice"),
                        ));
                    } else if let Some(ty) = self.field_type(&name) {
                        errors.push(both(
                            &lit,
                            ty.option(),
                            "skip",
                            "a skipped field has no R type",
                        ));
                    } else if self.rename.iter().any(|(from, _)| *from == name) {
                        errors.push(both(
                            &lit,
                            "rename",
                            "skip",
                            "a skipped field has no name to rename",
                        ));
                    } else {
                        self.skip.push(name);
                    }
                }
            }
            syn::Meta::List(list) if list.path.is_ident("rename") => {
                let pairs = match list.parse_args_with(
                    syn::punctuated::Punctuated::<RenamePair, syn::Token![,]>::parse_terminated,
                ) {
                    Ok(pairs) => pairs,
                    Err(err) => return errors.push(err),
                };
                if pairs.is_empty() {
                    errors.push(syn::Error::new_spanned(
                        list,
                        "serde_error rename needs at least one pair: `rename(message = \"detail\")`",
                    ));
                }
                for RenamePair { from, to, span } in pairs {
                    let error = |message: String| syn::Error::new(span, message);
                    if from.is_empty() || to.is_empty() {
                        errors.push(error("serde_error rename names must not be empty".into()));
                    } else if RESERVED_CONDITION_FIELDS.contains(&to.as_str()) {
                        errors.push(error(format!(
                            "serde_error rename target `{to}` is reserved: `message`, `call` \
                             and `kind` are the condition's own slots"
                        )));
                    } else if self.rename.iter().any(|(f, _)| *f == from) {
                        errors.push(error(format!("serde_error rename names `{from}` twice")));
                    } else if self.rename.iter().any(|(_, t)| *t == to) {
                        errors.push(error(format!(
                            "serde_error rename targets `{to}` twice; the condition would \
                             carry two `{to}` fields and R would read only the first"
                        )));
                    } else if self.skip.contains(&from) {
                        errors.push(error(format!(
                            "serde_error names `{from}` in both skip and rename; a skipped \
                             field has no name to rename"
                        )));
                    } else {
                        self.rename.push((from, to));
                    }
                }
            }
            syn::Meta::List(list) if FieldType::from_path(&list.path).is_some() => {
                let ty = FieldType::from_path(&list.path).expect("the match guard found a type");
                let option = ty.option();
                for lit in field_names(list, option, errors) {
                    let name = lit.value();
                    match self.field_type(&name) {
                        Some(other) if other == ty => errors.push(syn::Error::new_spanned(
                            &lit,
                            format!("serde_error {option} names `{name}` twice"),
                        )),
                        Some(other) => errors.push(both(
                            &lit,
                            other.option(),
                            option,
                            "a field has one R type",
                        )),
                        None if self.skip.contains(&name) => {
                            errors.push(both(&lit, "skip", option, "a skipped field has no R type"))
                        }
                        None => self.types.push((ty, name)),
                    }
                }
            }
            syn::Meta::NameValue(nv) if nv.path.is_ident("skip") => {
                errors.push(syn::Error::new_spanned(
                    nv,
                    "serde_error skip takes a list of field names: `skip(\"message\")`",
                ));
            }
            syn::Meta::NameValue(nv) if nv.path.is_ident("rename") => {
                errors.push(syn::Error::new_spanned(
                    nv,
                    "serde_error rename takes `from = \"to\"` pairs: `rename(message = \"detail\")`",
                ));
            }
            syn::Meta::NameValue(nv) if FieldType::from_path(&nv.path).is_some() => {
                let option = FieldType::from_path(&nv.path)
                    .expect("the match guard found a type")
                    .option();
                errors.push(syn::Error::new_spanned(
                    nv,
                    format!(
                        "serde_error {option} takes a list of field names: `{option}(\"rule\")`"
                    ),
                ));
            }
            other if other.path().is_ident("shape") => {
                errors.push(syn::Error::new_spanned(other, SERDE_ERROR_SHAPE_HELP));
            }
            other => {
                errors.push(syn::Error::new_spanned(
                    other.path(),
                    SERDE_ERROR_OPTIONS_HELP,
                ));
            }
        }
    }

    /// A method's spec with `shape = Self::X` naming the impl's type: the C
    /// wrapper that reads the shape is a free function, where `Self` doesn't
    /// resolve. The type ident takes the `Self` token's span.
    pub(crate) fn with_self_type(&self, ty: &syn::Ident) -> Self {
        let mut spec = self.clone();
        if let Some(path) = &mut spec.shape
            && path.leading_colon.is_none()
            && path.segments.len() > 1
            && let Some(first) = path.segments.first_mut()
            && first.ident == "Self"
        {
            first.ident = syn::Ident::new(&ty.to_string(), first.ident.span());
        }
        spec
    }

    /// The `as_*` option that names `name`, if any.
    fn field_type(&self, name: &str) -> Option<FieldType> {
        self.types
            .iter()
            .find(|(_, n)| n == name)
            .map(|(ty, _)| *ty)
    }

    /// The function's own options as a `SerdeErrorShape` builder chain;
    /// `None` when it only names a shape.
    pub(crate) fn own_shape(&self) -> Option<proc_macro2::TokenStream> {
        let mut calls = Vec::new();
        if let Some(tag) = &self.tag {
            calls.push(quote::quote!(.tag(#tag)));
        }
        if let Some(prefix) = &self.prefix {
            calls.push(quote::quote!(.prefix(#prefix)));
        }
        if !self.skip.is_empty() {
            let skip = &self.skip;
            calls.push(quote::quote!(.skip(&[#(#skip),*])));
        }
        if !self.rename.is_empty() {
            let (from, to): (Vec<&String>, Vec<&String>) =
                self.rename.iter().map(|(f, t)| (f, t)).unzip();
            calls.push(quote::quote!(.rename(&[#((#from, #to)),*])));
        }
        for ty in FieldType::ALL {
            let names: Vec<&String> = self
                .types
                .iter()
                .filter(|(t, _)| *t == ty)
                .map(|(_, name)| name)
                .collect();
            if !names.is_empty() {
                let method = quote::format_ident!("{}", ty.option());
                calls.push(quote::quote!(.#method(&[#(#names),*])));
            }
        }
        (!calls.is_empty())
            .then(|| quote::quote!(::miniextendr_api::condition::SerdeErrorShape::new() #(#calls)*))
    }
}

/// The non-empty string literals of `skip(..)` / `as_*(..)`; problems go to
/// `errors`.
fn field_names(
    list: &syn::MetaList,
    option: &str,
    errors: &mut Vec<syn::Error>,
) -> Vec<syn::LitStr> {
    let names = match list.parse_args_with(
        syn::punctuated::Punctuated::<syn::LitStr, syn::Token![,]>::parse_terminated,
    ) {
        Ok(names) => names,
        Err(err) => {
            errors.push(err);
            return Vec::new();
        }
    };
    if names.is_empty() {
        errors.push(syn::Error::new_spanned(
            list,
            format!("serde_error {option} needs at least one field name: `{option}(\"message\")`"),
        ));
    }
    names
        .into_iter()
        .filter(|lit| {
            let empty = lit.value().is_empty();
            if empty {
                errors.push(syn::Error::new_spanned(
                    lit,
                    format!("serde_error {option} field name must not be empty"),
                ));
            }
            !empty
        })
        .collect()
}

/// A field named by two options that exclude each other.
fn both(lit: &syn::LitStr, first: &str, second: &str, why: &str) -> syn::Error {
    syn::Error::new_spanned(
        lit,
        format!(
            "serde_error names `{}` in both {first} and {second}; {why}",
            lit.value()
        ),
    )
}

/// A `tag = "..."` / `prefix = "..."` value: a non-empty string literal.
fn non_empty_lit_str(nv: &syn::MetaNameValue, key: &str) -> syn::Result<String> {
    let val = parse_lit_str(nv, key)?;
    if val.is_empty() {
        return Err(syn::Error::new_spanned(
            &nv.value,
            format!("serde_error {key} must not be empty"),
        ));
    }
    Ok(val)
}

/// One `from = "to"` entry of `rename(...)`. `from` is an identifier or, for a
/// serde-renamed field whose name is not one, a string literal.
struct RenamePair {
    from: String,
    to: String,
    span: proc_macro2::Span,
}

impl syn::parse::Parse for RenamePair {
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        use syn::ext::IdentExt;
        let lookahead = input.lookahead1();
        let (from, span) = if lookahead.peek(syn::LitStr) {
            let lit: syn::LitStr = input.parse()?;
            (lit.value(), lit.span())
        } else if lookahead.peek(syn::Ident::peek_any) {
            let ident = input.call(syn::Ident::parse_any)?;
            (ident.to_string(), ident.span())
        } else {
            return Err(lookahead.error());
        };
        let _: syn::Token![=] = input.parse()?;
        let to: syn::LitStr = input.parse()?;
        Ok(RenamePair {
            from,
            to: to.value(),
            span,
        })
    }
}

/// Default family class for `serde_error`: `<crate>_error`, from the crate being
/// compiled (cargo sets `CARGO_CRATE_NAME` for the rustc invocation that runs
/// this proc macro).
pub(crate) fn default_serde_error_prefix() -> String {
    let krate = std::env::var("CARGO_CRATE_NAME").unwrap_or_else(|_| "rust".to_string());
    format!("{krate}_error")
}

/// The marker type `miniextendr_init!` defines at the crate root. A
/// `serde_error_shape!` declaration is an impl keyed by it, which is what lets
/// a crate declare a shape for an error type from another crate (#2207).
pub(crate) fn init_marker_ident() -> syn::Ident {
    syn::Ident::new("__MiniextendrInitMarker", proc_macro2::Span::call_site())
}

/// `crate::__MiniextendrInitMarker`, as the generated `Err` arms pass it to
/// the API's probe macros. Those resolve it only under the API's `serde`
/// feature, where a shape can be declared.
pub(crate) fn init_marker_path() -> proc_macro2::TokenStream {
    let marker = init_marker_ident();
    quote::quote!(crate::#marker)
}

/// Parse `serde_error(shape = .., tag = "...", prefix = "...", skip(...), rename(...), as_*(...))`
/// given as a `Meta::List`.
pub(crate) fn parse_serde_error_list(list: &syn::MetaList) -> syn::Result<SerdeErrorSpec> {
    use syn::spanned::Spanned;
    let metas = list.parse_args_with(
        syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
    )?;
    SerdeErrorSpec::from_metas(&metas, list.span())
}

/// Parse the tail of a `serde_error` option inside `parse_nested_meta`. Only
/// the option list `(shape = .., tag = "...", skip(...), as_character(...), ...)` is
/// accepted; the bare flag and `= true/false` are rejected with
/// [`SERDE_ERROR_BARE_HELP`], since the serde path is on for every eligible
/// error type under the `serde` feature.
pub(crate) fn parse_serde_error_nested(
    meta: &syn::meta::ParseNestedMeta,
) -> syn::Result<SerdeErrorSpec> {
    use syn::spanned::Spanned;
    let input = meta.input;
    if input.peek(syn::token::Paren) {
        let content;
        syn::parenthesized!(content in input);
        let metas =
            content.parse_terminated(<syn::Meta as syn::parse::Parse>::parse, syn::Token![,])?;
        return SerdeErrorSpec::from_metas(&metas, meta.path.span());
    }
    if input.peek(syn::Token![=]) {
        let _: syn::Token![=] = input.parse()?;
        let _: syn::LitBool = input.parse()?;
    }
    Err(meta.error(SERDE_ERROR_BARE_HELP))
}

/// Check the `NArgs` parameters of a signature (#1860): at most one, and none
/// that a per-parameter option names (`has_options`, keyed by Rust name). The
/// parameter is no R argument (the wrapper fills it with `nargs()`), so an
/// option would have nothing to act on.
///
/// Shared by standalone functions (`lib.rs`) and impl / trait methods
/// ([`finalize_method_param_attrs`]). Both errors point at the parameter,
/// also for a method, whose options are written on the method.
pub(crate) fn check_nargs_params(
    inputs: &syn::punctuated::Punctuated<syn::FnArg, syn::Token![,]>,
    has_options: impl Fn(&str) -> bool,
) -> syn::Result<()> {
    let mut first: Option<&syn::Ident> = None;
    for arg in inputs {
        let syn::FnArg::Typed(pt) = arg else {
            continue;
        };
        if !crate::type_inspect::is_nargs_marker(&pt.ty) {
            continue;
        }
        let syn::Pat::Ident(pat_ident) = pt.pat.as_ref() else {
            continue;
        };
        let ident = &pat_ident.ident;
        if let Some(first) = first {
            return Err(syn::Error::new_spanned(
                pt,
                format!(
                    "a `#[miniextendr]` function takes at most one `NArgs` parameter: `{first}` \
                     already receives `nargs()`, and `{ident}` would receive the same count"
                ),
            ));
        }
        if has_options(&crate::naming::ident_name(ident)) {
            return Err(syn::Error::new_spanned(
                pt,
                format!(
                    "per-parameter options (`coerce`, `match_arg`, `choices`, `several_ok`, \
                     `default`, `no_default`, `no_na`, `inherits`, `not_inherits`, \
                     `preconditions`, `r_name`) do not apply to the `NArgs` parameter \
                     `{ident}`: it is no R argument, the generated wrapper fills it with \
                     `nargs()`"
                ),
            ));
        }
        first = Some(ident);
    }
    Ok(())
}

/// Check the `LazyDots` parameters of a signature (#1892): `LazyDots` is the
/// parameter's whole type, taken by value (`&LazyDots`, `Option<LazyDots>`,
/// `Vec<LazyDots>` are refused; `Missing<LazyDots>` is refused by
/// [`validate_param_type`]), and no per-parameter option names it
/// (`has_options`, keyed by Rust name): the wrapper passes its frame, and
/// every option would force the dots or has nothing to act on.
///
/// Shared by standalone functions (`lib.rs`) and impl methods
/// ([`finalize_method_param_attrs`]). A function takes at most one `...`
/// either way ([`find_dots_param`]).
pub(crate) fn check_lazy_dots_params(
    inputs: &syn::punctuated::Punctuated<syn::FnArg, syn::Token![,]>,
    has_options: impl Fn(&str) -> bool,
) -> syn::Result<()> {
    for arg in inputs {
        let syn::FnArg::Typed(pt) = arg else {
            continue;
        };
        if !crate::type_inspect::is_lazy_dots_marker(&pt.ty) {
            if crate::type_inspect::mentions_lazy_dots(&pt.ty)
                && get_missing_inner_type(&pt.ty).is_none()
            {
                return Err(syn::Error::new_spanned(
                    &pt.ty,
                    "`LazyDots` must be the parameter's whole type, taken by value \
                     (`rest: LazyDots`): the wrapper passes the dots unforced only for that \
                     shape, and they are always present",
                ));
            }
            continue;
        }
        let syn::Pat::Ident(pat_ident) = pt.pat.as_ref() else {
            continue;
        };
        let ident = &pat_ident.ident;
        if has_options(&crate::naming::ident_name(ident)) {
            return Err(syn::Error::new_spanned(
                pt,
                format!(
                    "per-parameter options (`coerce`, `match_arg`, `choices`, `several_ok`, \
                     `default`, `no_default`, `no_na`, `inherits`, `not_inherits`, \
                     `preconditions`, `r_name`) do not apply to the `LazyDots` parameter \
                     `{ident}`: it is R's `...`, which the wrapper passes unforced"
                ),
            ));
        }
    }
    Ok(())
}

/// Whether the wrapper of a signature loads and saves R's RNG state: under the
/// `rng` option, or for a `&RngGuard` parameter (#2002, #3016), which the
/// wrapper fills with the guard it holds.
///
/// The parameter takes no per-parameter option (`has_options`, keyed by Rust
/// name: it is no R argument) and appears at most once. Any other shape that
/// names `RngGuard` (`&mut RngGuard`, by value, inside another type) is
/// refused: the wrapper lends its guard for the call. So is the parameter
/// next to an explicit `rng = false`.
///
/// Shared by standalone functions (`lib.rs`) and inherent methods
/// (`ParsedMethod::from_impl_item`). Every error points at the parameter.
pub(crate) fn manages_rng(
    inputs: &syn::punctuated::Punctuated<syn::FnArg, syn::Token![,]>,
    rng: Option<bool>,
    has_options: impl Fn(&str) -> bool,
) -> syn::Result<bool> {
    let mut first: Option<&syn::PatType> = None;
    for arg in inputs {
        let syn::FnArg::Typed(pt) = arg else {
            continue;
        };
        if !crate::type_inspect::is_rng_guard_param(&pt.ty) {
            if crate::type_inspect::mentions_rng_guard(&pt.ty) {
                return Err(syn::Error::new_spanned(
                    &pt.ty,
                    "take the RNG guard as `&RngGuard`: the generated wrapper lends \
                     its guard for the call, so `&mut RngGuard`, `RngGuard` by value or a guard \
                     inside another type is no parameter it can fill",
                ));
            }
            continue;
        }
        if first.is_some() {
            return Err(syn::Error::new_spanned(
                pt,
                "a `#[miniextendr]` function takes at most one `&RngGuard` parameter: every \
                 one would receive the same guard",
            ));
        }
        if rng == Some(false) {
            return Err(syn::Error::new_spanned(
                pt,
                "a `&RngGuard` parameter makes the wrapper load R's RNG state, and `rng = false` \
                 says not to; keep one of them",
            ));
        }
        if let syn::Pat::Ident(pat_ident) = pt.pat.as_ref()
            && has_options(&crate::naming::ident_name(&pat_ident.ident))
        {
            return Err(syn::Error::new_spanned(
                pt,
                format!(
                    "per-parameter options (`coerce`, `match_arg`, `choices`, `several_ok`, \
                     `default`, `no_default`, `no_na`, `inherits`, `not_inherits`, \
                     `preconditions`) do not apply to the `&RngGuard` parameter `{}`: it is no \
                     R argument, the wrapper passes its guard",
                    pat_ident.ident
                ),
            ));
        }
        first = Some(pt);
    }
    Ok(rng.unwrap_or(false) || first.is_some())
}

/// Refuse an `RngGuard` parameter on a trait method (#2002), in any shape:
/// the trait declaration and a trait impl. A trait method's arguments cross
/// the vtable as values its shim converts with `TryFromSexp`, and the guard is
/// no R value.
pub(crate) fn refuse_rng_guard_in_trait_method(
    inputs: &syn::punctuated::Punctuated<syn::FnArg, syn::Token![,]>,
) -> syn::Result<()> {
    for arg in inputs {
        if let syn::FnArg::Typed(pt) = arg
            && crate::type_inspect::mentions_rng_guard(&pt.ty)
        {
            return Err(syn::Error::new_spanned(
                arg,
                "a trait method cannot take `&RngGuard`: its arguments cross the trait ABI as \
                 R values, and the guard is none. Load the state in the body with \
                 `with_rng(|rng| ...)` instead of the `rng` option, or take the guard on an \
                 inherent impl method or a standalone function",
            ));
        }
    }
    Ok(())
}

/// Parse `rng(seed = <param>)` (#2198): the parameter, by its Rust name, whose
/// value the wrapper passes to `set.seed()`.
fn parse_rng_seed(list: &syn::MetaList) -> syn::Result<syn::Ident> {
    let mut seed: Option<syn::Ident> = None;
    list.parse_nested_meta(|meta| {
        if !meta.path.is_ident("seed") {
            return Err(meta.error("unknown `rng(...)` option; expected `seed = <parameter>`"));
        }
        let value = meta.value()?;
        let ident: syn::Ident = value.parse().map_err(|err| {
            syn::Error::new(
                err.span(),
                "`rng(seed = ..)` names the seed parameter by its Rust name, as an \
                 identifier: `rng(seed = seed)`",
            )
        })?;
        if seed.replace(ident).is_some() {
            return Err(meta.error("`seed` is set more than once"));
        }
        Ok(())
    })?;
    seed.ok_or_else(|| {
        syn::Error::new_spanned(
            list,
            "`rng(...)` takes `seed = <parameter>`; write `rng` alone for the RNG state \
             without the seed contract",
        )
    })
}

/// Check `rng(seed = <param>)` (#2198) against a standalone function's
/// signature and return the seed's R formal. Every problem is reported at
/// once:
/// - `seed` names a parameter of `all_inputs`, by its Rust name;
/// - the parameter is an R argument the wrapper evaluates: one of the formals
///   of `r_inputs` (the signature without the condition-call marker and the
///   RNG guard), not `...`, an `NArgs` or a `Quoted` / `Quosure` argument
///   (`unevaluated`, by R name), since `set.seed()` forces it;
/// - the return can carry the `seed` attribute: a unit return
///   (`unit_return`) is `NULL`, which has none.
///
/// The R name comes from the formal list (`r_formal_names` with `formals`),
/// so the prelude names the formal the wrapper has, a declared `r_name`
/// included (#1842).
pub(crate) fn check_rng_seed(
    seed: &syn::Ident,
    all_inputs: &syn::punctuated::Punctuated<syn::FnArg, syn::Token![,]>,
    r_inputs: &syn::punctuated::Punctuated<syn::FnArg, syn::Token![,]>,
    formals: &crate::r_wrapper_builder::Formals,
    unevaluated: &[String],
    unit_return: bool,
) -> syn::Result<String> {
    let rust_name = crate::naming::ident_name(seed);
    let is_param = all_inputs.iter().any(|arg| {
        matches!(arg, syn::FnArg::Typed(pt) if matches!(
            pt.pat.as_ref(),
            syn::Pat::Ident(p) if crate::naming::ident_name(&p.ident) == rust_name
        ))
    });
    let formal = crate::r_wrapper_builder::r_formal_names(r_inputs, formals)
        .find(|(_, ident)| crate::naming::ident_name(ident) == rust_name)
        .map(|(r_name, _)| r_name)
        .filter(|r_name| !unevaluated.contains(r_name));

    let mut errors: Vec<syn::Error> = Vec::new();
    if !is_param {
        errors.push(syn::Error::new_spanned(
            seed,
            format!(
                "`rng(seed = {rust_name})` names no parameter of this function; name the \
                 parameter whose value goes to `set.seed()`, by its Rust name"
            ),
        ));
    } else if formal.is_none() {
        errors.push(syn::Error::new_spanned(
            seed,
            format!(
                "`rng(seed = {rust_name})` needs an R argument the wrapper evaluates: it passes \
                 the value to `set.seed()`. `{rust_name}` is not one (`...`, `NArgs`, a `Call` \
                 marker, the `&RngGuard` or a `Quoted` / `Quosure` argument)"
            ),
        ));
    }
    if unit_return {
        errors.push(syn::Error::new_spanned(
            seed,
            "`rng(seed = ..)` records the seed in the result's `seed` attribute, and a unit \
             return is `NULL`, which can't carry one; return the simulated values",
        ));
    }
    match errors.into_iter().reduce(|mut all, error| {
        all.combine(error);
        all
    }) {
        Some(error) => Err(error),
        None => Ok(formal.expect("a missing formal was recorded as an error")),
    }
}

/// Refuse `rng(seed = ..)` on an impl or trait method (#2198), spanned on the
/// option: the seed contract is written in the R wrapper of a standalone
/// function or an `s3(...)` method. `meta` is `rng`, followed by its
/// parenthesized options.
pub(crate) fn refuse_rng_seed_on_method(
    meta: &syn::meta::ParseNestedMeta<'_>,
    method: &str,
) -> syn::Result<()> {
    let content;
    syn::parenthesized!(content in meta.input);
    let _: proc_macro2::TokenStream = content.parse()?;
    Err(meta.error(format!(
        "`rng(seed = ..)` is for standalone functions and their `s3(...)` methods, not {method}; \
         write `rng` here, or give the seeded draws a standalone function \
         (`#[miniextendr(rng(seed = seed), s3(generic = \"stats::simulate\", class = \"..\"))]`)"
    )))
}

/// Refuse a `LazyDots` parameter on a trait method (#1892), in any shape:
/// the trait declaration (`#[miniextendr_trait]`) and a trait impl. A trait
/// method's arguments cross the vtable as values its shim converts with
/// `TryFromSexp`. An explicit `&Dots` carries a forced list across the ABI.
/// `LazyDots` is the generated wrapper's frame, which has no such value.
pub(crate) fn refuse_lazy_dots_in_trait_method(
    inputs: &syn::punctuated::Punctuated<syn::FnArg, syn::Token![,]>,
) -> syn::Result<()> {
    for arg in inputs {
        if let syn::FnArg::Typed(pt) = arg
            && crate::type_inspect::mentions_lazy_dots(&pt.ty)
        {
            return Err(syn::Error::new_spanned(
                &pt.ty,
                "a trait method cannot take `LazyDots`: its arguments cross the trait ABI as \
                 converted values, and `LazyDots` is the generated wrapper's frame. Take `&Dots` \
                 (the forced list), or take it on an inherent impl method or a standalone function",
            ));
        }
    }
    Ok(())
}

/// The error for `dots = typed_list!(..)` on a function whose `...` is a
/// `LazyDots` parameter (#1892): `typed_list!` validates the forced
/// `list(...)` of a `&Dots` parameter, and `LazyDots` forces nothing. `None`
/// when the dots are `&Dots` (or absent). `span` is the attribute's, else the
/// parameter's.
pub(crate) fn typed_list_on_lazy_dots(
    inputs: &syn::punctuated::Punctuated<syn::FnArg, syn::Token![,]>,
    span: Option<proc_macro2::Span>,
) -> Option<syn::Error> {
    use syn::spanned::Spanned;

    let pt = inputs.iter().find_map(|arg| match arg {
        syn::FnArg::Typed(pt) if crate::type_inspect::is_lazy_dots_marker(&pt.ty) => Some(pt),
        _ => None,
    })?;
    Some(syn::Error::new(
        span.unwrap_or_else(|| pt.span()),
        "`dots = typed_list!(..)` validates the forced `list(...)` of a `&Dots` parameter; a \
         `LazyDots` parameter passes the dots unforced. Take `&Dots` (or `name: ...`) to \
         validate them, or read the `LazyDots` elements yourself",
    ))
}

/// Check that an S3 method for a replacement generic takes the new value last,
/// as `value`.
///
/// A replacement generic is one whose name ends in `<-` (`$<-`, `[[<-`,
/// `names<-`). R calls it with the new value as a named argument
/// (`x$f <- v` runs `` `$<-`(x, "f", value = v) ``), and `R CMD check`
/// (`tools::checkReplaceFuns()`) requires the last formal of every replacement
/// function, registered S3 methods included, to be `value`. The last
/// non-receiver parameter of `inputs` that is an R formal (an `NArgs`
/// parameter is none, #1860) must therefore become the R formal `value`
/// (`_value` does too, as does a declared `r_name = "value"`, `formals`); a
/// trailing `&Dots` is `...`, so it can't be last. Any
/// other generic passes. `fallback` spans the error when there is no
/// parameter to point at.
///
/// Used by standalone `s3(generic = ..., class = ...)` functions (`lib.rs`,
/// once the condition-call markers have left the R formals) and by S3
/// impl-block instance methods (`miniextendr_impl.rs`).
pub(crate) fn check_replacement_value_param(
    generic: &str,
    inputs: &syn::punctuated::Punctuated<syn::FnArg, syn::token::Comma>,
    formals: &crate::r_wrapper_builder::Formals,
    fallback: proc_macro2::Span,
) -> syn::Result<()> {
    use syn::spanned::Spanned;

    if !generic.ends_with("<-") {
        return Ok(());
    }
    // The last R formal: an `NArgs` parameter is none (#1860), so `value`
    // may come before it.
    let last = inputs
        .iter()
        .enumerate()
        .rev()
        .find_map(|(idx, arg)| match arg {
            syn::FnArg::Typed(pat_type) if !crate::type_inspect::is_nargs_marker(&pat_type.ty) => {
                Some((idx, pat_type))
            }
            _ => None,
        });
    let found = match last {
        Some((idx, _)) if Some(idx) == dots_index(inputs) => "the last R argument is `...`".into(),
        Some((_, pat_type)) => match pat_type.pat.as_ref() {
            syn::Pat::Ident(pat_ident) => {
                let formal = formals.of_ident(&pat_ident.ident);
                if formal == "value" {
                    return Ok(());
                }
                format!("the last R argument is `{formal}`")
            }
            _ => "the last parameter is not a plain name".into(),
        },
        None => "it takes no new-value parameter".to_string(),
    };
    let span = last.map_or(fallback, |(_, pat_type)| pat_type.span());
    Err(syn::Error::new(
        span,
        format!(
            "an S3 method for the replacement generic `{generic}` must take the new value as \
             its last parameter, named `value`, but {found}. R passes the new value as \
             `value = ` (`x$f <- v` calls `` `$<-`(x, \"f\", value = v) ``), and `R CMD check` \
             requires the last argument of a replacement function to be named `value`."
        ),
    ))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
/// Explicit conversion, independent of the surrounding Option or Result.
pub(crate) enum ReturnPref {
    /// Use the default `IntoR` implementation for the type.
    #[default]
    Auto,
    /// Force list conversion via the `AsList` wrapper.
    List,
    /// Build a data frame from rows via `IntoDataFrame`.
    DataFrame,
    /// Collect pairs in order into a rooted named list.
    NamedList,
    /// Convert pairs to a named atomic vector.
    NamedVector,
    /// Force external pointer conversion via the `AsExternalPtr` wrapper.
    ExternalPtr,
    /// Force native vector/scalar conversion via the `AsRNative` wrapper.
    Native,
    /// Use the owner's ALTREP storage or project the row fields.
    Lazy,
}

impl ReturnPref {
    /// The preference and its span once a [`Lazy<T>`] return has its say: the
    /// marker is the type form of `prefer = "lazy"`.
    ///
    /// [`Lazy<T>`]: crate::type_inspect::lazy_return_marker
    pub(crate) fn with_marker(
        self,
        span: Option<proc_macro2::Span>,
        output: &syn::ReturnType,
    ) -> syn::Result<(Self, Option<proc_macro2::Span>)> {
        let Some(marker) = crate::type_inspect::lazy_return_marker(output) else {
            return Ok((self, span));
        };
        if span.is_some() && self != Self::Lazy {
            return Err(syn::Error::new_spanned(
                marker,
                "`Lazy<T>` selects the lazy conversion and `prefer` another one: remove one of them",
            ));
        }
        Ok((Self::Lazy, span.or_else(|| Some(marker.ident.span()))))
    }

    pub(crate) fn parse(value: &syn::LitStr) -> syn::Result<Self> {
        match value.value().as_str() {
            "list" => Ok(Self::List),
            "dataframe" => Ok(Self::DataFrame),
            "named_list" => Ok(Self::NamedList),
            "named_vector" => Ok(Self::NamedVector),
            "externalptr" => Ok(Self::ExternalPtr),
            "vector" | "native" => Ok(Self::Native),
            "auto" => Ok(Self::Auto),
            "lazy" => Ok(Self::Lazy),
            _ => Err(syn::Error::new(
                value.span(),
                "prefer must be one of: auto, list, dataframe, named_list, named_vector, externalptr, vector/native, lazy",
            )),
        }
    }
}

/// Parses the comma-separated option list inside `#[miniextendr(...)]`.
///
/// Supports three syntactic forms for each option:
/// - **Bare identifier**: `#[miniextendr(invisible)]`
/// - **Name-value**: `#[miniextendr(prefer = "list")]` or `#[miniextendr(invisible = true)]`
/// - **Nested list**: `#[miniextendr(s3(generic = "...", class = "..."))]`
///
/// Options with negated forms (`no_coerce`, `no_strict`, `no_preconditions`) explicitly
/// disable the corresponding flag, which is useful for overriding feature-based
/// defaults.
///
/// An empty input (plain `#[miniextendr]`) resolves all options to their feature-based
/// defaults (e.g., `coerce-default`, `strict-default`).
///
/// # Errors
///
/// Returns a compile error for:
/// - Unknown option names (prevents silent typos)
/// - Mutually exclusive options (`internal` + `noexport`)
/// - Invalid values for key-value options (e.g., bad `prefer` or `c_symbol`)
/// - Missing required sub-options (e.g., `s3(...)` without `class`)
impl syn::parse::Parse for MiniextendrFnAttrs {
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        use syn::spanned::Spanned;
        // Use Option<bool> for fields that support feature defaults.
        // None = not explicitly set → resolve from cfg!(feature = "...") at end.
        let mut force_invisible: Option<bool> = None;
        let mut check_interrupt = false;
        let mut coerce_all: Option<bool> = None;
        let mut rng: Option<bool> = None;
        let mut rng_seed = None;
        let mut unwrap_in_r = false;
        let mut serialize = false;
        let mut wrap = None;
        let mut serde_error: Option<SerdeErrorSpec> = None;
        let mut preconditions: Option<bool> = None;
        let mut return_pref = ReturnPref::Auto;
        let mut return_pref_span: Option<proc_macro2::Span> = None;
        let mut s3_generic = None;
        let mut s3_class = None;
        let mut s3_print = None;
        let mut dots_spec = None;
        let mut dots_policy = None;
        let mut dots_span = None;
        let mut lifecycle = None;
        let mut strict: Option<bool> = None;
        let mut internal = false;
        let mut noexport: Option<proc_macro2::Span> = None;
        let mut export = false;
        let mut doc = None;
        let mut c_symbol = None;
        let mut r_name = None;
        let mut postfix = None;
        let mut call_attr: Option<crate::r_wrapper_builder::CallAttribution> = None;
        let mut call_arg = false;
        let mut r_entry = None;
        let mut r_post_checks = None;
        let mut r_on_exit = None;

        // Empty input (`#[miniextendr]`) → skip the parse loop and fall through
        // to the single Ok(Self {...}) at the bottom; every local is already
        // seeded with its default value above.
        let metas = if input.is_empty() {
            syn::punctuated::Punctuated::new()
        } else {
            syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated(input)?
        };

        for meta in metas {
            match meta {
                // Simple identifiers: invisible, visible, check_interrupt, coerce, rng, ...
                syn::Meta::Path(path) => {
                    if let Some(ident) = path.get_ident() {
                        if ident == "invisible" {
                            force_invisible = Some(true);
                        } else if ident == "visible" {
                            force_invisible = Some(false);
                        } else if ident == "check_interrupt" {
                            check_interrupt = true;
                        } else if ident == "coerce" {
                            coerce_all = Some(true);
                        } else if ident == "no_coerce" {
                            coerce_all = Some(false);
                        } else if ident == "rng" {
                            rng = Some(true);
                        } else if ident == "unwrap_in_r" {
                            unwrap_in_r = true;
                        } else if ident == "serialize" {
                            serialize = true;
                        } else if ident == "serde_error" {
                            return Err(syn::Error::new_spanned(&path, SERDE_ERROR_BARE_HELP));
                        } else if ident == "strict" {
                            strict = Some(true);
                        } else if ident == "no_strict" {
                            strict = Some(false);
                        } else if ident == "preconditions" {
                            preconditions = Some(true);
                        } else if ident == "no_preconditions" {
                            preconditions = Some(false);
                        } else if ident == "internal" {
                            internal = true;
                        } else if ident == "noexport" {
                            noexport = Some(ident.span());
                        } else if ident == "export" {
                            export = true;
                        } else if ident == "call_arg" {
                            call_arg = true;
                        } else {
                            return Err(syn::Error::new_spanned(
                                ident,
                                format!(
                                    "unknown `#[miniextendr]` option; expected one of: {FN_BOOL_FLAGS_HELP}"
                                ),
                            ));
                        }
                    }
                }
                syn::Meta::NameValue(nv) => {
                    if nv.path.is_ident("wrap") {
                        let value = parse_lit_str(&nv, "wrap")?;
                        wrap = Some(crate::return_wrap::parse_system(&syn::LitStr::new(
                            &value,
                            nv.path.span(),
                        ))?);
                        continue;
                    }
                    // Check for boolean flag options: option = true / option = false
                    if let syn::Expr::Lit(syn::ExprLit {
                        lit: syn::Lit::Bool(lit_bool),
                        ..
                    }) = &nv.value
                    {
                        let val = lit_bool.value;
                        if let Some(ident) = nv.path.get_ident() {
                            if ident == "invisible" {
                                force_invisible = Some(val);
                            } else if ident == "visible" {
                                force_invisible = Some(!val);
                            } else if ident == "check_interrupt" {
                                check_interrupt = val;
                            } else if ident == "coerce" {
                                coerce_all = Some(val);
                            } else if ident == "no_coerce" {
                                coerce_all = Some(!val);
                            } else if ident == "rng" {
                                rng = Some(val);
                            } else if ident == "unwrap_in_r" {
                                unwrap_in_r = val;
                            } else if ident == "serialize" {
                                serialize = val;
                            } else if ident == "serde_error" {
                                return Err(syn::Error::new_spanned(&nv, SERDE_ERROR_BARE_HELP));
                            } else if ident == "strict" {
                                strict = Some(val);
                            } else if ident == "no_strict" {
                                strict = Some(!val);
                            } else if ident == "preconditions" {
                                preconditions = Some(val);
                            } else if ident == "no_preconditions" {
                                preconditions = Some(!val);
                            } else if ident == "internal" {
                                internal = val;
                            } else if ident == "noexport" {
                                noexport = val.then(|| ident.span());
                            } else if ident == "export" {
                                export = val;
                            } else if ident == "call_arg" {
                                call_arg = val;
                            } else {
                                return Err(syn::Error::new_spanned(
                                    ident,
                                    format!(
                                        "unknown `#[miniextendr]` option `{ident}`; expected one of: \
                                         {FN_BOOL_FLAGS_HELP}"
                                    ),
                                ));
                            }
                            continue;
                        }
                    }

                    if nv.path.is_ident("prefer") {
                        if return_pref_span.replace(nv.span()).is_some() {
                            return Err(syn::Error::new_spanned(&nv, "duplicate `prefer`"));
                        }
                        let syn::Expr::Lit(syn::ExprLit {
                            lit: syn::Lit::Str(value),
                            ..
                        }) = &nv.value
                        else {
                            return Err(syn::Error::new_spanned(
                                &nv.value,
                                "prefer expects a string literal",
                            ));
                        };
                        return_pref = ReturnPref::parse(value)?;
                    } else if nv.path.is_ident("dots") {
                        // `dots = typed_list!(...)`, or the role of `...`
                        // (#2157). The span is kept for the signature checks.
                        dots_span = Some(nv.path.span());
                        match crate::dots_policy::parse_dots_attr(&nv.value)? {
                            crate::dots_policy::DotsAttr::TypedList(spec) => {
                                dots_spec = Some(spec);
                            }
                            crate::dots_policy::DotsAttr::Policy(policy) => {
                                dots_policy = Some(policy);
                            }
                        }
                    } else if nv.path.is_ident("lifecycle") {
                        // lifecycle = "stage"
                        lifecycle = Some(crate::lifecycle::LifecycleSpec::parse_meta(
                            &syn::Meta::NameValue(nv),
                        )?);
                    } else if nv.path.is_ident("doc") {
                        doc = Some(parse_lit_str(&nv, "doc")?);
                    } else if nv.path.is_ident("c_symbol") {
                        let val = parse_lit_str(&nv, "c_symbol")?;
                        if val.is_empty()
                            || (!val.starts_with(|c: char| c.is_ascii_alphabetic())
                                && !val.starts_with('_'))
                        {
                            return Err(syn::Error::new_spanned(
                                &nv.value,
                                "c_symbol must be a valid C identifier",
                            ));
                        }
                        if !val.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                            return Err(syn::Error::new_spanned(
                                &nv.value,
                                "c_symbol must be a valid C identifier (alphanumeric and underscore only)",
                            ));
                        }
                        c_symbol = Some(val);
                    } else if nv.path.is_ident("r_name") {
                        let val = parse_lit_str(&nv, "r_name")?;
                        if val.is_empty() {
                            return Err(syn::Error::new_spanned(
                                &nv.value,
                                "r_name must not be empty",
                            ));
                        }
                        r_name = Some(val);
                    } else if nv.path.is_ident("postfix") {
                        let val = parse_lit_str(&nv, "postfix")?;
                        validate_postfix(&val, &nv.value)?;
                        postfix = Some(val);
                    } else if nv.path.is_ident("call") {
                        let Some(attribution) = call_value(&nv.value) else {
                            return Err(syn::Error::new_spanned(
                                &nv.value,
                                "`call = ...` accepts `wrapper` (the call as written, the \
                                 default), `caller` (attribute conditions to the wrapper's \
                                 caller) or `none` (conditions carry no call)",
                            ));
                        };
                        if call_attr.is_some() {
                            return Err(syn::Error::new_spanned(
                                &nv,
                                "`call = ...` is set more than once",
                            ));
                        }
                        call_attr = Some(attribution);
                    } else if nv.path.is_ident("r_entry") {
                        r_entry = Some(parse_lit_str(&nv, "r_entry")?);
                    } else if nv.path.is_ident("r_post_checks") {
                        r_post_checks = Some(parse_lit_str(&nv, "r_post_checks")?);
                    } else if nv.path.is_ident("r_on_exit") {
                        // Short form: r_on_exit = "expr" → on.exit(expr, add = TRUE)
                        r_on_exit = Some(ROnExit {
                            expr: parse_lit_str(&nv, "r_on_exit")?,
                            add: true,
                            after: true,
                        });
                    } else {
                        let key_name = nv
                            .path
                            .get_ident()
                            .map(|i| i.to_string())
                            .unwrap_or_default();
                        return Err(syn::Error::new_spanned(
                            nv,
                            format!(
                                "unknown `#[miniextendr]` key-value option `{}`. \
                                 Key-value options are: `prefer = \"...\"`, `dots = typed_list!(...)`, \
                                 `lifecycle = \"...\"`, `doc = \"...\"`, `c_symbol = \"...\"`, \
                                 `r_name = \"...\"`, `postfix = \"...\"`, `wrap = \"...\"`, \
                                 `call = wrapper | caller | none`, `r_entry = \"...\"`, \
                                 `r_post_checks = \"...\"`, \
                                 `r_on_exit = \"...\"`",
                                key_name,
                            ),
                        ));
                    }
                }
                syn::Meta::List(list) => {
                    if list.path.is_ident("defaults") {
                        // `defaults(...)` is an impl / trait method option (those
                        // parsers read it); a function's formal default sits on
                        // its parameter.
                        return Err(syn::Error::new_spanned(
                            &list.path,
                            "`defaults(...)` is an impl method option; on a function, put \
                             `#[miniextendr(default = \"...\")]` on the parameter",
                        ));
                    } else if list.path.is_ident("lifecycle") {
                        // lifecycle(stage = "deprecated", when = "0.4.0", ...)
                        lifecycle = Some(crate::lifecycle::LifecycleSpec::parse_meta(
                            &syn::Meta::List(list),
                        )?);
                    } else if list.path.is_ident("s3") {
                        // Parse s3(generic = "...", class = "...")
                        list.parse_nested_meta(|meta| {
                            if meta.path.is_ident("generic") {
                                let _: syn::Token![=] = meta.input.parse()?;
                                let value: syn::LitStr = meta.input.parse()?;
                                s3_generic = Some(crate::naming::parse_generic(&value)?);
                            } else if meta.path.is_ident("class") {
                                let _: syn::Token![=] = meta.input.parse()?;
                                let value: syn::LitStr = meta.input.parse()?;
                                s3_class = Some(value.value());
                            } else if meta.path.is_ident("print") {
                                s3_print = Some(meta.path.span());
                            } else {
                                return Err(meta.error(
                                    "unknown s3 option; expected `generic`, `class` or `print`",
                                ));
                            }
                            Ok(())
                        })?;
                        // Validate: s3 requires class (generic can default to function name)
                        if s3_class.is_none() {
                            return Err(syn::Error::new_spanned(
                                &list,
                                "s3(...) requires `class = \"...\"` to specify the S3 class suffix; \
                                 `generic` is optional and defaults to the function name",
                            ));
                        }
                    } else if list.path.is_ident("r_on_exit") {
                        // Long form: r_on_exit(expr = "...", add = false, after = false)
                        let mut expr = None;
                        let mut add = true;
                        let mut after = true;
                        list.parse_nested_meta(|meta| {
                            if meta.path.is_ident("expr") {
                                let _: syn::Token![=] = meta.input.parse()?;
                                let value: syn::LitStr = meta.input.parse()?;
                                expr = Some(value.value());
                            } else if meta.path.is_ident("add") {
                                let _: syn::Token![=] = meta.input.parse()?;
                                let value: syn::LitBool = meta.input.parse()?;
                                add = value.value;
                            } else if meta.path.is_ident("after") {
                                let _: syn::Token![=] = meta.input.parse()?;
                                let value: syn::LitBool = meta.input.parse()?;
                                after = value.value;
                            } else {
                                return Err(meta.error(
                                    "unknown r_on_exit option; expected `expr`, `add`, or `after`",
                                ));
                            }
                            Ok(())
                        })?;
                        let expr = expr.ok_or_else(|| {
                            syn::Error::new_spanned(
                                &list,
                                "r_on_exit(...) requires `expr = \"...\"` specifying the R expression",
                            )
                        })?;
                        r_on_exit = Some(ROnExit { expr, add, after });
                    } else if list.path.is_ident("serde_error") {
                        serde_error = Some(parse_serde_error_list(&list)?);
                    } else if list.path.is_ident("rng") {
                        rng_seed = Some(parse_rng_seed(&list)?);
                    } else if let Some(ident) = list.path.get_ident() {
                        // Bool-flag parenthesized form (e.g. `strict(true)`) is not
                        // supported — write `strict` alone or `strict = true` instead.
                        let opt_name = ident.to_string();
                        return Err(syn::Error::new_spanned(
                            &list,
                            format!(
                                "`{opt_name}` does not accept parenthesized arguments. \
                                 Use `{opt_name}` alone or `{opt_name} = true/false`.",
                            ),
                        ));
                    } else {
                        // path(something) where path is not a single ident
                        return Err(syn::Error::new_spanned(
                            list,
                            format!(
                                "unrecognized nested option. Nested options are: {FN_NESTED_OPTIONS_HELP}"
                            ),
                        ));
                    }
                }
            }
        }

        if internal && let Some(span) = noexport {
            return Err(syn::Error::new(span, INTERNAL_WITH_NOEXPORT));
        }
        let noexport = noexport.is_some();

        // Validate: `export` conflicts with `noexport` and `internal`
        if export && noexport {
            return Err(syn::Error::new(
                proc_macro2::Span::call_site(),
                "`export` and `noexport` are contradictory.",
            ));
        }
        if export && internal {
            return Err(syn::Error::new(
                proc_macro2::Span::call_site(),
                "`export` and `internal` are contradictory.",
            ));
        }

        // Validate: `r_name` is incompatible with S3 naming (`s3(generic/class)`)
        // Validate: `postfix` derives the wrapper name from the Rust name; it
        // cannot combine with another naming source.
        if postfix.is_some() && r_name.is_some() {
            return Err(syn::Error::new(
                proc_macro2::Span::call_site(),
                "`postfix` and `r_name` both set the R wrapper name; use one of them.",
            ));
        }
        if postfix.is_some() && (s3_generic.is_some() || s3_class.is_some()) {
            return Err(syn::Error::new(
                proc_macro2::Span::call_site(),
                "`postfix` cannot be used with `s3(generic = ..., class = ...)`. \
                 S3 method names are always `generic.class`.",
            ));
        }

        // Validate: `call = caller` is for internal entry points only.
        use crate::r_wrapper_builder::CallAttribution;
        if call_attr == Some(CallAttribution::Caller) && !(noexport || internal) {
            return Err(syn::Error::new(
                proc_macro2::Span::call_site(),
                "`call = caller` attributes conditions to the wrapper's caller, which is only \
                 meaningful for a package-internal entry point; add `noexport` or `internal`.",
            ));
        }
        // `call_arg` (#1834): a `.call` formal whose default is the wrapper's
        // own call. A `caller` wrapper already has the formal, defaulting to
        // the caller's call, and an S3 method can't take a formal its generic
        // lacks.
        if call_arg && call_attr == Some(CallAttribution::Caller) {
            return Err(syn::Error::new(
                proc_macro2::Span::call_site(),
                "`call_arg` cannot be combined with `call = caller`: a `caller` wrapper already \
                 takes `.call`, where NULL means the caller's call. Keep `call = caller`, or drop \
                 it so that NULL means this function's own call.",
            ));
        }
        // `call = none` (#1851) passes no call, so there is nothing for a
        // `.call` argument to replace.
        if call_arg && call_attr == Some(CallAttribution::NoCall) {
            return Err(syn::Error::new(
                proc_macro2::Span::call_site(),
                "`call_arg` cannot be combined with `call = none`: `.call` names the call the \
                 conditions report, and `none` reports none. Keep one of them.",
            ));
        }
        if call_arg && (s3_generic.is_some() || s3_class.is_some()) {
            return Err(syn::Error::new(
                proc_macro2::Span::call_site(),
                "`call_arg` cannot be used with `s3(...)`: it adds a `.call` formal, and an S3 \
                 method can't take a formal its generic lacks.",
            ));
        }
        if r_name.is_some() && (s3_generic.is_some() || s3_class.is_some()) {
            return Err(syn::Error::new(
                proc_macro2::Span::call_site(),
                "`r_name` cannot be used with `s3(generic = ..., class = ...)`. \
                 S3 method names are always `generic.class`. Use `generic` and `class` instead.",
            ));
        }

        if serialize && (unwrap_in_r || serde_error.is_some()) {
            return Err(syn::Error::new(
                proc_macro2::Span::call_site(),
                "`serialize` cannot be combined with `unwrap_in_r` or `serde_error`: it serializes the complete return value, including any Result variant",
            ));
        }

        // Validate: `serde_error` classes the raised condition; `unwrap_in_r`
        // never raises (the Result is returned as a value), so combining them
        // is a contradiction.
        if serde_error.is_some() && unwrap_in_r {
            return Err(syn::Error::new(
                proc_macro2::Span::call_site(),
                "`serde_error` cannot be used with `unwrap_in_r`: `unwrap_in_r` returns the \
                 `Result` to R as a value, so there is no raised condition to class.",
            ));
        }

        Ok(Self {
            force_invisible,
            check_interrupt,
            coerce_all: coerce_all.unwrap_or(cfg!(feature = "coerce-default")),
            rng: rng_seed.is_some().then_some(true).or(rng),
            rng_seed,
            unwrap_in_r,
            serialize,
            wrap,
            serde_error,
            preconditions,
            call_attribution: call_attr,
            call_arg,
            return_pref,
            return_pref_span,
            s3_generic,
            s3_class,
            s3_print,
            dots_spec,
            dots_policy,
            dots_span,
            lifecycle,
            strict: strict.unwrap_or(cfg!(feature = "strict-default")),
            internal,
            noexport,
            export,
            doc,
            c_symbol,
            r_name,
            postfix,
            r_entry,
            r_post_checks,
            r_on_exit,
        })
    }
}
// endregion
