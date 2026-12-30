//! Rows reach their companion through `From<Vec<Row>>` alone: the derive adds no
//! `to_dataframe` to the row type, and a nested row's companion is found
//! whatever `#[dataframe(name = "...")]` calls it.
use crate::r_test_utils;

use miniextendr_api::dataframe::{DataFrame, DataFrameError, IntoDataFrame};
use miniextendr_api::{DataFrameRow, IntoR};

#[derive(Clone, DataFrameRow)]
#[dataframe(name = "Places")]
struct Place<'a> {
    #[dataframe(rename = "place.name")]
    name: &'a str,
    value: f64,
}

/// A nested field names its row type without arguments.
type Home = Place<'static>;

#[derive(Clone, DataFrameRow)]
#[dataframe(name = "States", tag = "kind")]
enum State {
    On { level: i32 },
    Off,
}

/// The author's own `to_dataframe`, on a struct and on an enum.
impl Place<'_> {
    fn to_dataframe(&self) -> &str {
        self.name
    }
}

impl State {
    fn to_dataframe(rows: usize) -> usize {
        rows + 1
    }
}

#[derive(Clone, DataFrameRow)]
#[dataframe(name = "Visits")]
struct Visit {
    id: i32,
    at: Home,
    next: Option<Home>,
    state: State,
}

#[derive(Clone, DataFrameRow)]
#[dataframe(name = "Steps", tag = "step")]
enum Step {
    Move { to: Home, state: State },
    Wait { id: i32 },
}

fn place(value: f64) -> Home {
    Place {
        name: "home",
        value,
    }
}

fn strings(frame: &DataFrame, name: &str) -> Vec<Option<String>> {
    frame.column(name).unwrap().unwrap()
}

fn doubles(frame: &DataFrame, name: &str) -> Vec<Option<f64>> {
    frame.column(name).unwrap().unwrap()
}

#[test]
fn a_row_can_define_its_own_to_dataframe() {
    let label = String::from("here");
    let row = Place {
        name: &label,
        value: 1.5,
    };
    assert_eq!(row.to_dataframe(), "here");
    assert_eq!(State::to_dataframe(2), 3);

    let places = Places::from(vec![row]);
    assert_eq!(places.value, [1.5]);
    let states: <State as DataFrameRow>::Companion =
        States::from(vec![State::On { level: 4 }, State::Off]);
    assert_eq!(states.level, [Some(4), None]);
}

#[test]
fn nested_rows_build_renamed_companions() {
    r_test_utils::with_r_thread(|| {
        let home = || Some("home".to_string());
        let visits = vec![
            Visit {
                id: 1,
                at: place(1.0),
                next: None,
                state: State::On { level: 7 },
            },
            Visit {
                id: 2,
                at: place(2.0),
                next: Some(place(3.0)),
                state: State::Off,
            },
        ];
        let columns = || Visits::from(visits.clone());
        for frame in [
            DataFrame::from_sexp(columns().try_into_sexp().unwrap()).unwrap(),
            DataFrame::from_sexp(columns().into_sexp()).unwrap(),
            // SAFETY: this closure runs on R's main thread.
            DataFrame::from_sexp(unsafe { columns().into_sexp_unchecked() }).unwrap(),
            visits.as_slice().into_dataframe().unwrap(),
            #[cfg(feature = "rayon")]
            visits.clone().into_dataframe_par().unwrap(),
            visits.into_dataframe().unwrap(),
        ] {
            assert_eq!(
                frame.names().unwrap(),
                [
                    "id",
                    "at_place.name",
                    "at_value",
                    "next_place.name",
                    "next_value",
                    "state_kind",
                    "state_level",
                ]
            );
            assert_eq!(strings(&frame, "at_place.name"), [home(), home()]);
            assert_eq!(doubles(&frame, "at_value"), [Some(1.0), Some(2.0)]);
            assert_eq!(strings(&frame, "next_place.name"), [None, home()]);
            assert_eq!(doubles(&frame, "next_value"), [None, Some(3.0)]);
            assert_eq!(
                strings(&frame, "state_kind"),
                [Some("On".to_string()), Some("Off".to_string())]
            );
        }

        let steps = vec![
            Step::Wait { id: 9 },
            Step::Move {
                to: place(5.0),
                state: State::On { level: 6 },
            },
        ];
        let columns = || Steps::from(steps.clone());
        for frame in [
            DataFrame::from_sexp(columns().try_into_sexp().unwrap()).unwrap(),
            DataFrame::from_sexp(columns().into_sexp()).unwrap(),
            // SAFETY: this closure runs on R's main thread.
            DataFrame::from_sexp(unsafe { columns().into_sexp_unchecked() }).unwrap(),
            steps.as_slice().into_dataframe().unwrap(),
            #[cfg(feature = "rayon")]
            steps.clone().into_dataframe_par().unwrap(),
            steps.into_dataframe().unwrap(),
        ] {
            assert_eq!(strings(&frame, "to_place.name"), [None, home()]);
            assert_eq!(doubles(&frame, "to_value"), [None, Some(5.0)]);
            assert_eq!(
                strings(&frame, "state_kind"),
                [None, Some("On".to_string())]
            );
        }
    });
}

