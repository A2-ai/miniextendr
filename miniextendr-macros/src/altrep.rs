//! ALTREP registration code generation, and `#[derive(Altrep)]`.
//!
//! This module generates the full ALTREP registration stack for data structs:
//! `TypedExternal`, `AltrepClass`, `RegisterAltrep`, `IntoR`, linkme entry,
//! and `Ref`/`Mut` accessor types.
//!
//! # Usage
//!
//! `#[derive(Altrep)]` reads its elements from a field of the struct (a slice
//! or a standard collection), and the element type picks the R vector (an
//! `RFactor` enum makes a factor, `String` a character vector, `i32` an
//! integer vector, ...):
//! ```ignore
//! #[derive(Altrep)]
//! struct Dice<const N: usize>([Die; N]);
//! ```
//!
//! For types with field-based family derives (auto-generates trait impls):
//! ```ignore
//! #[derive(AltrepInteger)]
//! #[altrep(len = "len", elt = "value", class = "MyConstInt")]
//! struct MyConstInt { value: i32, len: usize }
//! ```
//!
//! For types with manual trait impls (lowlevel + registration, user writes data traits):
//! ```ignore
//! #[derive(AltrepInteger)]
//! #[altrep(manual, class = "MyCustom", serialize)]
//! struct MyCustomData { ... }
//!
//! impl AltrepLen for MyCustomData { ... }
//! impl AltIntegerData for MyCustomData { ... }
//! // Family derived from AltrepInteger — generates Altrep, AltVec, AltInteger, InferBase.
//! ```

use crate::altrep_derive::shape::{self, Selector, SliceField, SliceStorage};
use quote::quote;

