//! Stable lint rule identifiers.
//!
//! Each rule has a code like `MXL301` that is grep-able and CI-friendly.
//! A code is never reused: `CLAUDE.md` lists the retired ones.

use std::fmt;

/// Stable lint rule identifier.
///
/// Display format is `MXL###`, derived directly from the variant name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LintCode {
    // region: P0: High Impact
    /// A class R code can never create: no constructor in any impl block of
    /// the type, and no `#[miniextendr]` fn or method returns it.
    MXL121,
    // endregion

    // region: P1: Important
    /// Doc link `[...pkg::topic...]` into an R package that is neither the
    /// package itself, a `DESCRIPTION` dependency, nor shipped with R.
    MXL204,
    /// API BLAS/LAPACK enabled without the R package feature that configures its link.
    MXL205,
    /// A function link in leading prose loses its brackets by default.
    MXL206,
    // endregion

    // region: P2: Safety
    /// `_unchecked` FFI call outside guard context.
    MXL301,
    /// `into_sexp()` call inside a `vec!`/array literal — unprotected SEXP across allocations (UAF).
    MXL302,
    /// `Rf_eval` / `R_forceAndCall` / `Rf_applyClosure` / `R_CheckUserInterrupt` in a
    /// `#[miniextendr]` body: an R error or interrupt there longjmps over the body's Rust frames.
    MXL305,
    /// A locally bound raw SEXP crosses an R allocation before its next use.
    MXL306,
    // endregion
}

impl fmt::Display for LintCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Variant names are already `MXL###`, so Debug output works.
        fmt::Debug::fmt(self, f)
    }
}

impl LintCode {
    /// Default severity for this rule.
    pub fn default_severity(self) -> super::diagnostic::Severity {
        use super::diagnostic::Severity;
        match self {
            // Leading function links can be intentional rustdoc links.
            Self::MXL206 => Severity::Info,

            // Everything else is a warning.
            Self::MXL121
            | Self::MXL204
            | Self::MXL205
            | Self::MXL301
            | Self::MXL302
            | Self::MXL305
            | Self::MXL306 => Severity::Warning,
        }
    }
}
