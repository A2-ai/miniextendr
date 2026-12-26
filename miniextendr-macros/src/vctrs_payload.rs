//! `kind`, `base` and `ptype` of a vctrs class when the attribute leaves one
//! out: the Rust type of the payload decides, and a macro can't see through a
//! type's name.
//!
//! So the R code is rendered once for each payload a type can have
//! ([`Written::renderings`]), and a `const` of the type,
//! `miniextendr_api::VctrsPayload::BASE`, picks one when the user's crate
//! compiles. Only that text is in the binary. The same constant is what an
//! attribute is checked against ([`Written::conflicts`]).
//!
//! Used by `#[derive(Vctrs)]`, whose `base` also names the kind, and by
//! `#[miniextendr(vctrs)]`.

use proc_macro2::{Span, TokenStream};
use quote::{quote, quote_spanned};
use syn::LitStr;

use crate::miniextendr_impl::VctrsKind;

/// The atomic bases: the `miniextendr_api::VctrsBase` variant and the
/// `base = "..."` it is, which is also the R function that makes one.
const ATOMIC: [(&str, &str); 6] = [
    ("Logical", "logical"),
    ("Integer", "integer"),
    ("Double", "double"),
    ("Complex", "complex"),
    ("Character", "character"),
    ("Raw", "raw"),
];

/// The options the user wrote, with the literals they were written as.
#[derive(Debug, Clone, Default)]
pub struct Written {
    /// `kind = "..."` of an impl block; `base = "list"` and `base = "record"`
    /// of the derive. The key is the word before the `=`.
    pub kind: Option<(VctrsKind, &'static str, LitStr)>,
    /// `base = "..."`, the R type of a `vctr`.
    pub base: Option<LitStr>,
    /// `ptype = "..."`, the element prototype of a `list_of`.
    pub ptype: Option<LitStr>,
}

/// `kind`, `base` and `ptype` with the type's answers filled in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shape {
    /// The vctrs constructor.
    pub kind: VctrsKind,
    /// The base type of a `vctr`; what the user wrote for the other kinds.
    pub base: Option<String>,
    /// The element prototype of a `list_of`; what the user wrote for the
    /// other kinds.
    pub ptype: Option<String>,
}

/// One value of `miniextendr_api::VctrsBase`.
struct Payload {
    /// The value as a pattern.
    pattern: TokenStream,
    /// The value in words, after "it is".
    words: String,
    /// The kind it is by itself.
    kind: VctrsKind,
    /// The R type: `"double"`, or `"list"` for a list and a record.
    base: &'static str,
    /// For a list, the R type of its elements; `None` for a list of records.
    element: Option<&'static str>,
}

