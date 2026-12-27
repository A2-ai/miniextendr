//! Parse a column schema and generate a rooted, lazy data-frame projection.

use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{Attribute, Ident, Token, Type, Visibility};

/// Parsed input for `typed_dataframe!`.
pub struct TypedDataframeInput {
    /// Outer attributes (doc comments etc.) on the struct.
    pub attrs: Vec<Attribute>,
    /// Visibility (e.g. `pub`).
    pub vis: Visibility,
    /// Struct name.
    pub name: Ident,
    /// Declared columns.
    pub fields: Vec<TypedDataframeField>,
    /// If `false`, the input data.frame may not have extra (un-declared) columns.
    /// Default is `true`. Toggle with leading `@exact;` prefix.
    pub allow_extra: bool,
}

/// A single column declaration.
pub struct TypedDataframeField {
    /// Field attributes (doc comments etc.).
    pub attrs: Vec<Attribute>,
    /// Column name (as used in R `names(df)`).
    pub name: Ident,
    /// Element type (e.g. `i32`, `f64`).
    pub elem_ty: Type,
    /// True if the field was marked with `?` (column may be absent).
    pub optional: bool,
}

impl Parse for TypedDataframeInput {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        // Optional @exact; prefix for strict mode.
        let allow_extra = if input.peek(Token![@]) {
            input.parse::<Token![@]>()?;
            let mode: Ident = input.parse()?;
            if mode != "exact" {
                return Err(syn::Error::new_spanned(
                    mode,
                    "expected `exact` after @; use `@exact;` for strict mode",
                ));
            }
            input.parse::<Token![;]>()?;
            false
        } else {
            true
        };

        // Parse outer attributes (doc comments etc.).
        let attrs = input.call(Attribute::parse_outer)?;

        // Visibility (pub, pub(crate), or nothing).
        let vis: Visibility = input.parse()?;

        // Struct name.
        let name: Ident = input.parse()?;

        // Brace-delimited field list.
        let content;
        syn::braced!(content in input);

        let fields_punct: Punctuated<TypedDataframeField, Token![,]> =
            Punctuated::parse_terminated(&content)?;
        let fields: Vec<TypedDataframeField> = fields_punct.into_iter().collect();

        if fields.is_empty() {
            return Err(syn::Error::new(
                name.span(),
                "typed_dataframe! requires at least one column declaration",
            ));
        }

        Ok(TypedDataframeInput {
            attrs,
            vis,
            name,
            fields,
            allow_extra,
        })
    }
}

impl Parse for TypedDataframeField {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let attrs = input.call(Attribute::parse_outer)?;
        let name: Ident = input.parse()?;
        let optional = input.parse::<Option<Token![?]>>()?.is_some();
        input.parse::<Token![:]>()?;
        Ok(Self {
            attrs,
            name,
            elem_ty: input.parse()?,
            optional,
        })
    }
}

