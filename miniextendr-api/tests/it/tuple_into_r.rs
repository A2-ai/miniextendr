//! Fallible tuple output preserves errors through optional and row containers.
use crate::r_test_utils;

use std::cell::RefCell;
use std::rc::Rc;

use miniextendr_api::condition::RConditionData;
use miniextendr_api::into_r_error::{FailedElements, IntoRError};
use miniextendr_api::{IntoR, SEXP};

struct Field {
    index: usize,
    refuse: bool,
    visits: Rc<RefCell<Vec<(usize, bool)>>>,
}

/// A field's refusal, of class `field_refused`.
struct FieldRefused;

impl RConditionData for FieldRefused {
    fn message(&self) -> String {
        "field refused".to_owned()
    }

    fn class(&self) -> Vec<String> {
        vec!["field_refused".to_owned()]
    }
}

impl Field {
    fn convert(self, unchecked: bool) -> Result<SEXP, FieldRefused> {
        self.visits.borrow_mut().push((self.index, unchecked));
        if self.refuse {
            Err(FieldRefused)
        } else {
            let value = format!("field {}", self.index);
            Ok(if unchecked {
                unsafe { value.into_sexp_unchecked() }
            } else {
                value.into_sexp()
            })
        }
    }
}

impl IntoR for Field {
    type Error = FieldRefused;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        self.convert(false)
    }

    unsafe fn try_into_sexp_unchecked(self) -> Result<SEXP, Self::Error> {
        self.convert(true)
    }
}

// A heterogeneous tuple must accept different error types without requiring
// every custom field error to implement Into<IntoRError>.
struct OtherFailure;

/// A refusal with only a message.
struct OtherRefusal;

impl RConditionData for OtherRefusal {
    fn message(&self) -> String {
        "another refusal".to_owned()
    }
}

impl IntoR for OtherFailure {
    type Error = OtherRefusal;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Err(OtherRefusal)
    }
}

fn convert<T: IntoR>(value: T, unchecked: bool) -> Result<SEXP, T::Error> {
    if unchecked {
        // The callers all run inside the embedded R thread.
        unsafe { value.try_into_sexp_unchecked() }
    } else {
        value.try_into_sexp()
    }
}

/// The batched error, its message checked; the failed elements for the
/// caller to check.
fn assert_error(result: Result<SEXP, IntoRError>, expected: &str) -> FailedElements {
    match result.unwrap_err() {
        IntoRError::Elements(failed) => {
            assert_eq!(failed.message(), expected);
            failed
        }
        other => panic!("expected a batched field error, got {other:?}"),
    }
}

/// Each failed element's position and classes.
fn positions_and_classes(failed: &FailedElements) -> Vec<(Vec<usize>, Vec<String>)> {
    failed
        .elements()
        .iter()
        .map(|element| (element.index().to_vec(), element.class().to_vec()))
        .collect()
}

#[test]
fn tuple_output_batches_heterogeneous_errors_and_converts_later_fields() {
    r_test_utils::with_r_thread(|| {
        for unchecked in [false, true] {
            for optional in [false, true] {
                let visits = Rc::new(RefCell::new(Vec::new()));
                let field = |index, refuse| Field {
                    index,
                    refuse,
                    visits: Rc::clone(&visits),
                };
                let tuple = (
                    field(1, true),
                    "valid".to_string(),
                    OtherFailure,
                    field(4, true),
                    field(5, false),
                );
                let result = if optional {
                    convert(Some(tuple), unchecked)
                } else {
                    convert(tuple, unchecked)
                };
                let failed = assert_error(
                    result,
                    "field refused (elements 1, 4); another refusal (element 3)",
                );
                // The fields' classes differ, so the error has none; each
                // field keeps its own.
                assert!(failed.class().is_empty());
                let refused = vec!["field_refused".to_owned()];
                assert_eq!(
                    positions_and_classes(&failed),
                    [
                        (vec![1], refused.clone()),
                        (vec![3], Vec::new()),
                        (vec![4], refused)
                    ]
                );
                assert_eq!(
                    *visits.borrow(),
                    [(1, unchecked), (4, unchecked), (5, unchecked)]
                );
            }
        }
    });
}

