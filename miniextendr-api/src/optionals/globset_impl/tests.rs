use super::*;

#[test]
fn default_is_path_aware() {
    let set = build_globset(&["*.R".to_string()], GlobOptions::default()).unwrap();
    let got = globset_is_match(
        &set,
        &[
            "a.R".to_string(),
            "a.Rmd".to_string(),
            "sub/a.R".to_string(),
        ],
    );
    assert_eq!(got, vec![true, false, false]);
}

#[test]
fn non_literal_separator_crosses_slash() {
    let opts = GlobOptions {
        literal_separator: false,
        ..GlobOptions::default()
    };
    let set = build_globset(&["*.R".to_string()], opts).unwrap();
    assert!(set.is_match("sub/a.R"));
}

#[test]
fn case_insensitive() {
    let opts = GlobOptions {
        case_insensitive: true,
        ..GlobOptions::default()
    };
    let set = build_globset(&["*.r".to_string()], opts).unwrap();
    assert!(set.is_match("A.R"));
}

#[test]
fn multi_pattern_indices() {
    let set = build_globset(
        &["*.R".to_string(), "*.Rmd".to_string()],
        GlobOptions::default(),
    )
    .unwrap();
    assert_eq!(globset_matches(&set, "a.Rmd"), vec![2]);
    assert!(set.is_match("a.R") && set.is_match("a.Rmd"));
    assert!(!set.is_match("a.py"));
}

#[test]
fn candidate_respects_each_sets_options() {
    let path = "src/lib.rs";
    let candidate = GlobCandidate::new(path);
    let patterns = ["**/*.rs".into(), "*.RS".into(), "src/lib.rs".into()];
    let default = build_globset(&patterns, GlobOptions::default()).unwrap();
    let relaxed = build_globset(
        &patterns,
        GlobOptions {
            literal_separator: false,
            case_insensitive: true,
            ..GlobOptions::default()
        },
    )
    .unwrap();

    assert_eq!(globset_matches_candidate(&default, &candidate), [1, 3]);
    assert_eq!(globset_matches_candidate(&relaxed, &candidate), [1, 2, 3]);
    assert_eq!(globset_matches(&default, path), [1, 3]);
}

#[test]
fn candidate_keeps_duplicates_and_returns_no_ids_for_a_miss() {
    let set = build_globset(&["*.R".into(), "*.R".into()], GlobOptions::default()).unwrap();
    let hit = GlobCandidate::new("a.R");
    let miss = GlobCandidate::new("sub/a.R");
    assert_eq!(globset_matches_candidate(&set, &hit), [1, 2]);
    assert!(globset_matches_candidate(&set, &miss).is_empty());
}

#[cfg(not(miri))]
#[test]
fn one_based_positions_widen_only_past_the_integer_limit() {
    use crate::{Preserved, SexpExt};

    crate::tests::with_r_thread(|| {
        // Exercise the index boundary without building billions of globs.
        let limit = usize::try_from(i32::MAX).unwrap();
        let short = Preserved::new(one_based(vec![limit - 1]));
        assert!(short.is_integer());
        assert_eq!(short.integer_elt(0), i32::MAX);

        let long = Preserved::new(one_based(vec![0, limit]));
        assert!(long.is_real());
        assert_eq!(long.real_elt(0), 1.0);
        assert_eq!(long.real_elt(1), f64::from(i32::MAX) + 1.0);
    });
}

#[test]
fn invalid_glob_errors() {
    assert!(build_globset(&["a[".to_string()], GlobOptions::default()).is_err());
}

#[cfg(not(miri))]
#[test]
fn r_patterns_report_missing_and_malformed_globs_together() {
    crate::tests::with_r_thread(|| {
        let patterns = crate::Preserved::new(vec![Some("*.R"), None, Some("a["), None]);
        let error = GlobSet::try_from_sexp(*patterns)
            .unwrap_err()
            .r_reason(false);
        assert!(error.contains("NA is not allowed as a pattern (elements 2, 4)"));
        assert!(error.contains("invalid glob pattern"));
        assert!(error.contains("(element 3)"));
    });
}

#[cfg(not(miri))]
#[test]
fn r_patterns_accept_empty_strings_and_keep_path_aware_defaults() {
    crate::tests::with_r_thread(|| {
        let patterns = crate::Preserved::new(vec!["", "*.R", "**/*.R"]);
        let set = GlobSet::try_from_sexp(*patterns).unwrap();
        assert_eq!(globset_matches(&set, "sub/a.R"), [3]);
        let empty = crate::Preserved::new(Vec::<String>::new());
        assert!(GlobSet::try_from_sexp(*empty).is_err());
    });
}

#[test]
fn recursive_glob() {
    let set = build_globset(&["**/*.rs".to_string()], GlobOptions::default()).unwrap();
    assert!(set.is_match("src/lib.rs"));
    assert!(set.is_match("a/b/c.rs"));
}
