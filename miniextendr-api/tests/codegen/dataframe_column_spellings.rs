//! Generated tag columns, R labels and the Rust spellings of column names and types.
extern crate alloc;
use crate::r_test_utils;

use miniextendr_api::dataframe::{
    DataFrameShape, FromDataFrame, IntoDataFrame, IntoDataFrameSplit,
};
use miniextendr_api::markers::FrameColumn;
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
            let check = |frame: miniextendr_api::DataFrame| {
                assert_eq!(frame.nrow(), n);
                assert_eq!(frame.names().unwrap(), ["kind"]);
                assert_eq!(
                    frame.column::<Vec<String>>("kind").unwrap().unwrap(),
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
#[dataframe(name = "Readings")]
pub struct Reading {
    #[dataframe(rename = "a.b")]
    left: i32,
    a_b: i32,
    #[dataframe(rename = "self")]
    own: String,
    #[dataframe(rename = "gen")]
    generation: i32,
    #[dataframe(rename = "r#gen")]
    literal: i32,
    #[dataframe(rename = " \"{m/s}\" \\ ")]
    speed: i32,
    __mx_column_0: i32,
}

#[test]
fn r_labels_do_not_capture_real_companion_fields() {
    r_test_utils::with_r_thread(|| {
        let rows = vec![Reading {
            left: 1,
            a_b: 2,
            own: "here".into(),
            generation: 3,
            literal: 4,
            speed: 5,
            __mx_column_0: 6,
        }];
        let labels = [
            "a.b",
            "a_b",
            "self",
            "gen",
            "r#gen",
            " \"{m/s}\" \\ ",
            "__mx_column_0",
        ];
        assert_eq!(Reading::FIELDS, labels);
        let columns = Readings::from(rows.clone());
        assert_eq!(columns.a_b, [2]);
        assert_eq!(columns.r#gen, [3]);
        assert_eq!(columns.__mx_column_0, [6]);
        assert_eq!(columns.into_iter().collect::<Vec<_>>(), rows);
        for frame in [
            rows.clone().into_dataframe().unwrap(),
            rows.as_slice().into_dataframe().unwrap(),
            #[cfg(feature = "rayon")]
            rows.clone().into_dataframe_par().unwrap(),
        ] {
            assert_eq!(frame.names().unwrap(), labels);
            assert_eq!(Vec::<Reading>::from_dataframe(&frame).unwrap(), rows);
        }
    });
}

#[derive(Clone, Debug, PartialEq, DataFrameRow)]
#[dataframe(tag = "row kind")]
pub enum Measure {
    Pair {
        #[dataframe(rename = "a.b")]
        values: [i32; 2],
        a_b: i32,
        #[dataframe(rename = "_tag")]
        tag_id: i32,
    },
    Separate(
        #[dataframe(rename = "a.b_1")] i32,
        #[dataframe(rename = "a.b_2")] i32,
        #[dataframe(rename = "a_b")] i32,
        #[dataframe(rename = "_tag")] i32,
    ),
}

#[test]
fn enum_variants_align_on_the_final_label_and_split_in_field_order() {
    r_test_utils::with_r_thread(|| {
        let rows = vec![
            Measure::Pair {
                values: [1, 2],
                a_b: 3,
                tag_id: 7,
            },
            Measure::Separate(4, 5, 6, 8),
        ];
        assert_eq!(Measure::TAG, "row kind");
        for frame in [
            rows.clone().into_dataframe().unwrap(),
            rows.as_slice().into_dataframe().unwrap(),
            #[cfg(feature = "rayon")]
            rows.clone().into_dataframe_par().unwrap(),
        ] {
            assert_eq!(
                frame.names().unwrap(),
                ["row kind", "a.b_1", "a.b_2", "a_b", "_tag"]
            );
            assert_eq!(frame.column::<Vec<i32>>("a.b_2").unwrap().unwrap(), [2, 5]);
            assert_eq!(Vec::<Measure>::from_dataframe(&frame).unwrap(), rows);
            #[cfg(feature = "rayon")]
            assert_eq!(Vec::<Measure>::from_dataframe_par(&frame).unwrap(), rows);
        }
        let DataFrameShape::PerVariantList(parts) = rows.into_dataframe_split() else {
            panic!("expected a frame for each variant");
        };
        assert_eq!(parts.len(), 2);
        for (_, part) in parts {
            assert_eq!(part.names().unwrap(), ["a.b_1", "a.b_2", "a_b", "_tag"]);
        }
    });
}

#[derive(Clone, Debug, PartialEq, DataFrameRow)]
pub struct Item {
    #[dataframe(rename = "unit.cost")]
    cost: i32,
}

#[derive(Clone, Debug, PartialEq, DataFrameRow)]
pub struct Cart {
    #[dataframe(rename = "line item")]
    item: Item,
    #[dataframe(rename = "price.usd", width = 2)]
    prices: Vec<i32>,
    #[dataframe(rename = "tax %", expand)]
    rates: Vec<i32>,
    #[dataframe(rename = "key map")]
    codes: std::collections::BTreeMap<i32, i32>,
}

#[derive(Clone, Debug, PartialEq, DataFrameRow)]
#[dataframe(tag = "cart type")]
pub enum Sale {
    Order {
        #[dataframe(rename = "line item")]
        item: Item,
        #[dataframe(rename = "price.usd", width = 2)]
        prices: Vec<i32>,
        #[dataframe(rename = "tax %", expand)]
        rates: Vec<i32>,
        #[dataframe(rename = "key map")]
        codes: std::collections::BTreeMap<i32, i32>,
    },
}

#[test]
fn map_pair_errors_cover_renamed_fields_and_shared_variants() {
    use std::collections::BTreeMap;

    #[derive(Debug, DataFrameRow)]
    struct Pair {
        #[dataframe(rename = "count map")]
        left: BTreeMap<i32, i32>,
        right: std::collections::HashMap<i32, i32>,
    }

    #[derive(Debug, DataFrameRow)]
    #[dataframe(tag = "kind")]
    enum Shared {
        First { right: BTreeMap<i32, i32> },
        Second { right: BTreeMap<i32, i32> },
        Empty,
    }

    r_test_utils::with_r_thread(|| {
        let source = unsafe {
            miniextendr_api::OwnedProtect::new(
                miniextendr_api::expression::r_eval_str_global(
                    r#"data.frame(kind=c('First','Empty','Second'), check.names=FALSE,
                       `count map_keys`=I(list(1:2,1L,1L)), `count map_values`=I(list(1L,1L,1L)),
                       right_keys=I(list(1L,1L,1L)), right_values=I(list(1:2,1:2,1:2)))"#,
                )
                .unwrap(),
            )
        };
        let frame = miniextendr_api::DataFrame::try_from_sexp(source.get()).unwrap();
        let pair = Vec::<Pair>::from_dataframe(&frame).unwrap_err().to_string();
        assert!(pair.contains("map column `count map`: key count 2, value count 1 (row 1); map column `right`: key count 1, value count 2 (rows 1, 2, 3)"), "{pair}");
        let shared = Vec::<Shared>::from_dataframe(&frame)
            .unwrap_err()
            .to_string();
        assert!(
            shared.contains("map column `right`: key count 1, value count 2 (rows 1, 3)"),
            "{shared}"
        );
        #[cfg(feature = "rayon")]
        {
            assert_eq!(
                Vec::<Pair>::from_dataframe_par(&frame)
                    .unwrap_err()
                    .to_string(),
                pair
            );
            assert_eq!(
                Vec::<Shared>::from_dataframe_par(&frame)
                    .unwrap_err()
                    .to_string(),
                shared
            );
        }

        let duplicates = unsafe {
            miniextendr_api::OwnedProtect::new(
                miniextendr_api::expression::r_eval_str_global(
                    r#"data.frame(kind=c('First','Empty','Second'), check.names=FALSE,
                       `count map_keys`=I(list(1:10,1L,c(3L,3L))),
                       `count map_values`=I(list(1:10,1L,1L)),
                       right_keys=I(list(c(1:10,1L),c(2L,2L),c(4L,5L,4L))),
                       right_values=I(list(1:11,1:2,1:3)))"#,
                )
                .unwrap(),
            )
        };
        let frame = miniextendr_api::DataFrame::try_from_sexp(duplicates.get()).unwrap();
        let pair = Vec::<Pair>::from_dataframe(&frame).unwrap_err().to_string();
        assert!(pair.contains("map column `count map`: key count 2, value count 1 (row 3); map column `count map`: duplicate keys (row 3); map column `right`: duplicate keys (rows 1, 2, 3)"), "{pair}");
        let shared = Vec::<Shared>::from_dataframe(&frame)
            .unwrap_err()
            .to_string();
        assert!(
            shared.contains("map column `right`: duplicate keys (rows 1, 3)"),
            "{shared}"
        );
        #[cfg(feature = "rayon")]
        {
            assert_eq!(
                Vec::<Pair>::from_dataframe_par(&frame)
                    .unwrap_err()
                    .to_string(),
                pair
            );
            assert_eq!(
                Vec::<Shared>::from_dataframe_par(&frame)
                    .unwrap_err()
                    .to_string(),
                shared
            );
        }
    });
}

#[test]
fn suffixed_and_nested_labels_survive_both_reader_and_split_paths() {
    r_test_utils::with_r_thread(|| {
        let cart = Cart {
            item: Item { cost: 50 },
            prices: vec![7],
            rates: vec![8, 9],
            codes: [(6, 2)].into(),
        };
        let labels = [
            "line item_unit.cost",
            "price.usd_1",
            "price.usd_2",
            "tax %_1",
            "tax %_2",
            "key map_keys",
            "key map_values",
        ];
        for frame in [
            vec![cart.clone()].into_dataframe().unwrap(),
            std::slice::from_ref(&cart).into_dataframe().unwrap(),
            #[cfg(feature = "rayon")]
            vec![cart.clone()].into_dataframe_par().unwrap(),
        ] {
            assert_eq!(frame.names().unwrap(), labels);
            assert_eq!(
                Vec::<Cart>::from_dataframe(&frame).unwrap(),
                std::slice::from_ref(&cart)
            );
        }
        for metadata in [Cart::COLUMNS, Sale::COLUMNS] {
            assert!(
                metadata
                    .iter()
                    .any(|c| matches!(c, FrameColumn::Expanded("tax %_")))
            );
            assert!(
                metadata
                    .iter()
                    .any(|c| matches!(c, FrameColumn::Nested("line item_", _)))
            );
            assert!(
                metadata
                    .iter()
                    .any(|c| matches!(c, FrameColumn::Name("key map_keys")))
            );
        }
        let rows = vec![Sale::Order {
            item: cart.item,
            prices: cart.prices,
            rates: cart.rates,
            codes: cart.codes,
        }];
        for frame in [
            rows.clone().into_dataframe().unwrap(),
            rows.as_slice().into_dataframe().unwrap(),
            #[cfg(feature = "rayon")]
            rows.clone().into_dataframe_par().unwrap(),
        ] {
            assert_eq!(Vec::<Sale>::from_dataframe(&frame).unwrap(), rows);
        }
        let DataFrameShape::Bare(part) = rows.into_dataframe_split() else {
            panic!("a single-variant enum splits to a bare frame");
        };
        assert_eq!(part.names().unwrap(), labels);
    });
}

#[derive(Clone, Debug, PartialEq, DataFrameRow)]
#[dataframe(tag = "source")]
pub enum Entry {
    Debit { item: Item },
    Credit { item: Item },
    Skip,
}

#[test]
fn shared_nested_fields_follow_their_tags_across_selection_pages() {
    r_test_utils::with_r_thread(|| {
        for period in [1, 2, 5, 1031] {
            let entries: Vec<_> = (0..2053)
                .map(|cost| match cost % period {
                    0 => Entry::Debit {
                        item: Item { cost },
                    },
                    1 if period > 2 => Entry::Credit {
                        item: Item { cost },
                    },
                    _ => Entry::Skip,
                })
                .collect();
            let df = entries.as_slice().into_dataframe().unwrap();
            assert_eq!(Vec::<Entry>::from_dataframe(&df).unwrap(), entries);
            #[cfg(feature = "rayon")]
            assert_eq!(Vec::<Entry>::from_dataframe_par(&df).unwrap(), entries);
        }
        let absent = vec![Entry::Skip]
            .into_dataframe()
            .unwrap()
            .select(&["source"]);
        assert_eq!(
            Vec::<Entry>::from_dataframe(&absent).unwrap(),
            [Entry::Skip]
        );
        let missing = vec![Entry::Debit {
            item: Item { cost: 1 },
        }]
        .into_dataframe()
        .unwrap()
        .select(&["source"]);
        let error = Vec::<Entry>::from_dataframe(&missing)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("struct column `item`: no columns with prefix `item_` found"),
            "{error}"
        );
    });
}

