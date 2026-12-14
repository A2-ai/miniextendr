//! Generated tag columns and equivalent standard-library field spellings.
extern crate alloc;
mod r_test_utils;

use miniextendr_api::dataframe::{
    DataFrameShape, FromDataFrame, IntoDataFrame, IntoDataFrameSplit,
};
use miniextendr_api::{DataFrameRow, TryFromSexp};

/// No payload column is available to infer the length.
#[derive(Clone, DataFrameRow)]
#[dataframe(tag = "kind")]
pub struct Marker;

#[test]
fn tag_only_struct_keeps_its_row_count() {
    r_test_utils::with_r_thread(|| {
        for n in [0, 3, 5_000] {
            let rows = vec![Marker; n];
            let check = |frame: miniextendr_api::BuiltDataFrame| {
                assert_eq!(frame.nrow(), n);
                assert_eq!(frame.names().unwrap(), ["kind"]);
                assert_eq!(
                    frame.column::<Vec<String>>("kind").unwrap(),
                    vec!["Marker"; n]
                );
            };
            check(rows.as_slice().into_dataframe().unwrap());
            #[cfg(feature = "rayon")]
            check(rows.clone().into_dataframe_par().unwrap());
            check(rows.into_dataframe().unwrap());
        }
    });
}

#[derive(Clone, Debug, PartialEq, DataFrameRow)]
#[dataframe(align, tag = "kind")]
pub enum KeywordColumns {
    Direct {
        r#gen: i32,
        r#type: String,
    },
    Renamed {
        #[dataframe(rename = "gen")]
        generation: i32,
        #[dataframe(rename = "type")]
        category: String,
    },
}

#[cfg(feature = "rayon")]
#[test]
fn parallel_static_tags_allow_borrowed_text() {
    #[derive(DataFrameRow)]
    #[dataframe(tag = "kind")]
    enum Event<'a> {
        Named { name: &'a str },
        Bare,
    }

    r_test_utils::with_r_thread(|| {
        let frame = {
            let name = String::from("on the stack");
            let events = vec![Event::Named { name: &name }, Event::Bare];
            events.into_dataframe_par().unwrap()
        };
        assert_eq!(
            frame.column::<Vec<String>>("kind").unwrap(),
            ["Named", "Bare"]
        );
        assert_eq!(
            frame.column::<Vec<Option<String>>>("name").unwrap(),
            [Some(String::from("on the stack")), None]
        );
    });
}

#[cfg(feature = "rayon")]
#[test]
fn parallel_tags_follow_variant_order() {
    r_test_utils::with_r_thread(|| {
        let rows: Vec<_> = (0..5_000)
            .map(|i| {
                if i % 2 == 0 {
                    KeywordColumns::Direct {
                        r#gen: i,
                        r#type: String::new(),
                    }
                } else {
                    KeywordColumns::Renamed {
                        generation: i,
                        category: String::new(),
                    }
                }
            })
            .collect();
        let frame = rows.into_dataframe_par().unwrap();
        let tags = frame.column::<Vec<String>>("kind").unwrap();
        assert_eq!(tags, ["Direct", "Renamed"].repeat(2_500));
    });
}

#[test]
fn raw_and_renamed_enum_fields_share_unescaped_r_columns() {
    r_test_utils::with_r_thread(|| {
        let rows = vec![
            KeywordColumns::Direct {
                r#gen: 2,
                r#type: "a".into(),
            },
            KeywordColumns::Renamed {
                generation: 3,
                category: "b".into(),
            },
        ];
        let frame = rows.as_slice().into_dataframe().unwrap();
        assert_eq!(frame.names().unwrap(), ["kind", "gen", "type"]);
        assert_eq!(frame.column::<Vec<i32>>("gen").unwrap(), [2, 3]);
        assert_eq!(Vec::<KeywordColumns>::from_dataframe(*frame).unwrap(), rows);
        #[cfg(feature = "rayon")]
        {
            let frame = rows.clone().into_dataframe_par().unwrap();
            assert_eq!(frame.names().unwrap(), ["kind", "gen", "type"]);
            assert_eq!(
                Vec::<KeywordColumns>::from_dataframe_par(*frame).unwrap(),
                rows
            );
        }
        let DataFrameShape::PerVariantList(parts) = rows.into_dataframe_split() else {
            panic!("expected a frame for each variant");
        };
        assert_eq!(parts.len(), 2);
        for (_, part) in parts {
            assert_eq!(part.names().unwrap(), ["gen", "type"]);
        }
    });
}

