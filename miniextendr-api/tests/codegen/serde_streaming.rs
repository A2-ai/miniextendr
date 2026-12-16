//! Integration tests for `iter_to_dataframe` and `SerdeRowBuilder`.
//!
//! Streaming counterpart to `vec_to_dataframe`. Schema is taken from the
//! first row; later rows must match (strict mode) — fields missing from a
//! later row are NA-padded, fields *added* by a later row produce an error.

#![cfg(feature = "serde")]

use crate::r_test_utils;

use miniextendr_api::IntoR as _;
use miniextendr_api::SEXPTYPE;
use miniextendr_api::prelude::SexpExt as _;
use miniextendr_api::serde::{
    DispatchNames, RSerdeError, SerdeRowBuilder, TypeSpec, dispatch_to_dataframes,
    iter_to_dataframe, vec_to_dataframe,
};
use serde::Serialize;

// region: round-trip equivalence with vec_to_dataframe

#[derive(Debug, Clone, Serialize)]
struct Plain {
    id: i32,
    val: f64,
    name: String,
}

#[derive(Debug, Clone, Serialize)]
struct Optional {
    a: Option<i32>,
    b: Option<String>,
}

#[test]
fn iter_to_dataframe_matches_vec_to_dataframe_plain() {
    r_test_utils::with_r_thread(|| {
        let rows: Vec<Plain> = (0..5)
            .map(|i| Plain {
                id: i,
                val: f64::from(i) * 1.5,
                name: format!("r{i}"),
            })
            .collect();

        let from_vec = vec_to_dataframe(&rows).unwrap().into_sexp();
        let from_iter = iter_to_dataframe(rows.iter().cloned(), None)
            .unwrap()
            .into_sexp();

        assert_eq!(from_vec.xlength(), from_iter.xlength(), "ncol");
        // Each column's length matches (nrow check).
        for i in 0..from_vec.xlength() {
            assert_eq!(
                from_vec.vector_elt(i).xlength(),
                from_iter.vector_elt(i).xlength(),
                "column {i} nrow mismatch"
            );
        }
    });
}

#[test]
fn iter_to_dataframe_matches_vec_to_dataframe_optional() {
    r_test_utils::with_r_thread(|| {
        let rows: Vec<Optional> = vec![
            Optional {
                a: Some(1),
                b: Some("x".into()),
            },
            Optional {
                a: None,
                b: Some("y".into()),
            },
            Optional {
                a: Some(3),
                b: None,
            },
        ];

        let from_vec = vec_to_dataframe(&rows).unwrap().into_sexp();
        let from_iter = iter_to_dataframe(rows.iter().cloned(), Some(3))
            .unwrap()
            .into_sexp();

        // Same number of columns.
        assert_eq!(from_vec.xlength(), from_iter.xlength());
        // Each column has 3 rows.
        for i in 0..from_iter.xlength() {
            assert_eq!(from_iter.vector_elt(i).xlength(), 3);
        }
    });
}

// endregion

// region: nrow_hint variants + empty iterator

#[test]
fn iter_to_dataframe_nrow_hint_none_grows() {
    r_test_utils::with_r_thread(|| {
        let rows = (0..100i32).map(|i| Plain {
            id: i,
            val: f64::from(i),
            name: format!("r{i}"),
        });
        let df = iter_to_dataframe(rows, None).unwrap().into_sexp();
        assert_eq!(df.xlength(), 3, "expected 3 columns");
        assert_eq!(df.vector_elt(0).xlength(), 100, "expected 100 rows");
    });
}

#[test]
fn iter_to_dataframe_empty_yields_empty_dataframe() {
    r_test_utils::with_r_thread(|| {
        let rows: Vec<Plain> = vec![];
        let df = iter_to_dataframe(rows, None).unwrap().into_sexp();
        // Matches vec_to_dataframe(&[]) — 0 columns.
        assert_eq!(df.xlength(), 0);
    });
}

// endregion

