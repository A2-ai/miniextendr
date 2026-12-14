//! Integration with the `aho-corasick` crate for multi-pattern string search.
//!
//! Provides fast multi-pattern search using the Aho-Corasick algorithm.
//!
//! # Features
//!
//! Enable this module with the `aho-corasick` feature:
//!
//! ```toml
//! [dependencies]
//! miniextendr-api = { version = "0.1", features = ["aho-corasick"] }
//! ```
//!
//! # Overview
//!
//! The Aho-Corasick algorithm enables searching for multiple patterns simultaneously
//! in a single pass over the haystack. This is much faster than searching for each
//! pattern individually.
//!
//! # Example
//!
//! ```
//! use miniextendr_api::aho_corasick_impl::{aho_compile, aho_find_all_chars};
//!
//! let ac = aho_compile(&["cat".into(), "猫".into()]).unwrap();
//! assert_eq!(aho_find_all_chars(&ac, "猫 cat").unwrap(), [2, 1, 1, 1, 3, 5]);
//! ```
//!
//! # Match Representation
//!
//! - [`aho_find_first`] and [`aho_find_all`] use zero-based pattern IDs and
//!   half-open byte ranges, as in Rust string slices.
//! - [`aho_find_all_flat`] uses one-based pattern IDs and inclusive byte ranges.
//! - [`aho_find_all_chars`] uses one-based pattern IDs and inclusive character
//!   ranges for R's `substr()`.

pub use aho_corasick::{AhoCorasick, MatchKind};

use crate::from_r::{
    SexpError, TryFromSexp, impl_option_try_from_sexp, impl_vec_option_try_from_sexp_list,
    impl_vec_try_from_sexp_list, try_charsxp_to_str,
};
use crate::{SEXP, SEXPTYPE, SexpExt};

// region: TryFromSexp for AhoCorasick (from Vec<String> patterns)

/// Build an `AhoCorasick` automaton from a character vector of patterns.
///
/// # Errors
///
/// Returns an error if:
/// - Input is not a character vector (STRSXP)
/// - Pattern vector is empty
/// - Building the automaton fails (e.g., invalid patterns)
impl TryFromSexp for AhoCorasick {
    const R_EXPECTATION: Option<&'static str> = Some("a non-empty character vector");
    type Error = SexpError;
    const CHARACTER_ONLY: bool = true;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let actual = sexp.type_of();
        if actual != SEXPTYPE::STRSXP {
            return Err(SexpError::Type(crate::from_r::SexpTypeError {
                expected: SEXPTYPE::STRSXP,
                actual,
            }));
        }

        let len = sexp.len();
        if len == 0 {
            return Err(SexpError::InvalidValue(
                "aho-corasick requires at least one pattern".to_string(),
            ));
        }

        let mut patterns = Vec::with_capacity(len);
        let mut errors = crate::from_r::BatchedErrors::default();
        for i in 0..len {
            let charsxp = sexp.string_elt(i as crate::R_xlen_t);
            if charsxp == SEXP::na_string() {
                errors.push(i, || "NA is not allowed as a pattern".to_string());
                continue;
            }
            match unsafe { try_charsxp_to_str(charsxp) } {
                Ok(s) => patterns.push(s.to_string()),
                Err(e) => errors.push(i, || e.r_reason(false)),
            }
        }
        if !errors.is_empty() {
            return Err(errors.into_element_error());
        }

        AhoCorasick::new(&patterns)
            .map_err(|e| SexpError::InvalidValue(format!("failed to build AhoCorasick: {}", e)))
    }
}

// Note: IntoR is intentionally not implemented for AhoCorasick.
// A compiled automaton cannot be meaningfully converted back to R.
// If you need the patterns, keep the original character vector.

// Use macros to implement Option/Vec conversions
impl_option_try_from_sexp!(AhoCorasick);
impl_vec_try_from_sexp_list!(AhoCorasick);
impl_vec_option_try_from_sexp_list!(AhoCorasick);
// endregion

// region: Helper functions

/// Compile an Aho-Corasick automaton from patterns.
///
/// # Errors
///
/// Returns an error if building the automaton fails.
///
/// # Example
///
/// ```
/// use miniextendr_api::aho_compile;
/// let ac = aho_compile(&["foo".into(), "bar".into()]).unwrap();
/// assert!(ac.is_match("foobar"));
/// ```
#[inline]
pub fn aho_compile(patterns: &[String]) -> Result<AhoCorasick, SexpError> {
    if patterns.is_empty() {
        return Err(SexpError::InvalidValue(
            "aho-corasick requires at least one pattern".to_string(),
        ));
    }
    AhoCorasick::new(patterns)
        .map_err(|e| SexpError::InvalidValue(format!("failed to build AhoCorasick: {}", e)))
}

