//! Borrowed external arguments (#2106): `&T` / `&mut T` for a `TypedExternal`
//! type, the views `ExternalPtrRef<'_, T>` / `ExternalPtrMut<'_, T>`, a `Vec`
//! of one of these (an R list of objects, #2104), and an `Option` or
//! `Nullable` of any of them.
//!
//! The wrapper converts the argument to its `ExternalPtr<T>` handle with the
//! other arguments (`from_r::__mx_external_arg`, which unwraps and roots a
//! class handle), then borrows the value's `RefCell` the way a method receiver
//! is borrowed: shared for `&T` and `ExternalPtrRef`, exclusive for `&mut T`
//! and `ExternalPtrMut`. The borrow is taken after every conversion and held
//! through return conversion, and the body gets the plain reference (or the
//! view). One object passed twice with a `&mut T`, or a callback into R that
//! reaches the object while the function runs, then raises the
//! `miniextendr_borrow_conflict` error instead of making a second reference.
//!
//! A `Vec` converts to a `Vec` of handles, borrows every element the same way
//! and hands the body the `Vec` of references or views. A list holding one
//! object twice is therefore a conflict for `Vec<&mut T>` and
//! `Vec<ExternalPtrMut<'_, T>>`, and fine for the shared forms.
//!
//! An `ExternalPtr<T>` parameter is a handle the body keeps or consumes: it
//! takes no borrow, and reads through it are `borrow()` / `borrow_mut()`.

use crate::type_inspect::OptionalSpelling;
use proc_macro2::TokenStream;
use quote::{format_ident, quote, quote_spanned};
use syn::spanned::Spanned;

/// How a borrowed external argument holds its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    /// `&T`.
    Shared,
    /// `&mut T`.
    Exclusive,
    /// `ExternalPtrRef<'_, T>`.
    SharedView,
    /// `ExternalPtrMut<'_, T>`.
    ExclusiveView,
}

impl Mode {
    fn is_exclusive(self) -> bool {
        matches!(self, Mode::Exclusive | Mode::ExclusiveView)
    }
}

/// A borrowed external argument's type, taken apart.
#[derive(Debug)]
pub(crate) struct ExternalArg {
    /// `T`, as written (`Self` included).
    pub value: syn::Type,
    /// An optional borrow maps R NULL to the declared wrapper.
    pub optional: Option<OptionalSpelling>,
    /// `Vec` of the borrows: an R list of objects, each borrowed.
    pub list: bool,
    pub mode: Mode,
}

/// Names that are never an external value behind `&` / `&mut`: R's native
/// borrows, `&str` / `&Path`, the dots, the RNG guard an `rng` wrapper passes
/// (#2002), and containers with conversions of their own.
const NOT_EXTERNAL: &[&str] = &[
    "str",
    "Path",
    "Dots",
    "LazyDots",
    "RngGuard",
    "SEXP",
    "i32",
    "f64",
    "u8",
    "RLogical",
    "Rcomplex",
    "Option",
    "Vec",
    "Box",
    "Rc",
    "Arc",
    "Cow",
    "Result",
    "ExternalPtr",
    "ExternalPtrRef",
    "ExternalPtrMut",
    "Missing",
];

/// The reference `ty` is, or holds under `Option` / `Nullable`.
pub(crate) fn conversion_reference(ty: &syn::Type) -> Option<&syn::TypeReference> {
    let ty = crate::type_inspect::optional_inner_type(ty).unwrap_or(ty);
    match ty {
        syn::Type::Reference(reference) => Some(reference),
        _ => None,
    }
}

/// The borrowed external argument `ty` describes, if any: `&T` / `&mut T`
/// where `T` names a type with no R-side conversion of its own (no type
/// check, not in [`NOT_EXTERNAL`]), or an `ExternalPtrRef<'_, T>` /
/// `ExternalPtrMut<'_, T>` view, or a `Vec` of one of these, each optionally
/// under `Option` (outside the `Vec`).
/// Matched on the written type: a `&T` whose `T` isn't `TypedExternal` is a
/// compile error at the type (`ExternalPtr<T>` requires it).
pub(crate) fn external_arg(ty: &syn::Type) -> Option<ExternalArg> {
    let (inner, optional) = match crate::type_inspect::optional_layer(ty) {
        Some((inner, spelling)) => (inner, Some(spelling)),
        None => (ty, None),
    };
    let (inner, list) = match inner {
        syn::Type::Path(path)
            if path.qself.is_none()
                && let Some(seg) = path.path.segments.last()
                && seg.ident == "Vec" =>
        {
            (crate::type_inspect::first_type_argument(seg)?, true)
        }
        _ => (inner, false),
    };
    let (value, mode) = match inner {
        syn::Type::Reference(reference) if is_external_value(&reference.elem) => {
            let mode = if reference.mutability.is_some() {
                Mode::Exclusive
            } else {
                Mode::Shared
            };
            (reference.elem.as_ref().clone(), mode)
        }
        syn::Type::Path(path) if path.qself.is_none() => {
            let seg = path.path.segments.last()?;
            let mode = if seg.ident == "ExternalPtrRef" {
                Mode::SharedView
            } else if seg.ident == "ExternalPtrMut" {
                Mode::ExclusiveView
            } else {
                return None;
            };
            (crate::type_inspect::first_type_argument(seg)?.clone(), mode)
        }
        _ => return None,
    };
    Some(ExternalArg {
        value,
        optional,
        list,
        mode,
    })
}

