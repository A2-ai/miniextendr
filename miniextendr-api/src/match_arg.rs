//! `match.arg`-style enum conversion for R string arguments.
//!
//! This module provides the [`MatchArg`] trait for converting between Rust
//! fieldless enums and R character strings with `match.arg` semantics
//! (exact match or unique partial matching).
//!
//! # Usage
//!
//! ```ignore
//! use miniextendr_api::MatchArg;
//!
//! #[derive(Copy, Clone, MatchArg)]
//! #[match_arg(rename_all = "snake_case")]
//! enum Mode {
//!     Fast,
//!     Safe,
//!     Debug,
//! }
//!
//! #[miniextendr]
//! fn run(#[miniextendr(match_arg)] mode: Mode) -> String {
//!     format!("{mode:?}")
//! }
//! ```
//!
//! The generated R wrapper uses `base::match.arg()` for validation before
//! the main `.Call()`, giving users familiar R error messages and partial
//! matching.
//!
//! An `Option<T>` parameter (`#[miniextendr(match_arg)] mode: Option<Mode>`)
//! is the optional form: the R formal defaults to `NULL`, `NULL` and a plain
//! `NA` convert to `None` (#2305), and any other value is matched as usual.
//! The generated C wrapper decodes it with [`match_arg_option_from_sexp`]
//! (there is no `TryFromSexp for Option<T>` blanket: that slot belongs to the
//! newtype forwarding impls in [`crate::newtype`], and a downstream crate
//! cannot add one for its own enum under the orphan rule), so a hand-written
//! `MatchArg` impl needs nothing extra.
//!
//! A `Missing<..>` around the parameter type (`Missing<T>`,
//! `Missing<Option<T>>`, `Missing<Vec<T>>` for `several_ok`) keeps the choice
//! vector as the R formal and reports an omitted argument as
//! `Missing::Absent` (#1551), as it does that formal passed whole for a
//! single choice (#2152); the C wrapper decodes it with
//! [`match_arg_missing_or`] around the decoder of the inner type.
//!
//! With the `either` feature, `Either<T, R>` takes a choice or a value of
//! another kind: character or factor input is matched and becomes `Left(T)`,
//! anything else converts to `R` (`match_arg_either_or`). A `several_ok` list
//! takes the same split as `Either<Vec<T>, R>` or `Either<Box<[T]>, R>`
//! (#1612): character or factor input is matched element by element and
//! becomes `Left(Vec<T>)`, anything else converts to `R`.
//!
//! [`MatchArg::ALIASES`] (`#[match_arg(alias = "grey")]` on a variant) adds
//! other spellings of a choice, matched only when typed in full, by every
//! matcher on both sides. An error that lists the choices names them after
//! the choices (`(or "grey" for "gray")`), unless an alias opts out with
//! `listed = false`; the formal, the usage and the `@param` line list the
//! choices only.
//!
//! `several_ok` parameters are validated strictly on the R side: every element
//! has to match a choice, and `NULL` selects every choice (the same fallback
//! [`match_arg_vec_from_sexp`] applies). Under `Either`, `NULL` is not a
//! choice: it goes to `R` (or is `None` under `Option<Either<..>>`).

use crate::condition::ArgError;
use crate::from_r::{ElementErrors, NativeBorrow, SexpError, TryFromSexp, charsxp_to_cow_lossy};
use crate::gc_protect::ProtectScope;
use crate::{R_xlen_t, SEXP, SEXPTYPE, SexpExt};

/// Physical factor codes are a single read/write contract, never one-way.
#[doc(hidden)]
pub type FactorCodec<T> = (fn(&T) -> i32, fn(i32) -> Option<T>);

/// Trait for enum types that support `match.arg`-style string conversion.
///
/// Implementors provide a fixed set of choice strings and bidirectional
/// conversion between enum variants and their string representations.
///
/// Use `#[derive(MatchArg)]` to auto-generate this implementation. A wrapper
/// that implements `MatchArg` by hand can derive [`MatchArgIntoR`](crate::MatchArgIntoR)
/// to return its [`to_choice`](Self::to_choice) string to R.
pub trait MatchArg: Sized + 'static {
    /// The canonical choice strings, in variant declaration order.
    ///
    /// The first choice is the default when the R argument is `NULL`.
    const CHOICES: &'static [&'static str];

    /// Descriptions for generated R parameter help, keyed by canonical
    /// choice (after renaming). Leave out choices without a description.
    /// `#[derive(MatchArg)]` takes these from the variants' leading prose.
    /// A handwritten `@param` takes precedence over the generated list.
    const CHOICE_DOCS: &'static [(&'static str, &'static str)] = &[];

    /// Other spellings of a choice: [`MatchArgAlias::new("grey",
    /// "gray")`](MatchArgAlias::new) lets a user write `"grey"` for the choice
    /// `"gray"` (#1843).
    ///
    /// An alias selects its choice only when typed in full: a prefix matches
    /// the choices alone, so `"gr"` stays the prefix of `"gray"` it was. Every
    /// matcher reads it, the generated wrapper's check and the Rust side
    /// alike ([`match_arg_from_sexp`], [`match_arg_param`],
    /// [`match_arg_vec_from_sexp`] element by element, the `Either` arm).
    ///
    /// Every error that lists the choices names the listed aliases after
    /// them, `'color' should be one of "red", "gray", "blue" (or "grey" for
    /// "gray")`, on both sides (#2148). An alias built with
    /// [`MatchArgAlias::unlisted`] is matched the same way and named by no
    /// error. The R formal, the usage and the `@param` line list `CHOICES`
    /// only.
    ///
    /// `#[derive(MatchArg)]` fills it from `#[match_arg(alias = "...")]` on a
    /// variant (`listed = false` for an unlisted one). A hand-written impl
    /// lists its aliases here, not in [`from_choice`](Self::from_choice),
    /// which the R-side check never reaches. The wrappers writer refuses, for
    /// a type used as a `match_arg` parameter, an alias that is empty, `"NA"`,
    /// a choice, repeated, or a prefix of a choice other than its own, and a
    /// target that is not a choice.
    const ALIASES: &'static [MatchArgAlias] = &[];

    /// Convert a choice string to the corresponding enum variant.
    ///
    /// Returns `None` if the string doesn't match any choice exactly. An
    /// alias is not a choice: [`ALIASES`](Self::ALIASES) maps it.
    fn from_choice(choice: &str) -> Option<Self>;

    /// Convert the enum variant to its canonical choice string.
    fn to_choice(&self) -> &'static str;

    /// Encode and decode exact factor codes instead of choice labels.
    #[doc(hidden)]
    const __MX_FACTOR: Option<FactorCodec<Self>> = None;

    /// How `Vec<Self>` converts to R, through the
    /// [`IntoRVecElement`](crate::newtype::IntoRVecElement) bridge below:
    /// a character vector of the choices ([`match_arg_vec_into_sexp`]).
    /// `#[derive(RFactor)]` and `#[as_factor]` override it with a
    /// factor of the type's levels, so `Vec<Self>` converts like `Self`.
    #[doc(hidden)]
    fn __mx_vec_into_sexp(values: Vec<Self>) -> SEXP {
        match_arg_vec_into_sexp(values)
    }
}

/// One entry of [`MatchArg::ALIASES`]: `alias`, another spelling of the
/// choice `choice`, and whether the errors that list the choices name it.
///
/// ```ignore
/// const ALIASES: &'static [MatchArgAlias] = &[
///     MatchArgAlias::new("oral", "extravascular"),
///     MatchArgAlias::unlisted("ev", "extravascular"),
/// ];
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MatchArgAlias {
    /// The other spelling, matched only when typed in full.
    pub alias: &'static str,
    /// The choice it selects, one of [`MatchArg::CHOICES`].
    pub choice: &'static str,
    /// Whether an error that lists the choices names this alias after them
    /// (`(or "oral" for "extravascular")`, #2148).
    pub listed: bool,
}