/// Compile an Aho-Corasick automaton with custom options.
///
/// # Arguments
///
/// * `patterns` - Patterns to search for
/// * `ascii_case_insensitive` - Enable case-insensitive matching (ASCII only)
/// * `match_kind` - Match semantics: "standard", "leftmost-first", or "leftmost-longest"
///
/// # Errors
///
/// Returns an error if:
/// - Pattern vector is empty
/// - Unknown match_kind value
/// - Building the automaton fails
///
/// # Example
///
/// ```
/// use miniextendr_api::aho_corasick_impl::aho_builder;
/// let ac = aho_builder(&["Foo".into()], true, "leftmost-longest").unwrap();
/// assert!(ac.is_match("foo"));
/// ```
pub fn aho_builder(
    patterns: &[String],
    ascii_case_insensitive: bool,
    match_kind: &str,
) -> Result<AhoCorasick, SexpError> {
    if patterns.is_empty() {
        return Err(SexpError::InvalidValue(
            "aho-corasick requires at least one pattern".to_string(),
        ));
    }

    let kind = match match_kind {
        "standard" => MatchKind::Standard,
        "leftmost-first" => MatchKind::LeftmostFirst,
        "leftmost-longest" => MatchKind::LeftmostLongest,
        _ => {
            return Err(SexpError::InvalidValue(format!(
                "unknown match_kind '{}': expected 'standard', 'leftmost-first', or 'leftmost-longest'",
                match_kind
            )));
        }
    };

    aho_corasick::AhoCorasick::builder()
        .ascii_case_insensitive(ascii_case_insensitive)
        .match_kind(kind)
        .build(patterns)
        .map_err(|e| SexpError::InvalidValue(format!("failed to build AhoCorasick: {}", e)))
}

/// Find all non-overlapping matches in a haystack.
///
/// Returns a vector of `(pattern_id, start, end)` tuples where:
/// - `pattern_id` is 0-based (convert to 1-based for R)
/// - `start..end` is a zero-based, half-open byte range in the haystack
///
/// # Example
///
/// ```
/// use miniextendr_api::{aho_compile, aho_find_all};
/// let ac = aho_compile(&["foo".into(), "bar".into()]).unwrap();
/// assert_eq!(aho_find_all(&ac, "foo and bar"), [(0, 0, 3), (1, 8, 11)]);
/// ```
#[inline]
pub fn aho_find_all(ac: &AhoCorasick, haystack: &str) -> Vec<(usize, usize, usize)> {
    ac.find_iter(haystack)
        .map(|m| (m.pattern().as_usize(), m.start(), m.end()))
        .collect()
}

/// Find all non-overlapping matches as a flat vector of byte ranges.
///
/// Each `[pattern_id, start, end]` triple uses a one-based pattern ID and
/// one-based inclusive **byte** positions, capped at `i32::MAX`. For R's
/// `substr()`, use [`aho_find_all_chars`] to get character positions.
///
/// This format can be easily reshaped to a matrix in R:
/// ```r
/// result <- matrix(matches, ncol = 3, byrow = TRUE)
/// colnames(result) <- c("pattern_id", "start", "end")
/// ```
#[inline]
pub fn aho_find_all_flat(ac: &AhoCorasick, haystack: &str) -> Vec<i32> {
    let mut result = Vec::new();
    for m in ac.find_iter(haystack) {
        // +1 for 1-based pattern ID, +1 for 1-based start position
        result.push(i32::try_from(m.pattern().as_usize() + 1).unwrap_or(i32::MAX));
        result.push(i32::try_from(m.start() + 1).unwrap_or(i32::MAX)); // 1-based position for R
        result.push(i32::try_from(m.end()).unwrap_or(i32::MAX)); // end is exclusive, so keep as-is for length
    }
    result
}

/// Find all non-overlapping matches as a flat vector of character ranges.
///
/// Each `[pattern_id, start, end]` triple uses a one-based pattern ID and
/// one-based inclusive Unicode scalar positions for R's `substr()`. An empty
/// match has `end = start - 1`, including `[1, 0]` before the first character.
/// As in string replacement, matches with either endpoint inside a UTF-8
/// character are skipped. This includes empty matches between its bytes.
///
/// # Errors
///
/// Returns an error if the automaton requires anchored searches or a
/// character position exceeds R's integer range.
pub fn aho_find_all_chars(ac: &AhoCorasick, haystack: &str) -> Result<Vec<i32>, SexpError> {
    let matches = ac
        .try_find_iter(haystack)
        .map_err(|e| SexpError::InvalidValue(e.to_string()))?
        .filter_map(|m| haystack.get(m.range()).map(|text| (m, text)));
    let mut result = Vec::new();
    let mut errors = crate::from_r::BatchedErrors::default();
    let (mut byte_end, mut char_end) = (0, 0);
    for (i, (m, text)) in matches.enumerate() {
        // Non-overlapping matches let us count each gap and match just once.
        let char_start = char_end + haystack[byte_end..m.start()].chars().count();
        char_end = char_start + text.chars().count();
        byte_end = m.end();

        if let Some([start, end]) = r_char_range(char_start, char_end) {
            // PatternID guarantees that even the one-based ID fits in i32.
            result.extend([m.pattern().as_i32() + 1, start, end]);
        } else {
            errors.push(i, || "match position exceeds R's integer range".into());
        }
    }
    if !errors.is_empty() {
        return Err(errors.into_element_error());
    }
    Ok(result)
}