// region: strict-schema rejection + NA-pad for missing fields

// Uses `serde_json::Value` to push heterogeneous shapes, so it requires the
// `serde_json` feature (the rest of this file only needs `serde`).
#[cfg(feature = "serde_json")]
#[test]
fn dataframe_builder_strict_rejects_new_fields() {
    r_test_utils::with_r_thread(|| {
        let mut builder = SerdeRowBuilder::<serde_json::Value>::new(None);

        // Use serde_json::Value so we can push heterogeneous shapes via Serialize.
        let row1: serde_json::Value = serde_json::json!({ "x": 1 });
        builder.push(row1).unwrap();

        let row2: serde_json::Value = serde_json::json!({ "x": 2, "y": "extra" });
        let err = builder.push(row2).unwrap_err();
        assert!(
            matches!(err, RSerdeError::Message(ref m) if m.contains("not in initial schema")),
            "expected strict-schema rejection, got: {err:?}"
        );
    });
}

#[test]
fn dataframe_builder_missing_field_na_pads() {
    r_test_utils::with_r_thread(|| {
        // Same struct, but second row's b=None — should NA-pad, not error.
        let mut builder = SerdeRowBuilder::<Optional>::new(None);
        builder
            .push(Optional {
                a: Some(1),
                b: Some("x".into()),
            })
            .unwrap();
        builder
            .push(Optional {
                a: Some(2),
                b: None,
            })
            .unwrap();

        let df = builder.finish().into_sexp();
        // Both columns present, 2 rows each.
        assert_eq!(df.xlength(), 2);
        assert_eq!(df.vector_elt(0).xlength(), 2);
        assert_eq!(df.vector_elt(1).xlength(), 2);
    });
}

// endregion

// region: with_schema / grow_schema (#693 / #692)

#[test]
fn with_schema_skips_discovery_first_row_none_keeps_declared_type() {
    r_test_utils::with_r_thread(|| {
        // Pre-declared schema: column "b" is Optional(Character). The first
        // row's `b` is None — default discovery would have made this a logical
        // NA column. With `with_schema`, it stays character.
        let mut b = SerdeRowBuilder::<Optional>::with_schema(
            [
                ("a", TypeSpec::Optional(Box::new(TypeSpec::Integer))),
                ("b", TypeSpec::Optional(Box::new(TypeSpec::Character))),
            ],
            None,
        );
        b.push(Optional { a: None, b: None }).unwrap();
        b.push(Optional {
            a: Some(2),
            b: Some("x".into()),
        })
        .unwrap();
        let df = b.finish().into_sexp();
        assert_eq!(df.xlength(), 2, "two columns");
        // We check the *types* survived rather than the values to keep the
        // assertion robust against NA encodings. With default discovery the
        // first-row None would have made both columns LGLSXP — Optional()
        // pins them to the declared base type.
        let col_a = df.vector_elt(0);
        let col_b = df.vector_elt(1);
        assert_ne!(
            col_a.type_of(),
            SEXPTYPE::LGLSXP,
            "column 'a' degraded to logical despite Optional(Integer)"
        );
        assert_ne!(
            col_b.type_of(),
            SEXPTYPE::LGLSXP,
            "column 'b' degraded to logical despite Optional(Character)"
        );
    });
}

#[test]
fn rejected_row_does_not_replace_the_next_accepted_value() {
    use std::collections::BTreeMap;

    r_test_utils::with_r_thread(|| {
        let mut b = SerdeRowBuilder::new(None);
        b.push(BTreeMap::from([("a", 1)])).unwrap();
        assert!(
            b.push(BTreeMap::from([("a", 2), ("unexpected", 9)]))
                .is_err()
        );
        assert_eq!(b.len(), 1);
        b.push(BTreeMap::from([("a", 3)])).unwrap();
        let frame = b.finish();
        let a = frame.as_sexp().vector_elt(0);
        assert_eq!([a.integer_elt(0), a.integer_elt(1)], [1, 3]);
    });
}