impl MatchArgAlias {
    /// A listed alias, what `#[match_arg(alias = "...")]` makes: the errors
    /// that list the choices name it.
    pub const fn new(alias: &'static str, choice: &'static str) -> Self {
        Self {
            alias,
            choice,
            listed: true,
        }
    }

    /// An unlisted alias, what `#[match_arg(alias = "...", listed = false)]`
    /// makes: matched like any alias, named by no error.
    pub const fn unlisted(alias: &'static str, choice: &'static str) -> Self {
        Self {
            alias,
            choice,
            listed: false,
        }
    }
}

/// The words of a `match_arg` argument error, shared by the wrappers
/// preamble's `.miniextendr_match_arg` / `.miniextendr_match_arg_several`
/// (`registry::ARG_CHECK_HELPERS`, built with `concat!`) and
/// [`MatchArgError::arg_error`], so R and Rust word these errors from one
/// source (#1741). The generated conversion of a `match_arg` type words its
/// error with `arg_error` too (#1767). `or` and `alias_for` are the words of
/// the clause naming the listed aliases ([`listed_aliases_clause`], #2148),
/// which the wrappers writer renders in Rust and passes to the R helpers as
/// their `listed` argument. `is_na` is the error of an `NA` that matches no
/// choice, and of a non-character value holding `NA`, as `no_na` words it.
/// It expands to string literals.
macro_rules! match_arg_wording {
    (not_character) => {
        "must be NULL or a character vector"
    };
    (not_scalar) => {
        "must be of length 1"
    };
    (empty_several) => {
        "must be of length >= 1"
    };
    (not_a_choice) => {
        "should be one of"
    };
    (is_na) => {
        "must not be NA"
    };
    (or) => {
        "or"
    };
    (alias_for) => {
        "for"
    };
}
// The R helpers (host-only) read it from here; this module uses it in place.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use match_arg_wording;

/// Error type for `MatchArg` conversion failures.
///
/// Every variant carries the type's choices and aliases, so an error can say
/// what the value must be (`'mode' should be one of "fast", "slow" (or
/// "quick" for "fast")`) whichever way it was wrong.
#[derive(Debug, Clone)]
pub enum MatchArgError {
    /// The SEXP was not a character or factor type.
    InvalidType {
        /// The SEXPTYPE that was given.
        actual: SEXPTYPE,
        /// The valid choices.
        choices: &'static [&'static str],
        /// The type's aliases ([`MatchArg::ALIASES`]).
        aliases: &'static [MatchArgAlias],
    },
    /// The input had length != 1.
    InvalidLength {
        /// The length that was given.
        actual: usize,
        /// The valid choices.
        choices: &'static [&'static str],
        /// The type's aliases ([`MatchArg::ALIASES`]).
        aliases: &'static [MatchArgAlias],
    },
    /// A several-choice argument was given an empty character vector.
    Empty {
        /// The valid choices.
        choices: &'static [&'static str],
        /// The type's aliases.
        aliases: &'static [MatchArgAlias],
    },
    /// A several-choice element matched no choice.
    InvalidElement {
        /// One-based positions of all unmatched elements in input order.
        index: Vec<usize>,
        /// The first unmatched input string.
        input: String,
        /// The valid choices.
        choices: &'static [&'static str],
        /// The type's aliases.
        aliases: &'static [MatchArgAlias],
    },
    /// The input was NA.
    IsNa {
        /// Every unmatched position for a several-choice vector, otherwise empty.
        index: Vec<usize>,
        /// The valid choices.
        choices: &'static [&'static str],
        /// The type's aliases ([`MatchArg::ALIASES`]).
        aliases: &'static [MatchArgAlias],
    },
    /// No choice matched the input.
    NoMatch {
        /// The input string that didn't match.
        input: String,
        /// The valid choices.
        choices: &'static [&'static str],
        /// The type's aliases ([`MatchArg::ALIASES`]).
        aliases: &'static [MatchArgAlias],
    },
}

impl MatchArgError {
    /// One-based positions for an invalid several-choice argument.
    pub(crate) fn element_indices(&self) -> &[usize] {
        match self {
            Self::InvalidElement { index, .. } | Self::IsNa { index, .. } => index,
            _ => &[],
        }
    }

    /// [`InvalidType`](Self::InvalidType) for the choices of `T`.
    fn invalid_type<T: MatchArg>(actual: SEXPTYPE) -> Self {
        MatchArgError::InvalidType {
            actual,
            choices: T::CHOICES,
            aliases: T::ALIASES,
        }
    }

    /// [`InvalidLength`](Self::InvalidLength) for the choices of `T`.
    fn invalid_length<T: MatchArg>(actual: usize) -> Self {
        MatchArgError::InvalidLength {
            actual,
            choices: T::CHOICES,
            aliases: T::ALIASES,
        }
    }

    /// [`IsNa`](Self::IsNa) for the choices of `T`.
    fn is_na<T: MatchArg>() -> Self {
        MatchArgError::IsNa {
            index: Vec::new(),
            choices: T::CHOICES,
            aliases: T::ALIASES,
        }
    }

    /// [`NoMatch`](Self::NoMatch) of `input` for the choices of `T`.
    fn no_match<T: MatchArg>(input: &str) -> Self {
        MatchArgError::NoMatch {
            input: input.to_string(),
            choices: T::CHOICES,
            aliases: T::ALIASES,
        }
    }

