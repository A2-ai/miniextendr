//! `i128` and `u128` fields of a `DataFrameRow` are character columns, bare,
//! optional, expanded and in an enum's aligned columns, and read back.
use crate::r_test_utils;

use miniextendr_api::DataFrameRow;
use miniextendr_api::dataframe::{FromDataFrame, IntoDataFrame};

#[derive(Clone, Debug, PartialEq, DataFrameRow)]
pub struct Account {
    id: u128,
    balance: Option<i128>,
    limits: [i128; 2],
}

#[test]
fn struct_columns() {
    r_test_utils::with_r_thread(|| {
        let rows = vec![
            Account {
                id: u128::MAX,
                balance: Some(i128::MIN),
                limits: [i128::MIN, i128::MAX],
            },
            Account {
                id: 0,
                balance: None,
                limits: [-1, 1],
            },
        ];
        for frame in [
            rows.clone().into_dataframe().unwrap(),
            rows.as_slice().into_dataframe().unwrap(),
            #[cfg(feature = "rayon")]
            rows.clone().into_dataframe_par().unwrap(),
        ] {
            assert_eq!(
                frame
                    .column::<Vec<Option<String>>>("balance")
                    .unwrap()
                    .unwrap(),
                [Some(i128::MIN.to_string()), None]
            );
            assert_eq!(
                frame.column::<Vec<String>>("limits_2").unwrap().unwrap(),
                [i128::MAX.to_string(), "1".to_string()]
            );
            assert_eq!(Vec::<Account>::from_dataframe(&frame).unwrap(), rows);
        }
    });
}

#[derive(Clone, Debug, PartialEq, DataFrameRow)]
#[dataframe(tag = "kind")]
pub enum Event {
    Paid { amount: u128 },
    Closed { reason: String },
}

#[test]
fn enum_columns_fill_absent_variants_with_na() {
    r_test_utils::with_r_thread(|| {
        let rows = vec![
            Event::Paid { amount: u128::MAX },
            Event::Closed {
                reason: "done".into(),
            },
        ];
        let frame = rows.clone().into_dataframe().unwrap();
        assert_eq!(
            frame
                .column::<Vec<Option<u128>>>("amount")
                .unwrap()
                .unwrap(),
            [Some(u128::MAX), None]
        );
        assert_eq!(
            frame
                .column::<Vec<Option<String>>>("amount")
                .unwrap()
                .unwrap(),
            [Some(u128::MAX.to_string()), None]
        );
        assert_eq!(Vec::<Event>::from_dataframe(&frame).unwrap(), rows);
    });
}
