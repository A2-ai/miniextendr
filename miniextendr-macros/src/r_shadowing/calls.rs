use std::ops::Range;

/// The base functions that generated wrapper text calls by their bare names.
///
/// A call to one of these is qualified when a formal of the wrapper has the
/// same name. The `generated_callees_are_listed` test checks the generated
/// wrappers in the macro snapshots and the tracked cross-package wrapper
/// files, and fails on a callee that is missing here and is not one of the
/// framework's names a declared formal can't take.
pub(crate) const BASE_CALLEES: &[&str] = &[
    ".Call",
    ".subset2",
    "NextMethod",
    // The seed contract of `rng(seed = ..)` (#2198), with `as.list`,
    // `assign`, `get`, `globalenv` and `set.seed`.
    "RNGkind",
    "UseMethod",
    "all",
    "any",
    "anyNA",
    "append",
    "as.character",
    "as.complex",
    "as.double",
    "as.integer",
    "as.list",
    "as.list.environment",
    "as.name",
    "assign",
    "attr",
    "baseenv",
    "c",
    "call",
    // The empty completion of a restored pointer under
    // `restored(refuse = "every_read")` (#1901).
    "character",
    "class",
    "complex",
    "cumsum",
    "dQuote",
    "data.class",
    "do.call",
    "double",
    "emptyenv",
    "endsWith",
    "environment",
    "environmentName",
    "errorCondition",
    "eval",
    "exists",
    "formals",
    "format",
    "get",
    "get0",
    "getOption",
    "gettextf",
    "globalenv",
    "grep",
    "identical",
    "ifelse",
    "inherits",
    "integer",
    "invisible",
    "is.atomic",
    "is.call",
    "is.character",
    "is.complex",
    "is.double",
    "is.environment",
    "is.factor",
    "is.function",
    "is.integer",
    "is.list",
    "is.logical",
    "is.na",
    "is.name",
    "is.null",
    "is.numeric",
    "is.object",
    "is.primitive",
    "is.raw",
    "is.symbol",
    "isFALSE",
    "isTRUE",
    "lapply",
    "length",
    "list",
    "list2env",
    "local",
    "ls",
    "match",
    "matrix",
    "max",
    "message",
    "min",
    "missing",
    "names",
    // The argument count an `NArgs` parameter receives (#1860).
    "nargs",
    "nchar",
    "new.env",
    "nzchar",
    "oldClass",
    "on.exit",
    // The environment a quoted argument is forwarded with.
    "parent.frame",
    "paste",
    "paste0",
    // The list lookup of the S3 field methods (#1891).
    "pmatch",
    "quote",
    "return",
    "seq.int",
    "seq_along",
    "set.seed",
    "setdiff",
    "signalCondition",
    "simpleWarning",
    "sort",
    "sprintf",
    "standardGeneric",
    "startsWith",
    "stop",
    "strsplit",
    "structure",
    "substitute",
    "substr",
    "switch",
    "sys.call",
    "sys.frames",
    "sys.function",
    "sys.parent",
    "sys.parents",
    "topenv",
    "trunc",
    "typeof",
    "unclass",
    "unique",
    "unlist",
    "unname",
    "vapply",
    "vector",
    "warning",
    "which",
];

/// These are reserved as formals but can still be defined by a package.
pub(super) const PACKAGE_ONLY: &[&str] = &["...length", "...names"];

// region: lexer

/// Byte ranges of the R identifiers in `text`, skipping strings (`"..."`,
/// `'...'`), raw strings (`r"(...)"`, `R'[...]'`, `r"-{...}-"`), comments,
/// backtick names, `%op%` operators and numbers.
pub(super) fn identifiers(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(c) = text[i..].chars().next() {
        match c {
            '"' | '\'' | '`' => i = quoted_end(text, i, c),
            '#' => i = text[i..].find('\n').map_or(text.len(), |n| i + n),
            '%' => i = infix_end(text, i),
            c if c.is_ascii_digit() => i = ident_end(text, i),
            c if c.is_alphabetic() || c == '.' => {
                let end = ident_end(text, i);
                if matches!(&text[i..end], "r" | "R")
                    && let Some(raw_end) = raw_string_end(text, end)
                {
                    i = raw_end;
                    continue;
                }
                out.push(i..end);
                i = end;
            }
            c => i += c.len_utf8(),
        }
    }
    out
}