#[test]
fn rejected_row_restores_first_and_growing_schemas() {
    #[derive(Serialize)]
    struct Nested {
        id: i32,
        #[serde(skip_serializing_if = "Option::is_none")]
        extra: Option<i32>,
    }

    #[derive(Serialize)]
    struct Row {
        nested: Nested,
        values: Vec<i32>,
        check: Check,
    }

    struct Check(bool);

    impl Serialize for Check {
        fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            if self.0 {
                serializer.serialize_bool(true)
            } else {
                Err(serde::ser::Error::custom("row rejected"))
            }
        }
    }

    r_test_utils::with_r_thread(|| {
        use miniextendr_api::expression::r_eval_str_global;

        struct ResetGcTorture;
        impl Drop for ResetGcTorture {
            fn drop(&mut self) {
                unsafe { r_eval_str_global("gctorture(FALSE)").unwrap() };
            }
        }

        unsafe { r_eval_str_global("gctorture(TRUE)").unwrap() };
        let _reset = ResetGcTorture;

        for grow in [false, true] {
            let b = SerdeRowBuilder::new(None);
            let mut b = if grow { b.grow_schema() } else { b };
            let row = |id, extra, ok| Row {
                nested: Nested { id, extra },
                values: vec![id],
                check: Check(ok),
            };
            assert!(b.push(row(0, Some(99), false)).is_err());
            assert!(b.is_empty());
            b.push(row(1, None, true)).unwrap();
            assert!(b.push(row(2, Some(99), false)).is_err());
            b.push(row(3, None, true)).unwrap();
            let frame = b.finish();
            assert_eq!(frame.ncol(), 3);
            let cols = frame.as_sexp();
            assert_eq!(cols.vector_elt(0).integer_elt(1), 3);
            let values = cols.vector_elt(1);
            assert_eq!(values.vector_elt(0).integer_elt(0), 1);
            assert_eq!(values.vector_elt(1).integer_elt(0), 3);
        }
    });
}

#[test]
fn with_schema_rejects_unknown_field_at_runtime() {
    r_test_utils::with_r_thread(|| {
        let mut b = SerdeRowBuilder::<Plain>::with_schema(
            [("id", TypeSpec::Integer), ("val", TypeSpec::Real)],
            None,
        );
        // `name` is not in the declared schema — strict filler rejects.
        let err = b
            .push(Plain {
                id: 1,
                val: 2.0,
                name: "x".into(),
            })
            .unwrap_err();
        assert!(
            matches!(err, RSerdeError::Message(ref m) if m.contains("name")),
            "expected strict rejection of 'name', got: {err:?}"
        );
    });
}

#[test]
fn grow_schema_back_fills_na_on_new_field_end_to_end() {
    r_test_utils::with_r_thread(|| {
        use std::collections::BTreeMap;
        let mut b = SerdeRowBuilder::<BTreeMap<String, i32>>::new(None).grow_schema();
        let r1: BTreeMap<String, i32> = [("a".into(), 1)].into_iter().collect();
        let r2: BTreeMap<String, i32> = [("a".into(), 2), ("b".into(), 3)].into_iter().collect();
        let r3: BTreeMap<String, i32> = [("a".into(), 4), ("c".into(), 99)].into_iter().collect();
        b.push(r1).unwrap();
        b.push(r2).unwrap();
        b.push(r3).unwrap();
        let df = b.finish().into_sexp();
        // Three columns (a, b, c), each of length 3.
        assert_eq!(df.xlength(), 3, "expected 3 columns after growth");
        for i in 0..3 {
            assert_eq!(
                df.vector_elt(i).xlength(),
                3,
                "column {i} length mismatch after back-fill"
            );
        }
    });
}

