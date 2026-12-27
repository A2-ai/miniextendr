//! `#[miniextendr(dataframe(columns))]`: a projection over rooted R vectors.

use proc_macro2::TokenStream;
use quote::{format_ident, quote};

pub(crate) fn expand(mut item: syn::ItemStruct, exact: bool) -> syn::Result<TokenStream> {
    let name = &item.ident;
    let syn::Fields::Named(fields) = &mut item.fields else {
        return Err(syn::Error::new_spanned(
            name,
            "dataframe(columns) requires a named-field struct",
        ));
    };
    if fields.named.is_empty() {
        return Err(syn::Error::new_spanned(
            name,
            "dataframe(columns) requires at least one column",
        ));
    }
    let mut names = Vec::with_capacity(fields.named.len());
    let mut labels = std::collections::BTreeSet::new();
    let mut columns = Vec::with_capacity(fields.named.len());
    for field in &mut fields.named {
        let id = field.ident.as_ref().expect("named field");
        let mut attrs = super::parse_field_attrs(field)?;
        let label = attrs
            .rename
            .take()
            .unwrap_or_else(|| crate::naming::ident_name(id));
        if attrs != super::FieldAttrs::default() {
            return Err(syn::Error::new_spanned(
                field,
                "only `rename` applies to a projected column",
            ));
        }
        if !labels.insert(label.clone()) {
            return Err(syn::Error::new_spanned(
                id,
                format!("duplicate column `{label}`"),
            ));
        }
        names.push(label);
        field.attrs.retain(|a| !a.path().is_ident("dataframe"));
        let inner = super::option_payload(&field.ty);
        let vector = inner.unwrap_or(&field.ty);
        if super::container_payload(vector, "RVector").is_none() {
            return Err(syn::Error::new_spanned(
                &field.ty,
                "expected `RVector<T>` or `Option<RVector<T>>` for a data-frame column",
            ));
        }
        columns.push((id, vector, inner.is_some()));
    }
    let sorted: Vec<_> = labels.into_iter().collect();
    let mut reads = TokenStream::new();
    let mut values = TokenStream::new();
    let mut writes = TokenStream::new();
    let required = columns.iter().filter(|(_, _, optional)| !optional).count();
    let mut ncol = quote!(#required);
    for (i, (&(id, vector, optional), label)) in columns.iter().zip(&names).enumerate() {
        let index = sorted.partition_point(|name| name < label);
        let local = format_ident!("__mx_column_{i}");
        let missing = if optional {
            values.extend(quote!(#id: #local,));
            ncol.extend(quote!(+ <usize as ::core::convert::From<bool>>::from(self.#id.is_some())));
            writes.extend(quote! {
                if let ::core::option::Option::Some(__mx_col) = self.#id {
                    ::miniextendr_api::NamedListBuilder::push(&mut __mx_builder, #label, __mx_col);
                }
            });
            quote!()
        } else {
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
    let exact = exact.then(|| quote! {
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
    let mut row_count_field = None;
    let nrow = if let Some((id, _, _)) = columns.iter().find(|(_, _, optional)| !optional) {
        quote!(self.#id.len())
    } else {
        let mut fallback = String::from("__mx_empty_rows");
        while columns
            .iter()
            .any(|(id, _, _)| crate::naming::ident_name(id) == fallback)
        {
            fallback.push('_');
        }
        let fallback = format_ident!("{fallback}");
        row_count_field = Some(syn::parse_quote!(#fallback: usize));
        values.extend(quote!(#fallback: __mx_rows,));
        empty_rows = quote! {
            if __mx_frame.ncol() == 0 && self.#fallback != 0 {
                <i32 as ::core::convert::TryFrom<usize>>::try_from(self.#fallback).map_err(|_|
                    ::miniextendr_api::DataFrameError::BadRowNames(::std::format!("row count {} exceeds i32::MAX", self.#fallback)))?;
                __mx_frame.as_list().set_row_names_int(self.#fallback);
            }
        };
        let ids = columns.iter().map(|(id, _, _)| id);
        quote! {
            #(if let ::core::option::Option::Some(__mx_col) = &self.#ids {
                return __mx_col.len();
            })*
            self.#fallback
        }
    };
    let output = if required == columns.len() {
        let columns = columns
            .iter()
            .map(|(id, _, _)| quote!(self.#id))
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
    if let Some(field) = row_count_field {
        fields.named.push(field);
    }
    let (impl_generics, ty_generics, where_clause) = item.generics.split_for_impl();
    Ok(quote! {
        #item

        impl #impl_generics #name #ty_generics #where_clause {
            /// Number of rows in this projection.
            pub fn nrow(&self) -> usize { #nrow }
            /// Number of present columns, excluding absent optional fields.
            pub fn ncol(&self) -> usize { #ncol }
        }

        impl #impl_generics ::core::convert::TryFrom<&::miniextendr_api::DataFrame> for #name #ty_generics #where_clause {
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

        impl #impl_generics ::miniextendr_api::FromDataFrame for #name #ty_generics #where_clause {
            fn from_dataframe(__mx_df: &::miniextendr_api::DataFrame) -> ::core::result::Result<Self, ::miniextendr_api::DataFrameError> {
                <Self as ::core::convert::TryFrom<_>>::try_from(__mx_df)
            }
        }

        impl #impl_generics ::miniextendr_api::TryFromSexp for #name #ty_generics #where_clause {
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

        impl #impl_generics ::miniextendr_api::IntoDataFrame for #name #ty_generics #where_clause {
            fn into_dataframe(self) -> ::core::result::Result<::miniextendr_api::DataFrame, ::miniextendr_api::DataFrameError> {
                #output
            }
        }

        impl #impl_generics ::miniextendr_api::IntoR for #name #ty_generics #where_clause {
            type Error = ::miniextendr_api::DataFrameError;
            const OUTLIVES_CALL: bool = true;
            fn try_into_sexp(self) -> ::core::result::Result<::miniextendr_api::SEXP, Self::Error> {
                ::core::result::Result::Ok(::miniextendr_api::IntoR::into_sexp(::miniextendr_api::IntoDataFrame::into_dataframe(self)?))
            }
        }
    })
}

#[cfg(test)]
mod tests;