    /// The choices the value should have been one of.
    pub fn choices(&self) -> &'static [&'static str] {
        match self {
            MatchArgError::InvalidType { choices, .. }
            | MatchArgError::InvalidLength { choices, .. }
            | MatchArgError::Empty { choices, .. }
            | MatchArgError::InvalidElement { choices, .. }
            | MatchArgError::IsNa { choices, .. }
            | MatchArgError::NoMatch { choices, .. } => choices,
        }
    }

    /// The aliases of the choices, listed and unlisted.
    pub fn aliases(&self) -> &'static [MatchArgAlias] {
        match self {
            MatchArgError::InvalidType { aliases, .. }
            | MatchArgError::InvalidLength { aliases, .. }
            | MatchArgError::Empty { aliases, .. }
            | MatchArgError::InvalidElement { aliases, .. }
            | MatchArgError::IsNa { aliases, .. }
            | MatchArgError::NoMatch { aliases, .. } => aliases,
        }
    }

    /// What the value must be, in R terms: `one of "fast", "slow"`, with the
    /// listed aliases after the choices (`one of "fast", "slow" (or "quick"
    /// for "fast")`). An `Either` whose arms both refused a value names a
    /// `match_arg` arm with it (`'x' must be one of "oral", "bolus", or a
    /// single double: got logical`, #1594).
    pub fn expectation(&self) -> String {
        one_of(self.choices(), self.aliases())
    }

    /// The argument error the generated wrapper's `match_arg` check
    /// (`.miniextendr_match_arg`) raises for this value of parameter `param`
    /// (its R name), word for word (#1741):
    ///
    /// - [`InvalidType`](Self::InvalidType): `'mode' must be NULL or a character vector`
    /// - [`InvalidLength`](Self::InvalidLength): `'mode' must be of length 1`
    /// - [`IsNa`](Self::IsNa): `'mode' must not be NA`, the message a `no_na`
    ///   parameter gives an `NA`
    /// - [`NoMatch`](Self::NoMatch): `'mode' should be one of "fast",
    ///   "safe"`, then the listed aliases (`'mode' should be one of "fast",
    ///   "safe" (or "quick" for "fast")`, #2148)
    ///
    /// The choices and the aliases are quoted as R's `dQuote(choices,
    /// FALSE)` quotes them, without escapes. [`match_arg_param`] returns it;
    /// [`ArgError::raise`] raises it as that condition. The generated conversion of a `match_arg`
    /// type, with or without `#[miniextendr(match_arg)]`, raises its message
    /// too (#1767).
    pub fn arg_error(&self, param: &str) -> ArgError {
        ArgError::new(param, self.arg_message(param, self.choices()))
            .with_indices(self.element_indices())
    }

    /// The message of [`arg_error`](Self::arg_error), with the choices listed
    /// in the order of `formal`, the choices of the parameter's R formal:
    /// `T::CHOICES`, or those of a `default = "..."` parameter, which lists
    /// its default first ([`match_arg_param_with_default`]). The listed
    /// aliases follow in the order of `T::CHOICES` whatever the formal, as
    /// the wrappers writer renders them for the R check.
    pub(crate) fn arg_message(&self, param: &str, formal: &[&str]) -> String {
        let what = match self {
            MatchArgError::InvalidType { .. } => match_arg_wording!(not_character).to_string(),
            MatchArgError::InvalidLength { .. } => match_arg_wording!(not_scalar).to_string(),
            MatchArgError::Empty { .. } => match_arg_wording!(empty_several).to_string(),
            MatchArgError::IsNa { .. } => match_arg_wording!(is_na).to_string(),
            MatchArgError::NoMatch { .. } | MatchArgError::InvalidElement { .. } => {
                let element = match self {
                    MatchArgError::InvalidElement { index, input, .. } => index
                        .first()
                        .map(|position| format!("element {position} ({}) ", r_quote(input)))
                        .unwrap_or_default(),
                    _ => String::new(),
                };
                let quoted: Vec<String> = formal.iter().map(|c| r_quote(c)).collect();
                format!(
                    "{element}{} {}{}",
                    match_arg_wording!(not_a_choice),
                    quoted.join(", "),
                    listed_aliases_clause(self.choices(), self.aliases(), r_quote)
                )
            }
        };
        format!("'{param}' {what}")
    }

    /// The reason of this error in R terms, after `<expected>: ` when an
    /// `Either` names this arm in an argument error (#1591): `got "zzz"`,
    /// `got numeric`, `got length 2`, `NA is not allowed`. With
    /// `expected_known = false` (nothing before the reason names the choices)
    /// it is the `Display` text, which says what was expected.
    pub(crate) fn r_reason(&self, expected_known: bool) -> String {
        if !expected_known {
            return self.to_string();
        }
        match self {
            MatchArgError::InvalidType { actual, .. } => {
                format!("got {}", crate::typed_list::sexptype_name(*actual))
            }
            MatchArgError::InvalidLength { actual, .. } => format!("got length {actual}"),
            MatchArgError::Empty { .. } => "got length 0".into(),
            MatchArgError::IsNa { .. } => "NA is not allowed".to_string(),
            MatchArgError::NoMatch { input, .. } | MatchArgError::InvalidElement { input, .. } => {
                match self.element_indices().first() {
                    Some(position) => format!("got {input:?} at element {position}"),
                    None => format!("got {input:?}"),
                }
            }
        }
    }
}

/// `one of "fast", "slow"`: what a `match_arg` / `choices` value must be, in
/// the words of a conversion's argument error that names it beside other
/// accepted values (`'x' must be one of "oral", "bolus", or a single double:
/// got logical`, #1594). The listed `aliases` follow the choices (`one of
/// "fast", "slow" (or "quick" for "fast")`).
pub fn one_of(choices: &[&str], aliases: &[MatchArgAlias]) -> String {
    choice_expectation(choices, aliases, false, "")
}

/// `one of "fast", "slow"<suffix>`, or `one or more of "fast", "slow"<suffix>`
/// for a `several_ok` parameter (`several`), quoted as [`one_of`] quotes, the
/// listed `aliases` between the choices and the suffix (`one of "fast",
/// "slow" (or "quick" for "fast"), or a number`).
/// The generated argument error of a `match_arg` / `choices` parameter on
/// `Either<T, R>` passes the other accepted values as `suffix`
/// (`, or a data frame`), in the words of its `@param` line; an `Either`
/// whose arms both refused a value joins them with it too.
#[doc(hidden)]
pub fn choice_expectation(
    choices: &[&str],
    aliases: &[MatchArgAlias],
    several: bool,
    suffix: &str,
) -> String {
    let quoted: Vec<String> = choices.iter().map(|c| format!("{c:?}")).collect();
    let lead = if several { "one or more of" } else { "one of" };
    let listed = listed_aliases_clause(choices, aliases, |s| format!("{s:?}"));
    format!("{lead} {}{listed}{suffix}", quoted.join(", "))
}

/// `"x"`: a string quoted as R's `dQuote(x, FALSE)` quotes it, without
/// escapes, as the `match_arg` check's message quotes the choices.
pub(crate) fn r_quote(s: &str) -> String {
    format!("\"{s}\"")
}

/// The text that names the listed aliases after the choices of a message: a
/// space, then `(or "oral" for "extravascular", "grey" for "gray")`; `""`
/// when no alias is listed (#2148). The aliases follow the order of their
/// choices in `choices` (`MatchArg::CHOICES`, the order of the variants),
/// then their order in `aliases`. `quote` quotes each alias and choice, as
/// the message quotes the choices before it.
///
/// Every error that lists the choices appends it: [`MatchArgError`]'s
/// messages, [`choice_expectation`], and the wrappers preamble's checks, to
/// which the wrappers writer passes it as their `listed` argument
/// ([`crate::registry::match_arg_aliases_arg`]), so R and Rust word it alike.
pub(crate) fn listed_aliases_clause(
    choices: &[&str],
    aliases: &[MatchArgAlias],
    quote: impl Fn(&str) -> String,
) -> String {
    let mut listed: Vec<&MatchArgAlias> = aliases.iter().filter(|a| a.listed).collect();
    if listed.is_empty() {
        return String::new();
    }
    // Stable: aliases of one choice keep their order. A target that is no
    // choice (a hand-written impl the writer refuses) goes last.
    listed.sort_by_key(|a| {
        choices
            .iter()
            .position(|choice| *choice == a.choice)
            .unwrap_or(usize::MAX)
    });
    let pairs: Vec<String> = listed
        .iter()
        .map(|a| {
            format!(
                "{} {} {}",
                quote(a.alias),
                match_arg_wording!(alias_for),
                quote(a.choice)
            )
        })
        .collect();
    format!(" ({} {})", match_arg_wording!(or), pairs.join(", "))
}

/// The text is complete on its own, for a conversion outside an argument:
/// `expected one of "fast", "slow", got "zzz"`, `expected a string or factor,
/// got numeric`.
impl std::fmt::Display for MatchArgError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let expected = self.expectation();
        match self {
            MatchArgError::InvalidType { actual, .. } => write!(
                f,
                "expected {expected} (a string or factor), got {}",
                crate::typed_list::sexptype_name(*actual)
            ),
            MatchArgError::InvalidLength { actual, .. } => {
                write!(f, "expected {expected}, got length {actual}")
            }
            MatchArgError::Empty { .. } => write!(f, "expected {expected}, got length 0"),
            MatchArgError::IsNa { .. } => write!(f, "expected {expected}, got NA"),
            MatchArgError::InvalidElement { .. } | MatchArgError::NoMatch { .. } => {
                write!(f, "expected {expected}, {}", self.r_reason(true))
            }
        }
    }
}

impl std::error::Error for MatchArgError {}

/// Kept whole, so a `TryFromSexp` whose error is `SexpError` (the one
/// `#[derive(MatchArg)]` emits) still reports the choices.
impl From<MatchArgError> for crate::from_r::SexpError {
    fn from(e: MatchArgError) -> Self {
        crate::from_r::SexpError::MatchArg(e)
    }
}

