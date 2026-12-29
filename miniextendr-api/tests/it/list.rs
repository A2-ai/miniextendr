//! Integration tests for List wrapper and IntoList/TryFromList derives.

use crate::r_test_utils;

use miniextendr_api::from_r::{SexpLengthError, TryFromSexp};
use miniextendr_api::into_r::IntoR;
use miniextendr_api::list::{IntoList as _, List};
use miniextendr_api::prelude::SexpExt;

#[derive(Clone, miniextendr_api::IntoList, miniextendr_api::DataFrameRow)]
pub struct ListRow {
    #[dataframe(as_list)]
    cell: List,
    #[dataframe(as_list)]
    optional: Option<List>,
}

#[test]
fn list_cells_keep_identity_and_distinguish_empty_from_null() {
    use miniextendr_api::dataframe::IntoDataFrame;
    use miniextendr_api::expression::r_eval_str_global;
    use miniextendr_api::{ListMut, OwnedProtect, SEXP};

    r_test_utils::with_r_thread(|| {
        struct Restore;
        impl Drop for Restore {
            fn drop(&mut self) {
                r_eval_str_global("gctorture(FALSE)").unwrap();
            }
        }
        r_eval_str_global("gctorture(TRUE)").unwrap();
        let restore = Restore;
        let named = unsafe { OwnedProtect::new(miniextendr_api::list!(n = 1i32).as_sexp()) };
        let empty = unsafe { OwnedProtect::new(Vec::<List>::new().into_sexp()) };
        let cell = List::try_from_sexp(named.get()).unwrap();
        let present = ListMut::try_from_sexp(empty.get()).unwrap().into_list();
        assert_eq!(present.as_sexp(), empty.get());
        let frame = vec![
            ListRow {
                cell,
                optional: Some(present),
            },
            ListRow {
                cell,
                optional: None,
            },
        ]
        .into_dataframe()
        .unwrap();
        let cells = frame.column::<List>("cell").unwrap().unwrap();
        let optional = frame.column::<List>("optional").unwrap().unwrap();
        assert_eq!(cells.get(0), Some(named.get()));
        assert_eq!(cells.get(1), Some(named.get()));
        assert_eq!(optional.get(0), Some(empty.get()));
        assert_eq!(optional.get(1), Some(SEXP::nil()));
        let zero = Vec::<ListRow>::new().into_dataframe().unwrap();
        assert_eq!(zero.column::<List>("cell").unwrap().unwrap().len(), 0);
        drop(restore);
        let rows = vec![
            ListRow {
                cell,
                optional: Some(present)
            };
            5_000
        ];
        miniextendr_api::protect_headroom::with_protect_headroom(1_000, || {
            let large = rows.into_dataframe().unwrap();
            assert_eq!(
                large.column::<List>("cell").unwrap().unwrap().get(4_999),
                Some(named.get())
            );
        });
    });
}

// region: Generated fixed-width lists (#2330)

#[test]
fn generated_attributes_are_independent_even_when_mutated_in_place() {
    use miniextendr_api::{Preserved, SEXP};

    #[derive(miniextendr_api::IntoList)]
    #[into_list(class = ["Δ", "record"])]
    struct Row<T> {
        __mx_builder: T,
        r#type: bool,
    }

    r_test_utils::with_r_thread(|| {
        let row = || {
            Preserved::new(
                Row {
                    __mx_builder: 1,
                    r#type: true,
                }
                .into_list(),
            )
        };
        let mixed = || Preserved::new(miniextendr_api::list!("α" = 1, 2, "α" = 3, "" = 4));
        for (make, names, classes) in [
            (
                row as fn() -> Preserved,
                &["__mx_builder", "type"][..],
                &["Δ", "record"][..],
            ),
            (mixed, &["α", "", "α", ""][..], &[][..]),
        ] {
            let first = make();
            let second = make();
            first.get_names().set_string_elt(0, SEXP::charsxp("edited"));
            if !classes.is_empty() {
                first.get_class().set_string_elt(0, SEXP::charsxp("edited"));
            }
            assert_eq!(first.get_names().string_elt_str(0), Some("edited"));
            for untouched in [second, make()] {
                assert_eq!(
                    Vec::<String>::try_from_sexp(untouched.get_names()).unwrap(),
                    names
                );
                if classes.is_empty() {
                    assert!(untouched.get_class().is_nil());
                } else {
                    assert_eq!(
                        Vec::<String>::try_from_sexp(untouched.get_class()).unwrap(),
                        classes
                    );
                }
            }
        }
    });
}

