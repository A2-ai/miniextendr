//! Shared pre-conversion alias checks and Self-reference lowering for trait shims.

use proc_macro2::TokenStream;
use quote::{format_ident, quote, quote_spanned};

/// Arguments which cross the vtable in their original R representation.
/// Only the shim, with its call-scoped borrow, binds them to Rust values.
pub(crate) enum Unconverted {
    /// `&Dots`: R's `list(...)`.
    Dots,
    /// The capture or the missing-argument sentinel, as in `.Call()`.
    Unevaluated(crate::type_inspect::UnevaluatedParam),
    /// `&T` / `&mut T` / a view of an `ExternalPtr` type, or a `Vec` or
    /// `Option` of one, borrowed for the call as a C wrapper borrows it (#2106). Boxed:
    /// it holds the parsed types, the dots nothing.
    External(Box<crate::externalptr_args::ExternalArg>),
}

impl Unconverted {
    /// `ty`'s kind, unless the parameter reads through its own converter (#2110), which takes a
    /// written reference through its own `TryFromSexp`. `&Self` / `&mut Self`
    /// keep their own handle path ([`borrow`], [`alias_checks`]).
    pub(crate) fn of(ty: &syn::Type, convert: bool) -> Option<Self> {
        if crate::type_inspect::self_ref_mutability(ty).is_some() {
            return None;
        }
        if let Some(param) = crate::type_inspect::unevaluated_param(ty) {
            return Some(Self::Unevaluated(param));
        }
        if matches!(
            crate::miniextendr_fn::dots_kind(ty),
            Some(crate::miniextendr_fn::DotsKind::Forced)
        ) && matches!(ty, syn::Type::Reference(r) if r.mutability.is_none())
        {
            return Some(Self::Dots);
        }
        if convert {
            return None;
        }
        crate::externalptr_args::external_arg(ty).map(|external| Self::External(Box::new(external)))
    }
}