/// Escape a Rust `&str` for embedding inside an R double-quoted string literal.
///
/// Handles `\`, `"`, newline, carriage return, and tab — the characters R
/// recognises as escape sequences inside `"..."`. Used when formatting
/// `MatchArg::CHOICES` into the default of a generated R wrapper formal, so
/// that a choice like `say "hi"` or `c:\path` cannot produce syntactically
/// invalid R code.
pub fn escape_r_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str(r"\\"),
            '"' => out.push_str(r#"\""#),
            '\n' => out.push_str(r"\n"),
            '\r' => out.push_str(r"\r"),
            '\t' => out.push_str(r"\t"),
            c => out.push(c),
        }
    }
    out
}

/// What is wrong with the aliases of a type whose choices are `choices`, one
/// sentence per bad alias, in order (empty when they are fine): an alias that
/// is empty or `"NA"`, a choice, given twice, or a prefix of a choice other
/// than its own (typing it would select something else than without the
/// alias), and a target that is not a choice. `#[derive(MatchArg)]` refuses
/// the same at compile time, with the same words; the wrappers writer checks
/// a hand-written impl with this ([`crate::registry::match_arg_aliases_arg`]).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn alias_problems(choices: &[&str], aliases: &[MatchArgAlias]) -> Vec<String> {
    let mut problems = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for &MatchArgAlias {
        alias,
        choice: target,
        ..
    } in aliases
    {
        if alias.is_empty() {
            problems
                .push("an alias can't be empty: the empty string matches no choice".to_string());
        } else if alias == "NA" {
            problems.push("alias \"NA\" would read as a missing value".to_string());
        } else if choices.contains(&alias) {
            problems.push(format!("alias {alias:?} is already a choice"));
        } else if !seen.insert(alias) {
            problems.push(format!("alias {alias:?} is given more than once"));
        } else if !choices.contains(&target) {
            problems.push(format!(
                "alias {alias:?} names {target:?}, which is not a choice"
            ));
        } else if let Some(other) = choices
            .iter()
            .find(|choice| **choice != target && choice.starts_with(alias))
        {
            problems.push(format!(
                "alias {alias:?} for {target:?} is a prefix of the choice {other:?}, \
                 so it would change what typing {alias:?} selects"
            ));
        }
    }
    problems
}

/// Build an R character vector (STRSXP) from the choices of a `MatchArg` type.
///
/// This is called by generated choices-helper C wrappers to provide the
/// choice list to `base::match.arg()` in the R wrapper.
pub fn choices_sexp<T: MatchArg>() -> SEXP {
    let choices = <T as MatchArg>::CHOICES;
    unsafe {
        let scope = ProtectScope::new();
        // Preserve the R_BlankString short-circuit: skips hash-lookup on the
        // interned empty CHARSXP for any empty choice strings.
        let vec = scope.alloc_strsxp(choices.len()).into_raw();
        for (i, s) in choices.iter().enumerate() {
            let charsxp = if s.is_empty() {
                SEXP::blank_string()
            } else {
                SEXP::charsxp(s)
            };
            vec.set_string_elt(i as R_xlen_t, charsxp);
        }
        vec
    }
}

/// The choices of a `match_arg` parameter's R formal: `choices` with the
/// default moved to the front and the others after it in their order
/// (`"Safe"` in `"Fast", "Safe", "Debug"` gives `"Safe", "Fast", "Debug"`),
/// or `None` when `is_default` holds for no choice.
///
/// `.miniextendr_match_arg()` takes the first element of the formal for
/// `NULL` and for the formal itself, so this order is what makes a
/// `default = "..."` the default, and the order its message lists. The
/// wrappers writer builds such a formal with it
/// ([`crate::registry::match_arg_formal`]) and
/// [`match_arg_param_with_default`] matches against it, so the two cannot
/// disagree (#1767).
pub(crate) fn default_first<'a>(
    choices: &[&'a str],
    is_default: impl Fn(&str) -> bool,
) -> Option<Vec<&'a str>> {
    let at = choices.iter().position(|choice| is_default(choice))?;
    let mut formal = Vec::with_capacity(choices.len());
    formal.push(choices[at]);
    formal.extend(
        choices
            .iter()
            .enumerate()
            .filter(|&(i, _)| i != at)
            .map(|(_, choice)| *choice),
    );
    Some(formal)
}

/// The first choice of the formal: what `NULL` and the formal itself select.
fn first_choice<T: MatchArg>(formal: &[&str]) -> Result<T, MatchArgError> {
    formal
        .first()
        .and_then(|choice| T::from_choice(choice))
        .ok_or_else(|| MatchArgError::no_match::<T>(""))
}

/// `NA` as a choice: `pmatch()`, and so the wrapper's check, matches it as
/// the string `"NA"`, so a choice that is `"NA"` or the only one starting
/// with it is selected. Anything else is [`MatchArgError::IsNa`]. No alias
/// maps it: the wrapper looks aliases up with `match()`, which never matches
/// `NA` to `"NA"`.
fn match_na<T: MatchArg>() -> Result<T, MatchArgError> {
    match_string::<T>("NA", &[]).map_err(|_| MatchArgError::is_na::<T>())
}

/// The error of a choice value that is not a character vector (nor a
/// factor or `NULL`): [`MatchArgError::IsNa`] when it is an atomic vector
/// holding an `NA` (`anyNA()`'s reading), else
/// [`MatchArgError::InvalidType`]. The R helpers decide the same way.
fn not_character<T: MatchArg>(sexp: SEXP) -> MatchArgError {
    let atomic = matches!(
        sexp.type_of(),
        SEXPTYPE::LGLSXP | SEXPTYPE::INTSXP | SEXPTYPE::REALSXP | SEXPTYPE::CPLXSXP
    );
    if atomic && crate::from_r::any_na(sexp) {
        MatchArgError::is_na::<T>()
    } else {
        MatchArgError::invalid_type::<T>(sexp.type_of())
    }
}

/// The text of one string of a choice value.
type Label = std::borrow::Cow<'static, str>;

/// The text of the non-`NA` CHARSXP `charsxp` of a choice value. A Latin-1
/// string is translated. One marked as bytes is compared by its bytes, as
/// `pmatch()` and so the wrapper's check compare it: read lossily, it matches
/// a choice only when its bytes are that choice's UTF-8, and a `NoMatch`
/// shows it with `U+FFFD` for the bytes that are not UTF-8.
fn choice_label(charsxp: SEXP) -> Label {
    // SAFETY: a non-NA CHARSXP of the choice value, which the caller roots.
    unsafe { charsxp_to_cow_lossy(charsxp) }
}

/// The error of a choice value of `len` strings `label(i)` (`None` for `NA`)
/// that is not one string: [`MatchArgError::IsNa`] when it holds an `NA` that
/// matches no choice (see [`match_na`]), else
/// [`MatchArgError::InvalidLength`]. The R helper decides the same way.
fn not_scalar<T: MatchArg>(len: usize, label: impl Fn(isize) -> Option<Label>) -> MatchArgError {
    let has_na = (0isize..).take(len).any(|i| label(i).is_none());
    if has_na && match_na::<T>().is_err() {
        MatchArgError::is_na::<T>()
    } else {
        MatchArgError::invalid_length::<T>(len)
    }
}

/// Whether the `len` strings `label(i)` (`None` for `NA`) are `formal`, in
/// order: the formal default of a choice parameter, which an omitted argument
/// evaluates to.
fn is_formal(formal: &[&str], len: usize, label: impl Fn(isize) -> Option<Label>) -> bool {
    len == formal.len()
        && formal
            .iter()
            .zip(0..)
            .all(|(choice, i)| label(i).as_deref() == Some(*choice))
}

/// The label of element `i` of a factor (`None` for a missing code or one
/// outside the levels).
fn factor_label(codes: SEXP, levels: SEXP, i: isize) -> Option<Label> {
    let code = codes.integer_elt(i);
    // R factor codes are 1-based; NA_integer_ is i32::MIN.
    let level = isize::try_from(code).ok()?.checked_sub(1)?;
    if level < 0 || level >= isize::try_from(levels.len()).ok()? {
        return None;
    }
    let charsxp = levels.string_elt(level);
    if charsxp.is_na_string() {
        return None;
    }
    Some(choice_label(charsxp))
}

