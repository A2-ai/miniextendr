//! Return-type rules shared by the `#[miniextendr]` generators.
//!
//! - [`returns_invisibly`]: whether a standalone fn's R wrapper returns
//!   invisibly, read from the return type's shape.
//! - [`output_is_result`]: the shallow `Result` check behind `unwrap_in_r`.
//! - Strict mode's checked conversions for lossy integer types, of a return
//!   value ([`strict_conversion_for_type`]).
//!
//! The return value's conversion itself is
//! [`crate::c_wrapper_builder::detect_return_handling`]'s.

/// Whether a standalone fn's R wrapper returns invisibly, read from the
/// return type's shape (a visibility marker or attribute overrides it, see
/// [`crate::type_inspect::resolve_visibility`]).
///
/// Invisible: no return type, `()`, `Option<()>`, `Result<(), ()>`, and
/// `Result<(), E>` unless `unwrap_in_r` hands the `Result` to R. Everything
/// else is visible. Names are matched by the last path segment; aliases are
/// not resolved.
pub(crate) fn returns_invisibly(output: &syn::ReturnType, unwrap_in_r: bool) -> bool {
    let ty = match output {
        syn::ReturnType::Default => return true,
        syn::ReturnType::Type(_, ty) => ty.as_ref(),
    };
    if is_unit(ty) {
        return true;
    }
    let syn::Type::Path(path) = ty else {
        return false;
    };
    let Some(segment) = path.path.segments.last() else {
        return false;
    };
    let ok_is_unit = crate::first_type_argument(segment).is_some_and(is_unit);
    if segment.ident == "Option" {
        return ok_is_unit;
    }
    if segment.ident == "Result" {
        let err_is_unit = crate::second_type_argument(segment).is_some_and(is_unit);
        return ok_is_unit && (err_is_unit || !unwrap_in_r);
    }
    false
}

/// `()`.
fn is_unit(ty: &syn::Type) -> bool {
    matches!(ty, syn::Type::Tuple(tuple) if tuple.elems.is_empty())
}

/// Returns `true` if the return type is `Result<T, E>` (shallow name check).
///
/// Does not resolve type aliases. Used to decide whether `unwrap_in_r` should
/// strip the `Result` wrapper before converting to SEXP.
pub(crate) fn output_is_result(output: &syn::ReturnType) -> bool {
    match output {
        syn::ReturnType::Type(_, ty) => matches!(
            ty.as_ref(),
            syn::Type::Path(p)
                if p.path
                    .segments
                    .last()
                    .map(|s| s.ident == "Result")
                    .unwrap_or(false)
        ),
        syn::ReturnType::Default => false,
    }
}

/// Scalar types whose conversion between R and Rust is potentially lossy.
///
/// R represents all integers as 32-bit and all reals as 64-bit doubles,
/// so types wider than `i32` (or unsigned) may overflow or lose precision.
/// In strict mode, these types use checked conversions that panic on overflow.
pub(crate) const LOSSY_SCALARS: &[&str] = &["i64", "u64", "isize", "usize"];

/// A contiguous return shape whose conversion can borrow its elements.
fn lossy_slice_element(ty: &syn::Type) -> Option<&syn::Type> {
    let elem = match ty {
        syn::Type::Reference(reference) => return lossy_slice_element(&reference.elem),
        syn::Type::Slice(slice) => slice.elem.as_ref(),
        syn::Type::Array(array) => array.elem.as_ref(),
        syn::Type::Paren(paren) => return lossy_slice_element(&paren.elem),
        syn::Type::Group(group) => return lossy_slice_element(&group.elem),
        _ if last_segment_ident(ty).is_some_and(|name| name == "Vec") => {
            first_type_arg_from_type(ty)?
        }
        _ if last_segment_ident(ty).is_some_and(|name| name == "Box") => {
            return lossy_slice_element(first_type_arg_from_type(ty)?);
        }
        _ => return None,
    };
    let name = last_segment_ident(elem)?.to_string();
    LOSSY_SCALARS.contains(&name.as_str()).then_some(elem)
}

