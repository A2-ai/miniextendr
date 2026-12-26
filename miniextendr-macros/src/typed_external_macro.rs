//! `impl_typed_external!` — explicit monomorphization of `TypedExternal` for generic types.
//!
//! Since `#[derive(ExternalPtr)]` rejects generic types (the generated .Call entrypoints
//! and R wrapper code cannot be generic), this macro provides an alternative for users
//! who want to use `ExternalPtr<T>` with a specific monomorphization of a generic type.
//!
//! # Usage
//!
//! ```ignore
//! impl_typed_external!(MyWrapper<i32>);
//! impl_typed_external!(MyWrapper<String>);
//! impl_typed_external!(TreeNode<String, Vec<u8>>);
//! ```
//!
//! # Generated Code
//!
//! For `impl_typed_external!(MyWrapper<i32>)`:
//!
//! ```ignore
//! impl TypedExternal for MyWrapper<i32> {
//!     const TYPE_NAME: &'static str = "MyWrapper<i32>";
//!     const TYPE_NAME_CSTR: &'static [u8] = b"MyWrapper<i32>\0";
//!     const TYPE_ID_CSTR: &'static [u8] =
//!         concat!(env!("CARGO_PKG_NAME"), "@", env!("CARGO_PKG_VERSION"),
//!                 "::", module_path!(), "::MyWrapper<i32>\0").as_bytes();
//! }
//!
//! impl IntoExternalPtr for MyWrapper<i32> {}
//! ```

use proc_macro2::TokenStream;

/// The probe must run where the type is concrete. A probe in the blanket
/// `TypedExternal` impl for e.g. `Vec<T>` would always choose the fallback.
fn snapshot_probe(ty: TokenStream) -> TokenStream {
    quote::quote! {{
        static CLASS: ::miniextendr_api::externalptr::SnapshotClass =
            ::miniextendr_api::externalptr::SnapshotClass::new();
        #[allow(unused_imports)]
        use ::miniextendr_api::externalptr::{SnapshotNone as _, SnapshotSerde as _};
        (&::miniextendr_api::externalptr::SnapshotProbe::<#ty>::new(&CLASS)).__mx_snapshot()
    }}
}

/// Shared by the derive and `impl_typed_external!`.
pub(crate) fn snapshot_method() -> TokenStream {
    let probe = snapshot_probe(quote::quote!(Self));
    quote::quote! {
        #[inline]
        fn __mx_snapshot() -> ::core::option::Option<::miniextendr_api::externalptr::Snapshot<Self>> #probe
    }
}

/// The host registry records a C symbol for webR. Scope the linkme static
/// to the invocation so multiple instantiations can share the Rust module.
fn registration(ty: &syn::Type, body: TokenStream) -> TokenStream {
    let register = crate::naming::snapshot_reg_fn_ident(ty);
    quote::quote! {
        const _: () = {
            #[unsafe(no_mangle)]
            #[allow(non_snake_case)]
            extern "C-unwind" fn #register() {
                #body
            }

            #[cfg_attr(not(target_arch = "wasm32"), ::miniextendr_api::linkme::distributed_slice(::miniextendr_api::registry::MX_ALTREP_REGISTRATIONS), linkme(crate = ::miniextendr_api::linkme))]
            static REGISTRATION: ::miniextendr_api::registry::AltrepRegistration =
                ::miniextendr_api::registry::AltrepRegistration {
                    register: #register,
                    symbol: ::core::stringify!(#register),
                };
        };
    }
}

pub(crate) fn snapshot_registration(ty: &syn::Type) -> TokenStream {
    registration(
        ty,
        quote::quote! {
            ::miniextendr_api::externalptr::__mx_register_snapshot::<#ty>();
        },
    )
}

/// `TypedExternal::__mx_type_symbols` of a generated impl: a `static` holding
/// the impl's two interned symbols. Every instantiation of a generic impl
/// shares the `static`, so `TYPE_NAME_CSTR` and `TYPE_ID_CSTR` must not depend
/// on a type parameter.
pub(crate) fn type_symbols_method() -> TokenStream {
    quote::quote! {
        #[inline]
        fn __mx_type_symbols() -> ::core::option::Option<&'static ::miniextendr_api::externalptr::TypeSymbols> {
            static SYMBOLS: ::miniextendr_api::externalptr::TypeSymbols =
                ::miniextendr_api::externalptr::TypeSymbols::new();
            ::core::option::Option::Some(&SYMBOLS)
        }
    }
}

/// An existing impl supplies no concrete probe. Resolve it in the package
/// instead, with its own name for this monomorphization.
pub(crate) fn register_external_snapshot(ty: &syn::Type) -> TokenStream {
    let probe = snapshot_probe(quote::quote!(#ty));
    let name = crate::type_inspect::type_display(ty);
    registration(
        ty,
        quote::quote! {
            ::miniextendr_api::externalptr::__mx_register_external_snapshot::<#ty>(
                #probe,
                ::core::concat!(
                    ::core::env!("CARGO_PKG_NAME"), "@", ::core::env!("CARGO_PKG_VERSION"),
                    "::", ::core::module_path!(), "::", #name
                ),
            );
        },
    )
}

/// Implementation of `impl_typed_external!`.
///
/// Accepts a concrete type path with generic arguments filled in
/// (e.g., `MyWrapper<i32>`, `TreeNode<String, Vec<u8>>`).
///
/// Returns a `TokenStream` containing:
/// - `impl TypedExternal for <type> { ... }`
/// - `impl IntoExternalPtr for <type> {}`
pub fn impl_typed_external(input: TokenStream) -> syn::Result<TokenStream> {
    // Parse the input as a Type (supports paths with generic args)
    let ty: syn::Type = syn::parse2(input)?;

    // Keep the existing display and TYPE_ID_CSTR, including spacing around
    // path separators. The carrier normalizes its own lookup name.
    let type_display = quote::quote!(#ty)
        .to_string()
        .replace(" < ", "<")
        .replace(" > ", ">")
        .replace("< ", "<")
        .replace(" >", ">");
    let symbols = type_symbols_method();
    let snapshot = snapshot_method();
    let register = snapshot_registration(&ty);

    let name_lit = syn::LitStr::new(&type_display, proc_macro2::Span::call_site());
    let name_cstr_bytes = format!("{}\0", type_display);
    let name_cstr =
        syn::LitByteStr::new(name_cstr_bytes.as_bytes(), proc_macro2::Span::call_site());

    Ok(quote::quote! {
        impl ::miniextendr_api::externalptr::TypedExternal for #ty {
            const TYPE_NAME: &'static str = #name_lit;
            const TYPE_NAME_CSTR: &'static [u8] = #name_cstr;
            const TYPE_ID_CSTR: &'static [u8] =
                ::core::concat!(
                    ::core::env!("CARGO_PKG_NAME"), "@", ::core::env!("CARGO_PKG_VERSION"),
                    "::", ::core::module_path!(), "::", #name_lit, "\0"
                ).as_bytes();
            #symbols
            #snapshot
        }

        #register
        impl ::miniextendr_api::externalptr::IntoExternalPtr for #ty {}
    })
}

#[cfg(test)]
mod tests;