/// A factor as a choice: read as its labels, like `as.character()`.
fn factor_to_choice<T: MatchArg>(sexp: SEXP, formal: &[&str]) -> Result<T, MatchArgError> {
    let levels = sexp.get_levels();
    let len = sexp.len();
    if is_formal(formal, len, |i| factor_label(sexp, levels, i)) {
        return first_choice::<T>(formal);
    }
    if len != 1 {
        return Err(not_scalar::<T>(len, |i| factor_label(sexp, levels, i)));
    }
    match factor_label(sexp, levels, 0) {
        Some(label) => match_choice::<T>(&label),
        None => match_na::<T>(),
    }
}

/// Match one choice argument with the semantics of the generated wrapper's
/// `match_arg` check (`.miniextendr_match_arg`), which are those of
/// `base::match.arg(arg, choices)`:
///
/// - `NULL` is the first choice;
/// - a factor is read as its labels;
/// - any other value that is not a character vector is
///   [`MatchArgError::IsNa`] when it holds an `NA` (a logical `NA`,
///   `NA_real_`), else [`MatchArgError::InvalidType`];
/// - the full choices vector, `T::CHOICES` in order and without attributes
///   (what an omitted argument evaluates to when the choices are its formal
///   default), is the first choice;
/// - otherwise the value must have length 1 ([`MatchArgError::InvalidLength`],
///   or [`MatchArgError::IsNa`] when it holds an `NA` that matches no choice)
///   and match a choice exactly, an alias exactly ([`MatchArg::ALIASES`]),
///   or a choice as a unique prefix ([`MatchArgError::NoMatch`]). The empty
///   string matches nothing, and `NA` is matched as the string `"NA"`, as
///   `pmatch()` does ([`MatchArgError::IsNa`] when that matches nothing).
///
/// Used by the generated `TryFromSexp for T` implementation, and by the
/// generated C wrapper of a `#[miniextendr(match_arg)]` parameter, which only
/// sees the single choice the R wrapper already matched. A body matching a raw
/// `SEXP` argument wants [`match_arg_param`], which words its errors as the
/// wrapper does.
pub fn match_arg_from_sexp<T: MatchArg>(sexp: SEXP) -> Result<T, MatchArgError> {
    match_formal::<T>(sexp, <T as MatchArg>::CHOICES)
}

/// [`match_arg_from_sexp`] for a parameter whose R formal is `formal`, a
/// permutation of `T::CHOICES`: its first element is what `NULL` and the
/// formal itself select. Matching a string does not depend on the order.
fn match_formal<T: MatchArg>(sexp: SEXP, formal: &[&str]) -> Result<T, MatchArgError> {
    let sexptype = sexp.type_of();
    if sexptype == SEXPTYPE::NILSXP {
        return first_choice::<T>(formal);
    }
    if sexp.is_factor() {
        return factor_to_choice::<T>(sexp, formal);
    }
    if sexptype != SEXPTYPE::STRSXP {
        return Err(not_character::<T>(sexp));
    }
    let len = sexp.len();
    // `identical(arg, choices)` compares attributes too: a named vector of
    // the choices is not the formal default.
    let label = |i: isize| {
        let charsxp = sexp.string_elt(i);
        (!charsxp.is_na_string()).then(|| choice_label(charsxp))
    };
    if is_formal(formal, len, label) && !sexp.has_attributes() {
        return first_choice::<T>(formal);
    }
    if len != 1 {
        return Err(not_scalar::<T>(len, label));
    }
    match label(0) {
        Some(input) => match_choice::<T>(&input),
        None => match_na::<T>(),
    }
}

/// Match a choice argument a body received as a raw `SEXP` exactly as the
/// generated wrapper matches a `#[miniextendr(match_arg)]` parameter, and
/// with the same error.
///
/// The result is [`match_arg_from_sexp`]'s (`NULL` and the full choices
/// vector select the first choice, a factor is read as its labels, one string
/// matches a choice exactly, an alias exactly, or a choice as a unique
/// prefix). The error is the argument error
/// the wrapper raises for parameter `param` (its R name), word for word:
///
/// - `'mode' must be NULL or a character vector`
/// - `'mode' must be of length 1`
/// - `'mode' must not be NA`
/// - `'mode' should be one of "fast", "safe"`
///
/// [`ArgError::raise`] raises it as that condition (`kind = "conversion"`,
/// the crate's `conversion_error_class`, `e$param`; see
/// [`crate::arg_error!`]):
///
/// ```ignore
/// use miniextendr_api::{SEXP, match_arg_param, miniextendr};
///
/// #[miniextendr]
/// pub fn run(data: SEXP, mode: SEXP) -> String {
///     if is_data_frame(data) {
///         // Checked on this path only.
///         let mode: Mode = match_arg_param(mode, "mode").unwrap_or_else(|e| e.raise());
///         return format!("{mode:?}");
///     }
///     String::new()
/// }
/// ```
///
/// The choices are `T::CHOICES` in declaration order, the formal of a
/// `#[miniextendr(match_arg)]` parameter. A value forwarded from a parameter
/// with `default = "..."` wants [`match_arg_param_with_default`].
pub fn match_arg_param<T: MatchArg>(sexp: SEXP, param: &str) -> Result<T, ArgError> {
    match_arg_from_sexp::<T>(sexp).map_err(|e| e.arg_error(param))
}

/// [`match_arg_param`] for a choice argument whose R formal lists `default`
/// first: the formal of a `#[miniextendr(match_arg, default = "...")]`
/// parameter, which moves its default to the front and keeps the other
/// choices in their order (#1767).
///
/// The formal's order decides three things, and here they follow the formal
/// rather than `T::CHOICES`: the choice `NULL` selects, the vector that counts
/// as the formal itself (what an omitted argument evaluates to), and the
/// order of the choices in the message. For
/// `#[miniextendr(match_arg, default = "\"Safe\"")] mode: Mode` with
/// `Mode::CHOICES` `"Fast", "Safe", "Debug"`, the formal is
/// `c("Safe", "Fast", "Debug")`:
///
/// | Input | `match_arg_param` | `match_arg_param_with_default(.., Mode::Safe)` |
/// |---|---|---|
/// | `NULL` | `Fast` | `Safe` |
/// | `c("Safe", "Fast", "Debug")` | `'mode' must be of length 1` | `Safe` |
/// | `c("Fast", "Safe", "Debug")` | `Fast` | `'mode' must be of length 1` |
/// | `"zzz"` | `'mode' should be one of "Fast", "Safe", "Debug"` | `'mode' should be one of "Safe", "Fast", "Debug"` |
///
/// Matching a string is the same either way. The wrappers writer orders the
/// formal with the same code, so the two agree on every input.
///
/// `default` is a `T`, not its string or its position: it is always one of
/// the choices, a misspelled default does not compile, and a renamed or
/// reordered choice moves with it.
///
/// ```ignore
/// #[miniextendr]
/// pub fn run(mode: SEXP) -> String {
///     let mode: Mode = match_arg_param_with_default(mode, "mode", Mode::Safe)
///         .unwrap_or_else(|e| e.raise());
///     format!("{mode:?}")
/// }
/// ```
pub fn match_arg_param_with_default<T: MatchArg>(
    sexp: SEXP,
    param: &str,
    default: T,
) -> Result<T, ArgError> {
    let default = default.to_choice();
    let formal = default_first(<T as MatchArg>::CHOICES, |choice| choice == default)
        .expect("MatchArg::to_choice returns one of MatchArg::CHOICES");
    match_formal::<T>(sexp, &formal)
        .map_err(|e| ArgError::new(param, e.arg_message(param, &formal)))
}

