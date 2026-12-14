//! Integration with the `globset` crate for shell-style glob matching.
//!
//! Provides multi-pattern glob matching (`*.R`, `**/*.rs`, `{foo,bar}/*`) —
//! the natural pattern language for R users coming from `list.files()` /
//! `fs::dir_ls(glob = ...)`. Complements `regex` (general regex) and
//! `aho-corasick` (multi-literal search).
//!
//! # Features
//!
//! Enable this module with the `globset` feature:
//!
//! ```toml
//! [dependencies]
//! miniextendr-api = { version = "0.1", features = ["globset"] }
//! ```
//!
//! # Default semantics
//!
//! [`GlobOptions::default()`] is **path-aware**: `literal_separator = true`,
//! so `*` / `?` / `[...]` never match `/` (`*.R` does not match `sub/a.R`).
//! This deliberately differs from raw `globset`, whose default lets `*`
//! cross path separators. `backslash_escape` is pinned to `true` on all
//! platforms (raw globset disables it on Windows).
//!
//! # Matching paths
//!
//! Use [`globset_is_match`] to test many paths against one set. To test one
//! path against several sets, prepare it once with [`GlobCandidate::new`]
//! and reuse it as shown in [`globset_matches_candidate`].

pub use globset::{Candidate as GlobCandidate, Glob, GlobBuilder, GlobSet, GlobSetBuilder};

use crate::SEXP;
use crate::from_r::{
    SexpError, TryFromSexp, impl_option_try_from_sexp, impl_vec_option_try_from_sexp_list,
    impl_vec_try_from_sexp_list, map_strsxp_with, try_charsxp_to_str,
};

// region: Build options

/// Options forwarded to [`globset::GlobBuilder`] for every pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlobOptions {
    /// Require a literal `/` to match a path separator (`*` cannot cross `/`).
    /// Default: `true` (path-aware — differs from raw globset).
    pub literal_separator: bool,
    /// Case-insensitive matching. Default: `false`.
    pub case_insensitive: bool,
    /// Treat `\` as an escape character. Default: `true` on all platforms
    /// (raw globset disables this on Windows; we pin it for determinism).
    pub backslash_escape: bool,
}

impl Default for GlobOptions {
    fn default() -> Self {
        Self {
            literal_separator: true,
            case_insensitive: false,
            backslash_escape: true,
        }
    }
}

impl GlobOptions {
    fn compile(self, pattern: &str) -> Result<Glob, globset::Error> {
        GlobBuilder::new(pattern)
            .literal_separator(self.literal_separator)
            .case_insensitive(self.case_insensitive)
            .backslash_escape(self.backslash_escape)
            .build()
    }
}
// endregion

// region: Helper functions

/// Build a [`GlobSet`] from patterns with the given options.
///
/// # Errors
///
/// Returns the underlying [`globset::Error`] if any pattern is invalid.
pub fn build_globset(patterns: &[String], opts: GlobOptions) -> Result<GlobSet, globset::Error> {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        builder.add(opts.compile(pattern)?);
    }
    builder.build()
}

/// Match each path against the set: `TRUE` if ANY pattern matches.
pub fn globset_is_match(set: &GlobSet, paths: &[String]) -> Vec<bool> {
    paths.iter().map(|p| set.is_match(p)).collect()
}

/// Indices (1-based, for R) of the patterns that match `path`.
///
/// R receives an integer vector when every position fits, and a numeric
/// vector for long positions. See [`globset_matches_candidate`] to reuse
/// a path across sets.
pub fn globset_matches(set: &GlobSet, path: &str) -> Vec<usize> {
    globset_matches_candidate(set, &GlobCandidate::new(path))
}

/// Return the 1-based indices of patterns that match a prepared path, in
/// pattern order. Each [`GlobSet`] applies its own [`GlobOptions`].
///
/// A [`GlobCandidate`] can borrow the path and caches its basename and
/// extension. Use [`GlobSet::is_match_candidate`] for a boolean result.
///
/// # Example
///
/// ```
/// use miniextendr_api::globset_impl::{
///     GlobCandidate, GlobOptions, build_globset, globset_matches_candidate,
/// };
///
/// let opts = GlobOptions::default();
/// let sources = build_globset(&["*.R".into(), "**/*.rs".into()], opts).unwrap();
/// let ignored = build_globset(&["target/**".into()], opts).unwrap();
///
/// let path = GlobCandidate::new("src/lib.rs");
/// assert!(!ignored.is_match_candidate(&path));
/// assert_eq!(globset_matches_candidate(&sources, &path), [2]);
/// ```
pub fn globset_matches_candidate(set: &GlobSet, path: &GlobCandidate<'_>) -> Vec<usize> {
    one_based(set.matches_candidate(path))
}

fn one_based(mut matches: Vec<usize>) -> Vec<usize> {
    // Each index is strictly below the set's usize length. Reuse the
    // match buffer and let IntoR choose integer or double storage.
    for index in &mut matches {
        *index += 1;
    }
    matches
}
// endregion

// region: TryFromSexp for GlobSet (from character vector of patterns)

/// Build a `GlobSet` from an R character vector of patterns using
/// [`GlobOptions::default()`] (path-aware).
///
/// # Errors
///
/// Returns an error if the input is not a character vector, is empty,
/// contains `NA`, or any pattern is an invalid glob. Element errors are
/// reported together with their 1-based positions.
impl TryFromSexp for GlobSet {
    const R_EXPECTATION: Option<&'static str> = Some("a non-empty character vector");
    type Error = SexpError;
    const CHARACTER_ONLY: bool = true;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let opts = GlobOptions::default();
        let invalid = |e| SexpError::InvalidValue(format!("invalid glob pattern: {e}"));
        let globs = map_strsxp_with(sexp, |charsxp, _| {
            if charsxp == SEXP::na_string() {
                return Err(SexpError::InvalidValue(
                    "NA is not allowed as a pattern".into(),
                ));
            }
            // SAFETY: The element is a non-NA CHARSXP. Compile it into an
            // owned Glob before reading the next element can trigger GC.
            let pattern = unsafe { try_charsxp_to_str(charsxp) }?;
            opts.compile(pattern).map_err(invalid)
        })?;
        if globs.is_empty() {
            return Err(SexpError::InvalidValue(
                "globset requires at least one pattern".to_string(),
            ));
        }
        GlobSet::new(globs).map_err(invalid)
    }
}

// Note: IntoR is intentionally not implemented for GlobSet.
// A compiled glob set cannot be meaningfully converted back to R.

impl_option_try_from_sexp!(GlobSet);
impl_vec_try_from_sexp_list!(GlobSet);
impl_vec_option_try_from_sexp_list!(GlobSet);
// endregion

// region: Unit tests

#[cfg(test)]
mod tests;
// endregion
