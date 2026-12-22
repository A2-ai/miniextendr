//! Enum split partitions for every field shape, from owned and borrowed rows:
//! column names and types, width padding, `nan_as_na`, nested and map
//! columns, and zero-row partitions for absent variants.
use crate::r_test_utils;

use std::collections::BTreeMap;

use SEXPTYPE::{INTSXP, REALSXP, STRSXP, VECSXP};
use miniextendr_api::dataframe::{DataFrameShape, IntoDataFrame, IntoDataFrameSplit};
use miniextendr_api::{
    BuiltDataFrame, DataFrameRow, FactorVec, IntoList, IsNA, RNativeType, SEXPTYPE, SexpExt,
};

// region: Rows

#[derive(Clone, DataFrameRow)]
pub struct Inner {
    pub q: i32,
    pub label: String,
}

#[derive(Clone, Copy, Debug, PartialEq, DataFrameRow)]
pub enum Level {
    Low,
    High,
}

#[derive(Clone, IntoList)]
pub struct Listed {
    pub p: f64,
}

/// One variant per kind of split column: scalars and fixed arrays, `width`
/// expansions, `expand` expansions, nested rows with maps, factors and list
/// cells, and a variant without fields.
#[derive(Clone, DataFrameRow)]
#[dataframe(tag = "kind")]
pub enum Event<'a> {
    Fixed {
        id: i32,
        name: String,
        #[dataframe(nan_as_na)]
        value: f64,
        pair: [String; 2],
        #[dataframe(nan_as_na)]
        nums: [f64; 2],
        borrowed_pair: &'a [f64; 2],
    },
    Padded {
        #[dataframe(width = 3)]
        words: Vec<String>,
        #[dataframe(width = 2, nan_as_na)]
        samples: Vec<f64>,
        #[dataframe(width = 2)]
        borrowed_firsts: &'a [i32],
        #[dataframe(width = 2)]
        boxed: Box<[f64]>,
    },
    Auto {
        #[dataframe(expand)]
        tags: Vec<String>,
        #[dataframe(expand, nan_as_na)]
        curve: Vec<f64>,
        #[dataframe(expand)]
        borrowed_rest: &'a [i32],
    },
    Nested {
        inner: Inner,
        attrs: BTreeMap<String, String>,
        counts: BTreeMap<i32, f64>,
        #[dataframe(as_factor)]
        level: Level,
        #[dataframe(as_list)]
        listed: Listed,
    },
    Empty,
}

const FIXED: [&str; 9] = [
    "id",
    "name",
    "value",
    "pair_1",
    "pair_2",
    "nums_1",
    "nums_2",
    "borrowed_pair_1",
    "borrowed_pair_2",
];
const FIXED_TYPES: [SEXPTYPE; 9] = [
    INTSXP, STRSXP, REALSXP, STRSXP, STRSXP, REALSXP, REALSXP, REALSXP, REALSXP,
];
const PADDED: [&str; 9] = [
    "words_1",
    "words_2",
    "words_3",
    "samples_1",
    "samples_2",
    "borrowed_firsts_1",
    "borrowed_firsts_2",
    "boxed_1",
    "boxed_2",
];
const PADDED_TYPES: [SEXPTYPE; 9] = [
    STRSXP, STRSXP, STRSXP, REALSXP, REALSXP, INTSXP, INTSXP, REALSXP, REALSXP,
];
const NESTED: [&str; 8] = [
    "inner_q",
    "inner_label",
    "attrs_keys",
    "attrs_values",
    "counts_keys",
    "counts_values",
    "level",
    "listed",
];
const NESTED_TYPES: [SEXPTYPE; 8] = [
    INTSXP, STRSXP, VECSXP, VECSXP, VECSXP, VECSXP, INTSXP, VECSXP,
];

static PAIR_A: [f64; 2] = [1.5, f64::NAN];
static PAIR_B: [f64; 2] = [-0.0, f64::INFINITY];
static INTS: [i32; 4] = [7, 8, 9, 10];

fn fixed(id: i32, name: &str, value: f64, pair: &'static [f64; 2]) -> Event<'static> {
    Event::Fixed {
        id,
        name: name.to_string(),
        value,
        pair: [format!("{name}-1"), String::new()],
        nums: [value, f64::R_NA],
        borrowed_pair: pair,
    }
}

fn padded(words: &[&str], samples: Vec<f64>, n: usize) -> Event<'static> {
    Event::Padded {
        words: words.iter().map(ToString::to_string).collect(),
        samples,
        borrowed_firsts: &INTS[..n],
        boxed: vec![0.25; n].into_boxed_slice(),
    }
}