/// Optional form of [`match_arg_from_sexp`] for `Option<T>` parameters (#1473).
///
/// `NULL` is `None` (the R formal of an `Option<T>` choice parameter defaults
/// to `NULL`, meaning no choice was made), and so is a plain `NA`, R's
/// untyped missing value (#2305), which the R wrapper's check lets through
/// unmatched; anything else goes through the same exact-or-partial matching
/// as the plain type and becomes `Some`. A typed `NA` (`NA_character_`) is
/// matched, and refused as `NA`.
///
/// Used by the generated C wrapper for `#[miniextendr(match_arg)] x: Option<T>`
/// parameters instead of `TryFromSexp`, because `Option<T>` cannot carry a
/// `TryFromSexp` impl for a downstream enum (orphan rule) and a `T: MatchArg`
/// blanket would collide with the newtype blanket in [`crate::newtype`].
pub fn match_arg_option_from_sexp<T: MatchArg>(sexp: SEXP) -> Result<Option<T>, MatchArgError> {
    if crate::from_r::is_null_or_plain_na(sexp) {
        return Ok(None);
    }
    match_arg_from_sexp(sexp).map(Some)
}

/// The `Option<_>` layer of a choice parameter: `NULL` is `None`, anything
/// else is decoded by `inner` and becomes `Some`.
///
/// Unlike [`match_arg_option_from_sexp`], it reads a plain `NA` as a value:
/// it is the layer over a `several_ok` list and over an `Either`, where a
/// plain `NA` is a logical vector, not "no value" (#2305).
///
/// Generated C wrappers compose this with the other layer helpers
/// ([`match_arg_missing_or`]) around the decoder of the choice itself;
/// [`match_arg_option_from_sexp`] is the scalar case.
pub fn match_arg_null_or<U, E>(
    sexp: SEXP,
    inner: impl FnOnce(SEXP) -> Result<U, E>,
) -> Result<Option<U>, E> {
    if sexp.type_of() == SEXPTYPE::NILSXP {
        Ok(None)
    } else {
        inner(sexp).map(Some)
    }
}

/// The `Missing<_>` layer of a choice parameter (#1551): the missing-argument
/// sentinel is [`Missing::Absent`](crate::Missing::Absent), anything else
/// (`NULL` included) is decoded by `inner` and becomes `Missing::Present`.
///
/// The generated R wrapper keeps the choice vector as the formal default,
/// skips the `match.arg()` check for an omitted argument and forwards R's
/// missing-argument sentinel (`if (missing(x)) quote(expr=) else x`), so
/// `#[miniextendr(match_arg)] mode: Missing<Option<Mode>>` reaches Rust as
/// `Absent` when omitted, `Present(None)` for `NULL`, and
/// `Present(Some(mode))` for a matched choice. A single-choice parameter
/// treats its formal passed whole the same way (#2152): before the check the
/// wrapper binds `.mx_absent_x <- missing(x) || identical(x, c(...))`, skips
/// the check for it and forwards the sentinel
/// (`if (.mx_absent_x) quote(expr=) else x`), so that value is `Absent` too,
/// while a value the check matches is `Present` even when the choice vector
/// has one element (#2182); a `several_ok` list reads that vector as every
/// choice. The C wrapper decodes it with
/// `match_arg_missing_or(sexp, match_arg_option_from_sexp::<Mode>)`.
pub fn match_arg_missing_or<U, E>(
    sexp: SEXP,
    inner: impl FnOnce(SEXP) -> Result<U, E>,
) -> Result<crate::Missing<U>, E> {
    crate::missing::__mx_missing_or(sexp, inner)
}

/// The `Either<_, R>` layer of a choice parameter: a choice or a value of
/// another kind. Character and factor input (the forms `match.arg()` reads)
/// is decoded by `left` and becomes `Left`; anything else, `NULL` included, is
/// converted to `R` and becomes `Right`.
///
/// The generated R wrapper applies the same split: its prelude matches the
/// argument against the choices only when it is character or factor, so a
/// misspelled choice fails there and never reaches `R`, and a data frame is
/// never tried as a choice. For `#[miniextendr(match_arg)] route:
/// Either<Route, DataFrame>` the C wrapper decodes with
/// `match_arg_either_or::<_, DataFrame, _>(sexp, match_arg_from_sexp::<Route>)`;
/// for a `several_ok` list, `Either<Vec<Route>, DataFrame>` (#1612), `left` is
/// [`match_arg_vec_from_sexp::<Route>`](match_arg_vec_from_sexp); a
/// `choices(...)` parameter on `Either<String, R>` (or `Either<Vec<String>, R>`
/// with `several_ok`) passes the string type's `TryFromSexp` as `left`.
///
/// A value that `R` refuses is reported against the whole parameter:
/// `'route' must be one of "oral", "bolus", "infusion", or a data frame: got
/// integer`.
///
/// So `R` must read something other than character or factor input: an `R`
/// whose [`TryFromSexp::CHARACTER_ONLY`] is `true` could receive at most
/// `NULL`, and `#[miniextendr]` rejects the parameter at compile time.
///
/// This differs from `TryFromSexp for Either<L, R>`, which tries `L` first on
/// every input and would decode `NULL` as the first choice.
///
/// # Safety
/// Keep the right arm's storage rooted and enforce the lifetime and
/// preflight requirements of [`TryFromSexp::__mx_read`].
#[cfg(feature = "either")]
pub unsafe fn match_arg_either_or<L, R, E>(
    sexp: SEXP,
    left: impl FnOnce(SEXP) -> Result<L, E>,
) -> Result<either::Either<L, R>, SexpError>
where
    E: Into<SexpError>,
    R: TryFromSexp,
    R::Error: Into<SexpError>,
{
    if sexp.type_of() == SEXPTYPE::STRSXP || sexp.is_factor() {
        left(sexp).map(either::Either::Left).map_err(Into::into)
    } else {
        unsafe { R::__mx_read(sexp) }
            .map(either::Either::Right)
            .map_err(Into::into)
    }
}

/// Select the argument witness after the `Either` choice guard. A rejected
/// arm, including one with a rejected nested leaf, already fails its const
/// assertion. Use the same fallback as a missing conversion to avoid a second
/// error from binding an impossible borrow (such as `&'static str`).
#[doc(hidden)]
pub struct ChoiceArgument<const REJECTED: bool>;

impl ChoiceArgument<false> {
    /// Bind an accepted arm exactly like any other converted argument.
    pub fn of<T>(value: &T) -> crate::trait_abi::signature::Argument<T> {
        crate::trait_abi::signature::Argument::of(value)
    }
}

impl ChoiceArgument<true> {
    /// Select `BindCall`'s fallback for `&Argument<T>`.
    pub fn of<'a, T>(_: &T) -> &'a crate::trait_abi::signature::Argument<T> {
        &crate::trait_abi::signature::Argument::NEW
    }
}

/// Reads [`TryFromSexp::CHARACTER_ONLY`] of the `R` arm of an `Either<T, R>`
/// choice parameter without requiring `R: TryFromSexp`.
///
/// `#[miniextendr]` emits, for each such arm (inside the generated C
/// wrapper),
///
/// ```ignore
/// {
///     use ::miniextendr_api::match_arg::EitherArmProbeFallback as _;
///     const _: () = ::core::assert!(
///         !::miniextendr_api::match_arg::EitherArmProbe::<R>::CHARACTER_ONLY,
///         "...",
///     );
/// }
/// ```
///
/// The path resolves to the inherent const below when `R: TryFromSexp`
/// holds. When it does not, path resolution rejects the inherent candidate
/// (its impl bound fails) and falls back to the const of
/// [`EitherArmProbeFallback`], which is `false`. So the check adds no error
/// of its own for an `R` without a conversion: the decode's single "`R:
/// TryFromSexp` is not satisfied" is the whole diagnostic. Naming
/// `<R as TryFromSexp>::CHARACTER_ONLY` directly would report that missing
/// impl a second time.
#[doc(hidden)]
pub struct EitherArmProbe<R>(core::marker::PhantomData<fn() -> R>);

