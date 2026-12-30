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

#[derive(Clone, Debug, DataFrameRow)]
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

#[test]
fn nested_siblings_share_discovery_but_not_schemas() {
    use miniextendr_api::{FromDataFrame, TryFromSexp, r_str};

    #[derive(Debug, PartialEq, DataFrameRow)]
    struct X {
        x: i32,
    }
    #[derive(Debug, PartialEq, DataFrameRow)]
    struct Y {
        y: i32,
    }
    #[derive(Debug, PartialEq, DataFrameRow)]
    struct Mixed {
        #[dataframe(flatten)]
        first: X,
        #[dataframe(flatten)]
        second: Y,
        point: Option<X>,
        point_end: Y,
    }

    r_test_utils::with_r_thread(|| {
        let raw =
            r_str!("data.frame(point_end_y = 1:2, y = 3:4, point_x = c(NA_integer_, 7L), x = 5:6)")
                .unwrap();
        let frame = DataFrame::try_from_sexp(raw).unwrap();
        let expected = [
            Mixed {
                first: X { x: 5 },
                second: Y { y: 3 },
                point: None,
                point_end: Y { y: 1 },
            },
            Mixed {
                first: X { x: 6 },
                second: Y { y: 4 },
                point: Some(X { x: 7 }),
                point_end: Y { y: 2 },
            },
        ];
        assert_eq!(Vec::<Mixed>::from_dataframe(&frame).unwrap(), expected);
        #[cfg(feature = "rayon")]
        assert_eq!(Vec::<Mixed>::from_dataframe_par(&frame).unwrap(), expected);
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

#[test]
fn companion_iterators_share_one_range_from_both_ends() {
    for n in [0, 1, 2, 257] {
        let mut rows = SamplesIterator::try_from(samples(n)).unwrap();
        let mut ids = 0..n;
        while !ids.is_empty() {
            let (row, id) = if ids.len().is_multiple_of(2) {
                (rows.next(), ids.next())
            } else {
                (rows.next_back(), ids.next_back())
            };
            let id = id.unwrap();
            assert_eq!(
                row,
                Some(Sample {
                    id,
                    label: id.to_string(),
                    value: id * 2,
                    cached: false,
                })
            );
            assert_eq!(rows.len(), ids.len());
            assert_eq!(rows.size_hint(), ids.size_hint());
        }
        assert_eq!(rows.next_back(), None);
        assert_eq!(rows.next(), None);
        assert_eq!(rows.next_back(), None);
        assert!(
            samples(n)
                .into_iter()
                .rev()
                .map(|row| row.id)
                .eq((0..n).rev())
        );
    }
}

#[derive(Clone, DataFrameRow)]
struct Ledger {
    tally: std::collections::BTreeMap<i32, i32>,
    cost: std::collections::HashMap<i32, i32>,
}

fn edited_ledger() -> LedgerDataFrame {
    let mut columns = LedgerDataFrame::from(vec![
        Ledger {
            tally: [(1, 10), (2, 20)].into(),
            cost: [(1, 10), (2, 20)].into(),
        };
        3
    ]);
    columns.tally_keys[0].push(3);
    columns.cost_keys[1] = vec![7, 7];
    columns.tally_keys[2].push(3);
    columns
}

#[test]
fn edited_maps_are_checked_before_writing() {
    let expected = "map column `tally`: key count 3, value count 2 (rows 1, 3); map column `cost`: duplicate keys (row 2)";
    for err in [
        edited_ledger().into_dataframe().unwrap_err(),
        edited_ledger().try_into_sexp().unwrap_err(),
    ] {
        assert_eq!(err.to_string(), expected);
    }
}

#[test]
fn edited_maps_validate_shape_before_cells() {
    let mut columns = edited_ledger();
    columns.cost_values.pop();
    let err = columns.try_into_sexp().unwrap_err();
    assert!(matches!(err, DataFrameError::UnequalLengths { .. }));
    assert_eq!(
        err.to_string(),
        r#"column "cost_values" has length 2 (expected 3)"#
    );
}

#[test]
fn shared_map_cells_follow_the_variant_tag() {
    use std::collections::BTreeMap;
    #[derive(Clone, DataFrameRow)]
    #[dataframe(tag = "which")]
    enum Shared {
        First { items: BTreeMap<String, i32> },
        Absent,
        Last { items: BTreeMap<String, i32> },
    }
    let mut columns = SharedDataFrame::from(vec![
        Shared::First {
            items: BTreeMap::new(),
        },
        Shared::Absent,
        Shared::Last {
            items: BTreeMap::new(),
        },
    ]);
    // Typed empty cells are valid, and inactive cells do not supply a map.
    columns.items_keys[1] = Some(vec!["ignored".into()]);
    assert_eq!(
        miniextendr_api::dataframe::ColumnSource::checked_nrow(&columns).unwrap(),
        3
    );
    for i in [0, 2] {
        let mut keys: Vec<String> = (0..10).map(|key| key.to_string()).collect();
        keys.push("0".into());
        columns.items_keys[i] = Some(keys);
        columns.items_values[i] = Some(vec![0; 10]);
    }
    let msg = "map column `items`: key count 11, value count 10 (rows 1, 3); map column `items`: duplicate keys (rows 1, 3)";
    assert_eq!(
        columns.clone().into_dataframe().unwrap_err().to_string(),
        msg
    );
    assert_eq!(columns.try_into_sexp().unwrap_err().to_string(), msg);
}

#[test]
fn missing_map_cells_are_not_empty_maps() {
    use std::collections::BTreeMap;
    #[derive(DataFrameRow)]
    #[dataframe(tag = "kind")]
    enum Tagged {
        Present { entries: BTreeMap<i32, i32> },
        Absent,
    }
    let mut columns = TaggedDataFrame::from(vec![
        Tagged::Present {
            entries: BTreeMap::new(),
        },
        Tagged::Absent,
    ]);
    columns.entries_keys[0] = None;
    columns.entries_values[0] = None;
    columns._tag[1] = "Unknown";
    assert_eq!(
        miniextendr_api::dataframe::ColumnSource::checked_nrow(&columns)
            .unwrap_err()
            .to_string(),
        r#"unknown variant tag "Unknown" (row 2)"#
    );
    columns._tag[1] = "Absent";
    let msg = "map column `entries` is NA but field is required (row 1)";
    assert_eq!(columns.try_into_sexp().unwrap_err().to_string(), msg);

    #[derive(DataFrameRow)]
    enum Untagged {
        Present { entries: BTreeMap<i32, i32> },
        Absent,
    }
    let mut columns = UntaggedDataFrame::from(vec![
        Untagged::Present {
            entries: BTreeMap::new(),
        },
        Untagged::Absent,
    ]);
    assert_eq!(
        miniextendr_api::dataframe::ColumnSource::checked_nrow(&columns).unwrap(),
        2
    );
    columns.entries_values[0] = None;
    assert_eq!(columns.into_dataframe().unwrap_err().to_string(), msg);
}

#[test]
fn edited_tags_report_all_unknown_variants() {
    let mut states = States::from(vec![State::Off; 5]);
    states._tag = vec!["Bogus", "Off", "Missing", "Off", "Bogus"];
    let message =
        r#"unknown variant tag "Bogus" (rows 1, 5); unknown variant tag "Missing" (row 3)"#;
    // Both must fail before touching R, even outside the R thread.
    assert_eq!(
        states.clone().into_dataframe().unwrap_err().to_string(),
        message
    );
    assert_eq!(states.try_into_sexp().unwrap_err().to_string(), message);
}

#[test]
fn enum_tags_are_checked_before_payloads_in_both_modes() {
    use miniextendr_api::dataframe::FromDataFrame;
    r_test_utils::with_r_thread(|| {
        // Missing payload columns must not hide a bad discriminant. NA and
        // the empty string are distinct, and valid tags still count as rows.
        let source = unsafe {
            miniextendr_api::OwnedProtect::new(
                miniextendr_api::expression::r_eval_str_global(
                    "data.frame(kind=c('Bogus', NA_character_, 'Off', '', 'Bogus', NA_character_))",
                )
                .unwrap(),
            )
        };
        let frame = DataFrame::from_sexp(source.get()).unwrap();
        let message = r#"unknown variant tag "Bogus" (rows 1, 5); variant tag is NA (rows 2, 6); unknown variant tag "" (row 4)"#;
        assert_eq!(
            Vec::<State>::from_dataframe(&frame)
                .unwrap_err()
                .to_string(),
            message
        );
        #[cfg(feature = "rayon")]
        assert_eq!(
            Vec::<State>::from_dataframe_par(&frame)
                .unwrap_err()
                .to_string(),
            message
        );
    });
}