#[test]
fn grow_schema_combined_with_with_schema_end_to_end() {
    r_test_utils::with_r_thread(|| {
        use std::collections::BTreeMap;
        // Declare one column up front, let the rest grow.
        let mut b =
            SerdeRowBuilder::<BTreeMap<String, i32>>::with_schema([("a", TypeSpec::Integer)], None)
                .grow_schema();
        let r1: BTreeMap<String, i32> = [("a".into(), 10)].into_iter().collect();
        let r2: BTreeMap<String, i32> = [("a".into(), 20), ("d".into(), 7)].into_iter().collect();
        b.push(r1).unwrap();
        b.push(r2).unwrap();
        let df = b.finish().into_sexp();
        assert_eq!(df.xlength(), 2, "declared + grown columns");
        for i in 0..2 {
            assert_eq!(df.vector_elt(i).xlength(), 2);
        }
    });
}

// endregion

// region: SerdeRowBuilder direct surface

#[test]
fn dataframe_builder_len_is_empty_finish() {
    r_test_utils::with_r_thread(|| {
        let mut builder = SerdeRowBuilder::<Plain>::new(Some(4));
        assert!(builder.is_empty());
        assert_eq!(builder.len(), 0);

        builder
            .push(Plain {
                id: 1,
                val: 1.5,
                name: "a".into(),
            })
            .unwrap();
        assert_eq!(builder.len(), 1);
        assert!(!builder.is_empty());

        let df = builder.finish().into_sexp();
        assert_eq!(df.vector_elt(0).xlength(), 1);
    });
}

// endregion

// region: dispatch_to_dataframes (#691)

#[derive(Debug, Clone, Serialize)]
struct OkRow {
    id: i32,
    val: f64,
}

#[derive(Debug, Clone, Serialize)]
struct ErrRow {
    id: i32,
    reason: String,
}

#[test]
fn dispatch_to_dataframes_mixed() {
    r_test_utils::with_r_thread(|| {
        let rows = (0..6).map(|i| {
            if i % 3 == 0 {
                Err(ErrRow {
                    id: i,
                    reason: format!("skip_{i}"),
                })
            } else {
                Ok(OkRow {
                    id: i,
                    val: i as f64 * 0.5,
                })
            }
        });

        let list = dispatch_to_dataframes(rows, Some(6), DispatchNames::default()).unwrap();
        // The returned builder must survive allocations before IntoR (#1811).
        for i in 0..16 {
            let _ = vec![i; 64].into_sexp();
        }
        unsafe { miniextendr_api::sys::R_gc() };
        let sexp = list.into_sexp();
        let names_sexp = sexp.get_names();
        let names: Vec<String> = (0..names_sexp.xlength())
            .map(|i| names_sexp.string_elt_str(i).unwrap_or("").to_string())
            .collect();
        assert_eq!(names, vec!["ok".to_string(), "err".to_string()]);

        // ok side: 4 rows (i = 1, 2, 4, 5); cols: id, val
        let ok_df = sexp.vector_elt(0);
        assert_eq!(ok_df.xlength(), 2);
        assert_eq!(ok_df.vector_elt(0).xlength(), 4);

        // err side: 2 rows (i = 0, 3); cols: id, reason
        let err_df = sexp.vector_elt(1);
        assert_eq!(err_df.xlength(), 2);
        assert_eq!(err_df.vector_elt(0).xlength(), 2);
    });
}

#[test]
fn dispatch_to_dataframes_all_ok() {
    r_test_utils::with_r_thread(|| {
        let rows: Vec<Result<OkRow, ErrRow>> = (0..3)
            .map(|i| {
                Ok(OkRow {
                    id: i,
                    val: i as f64,
                })
            })
            .collect();

        let list = dispatch_to_dataframes(rows, None, DispatchNames::default()).unwrap();
        // The returned builder must survive allocations before IntoR (#1811).
        for i in 0..16 {
            let _ = vec![i; 64].into_sexp();
        }
        unsafe { miniextendr_api::sys::R_gc() };
        let sexp = list.into_sexp();
        let ok_df = sexp.vector_elt(0);
        let err_df = sexp.vector_elt(1);

        assert_eq!(ok_df.vector_elt(0).xlength(), 3);
        // empty err side: 0 columns / 0 rows
        assert_eq!(err_df.xlength(), 0);
    });
}