impl<R: TryFromSexp> EitherArmProbe<R> {
    /// `R`'s [`TryFromSexp::CHARACTER_ONLY`].
    pub const CHARACTER_ONLY: bool = R::CHARACTER_ONLY;

    /// The native borrow of the choice parameter: none for character or
    /// factor input, which is the owned choice, else what `R` borrows
    /// ([`NativeBorrow::choice_or`]). The generated alias check reads it
    /// (#1504).
    pub const CHOICE_NATIVE_BORROW: Option<NativeBorrow> =
        NativeBorrow::choice_or(&R::NATIVE_BORROW);

    /// Only a non-character, non-factor input can require child retention.
    ///
    /// # Safety
    /// Keep the input rooted for the call and check the selected borrows
    /// before materializing the prepared value, as for [`TryFromSexp::__mx_prepare`].
    #[cfg(feature = "either")]
    pub unsafe fn prepare<'a>(input: crate::Root<'a>) -> crate::from_r::prepared::Prepared<'a, R>
    where
        R: 'a,
    {
        unsafe { R::__mx_prepare(input) }
    }

    /// Use the right arm's retained inputs or the regular choice decoder.
    ///
    /// # Safety
    ///
    /// The caller must meet [`crate::from_r::prepared::convert`]'s rooting
    /// and alias requirements and prepare only the non-choice arm.
    #[cfg(feature = "either")]
    pub unsafe fn convert<L>(
        prepared: crate::from_r::prepared::Prepared<'_, R>,
        input: SEXP,
        decode: impl FnOnce() -> Result<either::Either<L, R>, SexpError>,
    ) -> Result<either::Either<L, R>, SexpError>
    where
        R::Error: Into<SexpError>,
    {
        if matches!(prepared, crate::from_r::prepared::Prepared::Unprepared) {
            decode()
        } else {
            unsafe { crate::from_r::prepared::convert(prepared, input) }
                .map(either::Either::Right)
                .map_err(Into::into)
        }
    }
}

/// The fallback of [`EitherArmProbe`] for an `R` without `TryFromSexp`: the
/// check passes, and the decode reports the missing impl.
#[doc(hidden)]
pub trait EitherArmProbeFallback {
    /// Always `false`.
    const CHARACTER_ONLY: bool = false;

    /// Always `None`: no conversion, nothing to check.
    const CHOICE_NATIVE_BORROW: Option<NativeBorrow> = None;

    /// No conversion to prepare. Leave the unmet bound to the decoder.
    #[cfg(feature = "either")]
    fn prepare(_: crate::Root<'_>) -> crate::from_r::prepared::Prepared<'_, (), ()> {
        crate::from_r::prepared::Prepared::Unprepared
    }

    /// No prepared inputs. The decoder reports its own missing conversion.
    #[cfg(feature = "either")]
    fn convert<T>(
        _: crate::from_r::prepared::Prepared<'_, (), ()>,
        _: SEXP,
        decode: impl FnOnce() -> T,
    ) -> T {
        decode()
    }
}

impl<R> EitherArmProbeFallback for EitherArmProbe<R> {}

/// Match a string against the choices of a `MatchArg` type: a choice typed
/// exactly, then an alias typed exactly ([`MatchArg::ALIASES`]), then a
/// unique prefix of a choice.
fn match_choice<T: MatchArg>(input: &str) -> Result<T, MatchArgError> {
    match_string::<T>(input, <T as MatchArg>::ALIASES)
}

/// [`match_choice`] with the aliases `aliases`.
fn match_string<T: MatchArg>(input: &str, aliases: &[MatchArgAlias]) -> Result<T, MatchArgError> {
    let no_match = || MatchArgError::no_match::<T>(input);
    // `pmatch()` matches the empty string to nothing, not even to an empty
    // choice; without this every choice would be a partial match.
    if input.is_empty() {
        return Err(no_match());
    }

    // Exact match
    if let Some(val) = T::from_choice(input) {
        return Ok(val);
    }

    // An alias, typed in full only: a prefix of an alias is not one, so an
    // alias never makes a prefix of the choices ambiguous.
    if let Some(alias) = aliases.iter().find(|alias| alias.alias == input) {
        return T::from_choice(alias.choice).ok_or_else(no_match);
    }

    // Unique partial match (like R's match.arg)
    let mut matches = <T as MatchArg>::CHOICES
        .iter()
        .filter(|choice| choice.starts_with(input));
    match (matches.next(), matches.next()) {
        (Some(choice), None) => T::from_choice(choice).ok_or_else(no_match),
        _ => Err(no_match()),
    }
}

/// Convert a `Vec<T: MatchArg>` to an R character vector (STRSXP).
///
/// Each element is written as its canonical choice string via [`MatchArg::to_choice`].
/// Empty choice strings are stored as `R_BlankString` (parity with [`choices_sexp`]).
///
/// The default of the hidden `MatchArg::__mx_vec_into_sexp`, which the
/// [`MatchArg`]→[`IntoRVecElement`](crate::newtype::IntoRVecElement) bridge
/// below calls for `IntoR for Vec<MyEnum>`. `#[derive(RFactor)]` and
/// [`#[as_factor]`](crate::as_factor) override it with a factor.
pub fn match_arg_vec_into_sexp<T: MatchArg>(values: Vec<T>) -> SEXP {
    match_arg_elements_into_sexp(&values)
}

/// The choice writer shared by owned vectors and borrowed slices.
#[doc(hidden)]
pub fn match_arg_elements_into_sexp<T: MatchArg>(values: &[T]) -> SEXP {
    unsafe {
        let scope = ProtectScope::new();
        // Preserve the R_BlankString short-circuit: skips hash-lookup on the
        // interned empty CHARSXP for any empty choice strings.
        let len = values.len();
        let vec = scope.alloc_strsxp(len).into_raw();
        for (i, v) in (0isize..).zip(values) {
            let s = v.to_choice();
            let charsxp = if s.is_empty() {
                SEXP::blank_string()
            } else {
                SEXP::charsxp(s)
            };
            vec.set_string_elt(i, charsxp);
        }
        vec
    }
}

/// Bridge: every [`MatchArg`] type is an [`IntoRVecElement`](crate::newtype::IntoRVecElement),
/// so `Vec<MyEnum>` converts through the type's hidden `__mx_vec_into_sexp`:
/// an R character vector (STRSXP, [`match_arg_vec_into_sexp`]) for a
/// `match.arg` enum, a factor with `#[derive(RFactor)]` or `#[as_factor]`.
///
/// `IntoR for Vec<T>` has a single blanket slot (see [`crate::newtype`]). Routing
/// `MatchArg` through `IntoRVecElement` lets `#[derive(IntoR)]` newtypes share
/// that slot — a newtype implements `IntoRVecElement` concretely in its own crate,
/// which coexists with this bridge because a local newtype is provably not
/// `MatchArg` (deriving both `MatchArg` and `IntoR` on one type is an E0119
/// coherence error, by design). Stable Rust has no negative trait bounds, so a
/// *second* `impl<T: …> IntoR for Vec<T>` blanket would conflict directly; this
/// indirection is what avoids that.
impl<T: MatchArg> crate::newtype::IntoRVecElement for T {
    const OUTLIVES_CALL: bool = true;

