//! Integration tests for `NamedListBuilder` and `vec_to_dataframe_split`.
//!
//! These tests require R to be initialized and run on the R main thread.

#![cfg(feature = "serde")]

use crate::r_test_utils;

use miniextendr_api::NamedListBuilder;
use miniextendr_api::dataframe::{DataFrameShape, SplitResults};
use miniextendr_api::gc_protect::ProtectScope;
use miniextendr_api::into_r::IntoR as _;
use miniextendr_api::prelude::SexpExt as _;
use miniextendr_api::serde::{
    RSerdeError, ResultShape, SplitShape, dataframe_to_results_split, dataframe_to_vec,
    dataframe_to_vec_collated, dataframe_to_vec_split, dataframe_to_vec_with_enum_tags,
    dataframe_to_vec_with_struct_fields, hashmap_to_dataframe, map_to_dataframe,
    result_to_dataframe, vec_to_dataframe, vec_to_dataframe_flatten_enums,
    vec_to_dataframe_flatten_enums_with_tags, vec_to_dataframe_split,
};
use serde::{Deserialize, Serialize};

#[test]
fn i32_min_widens_only_the_affected_column() {
    use miniextendr_api::serde::iter_to_dataframe;
    use miniextendr_api::{IsNA, SEXPTYPE};

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Row {
        id: i32,
        value: Option<i32>,
    }

    r_test_utils::with_r_thread(|| {
        let rows = [
            Row {
                id: 1,
                value: Some(5),
            },
            Row { id: 2, value: None },
            Row {
                id: 3,
                value: Some(i32::MIN),
            },
            Row { id: 4, value: None },
            Row {
                id: 5,
                value: Some(i32::MIN),
            },
        ];
        for frame in [
            vec_to_dataframe(&rows).unwrap(),
            iter_to_dataframe(&rows, None).unwrap(),
            #[cfg(feature = "rayon")]
            miniextendr_api::serde::par_iter_to_dataframe(&rows, None).unwrap(),
            #[cfg(feature = "rayon")]
            miniextendr_api::serde::par_iter_to_dataframe_growing(&rows, None).unwrap(),
        ] {
            let sexp = frame.as_sexp();
            assert_eq!(sexp.vector_elt(0).type_of(), SEXPTYPE::INTSXP);
            let col = sexp.vector_elt(1);
            assert_eq!(col.type_of(), SEXPTYPE::REALSXP);
            assert_eq!(col.real_elt(0), 5.);
            assert!(col.real_elt(1).is_na());
            assert_eq!(col.real_elt(2), f64::from(i32::MIN));
            assert!(col.real_elt(3).is_na());
            assert_eq!(col.real_elt(4), f64::from(i32::MIN));
            let round: Vec<Row> = dataframe_to_vec(sexp).unwrap();
            assert_eq!(round, rows);
        }
    });
}

#[test]
fn numeric_column_keys_are_rejected() {
    use std::collections::BTreeMap;

    r_test_utils::with_r_thread(|| {
        let rows = [
            BTreeMap::from([(1, 10), (2, 20)]),
            BTreeMap::from([(1, 30), (2, 40)]),
        ];
        assert!(matches!(
            vec_to_dataframe(&rows),
            Err(RSerdeError::NonStringKey)
        ));
        assert!(matches!(
            miniextendr_api::serde::iter_to_dataframe(&rows, None),
            Err(RSerdeError::NonStringKey)
        ));
        #[cfg(feature = "rayon")]
        {
            use miniextendr_api::serde::{par_iter_to_dataframe, par_iter_to_dataframe_growing};
            assert!(matches!(
                par_iter_to_dataframe(&rows, None),
                Err(RSerdeError::NonStringKey)
            ));
            assert!(matches!(
                par_iter_to_dataframe_growing(&rows, None),
                Err(RSerdeError::NonStringKey)
            ));
        }
    });
}

#[test]
fn numeric_column_keys_in_flattened_enum_payload_are_rejected() {
    #[derive(Serialize)]
    #[serde(tag = "kind")]
    enum Event {
        Add {
            #[serde(flatten)]
            extra: std::collections::BTreeMap<i32, i32>,
        },
    }

    #[derive(Serialize)]
    struct Row {
        event: Event,
    }

    r_test_utils::with_r_thread(|| {
        let rows = [Row {
            event: Event::Add {
                extra: [(1, 10)].into(),
            },
        }];
        let err =
            vec_to_dataframe_flatten_enums(&rows, &["event"]).expect_err("invalid payload key");
        assert_eq!(err.to_string(), RSerdeError::NonStringKey.to_string());
    });
}

// region: NamedListBuilder

/// IntoR on a new() builder returns a 0-element named list.
#[test]
fn builder_empty_into_r_yields_empty_list() {
    r_test_utils::with_r_thread(|| {
        let list = NamedListBuilder::new();
        let sexp = list.into_sexp();
        assert_eq!(sexp.xlength(), 0, "expected 0-element list");
    });
}

/// Pushing two data.frames and building produces a 2-element named list whose
/// element SEXPs are valid VECSXPs.
#[test]
fn builder_push_protects_input() {
    #[derive(Serialize)]
    struct Row {
        id: i32,
        val: f64,
    }

    r_test_utils::with_r_thread(|| {
        let oks: Vec<Row> = (0..10)
            .map(|i| Row {
                id: i,
                val: i as f64,
            })
            .collect();
        let errs: Vec<Row> = (0..5).map(|i| Row { id: i, val: -1.0 }).collect();

        let mut list = NamedListBuilder::new();
        list.push("results", vec_to_dataframe(&oks).unwrap());
        list.push("error", vec_to_dataframe(&errs).unwrap());
        unsafe { miniextendr_api::sys::R_gc() };

        let sexp = list.into_sexp();
        assert_eq!(sexp.xlength(), 2, "expected 2 entries");

        let elem0 = sexp.vector_elt(0);
        let elem1 = sexp.vector_elt(1);
        // Each element should be a VECSXP (data.frame); nrow = 10 and 5
        assert_eq!(elem0.xlength(), 2, "results df should have 2 columns");
        assert_eq!(elem1.xlength(), 2, "error df should have 2 columns");
    });
}

/// Dropping the builder without finishing does not leave dangling
/// protections — the scope count returns to baseline.
#[test]
fn builder_drop_without_build() {
    #[derive(Serialize)]
    struct Row {
        x: i32,
    }

    r_test_utils::with_r_thread(|| unsafe {
        // Baseline: create a sibling scope and record its depth before the builder
        let outer = ProtectScope::new();
        let before = outer.count();

        {
            let rows: Vec<Row> = (0..3).map(|i| Row { x: i }).collect();
            let mut builder = NamedListBuilder::new();
            builder.push("a", vec_to_dataframe(&rows).unwrap());
            // builder drops here, releasing its precious-list root
        }

        // Outer scope unaffected
        assert_eq!(
            outer.count(),
            before,
            "outer scope count should be unchanged after builder drop"
        );
        drop(outer);
    });
}

/// Entries pushed in order a → b → c appear in that order in the names
/// attribute of the result list.
#[test]
fn builder_with_capacity_preserves_order() {
    #[derive(Serialize)]
    struct Row {
        v: i32,
    }

    r_test_utils::with_r_thread(|| {
        let rows: Vec<Row> = vec![Row { v: 1 }];
        let mut list = NamedListBuilder::with_capacity(3);
        list.push("a", vec_to_dataframe(&rows).unwrap());
        list.push("b", vec_to_dataframe(&rows).unwrap());
        list.push("c", vec_to_dataframe(&rows).unwrap());

        let sexp = list.into_sexp();
        assert_eq!(sexp.xlength(), 3, "expected 3 entries");

        let names = sexp.get_names();
        assert_eq!(names.string_elt_str(0), Some("a"));
        assert_eq!(names.string_elt_str(1), Some("b"));
        assert_eq!(names.string_elt_str(2), Some("c"));
    });
}

