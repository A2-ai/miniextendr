//! # List and Preference Derive Macros
//!
//! This module implements derive macros for bidirectional Rust struct <-> R list
//! conversion, plus "preference" derives that control how a type is converted to R
//! when returned from `#[miniextendr]` functions.
//!
//! ## List Derives
//!
//! - `#[derive(IntoList)]` -- Rust struct -> R named/unnamed list
//! - `#[derive(TryFromList)]` -- R list -> Rust struct
//!
//! ## Preference Derives
//!
//! These derives select the `IntoR` strategy for a type. Only one
//! preference derive should be applied to a given type:
//!
//! - `#[derive(PreferList)]` -- convert via `IntoList::into_list`
//! - `#[derive(PreferExternalPtr)]` -- wrap in `ExternalPtr::new`
//! - `#[derive(PreferRNativeType)]` -- convert via `AsRNative` wrapper
//!
//! Stacking two of them is a conflict: each derive emits a fixed-name marker const
//! (`prefer_conflict_marker`), so a second `Prefer*` produces a guided
//! "duplicate definitions" error pointing at the call-site `As*` wrappers as the
//! way to choose a representation per return value (see #870).
//!
//! ## Struct Attributes
//!
//! - `#[into_list(class = "a")]` / `#[into_list(class = ["a", "b"])]` -- the
//!   `class` attribute `IntoList` sets on the list: exactly these classes, no
//!   implicit `"list"`. `TryFromList` does not check a list's class.
//!
//! ## Field Attributes
//!
//! Reading is R to Rust (`TryFromList`), writing is Rust to R (`IntoList`).
//!
//! - `#[list(skip)]` -- neither read nor write this field.
//! - `#[list(skip_read)]` -- write this field, but don't read it.
//! - `#[list(skip_write)]` -- read this field, but don't write it.
//!
//! A field that is not read is filled with `Default::default()`.

use proc_macro2::TokenStream;
use quote::quote;
use syn::{DeriveInput, Fields, LitStr, parse_quote, spanned::Spanned};

/// The classes a struct's `#[into_list(class = ...)]` gives its list, if any.
///
/// Takes `class = "a"` or `class = ["a", "b"]`. Refuses an empty list, an
/// empty name, a repeated `class` option, any other option, and `"factor"`:
/// R's `class<-` raises an error for a factor class on anything but an integer
/// vector.
fn struct_classes(input: &DeriveInput) -> syn::Result<Option<Vec<LitStr>>> {
    let mut classes: Option<Vec<LitStr>> = None;

    for attr in &input.attrs {
        if attr.path().is_ident("list") {
            return Err(syn::Error::new_spanned(
                attr,
                "#[list(...)] goes on a field; a struct takes #[into_list(class = ...)]",
            ));
        }
        if !attr.path().is_ident("into_list") {
            continue;
        }

        attr.parse_nested_meta(|meta| {
            if !meta.path.is_ident("class") {
                return Err(
                    meta.error("unknown #[into_list(...)] option on a struct; supported: class")
                );
            }
            if classes.is_some() {
                return Err(meta.error("duplicate `class` option"));
            }

            let value = meta.value()?;
            let names: Vec<LitStr> = if value.peek(syn::token::Bracket) {
                let content;
                syn::bracketed!(content in value);
                content
                    .parse_terminated(<LitStr as syn::parse::Parse>::parse, syn::Token![,])?
                    .into_iter()
                    .collect()
            } else {
                vec![value.parse()?]
            };

            if names.is_empty() {
                return Err(meta.error("`class` needs at least one class name"));
            }
            for name in &names {
                match name.value().as_str() {
                    "" => return Err(syn::Error::new(name.span(), "a class name can't be empty")),
                    "factor" => {
                        return Err(syn::Error::new(
                            name.span(),
                            "a list can't have class \"factor\" (R refuses it on anything \
                             but an integer vector)",
                        ));
                    }
                    _ => {}
                }
            }

            classes = Some(names);
            Ok(())
        })?;
    }

    Ok(classes)
}

/// The directions a field's `#[list(...)]` options omit it from.
#[derive(Default)]
struct FieldSkip {
    /// `skip` or `skip_read`: `TryFromList` fills the field with
    /// `Default::default()` instead of reading it.
    read: bool,
    /// `skip` or `skip_write`: `IntoList` leaves the field out of the list.
    write: bool,
}

