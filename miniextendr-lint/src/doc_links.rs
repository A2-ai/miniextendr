//! The doc-comment text of `#[miniextendr]` items that reaches roxygen2 as
//! markdown, its `pkg::topic` links (MXL204) and leading function links (MXL206).
//!
//! The walk mirrors `miniextendr-macros/src/roxygen.rs`: leading prose comes
//! first, then `@tag` sections. The text of a code tag (`@examples`, ...) is not
//! markdown, and the lines after a single-line tag (`@export`, ...) stay in
//! rustdoc only. Fenced code blocks are skipped. Keep `MULTILINE_TAGS` and
//! `CODE_TAGS` in sync with that file.

use syn::Attribute;
use syn::spanned::Spanned;

/// Tags whose text runs over several lines (`MULTILINE_TAGS` in the macros).
const MULTILINE_TAGS: &[&str] = &[
    "description",
    "details",
    "return",
    "returns",
    "param",
    "note",
    "seealso",
    "section",
    "format",
    "references",
    "slot",
    "field",
    "value",
    "prop",
    "describeIn",
    "family",
    "inherit",
    "inheritParams",
    "inheritSection",
    "source",
    "author",
];

/// One line of doc text that roxygen2 reads as markdown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkdownLine {
    /// 1-based source line.
    pub line: usize,
    /// The text, with the `@tag name` prefix removed on a tag's first line.
    pub text: String,
    /// A code span cannot continue across a tag, a blank line or a fence.
    pub starts_block: bool,
    /// Whether the line is leading prose (before the first `@tag`).
    pub leading_prose: bool,
}

/// A `pkg::topic` link as roxygen2 reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PkgLink {
    /// 1-based source line.
    pub line: usize,
    /// The link as written, brackets included.
    pub written: String,
    /// Everything before the last `::` of the target.
    pub pkg: String,
    /// Whether it sits in leading prose.
    pub leading_prose: bool,
}

/// Links found in a file's roxygen-bound doc comments.
#[derive(Debug, Default)]
pub struct DocLinks {
    /// Package-qualified references anywhere on a rendered page (MXL204).
    pub packages: Vec<PkgLink>,
    /// Bare function links in promoted prose, as written and their line (MXL206).
    pub prose_calls: Vec<(String, usize)>,
}

impl DocLinks {
    /// Scan a doc block once for both rules. Only function and impl docs
    /// promote leading prose, and an explicit `@description` replaces it.
    pub fn collect(&mut self, attrs: &[Attribute], promotes_prose: bool) {
        let promote = promotes_prose && !has_tag(attrs, "description");
        let mut ticks = 0;
        for md in markdown_lines(attrs) {
            if md.starts_block {
                ticks = 0;
            }
            for (written, target) in bracketed_targets(&md.text, &mut ticks) {
                if md.leading_prose && promote && !written.contains("][") && is_r_call(target) {
                    self.prose_calls.push((written.to_string(), md.line));
                }
                if let Some(pkg) = r_package_of(target) {
                    self.packages.push(PkgLink {
                        line: md.line,
                        written: written.to_string(),
                        pkg: pkg.to_string(),
                        leading_prose: md.leading_prose,
                    });
                }
            }
        }
    }
}

/// A bare `name()` or `pkg::name()`. Reject Rust-only paths using the
/// same package-name check as MXL204.
fn is_r_call(target: &str) -> bool {
    let Some(name) = target.strip_suffix("()") else {
        return false;
    };
    let name = match name.rsplit_once("::") {
        Some((_, name)) if r_package_of(target).is_some() => name,
        Some(_) => return false,
        None => name,
    };
    let mut chars = name.chars();
    match chars.next() {
        Some('.') if !chars.as_str().starts_with(|c: char| c.is_ascii_digit()) => {}
        Some(c) if c.is_ascii_alphabetic() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.'))
}

/// Whether the doc comment of `attrs` has a `@tag` line for `tag`: its first
/// word for a one-word `tag` (`noRd`), its whole text for a longer one
/// (`keywords internal`), as `has_roxygen_tag` in the macros matches it.
pub fn has_tag(attrs: &[Attribute], tag: &str) -> bool {
    attrs.iter().any(|attr| {
        let syn::Meta::NameValue(nv) = &attr.meta else {
            return false;
        };
        let syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(lit),
            ..
        }) = &nv.value
        else {
            return false;
        };
        attr.path().is_ident("doc")
            && lit.value().lines().any(|line| {
                line.trim_start().strip_prefix('@').is_some_and(|rest| {
                    if tag.contains(' ') {
                        rest.trim() == tag
                    } else {
                        rest.split_whitespace().next() == Some(tag)
                    }
                })
            })
    })
}

