use super::*;

#[test]
fn test_aho_compile() {
    let patterns = vec!["foo".to_string(), "bar".to_string()];
    let ac = aho_compile(&patterns).unwrap();
    assert_eq!(ac.patterns_len(), 2);
}

#[test]
fn test_aho_compile_empty() {
    let patterns: Vec<String> = vec![];
    let result = aho_compile(&patterns);
    assert!(result.is_err());
}

#[test]
fn test_aho_find_all() {
    let ac = aho_compile(&["foo".to_string(), "bar".to_string()]).unwrap();
    let matches = aho_find_all(&ac, "foo and bar and foobar");
    // Expected: foo at 0-3, bar at 8-11, foo at 16-19, bar at 19-22
    assert_eq!(matches.len(), 4);
    assert_eq!(matches[0], (0, 0, 3));
    assert_eq!(matches[1], (1, 8, 11));
}

#[test]
fn test_aho_find_all_flat() {
    let ac = aho_compile(&["foo".to_string(), "bar".to_string()]).unwrap();
    let flat = aho_find_all_flat(&ac, "foo bar");
    // foo: pid=1, start=1, end=3; bar: pid=2, start=5, end=7
    assert_eq!(flat, vec![1, 1, 3, 2, 5, 7]);
}

#[test]
fn character_ranges_count_unicode_scalars_and_preserve_byte_apis() {
    let ac = aho_compile(&["e\u{301}".into(), "猫".into()]).unwrap();
    let text = "🦀猫åe\u{301}猫";
    let chars = [2, 2, 2, 1, 4, 5, 2, 6, 6];
    assert_eq!(aho_find_all_chars(&ac, text).unwrap(), chars);
    assert_eq!(ac.find_all_chars(text).unwrap(), chars);
    assert_eq!(
        aho_find_all(&ac, text),
        [(1, 4, 7), (0, 9, 12), (1, 12, 15)]
    );
    assert_eq!(
        aho_find_all_flat(&ac, text),
        [2, 5, 7, 1, 10, 12, 2, 13, 15]
    );
    assert_eq!(ac.find_first(text), [2, 5, 7]);
}

#[test]
fn character_ranges_follow_non_overlapping_match_kind() {
    let ac = aho_builder(&["a".into(), "aa".into()], false, "leftmost-longest").unwrap();
    assert_eq!(aho_find_all_chars(&ac, "aaa").unwrap(), [2, 1, 2, 1, 3, 3]);
    assert!(aho_find_all_chars(&ac, "xyz").unwrap().is_empty());
}

#[test]
fn empty_matches_only_count_character_boundaries() {
    let ac = aho_compile(&["".into()]).unwrap();
    assert_eq!(aho_find_all_chars(&ac, "").unwrap(), [1, 1, 0]);
    assert_eq!(
        aho_find_all_chars(&ac, "é猫").unwrap(),
        [1, 1, 0, 1, 2, 1, 1, 3, 2]
    );
    assert_eq!(aho_count_matches(&ac, "é猫"), "é猫".len() + 1);
}

#[test]
fn byte_patterns_splitting_a_character_are_skipped() {
    let ac = AhoCorasick::new([b"\xC3", b"\xA9", b"x"]).unwrap();
    assert_eq!(aho_find_all_chars(&ac, "éx").unwrap(), [3, 2, 2]);
}

#[test]
fn character_search_rejects_anchored_only_automata() {
    let ac = AhoCorasick::builder()
        .start_kind(aho_corasick::StartKind::Anchored)
        .build(["x"])
        .unwrap();
    assert!(aho_find_all_chars(&ac, "x").is_err());
}

#[test]
fn character_range_checks_both_r_integer_limits() {
    let max = usize::try_from(i32::MAX).unwrap();
    assert_eq!(r_char_range(max - 1, max), Some([i32::MAX, i32::MAX]));
    assert_eq!(r_char_range(max, max), None);
    assert_eq!(r_char_range(0, max + 1), None);
}

#[test]
fn test_aho_is_match() {
    let ac = aho_compile(&["needle".to_string()]).unwrap();
    assert!(aho_is_match(&ac, "haystack needle haystack"));
    assert!(!aho_is_match(&ac, "no match here"));
}

#[test]
fn test_aho_count_matches() {
    let ac = aho_compile(&["a".to_string()]).unwrap();
    assert_eq!(aho_count_matches(&ac, "banana"), 3);
}

#[test]
fn test_aho_find_first() {
    let ac = aho_compile(&["foo".to_string(), "bar".to_string()]).unwrap();
    let first = aho_find_first(&ac, "bar then foo");
    assert_eq!(first, Some((1, 0, 3))); // bar matches first
}

#[test]
fn test_aho_replace_all() {
    let ac = aho_compile(&["cat".to_string(), "dog".to_string()]).unwrap();
    let result = aho_replace_all(&ac, "cat and dog", "pet");
    assert_eq!(result, "pet and pet");
}

#[test]
fn test_aho_builder_case_insensitive() {
    let ac = aho_builder(&["FOO".to_string()], true, "standard").unwrap();
    assert!(aho_is_match(&ac, "foo"));
    assert!(aho_is_match(&ac, "FOO"));
    assert!(aho_is_match(&ac, "Foo"));
}

#[test]
fn test_aho_builder_invalid_kind() {
    let result = aho_builder(&["foo".to_string()], false, "invalid");
    assert!(result.is_err());
}

#[test]
fn test_adapter_trait() {
    let ac = aho_compile(&["x".to_string(), "y".to_string()]).unwrap();
    assert_eq!(RAhoCorasickOps::patterns_len(&ac), 2);
    assert!(RAhoCorasickOps::is_match(&ac, "xyz"));
    // "xyx" matches: x at 0, y at 1, x at 2 = 3 total matches
    assert_eq!(RAhoCorasickOps::count_matches(&ac, "xyx"), 3);
}
