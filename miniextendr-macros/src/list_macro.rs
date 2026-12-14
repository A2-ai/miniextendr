//! Parser for the `list!` macro.
//!
//! A simple macro for constructing R lists from Rust values.
//!
//! ```ignore
//! // Named entries (like R's list())
//! list!(
//!     alpha = 1,
//!     beta = "hello",
//!     gamma = vec![1, 2, 3],
//! )
//!
//! // Unnamed entries
//! list!(1, "hello", vec![1, 2, 3])
//!
//! // Mixed (unnamed entries get empty string names)
//! list!(alpha = 1, 2, beta = "hello")
//! ```

use proc_macro2::TokenStream;
use quote::quote;
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{Expr, Ident, LitStr, Token};

/// Parsed `list!` macro input containing zero or more entries.
pub struct ListInput {
    /// The list entries, which may be named, unnamed, or a mix.
    pub entries: Vec<ListEntry>,
}

/// A single entry in the list.
pub struct ListEntry {
    /// The name (None for unnamed entries).
    pub name: Option<ListName>,
    /// The value expression.
    pub value: Expr,
}

/// Name for a list entry -- either a Rust identifier or a string literal.
///
/// Identifiers are used for simple names (e.g., `alpha = 1`), while string
/// literals allow names that are not valid Rust identifiers (e.g., `"my-name" = 1`).
pub enum ListName {
    /// A bare Rust identifier used as the entry name (e.g., `alpha`).
    Ident(Ident),
    /// A string literal used as the entry name (e.g., `"my-name"`).
    Str(LitStr),
}

impl ListName {
    /// Returns the name as a plain `String`, extracting the identifier text
    /// or the string literal value.
    fn to_string_value(&self) -> String {
        match self {
            ListName::Ident(ident) => crate::naming::ident_name(ident),
            ListName::Str(lit) => lit.value(),
        }
    }
}

impl Parse for ListInput {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        if input.is_empty() {
            return Ok(ListInput {
                entries: Vec::new(),
            });
        }

        let entries_punct: Punctuated<ListEntry, Token![,]> = Punctuated::parse_terminated(input)?;
        let entries: Vec<ListEntry> = entries_punct.into_iter().collect();

        Ok(ListInput { entries })
    }
}

impl Parse for ListEntry {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        // Try to parse as `name = value` or `"name" = value` (like R's list())
        // We need to look ahead to see if there's a `=`

        // Check for identifier followed by =
        if input.peek(Ident) && input.peek2(Token![=]) {
            let name: Ident = input.parse()?;
            input.parse::<Token![=]>()?;
            let value: Expr = input.parse()?;
            return Ok(ListEntry {
                name: Some(ListName::Ident(name)),
                value,
            });
        }

        // Check for string literal followed by =
        if input.peek(LitStr) && input.peek2(Token![=]) {
            let name: LitStr = input.parse()?;
            input.parse::<Token![=]>()?;
            let value: Expr = input.parse()?;
            return Ok(ListEntry {
                name: Some(ListName::Str(name)),
                value,
            });
        }

        // Otherwise, parse as unnamed value
        let value: Expr = input.parse()?;
        Ok(ListEntry { name: None, value })
    }
}

/// Emit one fixed-size fill for list!, IntoList and record fields. The
/// first child is rooted before allocating the parent. Every later child
/// goes directly into it, with no intermediate vector of pairs or roots.
pub(crate) fn fixed_list(
    setup: TokenStream,
    values: &[TokenStream],
    names: Option<&[String]>,
    classes: Option<&[LitStr]>,
) -> TokenStream {
    fn attribute<T: quote::ToTokens>(strings: Option<&[T]>) -> TokenStream {
        match strings {
            None => quote! { ::core::option::Option::None },
            Some(strings) => quote! {{
                static TEMPLATE: ::miniextendr_api::list::StaticStrings =
                    ::miniextendr_api::list::StaticStrings::new(&[#(#strings),*]);
                ::core::option::Option::Some(&TEMPLATE)
            }},
        }
    }
    let names = attribute(names);
    let classes = attribute(classes);
    let builder = Ident::new("__mx_builder", proc_macro2::Span::mixed_site());
    let len = values.len();
    let first = match values.first() {
        Some(value) => quote! {
            ::core::option::Option::Some(::miniextendr_api::IntoR::into_sexp(#value))
        },
        None => quote! { ::core::option::Option::None },
    };
    let rest = values.iter().enumerate().skip(1).map(|(index, value)| {
        let index = proc_macro2::Literal::usize_unsuffixed(index);
        quote! {
            ::miniextendr_api::SexpExt::set_vector_elt(
                &::miniextendr_api::List::as_sexp(*#builder), #index, ::miniextendr_api::IntoR::into_sexp(#value),
            );
        }
    });
    quote! {{
        {
            #setup
            let #builder = ::miniextendr_api::BuiltList::generated(#len, #first);
            #(#rest)*
            #builder
        }.finish_generated(#names, #classes)
    }}
}

/// Expand a list expression. Preserve explicit empty names and duplicates.
/// Only a completely unnamed list omits the names attribute.
pub fn expand_list(input: ListInput) -> TokenStream {
    let names = input.entries.iter().any(|e| e.name.is_some()).then(|| {
        input
            .entries
            .iter()
            .map(|e| {
                e.name
                    .as_ref()
                    .map(ListName::to_string_value)
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>()
    });
    let values: Vec<_> = input
        .entries
        .into_iter()
        .map(|entry| {
            let value = entry.value;
            quote! { #value }
        })
        .collect();
    fixed_list(TokenStream::new(), &values, names.as_deref(), None)
}

#[cfg(test)]
mod tests;
