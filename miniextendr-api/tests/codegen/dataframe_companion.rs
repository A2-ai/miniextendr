//! Rows reach their companion through `From<Vec<Row>>` alone: the derive adds no
//! `to_dataframe` to the row type, and a nested row's companion is found
//! whatever `#[dataframe(name = "...")]` calls it.
use crate::r_test_utils;

use miniextendr_api::dataframe::{DataFrame, IntoDataFrame};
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
