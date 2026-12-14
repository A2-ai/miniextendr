//! Aliases shared by `#[derive(MatchArg)]` and literal `choices(...)`.

use quote::{ToTokens, quote};
use syn::{LitStr, Token, ext::IdentExt, parse::ParseStream};

/// The spelling and target stay spanned through validation. Only the R
/// matcher and an `Either` refusal need these, never the formal or usage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Alias {
    pub spelling: LitStr,
    pub target: LitStr,
    pub listed: bool,
}

impl ToTokens for Alias {
    fn to_tokens(&self, tokens: &mut proc_macro2::TokenStream) {
        let spelling = self.spelling.value();
        let target = self.target.value();
        let new = if self.listed {
            quote!(new)
        } else {
            quote!(unlisted)
        };
        tokens.extend(
            quote! { ::miniextendr_api::match_arg::MatchArgAlias::#new(#spelling, #target) },
        );
    }
}

/// One `aliases(grey = "gray", "light grey" = "gray", listed = false)`
/// group, or the inside of a method's `aliases(color(...))`. Quoting the
/// spelling allows arbitrary R strings, including the word `"listed"`.
pub(crate) fn parse(input: ParseStream<'_>) -> syn::Result<Vec<Alias>> {
    let mut pairs = Vec::new();
    let mut listed = None;
    while !input.is_empty() {
        let (key, is_flag) = if input.peek(LitStr) {
            (input.parse()?, false)
        } else {
            let name = input.call(syn::Ident::parse_any)?;
            (
                LitStr::new(&crate::naming::ident_name(&name), name.span()),
                name == "listed",
            )
        };
        input.parse::<Token![=]>()?;
        if is_flag {
            let value: syn::LitBool = input.parse()?;
            if listed.replace(value.value).is_some() {
                return Err(syn::Error::new(
                    key.span(),
                    "`listed` is given twice in this alias group",
                ));
            }
        } else {
            pairs.push((key, input.parse::<LitStr>()?));
        }
        if !input.is_empty() {
            input.parse::<Token![,]>()?;
        }
    }
    if pairs.is_empty() {
        return Err(
            input.error("`aliases` needs at least one spelling and choice, e.g. `grey = \"gray\"`")
        );
    }
    Ok(pairs
        .into_iter()
        .map(|(spelling, target)| Alias {
            spelling,
            target,
            listed: listed.unwrap_or(true),
        })
        .collect())
}

/// Check every alias at expansion. A prefix of its own choice is harmless,
/// but a prefix of a different choice would change what typing it selects.
/// The wrappers writer mirrors these rules for handwritten implementations.
pub(crate) fn check_aliases(choices: &[String], aliases: &mut [Alias]) -> syn::Result<()> {
    let mut errors: Option<syn::Error> = None;
    let mut seen = std::collections::HashSet::new();
    for entry in aliases.iter() {
        let mut span = entry.spelling.span();
        let alias = entry.spelling.value();
        let target = entry.target.value();
        let problem = if alias.is_empty() {
            Some("an alias can't be empty: the empty string matches no choice".to_string())
        } else if alias.contains('\0') {
            Some("an alias cannot contain NUL".to_string())
        } else if alias == "NA" {
            Some("alias \"NA\" would read as a missing value".to_string())
        } else if choices.contains(&alias) {
            Some(format!("alias {alias:?} is already a choice"))
        } else if !seen.insert(alias.clone()) {
            Some(format!("alias {alias:?} is given more than once"))
        } else if !choices.contains(&target) {
            span = entry.target.span();
            Some(format!(
                "alias {alias:?} names {target:?}, which is not a choice"
            ))
        } else {
            choices
                .iter()
                .find(|choice| **choice != target && choice.starts_with(alias.as_str()))
                .map(|other| {
                    format!(
                        "alias {alias:?} for {target:?} is a prefix of the choice {other:?}, \
                         so it would change what typing {alias:?} selects"
                    )
                })
        };
        if let Some(problem) = problem {
            let error = syn::Error::new(span, problem);
            match errors.as_mut() {
                Some(errors) => errors.combine(error),
                None => errors = Some(error),
            }
        }
    }
    if let Some(errors) = errors {
        return Err(errors);
    }
    // The errors list aliases in choice order, then as written (#2148).
    aliases.sort_by_cached_key(|alias| {
        let target = alias.target.value();
        choices.iter().position(|choice| *choice == target)
    });
    Ok(())
}

/// The same arguments that `registry::match_arg_aliases_arg` emits for an
/// enum, known at expansion for a literal list. All strings pass through
/// R literal escaping, including the whole clause displayed in messages.
pub(crate) fn r_args(aliases: &[Alias]) -> String {
    use crate::naming::r_string_escape;
    if aliases.is_empty() {
        return String::new();
    }
    let mut pairs = Vec::new();
    let mut listed = Vec::new();
    for entry in aliases {
        let spelling = entry.spelling.value();
        let choice = entry.target.value();
        pairs.push(format!(
            "\"{}\" = \"{}\"",
            r_string_escape(&spelling),
            r_string_escape(&choice)
        ));
        if entry.listed {
            listed.push(format!("\"{spelling}\" for \"{choice}\""));
        }
    }
    let mut args = format!(", aliases = base::c({})", pairs.join(", "));
    if !listed.is_empty() {
        let clause = format!(" (or {})", listed.join(", "));
        args.push_str(&format!(", listed = \"{}\"", r_string_escape(&clause)));
    }
    args
}
