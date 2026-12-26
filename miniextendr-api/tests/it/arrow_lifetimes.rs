//! The R to Arrow conversions keep the levels, names, columns and time zone
//! they are reading, whatever an ALTREP callback does to the object they came
//! from. The arrays own what they hold.
#![cfg(feature = "arrow")]

use crate::r_test_utils;
use crate::scripted_altrep::{
    Elements, Integers, Trap, make_factor, trapped_string, with_and_without_gctorture,
};

use miniextendr_api::optionals::arrow_impl::{
    Array, DictionaryArray, RecordBatch, StringArray, posixct_to_timestamp,
};
use miniextendr_api::protect_headroom::{protect_stack_depth, with_protect_headroom};
use miniextendr_api::{IntoR, OwnedProtect, Preserved, SEXP, SexpExt, TryFromSexp, sys};

type Dictionary = DictionaryArray<arrow_array::types::Int32Type>;

fn rooted(x: impl IntoR) -> OwnedProtect {
    unsafe { OwnedProtect::new(x.into_sexp()) }
}

/// The dictionary of `array` and its keys.
fn parts(array: &Dictionary) -> (Vec<Option<&str>>, Vec<Option<i32>>) {
    let values = array
        .values()
        .as_any()
        .downcast_ref::<StringArray>()
        .unwrap();
    (values.iter().collect(), array.keys().iter().collect())
}

#[test]
fn dictionary_levels_survive_the_callback_that_detaches_them() {
    with_and_without_gctorture(|| {
        let trap = Trap::default();
        let (levels, seen) = trapped_string("Fast", &trap);
        let codes = rooted(vec![1, i32::MIN]);
        make_factor(codes.get(), levels.get());
        let factor = Preserved::new(codes.get());
        drop((codes, levels));
        let x = factor.as_sexp();
        trap.set(move || x.set_levels(SEXP::nil()));
        let array = Dictionary::try_from_sexp(x).unwrap();
        assert!(x.get_levels().is_nil(), "the trap ran");
        drop(factor);
        unsafe { sys::R_gc() };
        assert_eq!(seen.strong_count(), 0, "the array kept the levels");
        assert_eq!(parts(&array), (vec![Some("Fast")], vec![Some(0), None]));
    });
}

#[test]
fn a_dictionary_has_the_levels_from_before_the_codes_were_read() {
    with_and_without_gctorture(|| {
        let trap = Trap::default();
        let codes = rooted(Integers {
            len: {
                let trap = trap.clone();
                Box::new(move || {
                    trap.spring();
                    2
                })
            },
            elt: Box::new(|i| [3, 1][i]),
        });
        let levels = rooted(vec!["Fast", "unused", "Slow"]);
        make_factor(codes.get(), levels.get());
        let x = codes.get();
        trap.set(move || x.set_levels(rooted(vec!["Safe", "b", "c"]).get()));
        let array = Dictionary::try_from_sexp(x).unwrap();
        assert_eq!(
            parts(&array),
            (
                vec![Some("Fast"), Some("unused"), Some("Slow")],
                vec![Some(2), Some(0)]
            )
        );
        let later = Dictionary::try_from_sexp(x).unwrap();
        assert_eq!(parts(&later).0, [Some("Safe"), Some("b"), Some("c")]);
    });
}

/// A data frame around `columns`, which may compute its columns.
fn make_frame(columns: SEXP, names: SEXP) {
    columns.set_names(names);
    columns.set_attr(
        SEXP::symbol("row.names"),
        rooted(vec![i32::MIN, -1_i32]).get(),
    );
    columns.set_class(rooted("data.frame").get());
}

#[test]
fn a_record_batch_keeps_the_column_and_the_names_it_is_reading() {
    fn first(batch: &RecordBatch) -> (String, Option<&str>) {
        let column = batch.column(0).as_any().downcast_ref::<StringArray>();
        (
            batch.schema().field(0).name().clone(),
            column.unwrap().iter().next().flatten(),
        )
    }

    with_and_without_gctorture(|| {
        // A column that takes itself off an ordinary data frame.
        let trap = Trap::default();
        let (column, seen) = trapped_string("Fast", &trap);
        let frame = Preserved::new(unsafe { SEXP::alloc_list(1) });
        let x = frame.as_sexp();
        x.set_vector_elt(0, column.get());
        drop(column);
        make_frame(x, rooted("a").get());
        trap.set(move || x.set_vector_elt(0, SEXP::nil()));
        let batch = RecordBatch::try_from_sexp(x).unwrap();
        assert_eq!(first(&batch), ("a".to_string(), Some("Fast")));
        unsafe { sys::R_gc() };
        assert_eq!(seen.strong_count(), 0, "the column was kept");

        // A column the data frame computes and never holds.
        let computed = rooted(Elements {
            len: 1,
            elt: Box::new(|_| {
                let trap = Trap::default();
                let (column, _) = trapped_string("Fast", &trap);
                trap.set(|| {});
                column.get()
            }),
        });
        make_frame(computed.get(), rooted("a").get());
        let batch = RecordBatch::try_from_sexp(computed.get()).unwrap();
        assert_eq!(first(&batch), ("a".to_string(), Some("Fast")));

        // Names that detach themselves.
        let trap = Trap::default();
        let (names, seen) = trapped_string("a", &trap);
        let frame = Preserved::new(vec![vec!["Fast"]]);
        let x = frame.as_sexp();
        make_frame(x, names.get());
        drop(names);
        trap.set(move || x.set_attr(SEXP::names_symbol(), SEXP::nil()));
        let batch = RecordBatch::try_from_sexp(x).unwrap();
        assert_eq!(first(&batch), ("a".to_string(), Some("Fast")));
        unsafe { sys::R_gc() };
        assert_eq!(seen.strong_count(), 0, "the names were kept");
    });
}

#[test]
fn a_time_zone_survives_the_callback_that_detaches_it() {
    with_and_without_gctorture(|| {
        let trap = Trap::default();
        let (zone, seen) = trapped_string("Europe/Copenhagen", &trap);
        let time = Preserved::new(1.5_f64);
        let x = time.as_sexp();
        x.set_attr(SEXP::symbol("tzone"), zone.get());
        drop(zone);
        x.set_class(rooted(vec!["POSIXct", "POSIXt"]).get());
        trap.set(move || x.set_attr(SEXP::symbol("tzone"), SEXP::nil()));
        let times = posixct_to_timestamp(x).unwrap();
        assert_eq!(times.timezone(), Some("Europe/Copenhagen"));
        assert_eq!(times.value(0), 1_500_000);
        unsafe { sys::R_gc() };
        assert_eq!(seen.strong_count(), 0, "the time zone was kept");
    });
}

#[test]
fn lazy_columns_take_bounded_protect_stack() {
    r_test_utils::with_r_thread(|| {
        let frame = rooted(Elements {
            len: 5_000,
            elt: Box::new(|i| {
                let codes = rooted(1_i32);
                make_factor(codes.get(), rooted(if i == 0 { "a" } else { "b" }).get());
                codes.get()
            }),
        });
        let names: Vec<_> = (0..5_000).map(|i| format!("x{i}")).collect();
        make_frame(frame.get(), rooted(names).get());
        let depth = protect_stack_depth();
        let batch = with_protect_headroom(1_000, || RecordBatch::try_from_sexp(frame.get()));
        let batch = batch.unwrap();
        assert_eq!(protect_stack_depth(), depth);
        let last = batch.column(4_999).as_any().downcast_ref::<Dictionary>();
        assert_eq!(parts(last.unwrap()), (vec![Some("b")], vec![Some(0)]));
    });
}