/// Two or three rows of every variant, interleaved.
fn mixed_rows() -> Vec<Event<'static>> {
    vec![
        fixed(1, "é", f64::NAN, &PAIR_A),
        padded(&["a"], vec![f64::NAN], 1),
        Event::Auto {
            tags: vec!["t1".into(), "t2".into(), "λ".into()],
            curve: vec![1.0, f64::NAN],
            borrowed_rest: &INTS[..3],
        },
        Event::Nested {
            inner: Inner {
                q: 3,
                label: "Å".into(),
            },
            attrs: BTreeMap::from([("a".into(), "α".into()), ("b".into(), String::new())]),
            counts: BTreeMap::from([(1, 0.5), (2, f64::NAN)]),
            level: Level::High,
            listed: Listed { p: 2.5 },
        },
        Event::Empty,
        fixed(2, "", 4.0, &PAIR_B),
        padded(&["w", "x", "y", "z"], vec![1.0, 2.0, 3.0], 4),
        padded(&[], Vec::new(), 0),
        Event::Auto {
            tags: Vec::new(),
            curve: vec![f64::R_NA],
            borrowed_rest: &INTS[..0],
        },
        Event::Nested {
            inner: Inner {
                q: -1,
                label: String::new(),
            },
            attrs: BTreeMap::new(),
            counts: BTreeMap::new(),
            level: Level::Low,
            listed: Listed { p: f64::NAN },
        },
        Event::Empty,
    ]
}

// endregion

// region: Reading partitions

/// The partitions of a split, in variant order.
fn partitions(split: DataFrameShape) -> [BuiltDataFrame; 5] {
    let DataFrameShape::PerVariantList(parts) = split else {
        panic!("expected a frame for each variant");
    };
    let names: Vec<&str> = parts.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["fixed", "padded", "auto", "nested", "empty"]);
    let frames: Vec<BuiltDataFrame> = parts.into_iter().map(|(_, frame)| frame).collect();
    let Ok(frames) = <[BuiltDataFrame; 5]>::try_from(frames) else {
        unreachable!("five names were checked");
    };
    frames
}

/// The R type of each column, in column order.
fn types(frame: &BuiltDataFrame) -> Vec<SEXPTYPE> {
    let names = frame.names().unwrap();
    names
        .iter()
        .map(|name| frame.column_raw(name).unwrap().type_of())
        .collect()
}

/// Each cell of a double column: `NA` for R's missing value, `NaN` for a
/// value that is not a number, otherwise the number.
fn doubles(frame: &BuiltDataFrame, name: &str) -> Vec<String> {
    let column = frame.column::<Vec<f64>>(name).unwrap().unwrap();
    column
        .into_iter()
        .map(|x| {
            if x.is_na() {
                "NA".to_string()
            } else if x.is_nan() {
                "NaN".to_string()
            } else {
                x.to_string()
            }
        })
        .collect()
}

// endregion

