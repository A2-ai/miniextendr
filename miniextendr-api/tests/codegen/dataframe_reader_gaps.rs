//! Integer cells and ambiguous names in serde data frames (#2966).
#![cfg(feature = "serde")]

use crate::r_test_utils;
use miniextendr_api::serde::{
    SerdeRows, SplitShape, dataframe_to_vec, dataframe_to_vec_collated, dataframe_to_vec_split,
    dataframe_to_vec_with_enum_tags,
};
use miniextendr_api::{DataFrame, FromDataFrame, OwnedProtect, expression::r_eval_str_global};
use serde::{Deserialize, de::DeserializeOwned};

#[derive(Deserialize, Debug, PartialEq)]
struct Row<T> {
    n: T,
}

fn frame(src: &str) -> OwnedProtect {
    // SAFETY: root the evaluated frame immediately on the R thread.
    unsafe { OwnedProtect::new(r_eval_str_global(src).unwrap()) }
}

fn read<T: DeserializeOwned>(src: &str) -> Result<Vec<Row<T>>, String> {
    dataframe_to_vec(*frame(src)).map_err(|e| e.to_string())
}

#[test]
fn whole_doubles_and_integer_cells_share_the_same_bounds() {
    r_test_utils::with_r_thread(|| {
        for input in ["data.frame(n=c(1,2))", "data.frame(n=1:2)"] {
            assert_eq!(read::<u8>(input).unwrap(), [Row { n: 1 }, Row { n: 2 }]);
            assert_eq!(read::<i8>(input).unwrap(), [Row { n: 1 }, Row { n: 2 }]);
            assert_eq!(read::<u16>(input).unwrap(), [Row { n: 1 }, Row { n: 2 }]);
            assert_eq!(read::<i16>(input).unwrap(), [Row { n: 1 }, Row { n: 2 }]);
        }
        assert_eq!(
            read::<Option<u8>>("data.frame(n=c(255,NA))").unwrap(),
            [Row { n: Some(255) }, Row { n: None }]
        );
        assert_eq!(
            read::<i32>("data.frame(n=-2^31)").unwrap(),
            [Row { n: i32::MIN }]
        );
        assert_eq!(
            read::<u8>("data.frame(n=factor('a'))").unwrap(),
            [Row { n: 1 }]
        );
        assert_eq!(
            read::<u8>("data.frame(n=c(1,300,2.5))").unwrap_err(),
            r#"row 2: column "n": 300 is out of range for u8; row 3: column "n": 2.5 is not a whole number"#
        );
        assert_eq!(
            read::<u16>("data.frame(n=-1L)").unwrap_err(),
            r#"column "n": -1 is out of range for u16"#
        );
        assert_eq!(
            read::<i8>("data.frame(n=128)").unwrap_err(),
            r#"column "n": 128 is out of range for i8"#
        );
        assert_eq!(
            read::<i16>("data.frame(n=-32769)").unwrap_err(),
            r#"column "n": -32769 is out of range for i16"#
        );
        assert!(
            read::<u8>("data.frame(n=as.raw(1))")
                .unwrap_err()
                .contains("expected integer or numeric")
        );
    });
}

#[test]
fn only_a_consumed_full_name_must_be_unique() {
    #[derive(Deserialize, Debug, PartialEq)]
    struct Address {
        city: String,
        zip: u16,
    }
    r_test_utils::with_r_thread(|| {
        let input = frame("data.frame(n=1,n=2,check.names=FALSE)");
        let message = r#"duplicate column name "n""#;
        assert_eq!(
            dataframe_to_vec::<Row<f64>>(*input)
                .unwrap_err()
                .to_string(),
            message
        );
        let df = DataFrame::from_sexp(*input).unwrap();
        assert!(
            SerdeRows::<Row<u8>>::from_dataframe(&df)
                .err()
                .unwrap()
                .to_string()
                .contains(message)
        );
        assert_eq!(
            read::<Option<i8>>("data.frame(n=NA_integer_,n=2,n=3,check.names=FALSE)").unwrap_err(),
            message
        );
        assert_eq!(
            read::<u8>("data.frame(n=7,x=1,x=2,check.names=FALSE)").unwrap(),
            [Row { n: 7 }]
        );
        assert_eq!(
            read::<Address>("data.frame(n_city='Oslo',n_zip=1234)").unwrap(),
            [Row {
                n: Address {
                    city: "Oslo".into(),
                    zip: 1234
                }
            }]
        );
        assert_eq!(
            read::<Address>("data.frame(n_city='Oslo',n_zip=1,n_zip=2,check.names=FALSE)")
                .unwrap_err(),
            r#"duplicate column name "n_zip""#
        );
    });
}

