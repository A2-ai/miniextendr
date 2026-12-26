//! Integration tests for List wrapper and IntoList/TryFromList derives.

use crate::r_test_utils;

use miniextendr_api::from_r::{SexpLengthError, TryFromSexp};
use miniextendr_api::into_r::IntoR;
use miniextendr_api::list::{IntoList as _, List, TryFromList};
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
                unsafe { r_eval_str_global("gctorture(FALSE)").unwrap() };
            }
        }
        unsafe { r_eval_str_global("gctorture(TRUE)").unwrap() };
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
        let cells = frame.column::<List>("cell").unwrap();
        let optional = frame.column::<List>("optional").unwrap();
        assert_eq!(cells.get(0), Some(named.get()));
        assert_eq!(cells.get(1), Some(named.get()));
        assert_eq!(optional.get(0), Some(empty.get()));
        assert_eq!(optional.get(1), Some(SEXP::nil()));
        let zero = Vec::<ListRow>::new().into_dataframe().unwrap();
        assert_eq!(zero.column::<List>("cell").unwrap().len(), 0);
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
                large.column::<List>("cell").unwrap().get(4_999),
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

#[derive(Debug, PartialEq)]
struct Foo {
    a: i32,
    b: String,
}

impl miniextendr_api::list::IntoList for Foo {
    fn into_list(self) -> List {
        miniextendr_api::list!(a = self.a, b = self.b)
    }
}

impl TryFromList for Foo {
    type Error = (String, miniextendr_api::from_r::SexpError);

    fn try_from_list(list: List) -> Result<Self, Self::Error> {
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

        let roundtrip = Foo::try_from_list(list).unwrap();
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
        let short = List::from_pairs(vec![("a", 1i32)]);
        let err = Foo::try_from_list(short).unwrap_err();
        assert_eq!(err.0, "__len__");
    });
}

#[test]
fn try_from_list_reports_field_name_on_type_error() {
    r_test_utils::with_r_thread(|| {
        // Make `a` the wrong type (string instead of int)
        let bad = List::from_pairs(vec![("a", "oops"), ("b", "ok")]);
        let err = Foo::try_from_list(bad).unwrap_err();
        assert_eq!(err.0, "a");
    });
}

#[test]
fn from_raw_pairs_empty_is_length_zero_vecsxp_with_names() {
    r_test_utils::with_r_thread(|| {
        let list = List::from_raw_pairs_empty();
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
        let outer = miniextendr_api::list!(inner = List::from_pairs([("b", 1i32)]), n = 2i32);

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
        let named = NamedList::new(outer).expect("list has names");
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
    use std::collections::{BTreeMap, HashMap};

    r_test_utils::with_r_thread(|| {
        let (_root, list) = r_list("list(a = TRUE, b = 2L, c = TRUE, d = NA_integer_)");
        for error in [
            Vec::<i32>::try_from_list(list).unwrap_err(),
            HashMap::<String, i32>::try_from_list(list).unwrap_err(),
            BTreeMap::<String, i32>::try_from_list(list).unwrap_err(),
        ] {
            let message = error.to_string();
            assert!(message.contains("elements 1, 3"), "{message}");
            assert!(message.contains("element 4"), "{message}");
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
                let _ = List::from_values(std::iter::repeat_n((), usize::MAX));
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
            let hash = HashMap::<String, i32>::try_from_list(list);
            let tree = BTreeMap::<String, i32>::try_from_list(list);
            for result in [hash.map(|m| m.len()), tree.map(|m| m.len())] {
                assert!(
                    matches!(&result, Err(SexpError::DuplicateName(k)) if k == repeated),
                    "{names}: {result:?}"
                );
            }
        }

        let (_root, list) = r_list("setNames(list(1L, 2L, 3L), c('', '', NA))");
        let hash = HashMap::<String, i32>::try_from_list(list).unwrap();
        let tree = BTreeMap::<String, i32>::try_from_list(list).unwrap();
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
fn named_list_first_occurrence_wins() {
    r_test_utils::with_r_thread(|| {
        let (_g, list) = r_list(r#"setNames(list(1, 2, 3, 4), c("a", "b", "a", ""))"#);
        let named = NamedList::new(list).expect("list has names");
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
        match Picked::try_from_list(list) {
            Err(SexpError::DuplicateName(name)) => assert_eq!(name, "x"),
            other => panic!("expected DuplicateName(\"x\"), got {other:?}"),
        }

        // A field name repeated later, with other names in between.
        let (_g, list) = r_list("list(y = 0, x = 1, z = 2, y = 3)");
        match Picked::try_from_list(list) {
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
        assert_eq!(Picked::try_from_list(list).unwrap(), expected);

        // A repeated name that matches a skipped field is not read either.
        let (_g, list) = r_list("list(skipped = 5, x = 1, y = NULL, skipped = 6)");
        assert_eq!(Picked::try_from_list(list).unwrap(), expected);

        // Fields are found wherever they are, with NA names in between.
        let (_g, list) = r_list(r#"setNames(list(9, 2, 1), c(NA, "y", "x"))"#);
        assert_eq!(
            Picked::try_from_list(list).unwrap(),
            Picked {
                x: 1.0,
                y: Some(2.0),
                skipped: 0,
            }
        );
    });
}

/// A field named `list`: the generated `try_from_list` must not name its
/// parameter `list`, or the field binding would shadow it for `y`.
#[derive(Debug, PartialEq, miniextendr_api::TryFromList)]
struct WithListField {
    list: Vec<f64>,
    y: f64,
}

#[test]
fn derive_try_from_list_field_named_list() {
    r_test_utils::with_r_thread(|| {
        let (_g, list) = r_list("list(list = c(1, 2), y = 3)");
        assert_eq!(
            WithListField::try_from_list(list).unwrap(),
            WithListField {
                list: vec![1.0, 2.0],
                y: 3.0,
            }
        );
    });
}

#[test]
fn derive_try_from_list_missing_and_wrong_type() {
    r_test_utils::with_r_thread(|| {
        // An unnamed list has no field names.
        let (_g, list) = r_list("list(1, 2)");
        match Picked::try_from_list(list) {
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
            let err = Picked::try_from_list(list).unwrap_err();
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
            let read = Schedule::try_from_list(list).unwrap();
            assert_eq!(read.start, 1.0, "{code}");
            assert!(read.every.is_none(), "{code}");
            assert!(read.stops.is_none(), "{code}");
            assert!(read.label.0.is_none(), "{code}");
            assert!(read.nested.is_none(), "{code}");
        }

        let (_g, list) = r_list("list(every = 2)");
        match Schedule::try_from_list(list) {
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
            TupleDirections::try_from_list(list).unwrap(),
            TupleDirections(false, "in".into(), 0, 2.5)
        );

        let (_g, list) = r_list(r#"list("in")"#);
        match TupleDirections::try_from_list(list) {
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
        let back = Fit::try_from_list(fit.into_list()).unwrap();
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
            assert_eq!(Fit::try_from_list(list).unwrap().estimate, 4.0, "{code}");
        }
    });
}

// endregion