#[test]
fn every_field_shape_splits_with_its_values_from_owned_and_borrowed_rows() {
    r_test_utils::with_r_thread(|| {
        let rows = mixed_rows();
        for split in [
            rows.clone().into_dataframe_split(),
            rows.as_slice().into_dataframe_split(),
            (&rows).into_dataframe_split(),
        ] {
            let [fixed, padded, auto, nested, empty] = partitions(split);

            assert_eq!(fixed.nrow(), 2);
            assert_eq!(fixed.names().unwrap(), FIXED);
            assert_eq!(types(&fixed), FIXED_TYPES);
            assert_eq!(fixed.column::<Vec<i32>>("id").unwrap().unwrap(), [1, 2]);
            assert_eq!(
                fixed.column::<Vec<String>>("name").unwrap().unwrap(),
                ["é", ""]
            );
            assert_eq!(doubles(&fixed, "value"), ["NA", "4"]);
            assert_eq!(
                fixed.column::<Vec<String>>("pair_1").unwrap().unwrap(),
                ["é-1", "-1"]
            );
            assert_eq!(
                fixed.column::<Vec<String>>("pair_2").unwrap().unwrap(),
                ["", ""]
            );
            assert_eq!(doubles(&fixed, "nums_1"), ["NA", "4"]);
            assert_eq!(doubles(&fixed, "nums_2"), ["NA", "NA"]);
            // Without `nan_as_na` a NaN stays NaN.
            assert_eq!(doubles(&fixed, "borrowed_pair_1"), ["1.5", "-0"]);
            assert_eq!(doubles(&fixed, "borrowed_pair_2"), ["NaN", "inf"]);

            // Short rows pad with NA; long rows keep the first `width` elements.
            assert_eq!(padded.nrow(), 3);
            assert_eq!(padded.names().unwrap(), PADDED);
            assert_eq!(types(&padded), PADDED_TYPES);
            assert_eq!(
                padded
                    .column::<Vec<Option<String>>>("words_1")
                    .unwrap()
                    .unwrap(),
                [Some("a".into()), Some("w".into()), None]
            );
            assert_eq!(
                padded
                    .column::<Vec<Option<String>>>("words_3")
                    .unwrap()
                    .unwrap(),
                [None, Some("y".into()), None]
            );
            assert_eq!(doubles(&padded, "samples_1"), ["NA", "1", "NA"]);
            assert_eq!(doubles(&padded, "samples_2"), ["NA", "2", "NA"]);
            assert_eq!(
                padded
                    .column::<Vec<Option<i32>>>("borrowed_firsts_1")
                    .unwrap()
                    .unwrap(),
                [Some(7), Some(7), None]
            );
            assert_eq!(
                padded
                    .column::<Vec<Option<i32>>>("borrowed_firsts_2")
                    .unwrap()
                    .unwrap(),
                [None, Some(8), None]
            );
            assert_eq!(doubles(&padded, "boxed_1"), ["0.25", "0.25", "NA"]);
            assert_eq!(doubles(&padded, "boxed_2"), ["NA", "0.25", "NA"]);

            // `expand` takes its width from the variant's longest row.
            assert_eq!(auto.nrow(), 2);
            assert_eq!(
                auto.names().unwrap(),
                [
                    "tags_1",
                    "tags_2",
                    "tags_3",
                    "curve_1",
                    "curve_2",
                    "borrowed_rest_1",
                    "borrowed_rest_2",
                    "borrowed_rest_3",
                ]
            );
            assert_eq!(
                types(&auto),
                [
                    STRSXP, STRSXP, STRSXP, REALSXP, REALSXP, INTSXP, INTSXP, INTSXP
                ]
            );
            assert_eq!(
                auto.column::<Vec<Option<String>>>("tags_3")
                    .unwrap()
                    .unwrap(),
                [Some("λ".into()), None]
            );
            assert_eq!(doubles(&auto, "curve_1"), ["1", "NA"]);
            assert_eq!(doubles(&auto, "curve_2"), ["NA", "NA"]);
            assert_eq!(
                auto.column::<Vec<Option<i32>>>("borrowed_rest_3")
                    .unwrap()
                    .unwrap(),
                [Some(9), None]
            );

            assert_eq!(nested.nrow(), 2);
            assert_eq!(nested.names().unwrap(), NESTED);
            assert_eq!(types(&nested), NESTED_TYPES);
            assert_eq!(
                nested.column::<Vec<i32>>("inner_q").unwrap().unwrap(),
                [3, -1]
            );
            assert_eq!(
                nested
                    .column::<Vec<String>>("inner_label")
                    .unwrap()
                    .unwrap(),
                ["Å", ""]
            );
            assert_eq!(
                nested
                    .column::<Vec<Vec<String>>>("attrs_keys")
                    .unwrap()
                    .unwrap(),
                [vec!["a".to_string(), "b".into()], Vec::new()]
            );
            assert_eq!(
                nested
                    .column::<Vec<Vec<String>>>("attrs_values")
                    .unwrap()
                    .unwrap(),
                [vec!["α".to_string(), String::new()], Vec::new()]
            );
            assert_eq!(
                nested
                    .column::<Vec<Vec<i32>>>("counts_keys")
                    .unwrap()
                    .unwrap(),
                [vec![1, 2], Vec::new()]
            );
            // Map values keep NaN: `nan_as_na` is not set on them.
            let counts = nested
                .column::<Vec<Vec<f64>>>("counts_values")
                .unwrap()
                .unwrap();
            assert_eq!(counts[0][0], 0.5);
            assert!(counts[0][1].is_nan() && !counts[0][1].is_na());
            assert!(counts[1].is_empty());
            assert!(nested.column_raw("level").unwrap().is_factor());
            assert_eq!(
                nested
                    .column::<FactorVec<Level>>("level")
                    .unwrap()
                    .unwrap()
                    .0,
                [Level::High, Level::Low]
            );

            assert_eq!(empty.nrow(), 2);
            assert_eq!(empty.ncol(), 0);
        }
    });
}