impl Payload {
    fn all() -> Vec<Self> {
        let variant = |name: &str| {
            let variant = quote::format_ident!("{name}");
            quote! { ::miniextendr_api::VctrsBase::#variant }
        };
        let list = quote! { ::miniextendr_api::VctrsBase::ListOf };
        let list_of = |element: TokenStream, words: &str, base| Self {
            pattern: quote! { #list(#element) },
            words: format!("a list of {words}"),
            kind: VctrsKind::ListOf,
            base: "list",
            element: base,
        };
        let record = variant("Record");

        let mut all = Vec::with_capacity(2 * ATOMIC.len() + 3);
        for (name, base) in ATOMIC {
            let article = if base == "integer" { "an" } else { "a" };
            all.push(Self {
                pattern: variant(name),
                words: format!("{article} {base} vector"),
                kind: VctrsKind::Vctr,
                base,
                element: None,
            });
        }
        for (name, base) in ATOMIC {
            all.push(list_of(
                variant(name),
                &format!("{base} vectors"),
                Some(base),
            ));
        }
        all.push(list_of(quote! { #list(_) }, "lists", Some("list")));
        all.push(list_of(record.clone(), "records", None));
        all.push(Self {
            pattern: record,
            words: "a record".to_string(),
            kind: VctrsKind::Rcrd,
            base: "list",
            element: None,
        });
        all
    }
}

impl Written {
    /// Whether the attribute says everything the R code needs, so that the type
    /// is only checked against it. `base` alone means a `vctr`.
    pub fn is_complete(&self) -> bool {
        match self.kind {
            Some((VctrsKind::Vctr, ..)) | None => self.base.is_some(),
            Some((VctrsKind::ListOf, ..)) => self.ptype.is_some(),
            Some((VctrsKind::Rcrd, ..)) => true,
        }
    }

    /// The options for a class that holds `payload`, or the error, at the
    /// option that causes it: `what` holds the payload.
    fn resolve(&self, payload: &Payload, what: &str) -> Result<Shape, (Span, String)> {
        let conflict = |key: &str, lit: &LitStr| {
            (
                lit.span(),
                format!(
                    "`{key} = {:?}` contradicts the type of {what}: it is {} in R. Without \
                     `{key}`, the type decides",
                    lit.value(),
                    payload.words,
                ),
            )
        };
        let base = self.base.as_ref().map(LitStr::value);
        let ptype = self.ptype.as_ref().map(LitStr::value);
        let kind = match &self.kind {
            Some((kind, key, lit)) => {
                if *kind != VctrsKind::Vctr && payload.base != "list" {
                    return Err(conflict(key, lit));
                }
                *kind
            }
            None if base.is_some() => VctrsKind::Vctr,
            None => {
                if let (Some(lit), VctrsKind::Vctr | VctrsKind::Rcrd) = (&self.ptype, payload.kind)
                {
                    return Err((
                        lit.span(),
                        format!(
                            "`ptype` is the prototype of a list_of's elements, but {what} is {} \
                             in R",
                            payload.words,
                        ),
                    ));
                }
                payload.kind
            }
        };
        match kind {
            VctrsKind::Vctr => {
                if let Some(lit) = &self.base {
                    let name = lit.value();
                    let name = if name == "numeric" { "double" } else { &name };
                    if name != payload.base {
                        return Err(conflict("base", lit));
                    }
                }
                Ok(Shape {
                    kind,
                    base: base.or_else(|| Some(payload.base.to_string())),
                    ptype,
                })
            }
            VctrsKind::ListOf => {
                let ptype = match (&self.ptype, payload.element) {
                    (Some(lit), Some(element)) => {
                        if prototype_of(&lit.value()).is_some_and(|named| named != element) {
                            return Err(conflict("ptype", lit));
                        }
                        lit.value()
                    }
                    (Some(lit), None) => lit.value(),
                    (None, Some(element)) => format!("{element}()"),
                    (None, None) => {
                        let span = self
                            .kind
                            .as_ref()
                            .map_or_else(Span::call_site, |(.., lit)| lit.span());
                        return Err((
                            span,
                            format!(
                                "a list_of needs `ptype = \"...\"`, the prototype of its \
                                 elements: {what} is {} in R, which doesn't give one",
                                payload.words,
                            ),
                        ));
                    }
                };
                Ok(Shape {
                    kind,
                    base,
                    ptype: Some(ptype),
                })
            }
            VctrsKind::Rcrd => Ok(Shape { kind, base, ptype }),
        }
    }

    /// The match arms, over an `Option<VctrsBase>`, for the payloads the
    /// attribute contradicts. Each is a panic at the literal that does, for a
    /// `const` to turn into a compile error. `what` names what has the type
    /// (``the field `values` ``).
    pub fn conflicts(&self, what: &str) -> TokenStream {
        Payload::all()
            .iter()
            .filter_map(|payload| {
                let (span, message) = self.resolve(payload, what).err()?;
                let pattern = &payload.pattern;
                Some(quote_spanned! {span=>
                    ::core::option::Option::Some(#pattern) => ::core::panic!(#message),
                })
            })
            .collect()
    }

    /// What `render` gives for each payload the attribute allows, with the
    /// pattern of its `VctrsBase`, for [`pick`].
    pub fn renderings<T>(&self, mut render: impl FnMut(Shape) -> T) -> Vec<(TokenStream, T)> {
        Payload::all()
            .into_iter()
            .filter_map(|payload| {
                let shape = self.resolve(&payload, "").ok()?;
                Some((payload.pattern, render(shape)))
            })
            .collect()
    }
}

/// The expression that picks one of `renderings` by the constant
/// `__MX_PAYLOAD`, a `VctrsBase` the caller has in scope and has checked with
/// [`Written::conflicts`]. `None` without renderings.
pub fn pick<T>(
    renderings: &[(TokenStream, T)],
    text: impl Fn(&T) -> TokenStream,
) -> Option<TokenStream> {
    if renderings.is_empty() {
        return None;
    }
    let arms = renderings.iter().map(|(pattern, rendering)| {
        let text = text(rendering);
        quote! { #pattern => #text, }
    });
    let refused =
        (renderings.len() < Payload::all().len()).then(|| quote! { _ => ::core::unreachable!(), });
    Some(quote! { match __MX_PAYLOAD { #(#arms)* #refused } })
}

/// The base of a prototype written as an empty vector, `integer()` or
/// `integer(0)`. `None` for any other R expression, which may be right for
/// any element type.
fn prototype_of(ptype: &str) -> Option<&'static str> {
    let (name, rest) = ptype.trim().split_once('(')?;
    if !matches!(rest.replace(' ', "").as_str(), ")" | "0)" | "0L)") {
        return None;
    }
    match name.trim() {
        "numeric" => Some("double"),
        "list" => Some("list"),
        name => ATOMIC
            .iter()
            .find_map(|&(_, base)| (base == name).then_some(base)),
    }
}

#[cfg(test)]
mod tests;
