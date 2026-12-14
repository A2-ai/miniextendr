//! `#ident` values in `r!`. Keep the original tail for direct call lowering,
//! and prepare a second tail with R names for the string fallback.

use proc_macro2::{Delimiter, Group, Ident, Span, TokenStream, TokenTree};
use quote::{format_ident, quote};
use syn::{Error, ext::IdentExt};

/// Use the same private Rust name when declaring and splicing a binding.
/// Mixed-site hygiene keeps even an identically named input in scope.
pub(super) fn local(ident: &Ident) -> Ident {
    format_ident!("__mx_interp_{}", ident.unraw(), span = Span::mixed_site())
}

/// Walk groups in source order. Keep the original Rust spans, move each
/// binding once, and never let a malformed marker reach R as a comment.
fn rewrite(
    tokens: TokenStream,
    values: &mut Vec<(Ident, String)>,
    prefix: &str,
) -> syn::Result<TokenStream> {
    let mut rewritten = TokenStream::new();
    let mut tokens = tokens.into_iter().peekable();
    while let Some(token) = tokens.next() {
        let next = match token {
            TokenTree::Punct(hash) if hash.as_char() == '#' => {
                let Some(TokenTree::Ident(ident)) = tokens.next() else {
                    return Err(Error::new(
                        hash.span(),
                        "expected a Rust identifier after `#`",
                    ));
                };
                if matches!(tokens.peek(), Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis)
                {
                    return Err(Error::new(
                        hash.span(),
                        "`#ident` is only supported in value position",
                    ));
                }
                let name = match values.iter().find(|(id, _)| id.unraw() == ident.unraw()) {
                    Some((_, name)) => name.clone(),
                    None => {
                        let name = format!("{prefix}{}", values.len());
                        values.push((ident.clone(), name.clone()));
                        name
                    }
                };
                TokenTree::Ident(Ident::new(&name, ident.span()))
            }
            TokenTree::Group(group) => {
                let inner = rewrite(group.stream(), values, prefix)?;
                let mut new = Group::new(group.delimiter(), inner);
                new.set_span(group.span());
                TokenTree::Group(new)
            }
            other => other,
        };
        rewritten.extend([next]);
    }
    Ok(rewritten)
}

pub(super) fn expand(tail: &TokenStream, env: &TokenStream) -> syn::Result<Option<TokenStream>> {
    let source = tail.to_string();
    if !source.contains('#') {
        return Ok(None);
    }
    // Skip names the R code already uses, including literal strings in get().
    let mut prefix = String::from("mx_interp_");
    while source.contains(&prefix) {
        prefix.push('_');
    }
    let mut values = Vec::new();
    let fallback = rewrite(tail.clone(), &mut values, &prefix)?;
    if values.is_empty() {
        return Ok(None); // e.g. a string literal containing '#'
    }

    let scope = Ident::new("__mx_scope", Span::mixed_site());
    let parent = Ident::new("__mx_env", Span::mixed_site());
    let conversions = values.iter().map(|(ident, _)| {
        let var = local(ident);
        quote! {
            let #var = #scope.protect_raw(::miniextendr_api::expression::__mx_interpolate(#ident)?);
        }
    });
    let eval = super::lowering::try_lower(tail, &quote!(#parent)).unwrap_or_else(|| {
        let bindings = values.iter().map(|(ident, name)| {
            let var = local(ident);
            quote! { __mx_child.define(#name, #var); }
        });
        quote! {
            let __mx_child = ::miniextendr_api::expression::REnv::from_sexp(
                #scope.new_env(#parent, false, 0).get()
            );
            #(#bindings)*
            ::miniextendr_api::expression::r_eval_str(
                ::core::stringify!(#fallback),
                __mx_child.as_sexp(),
            )
        }
    });
    Ok(Some(quote! {
        (|| -> ::core::result::Result<::miniextendr_api::SEXP, ::miniextendr_api::expression::REvalError> {
            unsafe {
                let #scope = ::miniextendr_api::gc_protect::ProtectScope::new();
                let #parent = #scope.protect_raw(#env);
                #(#conversions)*
                #eval
            }
        })()
    }))
}
