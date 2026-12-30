//! The local companion collects local and remote rows. The foreign type
//! needs no trait impl and its layout need not match the definition's.

use proc_macro2::TokenStream;
use quote::{format_ident, quote, quote_spanned};
use syn::{Data, DeriveInput, Fields, Path, spanned::Spanned};

/// Parse the path in type syntax. Match arms need the turbofish on
/// concrete arguments, e.g. `Result::<i32, String>::Ok(x)`.
pub(super) fn path(value: &syn::Expr) -> syn::Result<Path> {
    let syn::Expr::Lit(syn::ExprLit {
        lit: syn::Lit::Str(lit),
        ..
    }) = value
    else {
        return Err(syn::Error::new_spanned(
            value,
            "expected a type path in a string literal for `remote`",
        ));
    };
    let mut path = lit
        .parse::<Path>()
        .map_err(|_| syn::Error::new(lit.span(), "expected a Rust type path in `remote`"))?;
    for segment in &mut path.segments {
        if let syn::PathArguments::AngleBracketed(args) = &mut segment.arguments {
            args.colon2_token = Some(Default::default());
        }
    }
    Ok(path)
}

/// Destructure the complete type, even fields marked `skip`. Invariance
/// through `&mut` checks the actual field type without allowing a coercion
/// such as `&String` to `&str`. No value is ever constructed or cast.
fn check_fields(input: &DeriveInput, remote: &Path) -> TokenStream {
    let arm = |constructor: TokenStream, fields: &Fields| {
        let bindings: Vec<_> = (0..fields.len())
            .map(|i| format_ident!("__mx_field_{i}"))
            .collect();
        let pattern = match fields {
            Fields::Named(_) => {
                let names = fields.iter().map(|f| &f.ident);
                quote! { #constructor { #(#names: #bindings),* } }
            }
            Fields::Unnamed(_) => quote! { #constructor(#(#bindings),*) },
            Fields::Unit => constructor,
        };
        let checks = fields.iter().zip(&bindings).map(|(field, binding)| {
            let ty = &field.ty;
            quote_spanned! {ty.span()=>
                let mut __mx_actual = #binding;
                let _: &mut &#ty = &mut __mx_actual;
            }
        });
        quote! { #pattern => { #(#checks)* } }
    };
    let arms = match &input.data {
        Data::Struct(data) => arm(quote! { #remote }, &data.fields),
        Data::Enum(data) => {
            let arms = data.variants.iter().map(|variant| {
                let name = &variant.ident;
                arm(quote! { #remote::#name }, &variant.fields)
            });
            quote! { #(#arms),* }
        }
        Data::Union(_) => unreachable!("DataFrameRow rejects unions"),
    };
    let (impl_generics, _, where_clause) = input.generics.split_for_impl();
    quote! {
        const _: () = {
            fn __mx_check_remote #impl_generics (row: &#remote) #where_clause {
                match row { #arms }
            }
        };
    }
}

/// Use the same transposition for both iterator item types. Enum patterns
/// name the source constructor, not the companion or its type arguments.
pub(super) fn companion_impls(
    input: &DeriveInput,
    df_name: &syn::Ident,
    remote: Option<&Path>,
    row_count: TokenStream,
    column_list: TokenStream,
    body: impl Fn(&TokenStream) -> TokenStream,
) -> TokenStream {
    let row = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
    let mut iter = format_ident!("__MxRows");
    while input.generics.type_params().any(|p| p.ident == iter)
        || input.generics.const_params().any(|p| p.ident == iter)
    {
        iter = format_ident!("{iter}_");
    }
    let from_iter = |item: TokenStream, fill: TokenStream| {
        quote! {
            impl #impl_generics ::core::iter::FromIterator<#item> for #df_name #ty_generics #where_clause {
                fn from_iter<#iter: ::core::iter::IntoIterator<Item = #item>>(rows: #iter) -> Self {
                    #fill
                }
            }
        }
    };
    let local = from_iter(quote!(#row #ty_generics), body(&quote!(#row)));
    let remote = remote.map(|path| {
        let checks = check_fields(input, path);
        let collect = from_iter(quote!(#path), body(&quote!(#path)));
        quote!(#checks #collect)
    });
    quote! {
        impl #impl_generics ::miniextendr_api::dataframe::ColumnSource for #df_name #ty_generics #where_clause {
            fn checked_nrow(&self) -> ::core::result::Result<::core::primitive::usize, ::miniextendr_api::DataFrameError> {
                #row_count
            }

            fn into_column_list(self) -> ::core::result::Result<::miniextendr_api::List, ::miniextendr_api::DataFrameError> {
                let __mx_len = ::miniextendr_api::dataframe::frame_row_count(
                    ::miniextendr_api::dataframe::ColumnSource::checked_nrow(&self)?
                )?;
                ::core::result::Result::Ok({ #column_list })
            }
        }
        impl #impl_generics ::miniextendr_api::IntoR for #df_name #ty_generics #where_clause {
            type Error = ::miniextendr_api::DataFrameError;

            #[inline]
            fn try_into_sexp(self) -> ::core::result::Result<::miniextendr_api::SEXP, Self::Error> {
                ::core::result::Result::map(
                    ::miniextendr_api::dataframe::ColumnSource::into_column_list(self),
                    ::miniextendr_api::IntoR::into_sexp,
                )
            }
        }
        impl #impl_generics ::miniextendr_api::IntoDataFrame for #df_name #ty_generics #where_clause {
            fn into_dataframe(self) -> ::core::result::Result<::miniextendr_api::DataFrame, ::miniextendr_api::DataFrameError> {
                ::miniextendr_api::dataframe::adopt_column_list(
                    ::miniextendr_api::dataframe::ColumnSource::into_column_list(self)?
                )
            }
        }
        impl #impl_generics ::core::convert::From<::std::vec::Vec<#row #ty_generics>>
            for #df_name #ty_generics #where_clause
        {
            fn from(rows: ::std::vec::Vec<#row #ty_generics>) -> Self {
                ::core::iter::FromIterator::from_iter(rows)
            }
        }
        #local
        #remote
    }
}
