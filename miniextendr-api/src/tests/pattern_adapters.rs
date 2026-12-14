//! Check the R-facing index conventions through generated wrappers.

use super::with_r_thread;
use crate::RCall;
use crate::prelude::*;

#[miniextendr(noexport)]
pub fn pattern_regex_ids(patterns: RegexSet, text: &str) -> Vec<i32> {
    regexset_matches(&patterns, text)
}

#[miniextendr(noexport)]
pub fn pattern_glob_ids(patterns: GlobSet, path: &str) -> Vec<usize> {
    globset_matches_candidate(&patterns, &GlobCandidate::new(path))
}

#[test]
fn pattern_ids_can_index_the_original_r_vector() {
    with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let text = scope.protect_raw("src/main.rs".into_sexp());
        let regexes = scope.protect_raw(r_str!("c('^src/', 'test', '[.]rs$')").unwrap());
        let globs = scope.protect_raw(r_str!("c('src/*', '*.rs', '**/*.rs')").unwrap());
        let regex_ids = scope.protect_raw(C_miniextendr_api_pattern_regex_ids(
            SEXP::nil(),
            regexes,
            text,
        ));
        let glob_ids =
            scope.protect_raw(C_miniextendr_api_pattern_glob_ids(SEXP::nil(), globs, text));
        for (patterns, ids, expected) in [
            (regexes, regex_ids, ["^src/", "[.]rs$"]),
            (globs, glob_ids, ["src/*", "**/*.rs"]),
        ] {
            let selected = RCall::new("[")
                .arg(patterns)
                .arg(ids)
                .eval_base_as::<Vec<String>>()
                .unwrap();
            assert_eq!(selected, expected);
        }
    });
}

#[miniextendr(noexport)]
pub fn pattern_char_ranges(patterns: AhoCorasick, text: &str) -> Result<Vec<i32>, String> {
    aho_find_all_chars(&patterns, text).map_err(|e| e.to_string())
}

#[test]
fn character_ranges_extract_the_matched_patterns_in_r() {
    with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let patterns = scope.protect_raw(vec!["猫".to_owned(), "café".to_owned()].into_sexp());
        let text = scope.protect_raw("α café 🐾猫".into_sexp());
        let hits = scope.protect_raw(C_miniextendr_api_pattern_char_ranges(
            SEXP::nil(),
            patterns,
            text,
        ));
        let check = r_str!(
            "function(patterns, text, hits) {
            m <- matrix(hits, ncol = 3, byrow = TRUE)
            identical(m[, 1], c(2L, 1L)) &&
                identical(substring(text, m[, 2], m[, 3]), patterns[m[, 1]])
        }"
        )
        .unwrap();
        assert!(
            RCall::from_sexp(check)
                .arg(patterns)
                .arg(text)
                .arg(hits)
                .eval_base_as::<bool>()
                .unwrap()
        );
    });
}
