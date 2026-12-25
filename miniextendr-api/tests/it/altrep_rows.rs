//! A plain data frame over one row-major allocation: no table subclass, no
//! column transpose, and no Rust owner hidden in a data.frame attribute.
use crate::r_test_utils;
use miniextendr_api::expression::{RCall, r_eval_str};
use miniextendr_api::{DataFrame, IntoR, NamedListBuilder, OwnedProtect, RVector, SexpExt, sys};
use std::{cell::Cell, rc::Rc};

struct Row {
    id: i32,
    label: Option<String>,
    id_reads: Cell<usize>,
    label_reads: Cell<usize>,
}

#[test]
fn frame_reads_only_the_requested_field_and_retains_rows_through_an_extracted_column() {
    r_test_utils::with_r_thread(|| unsafe {
        let rows = Rc::new(
            (1..=4)
                .map(|id| Row {
                    id,
                    label: (id != 2).then(|| format!("row {id}")),
                    id_reads: Cell::new(0),
                    label_reads: Cell::new(0),
                })
                .collect::<Vec<_>>(),
        );
        let owner = Rc::downgrade(&rows);
        let mut columns = NamedListBuilder::with_capacity(2);
        columns.push_field("id", &rows, |r| {
            r.id_reads.set(r.id_reads.get() + 1);
            &r.id
        });
        columns.push_field("label", &rows, |r| {
            r.label_reads.set(r.label_reads.get() + 1);
            &r.label
        });
        let frame = columns.into_data_frame().unwrap();
        assert_eq!((frame.nrow(), frame.ncol()), (4, 2));
        let id = frame.column::<RVector<i32>>("id").unwrap().unwrap();
        let label = frame
            .column::<RVector<Option<String>>>("label")
            .unwrap()
            .unwrap();
        assert!(id.is_altrep() && label.is_altrep());
        assert_eq!(label.clone().into_sexp(), frame.as_sexp().vector_elt(1));
        assert!(frame.column::<RVector<i32>>("label").is_err());
        assert!(frame.column::<RVector<i32>>("unknown").unwrap().is_none());
        assert!(
            rows.iter()
                .all(|r| r.id_reads.get() == 0 && r.label_reads.get() == 0)
        );
        assert_eq!(id.get(2).unwrap(), 3);
        assert_eq!(
            rows.iter().map(|r| r.id_reads.get()).collect::<Vec<_>>(),
            [0, 0, 1, 0]
        );
        let id_storage = frame.column_raw("id").unwrap();
        assert!(sys::INTEGER_OR_NULL(id_storage).is_null());
        // Force just the id column; the original row allocation isn't a flat i32 slice.
        assert_eq!(id_storage.as_slice::<i32>(), [1, 2, 3, 4]);
        assert!(rows.iter().all(|r| r.label_reads.get() == 0));
        {
            let env = OwnedProtect::new(RCall::new("new.env").eval_base().unwrap());
            sys::Rf_defineVar(sys::Rf_install(c"d".as_ptr()), frame.as_sexp(), env.get());
            sys::Rf_defineVar(
                sys::Rf_install(c"forwarded".as_ptr()),
                label.clone().into_sexp(),
                env.get(),
            );
            r_eval_str("stopifnot(is.data.frame(d)); z <- d; z$id[1] <- 42L; z$label[3] <- 'edit';
                saved <- unserialize(serialize(z, NULL));
                stopifnot(identical(saved, data.frame(id=c(42L,2:4), label=c('row 1',NA,'edit','row 4'))),
                          identical(d$id, 1:4), identical(d$label[3], 'row 3'),
                          identical(forwarded, d$label))", env.get()).unwrap();
            for name in ["z", "saved"] {
                let value = OwnedProtect::new(r_eval_str(name, env.get()).unwrap());
                let edited = DataFrame::from_sexp(value.get()).unwrap();
                let labels = edited
                    .column::<RVector<Option<String>>>("label")
                    .unwrap()
                    .unwrap();
                assert_eq!(labels.get(1).unwrap(), None);
                assert_eq!(labels.get(2).unwrap().as_deref(), Some("edit"));
                assert_eq!(label.get(2).unwrap().as_deref(), Some("row 3"));
            }
        }
        assert_eq!(rows[0].id, 1);
        drop((id, frame, rows));
        sys::R_gc();
        assert!(owner.upgrade().is_some());
        assert_eq!(label.get(1).unwrap(), None);
        assert_eq!(label.get(3).unwrap().as_deref(), Some("row 4"));
        drop(label);
        sys::R_gc();
        sys::R_gc();
        assert!(owner.upgrade().is_none());
    });
}

#[test]
fn detached_range_reads_only_requested_cells_and_does_not_retain_rows() {
    r_test_utils::with_r_thread(|| {
        let rows = Rc::new(
            (0..5)
                .map(|id| Row {
                    id,
                    label: Some(format!("row {id}")),
                    id_reads: Cell::new(0),
                    label_reads: Cell::new(0),
                })
                .collect::<Vec<_>>(),
        );
        let owner = Rc::downgrade(&rows);
        let mut columns = NamedListBuilder::with_capacity(2);
        columns.push_field("id", &rows, |row| {
            row.id_reads.set(row.id_reads.get() + 1);
            &row.id
        });
        columns.push_field("label", &rows, |row| {
            row.label_reads.set(row.label_reads.get() + 1);
            &row.label
        });
        let frame = columns.into_data_frame().unwrap();
        let ids = frame.column::<RVector<i32>>("id").unwrap().unwrap();
        let detached = ids.try_copy_to_r(1..=3).unwrap();
        assert_ne!(detached.as_sexp(), ids.as_sexp());
        assert!(!detached.is_altrep());
        assert!(unsafe { sys::INTEGER_OR_NULL(ids.as_sexp()) }.is_null());
        assert_eq!(
            rows.iter().map(|r| r.id_reads.get()).collect::<Vec<_>>(),
            [0, 1, 1, 1, 0]
        );
        assert!(rows.iter().all(|r| r.label_reads.get() == 0));
        drop((rows, frame));
        unsafe { sys::R_gc() };
        assert!(owner.upgrade().is_some());
        drop(ids);
        unsafe {
            sys::R_gc();
            sys::R_gc();
        }
        assert!(owner.upgrade().is_none());
        assert_eq!(detached.try_to_vec().unwrap(), [1, 2, 3]);
    });
}

#[test]
fn optional_integer_fields_keep_explicit_min_and_na_distinct() {
    r_test_utils::with_r_thread(|| {
        let rows: Rc<[_]> = Rc::from([(Some(i32::MIN), Some(42_i32)), (None, None)]);
        let mut b = NamedListBuilder::new();
        b.push_field("wide", &rows, |r| &r.0);
        b.push_field("narrow", &rows, |r| &r.1);
        let frame = b.into_data_frame().unwrap();
        assert_eq!(
            frame.column_raw("wide").unwrap().type_of(),
            miniextendr_api::SEXPTYPE::REALSXP
        );
        assert_eq!(
            frame.column_raw("narrow").unwrap().type_of(),
            miniextendr_api::SEXPTYPE::INTSXP
        );
        let x = frame
            .column::<RVector<Option<i32>>>("wide")
            .unwrap()
            .unwrap();
        assert_eq!(x.try_to_vec().unwrap(), [Some(i32::MIN), None]);
    });
}

#[derive(miniextendr_api::DataFrameRow)]
enum Band {
    Low,
    High,
}

#[derive(miniextendr_api::DataFrameRow)]
#[dataframe(tag = "source")]
struct Reading {
    #[dataframe(rename = "record.id")]
    id: i32,
    score: Option<i32>,
    label: Option<String>,
    pair: [f64; 2],
    #[dataframe(as_factor)]
    band: Option<Band>,
    #[dataframe(skip)]
    _skip: usize,
}

#[test]
fn derive_projects_rows_and_preserves_the_eager_schema() {
    use miniextendr_api::{IntoDataFrame, Lazy};
    let records = || {
        vec![
            Reading {
                id: 1,
                score: Some(i32::MIN),
                label: None,
                pair: [1., 2.],
                band: Some(Band::High),
                _skip: 99,
            },
            Reading {
                id: 2,
                score: None,
                label: Some("β".into()),
                pair: [3., 4.],
                band: None,
                _skip: 88,
            },
        ]
    };
    r_test_utils::with_r_thread(move || unsafe {
        for empty in [true, false] {
            let rows = || if empty { Vec::new() } else { records() };
            let expected = rows().into_dataframe().unwrap();
            let actual = OwnedProtect::new(Lazy::new(rows()).try_into_sexp().unwrap());
            let x = actual.get();
            assert!(!x.is_altrep());
            assert_eq!(x.len(), 7);
            for i in 1..x.xlength() {
                assert!(x.vector_elt(i).is_altrep());
            }
            assert!(sys::INTEGER_OR_NULL(x.vector_elt(1)).is_null());
            let env = OwnedProtect::new(RCall::new("new.env").eval_base().unwrap());
            sys::Rf_defineVar(sys::Rf_install(c"x".as_ptr()), x, env.get());
            sys::Rf_defineVar(
                sys::Rf_install(c"y".as_ptr()),
                expected.as_sexp(),
                env.get(),
            );
            r_eval_str(
                "stopifnot(identical(x,y), identical(unserialize(serialize(x,NULL)), y))",
                env.get(),
            )
            .unwrap();
            if !empty {
                r_eval_str("z <- x; z$record.id[1] <- 9L; z$band[1] <- 'Low'; stopifnot(identical(x,y),z$band[1]=='Low')",env.get()).unwrap();
            }
        }
    });
}

#[test]
fn lazy_writer_preserves_transforms_and_tuple_positions() {
    use miniextendr_api::{DataFrameRow, IsNA, Lazy};
    #[derive(DataFrameRow)]
    struct Pair(#[dataframe(rename = "first")] i32, Option<f64>);
    r_test_utils::with_r_thread(|| unsafe {
        let x = OwnedProtect::new(Lazy::new(vec![Pair(3, None)]).into_sexp_unchecked());
        assert!(x.get().vector_elt(0).is_altrep());
        assert_eq!(x.get().vector_elt(0).integer_elt(0), 3);
        assert_eq!(x.get().get_names().string_elt_str(0), Some("first"));
        assert!(x.get().vector_elt(1).is_altrep());
        assert!(x.get().vector_elt(1).real_elt(0).is_na());
    });
}

#[test]
fn the_explicit_eager_writer_applies_nan_as_na() {
    use miniextendr_api::{DataFrameRow, IntoDataFrame, IsNA};
    #[derive(DataFrameRow)]
    #[dataframe(nan_as_na)]
    struct Nan {
        value: f64,
    }
    r_test_utils::with_r_thread(|| {
        let y = vec![Nan { value: f64::NAN }].into_dataframe().unwrap();
        assert!(y.as_sexp().vector_elt(0).real_elt(0).is_na());
    });
}

#[test]
fn numeric_summaries_do_not_materialize_projected_columns() {
    r_test_utils::with_r_thread(|| unsafe {
        let rows = Rc::new(
            (0..2048)
                .map(|i| (i, f64::from(i), Some(i), Some(i32::MIN)))
                .collect::<Vec<_>>(),
        );
        let mut columns = NamedListBuilder::new();
        columns.push_field("ints", &rows, |row| &row.0);
        columns.push_field("reals", &rows, |row| &row.1);
        columns.push_field("optional", &rows, |row| &row.2);
        columns.push_field("wide", &rows, |row| &row.3);
        let df = columns.into_data_frame().unwrap();
        let env = OwnedProtect::new(RCall::new("new.env").eval_base().unwrap());
        sys::Rf_defineVar(sys::Rf_install(c"d".as_ptr()), df.as_sexp(), env.get());
        r_eval_str(
            "for (x in d) stopifnot(!anyNA(x), !is.unsorted(x),
            identical(min(x), x[[1]]), identical(max(x), x[[2048]]),
            sum(x) == if (x[[1]] == 0) 2096128 else -2147483648 * 2048)",
            env.get(),
        )
        .unwrap();
        for name in ["ints", "optional"] {
            assert!(sys::INTEGER_OR_NULL(df.column_raw(name).unwrap()).is_null());
        }
        for name in ["reals", "wide"] {
            assert!(sys::REAL_OR_NULL(df.column_raw(name).unwrap()).is_null());
        }
    });
}