// endregion

// region: vec_to_dataframe_split regression

/// vec_to_dataframe_split on a single-variant input returns a bare data.frame,
/// not a named list (single-variant short-circuit preserved after migration).
#[test]
fn vec_to_dataframe_split_single_variant_regression() {
    #[derive(Serialize)]
    enum E {
        Ok { id: i32 },
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![E::Ok { id: 1 }, E::Ok { id: 2 }];
        let shape = vec_to_dataframe_split(&rows, SplitShape::PerVariantList).unwrap();
        // Single-variant short-circuit: DataFrameShape::Bare; single-column df.
        assert!(matches!(shape, DataFrameShape::Bare(_)));
        let sexp = shape.into_sexp();
        assert_eq!(sexp.xlength(), 1, "single-column data.frame expected");
    });
}

/// vec_to_dataframe_split on a multi-variant input returns a PerVariantList shape.
#[test]
fn vec_to_dataframe_split_multi_variant_regression() {
    #[derive(Serialize)]
    enum E {
        Ok { id: i32 },
        Err { msg: String },
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![
            E::Ok { id: 1 },
            E::Err { msg: "oops".into() },
            E::Ok { id: 2 },
        ];
        let shape = vec_to_dataframe_split(&rows, SplitShape::PerVariantList).unwrap();
        assert!(matches!(shape, DataFrameShape::PerVariantList(_)));
        let sexp = shape.into_sexp();
        assert_eq!(sexp.xlength(), 2, "expected 2 named partitions");
    });
}

// endregion

// region: map_to_dataframe regression

#[test]
fn map_to_dataframe_btreemap_basic() {
    use std::collections::BTreeMap;

    #[derive(Serialize)]
    struct Summary {
        cmax: f64,
        tmax: f64,
    }

    r_test_utils::with_r_thread(|| {
        let mut map: BTreeMap<i32, Summary> = BTreeMap::new();
        map.insert(
            1,
            Summary {
                cmax: 10.5,
                tmax: 2.0,
            },
        );
        map.insert(
            2,
            Summary {
                cmax: 8.1,
                tmax: 3.0,
            },
        );

        let df = map_to_dataframe(&map, "subject").unwrap();
        let sexp = df.into_sexp();
        assert_eq!(
            sexp.xlength(),
            3,
            "expected 3 columns: subject + cmax + tmax"
        );

        let names = sexp.get_names();
        assert_eq!(names.string_elt_str(0), Some("subject"));
    });
}

#[test]
fn hashmap_to_dataframe_sorted_keys() {
    use std::collections::HashMap;

    #[derive(Serialize)]
    struct Row {
        v: i32,
    }

    r_test_utils::with_r_thread(|| {
        let mut map: HashMap<i32, Row> = HashMap::new();
        map.insert(3, Row { v: 30 });
        map.insert(1, Row { v: 10 });
        map.insert(2, Row { v: 20 });

        let df = hashmap_to_dataframe(&map, "id").unwrap();
        let sexp = df.into_sexp();
        assert_eq!(sexp.xlength(), 2, "expected 2 columns: id + v");
    });
}

// endregion

// region: result_to_dataframe regression

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Obs {
    id: i32,
    value: f64,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct ErrRow {
    id: i32,
    reason: String,
}

#[test]
fn result_to_dataframe_auto_all_ok_bare() {
    r_test_utils::with_r_thread(|| {
        let rows: Vec<Result<Obs, ErrRow>> =
            vec![Ok(Obs { id: 1, value: 1.0 }), Ok(Obs { id: 2, value: 2.0 })];
        let shape = result_to_dataframe(
            &rows,
            ResultShape::Auto {
                empty_ok_sentinel: (),
            },
        )
        .unwrap();
        assert!(matches!(shape, DataFrameShape::Bare(_)));
    });
}

#[test]
fn result_to_dataframe_auto_mixed_split() {
    r_test_utils::with_r_thread(|| {
        let rows: Vec<Result<Obs, ErrRow>> = vec![
            Ok(Obs { id: 1, value: 1.0 }),
            Err(ErrRow {
                id: 2,
                reason: "bad".into(),
            }),
        ];
        let shape = result_to_dataframe(
            &rows,
            ResultShape::Auto {
                empty_ok_sentinel: (),
            },
        )
        .unwrap();
        assert!(matches!(
            shape,
            DataFrameShape::Split {
                results: SplitResults::Some(_),
                ..
            }
        ));
        let sexp = shape.into_sexp();
        assert_eq!(sexp.xlength(), 2, "results + error elements");
    });
}

#[test]
fn result_to_dataframe_split_all_err_uses_sentinel() {
    r_test_utils::with_r_thread(|| {
        let rows: Vec<Result<Obs, ErrRow>> = vec![Err(ErrRow {
            id: 1,
            reason: "x".into(),
        })];
        let shape = result_to_dataframe(
            &rows,
            ResultShape::Split {
                empty_ok_sentinel: "no ok rows".to_string(),
            },
        )
        .unwrap();
        let DataFrameShape::Split {
            results: SplitResults::None(sentinel),
            ..
        } = &shape
        else {
            panic!("expected Split with sentinel");
        };
        // The sentinel carries its own GC root (#1265) and exposes the
        // rooted SEXP for inspection.
        let s = sentinel.as_sexp();
        assert_eq!(s.xlength(), 1, "sentinel STRSXP length");
        assert_eq!(s.string_elt_str(0), Some("no ok rows"));
    });
}

/// A `DataFrameShape` is rooted by construction (#1265): holding it across R
/// allocations and converting later must preserve the children — the
/// pre-#1265 convert-immediately contract is gone.
#[test]
fn dataframe_shape_survives_allocations_before_conversion() {
    #[derive(Serialize)]
    enum E {
        Click { x: f64 },
        Scroll { delta: f64 },
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![E::Click { x: 1.0 }, E::Scroll { delta: -1.0 }];
        let shape = vec_to_dataframe_split(&rows, SplitShape::PerVariantList).unwrap();

        // Allocate after the helper returned but before the conversion.
        for i in 0..64i32 {
            let v: Vec<f64> = (0..32).map(|j| f64::from(i + j)).collect();
            let _ = v.into_sexp();
        }

        let DataFrameShape::PerVariantList(parts) = shape else {
            panic!("expected PerVariantList");
        };
        assert_eq!(parts.len(), 2);
        for (name, df) in &parts {
            assert_eq!(df.nrow(), 1, "partition {name} corrupted");
        }
    });
}

#[test]
fn result_to_dataframe_collated_yields_bare() {
    r_test_utils::with_r_thread(|| {
        let rows: Vec<Result<Obs, ErrRow>> = vec![
            Ok(Obs { id: 1, value: 1.0 }),
            Err(ErrRow {
                id: 2,
                reason: "bad".into(),
            }),
        ];
        let shape = result_to_dataframe(&rows, ResultShape::<()>::Collated).unwrap();
        let DataFrameShape::Bare(df) = shape else {
            panic!("expected Bare");
        };
        let sexp = df.into_sexp();
        // is_error + id (union of Obs.id and ErrRow.id) + value + reason
        assert_eq!(sexp.xlength(), 4, "is_error + id + value + reason");
        let names = sexp.get_names();
        assert_eq!(
            names.string_elt_str(0),
            Some("is_error"),
            "is_error first column"
        );
    });
}

