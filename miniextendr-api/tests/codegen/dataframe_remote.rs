//! Direct conversion of dependency types through a local definition (#2312).

use crate::r_test_utils;
use miniextendr_api::{DataFrameRow, IntoDataFrame};

#[derive(DataFrameRow)]
#[dataframe(remote = "std::ops::Range<&'a str>", name = "LabelColumns")]
struct LabelRange<'a> {
    #[dataframe(rename = "first.label")]
    start: &'a str,
    end: &'a str,
}

#[derive(DataFrameRow)]
#[dataframe(remote = "std::num::Wrapping<i32>")]
struct Count(#[dataframe(rename = "value")] i32);

#[test]
fn local_and_remote_iterators_fill_the_same_companion_without_r() {
    let local: LabelColumns<'_> = [LabelRange {
        start: "a",
        end: "b",
    }]
    .into_iter()
    .collect();
    let remote: LabelColumns<'_> = std::iter::once("a".."b").collect();
    let fields = |row: LabelRange<'static>| (row.start, row.end);
    assert!(
        remote
            .into_iter()
            .map(fields)
            .eq(local.into_iter().map(fields))
    );
}

#[test]
fn borrowed_writers_share_the_schema_but_not_writable_names() {
    use miniextendr_api::{SEXP, SexpExt};

    r_test_utils::with_r_thread(|| {
        let local = [LabelRange {
            start: "local",
            end: "end",
        }];
        let remote = LabelRange::from_remote_ref(&["remote".."end"]).unwrap();
        let sequential = local.as_slice().into_dataframe().unwrap();
        let names = remote.as_sexp().get_names();
        assert_ne!(names, sequential.as_sexp().get_names());
        names.set_string_elt(0, SEXP::charsxp("edited"));
        #[cfg(feature = "rayon")]
        let parallel = local.as_slice().into_dataframe_par().unwrap();
        assert_eq!(remote.names().unwrap(), ["edited", "end"]);
        let check = |frame: miniextendr_api::DataFrame| {
            assert_eq!(frame.names().unwrap(), ["first.label", "end"]);
            assert_eq!(
                frame.column::<String>("first.label").unwrap().unwrap(),
                "local"
            );
        };
        check(sequential);
        #[cfg(feature = "rayon")]
        check(parallel);
    });
}

#[test]
fn remote_frames_outlive_the_input_and_keep_the_local_schema() {
    r_test_utils::with_r_thread(|| {
        let frames = {
            let text = String::from("Δ");
            let rows = vec![text.as_str().."last"];
            let borrowed = LabelRange::from_remote_ref(&rows).unwrap();
            let owned = rows
                .into_iter()
                .filter(|_| true)
                .collect::<LabelColumns<'_>>()
                .into_dataframe()
                .unwrap();
            let local = vec![LabelRange {
                start: &text,
                end: "last",
            }]
            .into_dataframe()
            .unwrap();
            [borrowed, owned, local]
        };
        let single = [std::num::Wrapping(12)]
            .into_iter()
            .collect::<CountDataFrame>()
            .into_dataframe()
            .unwrap();
        assert_eq!(single.column::<Vec<i32>>("value").unwrap().unwrap(), [12]);
        let empty = Count::from_remote_ref(&[]).unwrap();
        assert_eq!(empty.nrow(), 0);
        assert_eq!(empty.names().unwrap(), ["value"]);
        for frame in frames {
            assert_eq!(frame.names().unwrap(), ["first.label", "end"]);
            assert_eq!(
                frame.column::<Vec<String>>("first.label").unwrap().unwrap(),
                ["Δ"]
            );
            assert_eq!(
                frame.column::<Vec<String>>("end").unwrap().unwrap(),
                ["last"]
            );
        }
    });
}

#[cfg(feature = "num-complex")]
#[test]
fn dependency_struct_fields_are_selected_by_name() {
    #[derive(DataFrameRow)]
    #[dataframe(remote = "num_complex::Complex<f64>", nan_as_na)]
    struct Coefficient {
        im: f64,
        #[dataframe(rename = "real.part")]
        re: f64,
    }

    r_test_utils::with_r_thread(|| {
        let values = vec![num_complex::Complex::new(f64::NAN, 1.5)];
        for frame in [
            Coefficient::from_remote_ref(&values).unwrap(),
            values
                .into_iter()
                .collect::<CoefficientDataFrame>()
                .into_dataframe()
                .unwrap(),
        ] {
            assert_eq!(frame.names().unwrap(), ["im", "real.part"]);
            assert_eq!(frame.column::<Vec<f64>>("im").unwrap().unwrap(), [1.5]);
            assert_eq!(
                frame
                    .column::<Vec<Option<f64>>>("real.part")
                    .unwrap()
                    .unwrap(),
                [None]
            );
        }
    });
}

#[cfg(feature = "either")]
#[test]
fn dependency_enum_uses_aligned_columns_and_borrowed_strings() {
    #[derive(DataFrameRow)]
    #[dataframe(remote = "either::Either<i32, String>", tag = "kind")]
    enum Choice {
        Left(#[dataframe(rename = "count")] i32),
        Right(#[dataframe(rename = "label")] String),
    }

    r_test_utils::with_r_thread(|| {
        let values = vec![
            either::Either::Left(7),
            either::Either::Right("λ".to_string()),
        ];
        for frame in [
            Choice::from_remote_ref(&values).unwrap(),
            values
                .into_iter()
                .collect::<ChoiceDataFrame>()
                .into_dataframe()
                .unwrap(),
        ] {
            assert_eq!(
                frame.column::<Vec<String>>("kind").unwrap().unwrap(),
                ["Left", "Right"]
            );
            assert_eq!(
                frame.column::<Vec<Option<i32>>>("count").unwrap().unwrap(),
                [Some(7), None]
            );
            assert_eq!(
                frame
                    .column::<Vec<Option<String>>>("label")
                    .unwrap()
                    .unwrap(),
                [None, Some("λ".to_owned())]
            );
        }
    });
}