#[derive(Clone, Debug, PartialEq, DataFrameRow)]
#[dataframe(align, tag = "kind")]
pub enum Scalars {
    Qualified {
        id: ::core::primitive::i32,
        label: ::alloc::string::String,
    },
    Bare {
        id: i32,
        label: String,
    },
    Empty,
}

#[derive(DataFrameRow)]
#[dataframe(align, tag = "kind", conflicts = "string")]
pub enum CoercionEnabled {
    Qualified { value: std::primitive::i32 },
    Bare { value: i32 },
}

#[derive(DataFrameRow)]
#[dataframe(align, tag = "kind", conflicts = "string")]
pub enum RealConflict {
    Numeric { value: f64 },
    Text { value: String },
}

#[derive(DataFrameRow)]
#[dataframe(align, tag = "kind")]
pub enum Containers {
    Qualified {
        #[dataframe(as_list)]
        values: ::std::vec::Vec<::core::primitive::i32>,
    },
    Bare {
        #[dataframe(as_list)]
        values: Vec<i32>,
    },
}

#[derive(DataFrameRow)]
#[dataframe(align, tag = "kind")]
pub enum Expanded {
    Qualified {
        #[dataframe(expand)]
        values: ::alloc::vec::Vec<::core::primitive::i32>,
    },
    Bare {
        #[dataframe(expand)]
        values: Vec<i32>,
    },
}

#[derive(Clone, DataFrameRow)]
#[dataframe(align, tag = "kind", conflicts = "string")]
pub enum ExpandedConflict {
    Integer {
        fixed: [i32; 2],
        #[dataframe(width = 2)]
        pinned: Vec<i32>,
        #[dataframe(expand)]
        dynamic: Box<[i32]>,
    },
    Double {
        fixed: [f64; 2],
        #[dataframe(width = 2)]
        pinned: Vec<f64>,
        #[dataframe(expand)]
        dynamic: Box<[f64]>,
    },
    Absent,
}

#[test]
fn expanded_conflicts_keep_each_cell_and_padding_across_row_paths() {
    r_test_utils::with_r_thread(|| {
        let rows = vec![
            ExpandedConflict::Integer {
                fixed: [1, 2],
                pinned: vec![3],
                dynamic: vec![4, 5].into_boxed_slice(),
            },
            ExpandedConflict::Double {
                fixed: [1.5, 2.5],
                pinned: vec![3.5, 4.5],
                dynamic: vec![5.5].into_boxed_slice(),
            },
            ExpandedConflict::Absent,
        ];
        let check = |frame: miniextendr_api::dataframe::BuiltDataFrame| {
            for (name, first, second) in [
                ("fixed_1", Some("1"), Some("1.5")),
                ("fixed_2", Some("2"), Some("2.5")),
                ("pinned_1", Some("3"), Some("3.5")),
                ("pinned_2", None, Some("4.5")),
                ("dynamic_1", Some("4"), Some("5.5")),
                ("dynamic_2", Some("5"), None),
            ] {
                assert_eq!(
                    frame.column::<Vec<Option<String>>>(name).unwrap(),
                    [first, second, None].map(|cell| cell.map(str::to_owned)),
                    "{name}",
                );
            }
        };
        check(rows.as_slice().into_dataframe().unwrap());
        check(rows.clone().into_dataframe().unwrap());
        #[cfg(feature = "rayon")]
        check(rows.into_dataframe_par().unwrap());
    });
}

// A `$t:ty` fragment reaches the derive inside an invisible group.
macro_rules! from_macro {
    ($t:ty, $optional:ty, $series:ty) => {
        #[derive(Clone, Debug, PartialEq, DataFrameRow)]
        #[dataframe(align, tag = "kind")]
        pub enum FromMacro {
            Generated { id: $t },
            Written { id: i32 },
        }

        #[derive(Clone, Debug, PartialEq, DataFrameRow)]
        pub struct MacroFields {
            optional: $optional,
            #[dataframe(expand)]
            series: $series,
        }
    };
}
from_macro!(::core::primitive::i32, Option<i32>, Vec<i32>);