// endregion

// region: SplitShape variants

#[test]
fn split_pervariantlist_with_tag_prepends_column() {
    #[derive(Serialize)]
    enum E {
        Click { x: f64 },
        Scroll { delta: f64 },
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![E::Click { x: 1.0 }, E::Scroll { delta: -1.0 }];
        let shape = vec_to_dataframe_split(
            &rows,
            SplitShape::PerVariantListWithTag {
                column: "variant".into(),
            },
        )
        .unwrap();
        let DataFrameShape::PerVariantList(parts) = shape else {
            panic!("expected PerVariantList");
        };
        assert_eq!(parts.len(), 2);
        // Each partition df should have a leading "variant" column.
        for (name, df) in parts {
            let sexp = df.into_sexp();
            let names = sexp.get_names();
            assert_eq!(
                names.string_elt_str(0),
                Some("variant"),
                "variant column should be first in {name}"
            );
        }
    });
}

#[test]
fn per_variant_frames_lose_interleaving_even_with_a_tag_column() {
    #[derive(Serialize)]
    enum Event {
        Click { x: i32 },
        Reset,
    }

    r_test_utils::with_r_thread(|| {
        for tagged in [false, true] {
            let shape = || {
                if tagged {
                    SplitShape::PerVariantListWithTag {
                        column: "variant".into(),
                    }
                } else {
                    SplitShape::PerVariantList
                }
            };
            let first = vec_to_dataframe_split(
                &[Event::Click { x: 1 }, Event::Reset, Event::Click { x: 2 }],
                shape(),
            )
            .unwrap();
            let second = vec_to_dataframe_split(
                &[Event::Click { x: 1 }, Event::Click { x: 2 }, Event::Reset],
                shape(),
            )
            .unwrap();
            let scope = unsafe { ProtectScope::new() };
            let first = unsafe { scope.protect(first.into_sexp()) };
            let second = unsafe { scope.protect(second.into_sexp()) };
            assert!(first.is_identical(*second));
        }
    });
}

// region: reading grouped outputs (#1321)

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Grouped {
    Click { x: i32 },
    Reset,
    Open { file: String },
}

#[test]
fn split_readers_keep_list_order_and_count_unit_rows() {
    r_test_utils::with_r_thread(|| {
        use Grouped::*;
        let rows = [
            Reset,
            Click { x: 2 },
            Reset,
            Open { file: "a".into() },
            Click { x: 5 },
        ];
        for tagged in [false, true] {
            let shape = || {
                if tagged {
                    SplitShape::PerVariantListWithTag {
                        column: "kind".into(),
                    }
                } else {
                    SplitShape::PerVariantList
                }
            };
            let parts = vec_to_dataframe_split(&rows, shape()).unwrap();
            let round: Vec<Grouped> =
                dataframe_to_vec_split(parts.into_sexp(), shape(), None).unwrap();
            assert_eq!(
                round,
                [
                    Reset,
                    Reset,
                    Click { x: 2 },
                    Click { x: 5 },
                    Open { file: "a".into() }
                ]
            );

            let empty = vec_to_dataframe_split::<Grouped>(&[], shape()).unwrap();
            assert!(
                dataframe_to_vec_split::<Grouped>(empty.into_sexp(), shape(), None)
                    .unwrap()
                    .is_empty()
            );
            for one in [Reset, Click { x: 3 }] {
                let single = vec_to_dataframe_split(&[one.clone(), one.clone()], shape()).unwrap();
                let input = unsafe { miniextendr_api::OwnedProtect::new(single.into_sexp()) };
                let hint = if tagged {
                    None
                } else {
                    let err = dataframe_to_vec_split::<Grouped>(*input, shape(), None).unwrap_err();
                    assert!(err.to_string().contains("bare_variant"));
                    Some(if one == Reset { "reset" } else { "click" })
                };
                let round: Vec<Grouped> = dataframe_to_vec_split(*input, shape(), hint).unwrap();
                assert_eq!(round, [one.clone(), one]);
            }
        }
        let collated = || SplitShape::Collated {
            column: "kind".into(),
        };
        let merged = vec_to_dataframe_split(&rows, collated()).unwrap();
        let round: Vec<Grouped> =
            dataframe_to_vec_split(merged.into_sexp(), collated(), None).unwrap();
        assert_eq!(round, rows);
    });
}

#[test]
fn split_readers_reject_wrong_tags_and_bad_partition_names() {
    r_test_utils::with_r_thread(|| {
        let shape = || SplitShape::PerVariantListWithTag {
            column: "kind".into(),
        };
        let group = || vec_to_dataframe_split(&[Grouped::Reset, Grouped::Reset], shape()).unwrap();
        let mut wrong = NamedListBuilder::with_capacity(2);
        wrong.push("click", group());
        wrong.push("open", group());
        let err = dataframe_to_vec_split::<Grouped>(wrong.into_sexp(), shape(), None)
            .unwrap_err()
            .to_string();
        for word in ["click", "open", "reset", "row 1", "row 2"] {
            assert!(err.contains(word), "{err}");
        }
        for name in ["reset", ""] {
            let mut list = NamedListBuilder::with_capacity(2);
            list.push("reset", group());
            list.push(name, group());
            let err =
                dataframe_to_vec_split::<Grouped>(list.into_sexp(), shape(), None).unwrap_err();
            assert!(err.to_string().contains("unique"));
        }
        let mut invalid = NamedListBuilder::with_capacity(1);
        invalid.push("reset", 1_i32);
        assert!(dataframe_to_vec_split::<Grouped>(invalid.into_sexp(), shape(), None).is_err());
    });
}

#[test]
fn result_reader_keeps_both_groups_and_validates_the_sentinel() {
    r_test_utils::with_r_thread(|| {
        let ok = || Ok(Obs { id: 2, value: 3.5 });
        let err = || {
            Err(ErrRow {
                id: 1,
                reason: "a".into(),
            })
        };
        let shape = || ResultShape::Split {
            empty_ok_sentinel: "empty",
        };
        for rows in [vec![], vec![ok()], vec![err()], vec![err(), ok(), err()]] {
            let shape = result_to_dataframe(&rows, shape()).unwrap();
            let split = unsafe { miniextendr_api::OwnedProtect::new(shape.into_sexp()) };
            let mut expected = rows;
            if !expected.iter().any(Result::is_ok) {
                assert!(dataframe_to_results_split::<Obs, ErrRow>(*split, ()).is_err());
            }
            expected.sort_by_key(Result::is_err);
            let actual: Vec<Result<Obs, ErrRow>> =
                dataframe_to_results_split(*split, "empty").unwrap();
            assert_eq!(actual, expected);
        }
        let mut reversed = NamedListBuilder::with_capacity(2);
        reversed.push("error", vec_to_dataframe(&[err().unwrap_err()]).unwrap());
        reversed.push("results", ());
        let actual: Vec<Result<Obs, ErrRow>> =
            dataframe_to_results_split(reversed.into_sexp(), ()).unwrap();
        assert_eq!(actual, [err()]);
        let mut malformed = NamedListBuilder::with_capacity(1);
        malformed.push("error", ());
        assert!(dataframe_to_results_split::<Obs, ErrRow>(malformed.into_sexp(), ()).is_err());
        let mut swapped = NamedListBuilder::with_capacity(2);
        swapped.push(
            "results",
            vec_to_dataframe(&[err().unwrap_err(), err().unwrap_err()]).unwrap(),
        );
        swapped.push("error", vec_to_dataframe(&[ok().unwrap()]).unwrap());
        let message = dataframe_to_results_split::<Obs, ErrRow>(swapped.into_sexp(), ())
            .unwrap_err()
            .to_string();
        for word in ["results: row 1", "row 2", "error: row 1"] {
            assert!(message.contains(word), "{message}");
        }
    });
}