#[test]
fn absent_variants_split_to_zero_row_frames_with_typed_columns() {
    r_test_utils::with_r_thread(|| {
        let one_padded = vec![padded(&["a", "b"], vec![f64::NAN, 1.0], 2)];
        for rows in [one_padded, Vec::new()] {
            for split in [
                rows.clone().into_dataframe_split(),
                rows.as_slice().into_dataframe_split(),
                (&rows).into_dataframe_split(),
            ] {
                let [fixed, padded, auto, nested, empty] = partitions(split);
                assert_eq!(fixed.nrow(), 0);
                assert_eq!(fixed.names().unwrap(), FIXED);
                assert_eq!(types(&fixed), FIXED_TYPES);
                assert_eq!(padded.nrow(), rows.len());
                assert_eq!(padded.names().unwrap(), PADDED);
                assert_eq!(types(&padded), PADDED_TYPES);
                assert_eq!(nested.nrow(), 0);
                assert_eq!(nested.names().unwrap(), NESTED);
                assert_eq!(types(&nested), NESTED_TYPES);
                assert!(nested.column_raw("level").unwrap().is_factor());
                // An `expand` field's width comes from the rows, so a variant
                // without rows has no columns.
                assert_eq!(auto.nrow(), 0);
                assert_eq!(auto.ncol(), 0);
                assert_eq!(empty.nrow(), 0);
                assert_eq!(empty.ncol(), 0);
                if rows.len() == 1 {
                    assert_eq!(
                        padded
                            .column::<Vec<Option<String>>>("words_3")
                            .unwrap()
                            .unwrap(),
                        [None]
                    );
                    assert_eq!(doubles(&padded, "samples_1"), ["NA"]);
                    assert_eq!(doubles(&padded, "samples_2"), ["1"]);
                }
            }
        }
    });
}

#[test]
fn borrowed_splits_and_fills_equal_the_owned_ones_at_size() {
    r_test_utils::with_r_thread(|| {
        let rows: Vec<Event<'static>> = (0..6000)
            .map(|i| match i % 5 {
                0 => fixed(i, "big", f64::from(i), &PAIR_A),
                1 => padded(&["p"], vec![f64::from(i)], 1),
                2 => Event::Auto {
                    tags: vec![format!("t{i}")],
                    curve: vec![f64::from(i)],
                    borrowed_rest: &INTS[..2],
                },
                3 => Event::Nested {
                    inner: Inner {
                        q: i,
                        label: format!("n{i}"),
                    },
                    attrs: BTreeMap::from([("k".into(), format!("v{i}"))]),
                    counts: BTreeMap::from([(i, 1.0)]),
                    level: Level::Low,
                    listed: Listed { p: 1.0 },
                },
                _ => Event::Empty,
            })
            .collect();

        let owned = partitions(rows.clone().into_dataframe_split());
        for frame in &owned {
            assert_eq!(frame.nrow(), 1200);
        }
        let ids: Vec<i32> = (0..6000).step_by(5).collect();
        assert_eq!(owned[0].column::<Vec<i32>>("id").unwrap().unwrap(), ids);
        for borrowed in [
            partitions(rows.as_slice().into_dataframe_split()),
            partitions((&rows).into_dataframe_split()),
        ] {
            for (owned, borrowed) in owned.iter().zip(&borrowed) {
                assert!(owned.as_sexp().is_identical(borrowed.as_sexp()));
            }
        }

        let aligned = rows.clone().into_dataframe().unwrap();
        assert_eq!(aligned.nrow(), 6000);
        assert_eq!(
            aligned.column::<Vec<String>>("kind").unwrap().unwrap()[..5],
            ["Fixed", "Padded", "Auto", "Nested", "Empty"]
        );
        for frame in [
            rows.as_slice().into_dataframe().unwrap(),
            (&rows).into_dataframe().unwrap(),
            #[cfg(feature = "rayon")]
            rows.clone().into_dataframe_par().unwrap(),
            #[cfg(feature = "rayon")]
            rows.as_slice().into_dataframe_par().unwrap(),
        ] {
            assert!(aligned.as_sexp().is_identical(frame.as_sexp()));
        }
    });
}
