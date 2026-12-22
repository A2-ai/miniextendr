//! Each generated frame owns its writable names, including split partitions.
use crate::r_test_utils;

use miniextendr_api::dataframe::{DataFrameShape, IntoDataFrameSplit};
use miniextendr_api::{BuiltDataFrame, DataFrameRow, IntoDataFrame, SEXP, SexpExt};

fn check_independent(make: impl Fn() -> BuiltDataFrame, expected: &[&str]) {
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
