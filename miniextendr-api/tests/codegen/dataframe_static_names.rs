//! Each generated frame owns its writable names, including split partitions.
use crate::r_test_utils;

use miniextendr_api::dataframe::{DataFrameShape, IntoDataFrameSplit};
use miniextendr_api::{DataFrame, DataFrameRow, IntoDataFrame, SEXP, SexpExt};

fn check_independent(make: impl Fn() -> DataFrame, expected: &[&str]) {
    let first = make();
    let second = make();
    // Bypass R copy-on-modify, like an in-place rename in a C extension.
    let names = first.as_sexp().get_names();
    for i in 0..names.xlength() {
        names.set_string_elt(i, SEXP::charsxp("edited"));
    }
    assert_eq!(first.names().unwrap(), vec!["edited"; expected.len()]);
    for untouched in [second, make()] {
        assert_eq!(untouched.names().unwrap(), expected);
        assert!(untouched.as_sexp().inherits_class(c"data.frame"));
    }
}

#[test]
fn projection_matrix_rows_are_independent_of_cell_count() {
    use miniextendr_api::{RVector, TryFromSexp};

    #[::miniextendr_api::miniextendr(dataframe(columns))]
    struct Required {
        x: RVector<i32>,
    }

    #[::miniextendr_api::miniextendr(dataframe(columns))]
    struct Optional {
        x: Option<RVector<i32>>,
    }

    r_test_utils::with_r_thread(|| {
        for (rows, cells, expr) in [
            (
                2,
                6,
                "structure(list(x=matrix(1:6,2,3)),class='data.frame',row.names=1:2)",
            ),
            (
                3,
                0,
                "structure(list(x=matrix(integer(),3,0)),class='data.frame',row.names=1:3)",
            ),
            (
                0,
                0,
                "structure(list(x=matrix(integer(),0,3)),class='data.frame',row.names=integer())",
            ),
        ] {
            let object = unsafe {
                miniextendr_api::OwnedProtect::new(
                    miniextendr_api::expression::r_eval_str_global(expr).unwrap(),
                )
            };
            let df = DataFrame::try_from_sexp(object.get()).unwrap();
            let required = Required::try_from(&df).unwrap();
            let optional = Optional::try_from(&df).unwrap();
            assert_eq!(required.nrow(), rows);
            assert_eq!(optional.nrow(), rows);
            assert_eq!(required.x.len(), cells);
            for projected in [
                required.into_dataframe().unwrap(),
                optional.into_dataframe().unwrap(),
            ] {
                assert_eq!(projected.nrow(), rows);
                assert_eq!(
                    projected.as_sexp().vector_elt(0),
                    object.get().vector_elt(0)
                );
            }
        }
    });
}

#[test]
fn optional_projection_labels_follow_fields_not_output_positions() {
    use miniextendr_api::{DataFrameError, RVector};

    #[::miniextendr_api::miniextendr(dataframe(columns))]
    struct Projected {
        #[dataframe(rename = "dose.mg")]
        dose: Option<RVector<i32>>,
        id: RVector<i32>,
        #[dataframe(rename = "κ")]
        group: Option<RVector<i32>>,
        r#type: RVector<i32>,
    }

    r_test_utils::with_r_thread(|| {
        let values = RVector::<i32>::try_from(vec![1, 2, 3]).unwrap();
        for (dose, group, expected) in [
            (false, true, vec!["id", "κ", "type"]),
            (true, false, vec!["dose.mg", "id", "type"]),
            (false, false, vec!["id", "type"]),
            (true, true, vec!["dose.mg", "id", "κ", "type"]),
        ] {
            check_independent(
                || {
                    let output = Projected {
                        dose: dose.then(|| values.clone()),
                        id: values.clone(),
                        group: group.then(|| values.clone()),
                        r#type: values.clone(),
                    }
                    .into_dataframe()
                    .unwrap();
                    assert_eq!(output.nrow(), 3);
                    for i in 0..output.as_sexp().xlength() {
                        assert_eq!(output.as_sexp().vector_elt(i), values.as_sexp());
                    }
                    output
                },
                &expected,
            );
        }
        let bad = Projected {
            dose: None,
            id: values,
            group: Some(vec![1].try_into().unwrap()),
            r#type: vec![1, 2].try_into().unwrap(),
        };
        let DataFrameError::UnequalLengths { expected, columns } =
            bad.into_dataframe().unwrap_err()
        else {
            panic!("expected row counts for both mismatched columns");
        };
        assert_eq!(expected, 3);
        assert_eq!(columns, [("κ".to_owned(), 1), ("type".to_owned(), 2)]);
    });
}