/// Whether a `coerce` written for a parameter of type `ty` selects the
/// reference's own converter (#2110): `&T` / `&mut T`, optionally under
/// `Option` / `Nullable`, that would otherwise borrow an external value. No
/// [`CoercionMapping`](crate::miniextendr_fn::CoercionMapping) is a
/// reference, so the two meanings of `coerce` never meet on one type.
pub(crate) fn coerce_selects_converter(ty: &syn::Type) -> bool {
    conversion_reference(ty).is_some() && external_arg(ty).is_some()
}

fn is_external_value(ty: &syn::Type) -> bool {
    let syn::Type::Path(path) = ty else {
        return false;
    };
    path.qself.is_none()
        && path.path.segments.last().is_some_and(|seg| {
            !NOT_EXTERNAL.contains(&seg.ident.to_string().as_str())
                && !crate::r_preconditions::has_type_check(ty)
        })
}

/// The binding of the handle a borrowed argument `param` converts to.
/// Mixed-site: user parameters may use any spelling.
pub(crate) fn handle_ident(param: &syn::Ident) -> syn::Ident {
    format_ident!(
        "__mx_ptr_{}",
        crate::naming::unraw(param),
        span = proc_macro2::Span::mixed_site()
    )
}

/// `ty` with `Self` replaced by `self_ty` (an impl method's wrapper is a free
/// function, where `Self` names nothing).
pub(crate) fn replace_self(ty: &syn::Type, self_ty: Option<&syn::Type>) -> syn::Type {
    match (ty, self_ty) {
        (syn::Type::Path(path), Some(self_ty)) if path.path.is_ident("Self") => self_ty.clone(),
        _ => ty.clone(),
    }
}

