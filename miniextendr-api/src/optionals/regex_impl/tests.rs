use super::*;
#[cfg(not(miri))]
use crate::{Preserved, tests::with_r_thread};

#[test]
fn regex_can_be_compiled() {
    let re = Regex::new(r"^[0-9]{4}-[0-9]{2}-[0-9]{2}$").unwrap();
    assert!(re.is_match("2024-01-15"));
    assert!(!re.is_match("not-a-date"));
}

#[test]
fn regex_invalid_pattern() {
    let pattern = String::from("[invalid");
    let result = Regex::new(&pattern);
    assert!(result.is_err());
}

#[test]
fn try_compile_works() {
    assert!(try_compile(r"[0-9]+").is_ok());
    let pattern = String::from("[invalid");
    assert!(try_compile(&pattern).is_err());
}

#[cfg(not(miri))]
#[test]
fn regexset_preserves_pattern_positions_and_text_order() {
    with_r_thread(|| {
        let patterns = Preserved::new(vec!["[0-9]+", "absent", "^é", "[0-9]+"]);
        let set = RegexSet::try_from_sexp(patterns.as_sexp()).unwrap();
        assert_eq!(regexset_matches(&set, "é1 2"), [1, 3, 4]);
        assert!(regexset_matches(&set, "none").is_empty());

        let texts = ["é".to_string(), "none".to_string(), "42".to_string()];
        assert_eq!(regexset_is_match(&set, &texts), [true, false, true]);
        assert!(regexset_is_match(&set, &[]).is_empty());
    });
}

#[cfg(not(miri))]
#[test]
fn regexset_distinguishes_empty_vector_from_empty_pattern() {
    with_r_thread(|| {
        let empty = Preserved::new(Vec::<String>::new());
        let error = RegexSet::try_from_sexp(empty.as_sexp()).unwrap_err();
        assert!(error.to_string().contains("at least one pattern"));

        let blank = Preserved::new("");
        let set = RegexSet::try_from_sexp(blank.as_sexp()).unwrap();
        assert_eq!(regexset_matches(&set, "anything"), [1]);

        let numbers = Preserved::new(1_i32);
        assert!(matches!(
            RegexSet::try_from_sexp(numbers.as_sexp()),
            Err(SexpError::Type(_))
        ));
    });
}

#[cfg(not(miri))]
#[test]
fn regexset_batches_invalid_patterns_and_missing_values() {
    with_r_thread(|| {
        let patterns = Preserved::new(
            crate::r_str!(
                r#"local({
            x <- rawToChar(as.raw(255))
            Encoding(x) <- "bytes"
            c(x, NA_character_, "[", NA_character_, "(")
        })"#
            )
            .unwrap(),
        );
        let error = RegexSet::try_from_sexp(patterns.as_sexp()).unwrap_err();
        let message = error.to_string();
        assert!(message.contains("marked as bytes, not text (element 1)"));
        assert!(message.contains("NA is not allowed as a pattern (elements 2, 4)"));
        assert_eq!(message.matches("invalid regex pattern").count(), 2);
        assert!(message.contains("(element 3)"));
        assert!(message.contains("(element 5)"));
    });
}

#[cfg(not(miri))]
#[test]
fn regexset_optional_and_list_inputs_use_null_for_absence() {
    with_r_thread(|| {
        let absent = Option::<RegexSet>::try_from_sexp(SEXP::nil()).unwrap();
        assert!(absent.is_none());
        let missing = Preserved::new(vec![None::<&str>]);
        assert!(Option::<RegexSet>::try_from_sexp(missing.as_sexp()).is_err());

        let input = Preserved::new((vec!["^a", "z$"], ()));
        let sets = Vec::<Option<RegexSet>>::try_from_sexp(input.as_sexp()).unwrap();
        assert_eq!(regexset_matches(sets[0].as_ref().unwrap(), "az"), [1, 2]);
        assert!(sets[1].is_none());
        assert!(Vec::<RegexSet>::try_from_sexp(input.as_sexp()).is_err());
    });
}

#[test]
fn rregexops_replace() {
    let re = Regex::new(r"[0-9]+").unwrap();
    assert_eq!(re.replace_first("abc123def456", "X"), "abcXdef456");
    assert_eq!(re.replace_all("abc123def456", "X"), "abcXdefX");
}

#[test]
fn rregexops_find() {
    let re = Regex::new(r"[0-9]+").unwrap();
    assert_eq!(RRegexOps::find(&re, "abc123def"), Some("123".to_string()));
    assert_eq!(RRegexOps::find(&re, "no digits"), None);
    assert_eq!(RRegexOps::find_all(&re, "a1b2c3"), vec!["1", "2", "3"]);
}

#[test]
fn rregexops_split() {
    let re = Regex::new(r"[[:space:]]+").unwrap();
    assert_eq!(
        RRegexOps::split(&re, "hello world  test"),
        vec!["hello", "world", "test"]
    );
}

#[test]
fn rregexops_match() {
    let re = Regex::new(r"[0-9]+").unwrap();
    assert!(RRegexOps::is_match(&re, "has123numbers"));
    assert!(!RRegexOps::is_match(&re, "no numbers"));
}

#[test]
fn rcapturegroups_basic() {
    let re = Regex::new(r"([0-9]{4})-([0-9]{2})-([0-9]{2})").unwrap();
    let caps = CaptureGroups::capture(&re, "Date: 2024-01-15 here").unwrap();

    assert_eq!(caps.get(0), Some("2024-01-15".to_string())); // whole match
    assert_eq!(caps.get(1), Some("2024".to_string())); // year
    assert_eq!(caps.get(2), Some("01".to_string())); // month
    assert_eq!(caps.get(3), Some("15".to_string())); // day
    assert_eq!(caps.get(4), None); // out of bounds
    assert_eq!(caps.get(-1), None); // negative index
    assert_eq!(caps.len(), 4);
    assert!(!caps.is_empty());
}

#[test]
fn rcapturegroups_named() {
    let re = Regex::new(r"(?P<year>[0-9]{4})-(?P<month>[0-9]{2})-(?P<day>[0-9]{2})").unwrap();
    let caps = CaptureGroups::capture(&re, "2024-01-15").unwrap();

    assert_eq!(caps.get_named("year"), Some("2024".to_string()));
    assert_eq!(caps.get_named("month"), Some("01".to_string()));
    assert_eq!(caps.get_named("day"), Some("15".to_string()));
    assert_eq!(caps.get_named("nonexistent"), None);
}

#[test]
fn rcapturegroups_no_match() {
    let re = Regex::new(r"([0-9]+)").unwrap();
    let caps = CaptureGroups::capture(&re, "no digits");
    assert!(caps.is_none());
}

#[test]
fn rcapturegroups_all_groups() {
    let re = Regex::new(r"([a-zA-Z0-9_]+)@([a-zA-Z0-9_]+)\.([a-zA-Z0-9_]+)").unwrap();
    let caps = CaptureGroups::capture(&re, "test@example.com").unwrap();
    let all = caps.all_groups();
    assert_eq!(all.len(), 4);
    assert_eq!(all[0], Some("test@example.com".to_string()));
    assert_eq!(all[1], Some("test".to_string()));
    assert_eq!(all[2], Some("example".to_string()));
    assert_eq!(all[3], Some("com".to_string()));
}