#[test]
fn split_reader_stack_use_is_independent_of_row_count() {
    r_test_utils::with_r_thread(|| {
        let rows: Vec<_> = (0..5_000).map(|x| Grouped::Click { x }).collect();
        let df = vec_to_dataframe_split(&rows, SplitShape::PerVariantList).unwrap();
        let input = unsafe { miniextendr_api::OwnedProtect::new(df.into_sexp()) };
        let round: Vec<Grouped> =
            miniextendr_api::protect_headroom::with_protect_headroom(1_000, || {
                dataframe_to_vec_split(*input, SplitShape::PerVariantList, Some("click")).unwrap()
            });
        assert_eq!(round, rows);
    });
}

// endregion

#[test]
fn split_collated_emits_single_df_with_tag() {
    #[derive(Serialize)]
    enum E {
        Click { x: f64 },
        Scroll { delta: f64 },
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![E::Click { x: 1.0 }, E::Scroll { delta: -1.0 }];
        let shape = vec_to_dataframe_split(
            &rows,
            SplitShape::Collated {
                column: "kind".into(),
            },
        )
        .unwrap();
        let DataFrameShape::Bare(df) = shape else {
            panic!("expected Bare");
        };
        let sexp = df.into_sexp();
        // kind + x + delta = 3 columns
        assert_eq!(sexp.xlength(), 3, "kind + x + delta");
        let names = sexp.get_names();
        assert_eq!(names.string_elt_str(0), Some("kind"));
    });
}

#[test]
fn split_collated_empty_input_errors() {
    #[derive(Serialize)]
    #[allow(dead_code)]
    enum E {
        Click { x: f64 },
    }

    r_test_utils::with_r_thread(|| {
        let rows: Vec<E> = Vec::new();
        let res = vec_to_dataframe_split(&rows, SplitShape::Collated { column: "k".into() });
        assert!(res.is_err(), "collated empty input must error");
    });
}

// endregion

// region: vec_to_dataframe_flatten_enums (#1056)

/// The ordered column names of a data.frame SEXP.
fn col_names(sexp: miniextendr_api::SEXP) -> Vec<String> {
    let names = sexp.get_names();
    (0..names.xlength())
        .map(|i| names.string_elt_str(i).unwrap_or("<NA>").to_string())
        .collect()
}

/// The column SEXP for `name`, or panic.
fn col(sexp: miniextendr_api::SEXP, name: &str) -> miniextendr_api::SEXP {
    let names = sexp.get_names();
    for i in 0..names.xlength() {
        if names.string_elt_str(i) == Some(name) {
            return sexp.vector_elt(i);
        }
    }
    panic!("column {name:?} not found in {:?}", col_names(sexp));
}

/// Externally-tagged enum field, two struct variants across rows: the enum
/// field flattens into a `action_variant` tag plus the union of the variants'
/// payload columns, NA-filled where a variant lacks a field.
#[test]
fn flatten_enum_field_externally_tagged_two_variants() {
    #[derive(Serialize)]
    enum Action {
        Add { file: f64, weight: f64 },
        Init { path: String },
    }
    #[derive(Serialize)]
    struct AuditRow {
        id: i32,
        action: Action,
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![
            AuditRow {
                id: 1,
                action: Action::Add {
                    file: 10.0,
                    weight: 2.5,
                },
            },
            AuditRow {
                id: 2,
                action: Action::Init {
                    path: "/tmp".into(),
                },
            },
        ];
        let df = vec_to_dataframe_flatten_enums(&rows, &["action"]).unwrap();
        let sexp = df.into_sexp();
        let names = col_names(sexp);
        // id, action_variant, then the union of Add (file, weight) + Init (path).
        assert_eq!(names[0], "id", "scalar field stays first");
        assert!(
            names.contains(&"action_variant".to_string()),
            "tag column present, got {names:?}"
        );
        assert!(names.contains(&"action_file".to_string()), "{names:?}");
        assert!(names.contains(&"action_weight".to_string()), "{names:?}");
        assert!(names.contains(&"action_path".to_string()), "{names:?}");

        // Tag values.
        let variant = col(sexp, "action_variant");
        assert_eq!(variant.string_elt_str(0), Some("Add"));
        assert_eq!(variant.string_elt_str(1), Some("Init"));

        // Row 0 (Add) has file=10, weight=2.5, path=NA.
        let file = col(sexp, "action_file");
        assert_eq!(file.real_elt(0), 10.0);
        assert!(file.real_elt(1).is_nan(), "Init row file should be NA");
        let path = col(sexp, "action_path");
        assert_eq!(path.string_elt_str(0), None, "Add row path should be NA");
        assert_eq!(path.string_elt_str(1), Some("/tmp"));
    });
}

/// A unit variant mixed with a data variant: unit rows get the tag plus NA for
/// the data variant's payload columns.
#[test]
fn flatten_enum_field_unit_variant_mixed() {
    #[derive(Serialize)]
    enum Action {
        Reset,
        Set { value: f64 },
    }
    #[derive(Serialize)]
    struct Row {
        id: i32,
        action: Action,
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![
            Row {
                id: 1,
                action: Action::Set { value: 7.0 },
            },
            Row {
                id: 2,
                action: Action::Reset,
            },
        ];
        let df = vec_to_dataframe_flatten_enums(&rows, &["action"]).unwrap();
        let sexp = df.into_sexp();
        let variant = col(sexp, "action_variant");
        assert_eq!(variant.string_elt_str(0), Some("Set"));
        assert_eq!(variant.string_elt_str(1), Some("Reset"));
        let value = col(sexp, "action_value");
        assert_eq!(value.real_elt(0), 7.0);
        assert!(
            value.real_elt(1).is_nan(),
            "unit-variant row payload should be NA"
        );
    });
}

/// `Option<Enum>` with a `None` row: the tag and payload columns are NA for
/// that row.
#[test]
fn flatten_enum_field_option_none() {
    #[derive(Serialize)]
    enum Action {
        Go { steps: f64 },
    }
    #[derive(Serialize)]
    struct Row {
        id: i32,
        action: Option<Action>,
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![
            Row {
                id: 1,
                action: Some(Action::Go { steps: 3.0 }),
            },
            Row {
                id: 2,
                action: None,
            },
        ];
        let df = vec_to_dataframe_flatten_enums(&rows, &["action"]).unwrap();
        let sexp = df.into_sexp();
        let variant = col(sexp, "action_variant");
        assert_eq!(variant.string_elt_str(0), Some("Go"));
        assert_eq!(variant.string_elt_str(1), None, "None row tag should be NA");
        let steps = col(sexp, "action_steps");
        assert_eq!(steps.real_elt(0), 3.0);
        assert!(steps.real_elt(1).is_nan(), "None row payload should be NA");
    });
}