#[test]
fn generated_lists_preserve_empty_names_and_skipped_field_semantics() {
    #[derive(miniextendr_api::IntoList)]
    struct Empty {
        #[list(skip)]
        _skipped: (),
    }
    #[derive(miniextendr_api::IntoList)]
    struct Tuple(#[list(skip)] (), i32);
    #[derive(miniextendr_api::IntoList)]
    struct Unit;

    r_test_utils::with_r_thread(|| {
        let names = Empty { _skipped: () }.into_list().as_sexp().get_names();
        assert!(names.is_character());
        assert_eq!(names.xlength(), 0);
        let tuple = Tuple((), 42).into_list();
        assert!(tuple.as_sexp().get_names().is_nil());
        assert_eq!(tuple.get_index::<i32>(0).unwrap(), Some(42));
        assert!(Unit.into_list().as_sexp().get_names().is_nil());
        assert!(miniextendr_api::list!().as_sexp().get_names().is_nil());
    });
}

// endregion

/// The result of `list!` stays alive while it is held, also inside another.
#[test]
fn list_macro_keeps_its_list_alive() {
    use miniextendr_api::{Preserved, expression::r_eval_str_global};

    r_test_utils::with_r_thread(|| {
        let inner = miniextendr_api::list!(x = vec![1, 2], y = "kept");
        let held = miniextendr_api::list!(inner = inner, 3.5).set_class(&["held"]);
        r_eval_str_global("for (i in 1:50) list(i, character(100)); gc()").unwrap();
        let expected = "structure(list(inner = list(x = 1:2, y = 'kept'), 3.5), class = 'held')";
        let expected = Preserved::new(r_eval_str_global(expected).unwrap());
        assert!(bool::from(unsafe {
            miniextendr_api::sys::R_compute_identical(held.as_sexp(), expected.as_sexp(), 0)
        }));
    });
}

#[derive(Debug, PartialEq)]
struct Foo {
    a: i32,
    b: String,
}

impl miniextendr_api::list::IntoList for Foo {
    fn into_list(self) -> List {
        *miniextendr_api::list!(a = self.a, b = self.b)
    }
}

impl TryFrom<List> for Foo {
    type Error = (String, miniextendr_api::from_r::SexpError);

    fn try_from(list: List) -> Result<Self, Self::Error> {
        let expected = 2;
        let actual = list.len() as usize;
        if actual < expected {
            return Err((
                "__len__".to_string(),
                SexpLengthError { expected, actual }.into(),
            ));
        }

        let a = TryFromSexp::try_from_sexp(list.get(0).ok_or_else(|| {
            (
                "__len__".to_string(),
                SexpLengthError { expected, actual }.into(),
            )
        })?)
        .map_err(|e| ("a".to_string(), e))?;

        let b = TryFromSexp::try_from_sexp(list.get(1).ok_or_else(|| {
            (
                "__len__".to_string(),
                SexpLengthError { expected, actual }.into(),
            )
        })?)
        .map_err(|e| ("b".to_string(), e))?;

        Ok(Foo { a, b })
    }
}

fn names_as_vec(list: List) -> Vec<String> {
    let names = list.as_sexp().get_names();
    if names.is_nil() {
        return vec![];
    }
    let len = names.len();
    (0..len)
        .map(|i| {
            names
                .string_elt_str(i as miniextendr_api::R_xlen_t)
                .unwrap_or("")
                .to_string()
        })
        .collect()
}

#[test]
fn derive_into_list_and_back() {
    r_test_utils::with_r_thread(|| {
        let foo = Foo {
            a: 7,
            b: "hi".to_string(),
        };

        let list = foo.into_list();
        assert!(list.as_sexp().is_list());
        assert_eq!(list.as_sexp().xlength(), 2);
        assert_eq!(names_as_vec(list), vec!["a", "b"]);

        let roundtrip = Foo::try_from(list).unwrap();
        assert_eq!(
            roundtrip,
            Foo {
                a: 7,
                b: "hi".into()
            }
        );
    });
}

#[test]
fn try_from_list_reports_length() {
    r_test_utils::with_r_thread(|| {
        let short = [("a", 1i32)].into_iter().collect::<NamedList>();
        let err = Foo::try_from(short.as_list()).unwrap_err();
        assert_eq!(err.0, "__len__");
    });
}

#[test]
fn try_from_list_reports_field_name_on_type_error() {
    r_test_utils::with_r_thread(|| {
        // Make `a` the wrong type (string instead of int)
        let bad = [("a", "oops"), ("b", "ok")]
            .into_iter()
            .collect::<NamedList>();
        let err = Foo::try_from(bad.as_list()).unwrap_err();
        assert_eq!(err.0, "a");
    });
}

#[test]
fn empty_named_list_preserves_names_attribute() {
    r_test_utils::with_r_thread(|| {
        let named = NamedList::default();
        let list = named.as_list();
        assert!(list.as_sexp().is_list(), "should be VECSXP");
        assert_eq!(list.as_sexp().xlength(), 0, "should have length 0");
        let names = list.as_sexp().get_names();
        assert!(names.is_character(), "names attribute should be STRSXP");
        assert_eq!(names.xlength(), 0, "names should have length 0");
    });
}

use miniextendr_api::ExternalPtr;

#[derive(ExternalPtr, miniextendr_api::IntoList)]
struct Dual(i32);

#[test]
fn into_r_prefers_externalptr_over_list() {
    r_test_utils::with_r_thread(|| {
        let dual = Dual(10);
        let sexp = dual.into_sexp();
        assert!(sexp.is_external_ptr());
    });
}

#[derive(miniextendr_api::IntoList, miniextendr_api::PreferList)]
struct ListFirst {
    a: i32,
}

#[test]
fn prefer_list_changes_intor() {
    r_test_utils::with_r_thread(|| {
        let lf = ListFirst { a: 5 };
        let sexp = lf.into_sexp();
        assert!(sexp.is_list());
    });
}

/// `get_named` / `get_index` take any type whose `TryFromSexp` error converts to
/// `SexpError`, so a nested list is fetched as `List` directly (its error is
/// `SexpTypeError`). Regression test for the bound relaxed in #865; surfaced
/// again while building a nested-config walker downstream.
#[test]
fn get_named_fetches_nested_list() {
    r_test_utils::with_r_thread(|| {
        let outer = miniextendr_api::list!(
            inner = [("b", 1i32)].into_iter().collect::<NamedList>(),
            n = 2i32
        );

        let fetched: List = outer
            .get_named("inner")
            .unwrap()
            .expect("nested list element is fetched as List");
        assert_eq!(fetched.len(), 1);
        assert_eq!(fetched.get_named::<i32>("b").unwrap(), Some(1));

        // Same relaxation on the positional accessor.
        assert_eq!(
            outer.get_index::<List>(0).unwrap().map(|l| l.len()),
            Some(1)
        );

        // An element that is not a list is an error, and only an absent one is
        // `None`.
        let err = outer.get_named::<List>("n").unwrap_err();
        assert_eq!(err.r_reason(true), "entry 'n': expected list, got integer");
        // Returned to R as it is or through `RError`, the message says it once.
        assert_eq!(err.to_string(), "entry 'n': expected list, got integer");
        let err = miniextendr_api::condition::RError::from(err);
        assert_eq!(err.message_str(), "entry 'n': expected list, got integer");
        let err = outer.get_index::<List>(1).unwrap_err();
        assert_eq!(err.r_reason(true), "expected list, got integer (element 2)");
        assert!(outer.get_named::<List>("missing").unwrap().is_none());
        assert!(outer.get_index::<List>(2).unwrap().is_none());

        // `NamedList` looks up by the same rules.
        let named = NamedList::try_from(outer).expect("list has names");
        let err = named.get::<List>("n").unwrap_err();
        assert_eq!(err.r_reason(true), "entry 'n': expected list, got integer");
        assert!(named.get::<List>("missing").unwrap().is_none());
        assert_eq!(named.get_index::<i32>(1).unwrap(), Some(2));
        assert!(named.get_index::<List>(1).is_err());
    });
}

// region: Repeated names (#1754)

use miniextendr_api::from_r::SexpError;
use miniextendr_api::gc_protect::OwnedProtect;
use miniextendr_api::list::NamedList;

/// Evaluate R source that yields a list, protected for the test's duration.
fn r_list(code: &str) -> (OwnedProtect, List) {
    let sexp = miniextendr_api::r_str!(code).expect("R code evaluates");
    let guard = unsafe { OwnedProtect::new(sexp) };
    let list = List::try_from_sexp(guard.get()).expect("a list converts to List");
    (guard, list)
}

/// A field-reading struct for the `#[derive(TryFromList)]` checks below.
#[derive(Debug, PartialEq, miniextendr_api::TryFromList)]
struct Picked {
    x: f64,
    y: Option<f64>,
    #[list(skip)]
    skipped: i32,
}

#[test]
fn list_accepts_repeated_names() {
    r_test_utils::with_r_thread(|| {
        let (_g, list) = r_list("list(a = 1, a = 2)");
        assert_eq!(list.len(), 2);

        // A non-list is still a type error.
        let sexp = miniextendr_api::r_str!("1:3").unwrap();
        let err = List::try_from_sexp(sexp).unwrap_err();
        assert_eq!(err.expected, miniextendr_api::SEXPTYPE::VECSXP);
        assert_eq!(err.actual, miniextendr_api::SEXPTYPE::INTSXP);
    });
}

/// A pairlist is refused, not coerced (#1866): the coerced copy would be an
/// object nothing roots. `Option<List>` and `NamedList` read through `List`
/// and refuse it the same way.
#[test]
fn list_refuses_pairlist() {
    use miniextendr_api::SEXPTYPE::{LISTSXP, VECSXP};

    r_test_utils::with_r_thread(|| {
        for code in ["pairlist(a = 1, a = 2)", "formals(function(a, b) NULL)"] {
            let sexp = miniextendr_api::r_str!(code).expect("R code evaluates");
            let guard = unsafe { OwnedProtect::new(sexp) };

            let err = List::try_from_sexp(guard.get()).unwrap_err();
            assert_eq!((err.expected, err.actual), (VECSXP, LISTSXP), "{code}");

            for err in [
                <Option<List>>::try_from_sexp(guard.get()).err(),
                NamedList::try_from_sexp(guard.get()).err(),
            ] {
                match err {
                    Some(SexpError::Type(e)) => {
                        assert_eq!((e.expected, e.actual), (VECSXP, LISTSXP), "{code}")
                    }
                    other => panic!("{code}: expected a type error, got {other:?}"),
                }
            }
        }
    });
}

#[test]
fn get_named_returns_first_of_repeated_name() {
    r_test_utils::with_r_thread(|| {
        let (_g, list) = r_list("list(a = 1, b = 2, a = 3)");
        assert_eq!(list.get_named::<f64>("a").unwrap(), Some(1.0));
        assert_eq!(
            list.get_named_sexp("a").and_then(|s| s.as_real()),
            Some(1.0)
        );
        assert_eq!(list.get_named::<f64>("b").unwrap(), Some(2.0));
        assert_eq!(list.get_named::<f64>("c").unwrap(), None);
    });
}

#[test]
fn list_readers_report_all_invalid_positions() {
    use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

    r_test_utils::with_r_thread(|| {
        let (_root, list) = r_list("list(a = TRUE, b = 2L, c = TRUE, d = NA_integer_)");
        for error in [
            Vec::<i32>::try_from(list).unwrap_err(),
            HashSet::<i32>::try_from(list).unwrap_err(),
            BTreeSet::<i32>::try_from(list).unwrap_err(),
            HashMap::<String, i32>::try_from(list).unwrap_err(),
            BTreeMap::<String, i32>::try_from(list).unwrap_err(),
        ] {
            let message = error.to_string();
            assert!(message.contains("elements 1, 3"), "{message}");
            assert!(message.contains("element 4"), "{message}");
        }
    });
}

#[test]
fn standard_list_conversions_keep_vector_order_and_set_semantics() {
    use std::collections::{BTreeSet, HashSet};

    r_test_utils::with_r_thread(|| {
        let (_root, list) = r_list("list(3L, 1L, 3L, 2L)");
        let values: Vec<i32> = list.try_into().unwrap();
        let hashed: HashSet<i32> = list.try_into().unwrap();
        let ordered: BTreeSet<i32> = list.try_into().unwrap();
        assert_eq!(values, [3, 1, 3, 2]);
        assert_eq!(hashed, HashSet::from([1, 2, 3]));
        assert_eq!(ordered, BTreeSet::from([1, 2, 3]));
        let order: Vec<_> = hashed.iter().copied().collect();
        let hash_list = unsafe { OwnedProtect::new(hashed.into_list().as_sexp()) };
        let tree_list = unsafe { OwnedProtect::new(ordered.into_list().as_sexp()) };
        for (root, expected) in [(hash_list, order), (tree_list, vec![1, 2, 3])] {
            let list = List::try_from_sexp(root.get()).unwrap();
            assert_eq!(Vec::<i32>::try_from(list).unwrap(), expected);
        }
    });
}

#[test]
fn impossible_list_lengths_raise_a_condition_before_allocation() {
    use miniextendr_api::{
        BuiltList, ListAccumulator, NamedListBuilder, condition::catch_condition,
    };

    r_test_utils::with_r_thread(|| {
        for build in [
            || {
                let _ = vec![(); usize::MAX].into_list();
            },
            || {
                let _ = std::iter::repeat_n((), usize::MAX).collect::<BuiltList>();
            },
            || {
                let _ = NamedListBuilder::with_capacity(usize::MAX);
            },
            || {
                let _ = ListAccumulator::named(usize::MAX);
            },
            || {
                // What the list! macro calls with its item count.
                let _ = BuiltList::generated(usize::MAX, Some(1i32.into_sexp()));
            },
        ] {
            let error = catch_condition(build).unwrap_err();
            assert!(error.message.contains("overflows R vector capacity"));
        }
    });
}

#[test]
fn map_keys_include_positional_names_when_checking_duplicates() {
    use std::collections::{BTreeMap, HashMap};

    r_test_utils::with_r_thread(|| {
        for (names, repeated) in [("c(NA, '0')", "0"), ("c('1', NA)", "1")] {
            let (_root, list) = r_list(&format!("setNames(list(1L, 2L), {names})"));
            let hash = HashMap::<String, i32>::try_from(list);
            let tree = BTreeMap::<String, i32>::try_from(list);
            for result in [hash.map(|m| m.len()), tree.map(|m| m.len())] {
                assert!(
                    matches!(&result, Err(SexpError::DuplicateName(k)) if k == repeated),
                    "{names}: {result:?}"
                );
            }
        }

        let (_root, list) = r_list("setNames(list(1L, 2L, 3L), c('', '', NA))");
        let hash = HashMap::<String, i32>::try_from(list).unwrap();
        let tree = BTreeMap::<String, i32>::try_from(list).unwrap();
        for (key, value) in [("", 2), ("2", 3)] {
            assert_eq!(hash.get(key), Some(&value));
            assert_eq!(tree.get(key), Some(&value));
        }
    });
}

#[test]
fn first_duplicate_name_cases() {
    r_test_utils::with_r_thread(|| {
        let dup = |code: &str| {
            let (_g, list) = r_list(code);
            list.first_duplicate_name()
        };
        assert_eq!(dup("list(a = 1, b = 2)"), None);
        assert_eq!(dup("list(a = 1, a = 2)"), Some("a".to_string()));
        // The first name to repeat, not the first name that has a repeat.
        assert_eq!(
            dup("list(a = 1, b = 2, b = 3, a = 4)"),
            Some("b".to_string())
        );
        // Unnamed and empty lists have no names to repeat.
        assert_eq!(dup("list(1, 2)"), None);
        assert_eq!(dup("list()"), None);
        // NA and empty names are skipped, however many there are.
        assert_eq!(
            dup(r#"setNames(list(1, 2, 3, 4, 5), c(NA, NA, "", "", "a"))"#),
            None
        );
        assert_eq!(
            dup(r#"setNames(list(1, 2, 3, 4), c(NA, "", "a", "a"))"#),
            Some("a".to_string())
        );
    });
}

#[test]
fn collected_lists_keep_children_alive_and_distinguish_tuples_from_names() {
    use miniextendr_api::{BuiltList, sys};

    r_test_utils::with_r_thread(|| {
        let pairs = [("a", 11), ("", 22), ("a", 33)];
        let values: BuiltList = pairs.into_iter().collect();
        let named: NamedList = pairs.into_iter().filter(|_| true).collect();
        unsafe { sys::R_gc() };
        assert!(values.names().is_none());
        let tuple: List = values.get_index(0).unwrap().unwrap();
        assert_eq!(tuple.get_index::<String>(0).unwrap().as_deref(), Some("a"));
        assert_eq!(tuple.get_index::<i32>(1).unwrap(), Some(11));
        assert_eq!(named.get_index::<i32>(1).unwrap(), Some(22));
        assert_eq!(named.get::<i32>("a").unwrap(), Some(11));
        assert!(!named.contains(""));
        assert_eq!(named.named_len(), 1);
        let original = named.as_list().as_sexp();
        let built = BuiltList::from(named);
        unsafe { sys::R_gc() };
        assert_eq!(built.as_sexp(), original);
        assert_eq!(built.get_index::<i32>(2).unwrap(), Some(33));
        assert_eq!(built.first_duplicate_name().as_deref(), Some("a"));
        let named: NamedList = built.try_into().unwrap();
        assert_eq!(named.as_list().as_sexp(), original);
        assert_eq!(named.get::<i32>("a").unwrap(), Some(11));
        assert!(NamedList::try_from(values).is_err());
    });
}

#[test]
fn named_list_first_occurrence_wins() {
    r_test_utils::with_r_thread(|| {
        let (_g, list) = r_list(r#"setNames(list(1, 2, 3, 4), c("a", "b", "a", ""))"#);
        let named = NamedList::try_from(list).expect("list has names");
        assert_eq!(named.get::<f64>("a").unwrap(), Some(1.0));
        assert_eq!(named.get_raw("a").and_then(|s| s.as_real()), Some(1.0));
        assert_eq!(named.named_len(), 2);
        assert_eq!(named.len(), 4);
    });
}

#[test]
fn derive_try_from_list_refuses_repeated_field_name() {
    r_test_utils::with_r_thread(|| {
        let (_g, list) = r_list("list(x = 1, x = 2)");
        match Picked::try_from(list) {
            Err(SexpError::DuplicateName(name)) => assert_eq!(name, "x"),
            other => panic!("expected DuplicateName(\"x\"), got {other:?}"),
        }

        // A field name repeated later, with other names in between.
        let (_g, list) = r_list("list(y = 0, x = 1, z = 2, y = 3)");
        match Picked::try_from(list) {
            Err(SexpError::DuplicateName(name)) => assert_eq!(name, "y"),
            other => panic!("expected DuplicateName(\"y\"), got {other:?}"),
        }
    });
}

#[test]
fn derive_try_from_list_ignores_other_repeated_names() {
    r_test_utils::with_r_thread(|| {
        let expected = Picked {
            x: 1.0,
            y: None,
            skipped: 0,
        };

        // A repeated name that is not a field. (`y` is an `Option` field: it
        // must be present, and `NULL` reads as `None`.)
        let (_g, list) = r_list("list(x = 1, y = NULL, extra = 2, extra = 3)");
        assert_eq!(Picked::try_from(list).unwrap(), expected);

        // A repeated name that matches a skipped field is not read either.
        let (_g, list) = r_list("list(skipped = 5, x = 1, y = NULL, skipped = 6)");
        assert_eq!(Picked::try_from(list).unwrap(), expected);

        // Fields are found wherever they are, with NA names in between.
        let (_g, list) = r_list(r#"setNames(list(9, 2, 1), c(NA, "y", "x"))"#);
        assert_eq!(
            Picked::try_from(list).unwrap(),
            Picked {
                x: 1.0,
                y: Some(2.0),
                skipped: 0,
            }
        );
    });
}

#[miniextendr_api::miniextendr(list)]
#[derive(Debug, PartialEq)]
struct Envelope<T> {
    value: T,
    #[list(skip)]
    cached: usize,
}

#[miniextendr_api::miniextendr(prefer = "list")]
#[derive(Debug, PartialEq)]
struct TupleValue(String, #[list(skip)] i32, Vec<f64>);

#[test]
fn list_mode_reads_nested_generic_and_positional_fields() {
    r_test_utils::with_r_thread(|| {
        let (_root, list) = r_list(r#"list(cached = 3L, value = list("a", c(1, 2)))"#);
        let mut item = Envelope::<TupleValue>::try_from_sexp(list.as_sexp()).unwrap();
        assert_eq!(item, Envelope::try_from(list).unwrap());
        assert_eq!(item.cached, 0);
        assert_eq!(item.value, TupleValue("a".into(), 0, vec![1.0, 2.0]));
        item.value.2[0] = 9.0;
        let output = unsafe { miniextendr_api::OwnedProtect::new(item.into_sexp()) };
        assert_eq!(output.get().len(), 1);
        let changed = Envelope::<TupleValue>::try_from_sexp(output.get()).unwrap();
        assert_eq!(changed.value.2, [9.0, 2.0]);
        let original = Envelope::<TupleValue>::try_from_sexp(list.as_sexp()).unwrap();
        assert_eq!(original.value.2, [1.0, 2.0]);
    });
}

#[test]
fn list_mode_keeps_the_same_lazy_child_after_the_input_drops() {
    use miniextendr_api::{RVector, sys};
    use std::{cell::Cell, rc::Rc};

    r_test_utils::with_r_thread(|| {
        let reads = Rc::new(Cell::new(0));
        let count = reads.clone();
        let child = RVector::<i32>::indexed_fn(1_000_000, move |i| {
            count.set(count.get() + 1);
            i32::try_from(i).unwrap()
        })
        .unwrap();
        let original = child.as_sexp();
        let input = unsafe { OwnedProtect::new(miniextendr_api::list!(value = child).as_sexp()) };
        let item = Envelope::<RVector<i32>>::try_from_sexp(input.get()).unwrap();
        drop(input);
        unsafe { sys::R_gc() };
        assert_eq!(item.value.as_sexp(), original);
        let output = unsafe { OwnedProtect::new(item.into_sexp()) };
        unsafe { sys::R_gc() };
        assert_eq!(output.get().vector_elt(0), original);
        assert_eq!(reads.get(), 0);
        assert_eq!(output.get().vector_elt(0).integer_elt(999_999), 999_999);
        assert_eq!(reads.get(), 1);
        assert!(unsafe { sys::DATAPTR_OR_NULL(original) }.is_null());
    });
}

#[test]
fn list_mode_and_explicit_reads_have_identical_errors() {
    r_test_utils::with_r_thread(|| {
        for input in [
            "list()",
            "list(value=1, value=2)",
            "list(value=list())",
            "list(value=list(1,2))",
        ] {
            let (_root, list) = r_list(input);
            let direct = Envelope::<TupleValue>::try_from_sexp(list.as_sexp()).unwrap_err();
            let explicit = Envelope::<TupleValue>::try_from(list).unwrap_err();
            assert_eq!(direct.to_string(), explicit.to_string(), "{input}");
        }
    });
}

// These are also the names of the reader's generated bindings.
#[miniextendr_api::miniextendr(list)]
#[derive(Debug, PartialEq)]
struct WithListField {
    list: Vec<f64>,
    __mx_list: i32,
    __mx_positions: i32,
    y: f64,
}

#[test]
fn derive_try_from_list_field_named_list() {
    r_test_utils::with_r_thread(|| {
        let (_g, list) =
            r_list("list(list = c(1, 2), `__mx_list` = 7L, `__mx_positions` = 8L, y = 3)");
        let expected = WithListField {
            list: vec![1.0, 2.0],
            __mx_list: 7,
            __mx_positions: 8,
            y: 3.0,
        };
        assert_eq!(WithListField::try_from(list).unwrap(), expected);
        assert_eq!(
            WithListField::try_from_sexp(list.as_sexp()).unwrap(),
            expected
        );
    });
}

#[test]
fn derive_try_from_list_missing_and_wrong_type() {
    r_test_utils::with_r_thread(|| {
        // An unnamed list has no field names.
        let (_g, list) = r_list("list(1, 2)");
        match Picked::try_from(list) {
            Err(SexpError::MissingField(name)) => assert_eq!(name, "x"),
            other => panic!("expected MissingField(\"x\"), got {other:?}"),
        }

        // A present field of the wrong type reports its conversion error, with
        // the field's name.
        for (code, reason) in [
            (
                r#"list(x = "one")"#,
                "entry 'x': expected numeric, got character",
            ),
            (
                r#"list(x = 1, y = "two")"#,
                "entry 'y': expected numeric, got character",
            ),
            ("list(x = NULL)", "entry 'x': expected numeric, got NULL"),
        ] {
            let (_g, list) = r_list(code);
            let err = Picked::try_from(list).unwrap_err();
            assert_eq!(err.r_reason(true), reason, "{code}");
        }
    });
}

/// An absent `Option` or `Nullable` field reads as `NULL` does, since
/// `x$field` is `NULL` there. Any other absent field stays an error.
#[test]
fn derive_try_from_list_absent_optional_fields_are_none() {
    use miniextendr_api::Nullable;

    #[derive(Debug, miniextendr_api::TryFromList)]
    struct Schedule {
        start: f64,
        every: Option<f64>,
        stops: Option<Vec<f64>>,
        label: Nullable<String>,
        nested: Option<List>,
    }

    r_test_utils::with_r_thread(|| {
        for code in [
            "list(start = 1)",
            "list(start = 1, every = NULL, stops = NULL, label = NULL, nested = NULL)",
        ] {
            let (_g, list) = r_list(code);
            let read = Schedule::try_from(list).unwrap();
            assert_eq!(read.start, 1.0, "{code}");
            assert!(read.every.is_none(), "{code}");
            assert!(read.stops.is_none(), "{code}");
            assert!(read.label.0.is_none(), "{code}");
            assert!(read.nested.is_none(), "{code}");
        }

        let (_g, list) = r_list("list(every = 2)");
        match Schedule::try_from(list) {
            Err(SexpError::MissingField(name)) => assert_eq!(name, "start"),
            other => panic!("expected MissingField(\"start\"), got {other:?}"),
        }
    });
}

// endregion

// region: Skipped fields (`#[list(skip)]`, `skip_read`, `skip_write`)

/// `(written, read, neither, both)`, positions counted per direction.
#[derive(Debug, PartialEq, miniextendr_api::IntoList, miniextendr_api::TryFromList)]
struct TupleDirections(
    #[list(skip_read)] bool,
    #[list(skip_write)] String,
    #[list(skip)] i32,
    f64,
);

#[test]
fn tuple_positions_count_the_fields_of_each_direction() {
    r_test_utils::with_r_thread(|| {
        let written = TupleDirections(true, "in".into(), 7, 2.5).into_list();
        let written = unsafe { OwnedProtect::new(written.as_sexp()) };
        let written = List::try_from_sexp(written.get()).unwrap();
        assert_eq!(written.len(), 2);
        assert_eq!(written.get_index::<bool>(0).unwrap(), Some(true));
        assert_eq!(written.get_index::<f64>(1).unwrap(), Some(2.5));

        let (_g, list) = r_list(r#"list("in", 2.5)"#);
        assert_eq!(
            TupleDirections::try_from(list).unwrap(),
            TupleDirections(false, "in".into(), 0, 2.5)
        );

        let (_g, list) = r_list(r#"list("in")"#);
        match TupleDirections::try_from(list) {
            Err(SexpError::Length(SexpLengthError { expected, actual })) => {
                assert_eq!((expected, actual), (2, 1))
            }
            other => panic!("expected a length error, got {other:?}"),
        }
    });
}

// endregion

// region: Struct classes (`#[into_list(class = ...)]`)

/// The strings of a character vector (`NA` reads as `""`).
fn strings(sexp: miniextendr_api::SEXP) -> Vec<String> {
    (0..sexp.xlength())
        .map(|i| sexp.string_elt_str(i).unwrap_or("").to_string())
        .collect()
}

#[derive(Debug, PartialEq, miniextendr_api::IntoList, miniextendr_api::TryFromList)]
#[into_list(class = ["mx_fit", "mx_result"])]
struct Fit {
    estimate: f64,
    #[list(skip)]
    scratch: i32,
}

#[derive(miniextendr_api::IntoList)]
#[into_list(class = "mx_pair")]
struct Pair(i32, String);

#[derive(miniextendr_api::IntoList, miniextendr_api::PreferList)]
#[into_list(class = "mx_unit")]
struct Marker;

#[test]
fn into_list_sets_exactly_the_given_classes() {
    r_test_utils::with_r_thread(|| {
        let list = Fit {
            estimate: 1.5,
            scratch: 9,
        }
        .into_list();
        assert_eq!(strings(list.as_sexp().get_class()), ["mx_fit", "mx_result"]);
        assert_eq!(names_as_vec(list), ["estimate"]);
        assert!(list.as_sexp().is_object(), "a classed list is an object");

        // A tuple struct keeps no names and still gets its class.
        let pair = Pair(1, "a".into()).into_list();
        assert_eq!(strings(pair.as_sexp().get_class()), ["mx_pair"]);
        assert!(pair.as_sexp().get_names().is_nil());

        // The class reaches `IntoR` through `PreferList`.
        let unit = Marker.into_sexp();
        assert!(unit.is_list());
        assert_eq!(unit.xlength(), 0);
        assert_eq!(strings(unit.get_class()), ["mx_unit"]);
    });
}

#[test]
fn null_names_remove_labels_like_r_without_touching_cells() {
    use miniextendr_api::{OwnedProtect, RVector, SEXP, expression::r_eval_str_global};

    r_test_utils::with_r_thread(|| {
        let eval = |s: &str| unsafe { OwnedProtect::new(r_eval_str_global(s).unwrap()) };
        for source in [
            "integer()",
            "list(a = 1, b = 2)",
            "pairlist(a = 1, b = 2)",
            "array(1:3, 3, dimnames = list(axis = NULL))",
            "array(1:3, 3, dimnames = list(axis = letters[1:3]))",
            "matrix(1:4, 2, dimnames = list(letters[1:2], NULL))",
        ] {
            let x = eval(source);
            let expected = eval(&format!("local({{x <- {source}; names(x) <- NULL; x}})"));
            x.get().set_names(SEXP::nil());
            assert!(x.get().is_identical(expected.get()), "{source}");
        }
        let lazy = RVector::<i32>::indexed_fn(100_000, |_| unreachable!()).unwrap();
        lazy.as_sexp().set_names(SEXP::nil());
        assert!(lazy.as_sexp().get_names().is_nil());
        let x = eval("1:3");
        x.get().set_names(eval("character()").get());
        assert!(
            x.get()
                .is_identical(eval("setNames(1:3, character())").get())
        );
    });
}

#[test]
fn null_shape_attributes_clear_only_the_requested_metadata() {
    use miniextendr_api::{OwnedProtect, SEXP, expression::r_eval_str_global};

    r_test_utils::with_r_thread(|| {
        let eval = |s: &str| unsafe { OwnedProtect::new(r_eval_str_global(s).unwrap()) };
        let source = "matrix(1:4, 2, dimnames = list(letters[1:2], NULL))";
        let x = eval(source);
        x.get().set_dimnames(SEXP::nil());
        assert!(x.get().is_identical(eval("matrix(1:4, 2)").get()));
        let y = eval(source);
        y.get().set_dim(SEXP::nil());
        y.get().set_dimnames(SEXP::nil());
        assert!(y.get().is_identical(eval("1:4").get()));
    });
}

#[test]
fn rejected_attribute_without_a_wrapper_leaves_r_usable() {
    r_test_utils::with_r_thread(|| {
        let panic = std::panic::catch_unwind(|| {
            miniextendr_api::NamedListBuilder::new()
                .into_list()
                .set_class(&["factor"]);
        })
        .unwrap_err();
        let message = miniextendr_api::unwind_protect::panic_payload_to_string(&*panic);
        assert!(message.contains("factor"), "{message}");

        let list = miniextendr_api::NamedListBuilder::new()
            .into_list()
            .set_class(&["mx_after_error"]);
        assert_eq!(strings(list.as_sexp().get_class()), ["mx_after_error"]);
    });
}

#[test]
fn try_from_list_ignores_the_class() {
    r_test_utils::with_r_thread(|| {
        let fit = Fit {
            estimate: 2.0,
            scratch: 3,
        };
        let back: Fit = fit.into_list().try_into().unwrap();
        assert_eq!(
            back,
            Fit {
                estimate: 2.0,
                scratch: 0
            }
        );

        // Any class, or none, reads the same way.
        for code in [
            "list(estimate = 4)",
            r#"structure(list(estimate = 4), class = "other")"#,
        ] {
            let (_g, list) = r_list(code);
            assert_eq!(Fit::try_from(list).unwrap().estimate, 4.0, "{code}");
        }
    });
}

// endregion

#[::miniextendr_api::miniextendr(dataframe(columns))]
struct Measurements {
    pub id: ::miniextendr_api::RVector<i32>,
    pub value: ::miniextendr_api::RVector<Option<f64>>,
    pub group: ::miniextendr_api::RVector<String>,
    pub flag: ::core::option::Option<::miniextendr_api::RVector<Option<bool>>>,
}

#[::miniextendr_api::miniextendr(dataframe(columns, exact))]
struct ExactColumns {
    pub id: ::miniextendr_api::RVector<i32>,
    pub group: ::core::option::Option<::miniextendr_api::RVector<String>>,
}

#[test]
fn typed_columns_visit_each_lazy_name_once_and_batch_independent_failures() {
    use miniextendr_api::{DataFrame, RVector, expression::r_eval_str_global};
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| {
        let frame = DataFrame::try_from_sexp(
            r_eval_str_global(
                "structure(list(a=1:2, b=1:3, c=1:3, d=1:3, e=1:3, f=1:3), class='data.frame', row.names=1:3)",
            )
            .unwrap()
        )
        .unwrap();
        let reads = Rc::new([const { Cell::new(0) }; 6]);
        let counts = reads.clone();
        let names = RVector::indexed_fn(6, move |i| {
            counts[i].set(counts[i].get() + 1);
            ["id", "other", "group", "id", "other", "id"][i].to_owned()
        })
        .unwrap();
        frame.as_sexp().set_names(names.as_sexp());
        let err = ExactColumns::try_from(&frame).err().unwrap().to_string();
        assert_eq!(reads.each_ref().map(Cell::get), [1; 6]);
        assert_eq!(err.matches("duplicate name").count(), 1, "{err}");
        for part in [
            r#"duplicate name in list: "id""#,
            r#"extra columns: ["other", "other"]"#,
            "`id`: expected 3 rows, got 2",
            "column `group`",
        ] {
            assert!(err.contains(part), "{err}");
        }
    });
}

#[test]
fn typed_columns_keep_lazy_fields_across_gc_and_return_them_in_order() {
    use miniextendr_api::{IntoDataFrame, NamedListBuilder, RVector, sys};
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| {
        let reads = Rc::new([const { Cell::new(0) }; 3]);
        let mut columns = NamedListBuilder::with_capacity(3);
        let count = reads.clone();
        columns.push(
            "group",
            RVector::indexed_fn(1_000_000, move |i| {
                count[2].set(count[2].get() + 1);
                i.to_string()
            })
            .unwrap(),
        );
        let count = reads.clone();
        columns.push(
            "id",
            RVector::indexed_fn(1_000_000, move |i| {
                count[0].set(count[0].get() + 1);
                i32::try_from(i).unwrap()
            })
            .unwrap(),
        );
        let count = reads.clone();
        columns.push(
            "value",
            RVector::indexed_fn(1_000_000, move |i| {
                count[1].set(count[1].get() + 1);
                (i % 2 == 0).then_some(2.0)
            })
            .unwrap(),
        );
        let frame = columns.into_data_frame().unwrap();
        let data = Measurements::try_from(&frame).unwrap();
        let original = [1, 2, 0].map(|i| frame.as_sexp().vector_elt(i));
        assert!(data.flag.is_none());
        drop(frame);
        unsafe { sys::R_gc() };
        assert_eq!(reads.each_ref().map(Cell::get), [0, 0, 0]);
        assert_eq!(data.value.get(999_999).unwrap(), None);
        assert_eq!(reads.each_ref().map(Cell::get), [0, 1, 0]);
        let output = data.into_dataframe().unwrap();
        assert_eq!(output.names().unwrap(), ["id", "value", "group"]);
        assert_eq!(output.nrow(), 1_000_000);
        assert_eq!(original, [0, 1, 2].map(|i| output.as_sexp().vector_elt(i)));
        assert_eq!(reads.each_ref().map(Cell::get), [0, 1, 0]);
    });
}

#[::miniextendr_api::miniextendr(dataframe(columns))]
#[derive(Default)]
struct OptionalColumns {
    pub __mx_empty_rows: ::core::option::Option<::miniextendr_api::RVector<i32>>,
    pub label: ::core::option::Option<::miniextendr_api::RVector<String>>,
}

#[::miniextendr_api::miniextendr(dataframe(columns))]
struct RequiredColumns {
    pub r#type: ::miniextendr_api::RVector<String>,
    pub valid: ::miniextendr_api::RVector<Option<bool>>,
}

#[test]
fn handwritten_try_from_reads_a_frame_without_a_derive() {
    use miniextendr_api::{DataFrame, DataFrameError, FromDataFrame};

    struct RowCount(usize);
    impl TryFrom<&DataFrame> for RowCount {
        type Error = DataFrameError;

        fn try_from(frame: &DataFrame) -> Result<Self, Self::Error> {
            Ok(Self(frame.nrow()))
        }
    }

    r_test_utils::with_r_thread(|| {
        let frame = DataFrame::builder(7).build();
        assert_eq!(RowCount::from_dataframe(&frame).unwrap().0, 7);
        #[cfg(feature = "rayon")]
        assert_eq!(RowCount::from_dataframe_par(&frame).unwrap().0, 7);
    });
}

#[test]
fn typed_columns_check_shape_and_preserve_missing_cells_and_empty_projections() {
    use miniextendr_api::{DataFrame, FromDataFrame, IntoDataFrame, expression::r_eval_str_global};
    r_test_utils::with_r_thread(|| {
        let frame = |r| DataFrame::try_from_sexp(r_eval_str_global(r).unwrap()).unwrap();
        let source = frame("data.frame(id=1:3, extra=4:6)");
        assert_eq!(OptionalColumns::default().nrow(), 0);
        let empty = OptionalColumns::from_dataframe(&source).unwrap();
        assert_eq!((empty.nrow(), empty.ncol()), (3, 0));
        let projected = empty.into_dataframe().unwrap();
        assert_eq!((projected.nrow(), projected.ncol()), (3, 0));
        let mut edited = OptionalColumns::try_from(&projected).unwrap();
        edited.label = Some([String::from("one")].try_into().unwrap());
        assert_eq!((edited.nrow(), edited.ncol()), (1, 1));
        assert_eq!(edited.into_dataframe().unwrap().nrow(), 1);
        let err = ExactColumns::try_from(&source).err().unwrap().to_string();
        assert!(err.contains("extra columns"), "{err}");
        let exact = ExactColumns::try_from(&frame("data.frame(id=1:3)")).unwrap();
        assert!(exact.group.is_none());
        assert_eq!(exact.ncol(), 1);
        let duplicate = frame("data.frame(id=1L, id=2L, check.names=FALSE)");
        assert!(ExactColumns::try_from(&duplicate).is_err());
        let bad = frame(
            "structure(list(id=1:2, group=1:3, other=1:3), class='data.frame', row.names=1:3)",
        );
        let err = ExactColumns::try_from(&bad).err().unwrap().to_string();
        assert_eq!(
            ExactColumns::from_dataframe(&bad)
                .err()
                .unwrap()
                .to_string(),
            err
        );
        for part in ["`id`: expected 3 rows, got 2", "column `group`", "other"] {
            assert!(err.contains(part), "{err}");
        }
        let original = frame("data.frame(valid=c(TRUE, NA), type=c('a', 'b'))");
        let data = RequiredColumns::try_from(&original).unwrap();
        assert_eq!(data.valid.get(1).unwrap(), None);
        assert_eq!(data.r#type.get(1).unwrap(), "b");
        let result = DataFrame::try_from_sexp(data.try_into_sexp().unwrap()).unwrap();
        assert_eq!(result.names().unwrap(), ["type", "valid"]);
        assert_eq!(
            result.as_sexp().vector_elt(1),
            original.as_sexp().vector_elt(0)
        );
    });
}
#[::miniextendr_api::miniextendr(dataframe(columns))]
struct SingleDose {
    #[dataframe(rename = "dose")]
    pub amount: ::miniextendr_api::RVector<f64>,
}
#[test]
fn typed_columns_read_last_numeric_slot() {
    use miniextendr_api::{NamedListBuilder, RVector};
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| {
        let reads = Rc::new(Cell::new(0usize));
        let count = reads.clone();
        let mut cols = NamedListBuilder::with_capacity(1);
        cols.push(
            "dose",
            RVector::indexed_fn(1_000_000, move |i| {
                count.set(count.get() + 1);
                f64::from(u32::try_from(i).unwrap())
            })
            .unwrap(),
        );
        let df = cols.into_data_frame().unwrap();
        let data = SingleDose::try_from_sexp(df.as_sexp()).unwrap();
        assert_eq!(reads.get(), 0);
        let last = data.amount.get(999_999).unwrap();
        assert_eq!(last, 999_999.0);
        let output = miniextendr_api::IntoDataFrame::into_dataframe(data).unwrap();
        assert_eq!(output.names().unwrap(), ["dose"]);
        assert_eq!(reads.get(), 1);
    });
}

#[test]
fn typed_columns_construct_from_rust_and_validate_output_lengths() {
    use miniextendr_api::{DataFrameError, IntoDataFrame};
    r_test_utils::with_r_thread(|| {
        let data = RequiredColumns {
            r#type: [String::from("a"), String::from("b")].try_into().unwrap(),
            valid: [None, Some(true)].try_into().unwrap(),
        };
        let frame = data.into_dataframe().unwrap();
        let mut data = RequiredColumns::try_from(&frame).unwrap();
        assert_eq!(data.valid.get(0).unwrap(), None);
        assert_eq!(data.valid.get(1).unwrap(), Some(true));
        data.valid = [Some(false)].try_into().unwrap();
        assert!(
            matches!(data.into_dataframe(), Err(DataFrameError::UnequalLengths { expected: 2, columns }) if columns == [(String::from("valid"), 1)])
        );
    });
}

#[::miniextendr_api::miniextendr(dataframe(columns))]
struct DatedValues {
    pub when: ::miniextendr_api::RVector<f64>,
}

#[test]
fn typed_columns_count_the_rows_of_classed_vectors() {
    r_test_utils::with_r_thread(|| {
        // R's own classes, an array of one, and a class with its own length().
        for (column, rows) in [
            ("as.Date('2026-12-29') + 0:2", 3),
            ("as.POSIXct('2026-12-29', tz = 'UTC') + 0:2", 3),
            ("as.difftime(c(1, 2, 3), units = 'mins')", 3),
            ("structure(as.numeric(1:6), dim = 3:2, class = 'Date')", 3),
            (
                "structure(as.numeric(1:6), class = c('mx_pairs', 'Date'))",
                3,
            ),
        ] {
            let read = |n: usize| {
                let frame = miniextendr_api::r_str!(&format!(
                    "local({{ registerS3method('length', 'mx_pairs', \
                       function(x) length(unclass(x)) %/% 2L, envir = baseenv()); \
                       structure(list(when = {column}), class = 'data.frame', \
                                 row.names = seq_len({n})) }})"
                ))
                .unwrap();
                let frame = unsafe { OwnedProtect::new(frame) };
                let frame = miniextendr_api::DataFrame::from_sexp(frame.get()).unwrap();
                DatedValues::try_from(&frame).map(|data| data.nrow())
            };
            assert_eq!(read(rows).unwrap(), rows, "{column}");
            let error = read(rows + 1).unwrap_err().to_string();
            assert!(
                error.contains("expected 4 rows, got 3"),
                "{column}: {error}"
            );
        }
    });
}