/// The doc text of `attrs` that roxygen2 reads as markdown.
pub fn markdown_lines(attrs: &[Attribute]) -> Vec<MarkdownLine> {
    let mut out = Vec::new();
    // `None` is leading prose; `Some(true)` a tag whose text is markdown.
    let mut section: Option<bool> = None;
    let mut fence: Option<String> = None;
    let mut starts_block = true;
    for attr in attrs {
        if !attr.path().is_ident("doc") {
            continue;
        }
        let syn::Meta::NameValue(nv) = &attr.meta else {
            continue;
        };
        let syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(lit),
            ..
        }) = &nv.value
        else {
            continue;
        };
        let first_line = attr.span().start().line;
        for (offset, raw) in lit.value().split('\n').enumerate() {
            let trimmed = raw.trim_start();
            if let Some(open) = &fence {
                if trimmed.starts_with(open.as_str())
                    && trimmed.trim_start_matches(&open[..1]).trim().is_empty()
                {
                    fence = None;
                }
                continue;
            }
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                let run = trimmed.len() - trimmed.trim_start_matches(&trimmed[..1]).len();
                fence = Some(trimmed[..run].to_string());
                starts_block = true;
                continue;
            }
            let mut text = raw;
            if let Some(rest) = trimmed.strip_prefix('@')
                && rest.starts_with(|c: char| c.is_ascii_alphabetic())
            {
                let name_end = rest
                    .find(|c: char| !c.is_ascii_alphanumeric())
                    .unwrap_or(rest.len());
                section = Some(MULTILINE_TAGS.contains(&&rest[..name_end]));
                starts_block = true;
                text = &rest[name_end..];
            }
            if section != Some(false) {
                out.push(MarkdownLine {
                    line: first_line + offset,
                    text: text.to_string(),
                    starts_block,
                    leading_prose: section.is_none(),
                });
                starts_block = text.trim().is_empty();
            }
        }
    }
    out
}

/// The `[...]` link targets in one line of markdown, as `(written, target)`.
///
/// Mirrors the scanner in `miniextendr-macros/src/roxygen.rs`
/// (`sanitize_roxygen_links`): code spans and `\[` are skipped, an inline
/// `[text](dest)` is no R link, `[text][target]` has its own target and
/// `[target]` is its own.
fn bracketed_targets<'a>(s: &'a str, ticks: &mut usize) -> Vec<(&'a str, &'a str)> {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        match bytes[i] {
            b'`' => {
                // A code span can cross a line and closes with the same run length.
                let start = i;
                while bytes.get(i) == Some(&b'`') {
                    i += 1;
                }
                if *ticks == 0 {
                    *ticks = i - start;
                } else if *ticks == i - start {
                    *ticks = 0;
                }
                continue;
            }
            b'[' if *ticks == 0 && !(i > 0 && bytes[i - 1] == b'\\') => {
                if let Some(close_rel) = s[i + 1..].find(']') {
                    let close = i + 1 + close_rel;
                    let inner = &s[i + 1..close];
                    match bytes.get(close + 1) {
                        Some(b'(') => {}
                        Some(b'[') => {
                            if let Some(t_rel) = s[close + 2..].find(']') {
                                let end = close + 2 + t_rel + 1;
                                out.push((&s[i..end], &s[close + 2..end - 1]));
                                i = end;
                                continue;
                            }
                            // An unfinished reference still isn't a bare link.
                        }
                        _ => out.push((&s[i..close + 1], inner)),
                    }
                    i = close + 1;
                    continue;
                }
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// The R package roxygen2 links `target` into, when it reads it as `pkg::topic`
/// for a package name R accepts and a Rust path root it does not own.
fn r_package_of(target: &str) -> Option<&str> {
    let target = target.trim();
    let target = target
        .strip_prefix('`')
        .and_then(|t| t.strip_suffix('`'))
        .unwrap_or(target);
    if target.contains(char::is_whitespace) {
        return None;
    }
    let (pkg, topic) = target.rsplit_once("::")?;
    let topic = topic.strip_suffix("()").unwrap_or(topic);
    let name_ok = pkg.len() >= 2
        && pkg.starts_with(|c: char| c.is_ascii_alphabetic())
        && !pkg.ends_with('.')
        && pkg.chars().all(|c| c.is_ascii_alphanumeric() || c == '.');
    let topic_ok = !topic.is_empty()
        && topic
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
    (name_ok && topic_ok && !matches!(pkg, "crate" | "self" | "Self")).then_some(pkg)
}

#[cfg(test)]
mod tests;