impl FieldSkip {
    /// Read the options of `field`. `skip_read` and `skip_write` together are
    /// `skip`.
    ///
    /// Refuses an unknown option, an option for a direction the field already
    /// skips, and any `#[into_list(...)]` option, since those go on the struct.
    fn of(field: &syn::Field) -> syn::Result<Self> {
        let mut skip = Self::default();

        for attr in &field.attrs {
            if attr.path().is_ident("into_list") {
                attr.parse_nested_meta(|meta| {
                    Err(meta.error(if meta.path.is_ident("class") {
                        "`class` is a struct option: put #[into_list(class = ...)] on the struct"
                    } else {
                        "unknown #[into_list(...)] option on a field; a field takes \
                         #[list(skip)], #[list(skip_read)] or #[list(skip_write)]"
                    }))
                })?;
            }
            if !attr.path().is_ident("list") {
                continue;
            }

            attr.parse_nested_meta(|meta| {
                let (read, write) = if meta.path.is_ident("skip") {
                    (true, true)
                } else if meta.path.is_ident("skip_read") {
                    (true, false)
                } else if meta.path.is_ident("skip_write") {
                    (false, true)
                } else {
                    return Err(meta.error(
                        "unknown #[list(...)] option; supported: skip, skip_read, skip_write",
                    ));
                };
                if read && skip.read {
                    return Err(meta.error(
                        "duplicate #[list(...)] option: this field is already skipped when \
                         reading a list",
                    ));
                }
                if write && skip.write {
                    return Err(meta.error(
                        "duplicate #[list(...)] option: this field is already skipped when \
                         writing a list",
                    ));
                }
                skip.read |= read;
                skip.write |= write;
                Ok(())
            })?;
        }

        Ok(skip)
    }
}