/// Newtype variant wrapping a struct: its fields flatten under the prefix.
#[test]
fn flatten_enum_field_newtype_wrapping_struct() {
    #[derive(Serialize)]
    struct Coords {
        x: f64,
        y: f64,
    }
    #[derive(Serialize)]
    enum Shape {
        Point(Coords),
        Empty,
    }
    #[derive(Serialize)]
    struct Row {
        id: i32,
        shape: Shape,
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![
            Row {
                id: 1,
                shape: Shape::Point(Coords { x: 1.0, y: 2.0 }),
            },
            Row {
                id: 2,
                shape: Shape::Empty,
            },
        ];
        let df = vec_to_dataframe_flatten_enums(&rows, &["shape"]).unwrap();
        let sexp = df.into_sexp();
        let names = col_names(sexp);
        assert!(names.contains(&"shape_variant".to_string()), "{names:?}");
        assert!(names.contains(&"shape_x".to_string()), "{names:?}");
        assert!(names.contains(&"shape_y".to_string()), "{names:?}");
        let x = col(sexp, "shape_x");
        assert_eq!(x.real_elt(0), 1.0);
        assert!(x.real_elt(1).is_nan(), "Empty row x should be NA");
    });
}

/// A nested enum field NOT named in `flatten_enum_fields` retains the default
/// behaviour — it becomes a single list-column, not flattened.
#[test]
fn flatten_enum_field_untargeted_enum_stays_list_column() {
    #[derive(Serialize)]
    enum Action {
        Add { file: f64 },
    }
    #[derive(Serialize)]
    struct Row {
        id: i32,
        action: Action,
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![Row {
            id: 1,
            action: Action::Add { file: 1.0 },
        }];
        // Empty target set: nothing flattened.
        let df = vec_to_dataframe_flatten_enums(&rows, &[]).unwrap();
        let sexp = df.into_sexp();
        let names = col_names(sexp);
        assert_eq!(names, vec!["id".to_string(), "action".to_string()]);
        // The untargeted enum is a Generic (list) column.
        let action = col(sexp, "action");
        assert_eq!(
            action.type_of(),
            miniextendr_api::SEXPTYPE::VECSXP,
            "untargeted enum field must remain a list-column"
        );
    });
}

/// A non-enum nested struct field is unaffected by the new fn: it still
/// flattens to `parent_child` columns exactly as plain `vec_to_dataframe`.
#[test]
fn flatten_enum_field_nested_struct_unaffected() {
    #[derive(Serialize)]
    struct Meta {
        size: f64,
        ok: bool,
    }
    #[derive(Serialize)]
    struct Row {
        id: i32,
        meta: Meta,
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![
            Row {
                id: 1,
                meta: Meta {
                    size: 4.0,
                    ok: true,
                },
            },
            Row {
                id: 2,
                meta: Meta {
                    size: 9.0,
                    ok: false,
                },
            },
        ];
        // "meta" is targeted but it's NOT an enum — it must error (only enum /
        // Option<enum> fields are flattenable).
        assert!(
            vec_to_dataframe_flatten_enums(&rows, &["meta"]).is_err(),
            "targeting a non-enum struct field must error"
        );
        // Untargeted: behaves exactly like vec_to_dataframe — meta_size/meta_ok.
        let df = vec_to_dataframe_flatten_enums(&rows, &[]).unwrap();
        let sexp = df.into_sexp();
        let names = col_names(sexp);
        assert_eq!(
            names,
            vec![
                "id".to_string(),
                "meta_size".to_string(),
                "meta_ok".to_string()
            ]
        );
    });
}

/// An internally-tagged enum field (`#[serde(tag = ...)]`) is flattened in
/// place: the embedded tag rides along as a normal `<field>_<tag>` column and
/// the reader recovers both variants through the nested map.
#[test]
fn flatten_enum_field_internally_tagged_roundtrip() {
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "kind")]
    enum Action {
        Add { file: f64 },
        Reset,
    }
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Row {
        id: i32,
        action: Action,
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![
            Row {
                id: 1,
                action: Action::Add { file: 2.0 },
            },
            Row {
                id: 2,
                action: Action::Reset,
            },
        ];
        let df = vec_to_dataframe_flatten_enums(&rows, &["action"]).unwrap();
        let round: Vec<Row> = dataframe_to_vec(df.as_sexp()).unwrap();
        assert_eq!(round, rows);
        let sexp = df.as_sexp();
        let names = col_names(sexp);
        // The embedded tag becomes action_kind; no synthetic action_variant.
        assert!(names.contains(&"action_kind".to_string()), "{names:?}");
        assert!(
            !names.contains(&"action_variant".to_string()),
            "internally-tagged field must not synthesize a duplicate variant tag, got {names:?}"
        );
        let kind = col(sexp, "action_kind");
        assert_eq!(kind.string_elt_str(0), Some("Add"));
        assert_eq!(kind.string_elt_str(1), Some("Reset"));
        let file = col(sexp, "action_file");
        assert_eq!(file.real_elt(0), 2.0);
        assert!(file.real_elt(1).is_nan(), "Reset row file should be NA");
    });
}

// endregion

// region: split/flattened enum reader round-trip (#1060 + #1061)

/// A missing internally tagged enum uses its embedded tag as the presence signal.
#[test]
fn flatten_enum_field_optional_internal_tag_roundtrip() {
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    enum Action {
        Update { value: Option<i32> },
        Reset,
    }
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Row {
        action: Option<Action>,
    }

    r_test_utils::with_r_thread(|| {
        let rows = [
            Row {
                action: Some(Action::Update { value: Some(5) }),
            },
            Row { action: None },
            Row {
                action: Some(Action::Update { value: None }),
            },
            Row {
                action: Some(Action::Reset),
            },
        ];
        let df = vec_to_dataframe_flatten_enums(&rows, &["action"]).unwrap();
        let round: Vec<Row> =
            dataframe_to_vec_with_enum_tags(df.as_sexp(), &[("action", "action_kind")]).unwrap();
        assert_eq!(round, rows);
    });
}

/// Nested enum field round-trip: unit + struct variants across rows, asserting
/// full `Vec<T>` equality after write → read.
#[test]
fn flatten_enum_reader_struct_and_unit_variants_roundtrip() {
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    enum Action {
        Reset,
        Add { file: f64, weight: f64 },
        Init { path: String },
    }
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct AuditRow {
        id: i32,
        action: Action,
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![
            AuditRow {
                id: 1,
                action: Action::Add {
                    file: 10.0,
                    weight: 2.5,
                },
            },
            AuditRow {
                id: 2,
                action: Action::Init {
                    path: "/tmp".into(),
                },
            },
            AuditRow {
                id: 3,
                action: Action::Reset,
            },
        ];
        let df = vec_to_dataframe_flatten_enums(&rows, &["action"]).unwrap();
        let sexp = df.as_sexp();
        // The default reader (no config) reads flattened enum fields via the
        // `<field>_variant` convention.
        let round: Vec<AuditRow> = dataframe_to_vec(sexp).unwrap();
        assert_eq!(round, rows);
    });
}

/// Newtype variant wrapping a struct round-trips (its inner fields flatten
/// under the prefix).
#[test]
fn flatten_enum_reader_newtype_variant_roundtrip() {
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Coords {
        x: f64,
        y: f64,
    }
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    enum Shape {
        Empty,
        Point(Coords),
    }
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Row {
        id: i32,
        shape: Shape,
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![
            Row {
                id: 1,
                shape: Shape::Point(Coords { x: 1.0, y: 2.0 }),
            },
            Row {
                id: 2,
                shape: Shape::Empty,
            },
        ];
        let df = vec_to_dataframe_flatten_enums(&rows, &["shape"]).unwrap();
        let round: Vec<Row> = dataframe_to_vec(df.as_sexp()).unwrap();
        assert_eq!(round, rows);
    });
}

