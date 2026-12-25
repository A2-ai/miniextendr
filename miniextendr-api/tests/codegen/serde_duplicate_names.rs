//! A list read as a map must not lose an element to another of the same name.
#![cfg(feature = "serde")]

use crate::r_test_utils;

use std::collections::{BTreeMap, HashMap};
use std::fmt::Debug;

use miniextendr_api::OwnedProtect;
use miniextendr_api::expression::r_eval_str_global;
use miniextendr_api::serde::from_r;
use serde::Deserialize;
use serde::de::{DeserializeOwned, IgnoredAny};

fn read<T: DeserializeOwned>(src: &str) -> Result<T, String> {
    let value = unsafe {
        OwnedProtect::new(r_eval_str_global(src).unwrap_or_else(|e| panic!("`{src}` failed: {e}")))
    };
    from_r(value.get()).map_err(|e| e.to_string())
}

fn map<V: Copy>(entries: &[(&str, V)]) -> BTreeMap<String, V> {
    entries.iter().map(|&(k, v)| (k.to_owned(), v)).collect()
}

/// `src` is refused with `message` as each kind of map.
fn refused(src: &str, message: &str) {
    fn check<T: DeserializeOwned + Debug>(src: &str, message: &str) {
        assert_eq!(
            read::<T>(src).unwrap_err(),
            message,
            "{src} as {}",
            std::any::type_name::<T>()
        );
    }
    check::<HashMap<String, f64>>(src, message);
    check::<BTreeMap<String, f64>>(src, message);
    #[cfg(feature = "serde_json")]
    check::<serde_json::Value>(src, message);
    #[cfg(feature = "serde_json")]
    check::<serde_json::Map<String, serde_json::Value>>(src, message);
}

#[test]
fn a_map_names_every_repeated_name_once() {
    r_test_utils::with_r_thread(|| {
        refused("list(x = 1, x = 2)", "duplicate name 'x'");
        refused(
            "list(b = 1, a = 2, b = 3, c = 4, a = 5, b = 6)",
            "duplicate names 'b', 'a'",
        );
        refused(
            "setNames(list(1, 2), c('\\u00e5', '\\u00e5'))",
            "duplicate name '\u{e5}'",
        );
        refused(
            "setNames(as.list(1:24), rep(letters[1:12], 2))",
            "duplicate names 'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j'; and 2 more",
        );
        // Nested, in a map of maps.
        assert_eq!(
            read::<HashMap<String, HashMap<String, f64>>>("list(p = list(x = 1, x = 2))"),
            Err("duplicate name 'x'".into())
        );
    });
}

/// As the JSON adapter names them: `""` is a key, `NA` is `V` plus its
/// position.
#[test]
fn missing_names() {
    r_test_utils::with_r_thread(|| {
        assert_eq!(read("list(1, b = 2)"), Ok(map(&[("", 1.0), ("b", 2.0)])));
        assert_eq!(
            read("setNames(list(1, 2), c('a', NA))"),
            Ok(map(&[("a", 1.0), ("V2", 2.0)]))
        );
        assert_eq!(
            read("setNames(list(1, 2), c(NA, 'NA'))"),
            Ok(map(&[("V1", 1.0), ("NA", 2.0)]))
        );
        refused("list(1, 2, a = 3)", "duplicate name ''");
        refused("setNames(list(1, 2), c('V2', NA))", "duplicate name 'V2'");
        assert_eq!(
            read::<BTreeMap<String, f64>>("structure(list(), names = character())"),
            Ok(BTreeMap::new())
        );
    });
}

#[derive(Deserialize, Debug, PartialEq)]
struct Point {
    x: f64,
}

#[derive(Deserialize, Debug, PartialEq)]
enum Shape {
    Dot { x: f64 },
}

#[derive(Deserialize, Debug, PartialEq)]
struct Open {
    x: f64,
    #[serde(flatten)]
    rest: BTreeMap<String, f64>,
}

/// A struct refuses a repeated field itself, and a repeated name it ignores
/// loses nothing.
#[test]
fn a_struct_ignores_repeated_names_that_are_not_fields() {
    r_test_utils::with_r_thread(|| {
        assert_eq!(read("list(x = 1, y = 2, y = 3)"), Ok(Point { x: 1.0 }));
        assert_eq!(
            read::<Point>("list(x = 1, x = 2)"),
            Err("duplicate field `x`".into())
        );
        // The value of an ignored name is not read at all.
        assert_eq!(
            read("list(x = 1, y = list(a = 1, a = 2))"),
            Ok(Point { x: 1.0 })
        );
        assert!(read::<IgnoredAny>("list(a = 1, a = 2)").is_ok());

        assert_eq!(
            read("list(Dot = list(x = 1, y = 2, y = 3))"),
            Ok(Shape::Dot { x: 1.0 })
        );
        assert_eq!(
            read::<Shape>("list(Dot = list(x = 1, x = 2))"),
            Err("duplicate field `x`".into())
        );

        // A flattened map takes every other name, so it reads as a map.
        assert_eq!(
            read("list(x = 1, y = 2)"),
            Ok(Open {
                x: 1.0,
                rest: map(&[("y", 2.0)])
            })
        );
        assert_eq!(
            read::<Open>("list(x = 1, y = 2, y = 3)"),
            Err("duplicate name 'y'".into())
        );
    });
}