#[test]
fn equivalent_scalar_spellings_keep_native_columns_and_roundtrip() {
    r_test_utils::with_r_thread(|| {
        let rows = vec![
            Scalars::Qualified {
                id: 1,
                label: "first".into(),
            },
            Scalars::Bare {
                id: 2,
                label: "second".into(),
            },
            Scalars::Empty,
        ];
        let frame = rows.clone().into_dataframe().unwrap();
        assert_eq!(
            frame.column::<Vec<Option<i32>>>("id").unwrap(),
            [Some(1), Some(2), None]
        );
        assert_eq!(
            frame.column::<Vec<Option<String>>>("label").unwrap(),
            [Some("first".into()), Some("second".into()), None]
        );
        assert_eq!(Vec::<Scalars>::from_dataframe(*frame).unwrap(), rows);
        #[cfg(feature = "rayon")]
        {
            let frame = rows.clone().into_dataframe_par().unwrap();
            assert_eq!(Vec::<Scalars>::from_dataframe_par(*frame).unwrap(), rows);
        }
    });
}

#[test]
fn macro_fragment_types_share_the_written_column() {
    r_test_utils::with_r_thread(|| {
        let rows = vec![FromMacro::Generated { id: 1 }, FromMacro::Written { id: 2 }];
        let frame = rows.clone().into_dataframe().unwrap();
        assert_eq!(frame.column::<Vec<i32>>("id").unwrap(), [1, 2]);
        assert_eq!(Vec::<FromMacro>::from_dataframe(*frame).unwrap(), rows);
        #[cfg(feature = "rayon")]
        {
            let frame = rows.clone().into_dataframe_par().unwrap();
            assert_eq!(Vec::<FromMacro>::from_dataframe_par(*frame).unwrap(), rows);
        }

        let rows = vec![
            MacroFields {
                optional: None,
                series: vec![1, 2],
            },
            MacroFields {
                optional: Some(3),
                series: vec![4],
            },
        ];
        let frame = rows.clone().into_dataframe().unwrap();
        assert_eq!(
            frame.column::<Vec<Option<i32>>>("series_2").unwrap(),
            [Some(2), None]
        );
        assert_eq!(Vec::<MacroFields>::from_dataframe(*frame).unwrap(), rows);
    });
}

#[test]
fn string_conflicts_coerce_only_different_types() {
    r_test_utils::with_r_thread(|| {
        let frame = vec![
            CoercionEnabled::Qualified { value: 1 },
            CoercionEnabled::Bare { value: 2 },
        ]
        .into_dataframe()
        .unwrap();
        assert_eq!(frame.column::<Vec<i32>>("value").unwrap(), [1, 2]);
        let frame = vec![
            RealConflict::Numeric { value: 1.5 },
            RealConflict::Text {
                value: "text".into(),
            },
        ]
        .into_dataframe()
        .unwrap();
        assert_eq!(
            frame.column::<Vec<String>>("value").unwrap(),
            ["1.5", "text"]
        );
    });
}

#[test]
fn qualified_containers_merge_static_and_dynamic_columns() {
    r_test_utils::with_r_thread(|| {
        let frame = vec![
            Containers::Qualified { values: vec![1, 2] },
            Containers::Bare { values: vec![3] },
        ]
        .into_dataframe()
        .unwrap();
        let values = Vec::<Vec<i32>>::try_from_sexp(frame.column_raw("values").unwrap()).unwrap();
        assert_eq!(values, [vec![1, 2], vec![3]]);
        let frame = vec![
            Expanded::Qualified { values: vec![1, 2] },
            Expanded::Bare { values: vec![3] },
        ]
        .into_dataframe()
        .unwrap();
        assert_eq!(
            frame.column::<Vec<Option<i32>>>("values_1").unwrap(),
            [Some(1), Some(3)]
        );
        assert_eq!(
            frame.column::<Vec<Option<i32>>>("values_2").unwrap(),
            [Some(2), None]
        );
    });
}