#[test]
fn dispatch_to_dataframes_all_err() {
    r_test_utils::with_r_thread(|| {
        let rows: Vec<Result<OkRow, ErrRow>> = (0..3)
            .map(|i| {
                Err(ErrRow {
                    id: i,
                    reason: format!("bad_{i}"),
                })
            })
            .collect();

        let list = dispatch_to_dataframes(rows, None, DispatchNames::default()).unwrap();
        // The returned builder must survive allocations before IntoR (#1811).
        for i in 0..16 {
            let _ = vec![i; 64].into_sexp();
        }
        unsafe { miniextendr_api::sys::R_gc() };
        let sexp = list.into_sexp();
        let ok_df = sexp.vector_elt(0);
        let err_df = sexp.vector_elt(1);

        assert_eq!(ok_df.xlength(), 0);
        assert_eq!(err_df.vector_elt(0).xlength(), 3);
    });
}

#[test]
fn dispatch_to_dataframes_custom_names() {
    r_test_utils::with_r_thread(|| {
        let rows: Vec<Result<OkRow, ErrRow>> = vec![
            Ok(OkRow { id: 1, val: 1.0 }),
            Err(ErrRow {
                id: 2,
                reason: "bad".into(),
            }),
        ];

        let list = dispatch_to_dataframes(
            rows,
            None,
            DispatchNames {
                ok: "results".into(),
                err: "errors".into(),
            },
        )
        .unwrap();
        // The returned builder must survive allocations before IntoR (#1811).
        for i in 0..16 {
            let _ = vec![i; 64].into_sexp();
        }
        unsafe { miniextendr_api::sys::R_gc() };
        let sexp = list.into_sexp();
        let names_sexp = sexp.get_names();
        let names: Vec<String> = (0..names_sexp.xlength())
            .map(|i| names_sexp.string_elt_str(i).unwrap_or("").to_string())
            .collect();
        assert_eq!(names, vec!["results".to_string(), "errors".to_string()]);
    });
}

// endregion

// region: grow_schema with nested structs (#1370)

/// `grow_schema` absorbs a nested field that a later row introduces into its
/// parent's block, the same columns `vec_to_dataframe` gives for the rows.
#[test]
fn grow_schema_absorbs_nested_field_from_later_row() {
    #[derive(Serialize)]
    struct Metadata {
        hash: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    }
    #[derive(Serialize)]
    struct Entry {
        path: String,
        metadata: Metadata,
        size: f64,
    }
    let entry = |path: &str, message: Option<&str>| Entry {
        path: path.into(),
        metadata: Metadata {
            hash: format!("h_{path}"),
            message: message.map(Into::into),
        },
        size: 1.0,
    };

    r_test_utils::with_r_thread(move || {
        let mut b = SerdeRowBuilder::<Entry>::new(None).grow_schema();
        b.push(entry("a", None)).unwrap();
        b.push(entry("b", Some("why"))).unwrap();
        b.push(entry("c", None)).unwrap();
        let df = b.finish().into_sexp();

        let names = df.get_names();
        let names: Vec<&str> = (0..names.xlength())
            .map(|i| names.string_elt_str(i).unwrap())
            .collect();
        assert_eq!(names, ["path", "metadata_hash", "metadata_message", "size"]);
        let message = df.vector_elt(2);
        assert_eq!(message.type_of(), SEXPTYPE::STRSXP);
        assert_eq!(message.string_elt_str(0), None);
        assert_eq!(message.string_elt_str(1), Some("why"));
        assert_eq!(message.string_elt_str(2), None);
        assert_eq!(df.vector_elt(1).string_elt_str(2), Some("h_c"));
        assert_eq!(df.vector_elt(3).xlength(), 3);
    });
}

// endregion