/// Generates full ALTREP registration for a data struct.
///
/// Generates TypedExternal, AltrepClass, RegisterAltrep, IntoR, linkme entry, and Ref/Mut.
/// The struct must already implement the low-level ALTREP traits (via `impl_alt*_from_data!`
/// or `#[derive(AltrepInteger)]`) and `InferBase`. `input.generics` are the
/// ones [`shape::altrep_generics`] returns.
///
/// Concrete readers register at package init. Value types register on first use; a
/// generic one registers a class per instantiation on first conversion,
/// named `class_name` and the parameters (`Dice_5`), through
/// `generic_altrep_class`.
///
/// `field` is the struct field the vector reads, if the derive found one: a
/// snapshot field gets no `Mut` accessor, a walked one keeps the struct in
/// an `Indexed`, and a map one names the vector. `element_attributes` is set
/// for `#[derive(Altrep)]`, whose element type may bring attributes (a
/// factor's `levels` and `class`).
pub(crate) fn generate_direct_altrep_registration(
    input: &syn::DeriveInput,
    class_name: Option<&syn::LitStr>,
    field: Option<&SliceField>,
    element_attributes: bool,
    register_reader: bool,
) -> syn::Result<proc_macro2::TokenStream> {
    let ident = &input.ident;
    let visibility = &input.vis;
    let generics = &input.generics;
    let (impl_generics, ty_generics, where_clause) = generics.split_for_impl();
    // The type R's callbacks read from data1: `Self`, or the index over it.
    // A walked struct has an external pointer of its own inside the index,
    // which `Ref` hands out like any other struct's.
    let walked = field.is_some_and(SliceField::walked);
    let (owner, stored, source) = if walked {
        (
            quote! { ::miniextendr_api::altrep_data::Indexed<Self> },
            quote! { ::miniextendr_api::altrep_data::Indexed<#ident #ty_generics> },
            quote! { ptr.borrow().source.same_object() },
        )
    } else {
        (
            quote! { Self },
            quote! { #ident #ty_generics },
            quote! { ptr },
        )
    };
    let into_storage = walked.then(|| {
        quote! {
            fn into_storage(self) -> impl ::miniextendr_api::TypedExternal {
                <#owner as ::core::convert::From<Self>>::from(self)
            }
        }
    });
    let (class_name, span) = class_name.map_or_else(
        || (crate::naming::ident_name(ident), ident.span()),
        |name| (name.value(), name.span()),
    );
    let cstr = std::ffi::CString::new(class_name.as_str())
        .map_err(|_| syn::Error::new(span, "ALTREP class names cannot contain a NUL byte"))?;
    let class_cstr = syn::LitCStr::new(&cstr, span);
    let storage = crate::externalptr_derive::generate_altrep_storage(input, &class_name)?;

    let ref_ident = quote::format_ident!("{}Ref", ident);
    let mut_ident = quote::format_ident!("{}Mut", ident);

    let into_r_doc = format!(
        "Convert [`{}`] to an R ALTREP SEXP.\n\nIn debug builds, asserts that we're on R's main thread.",
        ident
    );
    let ref_doc = format!("Shared access to [`{ident}`] ALTREP data through `borrow()`.");
    let mut_doc =
        format!("Access to [`{ident}`] ALTREP data through `borrow()` and `borrow_mut()`.");

    // For persistent classes, emit a registration fn + a distributed_slice
    // entry pairing the fn pointer with its `#[no_mangle]` symbol name.
    //
    // The function is `pub extern "C-unwind"` with `#[unsafe(no_mangle)]` so that a
    // separate compilation unit (the WASM snapshot codegen path) can reference it
    // through a matching extern declaration. The unwind ABI lets registration
    // panics reach package initialization's guard instead of aborting at this shim.
    // The symbol is crate-prefixed for webR cross-package uniqueness (#1273).
    // The entry static carries the symbol string for the host-time snapshot
    // writer, so it does not have to recover the name from a fn pointer.
    //
    // The ident is used verbatim (no `.to_lowercase()`) to avoid case-collision footguns:
    // `MyType` vs `MYType` would both produce the same symbol name if lowercased.
    let altrep_reg_entry = if !register_reader || shape::is_generic(generics) {
        quote! {}
    } else {
        let reg_fn_name = crate::naming::altrep_reg_fn_ident(ident);
        let entry_ident = quote::format_ident!("__MX_ALTREP_REG_ENTRY_{}", ident);
        quote! {
            #[unsafe(no_mangle)]
            extern "C-unwind" fn #reg_fn_name() {
                <#ident as ::miniextendr_api::altrep_registration::RegisterAltrep>::get_or_init_class();
            }

            #[cfg_attr(not(target_arch = "wasm32"), ::miniextendr_api::linkme::distributed_slice(::miniextendr_api::registry::MX_ALTREP_REGISTRATIONS), linkme(crate = ::miniextendr_api::linkme))]
            #[allow(non_upper_case_globals)]
            static #entry_ident: ::miniextendr_api::registry::AltrepRegistration =
                ::miniextendr_api::registry::AltrepRegistration {
                    register: #reg_fn_name,
                    symbol: ::core::stringify!(#reg_fn_name),
                };
        }
    };

    // One class per instantiation of a generic type: a `static` in a generic
    // fn would be shared by all of them.
    let get_or_init_class = if shape::is_generic(generics) {
        let parts = generics.params.iter().map(|param| match param {
            syn::GenericParam::Type(ty) => {
                let ty = &ty.ident;
                quote! { ::std::string::String::push_str(&mut __mx_name, ::core::any::type_name::<#ty>()); }
            }
            syn::GenericParam::Const(constant) => {
                let constant = &constant.ident;
                quote! { ::std::string::String::push_str(&mut __mx_name, &::std::string::ToString::to_string(&#constant)); }
            }
            syn::GenericParam::Lifetime(_) => quote! {},
        });
        quote! {
            ::miniextendr_api::altrep::generic_altrep_class::<#owner>(|| {
                let mut __mx_name = ::std::string::String::from(#class_name);
                #(
                    ::std::string::String::push(&mut __mx_name, '_');
                    #parts
                )*
                __mx_name
            })
        }
    } else {
        quote! {
            static CLASS: ::miniextendr_api::altrep::ClassCell =
                ::miniextendr_api::altrep::ClassCell::new();
            CLASS.get_or_init(move || {
                let cls = unsafe {
                    <#owner as ::miniextendr_api::altrep_data::InferBase>::make_class(
                        <#ident as ::miniextendr_api::altrep::AltrepClass>::CLASS_NAME.as_ptr(),
                        ::miniextendr_api::AltrepPkgName::as_ptr(),
                    )
                };
                unsafe {
                    <#owner as ::miniextendr_api::altrep_data::InferBase>::install_methods(cls);
                }
                cls
            })
        }
    };

    // The attributes of a new vector: its element's (a factor's `levels` and
    // `class`) and a map's names. The ALTREP holds data1, so only it is
    // protected.
    let element_attributes = element_attributes.then(|| {
        quote! { ::miniextendr_api::altrep_data::set_slice_altrep_attributes::<#owner>(altrep) }
    });
    let names = field
        .is_some_and(|field| field.storage == SliceStorage::Map)
        .then(|| quote! { ::miniextendr_api::altrep_data::set_map_altrep_names::<Self>(altrep) });
    let attributes = (element_attributes.is_some() || names.is_some()).then(|| {
        let setters = element_attributes.iter().chain(&names);
        quote! {
            unsafe fn init_attributes(altrep: ::miniextendr_api::SEXP) {
                #(unsafe { #setters };)*
            }
        }
    });

    // Snapshots may share the same immutable data1 across R duplicates.
    // Never hand out a safe mutable accessor to that source.
    let mutable_accessor = (!field.is_some_and(SliceField::snapshot)).then(|| quote! {
        #[doc = #mut_doc]
        #visibility struct #mut_ident #impl_generics (::miniextendr_api::externalptr::ExternalPtr<#ident #ty_generics>) #where_clause;

        impl #impl_generics ::miniextendr_api::TryFromSexp for #mut_ident #ty_generics #where_clause {
            type Error = ::miniextendr_api::SexpTypeError;

            ::miniextendr_api::owned_sexp!();
            fn try_from_sexp(sexp: ::miniextendr_api::SEXP) -> ::core::result::Result<Self, ::miniextendr_api::SexpTypeError> {
                use ::miniextendr_api::SEXPTYPE;

                if !::miniextendr_api::SexpExt::is_altrep(&sexp) {
                    return ::core::result::Result::Err(::miniextendr_api::SexpTypeError {
                        expected: <#ident #ty_generics as ::miniextendr_api::altrep::AltrepClass>::BASE.sexptype(),
                        actual: ::miniextendr_api::SexpExt::type_of(&sexp),
                    });
                }

                match unsafe { ::miniextendr_api::altrep_data1_as::<#ident #ty_generics>(sexp) } {
                    ::core::option::Option::Some(ptr) => ::core::result::Result::Ok(#mut_ident(ptr)),
                    ::core::option::Option::None => ::core::result::Result::Err(::miniextendr_api::SexpTypeError {
                        expected: SEXPTYPE::EXTPTRSXP,
                        actual: ::miniextendr_api::SexpExt::type_of(&sexp),
                    }),
                }
            }
        }

        impl #impl_generics #mut_ident #ty_generics #where_clause {
            /// Hold a shared borrow of the stored data.
            pub fn borrow(&self) -> ::miniextendr_api::ExternalPtrRef<'_, #ident #ty_generics> {
                self.0.borrow()
            }

            /// Hold an exclusive borrow of the stored data.
            pub fn borrow_mut(&self) -> ::miniextendr_api::ExternalPtrMut<'_, #ident #ty_generics> {
                self.0.borrow_mut()
            }
        }

    });

    let source_loc_doc = crate::source_location_doc(ident.span());

    Ok(quote! {
        // Shared ExternalPtr storage, including sidecars. No IntoExternalPtr
        // marker: conversion must produce the ALTREP, not its data1 pointer.
        #storage

        // AltrepClass — class name and base type. A generic type's classes
        // add their parameters to the name.
        #[doc = ::core::concat!("ALTREP class descriptor for [`", ::core::stringify!(#ident), "`].")]
        #[doc = #source_loc_doc]
        impl #impl_generics ::miniextendr_api::altrep::AltrepClass for #ident #ty_generics #where_clause {
            const CLASS_NAME: &'static ::core::ffi::CStr = #class_cstr;
            const BASE: ::miniextendr_api::altrep::RBase =
                <#owner as ::miniextendr_api::altrep_data::InferBase>::BASE;
        }

        // RegisterAltrep — class registration via InferBase
        #[doc = ::core::concat!("Registration entry point for [`", ::core::stringify!(#ident), "`] ALTREP class.")]
        #[doc = #source_loc_doc]
        impl #impl_generics ::miniextendr_api::altrep_registration::RegisterAltrep for #ident #ty_generics #where_clause {
            fn get_or_init_class() -> ::miniextendr_api::sys::altrep::R_altrep_class_t {
                #get_or_init_class
            }
            #into_storage
            #attributes
        }

        // IntoR — convert to R ALTREP SEXP (wraps self in ExternalPtr)
        #[doc = #into_r_doc]
        impl #impl_generics ::miniextendr_api::IntoR for #ident #ty_generics #where_clause {
            type Error = ::core::convert::Infallible;

            fn try_into_sexp(self) -> ::core::result::Result<::miniextendr_api::SEXP, ::core::convert::Infallible> {
                ::core::result::Result::Ok(::miniextendr_api::IntoR::into_sexp(self))
            }

            unsafe fn try_into_sexp_unchecked(self) -> ::core::result::Result<::miniextendr_api::SEXP, ::core::convert::Infallible> {
                ::core::result::Result::Ok(unsafe { ::miniextendr_api::IntoR::into_sexp_unchecked(self) })
            }

            fn into_sexp(self) -> ::miniextendr_api::SEXP {
                ::miniextendr_api::IntoR::into_sexp(::miniextendr_api::Altrep(self))
            }

            unsafe fn into_sexp_unchecked(self) -> ::miniextendr_api::SEXP {
                unsafe { ::miniextendr_api::IntoR::into_sexp_unchecked(::miniextendr_api::Altrep(self)) }
            }
        }

        // Ref/Mut accessor types for receiving ALTREP back from R
        #[doc = #ref_doc]
        #visibility struct #ref_ident #impl_generics (::miniextendr_api::externalptr::ExternalPtr<#ident #ty_generics>) #where_clause;

        impl #impl_generics ::miniextendr_api::TryFromSexp for #ref_ident #ty_generics #where_clause {
            type Error = ::miniextendr_api::SexpTypeError;

            ::miniextendr_api::owned_sexp!();
            fn try_from_sexp(sexp: ::miniextendr_api::SEXP) -> ::core::result::Result<Self, ::miniextendr_api::SexpTypeError> {
                use ::miniextendr_api::SEXPTYPE;

                if !::miniextendr_api::SexpExt::is_altrep(&sexp) {
                    return ::core::result::Result::Err(::miniextendr_api::SexpTypeError {
                        expected: <#ident #ty_generics as ::miniextendr_api::altrep::AltrepClass>::BASE.sexptype(),
                        actual: ::miniextendr_api::SexpExt::type_of(&sexp),
                    });
                }

                match unsafe { ::miniextendr_api::altrep_data1_as::<#stored>(sexp) } {
                    ::core::option::Option::Some(ptr) => ::core::result::Result::Ok(#ref_ident(#source)),
                    ::core::option::Option::None => ::core::result::Result::Err(::miniextendr_api::SexpTypeError {
                        expected: SEXPTYPE::EXTPTRSXP,
                        actual: ::miniextendr_api::SexpExt::type_of(&sexp),
                    }),
                }
            }
        }

        impl #impl_generics #ref_ident #ty_generics #where_clause {
            /// Hold a shared borrow of the stored data.
            pub fn borrow(&self) -> ::miniextendr_api::ExternalPtrRef<'_, #ident #ty_generics> {
                self.0.borrow()
            }
        }

        #mutable_accessor
        #altrep_reg_entry
    })
}

