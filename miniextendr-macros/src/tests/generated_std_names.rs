//! #2022. The compile-pass fixture catches shadowing in expansions it calls.
//! Scan the other branches too, including disabled features and doc attributes.
use proc_macro2::TokenTree::{Group, Ident, Punct};
use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};
use std::collections::HashSet;
use std::path::Path;

#[derive(Default)]
struct Shadows {
    items: HashSet<String>,
    macros: HashSet<String>,
    roots: HashSet<String>,
}

impl Shadows {
    /// Keep a single inventory of names with the consumer fixture.
    fn from_fixture() -> Self {
        let fixture = include_str!("../../tests/ui/pass/shadowed_standard_names.rs");
        let mut names = Self::default();
        for item in syn::parse_file(fixture).unwrap().items {
            let ident = match item {
                syn::Item::Struct(s) => s.ident,
                syn::Item::Trait(t) => t.ident,
                syn::Item::Fn(f) if f.sig.ident != "main" => f.sig.ident,
                syn::Item::Mod(m) => {
                    names.roots.insert(m.ident.to_string());
                    continue;
                }
                syn::Item::Macro(m) if m.mac.path.is_ident("macro_rules") => {
                    names.macros.insert(m.ident.unwrap().to_string());
                    continue;
                }
                _ => continue,
            };
            names.items.insert(ident.to_string());
        }
        names
    }

    /// Find code that will run in the calling crate. A spanned quote's span
    /// expression runs here, and a macro_rules matcher emits no code.
    fn scan(&self, source: TokenStream, bad: &mut Vec<proc_macro2::Ident>) {
        let tokens: Vec<_> = source.into_iter().collect();
        for (i, token) in tokens.iter().enumerate() {
            let Group(group) = token else { continue };
            match &tokens[..i] {
                [.., Ident(name), Punct(bang)] if bang.as_char() == '!' => {
                    let body = tokens_in(group);
                    match name.to_string().as_str() {
                        "quote" | "parse_quote" => self.emitted(&body, false, bad),
                        "quote_spanned" | "parse_quote_spanned" => {
                            let arrow = body.windows(2).position(arrow).unwrap();
                            self.emitted(&body[arrow + 2..], false, bad);
                        }
                        _ => self.scan(group.stream(), bad),
                    }
                }
                [attrs @ .., Ident(rules), Punct(bang), Ident(_)]
                    if rules == "macro_rules" && bang.as_char() == '!' && exported(attrs) =>
                {
                    let arms = tokens_in(group);
                    for arm in arms.windows(3) {
                        if arrow(&arm[..2])
                            && let Group(body) = &arm[2]
                        {
                            self.emitted(&tokens_in(body), false, bad);
                        }
                    }
                }
                _ => self.scan(group.stream(), bad),
            }
        }
    }

    fn emitted(&self, tokens: &[TokenTree], inferbase: bool, bad: &mut Vec<proc_macro2::Ident>) {
        for (i, token) in tokens.iter().enumerate() {
            let before = &tokens[..i];
            let after = &tokens[i + 1..];
            if let Group(group) = token {
                let inferbase = matches!(before, [.., Ident(name), Punct(bang)] if name == "__impl_inferbase" && bang.as_char() == '!');
                self.emitted(&tokens_in(group), inferbase, bad);
                continue;
            }
            let Ident(name) = token else { continue };
            if matches!(before, [.., Punct(p)] if matches!(p.as_char(), '.' | '#' | '$' | '\''))
                || matches!(before, [.., Punct(a), Punct(b)] if a.as_char() == ':' && b.as_char() == ':')
            {
                continue;
            }
            // `drop: ::path::drop_raw` in the generated vtable is a field.
            // A joint colon starts a path, e.g. `Vec::new`, and still counts.
            if matches!(after, [Punct(p), ..] if p.as_char() == ':' && p.spacing() == Spacing::Alone)
                || matches!(before, [.., Ident(kw)] if kw == "fn")
            {
                continue;
            }
            // The second argument is an RBase variant consumed as `$base:ident`.
            if inferbase
                && name == "String"
                && before
                    .iter()
                    .position(|t| matches!(t, Punct(p) if p.as_char() == ','))
                    .is_some_and(|first| i == first + 1)
                && matches!(after, [Punct(p), ..] if p.as_char() == ',')
            {
                continue;
            }
            let spelling = name.to_string();
            let relative = self.roots.contains(&spelling)
                && matches!(after, [Punct(a), Punct(b), ..] if a.as_char() == ':' && b.as_char() == ':');
            if relative
                || self.items.contains(&spelling)
                || (self.macros.contains(&spelling)
                    && matches!(after, [Punct(p), Group(_), ..] if p.as_char() == '!'))
            {
                bad.push(name.clone());
            }
        }
    }

