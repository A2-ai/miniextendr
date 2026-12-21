//! `match.arg` choices sourced from an enum this crate does not own (#1436).
//!
//! `#[derive(MatchArg)]` can only be attached to an enum declared in a crate
//! that depends on miniextendr. When the enum belongs to a wrapped library,
//! the bridge wraps it in a newtype, implements `MatchArg` and `TryFromSexp`
//! by hand, and derives `MatchArgIntoR` (#1568). This preserves the
//! `match.arg()` prelude, the choices spliced into the R formal default,
//! `several_ok`, factor input, the `Vec<T>` return path, the auto-injected
//! `@param` choices doc, and aliases (`MatchArg::ALIASES`, one listed in
//! the errors and one not, #2148).
//!
//! `wrapped` below stands in for that foreign crate: plain Rust, no
//! miniextendr types anywhere.

use miniextendr_api::match_arg::{MatchArg, MatchArgAlias};
use miniextendr_api::{MatchArgIntoR, SEXP, SexpError, TryFromSexp, miniextendr};

/// Stand-in for a library crate that knows nothing about R.
pub mod wrapped {
    /// Interpolation method of the wrapped library.
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub enum Interp {
        Linear,
        Cubic,
        Nearest,
    }
}

/// Bridge newtype over [`wrapped::Interp`] carrying the `match.arg` contract.
///
/// Adding a variant to the wrapped enum makes the match in `to_choice`
/// non-exhaustive until the bridge handles that variant.
#[derive(Copy, Clone, Debug, PartialEq, Eq, MatchArgIntoR)]
pub struct InterpChoice(pub wrapped::Interp);

impl MatchArg for InterpChoice {
    const CHOICES: &'static [&'static str] = &["linear", "cubic", "nearest"];
    // `"nn"` is named in the errors, `"straight"` only matched (#2148).
    const ALIASES: &'static [MatchArgAlias] = &[
        MatchArgAlias::unlisted("straight", "linear"),
        MatchArgAlias::new("nn", "nearest"),
    ];

    fn from_choice(choice: &str) -> Option<Self> {
        let inner = match choice {
            "linear" => wrapped::Interp::Linear,
            "cubic" => wrapped::Interp::Cubic,
            "nearest" => wrapped::Interp::Nearest,
            _ => return None,
        };
        Some(InterpChoice(inner))
    }

    fn to_choice(&self) -> &'static str {
        match self.0 {
            wrapped::Interp::Linear => "linear",
            wrapped::Interp::Cubic => "cubic",
            wrapped::Interp::Nearest => "nearest",
        }
    }
}

impl TryFromSexp for InterpChoice {
    type Error = SexpError;
    // Reads only character or factor input, like a derived `MatchArg` enum.
    const CHARACTER_ONLY: bool = true;

    ::miniextendr_api::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        miniextendr_api::match_arg_from_sexp(sexp).map_err(Into::into)
    }
}

/// A different default and an explicit token to reset the setting (#1568).
#[derive(Copy, Clone, MatchArgIntoR)]
pub struct ResetChoice(Option<InterpChoice>);

impl MatchArg for ResetChoice {
    const CHOICES: &'static [&'static str] = &["cubic", "linear", "nearest", "auto"];
    const ALIASES: &'static [MatchArgAlias] = InterpChoice::ALIASES;

    fn from_choice(choice: &str) -> Option<Self> {
        match choice {
            "auto" => Some(Self(None)),
            _ => InterpChoice::from_choice(choice).map(|method| Self(Some(method))),
        }
    }

    fn to_choice(&self) -> &'static str {
        self.0.as_ref().map_or("auto", MatchArg::to_choice)
    }
}

impl TryFromSexp for ResetChoice {
    type Error = SexpError;
    const CHARACTER_ONLY: bool = true;

    ::miniextendr_api::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        miniextendr_api::match_arg_from_sexp(sexp).map_err(Into::into)
    }
}

// region: fixtures

/// Name the wrapped library's interpolation variant selected via `match.arg()`.
///
/// @param method Interpolation method.
#[miniextendr]
pub fn foreign_enum_interp(#[miniextendr(match_arg)] method: InterpChoice) -> String {
    format!("{:?}", method.0)
}

/// Echo one or more interpolation methods; `methods` is left undocumented so
/// the auto-injected `@param` choices text is exercised on a hand-written
/// `MatchArg` impl. Returns through the blanket `Vec<T: MatchArg>` path.
#[miniextendr]
pub fn foreign_enum_interps(
    #[miniextendr(match_arg, several_ok)] methods: Vec<InterpChoice>,
) -> Vec<InterpChoice> {
    methods
}

/// The wrapped library's own default, returned as its choice string.
#[miniextendr]
pub fn foreign_enum_default() -> InterpChoice {
    InterpChoice(wrapped::Interp::Cubic)
}

/// Return the selected method, including the explicit reset token.
/// @param method Interpolation method or `"auto"` to reset it.
/// @noRd
#[miniextendr(noexport)]
pub fn foreign_enum_reset(#[miniextendr(match_arg)] method: ResetChoice) -> ResetChoice {
    method
}

// endregion