/// Check native arguments before conversion can create references. Arity
/// must already be checked, and the caller must be inside the shim's R unwind
/// boundary. `&Self` uses ExternalPtr handles and its separate address check;
/// the dots and borrowed external values convert nothing.
///
/// An argument that [`argument`] converts through plain `TryFromSexp` can be
/// prepared, so an `Either` is checked against the arm its conversion takes
/// (#1504): the check declares its [`prepared_binding`], which [`argument`]
/// converts from. Each argument comes with whether it reads through
/// its own converter.
pub(crate) fn native_borrow_checks<'a>(
    args: impl IntoIterator<Item = (usize, String, &'a syn::Type, bool)>,
    argv: &syn::Ident,
    targets: Option<&[syn::Ident]>,
) -> TokenStream {
    // The argument pairs inside the one-pass check's `unsafe` block, and
    // outside it in the two-pass check.
    let mut values = Vec::new();
    let mut guarded_values = Vec::new();
    let mut metadata = Vec::new();
    let mut preparations = Vec::new();
    for (index, name, ty, convert) in args {
        if crate::type_inspect::self_ref_mutability(ty).is_some()
            || Unconverted::of(ty, convert).is_some()
        {
            continue;
        }
        let input = quote! { unsafe { *#argv.add(#index) } };
        values.push(quote! { (*#argv.add(#index), #name) });
        guarded_values.push(quote! { (#input, #name) });
        let rooted = crate::type_inspect::is_rooted_view(ty)
            || crate::type_inspect::is_rooted_reference(ty, convert);
        let target = targets.map(|targets| &targets[index]);
        if !rooted || crate::type_inspect::is_rooted_list(ty) {
            let roots = crate::rust_conversion_builder::preparation_roots();
            let input = quote! { #roots.rooted(*#argv.add(#index)) };
            let prepare = if rooted {
                crate::rust_conversion_builder::rooted_preparation(ty, target, &input)
            } else {
                match target {
                    Some(target) => quote! { unsafe { #target.prepare(#input) } },
                    None => quote! {
                        unsafe { <#ty as ::miniextendr_api::TryFromSexp>::__mx_prepare(#input) }
                    },
                }
            };
            preparations.push((
                metadata.len(),
                crate::rust_conversion_builder::Preparation {
                    binding: prepared_binding(index),
                    prepare,
                },
            ));
        }
        metadata.push(match (target, rooted) {
            (Some(target), true) => quote! { #target.rooted_native_borrow() },
            (Some(target), false) => quote! { #target.native_borrow() },
            (None, true) => {
                let ty = crate::type_inspect::erase_lifetimes(ty);
                quote! { <#ty as ::miniextendr_api::TryFromRoot<'_>>::NATIVE_BORROW }
            }
            (None, false) => quote! { <#ty as ::miniextendr_api::TryFromSexp>::NATIVE_BORROW },
        });
    }
    if values.is_empty() {
        return TokenStream::new();
    }
    if !preparations.is_empty() {
        return crate::rust_conversion_builder::two_pass_alias_guard(
            &metadata,
            &guarded_values,
            &preparations,
        );
    }
    let borrows = syn::Ident::new(
        "__miniextendr_native_borrows",
        proc_macro2::Span::mixed_site(),
    );
    quote! {{
        let #borrows = [#(#metadata),*];
        if ::miniextendr_api::from_r::borrow::needs_guard(&#borrows) {
            // SAFETY: arity was checked before reading argv; its arguments
            // remain rooted on R's thread inside the shim's unwind boundary.
            unsafe {
                ::miniextendr_api::from_r::borrow::assert_no_aliases(
                    [#(#values),*], #borrows,
                );
            }
        }
    }}
}

/// The prepared state of the shim argument at `index` (#1504), declared by
/// [`native_borrow_checks`] and read by [`argument`]. Keyed by position:
/// both generators know it, and the shims name their parameters
/// differently.
fn prepared_binding(index: usize) -> syn::Ident {
    format_ident!(
        "__mx_prepared_{}",
        index,
        span = proc_macro2::Span::mixed_site()
    )
}

/// Convert one shim argument with the C wrapper's structured error arm.
/// Arity and native alias checks must run first. Self handles and borrowed
/// external values are borrowed later ([`borrow`], [`external_borrow`]),
/// after the address checks; rooted views retain a local scope until the
/// method's return has been converted. `convert` says whether
/// the parameter reads through its own converter (#2110).
#[expect(
    clippy::too_many_arguments,
    reason = "one argument's position, names, type and flags, shared by both shim generators"
)]
pub(crate) fn argument(
    name: &syn::Ident,
    diagnostic_name: &str,
    ty: &syn::Type,
    impl_ty: &impl quote::ToTokens,
    index: usize,
    argv: &syn::Ident,
    target: Option<&syn::Ident>,
    convert: bool,
) -> TokenStream {
    let target = target.filter(|_| crate::type_inspect::self_ref_mutability(ty).is_none());
    let input = quote! { unsafe { *#argv.add(#index) } };
    let r_name = crate::r_wrapper_builder::normalize_r_arg_string(diagnostic_name);
    match Unconverted::of(ty, convert) {
        Some(Unconverted::Unevaluated(param)) => {
            let storage = format_ident!(
                "__mx_capture_{}",
                index,
                span = proc_macro2::Span::mixed_site()
            );
            let binding =
                crate::rust_conversion_builder::RustConversionBuilder::unevaluated_binding(
                    name,
                    &storage,
                    &r_name,
                    syn::spanned::Spanned::span(ty),
                    param,
                    quote!(::core::option::Option::None),
                );
            return quote! {
                let #storage = #input;
                #binding
            };
        }
        // The View passes the dots' list (#2134).
        Some(Unconverted::Dots) => {
            let storage = format_ident!(
                "__mx_dots_{}",
                crate::naming::unraw(name),
                span = proc_macro2::Span::mixed_site()
            );
            return quote! {
                let #storage = ::miniextendr_api::dots::Dots { inner: #input };
                let #name = &#storage;
            };
        }
        // The View passes the R object; [`external_borrow`] borrows the
        // handle after the address checks (#2134).
        Some(Unconverted::External(external)) => {
            let self_ty: syn::Type = syn::parse_quote!(#impl_ty);
            // The error arm reads no witness: the handle's error is the
            // `SexpError` of every external argument.
            let err_arm =
                crate::rust_conversion_builder::shim_conversion_err_arm(&r_name, ty, None, None);
            return crate::externalptr_args::handle_conversion(
                name,
                &input,
                ty,
                &external,
                Some(&self_ty),
                target,
                err_arm,
            );
        }
        None => {}
    }
    if crate::type_inspect::is_mutable_reference(ty, convert)
        && let Some(stmt) = crate::type_inspect::static_rooted_view_binding(name, ty)
    {
        return stmt;
    }
    // The remaining raw conversions read the slot inside the converter's
    // unsafe block. Rooted conversions read it when creating the root.
    let input = quote! { *#argv.add(#index) };
    let (setup, binding, mut read_ty, mut conversion, rooted) = if let Some(mutable) =
        crate::type_inspect::self_ref_mutability(ty)
    {
        let handle = handle_ident(name);
        let mutability = mutable.then(|| quote!(mut));
        let read_ty: syn::Type = syn::parse_quote!(::miniextendr_api::ExternalPtr<#impl_ty>);
        let conversion = quote! {
            unsafe { <#read_ty as ::miniextendr_api::TryFromSexp>::__mx_read(#input) }
        };
        (
            TokenStream::new(),
            quote!(#mutability #handle),
            read_ty,
            conversion,
            false,
        )
    } else if crate::type_inspect::is_rooted_view(ty)
        || crate::type_inspect::is_rooted_reference(ty, convert)
    {
        if let Some(stmt) = crate::type_inspect::static_rooted_view_binding(name, ty) {
            return stmt;
        }
        let slot = format_ident!(
            "__mx_root_{}",
            crate::naming::unraw(name),
            span = proc_macro2::Span::mixed_site()
        );
        let read_ty = crate::type_inspect::erase_lifetimes(ty);
        let conversion = quote! {
            <#read_ty as ::miniextendr_api::TryFromRoot<'_>>::try_from_root(unsafe {
                #slot.rooted(*#argv.add(#index))
            })
        };
        (
            quote! { let #slot = unsafe { ::miniextendr_api::gc_protect::ProtectScope::new() }; },
            quote!(#name),
            read_ty,
            conversion,
            true,
        )
    } else {
        // `native_borrow_checks` declared its prepared state.
        let prepared = prepared_binding(index);
        let erased = crate::type_inspect::erase_lifetimes(ty);
        let conversion = quote_spanned! {syn::spanned::Spanned::span(ty)=>
            unsafe { ::miniextendr_api::from_r::prepared::convert::<#erased>(#prepared, *#argv.add(#index)) }
        };
        (
            TokenStream::new(),
            quote!(#name),
            ty.clone(),
            conversion,
            false,
        )
    };
    if rooted && crate::type_inspect::is_rooted_list(ty) {
        let slot = format_ident!(
            "__mx_root_{}",
            crate::naming::unraw(name),
            span = proc_macro2::Span::mixed_site()
        );
        (conversion, read_ty) = crate::rust_conversion_builder::rooted_conversion(
            ty,
            target,
            &prepared_binding(index),
            &quote! { #slot.rooted(*#argv.add(#index)) },
        );
    } else if let Some(target) = target {
        read_ty = syn::parse_quote!(_);
        conversion = if rooted {
            let slot = format_ident!(
                "__mx_root_{}",
                crate::naming::unraw(name),
                span = proc_macro2::Span::mixed_site()
            );
            quote! { #target.rooted(unsafe { #slot.rooted(*#argv.add(#index)) }) }
        } else {
            let prepared = prepared_binding(index);
            quote! { unsafe { #target.convert_prepared(#prepared, *#argv.add(#index)) } }
        };
    }
    let bind = (!rooted && crate::type_inspect::self_ref_mutability(ty).is_none())
        .then(|| crate::rust_conversion_builder::bind_call(name));
    let err_arm = crate::rust_conversion_builder::shim_conversion_err_arm(
        &r_name,
        ty,
        (!rooted).then_some(&read_ty),
        target.filter(|_| !rooted),
    );
    quote! {
        #setup
        let #binding: #read_ty = match #conversion {
            ::core::result::Result::Ok(__mx_ok) => __mx_ok,
            #err_arm
        };
        #bind
    }
}

/// A shim's receiver address for [`alias_checks`]: the value inside the
/// receiver's `RefCell`, comparable with `ExternalPtr::as_ptr` of a `&Self`
/// argument.
pub(crate) fn cell_address(cell: &syn::Ident) -> TokenStream {
    quote! { #cell.as_ptr().cast_const().cast::<::core::ffi::c_void>() }
}

/// Borrow a shim's receiver from its `RefCell` for the rest of the shim:
/// shared for `&self`, exclusive for `&mut self`. A call still running on the
/// same object makes this raise the `miniextendr_borrow_conflict` error.
pub(crate) fn receiver_borrow(
    cell: &syn::Ident,
    guard: &syn::Ident,
    self_ref: &syn::Ident,
    mutable: bool,
) -> TokenStream {
    if mutable {
        quote! {
            let mut #guard = ::miniextendr_api::externalptr::borrow_value_mut(#cell);
            let #self_ref = &mut *#guard;
        }
    } else {
        quote! {
            let #guard = ::miniextendr_api::externalptr::borrow_value(#cell);
            let #self_ref = &*#guard;
        }
    }
}

pub(crate) fn handle_ident(name: &syn::Ident) -> syn::Ident {
    format_ident!(
        "__extptr_{}",
        crate::naming::unraw(name),
        span = proc_macro2::Span::mixed_site()
    )
}

/// Borrow a `&Self` argument's value for the rest of the shim, exclusively
/// for `&mut Self`, as a C wrapper borrows a `&T` / `&mut T` argument
/// (#2106): a call still running on the object makes the borrow raise the
/// `miniextendr_borrow_conflict` error. The handle [`argument`] made roots the
/// pointer of a class-wrapped argument. Runs after [`alias_checks`].
pub(crate) fn borrow(name: &syn::Ident, mutable: bool) -> TokenStream {
    let handle = handle_ident(name);
    let guard = format_ident!(
        "__mx_guard_{}",
        crate::naming::unraw(name),
        span = proc_macro2::Span::mixed_site()
    );
    if mutable {
        quote! {
            let mut #guard = #handle.borrow_mut();
            let #name = &mut *#guard;
        }
    } else {
        quote! {
            let #guard = #handle.borrow();
            let #name = &*#guard;
        }
    }
}

/// Borrow a borrowed external argument (`&T`, `&mut T`, a view, or a `Vec`
/// or `Option` of one) from the handle [`argument`] converted, for the rest of
/// the shim, as a C wrapper borrows it (#2106, #2134). Nothing for any other
/// argument. `inferred`: the handle's type came from a copied signature's
/// witness, so the borrow infers `T` from it.
pub(crate) fn external_borrow(
    name: &syn::Ident,
    ty: &syn::Type,
    convert: bool,
    impl_ty: &impl quote::ToTokens,
    inferred: bool,
) -> TokenStream {
    let Some(Unconverted::External(external)) = Unconverted::of(ty, convert) else {
        return TokenStream::new();
    };
    // Refused in place of its conversion, which left no handle.
    if crate::type_inspect::static_lifetime(ty).is_some() {
        return TokenStream::new();
    }
    let self_ty: syn::Type = syn::parse_quote!(#impl_ty);
    let value =
        (!inferred).then(|| crate::externalptr_args::replace_self(&external.value, Some(&self_ty)));
    crate::externalptr_args::arg_borrow(name, &external, value.as_ref())
}

/// Reject overlapping Self arguments before any of their references exist.
/// Shared/shared pairs are allowed. Reentrant access remains a separate concern.
pub(crate) fn alias_checks(
    ty: &impl quote::ToTokens,
    handles: &[(syn::Ident, bool, String)],
    receiver: Option<(TokenStream, bool)>,
) -> TokenStream {
    let mut pointers: Vec<_> = handles
        .iter()
        .map(|(handle, mutable, name)| {
            (
                quote!(#handle.as_ptr().cast::<::core::ffi::c_void>()),
                *mutable,
                name.clone(),
            )
        })
        .collect();
    if let Some((pointer, mutable)) = receiver {
        pointers.insert(0, (pointer, mutable, "self".to_owned()));
    }
    let mut checks = Vec::new();
    for (index, (left, left_mut, left_name)) in pointers.iter().enumerate() {
        for (right, right_mut, right_name) in &pointers[index + 1..] {
            if *left_mut || *right_mut {
                let message = format!(
                    "trait arguments '{left_name}' and '{right_name}' alias the same object while one is mutable"
                );
                checks.push(quote! {
                    ::core::assert!(!::core::ptr::eq(#left, #right), #message);
                });
            }
        }
    }
    if checks.is_empty() {
        TokenStream::new()
    } else {
        // Distinct zero-sized allocations can have identical data addresses.
        quote! { if ::core::mem::size_of::<#ty>() != 0 { #(#checks)* } }
    }
}

#[cfg(test)]
mod tests;