#[test]
fn tuple_row_output_batches_every_row_through_vec_option_and_box() {
    r_test_utils::with_r_thread(|| {
        for unchecked in [false, true] {
            for shape in 0..3 {
                let visits = Rc::new(RefCell::new(Vec::new()));
                let field = |index, refuse| Field {
                    index,
                    refuse,
                    visits: Rc::clone(&visits),
                };
                let rows = vec![
                    (field(1, false), field(2, false)),
                    (field(3, true), field(4, false)),
                    (field(5, false), field(6, true)),
                ];
                let result = match shape {
                    0 => convert(rows, unchecked),
                    1 => {
                        let mut rows: Vec<_> = rows.into_iter().map(Some).collect();
                        rows.insert(1, None);
                        convert(rows, unchecked)
                    }
                    _ => convert(rows.into_boxed_slice(), unchecked),
                };
                let failed = assert_error(
                    result,
                    if shape == 1 {
                        "field refused (element 1) (element 3); field refused (element 2) (element 4)"
                    } else {
                        "field refused (element 1) (element 2); field refused (element 2) (element 3)"
                    },
                );
                // Every failing field has the class `field_refused`, and each
                // is listed by its row, then its field.
                assert_eq!(failed.class(), ["field_refused".to_owned()]);
                let refused = vec!["field_refused".to_owned()];
                let (first, second) = if shape == 1 { (3, 4) } else { (2, 3) };
                assert_eq!(
                    positions_and_classes(&failed),
                    [
                        (vec![first, 1], refused.clone()),
                        (vec![second, 2], refused)
                    ]
                );
                assert_eq!(
                    *visits.borrow(),
                    (1..=6).map(|index| (index, unchecked)).collect::<Vec<_>>()
                );
            }
        }
    });
}

#[test]
fn map_values_keep_their_errors_and_later_values_are_visited() {
    r_test_utils::with_r_thread(|| {
        for unchecked in [false, true] {
            for optional in [false, true] {
                let visits = Rc::new(RefCell::new(Vec::new()));
                let map: std::collections::BTreeMap<_, _> = ["one", "two", "z"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, key)| {
                        (
                            key.to_owned(),
                            Field {
                                index: i + 1,
                                refuse: i < 2,
                                visits: Rc::clone(&visits),
                            },
                        )
                    })
                    .collect();
                let result = if optional {
                    convert(Some(map), unchecked)
                } else {
                    convert(map, unchecked)
                };
                let failed = assert_error(result, "field refused (elements 1, 2)");
                assert_eq!(failed.class(), ["field_refused"]);
                assert_eq!(
                    failed
                        .elements()
                        .iter()
                        .map(|e| (e.index(), e.key()))
                        .collect::<Vec<_>>(),
                    [([1].as_slice(), Some("one")), ([2].as_slice(), Some("two"))]
                );
                assert_eq!(
                    *visits.borrow(),
                    [(1, unchecked), (2, unchecked), (3, unchecked)]
                );
            }
        }
    });
}

#[test]
fn unchecked_map_returns_use_the_value_unchecked_conversion() {
    r_test_utils::with_r_thread(|| {
        for optional in [false, true] {
            let visits = Rc::new(RefCell::new(Vec::new()));
            let field = Field {
                index: 1,
                refuse: false,
                visits: Rc::clone(&visits),
            };
            let map = std::collections::BTreeMap::from([("one".to_owned(), field)]);
            unsafe {
                if optional {
                    Some(map).into_sexp_unchecked()
                } else {
                    map.into_sexp_unchecked()
                }
            };
            assert_eq!(*visits.borrow(), [(1, true)]);
        }
    });
}

#[test]
fn hash_map_rows_keep_keys_regardless_of_iteration_order() {
    r_test_utils::with_r_thread(|| {
        for unchecked in [false, true] {
            let map = std::collections::HashMap::from([
                ("left".to_owned(), OtherFailure),
                ("right".to_owned(), OtherFailure),
            ]);
            let error = convert(vec![None, Some(map)], unchecked).unwrap_err();
            let IntoRError::Elements(failed) = error else {
                panic!("expected failed entries")
            };
            let mut keys = failed
                .elements()
                .iter()
                .map(|entry| entry.key().unwrap())
                .collect::<Vec<_>>();
            keys.sort_unstable();
            assert_eq!(keys, ["left", "right"]);
            assert_eq!(failed.elements()[0].index(), [2, 1]);
            assert_eq!(failed.elements()[1].index(), [2, 2]);
        }
    });
}

#[test]
fn borrowed_map_rows_retain_keys_and_positions_after_the_source_drops() {
    use miniextendr_api::into_r::BorrowedMap;

    r_test_utils::with_r_thread(|| {
        for unchecked in [false, true] {
            let error = {
                let key = String::from("a.b");
                let rows = vec![
                    BorrowedMap(vec![]),
                    BorrowedMap(vec![(&key, OtherFailure), ("other", OtherFailure)]),
                ];
                convert(rows, unchecked).unwrap_err()
            };
            let IntoRError::Elements(failed) = error else {
                panic!("expected failed entries")
            };
            let entries = failed.elements();
            assert_eq!(entries.len(), 2);
            assert_eq!(entries[0].index(), [2, 1]);
            assert_eq!(entries[0].key(), Some("a.b"));
            assert_eq!(entries[1].index(), [2, 2]);
            assert_eq!(entries[1].key(), Some("other"));
        }
    });
}
