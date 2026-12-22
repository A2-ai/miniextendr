//! `#[derive(TryFromSexp)]` / `#[derive(IntoR)]` — forward R↔Rust conversions
//! from a single-field newtype to its inner type. `#[derive(IsNA)]` uses
//! the same parser to forward native missing-value detection.
//!
//! For a newtype `struct UserId(Uuid)` (or `struct UserId { inner: Uuid }`):
//!
//! - `#[derive(TryFromSexp)]` generates the R → Rust direction: a scalar
//!   `TryFromSexp` impl that forwards to the inner type, plus a
//!   `miniextendr_api::TryFromSexpElement` marker impl. The marker lets
//!   the container blankets in `miniextendr_api::newtype` light up
//!   `Vec<UserId>` / `Option<UserId>` / `Vec<Option<UserId>>` — see issues
//!   #844 and #1766.
//! - `#[derive(IntoR)]` generates the Rust → R direction: a scalar `IntoR` impl
//!   that forwards to the inner type, plus
//!   `IntoROptionElement` (for `Option`), `IntoRNewtype` (for `Vec<Option>`)
//!   and `IntoRVecElement` (for `Vec`).
//!
//! Direction is chosen by *which* derive you list. Some inner types are
//! convertible in only one direction (a compiled `regex::Regex` reads from R
//! but cannot be written back): derive only `TryFromSexp` for those.
//!
//! ```ignore
//! #[derive(TryFromSexp)]            // R -> Rust only
//! struct Pattern(regex::Regex);
//!
//! #[derive(TryFromSexp, IntoR)]     // round-trip
//! struct UserId(uuid::Uuid);
//! ```
//!
//! `#[derive(TryFromSexp)]` takes one attribute, on the struct:
//! `#[try_from_sexp(validate = path::to::check)]`, with `check` a
//! `fn(SEXP) -> Result<(), E>` and `E: Into<SexpError>` (an `RError` or any
//! `RConditionData` type for a classed refusal, a `&str` or `String` for a
//! plain message, #1947). It becomes
//! `TryFromSexpElement::check_sexp`, which the
//! scalar impl and every container run on the R value before the inner type
//! reads it (#1815). The scalar impl's error is then `SexpError`, so the inner
//! type's error must convert into it.
//!
//! Do not derive both `IntoR` and `MatchArg` on the same type: both would feed
//! the single `IntoR for Vec<T>` blanket slot and collide (E0119).

use proc_macro2::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, Fields, Type};

/// The single field of a newtype: its inner type plus how to wrap/unwrap it.
struct Newtype {
    inner: Type,
    /// `Some(field_ident)` for named newtypes, `None` for tuple newtypes.
    named_field: Option<syn::Ident>,
}

