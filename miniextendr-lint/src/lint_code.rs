//! Stable lint rule identifiers.
//!
//! Each rule has a code like `MXL110` that is grep-able and CI-friendly.

use std::fmt;

/// Stable lint rule identifier.
///
/// Display format is `MXL###`, derived directly from the variant name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LintCode {
    // region: P0: High Impact
    /// Registered top-level function is not `pub`.
    MXL106,
    /// Parameter name is an R reserved word; codegen will produce invalid R syntax.
    MXL110,
    /// `s4_*` method name on `#[miniextendr(s4)]` impl — codegen auto-prepends `s4_`.
    MXL111,
    /// vctrs constructor returns `Self` / named type, or impl has an instance-method receiver.
    ///
    /// Mirror: `miniextendr-macros/src/miniextendr_impl.rs` (proc-macro hard error).
    /// Both checks must fire on the same source; keep them in sync.
    MXL120,
    /// A class R code can never create: no constructor in any impl block of
    /// the type, and no `#[miniextendr]` fn or method returns it.
    MXL121,
    // endregion

    // region: P1: Important
    /// `internal` + `noexport` redundancy.
    MXL203,
    /// Doc link `[...pkg::topic...]` into an R package that is neither the
    /// package itself, a `DESCRIPTION` dependency, nor shipped with R.
    MXL204,
    /// API BLAS/LAPACK enabled without the R package feature that configures its link.
    MXL205,
    /// A function link in leading prose loses its brackets by default.
    MXL206,
    // endregion

    // region: P2: Safety
    /// Direct `Rf_error`/`Rf_errorcall` call in user code.
    MXL300,
    /// `_unchecked` FFI call outside guard context.
    MXL301,
    /// `into_sexp()` call inside a `vec!`/array literal — unprotected SEXP across allocations (UAF).
    MXL302,
    /// Call to, or declaration of, R's non-API `ATTRIB` / `SET_ATTRIB`.
    MXL304,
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
            // Codegen-breaking: reserved words produce syntactically invalid R wrappers.
            Self::MXL110 => Severity::Error,

            // Runtime-breaking: vctrs constructors returning Self produce EXTPTRSXP
            // which vctrs::new_vctr() rejects; instance-method receivers panic at runtime.
            Self::MXL120 => Severity::Error,

            // Leading function links can be intentional rustdoc links.
            Self::MXL206 => Severity::Info,

            // Everything else is a warning.
            Self::MXL106
            | Self::MXL111
            | Self::MXL121
            | Self::MXL203
            | Self::MXL204
            | Self::MXL205
            | Self::MXL300
            | Self::MXL301
            | Self::MXL302
            | Self::MXL304
            | Self::MXL305
            | Self::MXL306 => Severity::Warning,
        }
    }
}