fn strict_slice_conversion(
    ty: &syn::Type,
    result: &syn::Ident,
) -> Option<proc_macro2::TokenStream> {
    let elem = lossy_slice_element(ty)?;
    let container = crate::type_inspect::type_display(ty);
    Some(quote::quote! {
        ::miniextendr_api::strict::checked_slice_into_sexp::<#elem>(
            #container, ::core::convert::AsRef::as_ref(&#result)
        )
    })
}

/// Try to generate a strict conversion expression for a lossy return type.
///
/// Returns `Some(TokenStream)` if the type is a lossy scalar, `Option<lossy>`,
/// `Vec<lossy>`, `Vec<Option<lossy>>`, or one of the list-of-vectors shapes
/// `Option<Vec<lossy>>`, `Vec<Vec<lossy>>`, `Vec<Option<Vec<lossy>>>`.
/// Slices, boxed slices and arrays use the same checks, including optional
/// containers and rows. Otherwise `None` (falls through to standard `IntoR::into_sexp`).
pub(crate) fn strict_conversion_for_type(
    ty: &syn::Type,
    result_ident: &syn::Ident,
) -> Option<proc_macro2::TokenStream> {
    if let Some(conversion) = strict_slice_conversion(ty, result_ident) {
        return Some(conversion);
    }
    let optional = crate::type_inspect::option_inner_type(ty);
    let payload = optional.unwrap_or(ty);
    if last_segment_ident(payload)
        .is_some_and(|name| LOSSY_SCALARS.contains(&name.to_string().as_str()))
    {
        let value = if optional.is_some() {
            quote::quote!(#result_ident)
        } else {
            quote::quote!(::core::option::Option::Some(#result_ident))
        };
        return Some(quote::quote! {
            ::miniextendr_api::strict::checked_scalar_into_sexp::<#payload>(#value)
        });
    }
    if let Some(inner) = optional {
        let value = syn::Ident::new("__mx_strict_slice", proc_macro2::Span::mixed_site());
        let conversion = strict_slice_conversion(inner, &value)?;
        return Some(quote::quote! {
            match #result_ident {
                ::core::option::Option::Some(#value) => #conversion,
                ::core::option::Option::None => ::miniextendr_api::SEXP::nil(),
            }
        });
    }
    if last_segment_ident(ty)? != "Vec" {
        return None;
    }
    let inner = first_type_arg_from_type(ty)?;
    let optional = crate::type_inspect::option_inner_type(inner);
    let row = optional.unwrap_or(inner);
    let container = crate::type_inspect::type_display(ty);
    let values = quote::quote!(::core::iter::IntoIterator::into_iter(#result_ident));
    if let Some(elem) = lossy_slice_element(row) {
        let rows = if optional.is_some() {
            values
        } else {
            quote::quote!(::core::iter::Iterator::map(#values, ::core::option::Option::Some))
        };
        return Some(quote::quote! {
            ::miniextendr_api::strict::checked_rows_into_sexp::<#elem, _>(#container, #rows)
        });
    }
    if optional.is_some() && LOSSY_SCALARS.contains(&last_segment_ident(row)?.to_string().as_str())
    {
        return Some(quote::quote! {
            ::miniextendr_api::strict::checked_slice_into_sexp::<#row>(#container, &#result_ident)
        });
    }

    None
}

/// Extract the last path segment identifier from a type.
pub(crate) fn last_segment_ident(ty: &syn::Type) -> Option<&syn::Ident> {
    if let syn::Type::Path(p) = ty {
        p.path.segments.last().map(|s| &s.ident)
    } else {
        None
    }
}

/// Extract the first generic type argument from a type (e.g., `T` from `Vec<T>`).
pub(crate) fn first_type_arg_from_type(ty: &syn::Type) -> Option<&syn::Type> {
    if let syn::Type::Path(p) = ty {
        crate::first_type_argument(p.path.segments.last()?)
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