impl Newtype {
    /// `Self(<val>)` or `Self { field: <val> }`.
    fn wrap(&self, val: &TokenStream) -> TokenStream {
        match &self.named_field {
            Some(field) => quote! { Self { #field: #val } },
            None => quote! { Self(#val) },
        }
    }

    /// `<binding>.0` or `<binding>.field`.
    fn unwrap(&self, binding: &TokenStream) -> TokenStream {
        match &self.named_field {
            Some(field) => quote! { #binding.#field },
            None => quote! { #binding.0 },
        }
    }
}

fn parse_newtype(input: &DeriveInput) -> syn::Result<Newtype> {
    let data = match &input.data {
        Data::Struct(data) => data,
        _ => {
            return Err(syn::Error::new(
                crate::util::data_keyword_span(&input.data),
                "this derive only works on single-field newtype structs",
            ));
        }
    };
    match &data.fields {
        Fields::Unnamed(fields) if fields.unnamed.len() == 1 => Ok(Newtype {
            inner: fields.unnamed.first().unwrap().ty.clone(),
            named_field: None,
        }),
        Fields::Named(fields) if fields.named.len() == 1 => {
            let field = fields.named.first().unwrap();
            Ok(Newtype {
                inner: field.ty.clone(),
                named_field: Some(field.ident.clone().unwrap()),
            })
        }
        fields => Err(crate::util::field_count_error(
            &input.ident,
            fields,
            "this derive requires a struct with exactly one field",
        )),
    }
}

/// Build a `where` clause that merges the struct's existing predicates with
/// extra predicates (the `Inner: Trait` bounds the forwarding impl requires).
fn where_with(base: Option<&syn::WhereClause>, extra: &[TokenStream]) -> TokenStream {
    let mut preds: Vec<TokenStream> = base
        .iter()
        .flat_map(|w| w.predicates.iter().map(|p| quote! { #p }))
        .collect();
    preds.extend(extra.iter().cloned());
    quote! { where #(#preds),* }
}

/// The `#[try_from_sexp(...)]` options of `#[derive(TryFromSexp)]`.
#[derive(Default)]
struct TryFromSexpOptions {
    /// `validate = path`: the newtype's `TryFromSexpElement::check_sexp`.
    validate: Option<syn::Path>,
}

/// Read the struct's `#[try_from_sexp(...)]` attributes. The only key is
/// `validate = path`; any other key, a repeated `validate`, or the attribute on
/// the field is a spanned error.
fn parse_try_from_sexp_options(input: &DeriveInput) -> syn::Result<TryFromSexpOptions> {
    let mut options = TryFromSexpOptions::default();
    for attr in input
        .attrs
        .iter()
        .filter(|a| a.path().is_ident("try_from_sexp"))
    {
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("validate") {
                if options.validate.is_some() {
                    return Err(meta.error("duplicate `validate` in `#[try_from_sexp(...)]`"));
                }
                options.validate = Some(meta.value()?.parse()?);
                Ok(())
            } else {
                Err(meta.error(
                    "unknown `#[try_from_sexp(...)]` key; the only key is `validate = path::to::check`",
                ))
            }
        })?;
    }
    if let Data::Struct(data) = &input.data {
        for field in &data.fields {
            if let Some(attr) = field
                .attrs
                .iter()
                .find(|a| a.path().is_ident("try_from_sexp"))
            {
                return Err(syn::Error::new_spanned(
                    attr,
                    "`#[try_from_sexp(...)]` goes on the struct, not on its field",
                ));
            }
        }
    }
    Ok(options)
}

/// `#[derive(TryFromSexp)]`: scalar forwarding `TryFromSexp` + `TryFromSexpElement` marker.
///
/// With `#[try_from_sexp(validate = path)]` the marker's `check_sexp` calls
/// `path`, and the scalar impl runs it before the inner conversion, with
/// `SexpError` as its error (the inner type's error converts into it).
pub fn derive_try_from_sexp(input: DeriveInput) -> syn::Result<TokenStream> {
    let nt = parse_newtype(&input)?;
    let options = parse_try_from_sexp_options(&input)?;
    let inner = &nt.inner;
    let name = &input.ident;
    let (impl_generics, ty_generics, _) = input.generics.split_for_impl();
    let base_where = &input.generics.where_clause;

    let wrap_val = nt.wrap(&quote! { val });
    let wrap_inner = nt.wrap(&quote! { inner });
    let field = nt.unwrap(&quote! { self });
    let inner_converts = quote! { #inner: ::miniextendr_api::TryFromSexp };
    let inner_try_from =
        quote! { unsafe { <#inner as ::miniextendr_api::TryFromSexp>::__mx_read(sexp) } };
    let inner_try_from_unchecked = quote! {
        unsafe { <#inner as ::miniextendr_api::TryFromSexp>::try_from_sexp_unchecked(sexp) }
    };

    // Without `validate` the scalar impl is the inner type's, error and all.
    // With it, the check runs first and both errors become `SexpError`, the
    // error every container of the newtype has.
    // The preparation hooks forward too (#1504), so a newtype of an `Either`
    // keeps the arm its conversion takes: without them the alias check would
    // take both arms. `validate` runs once, in the preparation; materializing
    // the prepared arm skips it.
    let inner_prepare = quote! {
        unsafe { <#inner as ::miniextendr_api::TryFromSexp>::__mx_prepare(sexp) }
    };
    let inner_materialize = quote! {
        unsafe { <#inner as ::miniextendr_api::TryFromSexp>::__mx_materialize(sexp, arms) }
    };
    let (from_where, error, try_from, try_from_unchecked, prepare, materialize, check_sexp) =
        match &options.validate {
            None => (
                where_with(base_where.as_ref(), &[inner_converts]),
                quote! { <#inner as ::miniextendr_api::TryFromSexp>::Error },
                quote! { #inner_try_from.map(|val| #wrap_val) },
                quote! { #inner_try_from_unchecked.map(|val| #wrap_val) },
                quote! { #inner_prepare.map(|val| #wrap_val, |e| e) },
                quote! { #inner_materialize.map(|val| #wrap_val) },
                TokenStream::new(),
            ),
            Some(validate) => {
                let check = quote! {
                    <Self as ::miniextendr_api::TryFromSexpElement>::check_sexp(sexp)?;
                };
                (
                    where_with(
                        base_where.as_ref(),
                        &[
                            inner_converts,
                            quote! {
                                <#inner as ::miniextendr_api::TryFromSexp>::Error:
                                    ::core::convert::Into<::miniextendr_api::from_r::SexpError>
                            },
                        ],
                    ),
                    quote! { ::miniextendr_api::from_r::SexpError },
                    quote! {
                        #check
                        #inner_try_from.map(|val| #wrap_val).map_err(::core::convert::Into::into)
                    },
                    quote! {
                        #check
                        #inner_try_from_unchecked.map(|val| #wrap_val).map_err(::core::convert::Into::into)
                    },
                    quote! {
                        if let ::core::result::Result::Err(e) =
                            <Self as ::miniextendr_api::TryFromSexpElement>::check_sexp(::miniextendr_api::Root::get(&sexp))
                        {
                            return ::miniextendr_api::from_r::prepared::Prepared::Failed(e);
                        }
                        #inner_prepare.map(|val| #wrap_val, ::core::convert::Into::into)
                    },
                    quote! {
                        #inner_materialize.map(|val| #wrap_val).map_err(::core::convert::Into::into)
                    },
                    quote! {
                        #[inline]
                        fn check_sexp(
                            sexp: ::miniextendr_api::SEXP,
                        ) -> ::core::result::Result<(), ::miniextendr_api::from_r::SexpError> {
                            #validate(sexp).map_err(::core::convert::Into::into)
                        }
                    },
                )
            }
        };

    // A method lifetime cannot shadow one of the newtype's lifetimes.
    let mut call = syn::Lifetime::new("'__mx_call", proc_macro2::Span::call_site());
    while input
        .generics
        .lifetimes()
        .any(|p| crate::naming::unraw(&p.lifetime.ident) == call.ident)
    {
        call.ident = quote::format_ident!("{}_", call.ident);
    }

    // `__mx_has_na` forwards too, so `no_na` on a newtype of a reading marker
    // (`struct Dose(AsNumeric)`) refuses what the marker reads as `NA`. So
    // does `__mx_input_has_na`, so a newtype arm of an `Either` is checked as
    // its inner type: `struct Table(DataFrame)` keeps its `NA` cells.
    let expectation = expectation_const(inner);
    Ok(quote! {
        #[automatically_derived]
        impl #impl_generics ::miniextendr_api::TryFromSexp for #name #ty_generics #from_where {
            type Error = #error;
            type Access = <#inner as ::miniextendr_api::TryFromSexp>::Access;

            #[inline]
            fn try_from_sexp(sexp: ::miniextendr_api::SEXP) -> ::core::result::Result<Self, #error> {
                // SAFETY: the trait requires the inner mode to be RawReadable.
                unsafe { <Self as ::miniextendr_api::TryFromSexp>::__mx_read(sexp) }
            }
            const NATIVE_BORROW: ::core::option::Option<::miniextendr_api::from_r::NativeBorrow> =
                <#inner as ::miniextendr_api::TryFromSexp>::NATIVE_BORROW;
            const CHARACTER_ONLY: bool = <#inner as ::miniextendr_api::TryFromSexp>::CHARACTER_ONLY;
            const R_EXPECTATION: ::core::option::Option<&'static str> = #expectation;
            #[inline]
            fn __mx_has_na(&self) -> bool {
                <#inner as ::miniextendr_api::TryFromSexp>::__mx_has_na(&#field)
            }
            #[inline]
            fn __mx_input_has_na(&self, input: ::miniextendr_api::SEXP) -> bool {
                <#inner as ::miniextendr_api::TryFromSexp>::__mx_input_has_na(&#field, input)
            }
            #[inline]
            unsafe fn __mx_read(sexp: ::miniextendr_api::SEXP) -> ::core::result::Result<Self, #error> {
                #try_from
            }
            #[inline]
            unsafe fn try_from_sexp_unchecked(sexp: ::miniextendr_api::SEXP) -> ::core::result::Result<Self, #error> {
                #try_from_unchecked
            }
            unsafe fn __mx_prepare<#call>(
                sexp: ::miniextendr_api::Root<#call>,
            ) -> ::miniextendr_api::from_r::prepared::Prepared<#call, Self>
            where Self: #call {
                #prepare
            }
            unsafe fn __mx_materialize(
                sexp: ::miniextendr_api::SEXP,
                arms: ::miniextendr_api::from_r::prepared::Arms,
            ) -> ::core::result::Result<Self, #error> {
                #materialize
            }
        }

        #[automatically_derived]
        impl #impl_generics ::miniextendr_api::TryFromSexpElement for #name #ty_generics #base_where {
            type Inner = #inner;
            #[inline]
            fn from_inner(inner: #inner) -> Self {
                #wrap_inner
            }
            #check_sexp
        }
    })
}

/// The newtype's `TryFromSexp::R_EXPECTATION`: what an argument of the
/// inner type must be, in R terms, so a newtype parameter or `Either` arm
/// reads as its inner type does (`struct Dose(AsNumeric)`: `a single
/// number`). The macro's own wording when it knows the inner type
/// ([`crate::r_preconditions::conversion_expectation`]), else the inner
/// type's constant, which a newtype of a newtype carries through.
fn expectation_const(inner: &Type) -> TokenStream {
    match crate::r_preconditions::conversion_expectation(inner, false) {
        Some(expected) => quote! { ::core::option::Option::Some(#expected) },
        None => quote! { <#inner as ::miniextendr_api::TryFromSexp>::R_EXPECTATION },
    }
}

/// `#[derive(IsNA)]`: delegate native missing-value detection to the field.
pub fn derive_is_na(input: DeriveInput) -> syn::Result<TokenStream> {
    let nt = parse_newtype(&input)?;
    let inner = &nt.inner;
    let name = &input.ident;
    let (impl_generics, ty_generics, _) = input.generics.split_for_impl();
    let is_na_where = where_with(
        input.generics.where_clause.as_ref(),
        &[
            quote! { #inner: ::miniextendr_api::IsNA },
            quote! { Self: ::miniextendr_api::RNativeType },
        ],
    );
    let value = nt.unwrap(&quote! { self });

    Ok(quote! {
        #[automatically_derived]
        impl #impl_generics ::miniextendr_api::IsNA for #name #ty_generics #is_na_where {
            #[inline]
            fn is_na(&self) -> bool {
                <#inner as ::miniextendr_api::IsNA>::is_na(&#value)
            }
        }
    })
}

/// The array conversion has one native blanket and concrete impls for
/// derived enums. Both enum kinds take character or factor inputs only.
pub(crate) fn array_element_impl(
    target: &TokenStream,
    generics: &syn::Generics,
    read: &TokenStream,
    write: &TokenStream,
) -> TokenStream {
    let (impl_generics, _, where_clause) = generics.split_for_impl();
    quote! {
        #[automatically_derived]
        impl #impl_generics ::miniextendr_api::newtype::ArrayElement for #target #where_clause {
            const CHARACTER_ONLY: bool = true;

            fn array_from_sexp<const __MX_LEN: usize>(sexp: ::miniextendr_api::SEXP)
                -> ::core::result::Result<[Self; __MX_LEN], ::miniextendr_api::SexpError>
            {
                #read(sexp)
            }

            fn slice_into_sexp(values: &[Self]) -> ::miniextendr_api::SEXP {
                #write(values)
            }
        }
    }
}

/// Concrete element impls share the optional return slot with `&T` (#2367).
/// A forwarding newtype (including an RFactor enum) converts through its
/// inner type. A plain MatchArg uses its canonical choice.
pub(crate) fn option_element_impl(
    target: &TokenStream,
    generics: &syn::Generics,
    inner: &TokenStream,
    convert: &TokenStream,
) -> TokenStream {
    let (impl_generics, _, where_clause) = generics.split_for_impl();
    quote! {
        #[automatically_derived]
        impl #impl_generics ::miniextendr_api::newtype::IntoROptionElement for #target #where_clause {
            type Repr = ::core::option::Option<#inner>;

            fn option_repr(value: ::core::option::Option<Self>) -> ::core::option::Option<#inner> {
                ::core::option::Option::map(value, #convert)
            }
        }
    }
}

/// `#[derive(IntoR)]` supplies the scalar conversion and the element
/// implementations for `Option`, `Vec` and `Vec<Option<_>>`.
pub fn derive_into_r(input: DeriveInput) -> syn::Result<TokenStream> {
    let nt = parse_newtype(&input)?;
    let inner = &nt.inner;
    let name = &input.ident;
    let (impl_generics, ty_generics, _) = input.generics.split_for_impl();
    let base_where = &input.generics.where_clause;

    let option_element = option_element_impl(
        &quote!(#name #ty_generics),
        &input.generics,
        &quote!(#inner),
        &quote!(::miniextendr_api::IntoRNewtype::into_inner),
    );
    let unwrap_self = nt.unwrap(&quote! { self });
    let unwrap_v = nt.unwrap(&quote! { v });
    let into_where = where_with(
        base_where.as_ref(),
        &[quote! { #inner: ::miniextendr_api::IntoR }],
    );
    // The Vec element impl forwards to `Vec<Inner>: IntoR`; gate it on that so a
    // newtype whose inner lacks a vector conversion still gets the scalar IntoR.
    let vec_elem_where = where_with(
        base_where.as_ref(),
        &[quote! { ::std::vec::Vec<#inner>: ::miniextendr_api::IntoR }],
    );

    Ok(quote! {
        #[automatically_derived]
        impl #impl_generics ::miniextendr_api::IntoR for #name #ty_generics #into_where {
            type Error = <#inner as ::miniextendr_api::IntoR>::Error;
            const OUTLIVES_CALL: bool = <#inner as ::miniextendr_api::IntoR>::OUTLIVES_CALL;
            #[inline]
            fn try_into_sexp(self) -> ::core::result::Result<::miniextendr_api::SEXP, <#inner as ::miniextendr_api::IntoR>::Error> {
                <#inner as ::miniextendr_api::IntoR>::try_into_sexp(#unwrap_self)
            }
            #[inline]
            unsafe fn try_into_sexp_unchecked(self) -> ::core::result::Result<::miniextendr_api::SEXP, <#inner as ::miniextendr_api::IntoR>::Error> {
                unsafe { <#inner as ::miniextendr_api::IntoR>::try_into_sexp_unchecked(#unwrap_self) }
            }
            #[inline]
            fn into_sexp(self) -> ::miniextendr_api::SEXP {
                <#inner as ::miniextendr_api::IntoR>::into_sexp(#unwrap_self)
            }
            #[inline]
            unsafe fn into_sexp_unchecked(self) -> ::miniextendr_api::SEXP {
                unsafe { <#inner as ::miniextendr_api::IntoR>::into_sexp_unchecked(#unwrap_self) }
            }
        }

        #[automatically_derived]
        impl #impl_generics ::miniextendr_api::IntoRNewtype for #name #ty_generics #base_where {
            type Inner = #inner;
            #[inline]
            fn into_inner(self) -> #inner {
                #unwrap_self
            }
        }

        #option_element

        #[automatically_derived]
        impl #impl_generics ::miniextendr_api::IntoRVecElement for #name #ty_generics #vec_elem_where {
            const OUTLIVES_CALL: bool =
                <::std::vec::Vec<#inner> as ::miniextendr_api::IntoR>::OUTLIVES_CALL;

            #[inline]
            fn elements_into_sexp(values: ::std::vec::Vec<Self>) -> ::miniextendr_api::SEXP {
                <::std::vec::Vec<#inner> as ::miniextendr_api::IntoR>::into_sexp(
                    ::core::iter::Iterator::collect::<::std::vec::Vec<#inner>>(
                        ::core::iter::Iterator::map(::core::iter::IntoIterator::into_iter(values), |v| #unwrap_v)
                    )
                )
            }
        }
    })
}

#[cfg(test)]
mod tests;
