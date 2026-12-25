//! A plain data frame over one row-major allocation: no table subclass, no
//! column transpose, and no Rust owner hidden in a data.frame attribute.
use crate::r_test_utils;
use miniextendr_api::expression::{RCall, r_eval_str};
use miniextendr_api::{NamedListBuilder, OwnedProtect, RVector, SexpExt, sys};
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
        let id = frame.column::<RVector<i32>>("id").unwrap();
        let label = frame.column::<RVector<Option<String>>>("label").unwrap();
        assert!(id.is_altrep() && label.is_altrep());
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
            r_eval_str("stopifnot(is.data.frame(d)); z <- d; z$id[1] <- 42L; z$label[3] <- 'edit';
                saved <- unserialize(serialize(z, NULL));
                stopifnot(identical(saved, data.frame(id=c(42L,2:4), label=c('row 1',NA,'edit','row 4'))),
                          identical(d$id, 1:4), identical(d$label[3], 'row 3'))", env.get()).unwrap();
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
        let x = frame.column::<RVector<Option<i32>>>("wide").unwrap();
        assert_eq!(x.try_to_vec().unwrap(), [Some(i32::MIN), None]);
    });
}