/// The statement converting the borrowed argument `ident` (of type `arg`) to
/// its handle (a `Vec` of them for a list), given its R-facing failure arm (`err_arm`, an `Err`
/// match arm). `self_ty` replaces `Self`. With `target`, the witness of a
/// copied trait signature (#2123), the handle's type comes from the concrete
/// method instead of the written `T`, which may resolve only in the
/// declaration's module (#2134).
pub(crate) fn handle_conversion(
    ident: &syn::Ident,
    sexp: &impl quote::ToTokens,
    ty: &syn::Type,
    arg: &ExternalArg,
    self_ty: Option<&syn::Type>,
    target: Option<&syn::Ident>,
    err_arm: TokenStream,
) -> TokenStream {
    let handle = handle_ident(ident);
    if let Some(lifetime) = crate::type_inspect::static_lifetime(ty) {
        return quote_spanned! {lifetime.span()=>
            ::core::compile_error!(
                "this parameter borrows its object for the call and cannot be `'static`; \
                 elide the lifetime, or take `ExternalPtr<T>` to keep a handle"
            );
            let #ident: #ty = ::core::option::Option::<#ty>::None.unwrap();
        };
    }
    let value = replace_self(&arg.value, self_ty);
    let span = arg.value.span();
    let mutability = arg.mode.is_exclusive().then(|| quote! { mut });
    let conversion = match target {
        Some(target) => {
            let convert = match (arg.optional.is_some(), arg.list) {
                (false, false) => quote_spanned! {span=> external_handle },
                (true, false) => quote_spanned! {span=> optional_external_handle },
                (false, true) => quote_spanned! {span=> external_handle_list },
                (true, true) => quote_spanned! {span=> optional_external_handle_list },
            };
            quote_spanned! {span=> #target.#convert(#sexp) }
        }
        None => {
            let convert = match (arg.optional.is_some(), arg.list) {
                (false, false) => quote_spanned! {span=> __mx_external_arg },
                (true, false) => quote_spanned! {span=> __mx_optional_external_arg },
                (false, true) => quote_spanned! {span=> __mx_external_list_arg },
                (true, true) => quote_spanned! {span=> __mx_optional_external_list_arg },
            };
            quote_spanned! {span=> ::miniextendr_api::from_r::#convert::<#value>(#sexp) }
        }
    };
    // Spanned on `T`, like the borrows: every use of `T: TypedExternal` is a
    // free function's bound there, so a `T` without it is one error.
    quote_spanned! {span=>
        let #mutability #handle = match #conversion {
            ::core::result::Result::Ok(__mx_ok) => __mx_ok,
            #err_arm
        };
    }
}

/// The borrows of the borrowed external parameters of `inputs`, except those
/// `unborrowed` names (a parameter marker rebinds them to another type).
/// Each binds the parameter to its reference or view, holding the value's
/// `RefCell` until the wrapper's closure ends, after return conversion.
pub(crate) fn arg_borrows(
    inputs: &syn::punctuated::Punctuated<syn::FnArg, syn::Token![,]>,
    unborrowed: &[String],
    self_ty: Option<&syn::Type>,
    inferred: bool,
) -> TokenStream {
    let mut borrows = TokenStream::new();
    for arg in inputs {
        let syn::FnArg::Typed(pt) = arg else {
            continue;
        };
        let syn::Pat::Ident(pat) = pt.pat.as_ref() else {
            continue;
        };
        let Some(external) = external_arg(&pt.ty) else {
            continue;
        };
        // A `'static` borrow was refused in place of its conversion, which
        // bound the parameter itself and left no handle.
        if unborrowed.contains(&crate::naming::ident_name(&pat.ident))
            || crate::type_inspect::static_lifetime(&pt.ty).is_some()
        {
            continue;
        }
        let value = (!inferred).then(|| replace_self(&external.value, self_ty));
        borrows.extend(arg_borrow(&pat.ident, &external, value.as_ref()));
    }
    borrows
}

/// The borrow of one borrowed external parameter `name`, from the handle
/// [`handle_conversion`] bound. `value` is its `T` with `Self` replaced;
/// `None` when the handle's type came from a copied signature's witness,
/// which the borrow functions then infer from the handle.
pub(crate) fn arg_borrow(
    name: &syn::Ident,
    external: &ExternalArg,
    value: Option<&syn::Type>,
) -> TokenStream {
    let handle = handle_ident(name);
    let guard = format_ident!(
        "__mx_guard_{}",
        crate::naming::unraw(name),
        span = proc_macro2::Span::mixed_site()
    );
    let span = external.value.span();
    let api = quote_spanned! {span=> ::miniextendr_api::externalptr };
    let turbofish = value.map(|value| quote_spanned! {span=> ::<#value> });
    // A list borrows slices of its handles and guards, element by element.
    let suffix = if external.list { "_list" } else { "" };
    let borrow = format_ident!("__mx_borrow{}", suffix, span = span);
    let borrow_mut = format_ident!("__mx_borrow_mut{}", suffix, span = span);
    let shared = format_ident!("__mx_shared{}", suffix, span = span);
    let exclusive = format_ident!("__mx_exclusive{}", suffix, span = span);
    let (as_ref, as_mut) = if external.list {
        (quote!(as_deref), quote!(as_deref_mut))
    } else {
        (quote!(as_ref), quote!(as_mut))
    };
    let borrow = match (external.mode, external.optional.is_some()) {
        (Mode::Shared, false) => quote_spanned! {span=>
            let #guard = #api::#borrow #turbofish(&#handle);
            let #name = #api::#shared #turbofish(&#guard);
        },
        (Mode::Exclusive, false) => quote_spanned! {span=>
            let mut #guard = #api::#borrow_mut #turbofish(&mut #handle);
            let #name = #api::#exclusive #turbofish(&mut #guard);
        },
        (Mode::SharedView, false) => quote_spanned! {span=>
            let #name = #api::#borrow #turbofish(&#handle);
        },
        (Mode::ExclusiveView, false) => quote_spanned! {span=>
            let #name = #api::#borrow_mut #turbofish(&mut #handle);
        },
        (Mode::Shared, true) => quote_spanned! {span=>
            let #guard = ::core::option::Option::map(
                ::core::option::Option::#as_ref(&#handle), #api::#borrow #turbofish,
            );
            let #name = ::core::option::Option::map(
                ::core::option::Option::#as_ref(&#guard), #api::#shared #turbofish,
            );
        },
        (Mode::Exclusive, true) => quote_spanned! {span=>
            let mut #guard = ::core::option::Option::map(
                ::core::option::Option::#as_mut(&mut #handle), #api::#borrow_mut #turbofish,
            );
            let #name = ::core::option::Option::map(
                ::core::option::Option::#as_mut(&mut #guard), #api::#exclusive #turbofish,
            );
        },
        (Mode::SharedView, true) => quote_spanned! {span=>
            let #name = ::core::option::Option::map(
                ::core::option::Option::#as_ref(&#handle), #api::#borrow #turbofish,
            );
        },
        (Mode::ExclusiveView, true) => quote_spanned! {span=>
            let #name = ::core::option::Option::map(
                ::core::option::Option::#as_mut(&mut #handle), #api::#borrow_mut #turbofish,
            );
        },
    };
    if external.optional == Some(OptionalSpelling::Nullable) {
        quote_spanned! {span=> #borrow let #name = ::miniextendr_api::Nullable(#name); }
    } else {
        borrow
    }
}

#[cfg(test)]
mod tests;