#[derive(Clone, DataFrameRow)]
#[dataframe(tag = "κ")]
struct Fixed<'a> {
    r#type: i32,
    #[dataframe(width = 2)]
    samples: &'a [i32],
    #[dataframe(rename = "label")]
    text: String,
}

#[derive(Clone, DataFrameRow)]
#[dataframe(tag = "kind")]
enum Event {
    Seen { id: i32, points: [i32; 2] },
    Empty,
}

#[test]
fn literal_names_are_private_on_owned_borrowed_and_split_frames() {
    r_test_utils::with_r_thread(|| {
        let row = Fixed {
            r#type: 2,
            samples: &[11, 13],
            text: "ok".into(),
        };
        let names = ["κ", "type", "samples_1", "samples_2", "label"];
        check_independent(|| vec![row.clone()].into_dataframe().unwrap(), &names);
        check_independent(
            || std::slice::from_ref(&row).into_dataframe().unwrap(),
            &names,
        );

        let events = || {
            vec![
                Event::Seen {
                    id: 3,
                    points: [1, 2],
                },
                Event::Empty,
            ]
        };
        check_independent(
            || events().into_dataframe().unwrap(),
            &["kind", "id", "points_1", "points_2"],
        );
        check_independent(
            || {
                let DataFrameShape::PerVariantList(mut parts) = events().into_dataframe_split()
                else {
                    panic!("expected separate partitions");
                };
                assert_eq!(parts[1].1.nrow(), 1);
                assert_eq!(parts[1].1.names().unwrap(), Vec::<String>::new());
                parts.remove(0).1
            },
            &["id", "points_1", "points_2"],
        );
    });
}

#[derive(Clone, DataFrameRow)]
struct Variable {
    id: i32,
    #[dataframe(expand)]
    left: Vec<i32>,
    #[dataframe(expand)]
    right: Vec<i32>,
    last: i32,
}

#[test]
fn varying_widths_keep_literal_positions_and_values() {
    r_test_utils::with_r_thread(|| {
        for (left, right, names) in [
            (
                vec![3, 5],
                vec![7],
                vec!["id", "left_1", "left_2", "right_1", "last"],
            ),
            (vec![], vec![], vec!["id", "last"]),
            (vec![], vec![11], vec!["id", "right_1", "last"]),
        ] {
            let rows = [Variable {
                id: 1,
                left,
                right,
                last: 13,
            }];
            check_independent(
                || {
                    let frame = rows.as_slice().into_dataframe().unwrap();
                    assert_eq!(frame.column::<Vec<i32>>("last").unwrap().unwrap(), [13]);
                    frame
                },
                &names,
            );
        }
    });
}

#[test]
fn collecting_columns_releases_each_skipped_field_before_requesting_the_next_row() {
    use std::rc::Rc;

    #[derive(DataFrameRow)]
    #[dataframe(name = "Observations")]
    struct Observation {
        id: i32,
        #[dataframe(skip)]
        owner: Rc<()>,
    }

    let owner = Rc::new(());
    for staged in [true, false] {
        let mut peak = 0;
        let rows = (0..10_000).filter(|i| i % 2 == 0).map(|id| {
            let row = Observation {
                id,
                owner: Rc::clone(&owner),
            };
            peak = peak.max(Rc::strong_count(&owner) - 1);
            row
        });
        let columns: Observations = if staged {
            Observations::from(rows.collect::<Vec<_>>())
        } else {
            rows.collect()
        };
        assert_eq!(peak, if staged { 5_000 } else { 1 });
        assert_eq!(Rc::strong_count(&owner), 1);
        assert_eq!(columns.id.len(), 5_000);
        assert_eq!(columns.id[4_999], 9_998);
    }
}

#[test]
fn collected_frames_keep_expansion_alignment_and_actual_lengths() {
    #[derive(DataFrameRow)]
    #[dataframe(tag = "kind")]
    struct OnlyTag {
        #[dataframe(skip)]
        ignored: i32,
    }

    let fixed: FixedDataFrame<'_> = std::iter::once(Fixed {
        r#type: 3,
        samples: &[11, 13],
        text: "sample".into(),
    })
    .collect();
    assert_eq!(fixed.samples_2, [Some(13)]);
    let events: EventDataFrame = [
        Event::Empty,
        Event::Seen {
            id: 7,
            points: [8, 9],
        },
    ]
    .into_iter()
    .filter(|_| true)
    .collect();
    assert_eq!(events.id, [None, Some(7)]);
    assert_eq!(events.points_1, [None, Some(8)]);
    let tags: OnlyTagDataFrame = (0..10)
        .filter(|i| i % 2 == 0)
        .map(|ignored| OnlyTag { ignored })
        .collect();
    assert_eq!(tags._len, 5);
    let empty: EventDataFrame = std::iter::empty::<Event>().collect();
    assert!(empty.id.is_empty());
}