/// The child's columns come from its companion even when no row has a child.
#[test]
fn absent_nested_rows_keep_their_columns() {
    r_test_utils::with_r_thread(|| {
        let frame = vec![Step::Wait { id: 1 }].into_dataframe().unwrap();
        assert_eq!(strings(&frame, "to_place.name"), [None]);
        assert_eq!(doubles(&frame, "to_value"), [None]);
    });
}

#[test]
fn edited_companions_report_all_lengths_before_expansion() {
    #[derive(Clone, DataFrameRow)]
    struct Record {
        id: i32,
        level: i32,
        #[dataframe(expand)]
        labels: Vec<String>,
        #[dataframe(rename = "next.place")]
        next: Option<Home>,
    }

    let mut columns = RecordDataFrame::from(vec![
        Record {
            id: 1,
            level: 2,
            labels: vec!["first".into()],
            next: None,
        };
        2
    ]);
    columns.labels.pop();
    // Reject the edited shape before any R call, even outside the R thread.
    let err = columns.clone().into_dataframe().unwrap_err();
    assert_eq!(
        err.to_string(),
        r#"column "labels" has length 1 (expected 2)"#
    );
    // Empty vectors would emit no expanded columns. Their outer length still counts.
    columns.labels.clear();
    columns.level.pop();
    columns.id.push(3);
    for err in [
        columns.clone().into_dataframe().unwrap_err(),
        columns.try_into_sexp().unwrap_err(),
    ] {
        let DataFrameError::UnequalLengths { expected, columns } = err else {
            panic!("unexpected error: {err}");
        };
        assert_eq!(expected, 3);
        assert_eq!(
            columns,
            [
                ("level".into(), 1),
                ("labels".into(), 0),
                ("next.place".into(), 2)
            ]
        );
    }
}

#[test]
fn edited_enum_expansions_use_the_tag_row_count() {
    #[derive(Clone, DataFrameRow)]
    #[dataframe(tag = "kind")]
    enum Entry {
        Values {
            #[dataframe(expand)]
            labels: Vec<String>,
        },
        Empty,
    }
    let mut columns = EntryDataFrame::from(vec![
        Entry::Values {
            labels: vec!["first".into()],
        },
        Entry::Empty,
    ]);
    columns.labels.pop();
    for err in [
        columns.clone().into_dataframe().unwrap_err(),
        columns.try_into_sexp().unwrap_err(),
    ] {
        assert_eq!(
            err.to_string(),
            r#"column "labels" has length 1 (expected 2)"#
        );
    }
}

#[test]
fn columnless_companion_rejects_an_unrepresentable_row_count() {
    #[derive(DataFrameRow)]
    struct Marker;
    let columns = MarkerDataFrame {
        _len: usize::try_from(i32::MAX).unwrap() + 1,
    };
    // A pure Rust shape check has no compact R row-name limit.
    assert_eq!(
        miniextendr_api::dataframe::ColumnSource::checked_nrow(&columns).unwrap(),
        columns._len
    );
    assert!(matches!(
        columns.try_into_sexp(),
        Err(DataFrameError::BadRowNames(_))
    ));
}

#[derive(Debug, PartialEq, DataFrameRow)]
#[dataframe(name = "Samples")]
struct Sample {
    id: i32,
    label: String,
    value: i32,
    #[dataframe(skip)]
    cached: bool,
}

fn samples(n: i32) -> Samples {
    (0..n)
        .map(|id| Sample {
            id,
            label: id.to_string(),
            value: id * 2,
            cached: true,
        })
        .collect()
}

fn uneven_samples() -> Samples {
    let mut columns = samples(3);
    columns.label.pop();
    columns.value.push(6);
    columns
}

#[test]
fn edited_iterator_reports_all_mismatches_before_consuming_rows() {
    let Err(err) = SamplesIterator::try_from(uneven_samples()) else {
        panic!("accepted unequal column lengths");
    };
    assert_eq!(
        err.to_string(),
        uneven_samples().into_dataframe().unwrap_err().to_string()
    );
    let DataFrameError::UnequalLengths { expected, columns } = err else {
        panic!("unexpected error: {err}");
    };
    assert_eq!(expected, 3);
    assert_eq!(columns, [("label".into(), 2), ("value".into(), 4)]);
}

#[test]
#[should_panic(
    expected = r#"column "label" has length 2 (expected 3); column "value" has length 4 (expected 3)"#
)]
fn infallible_iterator_never_silently_truncates() {
    // Do not call next(): even a caller taking just one row must see the error.
    let _ = uneven_samples().into_iter();
}

#[test]
fn companion_iterators_have_the_exact_remaining_length() {
    fn check(mut rows: impl ExactSizeIterator<Item = Sample> + std::iter::FusedIterator, n: i32) {
        for id in 0..n {
            let remaining = usize::try_from(n - id).unwrap();
            assert_eq!(rows.len(), remaining);
            assert_eq!(rows.size_hint(), (remaining, Some(remaining)));
            assert_eq!(
                rows.next(),
                Some(Sample {
                    id,
                    label: id.to_string(),
                    value: id * 2,
                    cached: false
                })
            );
        }
        assert_eq!(rows.len(), 0);
        assert_eq!(rows.size_hint(), (0, Some(0)));
        assert_eq!(rows.next(), None);
        assert_eq!(rows.next(), None);
    }
    for n in [0, 1, 257] {
        check(SamplesIterator::try_from(samples(n)).unwrap(), n);
        check(samples(n).into_iter(), n);
    }
}