/// `Option`-bearing payload field with a `None` row round-trips (the payload
/// cell is NA, read back as `None`).
#[test]
fn flatten_enum_reader_option_payload_field_roundtrip() {
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    enum Action {
        Go { steps: Option<f64>, label: String },
    }
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Row {
        id: i32,
        action: Action,
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![
            Row {
                id: 1,
                action: Action::Go {
                    steps: Some(3.0),
                    label: "a".into(),
                },
            },
            Row {
                id: 2,
                action: Action::Go {
                    steps: None,
                    label: "b".into(),
                },
            },
        ];
        let df = vec_to_dataframe_flatten_enums(&rows, &["action"]).unwrap();
        let round: Vec<Row> = dataframe_to_vec(df.as_sexp()).unwrap();
        assert_eq!(round, rows);
    });
}

/// `Option<Enum>` field with a `None` row: the NA tag column reads back as
/// `None`; a present row reads back as `Some(variant)`.
#[test]
fn flatten_enum_reader_option_enum_none_roundtrip() {
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    enum Action {
        Go { steps: f64 },
    }
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Row {
        id: i32,
        action: Option<Action>,
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![
            Row {
                id: 1,
                action: Some(Action::Go { steps: 3.0 }),
            },
            Row {
                id: 2,
                action: None,
            },
        ];
        let df = vec_to_dataframe_flatten_enums(&rows, &["action"]).unwrap();
        let round: Vec<Row> = dataframe_to_vec(df.as_sexp()).unwrap();
        assert_eq!(round, rows);
    });
}

/// #1320 repro, default behaviour pinned: an `Option<NestedStruct>` whose
/// sub-field is literally named `variant` collides with the enum tag-column
/// name (`meta_variant`) — an NA in that cell reads the *whole struct* back as
/// `None`, dropping the other sub-fields. This is the documented lossy
/// default; [`option_nested_struct_with_struct_fields_roundtrips`] is the fix.
#[test]
fn option_nested_struct_tag_collision_default_is_lossy() {
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Meta {
        variant: Option<String>,
        size: f64,
    }
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Row {
        id: i32,
        meta: Option<Meta>,
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![
            Row {
                id: 1,
                meta: Some(Meta {
                    variant: Some("a".into()),
                    size: 1.0,
                }),
            },
            Row {
                id: 2,
                meta: Some(Meta {
                    variant: None,
                    size: 4.0,
                }),
            },
        ];
        // Columns: id, meta_variant, meta_size — `meta_variant` is NA at row 2.
        let df = vec_to_dataframe(&rows).unwrap();
        let round: Vec<Row> = dataframe_to_vec(df.as_sexp()).unwrap();
        // Row 1 survives (tag cell not NA → nested-struct read).
        assert_eq!(round[0], rows[0]);
        // Row 2's struct is silently dropped by the heuristic. If this
        // assertion starts failing, the lossy default documented in #1320
        // changed — update the docs alongside.
        assert_eq!(round[1], Row { id: 2, meta: None });
    });
}

/// #1320 fix: listing the field in `dataframe_to_vec_with_struct_fields`
/// disables the tag-column heuristic for it — the
/// `Meta { variant: None, size: 4.0 }` row round-trips losslessly.
#[test]
fn option_nested_struct_with_struct_fields_roundtrips() {
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Meta {
        variant: Option<String>,
        size: f64,
    }
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Row {
        id: i32,
        meta: Option<Meta>,
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![
            Row {
                id: 1,
                meta: Some(Meta {
                    variant: Some("a".into()),
                    size: 1.0,
                }),
            },
            Row {
                id: 2,
                meta: Some(Meta {
                    variant: None,
                    size: 4.0,
                }),
            },
        ];
        let df = vec_to_dataframe(&rows).unwrap();
        let round: Vec<Row> = dataframe_to_vec_with_struct_fields(df.as_sexp(), &["meta"]).unwrap();
        assert_eq!(round, rows);
    });
}

/// The struct-field opt-out is per-field: `Option<Enum>` `None` rows keep
/// round-tripping through `dataframe_to_vec_with_struct_fields` for fields
/// *not* listed — the tag-column heuristic still fires for them.
#[test]
fn struct_fields_optout_keeps_option_enum_none_for_other_fields() {
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    enum Action {
        Go { steps: f64 },
    }
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Meta {
        variant: Option<String>,
        size: f64,
    }
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Row {
        id: i32,
        meta: Option<Meta>,
        action: Option<Action>,
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![
            Row {
                id: 1,
                meta: Some(Meta {
                    variant: Some("x".into()),
                    size: 5.0,
                }),
                action: Some(Action::Go { steps: 3.0 }),
            },
            Row {
                id: 2,
                meta: Some(Meta {
                    variant: None,
                    size: 4.0,
                }),
                action: None,
            },
        ];
        let df = vec_to_dataframe_flatten_enums(&rows, &["action"]).unwrap();
        // `meta` is opted out (always a struct); `action` keeps the default
        // `action_variant` tag heuristic, so its `None` row still reads back.
        let round: Vec<Row> = dataframe_to_vec_with_struct_fields(df.as_sexp(), &["meta"]).unwrap();
        assert_eq!(round, rows);
    });
}

/// Top-level Collated frame round-trips: the whole row is an enum, tag column
/// named by the caller (symmetric with `SplitShape::Collated { column }`).
#[test]
fn collated_reader_roundtrip() {
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    enum Event {
        Login { user: String },
        Logout,
        Click { x: f64, y: f64 },
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![
            Event::Login { user: "a".into() },
            Event::Logout,
            Event::Click { x: 1.0, y: 2.0 },
        ];
        let shape = vec_to_dataframe_split(
            &rows,
            SplitShape::Collated {
                column: "kind".into(),
            },
        )
        .unwrap();
        let DataFrameShape::Bare(ref df) = shape else {
            panic!("Collated shape must be Bare, got a different shape");
        };
        let round: Vec<Event> = dataframe_to_vec_collated(df.as_sexp(), "kind").unwrap();
        assert_eq!(round, rows);
    });
}

/// Custom tag-column names round-trip on both the writer and reader
/// (#1061): the tag column is `state_tag`, payload columns stay `state_<sub>`.
#[test]
fn flatten_enum_reader_custom_tag_name_roundtrip() {
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    enum State {
        On,
        Off { reason: String },
    }
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Row {
        id: i32,
        state: State,
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![
            Row {
                id: 1,
                state: State::On,
            },
            Row {
                id: 2,
                state: State::Off {
                    reason: "boom".into(),
                },
            },
        ];
        let tags = [("state", "state_tag")];
        let df = vec_to_dataframe_flatten_enums_with_tags(&rows, &["state"], &tags).unwrap();
        let sexp = df.as_sexp();
        // Writer emitted the custom tag column, not the default.
        let names = col_names(sexp);
        assert!(
            names.contains(&"state_tag".to_string()),
            "custom tag column present, got {names:?}"
        );
        assert!(
            !names.contains(&"state_variant".to_string()),
            "default tag column must NOT be emitted, got {names:?}"
        );
        // Reader honours the same mapping.
        let round: Vec<Row> = dataframe_to_vec_with_enum_tags(sexp, &tags).unwrap();
        assert_eq!(round, rows);
    });
}

/// Reading with a tag mapping that names a non-existent column errors, naming
/// the expected column.
#[test]
fn flatten_enum_reader_missing_tag_column_errors() {
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    enum Action {
        Add { file: f64 },
    }
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Row {
        id: i32,
        action: Action,
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![Row {
            id: 1,
            action: Action::Add { file: 2.0 },
        }];
        // Writer used the default `action_variant`; reader asks for `action_tag`.
        let df = vec_to_dataframe_flatten_enums(&rows, &["action"]).unwrap();
        let err = dataframe_to_vec_with_enum_tags::<Row>(df.as_sexp(), &[("action", "action_tag")])
            .unwrap_err();
        let RSerdeError::Message(msg) = err else {
            panic!("expected a Message error, got {err:?}");
        };
        assert!(
            msg.contains("action_tag"),
            "error must name the expected tag column, got: {msg}"
        );
    });
}