/// Entry point for `#[derive(Altrep)]`.
///
/// Reads the length and elements from the struct's field of a kind listed in
/// [`shape::FIELD_KINDS`] (`#[altrep(field = "name")]` picks one of several,
/// a tuple index works), and implements the hidden `AltrepSlice` for it:
/// miniextendr-api's impls over `AltrepSlice` give the low-level ALTREP
/// traits, with the R vector type chosen by the element's `AltrepElement`
/// impl. A field without positions (a list, set or map) implements `Walk`
/// instead, which the api's `Indexed` turns into an `AltrepSlice`. Then the
/// registration, as for the family derives.
///
/// `#[altrep(manual)]` generates the registration only (TypedExternal,
/// AltrepClass, RegisterAltrep, IntoR, linkme entry, Ref/Mut accessor
/// types), for a struct that implements the low-level ALTREP traits itself.
///
/// # Helper attributes
///
/// ```ignore
/// #[altrep(class = "CustomName")]  // override ALTREP class name (default: struct name)
/// #[altrep(field = "values")]      // the field to read, when there are several
/// #[altrep(manual)]                // registration only
/// ```
pub fn derive_altrep(mut input: syn::DeriveInput) -> syn::Result<proc_macro2::TokenStream> {
    let ident = &input.ident;
    match &input.data {
        syn::Data::Struct(_) => {}
        syn::Data::Enum(_) => {
            return Err(syn::Error::new(
                crate::util::data_keyword_span(&input.data),
                format!(
                    "`#[derive(Altrep)]` makes an R vector from a struct's slice field, and an \
                     enum is an element: derive `RFactor` on `{ident}` for a factor or \
                     `MatchArg` for a character vector, and put it in a field such as \
                     `[{ident}; N]` or `Vec<{ident}>`"
                ),
            ));
        }
        syn::Data::Union(_) => {
            return Err(syn::Error::new(
                crate::util::data_keyword_span(&input.data),
                "#[derive(Altrep)] can only be applied to structs",
            ));
        }
    }

    let mut class_name = None;
    let mut field = None::<Selector>;
    let mut manual = false;
    for attr in &input.attrs {
        if !attr.path().is_ident("altrep") {
            continue;
        }
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("class") {
                class_name = Some(meta.value()?.parse()?);
            } else if meta.path.is_ident("field") {
                let value: syn::LitStr = meta.value()?.parse()?;
                field = Some(Selector::parse(&value)?);
            } else if meta.path.is_ident("manual") {
                manual = true;
            } else {
                return Err(meta.error(
                    "unknown #[altrep(...)] attribute; expected `class`, `field` or `manual` \
                     (the family derives, `#[derive(AltrepInteger)]` ..., take the other options)",
                ));
            }
            Ok(())
        })?;
    }

    input.generics = shape::altrep_generics(&input.generics)?;

    if manual {
        if let Some(field) = field {
            return Err(syn::Error::new(
                field.span,
                "`field` reads the struct's slice, and `manual` means you implement the ALTREP \
                 traits yourself: use one",
            ));
        }
        return generate_direct_altrep_registration(&input, class_name.as_ref(), None, false, true);
    }

    let Some(slice) = shape::slice_field(&input, field.as_ref(), "Altrep")? else {
        return Err(syn::Error::new(
            input.ident.span(),
            format!(
                "`#[derive(Altrep)]` reads its elements from a field of the struct, and `{}` has none \
                 it can read: give it one of {}, or implement the ALTREP traits yourself and add \
                 `#[altrep(manual)]`",
                input.ident,
                shape::FIELD_KINDS
            ),
        ));
    };
    if shape::has_type_params(&input.generics) {
        shape::add_bound(
            &mut input.generics,
            &slice.elem,
            quote! { ::miniextendr_api::altrep_data::AltrepElement },
        );
    }

    let name = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
    let elem = &slice.elem;
    if slice.walked() {
        return generate_walked(
            &input,
            class_name.as_ref(),
            &slice,
            &quote! { #elem },
            &quote! { ::miniextendr_api::altrep_data::AltrepElement::altrep_value(value) },
        );
    }
    let values = slice.values();
    let reads = if slice.storage == SliceStorage::Deque {
        quote! {
            fn source_slice(&self) -> ::core::option::Option<&[#elem]> {
                ::core::option::Option::None
            }

            fn altrep_slice(&self) -> ::miniextendr_api::altrep_data::SliceValues<'_, #elem> {
                ::miniextendr_api::altrep_data::SliceValues::Deque(#values)
            }
        }
    } else {
        quote! {
            fn source_slice(&self) -> ::core::option::Option<&[#elem]> {
                ::core::option::Option::Some(#values)
            }
        }
    };
    let values_mut = match slice.values_mut() {
        Some(values_mut) => quote! { ::core::option::Option::Some(#values_mut) },
        None => quote! { ::core::option::Option::None },
    };
    let snapshot = slice.snapshot();
    let slice_impl = quote! {
        impl #impl_generics ::miniextendr_api::altrep_data::AltrepSlice for #name #ty_generics #where_clause {
            type Element = #elem;
            const SNAPSHOT: bool = #snapshot;

            #reads

            fn altrep_slice_mut(&mut self) -> ::core::option::Option<&mut [#elem]> {
                #values_mut
            }
        }
    };
    let registration = generate_direct_altrep_registration(
        &input,
        class_name.as_ref(),
        Some(&slice),
        true,
        false,
    )?;
    Ok(quote! {
        #slice_impl
        #registration
    })
}

/// The derives over a field that has no element `i`: a list, set or map.
///
/// The api reads such a struct through `Indexed`, so the derive only says how
/// to walk the field, in its own order: the elements, and a map's keys as the
/// names. `element` picks the R vector (`AltrepElement`), and `r_value` is
/// the R value of the element `value`, a `&T`.
pub(crate) fn generate_walked(
    input: &syn::DeriveInput,
    class_name: Option<&syn::LitStr>,
    field: &SliceField,
    element: &proc_macro2::TokenStream,
    r_value: &proc_macro2::TokenStream,
) -> syn::Result<proc_macro2::TokenStream> {
    let ident = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
    let member = &field.member;
    let walk = |part: proc_macro2::TokenStream,
                element: &proc_macro2::TokenStream,
                entry: proc_macro2::TokenStream,
                r_value: &proc_macro2::TokenStream| {
        quote! {
            impl #impl_generics ::miniextendr_api::altrep_data::Walk<#part> for #ident #ty_generics #where_clause {
                type Element = #element;

                fn walk(&self) -> impl ::core::iter::ExactSizeIterator<
                    Item = ::miniextendr_api::altrep_data::ValueOf<'_, Self::Element>,
                > {
                    ::core::iter::Iterator::map(
                        ::core::iter::IntoIterator::into_iter(&self.#member),
                        |#entry| #r_value,
                    )
                }
            }
        }
    };
    let elements = quote! { ::miniextendr_api::altrep_data::Elements };
    let walks = if field.storage == SliceStorage::Map {
        let values = walk(elements, element, quote! { (_, value) }, r_value);
        let names = walk(
            quote! { ::miniextendr_api::altrep_data::Names },
            &quote! { ::std::string::String },
            quote! { (key, _) },
            &quote! { ::core::option::Option::Some(::std::string::String::as_str(key)) },
        );
        quote! { #values #names }
    } else {
        walk(elements, element, quote! { value }, r_value)
    };
    let registration =
        generate_direct_altrep_registration(input, class_name, Some(field), true, false)?;
    Ok(quote! {
        #walks
        #registration
    })
}

#[cfg(test)]
mod tests;