/// Resolve all positions in one pass over the names, as for list structs.
/// Read and write in declaration order, not name or input order.
pub fn expand_typed_dataframe(input: TypedDataframeInput) -> TokenStream {
    let TypedDataframeInput {
        attrs,
        vis,
        name,
        fields,
        allow_extra,
    } = input;
    let mut sorted: Vec<_> = fields
        .iter()
        .map(|f| crate::naming::ident_name(&f.name))
        .collect();
    sorted.sort_unstable();
    let mut declarations = TokenStream::new();
    let mut reads = TokenStream::new();
    let mut values = TokenStream::new();
    let mut writes = TokenStream::new();
    let required = fields.iter().filter(|f| !f.optional).count();
    let mut ncol = quote!(#required);
    for (i, field) in fields.iter().enumerate() {
        let TypedDataframeField {
            attrs,
            name: id,
            elem_ty: ty,
            optional,
        } = field;
        let label = crate::naming::ident_name(id);
        let index = sorted.partition_point(|name| name < &label);
        let local = format_ident!("__mx_column_{i}");
        let vector = quote!(::miniextendr_api::RVector<#ty>);
        let missing = if *optional {
            declarations.extend(quote!(#(#attrs)* pub #id: ::core::option::Option<#vector>,));
            values.extend(quote!(#id: #local,));
            ncol.extend(quote!(+ <usize as ::core::convert::From<bool>>::from(self.#id.is_some())));
            writes.extend(quote! {
                if let ::core::option::Option::Some(__mx_col) = self.#id {
                    ::miniextendr_api::NamedListBuilder::push(&mut __mx_builder, #label, __mx_col);
                }
            });
            quote!()
        } else {
            declarations.extend(quote!(#(#attrs)* pub #id: #vector,));
            values.extend(quote!(#id: #local.expect("required column validated"),));
            writes.extend(quote!(::miniextendr_api::NamedListBuilder::push(&mut __mx_builder, #label, self.#id);));
            quote!(::std::vec::Vec::push(&mut __mx_errors, ::std::format!("missing required column `{}`", #label));)
        };
        reads.extend(quote! {
            let #local = match __mx_positions[#index] {
                ::core::option::Option::Some(__mx_pos) => __mx_df.column_index::<#vector>(
                    <usize as ::core::convert::TryFrom<isize>>::try_from(__mx_pos).expect("nonnegative column index")
                ),
                ::core::option::Option::None => ::core::result::Result::Ok(::core::option::Option::None),
            };
            let #local = match #local {
                ::core::result::Result::Ok(::core::option::Option::Some(__mx_col)) => {
                    if __mx_col.len() != __mx_rows {
                        ::std::vec::Vec::push(&mut __mx_errors, ::std::format!("column `{}`: expected {} rows, got {}", #label, __mx_rows, __mx_col.len()));
                    }
                    ::core::option::Option::Some(__mx_col)
                }
                ::core::result::Result::Ok(::core::option::Option::None) => {
                    #missing
                    ::core::option::Option::None
                }
                ::core::result::Result::Err(__mx_err) => {
                    ::std::vec::Vec::push(&mut __mx_errors, ::std::format!("column `{}`: {}", #label, __mx_err));
                    ::core::option::Option::None
                }
            };
        });
    }
    let exact = (!allow_extra).then(|| quote! {
        let mut __mx_present = 0usize;
        for __mx_entry in __mx_positions {
            __mx_present += <usize as ::core::convert::From<bool>>::from(__mx_entry.is_some());
        }
        if __mx_df.ncol() != __mx_present {
            let mut __mx_extras = __mx_df.names().map_err(|__mx_err|
                ::miniextendr_api::DataFrameError::Conversion(::std::format!("column names: {}", __mx_err)))?;
            __mx_extras.retain(|__mx_name| [#(#sorted),*].binary_search(&__mx_name.as_str()).is_err());
            ::std::vec::Vec::push(&mut __mx_errors, ::std::format!("unexpected extra columns: {:?}", __mx_extras));
        }
    });
    // Only an all-optional projection can lose the last column carrying its row count.
    let mut empty_rows = TokenStream::new();
    let nrow = if let Some(first) = fields.iter().find(|f| !f.optional) {
        let id = &first.name;
        quote!(self.#id.len())
    } else {
        let mut fallback = String::from("__mx_empty_rows");
        while sorted.binary_search(&fallback).is_ok() {
            fallback.push('_');
        }
        let fallback = format_ident!("{fallback}");
        declarations.extend(quote!(#fallback: usize,));
        values.extend(quote!(#fallback: __mx_rows,));
        empty_rows = quote! {
            if __mx_frame.ncol() == 0 && self.#fallback != 0 {
                <i32 as ::core::convert::TryFrom<usize>>::try_from(self.#fallback).map_err(|_|
                    ::miniextendr_api::DataFrameError::BadRowNames(::std::format!("row count {} exceeds i32::MAX", self.#fallback)))?;
                __mx_frame.as_list().set_row_names_int(self.#fallback);
            }
        };
        let ids = fields.iter().map(|field| &field.name);
        quote! {
            #(if let ::core::option::Option::Some(__mx_col) = &self.#ids {
                return __mx_col.len();
            })*
            self.#fallback
        }
    };
    let output = if required == fields.len() {
        let names = fields
            .iter()
            .map(|f| crate::naming::ident_name(&f.name))
            .collect::<Vec<_>>();
        let columns = fields
            .iter()
            .map(|f| {
                let id = &f.name;
                quote!(self.#id)
            })
            .collect::<Vec<_>>();
        let list = crate::list_macro::fixed_list(quote!(), &columns, Some(&names), None);
        quote!(#list.as_data_frame())
    } else {
        quote! {
            let mut __mx_builder = ::miniextendr_api::NamedListBuilder::with_capacity(self.ncol());
            #writes
            let __mx_frame = __mx_builder.into_data_frame()?;
            #empty_rows
            ::core::result::Result::Ok(__mx_frame)
        }
    };
    quote! {
        #(#attrs)*
        #[allow(non_snake_case)]
        #vis struct #name { #declarations }

        impl #name {
            /// Number of rows in this projection.
            pub fn nrow(&self) -> usize { #nrow }
            /// Number of present columns, excluding absent optional fields.
            pub fn ncol(&self) -> usize { #ncol }
        }

        impl ::core::convert::TryFrom<&::miniextendr_api::DataFrame> for #name {
            type Error = ::miniextendr_api::DataFrameError;
            fn try_from(__mx_df: &::miniextendr_api::DataFrame) -> ::core::result::Result<Self, Self::Error> {
                let __mx_rows = __mx_df.nrow();
                let __mx_positions = __mx_df.as_list().__mx_field_positions([#(#sorted),*])
                    .map_err(|__mx_err| ::miniextendr_api::DataFrameError::Conversion(::std::format!("{}: {}", ::core::stringify!(#name), __mx_err)))?;
                let mut __mx_errors = ::std::vec::Vec::new();
                #reads
                #exact
                if !__mx_errors.is_empty() {
                    return ::core::result::Result::Err(::miniextendr_api::DataFrameError::Conversion(
                        ::std::format!("{}: {}", ::core::stringify!(#name), <[_]>::join(&__mx_errors, "; "))));
                }
                ::core::result::Result::Ok(Self { #values })
            }
        }

        impl ::miniextendr_api::FromDataFrame for #name {
            fn from_dataframe(__mx_df: &::miniextendr_api::DataFrame) -> ::core::result::Result<Self, ::miniextendr_api::DataFrameError> {
                <Self as ::core::convert::TryFrom<_>>::try_from(__mx_df)
            }
        }

        impl ::miniextendr_api::TryFromSexp for #name {
            type Error = ::miniextendr_api::from_r::SexpError;
            const NATIVE_BORROW: ::core::option::Option<::miniextendr_api::from_r::NativeBorrow> =
                <::miniextendr_api::DataFrame as ::miniextendr_api::TryFromSexp>::NATIVE_BORROW;
            ::miniextendr_api::owned_sexp!();
            fn try_from_sexp(__mx_sexp: ::miniextendr_api::SEXP) -> ::core::result::Result<Self, Self::Error> {
                let __mx_df = <::miniextendr_api::DataFrame as ::miniextendr_api::TryFromSexp>::try_from_sexp(__mx_sexp)?;
                <Self as ::core::convert::TryFrom<_>>::try_from(&__mx_df)
                    .map_err(|__mx_err| ::miniextendr_api::from_r::SexpError::InvalidValue(::std::format!("{}", __mx_err)))
            }
        }

        impl ::miniextendr_api::IntoDataFrame for #name {
            fn into_dataframe(self) -> ::core::result::Result<::miniextendr_api::DataFrame, ::miniextendr_api::DataFrameError> {
                #output
            }
        }

        impl ::miniextendr_api::IntoR for #name {
            type Error = ::miniextendr_api::DataFrameError;
            const OUTLIVES_CALL: bool = true;
            fn try_into_sexp(self) -> ::core::result::Result<::miniextendr_api::SEXP, Self::Error> {
                ::core::result::Result::Ok(::miniextendr_api::IntoR::into_sexp(::miniextendr_api::IntoDataFrame::into_dataframe(self)?))
            }
        }
    }
}

#[cfg(test)]
mod tests;