/// A struct's tag adds no `_tag` field, so a column may use that label.
#[derive(Clone, DataFrameRow)]
#[dataframe(tag = "kind")]
pub struct Receipt {
    _tag: i32,
    #[dataframe(rename = "a.b")]
    ab: String,
    #[dataframe(rename = "self")]
    own: f64,
    detail: Option<Item>,
}

#[test]
fn tagged_structs_and_optional_nested_rows_keep_their_labels() {
    r_test_utils::with_r_thread(|| {
        let rows = vec![
            Receipt {
                _tag: 1,
                ab: "x".into(),
                own: 0.5,
                detail: Some(Item { cost: 2 }),
            },
            Receipt {
                _tag: 2,
                ab: String::new(),
                own: 1.5,
                detail: None,
            },
        ];
        for frame in [
            rows.clone().into_dataframe().unwrap(),
            rows.as_slice().into_dataframe().unwrap(),
            (&rows).into_dataframe().unwrap(),
            #[cfg(feature = "rayon")]
            rows.clone().into_dataframe_par().unwrap(),
            #[cfg(feature = "rayon")]
            rows.as_slice().into_dataframe_par().unwrap(),
        ] {
            assert_eq!(
                frame.names().unwrap(),
                ["kind", "_tag", "a.b", "self", "detail_unit.cost"]
            );
            assert_eq!(
                frame.column::<Vec<String>>("kind").unwrap().unwrap(),
                ["Receipt", "Receipt"]
            );
            assert_eq!(frame.column::<Vec<i32>>("_tag").unwrap().unwrap(), [1, 2]);
            assert_eq!(
                frame.column::<Vec<String>>("a.b").unwrap().unwrap(),
                ["x", ""]
            );
            assert_eq!(
                frame.column::<Vec<f64>>("self").unwrap().unwrap(),
                [0.5, 1.5]
            );
            assert_eq!(
                frame
                    .column::<Vec<Option<i32>>>("detail_unit.cost")
                    .unwrap()
                    .unwrap(),
                [Some(2), None]
            );
        }
    });
}