/// End of the identifier (or number) starting at `start`.
pub(super) fn ident_end(text: &str, start: usize) -> usize {
    text[start..]
        .char_indices()
        .find(|&(_, c)| !(c.is_alphanumeric() || c == '.' || c == '_'))
        .map_or(text.len(), |(n, _)| start + n)
}

/// End of the string or backtick name opened by `quote` at `start`, after its
/// closing quote. A backslash escapes the next character.
pub(super) fn quoted_end(text: &str, start: usize, quote: char) -> usize {
    let mut chars = text[start + 1..].char_indices();
    while let Some((n, c)) = chars.next() {
        if c == '\\' {
            chars.next();
        } else if c == quote {
            return start + 1 + n + c.len_utf8();
        }
    }
    text.len()
}

/// End of the `%op%` operator starting at `start`, or just past the `%` when
/// the line has no closing `%`.
pub(super) fn infix_end(text: &str, start: usize) -> usize {
    let rest = &text[start + 1..];
    let line = &rest[..rest.find('\n').unwrap_or(rest.len())];
    line.find('%').map_or(start + 1, |n| start + 1 + n + 1)
}

/// End of the raw string whose quote is at `quote_at`, right after an `r` or
/// `R`: the quote, any dashes, and an opening `(`, `[` or `{`, closed by the
/// matching bracket, the same dashes and the same quote. `None` when the
/// quote does not open a raw string.
fn raw_string_end(text: &str, quote_at: usize) -> Option<usize> {
    let rest = &text[quote_at..];
    let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let dashes = rest[1..].chars().take_while(|&c| c == '-').count();
    let close = match rest[1 + dashes..].chars().next()? {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        _ => return None,
    };
    let terminator = format!("{close}{}{quote}", "-".repeat(dashes));
    let body = 1 + dashes + 1;
    Some(
        rest[body..]
            .find(&terminator)
            .map_or(text.len(), |n| quote_at + body + n + terminator.len()),
    )
}

/// Whether the identifier ending at `end` is called: followed by optional
/// spaces and `(`.
pub(super) fn is_call(text: &str, end: usize) -> bool {
    text[end..].trim_start_matches([' ', '\t']).starts_with('(')
}

/// Whether the identifier starting at `start` follows `::`, `:::`, `$` or `@`,
/// so it names a namespace export or a member, not a function in scope.
pub(super) fn is_accessed(text: &str, start: usize) -> bool {
    let before = text[..start].trim_end();
    before.ends_with("::") || before.ends_with('$') || before.ends_with('@')
}

// endregion

/// Prefix a bare call, leaving comments, strings and member names alone.
/// The package pass sees the final names; the formal pass also knows the
/// placeholder for the choices vector that will become a call to `c`.
pub(super) fn prefix_calls<'a>(
    text: &'a str,
    prefix: &str,
    mut applies: impl FnMut(&str, bool, bool) -> bool,
) -> std::borrow::Cow<'a, str> {
    let mut out = String::new();
    let mut copied = 0;
    for id in identifiers(text) {
        let name = &text[id.clone()];
        if applies(
            name,
            is_call(text, id.end),
            text[..id.start].ends_with(AUTHOR),
        ) && !is_accessed(text, id.start)
        {
            out.push_str(&text[copied..id.start]);
            out.push_str(prefix);
            copied = id.start;
        }
    }
    if out.is_empty() {
        return std::borrow::Cow::Borrowed(text);
    }
    out.push_str(&text[copied..]);
    std::borrow::Cow::Owned(out)
}

/// Private delimiter on a package call in an author hook. The formal-name
/// pass still qualifies it if necessary; the writer removes the delimiter.
pub(super) const AUTHOR: &str = "\u{1f}";
