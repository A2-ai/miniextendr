//! OS strings and paths, optional and nested collections, and reference
//! counted strings.

use super::check;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

/// Same rows for the two owned types, which convert through `String`.
macro_rules! os_string_rows {
    ($checks:ident, $ty:ty) => {{
        let v = |s: &str| <$ty>::from(s);
        $checks.both("'dir/f\\u00e9.txt'", v("dir/f\u{e9}.txt"));
        $checks.both("''", v(""));
        // A bare value has no missing state: `NA` reads as the empty string.
        $checks.reads("NA_character_", &v(""));
        $checks.refuses::<$ty>("1L", "type mismatch: expected STRSXP, got INTSXP");
        $checks.refuses::<$ty>("c('a', 'b')", "length mismatch: expected 1, got 2");

        $checks.both("'a'", Some(v("a")));
        $checks.both::<Option<$ty>>("NA_character_", None);
        $checks.reads::<Option<$ty>>("NULL", &None);
        $checks.refuses::<Option<$ty>>("1L", "type mismatch: expected STRSXP, got INTSXP");

        $checks.both("c('a', 'b c')", vec![v("a"), v("b c")]);
        $checks.both::<Vec<$ty>>("character()", vec![]);
        $checks.reads("c('a', NA)", &vec![v("a"), v("")]);
        $checks.refuses::<Vec<$ty>>("1L", "type mismatch: expected STRSXP, got INTSXP");

        $checks.both("c('a', NA, '')", vec![Some(v("a")), None, Some(v(""))]);
        $checks.both::<Vec<Option<$ty>>>("character()", vec![]);
        $checks.refuses::<Vec<Option<$ty>>>("1L", "type mismatch: expected STRSXP, got INTSXP");
    }};
}

#[test]
fn os_strings_and_paths() {
    check(|c| {
        os_string_rows!(c, OsString);
        os_string_rows!(c, PathBuf);
        c.returns(OsStr::new("f\u{e9}"), "'f\\u00e9'");
        c.returns(OsStr::new(""), "''");
        c.returns(Path::new("a/b.txt"), "'a/b.txt'");
        c.returns(Path::new(""), "''");
    });
}

/// `NULL` is the missing state of an optional collection. An empty one stays
/// `Some`, and an element's `NA` is the inner type's business.
#[test]
fn optional_collections() {
    check(|c| {
        // An optional boxed slice only goes from Rust to R.
        c.returns(Some(Box::<[i32]>::from([1, i32::MIN, 3])), "c(1L, NA, 3L)");
        c.returns(Some(Box::<[i32]>::from([])), "integer()");
        c.returns(None::<Box<[i32]>>, "NULL");

        c.both("c(1L, 3L)", Some(BTreeSet::from([3, 1])));
        c.reads("c(3L, 1L, 3L)", &Some(BTreeSet::from([1, 3])));
        c.both("integer()", Some(BTreeSet::<i32>::new()));
        c.both::<Option<BTreeSet<i32>>>("NULL", None);
        c.refuses::<Option<BTreeSet<i32>>>("'a'", "type mismatch: expected INTSXP, got STRSXP");

        c.both("7L", Some(HashSet::from([7])));
        c.reads("c(3L, 1L, 3L)", &Some(HashSet::from([1, 3])));
        c.both("integer()", Some(HashSet::<i32>::new()));
        c.both::<Option<HashSet<i32>>>("NULL", None);
        c.refuses::<Option<HashSet<i32>>>("'a'", "type mismatch: expected INTSXP, got STRSXP");
    });
}

/// Rows for a string-keyed map type: bare, optional and in a list.
macro_rules! map_rows {
    ($checks:ident, $map:ident) => {{
        type Map = $map<String, i32>;
        let one = || Map::from([("a".to_string(), 1)]);
        let two = || Map::from([("a".to_string(), 1), ("b".to_string(), 2)]);

        $checks.both("list(a = 1L)", Some(one()));
        $checks.reads("list(b = 2L, a = 1L)", &Some(two()));
        $checks.reads("list()", &Some(Map::new()));
        $checks.both::<Option<Map>>("NULL", None);
        $checks.refuses::<Option<Map>>("list(a = 1L, a = 2L)", "duplicate name in list: \"a\"");

        $checks.both("list(list(a = 1L), list(a = 1L))", vec![one(), one()]);
        $checks.reads(
            "list(list(b = 2L, a = 1L), list())",
            &vec![two(), Map::new()],
        );
        $checks.both::<Vec<Map>>("list()", vec![]);
        $checks.refuses::<Vec<Map>>("1L", "type mismatch: expected VECSXP, got INTSXP");

        $checks.refuses::<Vec<Map>>(
            "list(list(a = 1L, a = 2L))",
            "duplicate name in list: \"a\"",
        );

        $checks.returns(vec![Some(one()), None], "list(list(a = 1L), NULL)");
        $checks.returns(Vec::<Option<Map>>::new(), "list()");
    }};
}

#[test]
fn optional_and_nested_maps() {
    check(|c| {
        map_rows!(c, HashMap);
        map_rows!(c, BTreeMap);
        // A BTreeMap returns its entries in key order.
        c.returns(
            Some(BTreeMap::from([("b".to_string(), 2), ("a".to_string(), 1)])),
            "list(a = 1L, b = 2L)",
        );
    });
}

/// A list of sets only goes from Rust to R.
#[test]
fn lists_of_sets() {
    check(|c| {
        c.returns(
            vec![BTreeSet::from([2, 1]), BTreeSet::new()],
            "list(1:2, integer())",
        );
        c.returns(
            vec![HashSet::from([2]), HashSet::new()],
            "list(2L, integer())",
        );
        c.returns(Vec::<BTreeSet<i32>>::new(), "list()");
        c.returns(Vec::<HashSet<i32>>::new(), "list()");
        c.returns(vec![Some(BTreeSet::from([2, 1])), None], "list(1:2, NULL)");
        c.returns(vec![Some(HashSet::from([2])), None], "list(2L, NULL)");
    });
}

/// The rows `owned_str.rs` leaves out: a present optional string on its way
/// to R, and the empty vector.
macro_rules! owned_str_rows {
    ($checks:ident, $ty:ty) => {{
        $checks.both("'a'", Some(<$ty>::from("a")));
        $checks.both::<Vec<$ty>>("character()", vec![]);
        $checks.both::<Vec<Option<$ty>>>("character()", vec![]);
    }};
}

#[test]
fn owned_strs() {
    check(|c| {
        owned_str_rows!(c, Box<str>);
        owned_str_rows!(c, Rc<str>);
        owned_str_rows!(c, Arc<str>);
    });
}

/// Borrowed and fixed-size runs of strings only go from Rust to R.
#[test]
fn string_slices_and_arrays() {
    check(|c| {
        let strings = ["a".to_string(), String::new()];
        c.returns(&strings[..], "c('a', '')");
        c.returns(&strings[..0], "character()");
        c.returns(strings, "c('a', '')");
    });
}

#[test]
fn boxed_slices_of_options() {
    check(|c| {
        c.both(
            "c(1L, NA)",
            Box::from([Some(1), None]) as Box<[Option<i32>]>,
        );
        c.both(
            "c('a', NA)",
            Box::from([Some("a".to_string()), None]) as Box<[Option<String>]>,
        );
        c.both("double()", Box::from([]) as Box<[Option<f64>]>);
        c.refuses::<Box<[Option<i32>]>>("'a'", "type mismatch: expected INTSXP, got STRSXP");
    });
}
