//! Calls to base functions that a formal of the same name would shadow.
//!
//! Generated R wrappers call base functions by their bare names: the
//! precondition guards call `isTRUE()` and `length()`, a choice formal's
//! default is `c("a", "b")`, a `Missing<T>` argument is forwarded as
//! `if (missing(x)) quote(expr=) else x`, the check after `.Call()` calls
//! `inherits()` and `attr()`, and dots are forwarded as `list(...)` (or, for
//! `LazyDots`, the frame as `environment()`). R looks
//! up the name of a called function starting in the wrapper's own frame, so a
//! formal with the same name comes first: forcing it fails when the argument
//! was omitted, and a function passed there is called in place of the base
//! function.
//!
//! The rule: inside a generated wrapper, a call to one of these base functions
//! always means the base function, even when a formal has that name.
//! [`qualify_shadowed_calls`] writes `base::length(...)` for each call whose
//! name is also a formal of the wrapper, and leaves every other call alone. It
//! runs where every wrapper is finalized
//! ([`r_wrapper_raw_literal`](crate::r_wrapper_raw_literal)), so no emitter
//! can leave it out, and the author R code spliced into a wrapper (`r_entry`,
//! `r_on_exit`, `r_post_checks`, parameter defaults) is qualified the same way.
//!
//! A formal is a Rust parameter name without its leading underscores and
//! without `r#`, unless the parameter declares its R name with `r_name`
//! (#1842). A Rust identifier cannot contain `.`, so only a declared formal can
//! be named `is.character`, `match.call` or `.Call`: dotted base callees are
//! listed and qualified like the others. A declared formal can't take a name
//! of the framework's own (`.miniextendr_arg_error`, `.mx_self`, `.call`,
//! `.Generic`; `r_wrapper_builder::declared_formal_problem`), so the calls to
//! those are never qualified.
//!
//! Only the colliding calls are qualified because `::` costs time on every
//! call: the byte compiler compiles `base::f(x)` as a call to the `::`
//! primitive instead of inlining `f`. On a byte-compiled one-argument wrapper,
//! qualifying the guards added about 200 ns per call (+19%), and qualifying
//! every call about 475 ns (+44%). When no formal collides, the text is
//! returned unchanged.
//!
//! Three generators do not finalize through here: the sidecar accessors of
//! `#[derive(ExternalPtr)]`, the functions `#[derive(Vctrs)]` emits and the
//! `all.equal()` methods of `#[derive(AllEqual)]`. Their formals are fixed
//! (`x`, `value`, `to`, `target`, `current`, `tolerance`, `scale`, ...), and
//! none of their bodies calls a function of one of those names.

use std::borrow::Cow;
use std::collections::BTreeSet;

mod calls;
use calls::*;

/// An author hook can intentionally call a package function, not its base
/// namesake. Mark only those calls, not the surrounding generated checks.
pub(crate) fn author_code(text: &str) -> Cow<'_, str> {
    prefix_calls(text, AUTHOR, |name, call, _| {
        call && (BASE_CALLEES.contains(&name) || PACKAGE_ONLY.contains(&name))
    })
}

/// The R formals of every wrapper built from `signatures`, each a parameter
/// list with the formals it declares: the union of each signature's
/// [`r_formal_names`](crate::r_wrapper_builder::r_formal_names).
///
/// An impl block or a trait impl is finalized as one text, so its formals are
/// pooled across its methods. A method whose sibling has a colliding formal is
/// then qualified too, which calls the same function.
pub(crate) fn formal_names<'a>(
    signatures: impl IntoIterator<
        Item = (
            &'a syn::punctuated::Punctuated<syn::FnArg, syn::token::Comma>,
            crate::r_wrapper_builder::Formals,
        ),
    >,
) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (inputs, formals) in signatures {
        out.extend(
            crate::r_wrapper_builder::r_formal_names(inputs, &formals).map(|(name, _)| name),
        );
    }
    out
}

/// Write `base::` before every call in `text` to a [`BASE_CALLEES`] function
/// that shares its name with one of `formals`.
///
/// A call is a name followed by optional spaces and `(`. Strings, raw strings,
/// comments (roxygen blocks included) and backtick names are left as they are,
/// as is a name after `::`, `:::`, `$` or `@`. A replacement call
/// (`class(x) <- v`) is qualified too: R resolves `base::class(x) <- v`
/// through `base::"class<-"`. The match_arg choices placeholder, which the
/// wrapper writer replaces with `c(<choices>)`, counts
/// as a call to `c`.
///
/// Returns `text` borrowed when nothing is qualified.
pub(crate) fn qualify_shadowed_calls<'t>(
    text: &'t str,
    formals: &BTreeSet<String>,
) -> Cow<'t, str> {
    let hits: Vec<&str> = BASE_CALLEES
        .iter()
        .copied()
        .filter(|name| formals.contains(*name))
        .collect();
    if hits.is_empty() {
        return Cow::Borrowed(text);
    }
    prefix_calls(text, "base::", |name, call, _| {
        if name.starts_with(crate::match_arg_keys::CHOICES_PLACEHOLDER_PREFIX) {
            hits.contains(&"c")
        } else {
            call && hits.contains(&name)
        }
    })
}

/// Whether the R code `text` refers to the variable `name`: the name as an
/// identifier outside strings, comments and backtick names, not after `::`,
/// `:::`, `$` or `@`, and not as an argument name before a lone `=`.
pub(crate) fn refers_to(text: &str, name: &str) -> bool {
    identifiers(text).into_iter().any(|ident| {
        text[ident.clone()] == *name
            && !is_accessed(text, ident.start)
            && !is_argument_name(text, ident.end)
    })
}

/// Whether the identifier ending at `end` names an argument: followed by
/// optional spaces and a lone `=`, not `==`.
fn is_argument_name(text: &str, end: usize) -> bool {
    let rest = text[end..].trim_start_matches([' ', '\t']);
    rest.starts_with('=') && !rest.starts_with("==")
}

#[cfg(test)]
mod tests;