/// An unknown variant string in the tag cell surfaces serde's standard
/// `unknown variant` error listing the known variants.
#[test]
fn flatten_enum_reader_unknown_variant_errors() {
    #[derive(Serialize)]
    enum Wide {
        Add { file: f64 },
        Bogus { file: f64 },
    }
    #[derive(Serialize)]
    struct WideRow {
        id: i32,
        action: Wide,
    }
    // `Narrow` knows only `Add`. It also derives Serialize + PartialEq so the
    // test can prove a positive round-trip first (which reads the fields) and
    // then hit the unknown-variant error on the wider frame.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    enum Narrow {
        Add { file: f64 },
    }
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct NarrowRow {
        id: i32,
        action: Narrow,
    }

    r_test_utils::with_r_thread(|| {
        // Positive control: an all-`Add` frame round-trips as `NarrowRow`.
        let narrow = vec![NarrowRow {
            id: 1,
            action: Narrow::Add { file: 1.0 },
        }];
        let ndf = vec_to_dataframe_flatten_enums(&narrow, &["action"]).unwrap();
        let round: Vec<NarrowRow> = dataframe_to_vec(ndf.as_sexp()).unwrap();
        assert_eq!(round, narrow);

        // A frame carrying the unknown `Bogus` variant fails on that row.
        let wide = vec![
            WideRow {
                id: 1,
                action: Wide::Add { file: 1.0 },
            },
            WideRow {
                id: 2,
                action: Wide::Bogus { file: 2.0 },
            },
        ];
        let df = vec_to_dataframe_flatten_enums(&wide, &["action"]).unwrap();
        let err = dataframe_to_vec::<NarrowRow>(df.as_sexp()).unwrap_err();
        let RSerdeError::Message(msg) = err else {
            panic!("expected a Message error, got {err:?}");
        };
        assert!(
            msg.contains("Bogus") || msg.to_lowercase().contains("unknown variant"),
            "error must flag the unknown variant, got: {msg}"
        );
    });
}

/// Tuple variant round-trips: payload lands as `<field>__0` / `<field>__1`
/// (the writer's `_N` convention under the field prefix) and the
/// `EnumTupleSeqAccess` reader reassembles it; the unit-variant row leaves the
/// tuple columns NA and reads back untouched.
#[test]
fn flatten_enum_reader_tuple_variant_roundtrip() {
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    enum Measure {
        Empty,
        Pair(f64, f64),
    }
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Row {
        id: i32,
        m: Measure,
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![
            Row {
                id: 1,
                m: Measure::Pair(1.5, -2.0),
            },
            Row {
                id: 2,
                m: Measure::Empty,
            },
        ];
        let df = vec_to_dataframe_flatten_enums(&rows, &["m"]).unwrap();
        let sexp = df.as_sexp();
        // Pin the writer's tuple-payload column names before reading back.
        let names = col_names(sexp);
        assert!(names.contains(&"m_variant".to_string()), "{names:?}");
        assert!(names.contains(&"m__0".to_string()), "{names:?}");
        assert!(names.contains(&"m__1".to_string()), "{names:?}");
        let round: Vec<Row> = dataframe_to_vec(sexp).unwrap();
        assert_eq!(round, rows);
    });
}

// endregion

// region: nested union discovery (#1370)

/// A nested struct's field that the first row omits
/// (`skip_serializing_if`) still gets its column, inside the parent's block,
/// NA on the rows that lack it.
#[test]
fn nested_field_omitted_by_first_row_gets_column() {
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

    r_test_utils::with_r_thread(|| {
        let rows = vec![
            Entry {
                path: "a".into(),
                metadata: Metadata {
                    hash: "h1".into(),
                    message: None,
                },
                size: 1.0,
            },
            Entry {
                path: "b".into(),
                metadata: Metadata {
                    hash: "h2".into(),
                    message: Some("why".into()),
                },
                size: 2.0,
            },
        ];
        let df = vec_to_dataframe(&rows).unwrap();
        let sexp = df.as_sexp();
        // The late field joins its siblings, ahead of later top-level keys.
        assert_eq!(
            col_names(sexp),
            ["path", "metadata_hash", "metadata_message", "size"]
        );
        let message = col(sexp, "metadata_message");
        assert_eq!(message.type_of(), miniextendr_api::SEXPTYPE::STRSXP);
        assert_eq!(message.string_elt_str(0), None, "row 1 lacks the field");
        assert_eq!(message.string_elt_str(1), Some("why"));
        assert_eq!(col(sexp, "metadata_hash").string_elt_str(1), Some("h2"));
        assert_eq!(col(sexp, "size").real_elt(1), 2.0);
    });
}

/// The same two levels down: `outer_inner_note` exists although the first
/// row omits `note`.
#[test]
fn nested_field_omitted_two_levels_deep_gets_column() {
    #[derive(Serialize)]
    struct Inner {
        value: i32,
        #[serde(skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    }
    #[derive(Serialize)]
    struct Outer {
        inner: Inner,
        flag: bool,
    }
    #[derive(Serialize)]
    struct Row {
        id: i32,
        outer: Outer,
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![
            Row {
                id: 1,
                outer: Outer {
                    inner: Inner {
                        value: 10,
                        note: None,
                    },
                    flag: true,
                },
            },
            Row {
                id: 2,
                outer: Outer {
                    inner: Inner {
                        value: 20,
                        note: Some("deep".into()),
                    },
                    flag: false,
                },
            },
        ];
        let df = vec_to_dataframe(&rows).unwrap();
        let sexp = df.as_sexp();
        assert_eq!(
            col_names(sexp),
            ["id", "outer_inner_value", "outer_inner_note", "outer_flag"]
        );
        let note = col(sexp, "outer_inner_note");
        assert_eq!(note.type_of(), miniextendr_api::SEXPTYPE::STRSXP);
        assert_eq!(note.string_elt_str(0), None);
        assert_eq!(note.string_elt_str(1), Some("deep"));
        assert_eq!(col(sexp, "outer_inner_value").integer_elt(1), 20);
    });
}

/// A nested field that only the last row carries: NA on every earlier row.
#[test]
fn nested_field_only_in_last_row_gets_column() {
    #[derive(Serialize)]
    struct Stats {
        n: i32,
        #[serde(skip_serializing_if = "Option::is_none")]
        mean: Option<f64>,
    }
    #[derive(Serialize)]
    struct Row {
        id: i32,
        stats: Stats,
    }

    r_test_utils::with_r_thread(|| {
        let rows: Vec<Row> = (1..=4)
            .map(|id| Row {
                id,
                stats: Stats {
                    n: id * 10,
                    mean: (id == 4).then_some(2.5),
                },
            })
            .collect();
        let df = vec_to_dataframe(&rows).unwrap();
        let sexp = df.as_sexp();
        assert_eq!(col_names(sexp), ["id", "stats_n", "stats_mean"]);
        let mean = col(sexp, "stats_mean");
        assert_eq!(mean.type_of(), miniextendr_api::SEXPTYPE::REALSXP);
        for i in 0..3 {
            assert!(mean.real_elt(i).is_nan(), "row {i} lacks `mean`");
        }
        assert_eq!(mean.real_elt(3), 2.5);
    });
}