#[derive(Clone, DataFrameRow)]
#[dataframe(tag = "row kind")]
pub enum Delivery {
    Parcel {
        #[dataframe(rename = "a.b", width = 2)]
        ab: Vec<String>,
        #[dataframe(rename = "x y")]
        xy: [f64; 2],
        #[dataframe(rename = "line item")]
        item: Item,
        #[dataframe(rename = "key map")]
        codes: std::collections::BTreeMap<String, String>,
    },
    Letter(
        #[dataframe(rename = "_tag")] i32,
        #[dataframe(rename = "z.z", expand)] Vec<String>,
    ),
}

#[test]
fn borrowed_splits_and_fills_keep_labels_that_are_not_identifiers() {
    r_test_utils::with_r_thread(|| {
        let rows = vec![
            Delivery::Parcel {
                ab: vec!["p".into()],
                xy: [1.0, 2.0],
                item: Item { cost: 3 },
                codes: [("k".into(), "v".into())].into(),
            },
            Delivery::Letter(4, vec!["q".into(), "r".into()]),
        ];
        for split in [
            rows.clone().into_dataframe_split(),
            rows.as_slice().into_dataframe_split(),
            (&rows).into_dataframe_split(),
        ] {
            let DataFrameShape::PerVariantList(parts) = split else {
                panic!("expected a frame for each variant");
            };
            assert_eq!(parts.len(), 2);
            let (name, parcel) = &parts[0];
            assert_eq!(name, "parcel");
            assert_eq!(
                parcel.names().unwrap(),
                [
                    "a.b_1",
                    "a.b_2",
                    "x y_1",
                    "x y_2",
                    "line item_unit.cost",
                    "key map_keys",
                    "key map_values",
                ]
            );
            assert_eq!(
                parcel
                    .column::<Vec<Option<String>>>("a.b_1")
                    .unwrap()
                    .unwrap(),
                [Some("p".into())]
            );
            assert_eq!(
                parcel
                    .column::<Vec<Option<String>>>("a.b_2")
                    .unwrap()
                    .unwrap(),
                [None]
            );
            assert_eq!(parcel.column::<Vec<f64>>("x y_2").unwrap().unwrap(), [2.0]);
            assert_eq!(
                parcel
                    .column::<Vec<i32>>("line item_unit.cost")
                    .unwrap()
                    .unwrap(),
                [3]
            );
            assert_eq!(
                parcel
                    .column::<Vec<Vec<String>>>("key map_values")
                    .unwrap()
                    .unwrap(),
                [["v"]]
            );
            let (name, letter) = &parts[1];
            assert_eq!(name, "letter");
            assert_eq!(letter.names().unwrap(), ["_tag", "z.z_1", "z.z_2"]);
            assert_eq!(letter.column::<Vec<i32>>("_tag").unwrap().unwrap(), [4]);
            assert_eq!(
                letter.column::<Vec<String>>("z.z_2").unwrap().unwrap(),
                ["r"]
            );
        }
        for frame in [
            rows.clone().into_dataframe().unwrap(),
            rows.as_slice().into_dataframe().unwrap(),
            (&rows).into_dataframe().unwrap(),
            #[cfg(feature = "rayon")]
            rows.as_slice().into_dataframe_par().unwrap(),
        ] {
            assert_eq!(
                frame.names().unwrap(),
                [
                    "row kind",
                    "a.b_1",
                    "a.b_2",
                    "x y_1",
                    "x y_2",
                    "key map_keys",
                    "key map_values",
                    "_tag",
                    "z.z_1",
                    "z.z_2",
                    "line item_unit.cost",
                ]
            );
            assert_eq!(
                frame.column::<Vec<String>>("row kind").unwrap().unwrap(),
                ["Parcel", "Letter"]
            );
            assert_eq!(
                frame.column::<Vec<Option<i32>>>("_tag").unwrap().unwrap(),
                [None, Some(4)]
            );
            assert_eq!(
                frame
                    .column::<Vec<Option<i32>>>("line item_unit.cost")
                    .unwrap()
                    .unwrap(),
                [Some(3), None]
            );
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
            frame.column::<Vec<String>>("kind").unwrap().unwrap(),
            ["Named", "Bare"]
        );
        assert_eq!(
            frame
                .column::<Vec<Option<String>>>("name")
                .unwrap()
                .unwrap(),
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
        let tags = frame.column::<Vec<String>>("kind").unwrap().unwrap();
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
        assert_eq!(frame.column::<Vec<i32>>("gen").unwrap().unwrap(), [2, 3]);
        assert_eq!(Vec::<KeywordColumns>::from_dataframe(&frame).unwrap(), rows);
        #[cfg(feature = "rayon")]
        {
            let frame = rows.clone().into_dataframe_par().unwrap();
            assert_eq!(frame.names().unwrap(), ["kind", "gen", "type"]);
            assert_eq!(
                Vec::<KeywordColumns>::from_dataframe_par(&frame).unwrap(),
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
        let check = |frame: miniextendr_api::dataframe::DataFrame| {
            for (name, first, second) in [
                ("fixed_1", Some("1"), Some("1.5")),
                ("fixed_2", Some("2"), Some("2.5")),
                ("pinned_1", Some("3"), Some("3.5")),
                ("pinned_2", None, Some("4.5")),
                ("dynamic_1", Some("4"), Some("5.5")),
                ("dynamic_2", Some("5"), None),
            ] {
                assert_eq!(
                    frame.column::<Vec<Option<String>>>(name).unwrap().unwrap(),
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
            frame.column::<Vec<Option<i32>>>("id").unwrap().unwrap(),
            [Some(1), Some(2), None]
        );
        assert_eq!(
            frame
                .column::<Vec<Option<String>>>("label")
                .unwrap()
                .unwrap(),
            [Some("first".into()), Some("second".into()), None]
        );
        assert_eq!(Vec::<Scalars>::from_dataframe(&frame).unwrap(), rows);
        #[cfg(feature = "rayon")]
        {
            let frame = rows.clone().into_dataframe_par().unwrap();
            assert_eq!(Vec::<Scalars>::from_dataframe_par(&frame).unwrap(), rows);
        }
    });
}

#[test]
fn macro_fragment_types_share_the_written_column() {
    r_test_utils::with_r_thread(|| {
        let rows = vec![FromMacro::Generated { id: 1 }, FromMacro::Written { id: 2 }];
        let frame = rows.clone().into_dataframe().unwrap();
        assert_eq!(frame.column::<Vec<i32>>("id").unwrap().unwrap(), [1, 2]);
        assert_eq!(Vec::<FromMacro>::from_dataframe(&frame).unwrap(), rows);
        #[cfg(feature = "rayon")]
        {
            let frame = rows.clone().into_dataframe_par().unwrap();
            assert_eq!(Vec::<FromMacro>::from_dataframe_par(&frame).unwrap(), rows);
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
            frame
                .column::<Vec<Option<i32>>>("series_2")
                .unwrap()
                .unwrap(),
            [Some(2), None]
        );
        assert_eq!(Vec::<MacroFields>::from_dataframe(&frame).unwrap(), rows);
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
        assert_eq!(frame.column::<Vec<i32>>("value").unwrap().unwrap(), [1, 2]);
        let frame = vec![
            RealConflict::Numeric { value: 1.5 },
            RealConflict::Text {
                value: "text".into(),
            },
        ]
        .into_dataframe()
        .unwrap();
        assert_eq!(
            frame.column::<Vec<String>>("value").unwrap().unwrap(),
            ["1.5", "text"]
        );
    });
}

#[cfg(feature = "rayon")]
#[test]
fn parallel_reads_keep_owned_cells_aligned_across_wide_rows_and_variants() {
    use std::collections::BTreeMap;

    #[derive(Debug, PartialEq, DataFrameRow)]
    struct Wide {
        id: i32,
        fixed: [String; 16],
        #[dataframe(expand)]
        labels: Vec<String>,
        #[dataframe(width = 2)]
        pinned: Vec<String>,
        items: Vec<String>,
        by_id: BTreeMap<i32, String>,
    }

    #[derive(Debug, PartialEq, DataFrameRow)]
    #[dataframe(tag = "kind")]
    enum Event {
        Point {
            label: String,
            pair: [String; 2],
        },
        Group {
            label: String,
            by_id: BTreeMap<i32, String>,
        },
        Empty,
    }

    r_test_utils::with_r_thread(|| {
        for n in [0, 1, 2_053] {
            let wide = || {
                (0..n)
                    .map(|id| Wide {
                        id,
                        fixed: std::array::from_fn(|j| format!("{id}:{j}")),
                        labels: (0..id % 3).map(|j| format!("{j}-{id}")).collect(),
                        pinned: vec![format!("p{id}")],
                        items: vec![format!("item{id}")],
                        by_id: BTreeMap::from([(id, format!("v{id}"))]),
                    })
                    .collect::<Vec<_>>()
            };
            let frame = wide().into_dataframe().unwrap();
            assert_eq!(Vec::<Wide>::from_dataframe_par(&frame).unwrap(), wide());
            assert_eq!(Vec::<Wide>::from_dataframe(&frame).unwrap(), wide());

            let events = || {
                (0..n)
                    .map(|id| match id % 3 {
                        0 => Event::Point {
                            label: format!("p{id}"),
                            pair: [format!("x{id}"), format!("y{id}")],
                        },
                        1 => Event::Group {
                            label: format!("g{id}"),
                            by_id: BTreeMap::from([(id, format!("v{id}"))]),
                        },
                        _ => Event::Empty,
                    })
                    .collect::<Vec<_>>()
            };
            let frame = events().into_dataframe().unwrap();
            assert_eq!(Vec::<Event>::from_dataframe_par(&frame).unwrap(), events());
        }
    });
}

/// A map and a number of one name are different columns.
#[test]
fn enum_numbers_and_maps_of_one_name_read_back_in_both_modes() {
    use std::collections::BTreeMap;

    #[derive(Clone, Debug, PartialEq, DataFrameRow)]
    #[dataframe(tag = "kind")]
    enum Tally {
        Total {
            tally: f64,
            note: String,
        },
        Split {
            tally: BTreeMap<i32, f64>,
            parts: [i32; 2],
        },
        Empty,
    }

    r_test_utils::with_r_thread(|| {
        let rows: Vec<Tally> = (0..300)
            .map(|i| match i % 3 {
                0 => Tally::Total {
                    tally: f64::from(i),
                    note: format!("row {i}"),
                },
                1 => Tally::Split {
                    tally: BTreeMap::from([(1, 0.5), (i + 2, f64::from(i))]),
                    parts: [i, -i],
                },
                _ => Tally::Empty,
            })
            .collect();
        let frame = rows.clone().into_dataframe().unwrap();
        assert_eq!(Vec::<Tally>::from_dataframe(&frame).unwrap(), rows);
        #[cfg(feature = "rayon")]
        assert_eq!(Vec::<Tally>::from_dataframe_par(&frame).unwrap(), rows);
    });
}

#[test]
fn enum_expansions_keep_independent_widths_across_tags() {
    #[derive(Debug, PartialEq, DataFrameRow)]
    #[dataframe(tag = "kind")]
    enum Reading {
        First {
            #[dataframe(expand)]
            values: Vec<i32>,
            #[dataframe(expand, rename = "value_labels")]
            labels: Vec<String>,
        },
        Second {
            #[dataframe(expand)]
            values: Vec<i32>,
        },
    }

    r_test_utils::with_r_thread(|| {
        let rows = || {
            [
                Reading::First {
                    values: vec![1],
                    labels: vec!["a".into(), "b".into()],
                },
                Reading::Second {
                    values: vec![2, 3, 4],
                },
            ]
        };
        let frame = Vec::from(rows()).into_dataframe().unwrap();
        let shuffled = frame.select(&[
            "value_labels_2",
            "values_3",
            "kind",
            "values_1",
            "value_labels_1",
            "values_2",
        ]);
        assert_eq!(Vec::<Reading>::from_dataframe(&shuffled).unwrap(), rows());
        #[cfg(feature = "rayon")]
        assert_eq!(
            Vec::<Reading>::from_dataframe_par(&shuffled).unwrap(),
            rows()
        );
    });
}

#[test]
fn expanded_strings_move_into_rows_and_skip_missing_cells() {
    #[derive(Debug, PartialEq, DataFrameRow)]
    struct Labels {
        #[dataframe(expand)]
        names: Vec<String>,
    }

    #[derive(Debug, PartialEq, DataFrameRow)]
    #[dataframe(tag = "kind")]
    enum Entry {
        First {
            #[dataframe(expand)]
            names: Vec<String>,
        },
        Second {
            #[dataframe(expand)]
            names: Vec<String>,
        },
        Empty,
    }

    r_test_utils::with_r_thread(|| {
        let read = |input: &str| {
            let root = unsafe {
                miniextendr_api::OwnedProtect::new(
                    miniextendr_api::expression::r_eval_str_global(input).unwrap(),
                )
            };
            let frame = miniextendr_api::DataFrame::try_from_sexp(root.get()).unwrap();
            let labels = Vec::<Labels>::from_dataframe(&frame).unwrap();
            let entries = Vec::<Entry>::from_dataframe(&frame).unwrap();
            #[cfg(feature = "rayon")]
            {
                assert_eq!(Vec::<Labels>::from_dataframe_par(&frame).unwrap(), labels);
                assert_eq!(Vec::<Entry>::from_dataframe_par(&frame).unwrap(), entries);
            }
            (labels, entries)
        };
        let (labels, entries) = read(
            r#"data.frame(kind=c('First','Empty','Second','First'),
            names_3=c('c',NA,NA,NA), names_1=c('a','unused',NA,NA),
            names_2=c(NA,NA,'b',NA), names_5=1:4)"#,
        );
        assert_eq!(
            labels,
            [
                Labels {
                    names: vec!["a".into(), "c".into()]
                },
                Labels {
                    names: vec!["unused".into()]
                },
                Labels {
                    names: vec!["b".into()]
                },
                Labels { names: vec![] },
            ]
        );
        assert_eq!(
            entries,
            [
                Entry::First {
                    names: vec!["a".into(), "c".into()]
                },
                Entry::Empty,
                Entry::Second {
                    names: vec!["b".into()]
                },
                Entry::First { names: vec![] },
            ]
        );
        let (labels, entries) = read("data.frame(kind=c('Second','Empty'), names_2=1:2)");
        assert_eq!(labels, [Labels { names: vec![] }, Labels { names: vec![] }]);
        assert_eq!(entries, [Entry::Second { names: vec![] }, Entry::Empty]);
        let (labels, entries) = read("data.frame(kind=character(), names_1=character())");
        assert!(labels.is_empty() && entries.is_empty());
    });
}

#[test]
fn shared_expanded_fields_read_by_suffix_across_tags() {
    r_test_utils::with_r_thread(|| {
        let frame = vec![
            Expanded::Qualified {
                values: vec![1, 2, 3],
            },
            Expanded::Bare { values: vec![4] },
        ]
        .into_dataframe()
        .unwrap();
        for (columns, first) in [
            (["values_3", "values_2", "kind", "values_1"], &[1, 2, 3][..]),
            (["values_3", "values_1", "kind", "values_1"], &[1][..]),
        ] {
            let selected = frame.select(&columns);
            let check = |rows: Vec<Expanded>| {
                let [
                    Expanded::Qualified { values: a },
                    Expanded::Bare { values: b },
                ] = rows.as_slice()
                else {
                    panic!("expected one row per tag");
                };
                assert_eq!(a, first);
                assert_eq!(b, &[4]);
            };
            check(Vec::from_dataframe(&selected).unwrap());
            #[cfg(feature = "rayon")]
            check(Vec::from_dataframe_par(&selected).unwrap());
        }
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
            frame
                .column::<Vec<Option<i32>>>("values_1")
                .unwrap()
                .unwrap(),
            [Some(1), Some(3)]
        );
        assert_eq!(
            frame
                .column::<Vec<Option<i32>>>("values_2")
                .unwrap()
                .unwrap(),
            [Some(2), None]
        );
    });
}
