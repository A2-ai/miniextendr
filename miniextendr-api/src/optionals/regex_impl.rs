//! Integration with the `regex` crate.
//!
//! Provides compiled regular expressions from R character vectors.
//!
//! | R Type | Rust Type | Notes |
//! |--------|-----------|-------|
//! | `character(1)` | `Regex` | Compiles pattern |
//! | `NA_character_` | `Option<Regex>` | NA maps to None |
//! | Nonempty character vector | `RegexSet` | Compiles all patterns together, rejecting NA |
//! | `NULL` | `Option<RegexSet>` | Maps to None |
//! | List of pattern vectors | `Vec<RegexSet>` | Use `Vec<Option<RegexSet>>` for NULL elements |
//!
//! Neither compiled type implements `IntoR`. Return the original patterns if needed.
//!
//! # Features
//!
//! Enable this module with the `regex` feature:
//!
//! ```toml
//! [dependencies]
//! miniextendr-api = { version = "0.1", features = ["regex"] }
//! ```
//!
//! # Example: One-shot matching
//!
//! ```ignore
//! use regex::Regex;
//!
//! #[miniextendr]
//! fn is_valid_email(pattern: Regex, emails: Vec<String>) -> Vec<bool> {
//!     emails.iter().map(|e| pattern.is_match(e)).collect()
//! }
//! ```
//!
//! # Matching several patterns
//!
//! A [`RegexSet`] searches for every pattern in one pass. Use
//! [`regexset_is_match`] to test a vector of strings or [`regexset_matches`]
//! to get the matching pattern positions for one string.
//!
//! ```
//! use miniextendr_api::regex_impl::{RegexSet, regexset_is_match, regexset_matches};
//!
//! let set = RegexSet::new(["^log", "[0-9]+", "error$"]).unwrap();
//! assert_eq!(regexset_matches(&set, "log: error"), [1, 3]);
//! let texts = ["ok".to_string(), "log 42".to_string()];
//! assert_eq!(regexset_is_match(&set, &texts), [false, true]);
//! ```
//!
//! # Example: Cached regex for repeated calls
//!
//! For functions called repeatedly in loops, compile the regex once and
//! return an `ExternalPtr<Regex>` for reuse:
//!
//! ```ignore
//! use regex::Regex;
//! use miniextendr_api::ExternalPtr;
//!
//! #[miniextendr]
//! fn compile_pattern(pattern: String) -> ExternalPtr<Regex> {
//!     let re = Regex::new(&pattern).expect("invalid regex");
//!     ExternalPtr::new(re)
//! }
//!
//! #[miniextendr]
//! fn match_with_cached(re: &Regex, text: String) -> bool {
//!     re.is_match(&text)
//! }
//! ```
//!
//! # Performance Notes
//!
//! Each conversion from R compiles the supplied patterns. For repeated searches,
//! pass all texts to [`regexset_is_match`] at once or reuse a compiled regex.

pub use regex::{Regex, RegexSet};

use crate::SEXP;
use crate::from_r::{
    BatchedErrors, SexpError, TryFromSexp, impl_option_try_from_sexp,
    impl_vec_option_try_from_sexp_list, impl_vec_try_from_sexp_list,
};

// region: TryFromSexp conversions

crate::try_from_sexp_via_str_parse!(Regex, "regex pattern", |s| Regex::new(s));

/// Compile a nonempty character vector as one set, preserving pattern order
/// and duplicates. An empty string is a valid pattern matching every text.
///
/// # Errors
///
/// Rejects non-character or empty inputs, missing or invalid patterns, and
/// sets that exceed the compiler's size limit.
impl TryFromSexp for RegexSet {
    type Error = SexpError;
    const CHARACTER_ONLY: bool = true;

    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let patterns = Vec::<Option<String>>::try_from_sexp(sexp)?;
        if patterns.is_empty() {
            return Err(SexpError::InvalidValue(
                "regex set requires at least one pattern".to_string(),
            ));
        }

        // Compile once on success. A failed set only identifies one error,
        // so retry its patterns individually to report every bad position.
        let set = Self::new(patterns.iter().flatten());
        let mut errors = BatchedErrors::default();
        for (i, pattern) in patterns.iter().enumerate() {
            let Some(pattern) = pattern else {
                errors.push(i, || "NA is not allowed as a pattern".to_string());
                continue;
            };
            if set.is_err()
                && let Err(error) = Self::new([pattern])
            {
                errors.push(i, || format!("invalid regex pattern: {error}"));
            }
        }
        if !errors.is_empty() {
            return Err(errors.into_element_error());
        }

        // The whole set may be too large even when each pattern fits.
        set.map_err(|error| SexpError::InvalidValue(format!("invalid regex set: {error}")))
    }
}

impl_option_try_from_sexp!(RegexSet);
impl_vec_try_from_sexp_list!(RegexSet);
impl_vec_option_try_from_sexp_list!(RegexSet);
// endregion

// region: Helper functions

/// Compile a regex pattern and return an error-typed Result.
///
/// This is a convenience function for use in `#[miniextendr]` functions
/// that want to handle regex compilation errors gracefully.
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::regex_impl::try_compile;
///
/// #[miniextendr]
/// fn safe_compile(pattern: String) -> Result<ExternalPtr<Regex>, String> {
///     try_compile(&pattern)
///         .map(ExternalPtr::new)
///         .map_err(|e| e.to_string())
/// }
/// ```
#[inline]
pub fn try_compile(pattern: &str) -> Result<Regex, regex::Error> {
    Regex::new(pattern)
}

/// Test whether any pattern matches each text, in input order.
pub fn regexset_is_match(set: &RegexSet, texts: &[String]) -> Vec<bool> {
    texts.iter().map(|text| set.is_match(text)).collect()
}