fn r_char_range(start: usize, end: usize) -> Option<[i32; 2]> {
    Some([
        i32::try_from(start).ok()?.checked_add(1)?,
        i32::try_from(end).ok()?,
    ])
}

/// Check if any pattern matches in the haystack.
#[inline]
pub fn aho_is_match(ac: &AhoCorasick, haystack: &str) -> bool {
    ac.is_match(haystack)
}

/// Count total number of matches.
#[inline]
pub fn aho_count_matches(ac: &AhoCorasick, haystack: &str) -> usize {
    ac.find_iter(haystack).count()
}

/// Find the first match according to the automaton's match kind.
///
/// Returns `Some((pattern_id, start, end))` or `None` if no match.
/// The pattern ID is zero-based and `start..end` is a half-open byte range.
#[inline]
pub fn aho_find_first(ac: &AhoCorasick, haystack: &str) -> Option<(usize, usize, usize)> {
    ac.find(haystack)
        .map(|m| (m.pattern().as_usize(), m.start(), m.end()))
}

/// Replace all matches with a single replacement string.
#[inline]
pub fn aho_replace_all(ac: &AhoCorasick, haystack: &str, replacement: &str) -> String {
    ac.replace_all(haystack, &vec![replacement; ac.patterns_len()])
}

/// Replace matches with pattern-specific replacements.
///
/// `replacements` must have the same length as the number of patterns.
#[inline]
pub fn aho_replace_all_with(
    ac: &AhoCorasick,
    haystack: &str,
    replacements: &[String],
) -> Result<String, SexpError> {
    if replacements.len() != ac.patterns_len() {
        return Err(SexpError::InvalidValue(format!(
            "replacements length ({}) != patterns length ({})",
            replacements.len(),
            ac.patterns_len()
        )));
    }
    let refs: Vec<&str> = replacements.iter().map(|s| s.as_str()).collect();
    Ok(ac.replace_all(haystack, &refs))
}
// endregion

// region: Adapter trait for AhoCorasick

/// Adapter trait for exposing `AhoCorasick` operations to R.
///
/// Use [`Self::find_all_chars`] with R's `substr()`. [`Self::find_all_flat`]
/// and [`Self::find_first`] return byte positions.
pub trait RAhoCorasickOps {
    /// Number of patterns in the automaton.
    fn patterns_len(&self) -> i32;

    /// Check if haystack matches any pattern.
    fn is_match(&self, haystack: &str) -> bool;

    /// Count total matches in haystack.
    fn count_matches(&self, haystack: &str) -> i32;

    /// Return one-based pattern IDs and inclusive byte ranges, as in [`aho_find_all_flat`].
    fn find_all_flat(&self, haystack: &str) -> Vec<i32>;

    /// Return one-based pattern IDs and inclusive character ranges, as in [`aho_find_all_chars`].
    fn find_all_chars(&self, haystack: &str) -> Result<Vec<i32>, SexpError>;

    /// Return the first one-based pattern ID and inclusive byte range, or an empty vector.
    fn find_first(&self, haystack: &str) -> Vec<i32>;

    /// Replace all matches with a single replacement.
    fn replace_all(&self, haystack: &str, replacement: &str) -> String;
}

impl RAhoCorasickOps for AhoCorasick {
    fn patterns_len(&self) -> i32 {
        i32::try_from(self.patterns_len()).unwrap_or(i32::MAX)
    }

    fn is_match(&self, haystack: &str) -> bool {
        aho_is_match(self, haystack)
    }

    fn count_matches(&self, haystack: &str) -> i32 {
        i32::try_from(aho_count_matches(self, haystack)).unwrap_or(i32::MAX)
    }

    fn find_all_flat(&self, haystack: &str) -> Vec<i32> {
        aho_find_all_flat(self, haystack)
    }

    fn find_all_chars(&self, haystack: &str) -> Result<Vec<i32>, SexpError> {
        aho_find_all_chars(self, haystack)
    }

    fn find_first(&self, haystack: &str) -> Vec<i32> {
        match aho_find_first(self, haystack) {
            Some((pid, start, end)) => {
                vec![
                    i32::try_from(pid + 1).unwrap_or(i32::MAX), // 1-based pattern ID
                    i32::try_from(start + 1).unwrap_or(i32::MAX), // 1-based position
                    i32::try_from(end).unwrap_or(i32::MAX),     // end is exclusive
                ]
            }
            None => vec![],
        }
    }

    fn replace_all(&self, haystack: &str, replacement: &str) -> String {
        aho_replace_all(self, haystack, replacement)
    }
}
// endregion

// region: Unit tests

#[cfg(test)]
mod tests;
// endregion