/// Derive `IntoList` for structs (Rust -> R).
///
/// Generates an `impl IntoList for T` that converts the struct into an R list:
/// - Named structs (`struct Foo { x: i32 }`) produce a named R list: `list(x = 1L)`
/// - Tuple structs (`struct Foo(i32, i32)`) produce an unnamed R list: `list(1L, 2L)`
/// - Unit structs (`struct Foo`) produce an empty R list: `list()`
///
/// Fields marked with `#[list(skip)]` or `#[list(skip_write)]` are excluded from the list.
/// Each written field's type must implement `IntoR` (enforced via where-clause bounds).
/// `#[into_list(class = ...)]` on the struct sets the list's `class` attribute.
///
/// A struct of two or more named fields is also a `VctrsPayload`: the record a
/// `#[miniextendr(vctrs)]` constructor returns.
///
/// Returns `Err` if applied to a non-struct type or if an unknown attribute is found.
pub fn derive_into_list(input: DeriveInput) -> syn::Result<TokenStream> {
    let classes = struct_classes(&input)?;
    let struct_data = match input.data {
        syn::Data::Struct(data) => data,
        _ => {
            return Err(syn::Error::new(
                crate::util::data_keyword_span(&input.data),
                "IntoList can only be derived for structs",
            ));
        }
    };

    let name = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();

    let mut bounds: Vec<syn::WherePredicate> = Vec::new();

    // The local holding self drops skipped fields while the finished
    // list is still rooted. Project by member to avoid introducing a
    // binding per field into the caller's scope.
    let row = syn::Ident::new("__mx_row", proc_macro2::Span::mixed_site());
    let mut names = Vec::new();
    let mut values = Vec::new();
    let mut types = Vec::new();
    for (index, field) in struct_data.fields.iter().enumerate() {
        if FieldSkip::of(field)?.write {
            continue;
        }
        let ty = &field.ty;
        bounds.push(parse_quote!(#ty: ::miniextendr_api::into_r::IntoR));
        types.push(ty);
        let member = if let Some(name) = &field.ident {
            names.push(crate::naming::ident_name(name));
            quote! { #name }
        } else {
            let index = syn::Index::from(index);
            quote! { #index }
        };
        values.push(quote! { #row.#member });
    }
    let names = matches!(struct_data.fields, Fields::Named(_)).then_some(names.as_slice());

    // Extend where-clause with bounds
    let mut where_clause = where_clause.cloned().unwrap_or_else(|| syn::WhereClause {
        where_token: <syn::Token![where]>::default(),
        predicates: syn::punctuated::Punctuated::new(),
    });
    for b in bounds {
        where_clause.predicates.push(b);
    }

    // Several named fields make a record of a vctrs class. A struct of one field
    // may have `#[derive(IntoR)]`, whose newtypes have their field's payload.
    let user_where_clause = &input.generics.where_clause;
    let payload = (names.is_some() && struct_data.fields.len() > 1).then(|| {
        quote! {
            impl #impl_generics ::miniextendr_api::VctrsPayload for #name #ty_generics #user_where_clause {
                const BASE: ::miniextendr_api::VctrsBase = ::miniextendr_api::VctrsBase::Record;
            }
        }
    });

    let setup = quote! { let #row = self; };
    let list = crate::list_macro::fixed_list(setup, &values, names, classes.as_deref());
    Ok(quote! {
        impl #impl_generics ::miniextendr_api::list::IntoList for #name #ty_generics #where_clause {
            const OUTLIVES_CALL: bool =
                true #(&& <#types as ::miniextendr_api::into_r::IntoR>::OUTLIVES_CALL)*;

            fn into_list(self) -> ::miniextendr_api::list::List {
                *#list
            }
        }
        #payload
    })
}

/// Derive `TryFromList` for structs (R -> Rust).
///
/// Generates an `impl TryFrom<List> for T` that extracts struct fields from an R list:
/// - Named structs: extract by field name from a named R list. A field whose
///   name appears more than once in the list is a `SexpError::DuplicateName`
///   error; other names, repeated or not, are ignored. An absent field is a
///   `SexpError::MissingField` error, unless its type is written `Option<T>`
///   or `Nullable<T>`, which read it as `NULL`. A refused value is a
///   `SexpError::Entry` with the field's name.
/// - Tuple structs: extract by position (index 0, 1, 2, ...), counting only
///   the fields that are read
/// - Unit structs: accept any list (no extraction needed)
///
/// Fields marked with `#[list(skip)]` or `#[list(skip_read)]` are filled with
/// `Default::default()`. Each read field must implement `TryFromSexp` with
/// raw-readable access.
/// The list's class is not checked: `#[into_list(class = ...)]` is validated,
/// then only `IntoList` uses it.
///
/// Returns `Err` if applied to a non-struct type or if an unknown attribute is found.
pub fn derive_try_from_list(input: DeriveInput) -> syn::Result<TokenStream> {
    struct_classes(&input)?;
    let struct_data = match input.data {
        syn::Data::Struct(data) => data,
        _ => {
            return Err(syn::Error::new(
                crate::util::data_keyword_span(&input.data),
                "TryFromList can only be derived for structs",
            ));
        }
    };

    let name = &input.ident;
    let mut generics = input.generics;
    // Each field is read from a bare child SEXP. The resulting struct must
    // not retain a borrow, even if a generic field supports borrowed reads.
    let mut fields = Vec::with_capacity(struct_data.fields.len());
    for field in &struct_data.fields {
        let ty = &field.ty;
        let skipped = FieldSkip::of(field)?.read;
        let bounds = &mut generics.make_where_clause().predicates;
        if skipped {
            bounds.push(syn::parse_quote_spanned! {ty.span()=> #ty: ::core::default::Default });
        } else {
            bounds.push(parse_quote!(#ty: ::miniextendr_api::TryFromSexp<Access: ::miniextendr_api::from_r::access::RawReadable>));
            // A field such as Vec<f64> returns SexpTypeError, not SexpError (#861).
            bounds.push(parse_quote!(::miniextendr_api::from_r::SexpError: ::core::convert::From<<#ty as ::miniextendr_api::TryFromSexp>::Error>));
        }
        fields.push((field, skipped));
    }
    let (impl_generics, ty_generics, where_clause) = generics.split_for_impl();

    // A user field must never shadow the list or offsets for later fields.
    let list = syn::Ident::new("__mx_list", proc_macro2::Span::mixed_site());
    let positions_ident = syn::Ident::new("__mx_positions", proc_macro2::Span::mixed_site());
    let from_list_body = match &struct_data.fields {
        // Named struct: extract by field name
        Fields::Named(_) => {
            // (field ident, field type, R name) of every field read from the list.
            let mut read_fields: Vec<(syn::Ident, &syn::Type, String)> = Vec::new();
            let mut field_inits: Vec<proc_macro2::TokenStream> = Vec::new();

            for (f, skipped) in fields {
                let ident = f.ident.clone().expect("a named field has a name");
                let ty = &f.ty;

                if skipped {
                    field_inits.push(quote! { #ident: ::core::default::Default::default() });
                    continue;
                }

                let name_str = crate::naming::ident_name(&ident);
                field_inits.push(quote! { #ident });
                read_fields.push((ident, ty, name_str));
            }

            // One pass over the list's names finds every field's element
            // (`List::__mx_field_positions`, which takes the names sorted).
            // A field name that appears twice in the list is a
            // `DuplicateName` error: the struct could keep only one of the
            // values. Repeated names that are not fields are ignored, as
            // unknown names are (#1754).
            let mut sorted_names: Vec<&str> =
                read_fields.iter().map(|(_, _, n)| n.as_str()).collect();
            sorted_names.sort_unstable();

            // Fetch the raw element, then convert, so a present field of the
            // wrong type reports its own conversion error, with the field's
            // name, and not a missing field. An absent `Option` / `Nullable`
            // field reads `NULL`, which is what R gives for `x$field` there.
            let field_extractions = read_fields.iter().map(|(ident, ty, name_str)| {
                let slot = sorted_names
                    .binary_search(&name_str.as_str())
                    .expect("the sorted list has every field name");
                let absent = if crate::type_inspect::is_optional_type(ty) {
                    quote! { .unwrap_or(::miniextendr_api::SEXP::nil()) }
                } else {
                    quote! {
                        .ok_or_else(|| ::miniextendr_api::from_r::SexpError::MissingField(::std::string::String::from(#name_str)))?
                    }
                };
                quote! {
                    let #ident: #ty = {
                        let __elem = #positions_ident[#slot]
                            .and_then(|__i| #list.get(__i))
                            #absent;
                        <#ty as ::miniextendr_api::from_r::TryFromSexp>::try_from_sexp(__elem)
                            .map_err(|__e| ::miniextendr_api::from_r::SexpError::Entry {
                                name: ::std::string::String::from(#name_str),
                                error: ::std::boxed::Box::new(::miniextendr_api::from_r::SexpError::from(__e)),
                            })?
                    };
                }
            });

            let positions = if read_fields.is_empty() {
                quote! {}
            } else {
                quote! {
                    let #positions_ident = #list.__mx_field_positions([#(#sorted_names),*])?;
                }
            };

            quote! {
                #positions
                #(#field_extractions)*
                ::core::result::Result::Ok(Self { #(#field_inits),* })
            }
        }

        // Tuple struct: extract by position
        Fields::Unnamed(_) => {
            let mut field_extractions = Vec::new();
            let mut ctor_args = Vec::new();
            let input_fields = fields.iter().filter(|(_, skipped)| !skipped).count();
            for (idx, (f, skipped)) in fields.into_iter().enumerate() {
                let ty = &f.ty;
                if skipped {
                    ctor_args.push(quote! { ::core::default::Default::default() });
                    continue;
                }

                let ident = syn::Ident::new(&format!("_field{idx}"), f.span());
                let idx_isize =
                    isize::try_from(field_extractions.len()).expect("field index fits in isize");
                field_extractions.push(quote! {
                    let #ident: #ty = #list.get_index::<#ty>(#idx_isize)?
                        .ok_or_else(|| ::miniextendr_api::from_r::SexpError::Length(
                            ::miniextendr_api::from_r::SexpLengthError {
                                expected: #input_fields,
                                actual: ::miniextendr_api::SexpExt::len(&#list.as_sexp()),
                            }
                        ))?;
                });
                ctor_args.push(quote! { #ident });
            }

            quote! {
                #(#field_extractions)*
                ::core::result::Result::Ok(Self( #(#ctor_args),* ))
            }
        }

        // Unit struct: just return Self
        Fields::Unit => {
            quote! { ::core::result::Result::Ok(Self) }
        }
    };

    let expand = quote! {
        impl #impl_generics ::core::convert::TryFrom<::miniextendr_api::list::List> for #name #ty_generics #where_clause {
            type Error = ::miniextendr_api::from_r::SexpError;

            fn try_from(#list: ::miniextendr_api::list::List) -> ::core::result::Result<Self, ::miniextendr_api::from_r::SexpError> {
                #from_list_body
            }
        }
    };

    Ok(expand)
}

/// Emit a fixed-name conflict marker so that stacking two `Prefer*` derives on a
/// single type produces a *guided* compile error instead of a cryptic `E0119`
/// conflicting-`IntoR`-implementation error.
///
/// Each `Prefer*` derive declares an inherent associated const with the **same**
/// self-describing name in an `impl #name` block. A type carries exactly one
/// representation default, so a second `Prefer*` derive makes rustc report a
/// `duplicate definitions with name ...` error (E0592) — and the duplicated
/// identifier itself spells out the fix: pick one type-level default, or choose a
/// representation per return value at the call site via the `As*` wrappers
/// (`AsList`, `AsExternalPtr`, `AsDataFrame`, ...).
///
/// This fires regardless of derive order and without any cross-derive attribute
/// inspection — each derive only needs to know its own fixed marker name. (The raw
/// E0119 on `IntoR` may still co-fire; the duplicate-marker error is the actionable
/// one because its identifier names both the conflict and the remedy.)
fn prefer_conflict_marker(input: &DeriveInput) -> TokenStream {
    let name = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();

    // Deliberately a NAMED const, not `const _: () = ...`: two stacked `Prefer*`
    // derives must emit the identical name so rustc's duplicate-definition
    // check (E0592) fires. An anonymous `const _` block never collides with
    // itself, which would silently remove this diagnostic — do not "clean up"
    // this into the anonymous form.
    quote! {
        #[allow(non_upper_case_globals, dead_code)]
        impl #impl_generics #name #ty_generics #where_clause {
            /// Stacking two `Prefer*` derives on one type is a conflict: a type has
            /// exactly one `IntoR` default. Keep a single `Prefer*`, or drop them all
            /// and choose a representation per return value with a call-site `As*`
            /// wrapper (`AsList`, `AsExternalPtr`, `AsDataFrame`, ...).
            const __miniextendr_conflicting_Prefer_derives__keep_ONE_or_use_call_site_As_wrappers: () = ();
        }
    }
}

/// Derive `PreferList`: emits an `IntoR` impl that converts to R by first calling
/// `IntoList::into_list`, then `into_sexp`.
///
/// The type must also derive `IntoList` for this to compile. The generated
/// `IntoR::Error` is `Infallible` (list conversion is infallible for valid structs).
pub fn derive_prefer_list(input: DeriveInput) -> TokenStream {
    let name = &input.ident;
    let mut generics = input.generics.clone();
    generics
        .make_where_clause()
        .predicates
        .push(syn::parse_quote!(Self: ::miniextendr_api::list::IntoList));
    let (impl_generics, ty_generics, where_clause) = generics.split_for_impl();
    let conflict_marker = prefer_conflict_marker(&input);

    let expand = quote! {
        impl #impl_generics ::miniextendr_api::into_r::IntoR for #name #ty_generics #where_clause {
            type Error = ::core::convert::Infallible;
            const OUTLIVES_CALL: bool =
                <Self as ::miniextendr_api::list::IntoList>::OUTLIVES_CALL;

            #[inline]
            fn try_into_sexp(self) -> ::core::result::Result<::miniextendr_api::SEXP, ::core::convert::Infallible> {
                ::core::result::Result::Ok(::miniextendr_api::IntoR::into_sexp(self))
            }

            #[inline]
            fn into_sexp(self) -> ::miniextendr_api::SEXP {
                ::miniextendr_api::IntoR::into_sexp(::miniextendr_api::list::IntoList::into_list(self))
            }

            #[inline]
            unsafe fn into_sexp_unchecked(self) -> ::miniextendr_api::SEXP {
                ::miniextendr_api::IntoR::into_sexp(::miniextendr_api::list::IntoList::into_list(self))
            }
        }

        #conflict_marker
    };

    expand
}

/// Derive `PreferExternalPtr`: emits an `IntoR` impl that wraps the value in
/// `ExternalPtr::new` before converting to SEXP.
///
/// The type must have a hand-written `TypedExternal` impl; `ExternalPtr` derive
/// already supplies `IntoR` and must not be combined with this derive.
/// The generated `IntoR::Error` is `Infallible`.
pub fn derive_prefer_externalptr(input: DeriveInput) -> TokenStream {
    let name = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
    let conflict_marker = prefer_conflict_marker(&input);

    let expand = quote! {
        impl #impl_generics ::miniextendr_api::into_r::IntoR for #name #ty_generics #where_clause {
            type Error = ::core::convert::Infallible;
            const OUTLIVES_CALL: bool = true;

            #[inline]
            fn try_into_sexp(self) -> ::core::result::Result<::miniextendr_api::SEXP, ::core::convert::Infallible> {
                ::core::result::Result::Ok(::miniextendr_api::IntoR::into_sexp(self))
            }

            #[inline]
            fn into_sexp(self) -> ::miniextendr_api::SEXP {
                ::miniextendr_api::IntoR::into_sexp(::miniextendr_api::externalptr::ExternalPtr::new(self))
            }

            #[inline]
            unsafe fn into_sexp_unchecked(self) -> ::miniextendr_api::SEXP {
                ::miniextendr_api::IntoR::into_sexp(::miniextendr_api::externalptr::ExternalPtr::new(self))
            }
        }

        #conflict_marker
    };

    expand
}

/// Derive `PreferRNativeType`: emits an `IntoR` impl that wraps the value in
/// `AsRNative(self)` before calling `IntoR::into_sexp`.
///
/// This routes conversion through native R vector allocation, bypassing list/ExternalPtr
/// paths. The type must also implement `RNativeType` for the `AsRNative` wrapper to compile.
/// The generated `IntoR::Error` is `Infallible`.
pub fn derive_prefer_rnative(input: DeriveInput) -> TokenStream {
    let name = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
    let conflict_marker = prefer_conflict_marker(&input);

    let expand = quote! {
        impl #impl_generics ::miniextendr_api::into_r::IntoR for #name #ty_generics #where_clause {
            type Error = ::core::convert::Infallible;

            #[inline]
            fn try_into_sexp(self) -> ::core::result::Result<::miniextendr_api::SEXP, ::core::convert::Infallible> {
                ::core::result::Result::Ok(::miniextendr_api::IntoR::into_sexp(self))
            }

            #[inline]
            fn into_sexp(self) -> ::miniextendr_api::SEXP {
                ::miniextendr_api::into_r::IntoR::into_sexp(
                    ::miniextendr_api::convert::AsRNative(self)
                )
            }

            #[inline]
            unsafe fn into_sexp_unchecked(self) -> ::miniextendr_api::SEXP {
                ::miniextendr_api::into_r::IntoR::into_sexp_unchecked(
                    ::miniextendr_api::convert::AsRNative(self)
                )
            }
        }

        #conflict_marker
    };

    expand
}

/// Derive `PreferVctrs`: emits an `IntoR` impl that converts the type to its R vctrs object
/// via `IntoVctrs::into_vctrs`.
///
/// Used alongside `#[derive(Vctrs)]` (which supplies the `IntoVctrs` impl) so the type can be
/// returned directly from `#[miniextendr]` functions instead of writing
/// `value.into_vctrs().map_err(...)` by hand. The generated `IntoR::Error` is
/// `VctrsBuildError`; a build failure surfaces in R as an error condition.
#[cfg(feature = "vctrs")]
pub fn derive_prefer_vctrs(input: DeriveInput) -> TokenStream {
    let name = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
    let conflict_marker = prefer_conflict_marker(&input);

    let expand = quote! {
        impl #impl_generics ::miniextendr_api::into_r::IntoR for #name #ty_generics #where_clause {
            type Error = ::miniextendr_api::vctrs::VctrsBuildError;

            #[inline]
            fn try_into_sexp(self) -> ::core::result::Result<::miniextendr_api::SEXP, ::miniextendr_api::vctrs::VctrsBuildError> {
                ::miniextendr_api::vctrs::IntoVctrs::into_vctrs(self)
            }

        }

        #conflict_marker
    };

    expand
}