    fn elements_into_sexp(values: Vec<Self>) -> SEXP {
        T::__mx_vec_into_sexp(values)
    }
}

/// Read one label at a time so an ALTREP label is consumed before the next read.
fn choice_labels<T: MatchArg>(
    sexp: SEXP,
) -> Result<impl Fn(isize) -> Option<Label>, MatchArgError> {
    let levels = if sexp.is_factor() {
        Some(sexp.get_levels())
    } else if sexp.type_of() == SEXPTYPE::STRSXP {
        None
    } else {
        return Err(not_character::<T>(sexp));
    };
    Ok(move |i| match levels {
        Some(levels) => factor_label(sexp, levels, i),
        None => {
            let charsxp = sexp.string_elt(i);
            (!charsxp.is_na_string()).then(|| choice_label(charsxp))
        }
    })
}

// Type selection happens once, not once per label. A factor derive
// requires its own ordered levels; a choice enum accepts factor labels.
unsafe impl<T: MatchArg> crate::RVectorElement for Option<T> {
    fn collect_vector(
        items: impl Iterator<Item = Result<Self, SexpError>>,
    ) -> Result<crate::RVector<Self>, SexpError> {
        crate::RVector::choices(items)
    }
    fn check(x: SEXP) -> Result<(), SexpError> {
        if T::__MX_FACTOR.is_some() {
            return unsafe {
                crate::unwind_protect::call_r_callback(|| {
                    crate::factor::validate_factor_levels(x, T::CHOICES)
                })?
            };
        }
        if x.type_of() == SEXPTYPE::STRSXP
            || (unsafe { crate::from_r::checked_is_factor(x)? }
                && x.get_levels().type_of() == SEXPTYPE::STRSXP)
        {
            return Ok(());
        }
        Err(SexpError::InvalidValue(
            "expected a character vector or a factor".into(),
        ))
    }
    unsafe fn read(x: SEXP, i: isize, batch: bool) -> Result<Self, SexpError> {
        if let Some((_, decode)) = T::__MX_FACTOR {
            return crate::factor::decode_code(x.integer_elt(i), decode);
        }
        let ch = if x.type_of() == SEXPTYPE::STRSXP {
            unsafe { crate::rvector::child(x, i, batch)? }
        } else {
            let code = x.integer_elt(i);
            if code == i32::MIN {
                return Ok(None);
            }
            let levels = x.get_levels();
            if code < 1 || i64::from(code) > i64::try_from(levels.len()).unwrap() {
                return Err(SexpError::InvalidValue(format!(
                    "code {code} is not a level of the factor"
                )));
            }
            unsafe { crate::rvector::child(levels, isize::try_from(code - 1).unwrap(), batch)? }
        };
        if ch.is_na_string() {
            return Ok(None);
        }
        let _child = unsafe { crate::OwnedProtect::new(ch) };
        match_choice::<T>(&choice_label(ch))
            .map(Some)
            .map_err(Into::into)
    }
    unsafe fn copy(
        v: &crate::RVector<Self>,
        range: std::ops::Range<usize>,
        stride: usize,
    ) -> Result<Vec<Self>, SexpError> {
        let Some((_, decode)) = T::__MX_FACTOR else {
            // A plain MatchArg matches labels, not physical codes.
            return v.copy_elements(range.step_by(stride));
        };
        crate::rvector::decode_blocks(v.as_sexp(), range, stride, |code| {
            crate::factor::decode_code(code, decode)
        })
    }
}

unsafe impl<T: MatchArg> crate::RVectorElement for T {
    fn collect_vector(
        items: impl Iterator<Item = Result<Self, SexpError>>,
    ) -> Result<crate::RVector<Self>, SexpError> {
        crate::RVector::choices(items.map(|v| v.map(Some)))
    }
    fn check(x: SEXP) -> Result<(), SexpError> {
        Option::<T>::check(x)
    }
    unsafe fn read(x: SEXP, i: isize, batch: bool) -> Result<Self, SexpError> {
        match unsafe { Option::<T>::read(x, i, batch)? } {
            Some(v) => Ok(v),
            None if T::__MX_FACTOR.is_some() => Err(crate::from_r::SexpNaError {
                sexp_type: SEXPTYPE::INTSXP,
            }
            .into()),
            None => match_na::<T>().map_err(Into::into),
        }
    }
    unsafe fn copy(
        v: &crate::RVector<Self>,
        range: std::ops::Range<usize>,
        stride: usize,
    ) -> Result<Vec<Self>, SexpError> {
        let Some((_, decode)) = T::__MX_FACTOR else {
            // A plain MatchArg matches labels, not physical codes.
            return v.copy_elements(range.step_by(stride));
        };
        crate::rvector::decode_blocks(v.as_sexp(), range, stride, |code| {
            crate::factor::required_code(code, decode)
        })
    }
}

/// A fixed array has no omitted-argument default. It accepts a typed empty
/// input for length zero and reports every invalid choice. The `several_ok`
/// path below keeps its separate `match.arg` defaults and error precedence.
#[doc(hidden)]
pub fn match_arg_array_from_sexp<T: MatchArg, const N: usize>(
    sexp: SEXP,
) -> Result<[T; N], SexpError> {
    let label = choice_labels::<T>(sexp)?;
    let len = sexp.len();
    if len != N {
        return Err(crate::from_r::SexpLengthError {
            expected: N,
            actual: len,
        }
        .into());
    }
    let mut values = Vec::with_capacity(N);
    let mut errors = ElementErrors::default();
    for (index, i) in (0isize..).take(N).enumerate() {
        let value = match label(i) {
            None => match_na::<T>(),
            Some(input) => match_choice::<T>(&input),
        };
        match value {
            Ok(value) => values.push(value),
            Err(error) => errors.push(index, error.into()),
        }
    }
    crate::from_r::array_from_values(errors.into_result(values, "element")?)
}

/// Extract multiple strings from an R SEXP (STRSXP) and match each against
/// the choices of a `MatchArg` type.
///
/// Used by the generated C wrapper for `match_arg + several_ok` parameters
/// (`match.arg` with `several.ok = TRUE`).
///
/// NULL input returns all variants. The R prelude's strict `several_ok`
/// helper maps `NULL` the same way and rejects any element that matches no
/// choice before the value reaches this function, so the per-element check
/// here is the second line of defence, not the only one (#1472). Under an
/// `Either<Vec<T>, R>` parameter (#1612), `match_arg_either_or` calls it
/// only for character or factor input, so `NULL` never reaches it there.
///
/// Factors match by label. The first invalid choice names its one-based
/// position, unless an unmatched NA takes precedence as in the R helper.
pub fn match_arg_vec_from_sexp<T: MatchArg>(sexp: SEXP) -> Result<Vec<T>, MatchArgError> {
    // NIL → all choices (match.arg default with several.ok = TRUE).
    if sexp.type_of() == SEXPTYPE::NILSXP {
        return <T as MatchArg>::CHOICES
            .iter()
            .map(|c| T::from_choice(c).ok_or_else(|| MatchArgError::no_match::<T>(c)))
            .collect();
    }

    let label = choice_labels::<T>(sexp)?;
    let len = sexp.xlength();
    if len == 0 {
        return Err(MatchArgError::Empty {
            choices: T::CHOICES,
            aliases: T::ALIASES,
        });
    }
    let mut matched = Vec::with_capacity(usize::try_from(len).expect("R length fits usize"));
    let mut index = Vec::new();
    let mut first = None;
    let mut rejected_na = false;
    for i in 0..len {
        let choice = match label(i) {
            None => match_na::<T>(),
            Some(input) => match_choice::<T>(&input),
        };
        match choice {
            Ok(value) => matched.push(value),
            Err(error) => {
                index.push(usize::try_from(i + 1).expect("positive R index fits usize"));
                match error {
                    MatchArgError::IsNa { .. } => rejected_na = true,
                    MatchArgError::NoMatch { input, .. } => {
                        // Own the first label before another ALTREP read can allocate.
                        first.get_or_insert(input);
                    }
                    other => return Err(other),
                }
            }
        }
    }
    // Preserve the R helper's NA precedence without a second scan.
    if rejected_na {
        Err(MatchArgError::IsNa {
            index,
            choices: T::CHOICES,
            aliases: T::ALIASES,
        })
    } else if let Some(input) = first {
        Err(MatchArgError::InvalidElement {
            index,
            input,
            choices: T::CHOICES,
            aliases: T::ALIASES,
        })
    } else {
        Ok(matched)
    }
}

#[cfg(test)]
mod tests;
