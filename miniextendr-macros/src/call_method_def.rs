//! Shared `.Call` registration for generated SEXP wrappers.

use proc_macro2::TokenStream;
use quote::quote;

/// Emit a registration with exactly the wrapper's C arity. The caller owns
/// cfg/doc attributes and decides whether its signature includes a call slot.
/// The registered name is also the linker symbol used by the wasm writer.
pub(crate) fn call_method_def_value(c_ident: &syn::Ident, num_args: usize) -> TokenStream {
    let c_name = syn::LitCStr::new(
        std::ffi::CString::new(crate::naming::ident_name(c_ident))
            .expect("an identifier holds no NUL")
            .as_c_str(),
        c_ident.span(),
    );
    let arity = syn::LitInt::new(&num_args.to_string(), c_ident.span());
    let params = std::iter::repeat_n(quote!(::miniextendr_api::SEXP), num_args);
    quote! {
        ::miniextendr_api::sys::R_CallMethodDef {
            name: #c_name.as_ptr(),
            fun: ::core::option::Option::Some(unsafe {
                ::core::mem::transmute::<
                    unsafe extern "C-unwind" fn(#(#params),*) -> ::miniextendr_api::SEXP,
                    unsafe extern "C-unwind" fn() -> *mut ::core::ffi::c_void,
                >(#c_ident)
            }),
            numArgs: #arity,
        }
    }
}

#[cfg(test)]
mod tests;