#[test]
fn enum_tags_cannot_pick_an_arbitrary_column_even_when_the_first_is_na() {
    #[derive(Deserialize, Debug)]
    enum Event {
        A,
        B,
    }
    r_test_utils::with_r_thread(|| {
        let input = frame("data.frame(kind='A',kind='B',check.names=FALSE)");
        let message = r#"duplicate column name "kind""#;
        assert_eq!(
            dataframe_to_vec_collated::<Event>(*input, "kind")
                .unwrap_err()
                .to_string(),
            message
        );
        let shape = SplitShape::PerVariantListWithTag {
            column: "kind".into(),
        };
        assert!(
            dataframe_to_vec_split::<Event>(*input, shape, None)
                .unwrap_err()
                .to_string()
                .contains(message)
        );
        let input = frame("data.frame(n_kind=NA_character_,n_kind='B',check.names=FALSE)");
        assert_eq!(
            dataframe_to_vec_with_enum_tags::<Row<Option<Event>>>(*input, &[("n", "n_kind")])
                .unwrap_err()
                .to_string(),
            r#"duplicate column name "n_kind""#
        );
    });
}

#[test]
fn nested_keys_follow_each_frames_column_order_on_every_row() {
    #[derive(Debug, PartialEq)]
    struct Ordered(Vec<(String, i32)>);

    impl<'de> Deserialize<'de> for Ordered {
        fn deserialize<D: serde::Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
            struct Fields;
            impl<'de> serde::de::Visitor<'de> for Fields {
                type Value = Ordered;

                fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    f.write_str("ordered fields")
                }

                fn visit_map<A: serde::de::MapAccess<'de>>(
                    self,
                    mut map: A,
                ) -> Result<Ordered, A::Error> {
                    let mut fields = Vec::new();
                    while let Some(field) = map.next_entry()? {
                        fields.push(field);
                    }
                    Ok(Ordered(fields))
                }
            }
            de.deserialize_map(Fields)
        }
    }

    #[derive(Debug, Deserialize)]
    struct Pair {
        #[serde(rename = "é")]
        left: Ordered,
        right: Ordered,
    }

    r_test_utils::with_r_thread(|| {
        // Siblings with the same heads but different order, interleaved with
        // each other. The ignored bare names repeat without consuming a cell.
        for (columns, reversed) in [
            ("é_z=1:3,right_a=4:6,é_a=7:9,right_z=10:12", false),
            ("right_z=10:12,é_a=7:9,right_a=4:6,é_z=1:3", true),
        ] {
            let input = frame(&format!(
                "data.frame({columns},unused=1,unused=2,check.names=FALSE)"
            ));
            let rows = dataframe_to_vec::<Pair>(*input).unwrap();
            assert_eq!(rows.len(), 3);
            for (row, i) in rows.iter().zip(1..=3) {
                let mut left = vec![("z".to_owned(), i), ("a".to_owned(), i + 6)];
                let mut right = vec![("a".to_owned(), i + 3), ("z".to_owned(), i + 9)];
                if reversed {
                    left.reverse();
                    right.reverse();
                }
                assert_eq!(row.left.0, left);
                assert_eq!(row.right.0, right);
            }
        }
    });
}

#[test]
fn enum_rows_only_check_duplicates_when_the_variant_reads_the_field() {
    #[derive(Debug, Deserialize)]
    enum Event {
        Empty,
        Value {
            #[serde(rename = "n")]
            _n: i32,
        },
    }
    r_test_utils::with_r_thread(|| {
        let input = frame(
            "data.frame(kind=c('Empty','Value','Empty','Value'),n=1:4,n=5:8,check.names=FALSE)",
        );
        let error = dataframe_to_vec_collated::<Event>(*input, "kind").unwrap_err();
        assert_eq!(
            error.to_string(),
            r#"row 2: duplicate column name "n"; row 4: duplicate column name "n""#
        );
    });
}