/// Return the one-based positions of matching patterns, in pattern order.
/// Each position appears once, even for repeated matches in the text.
pub fn regexset_matches(set: &RegexSet, text: &str) -> Vec<i32> {
    set.matches(text)
        .into_iter()
        .map(|i| i32::try_from(i + 1).expect("pattern index exceeds i32"))
        .collect()
}
// endregion

// region: RRegexOps adapter trait

/// Adapter trait for [`Regex`] operations.
///
/// Provides string replacement and matching operations.
/// Automatically implemented for `regex::Regex`.
///
/// # Example
///
/// ```
/// use miniextendr_api::regex_impl::{Regex, RRegexOps};
///
/// let digits = Regex::new(r"[0-9]+").unwrap();
/// assert_eq!(RRegexOps::find_all(&digits, "a12b34"), ["12", "34"]);
/// ```
pub trait RRegexOps {
    /// Replace the first match in the text.
    fn replace_first(&self, text: &str, replacement: &str) -> String;

    /// Replace all matches in the text.
    fn replace_all(&self, text: &str, replacement: &str) -> String;

    /// Check if the pattern matches anywhere in the text.
    fn is_match(&self, text: &str) -> bool;

    /// Find the first match and return it, or None if no match.
    fn find(&self, text: &str) -> Option<String>;

    /// Find all non-overlapping matches.
    fn find_all(&self, text: &str) -> Vec<String>;

    /// Split the text by the pattern.
    fn split(&self, text: &str) -> Vec<String>;

    /// Get the number of capture groups (including the whole match).
    fn captures_len(&self) -> i32;
}

impl RRegexOps for Regex {
    fn replace_first(&self, text: &str, replacement: &str) -> String {
        self.replace(text, replacement).into_owned()
    }

    fn replace_all(&self, text: &str, replacement: &str) -> String {
        Regex::replace_all(self, text, replacement).into_owned()
    }

    fn is_match(&self, text: &str) -> bool {
        Regex::is_match(self, text)
    }

    fn find(&self, text: &str) -> Option<String> {
        Regex::find(self, text).map(|m| m.as_str().to_string())
    }

    fn find_all(&self, text: &str) -> Vec<String> {
        Regex::find_iter(self, text)
            .map(|m| m.as_str().to_string())
            .collect()
    }

    fn split(&self, text: &str) -> Vec<String> {
        Regex::split(self, text).map(|s| s.to_string()).collect()
    }

    fn captures_len(&self) -> i32 {
        i32::try_from(self.captures_len()).expect("captures_len exceeds i32")
    }
}
// endregion

// region: RCaptures adapter trait

/// Wrapper for regex capture groups.
///
/// This type wraps `regex::Captures` for access from R.
/// It holds owned copies of capture group strings for safe access.
#[derive(Debug, Clone)]
pub struct CaptureGroups {
    groups: Vec<Option<String>>,
    names: std::collections::HashMap<String, usize>,
}

impl CaptureGroups {
    /// Create capture groups from a regex and text.
    pub fn capture(re: &Regex, text: &str) -> Option<Self> {
        re.captures(text).map(|caps| {
            let groups: Vec<Option<String>> = caps
                .iter()
                .map(|m| m.map(|m| m.as_str().to_string()))
                .collect();

            let names: std::collections::HashMap<String, usize> = re
                .capture_names()
                .enumerate()
                .filter_map(|(i, name)| name.map(|n| (n.to_string(), i)))
                .collect();

            CaptureGroups { groups, names }
        })
    }
}

/// Adapter trait for capture group access.
///
/// Provides methods to access regex capture groups.
///
/// # Example
///
/// ```rust,ignore
/// use regex::Regex;
/// use miniextendr_api::regex_impl::{CaptureGroups, RCaptureGroups};
///
/// let re = Regex::new(r"([0-9]{4})-([0-9]{2})-([0-9]{2})").unwrap();
/// let caps = CaptureGroups::capture(&re, "Date: 2024-01-15").unwrap();
///
/// assert_eq!(caps.get(0), Some("2024-01-15".to_string()));  // whole match
/// assert_eq!(caps.get(1), Some("2024".to_string()));        // year
/// assert_eq!(caps.get(2), Some("01".to_string()));          // month
/// assert_eq!(caps.get(3), Some("15".to_string()));          // day
/// ```
pub trait RCaptureGroups {
    /// Get a capture group by index (0 = whole match).
    fn get(&self, i: i32) -> Option<String>;

    /// Get a capture group by name.
    fn get_named(&self, name: &str) -> Option<String>;

    /// Get the number of capture groups.
    fn len(&self) -> i32;

    /// Check if there are no capture groups.
    fn is_empty(&self) -> bool;

    /// Get all capture groups as a vector (None for non-matching groups).
    fn all_groups(&self) -> Vec<Option<String>>;
}

impl RCaptureGroups for CaptureGroups {
    fn get(&self, i: i32) -> Option<String> {
        if i < 0 {
            return None;
        }
        // SAFETY: `i >= 0` checked above, so the sign cast cannot lose data.
        #[allow(clippy::cast_sign_loss)]
        let i = i as usize;
        self.groups.get(i).and_then(|s| s.clone())
    }

    fn get_named(&self, name: &str) -> Option<String> {
        self.names
            .get(name)
            .and_then(|&i| self.groups.get(i).and_then(|s| s.clone()))
    }

    fn len(&self) -> i32 {
        i32::try_from(self.groups.len()).expect("groups length exceeds i32")
    }

    fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    fn all_groups(&self) -> Vec<Option<String>> {
        self.groups.clone()
    }
}

#[cfg(test)]
mod tests;
// endregion