    fn scan_dir(&self, dir: &Path, errors: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.ends_with("tests") || path.ends_with("tests.rs") {
                continue;
            }
            if path.is_dir() {
                self.scan_dir(&path, errors);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let source = std::fs::read_to_string(&path).unwrap();
                let mut bad = Vec::new();
                self.scan(
                    source
                        .parse()
                        .unwrap_or_else(|e| panic!("{}: {e}", path.display())),
                    &mut bad,
                );
                for name in bad {
                    let loc = name.span().start();
                    errors.push(format!(
                        "{}:{}:{}: `{name}`",
                        path.display(),
                        loc.line,
                        loc.column + 1
                    ));
                }
            }
        }
    }
}

fn tokens_in(group: &proc_macro2::Group) -> Vec<TokenTree> {
    group.stream().into_iter().collect()
}

fn arrow(pair: &[TokenTree]) -> bool {
    matches!(pair, [Punct(a), Punct(b)] if a.as_char() == '=' && b.as_char() == '>')
}

fn exported(mut attrs: &[TokenTree]) -> bool {
    while let [rest @ .., Punct(hash), Group(attr)] = attrs {
        if hash.as_char() != '#' || attr.delimiter() != Delimiter::Bracket {
            break;
        }
        if matches!(attr.stream().into_iter().next(), Some(Ident(name)) if name == "macro_export") {
            return true;
        }
        attrs = rest;
    }
    false
}

#[test]
fn generated_standard_names_are_absolute() {
    let names = Shadows::from_fixture();
    let mut errors = Vec::new();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    for dir in ["miniextendr-macros/src", "miniextendr-api/src"] {
        names.scan_dir(&root.join(dir), &mut errors);
    }
    errors.sort();
    assert!(
        errors.is_empty(),
        "Qualify generated names with ::core:: or ::std::\n{}",
        errors.join("\n")
    );
}

#[test]
fn checks_only_names_that_expand_into_the_caller() {
    let mut bad = Vec::new();
    Shadows::from_fixture().scan(
        r#"
        fn generator() {
            let local = Vec::new();
            quote!(format != "plain");
            quote!(VTable { drop: ::core::mem::drop, value: Vec::new() });
            quote! { fn drop(&mut self) { drop(self); } }
            quote::quote!(let x: Option<#Vec> = Some(vec![#(#items),*]););
            quote_spanned!(Some(span).unwrap()=> #[doc = concat!("x")] ::std::vec::Vec::new());
            syn::parse_quote!(std::string::String);
            syn::parse_quote_spanned!(span=> core::option::Option<alloc::boxed::Box<T>>);
        }
        macro_rules! private { () => { Vec::new() } }
        #[macro_export]
        #[doc(hidden)]
        macro_rules! example {
            (Some, $String:ident) => {
                $crate::__impl_inferbase!($String, String, String, install);
                $crate::helper!($String, From::from(x))
            };
            () => { ::core::mem::drop(x); x.drop(); format!("{}", "Some") };
        }
    "#
        .parse()
        .unwrap(),
        &mut bad,
    );
    assert_eq!(
        bad,
        [
            "Vec", "drop", "Option", "Some", "vec", "concat", "std", "core", "alloc", "String",
            "From", "format"
        ]
    );
}