/// A nested `Option<Struct>` that is `None` in the first row flattens from a
/// later row's value, and the `None` row is NA across its columns.
#[test]
fn nested_option_struct_none_in_first_row_flattens() {
    #[derive(Serialize)]
    struct Location {
        lat: f64,
        lon: f64,
    }
    #[derive(Serialize)]
    struct Site {
        name: String,
        location: Option<Location>,
    }
    #[derive(Serialize)]
    struct Row {
        id: i32,
        site: Site,
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![
            Row {
                id: 1,
                site: Site {
                    name: "unknown".into(),
                    location: None,
                },
            },
            Row {
                id: 2,
                site: Site {
                    name: "base".into(),
                    location: Some(Location {
                        lat: 59.9,
                        lon: 10.7,
                    }),
                },
            },
        ];
        let df = vec_to_dataframe(&rows).unwrap();
        let sexp = df.as_sexp();
        assert_eq!(
            col_names(sexp),
            ["id", "site_name", "site_location_lat", "site_location_lon"]
        );
        let lat = col(sexp, "site_location_lat");
        assert_eq!(lat.type_of(), miniextendr_api::SEXPTYPE::REALSXP);
        assert!(lat.real_elt(0).is_nan(), "None row is NA");
        assert_eq!(lat.real_elt(1), 59.9);
        assert!(col(sexp, "site_location_lon").real_elt(0).is_nan());
    });
}

/// #1370: a nested `Option<String>` that is `None` in the first row is a
/// character column, as it is when the `Some` row comes first, so the frame
/// reads back.
#[test]
fn nested_option_scalar_none_first_is_typed_column() {
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Meta {
        variant: Option<String>,
        size: f64,
    }
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Row {
        id: i32,
        meta: Meta,
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![
            Row {
                id: 1,
                meta: Meta {
                    variant: None,
                    size: 4.0,
                },
            },
            Row {
                id: 2,
                meta: Meta {
                    variant: Some("x".into()),
                    size: 5.0,
                },
            },
        ];
        let df = vec_to_dataframe(&rows).unwrap();
        let sexp = df.as_sexp();
        let variant = col(sexp, "meta_variant");
        assert_eq!(variant.type_of(), miniextendr_api::SEXPTYPE::STRSXP);
        assert_eq!(variant.string_elt_str(0), None);
        assert_eq!(variant.string_elt_str(1), Some("x"));
        let round: Vec<Row> = dataframe_to_vec(sexp).unwrap();
        assert_eq!(round, rows);
    });
}

/// `vec_to_dataframe_split` builds its frames through the union path, so a
/// nested field only a later row of a variant carries gets its column in the
/// per-variant and the collated shape.
#[test]
fn split_nested_field_omitted_by_first_row_gets_column() {
    #[derive(Serialize)]
    struct Meta {
        hash: i32,
        #[serde(skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    }
    #[derive(Serialize)]
    enum Event {
        Saved { meta: Meta },
    }

    r_test_utils::with_r_thread(|| {
        let rows = vec![
            Event::Saved {
                meta: Meta {
                    hash: 1,
                    note: None,
                },
            },
            Event::Saved {
                meta: Meta {
                    hash: 2,
                    note: Some("why".into()),
                },
            },
        ];
        let per_variant = vec_to_dataframe_split(&rows, SplitShape::PerVariantList).unwrap();
        let collated = vec_to_dataframe_split(
            &rows,
            SplitShape::Collated {
                column: "kind".into(),
            },
        )
        .unwrap();
        for (shape, names) in [
            (per_variant, &["meta_hash", "meta_note"][..]),
            (collated, &["kind", "meta_hash", "meta_note"][..]),
        ] {
            let DataFrameShape::Bare(df) = shape else {
                panic!("one variant gives a bare data.frame");
            };
            let sexp = df.as_sexp();
            assert_eq!(col_names(sexp), names);
            let note = col(sexp, "meta_note");
            assert_eq!(note.string_elt_str(0), None, "row 1 lacks the field");
            assert_eq!(note.string_elt_str(1), Some("why"));
        }
    });
}

// endregion

#[test]
fn scalar_and_dataframe_readers_check_wide_integer_bounds() {
    #[derive(Serialize, Deserialize)]
    struct Row<T> {
        value: T,
    }

    fn read<T: serde::de::DeserializeOwned>(value: f64) -> [Result<T, RSerdeError>; 2] {
        let frame = vec_to_dataframe(&[Row { value }]).unwrap();
        let scalar = frame.column_raw("value").unwrap();
        [
            miniextendr_api::serde::from_r(scalar),
            dataframe_to_vec::<Row<T>>(frame.as_sexp()).map(|mut rows| rows.pop().unwrap().value),
        ]
    }

    r_test_utils::with_r_thread(|| {
        let signed_limit = 2.0_f64.powi(63);
        let unsigned_limit = 2.0_f64.powi(64);
        let frame = vec_to_dataframe(&[
            Row {
                value: signed_limit,
            },
            Row { value: 1.0 },
            Row {
                value: signed_limit,
            },
        ])
        .unwrap();
        let error = dataframe_to_vec::<Row<i64>>(frame.as_sexp()).err().unwrap();
        assert_eq!(
            error.to_string(),
            "row 1: overflow converting f64 to i64; row 3: overflow converting f64 to i64"
        );
        for result in read::<i64>(signed_limit) {
            assert!(
                matches!(
                    result,
                    Err(RSerdeError::Overflow {
                        from: "f64",
                        to: "i64"
                    } | RSerdeError::NotInteger { to: "i64", .. })
                ),
                "{result:?}"
            );
        }
        for result in read::<u64>(unsigned_limit) {
            assert!(
                matches!(
                    result,
                    Err(RSerdeError::Overflow {
                        from: "f64",
                        to: "u64"
                    } | RSerdeError::NotInteger { to: "u64", .. })
                ),
                "{result:?}"
            );
        }
        for result in read::<i64>(signed_limit.next_down()) {
            assert_eq!(result.unwrap(), i64::MAX - 1023);
        }
        for result in read::<u64>(unsigned_limit.next_down()) {
            assert_eq!(result.unwrap(), u64::MAX - 2047);
        }
        for result in read::<u32>(f64::from(u32::MAX)) {
            assert_eq!(result.unwrap(), u32::MAX);
        }
        for result in read::<i64>(-signed_limit) {
            assert_eq!(result.unwrap(), i64::MIN);
        }
    });
}

#[test]
fn split_rejects_partial_unit_variant() {
    struct BrokenUnit;

    impl Serialize for BrokenUnit {
        fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.serialize_unit_variant("Action", 0, "Done")?;
            Err(serde::ser::Error::custom("unit refused"))
        }
    }

    r_test_utils::with_r_thread(|| {
        let result = vec_to_dataframe_split(&[BrokenUnit], SplitShape::PerVariantList);
        assert!(matches!(result, Err(e) if e.to_string().contains("unit refused")));
    });
}

#[test]
fn flatten_rejects_partial_none() {
    #[derive(Serialize)]
    struct Row {
        id: i32,
        action: BrokenNone,
    }

    struct BrokenNone;

    impl Serialize for BrokenNone {
        fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.serialize_none()?;
            Err(serde::ser::Error::custom("none refused"))
        }
    }

    r_test_utils::with_r_thread(|| {
        let result = vec_to_dataframe_flatten_enums(
            &[Row {
                id: 1,
                action: BrokenNone,
            }],
            &["action"],
        );
        assert!(matches!(result, Err(e) if e.to_string().contains("none refused")));
    });
}
