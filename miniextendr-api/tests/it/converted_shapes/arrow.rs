//! Arrow arrays and record batches: an `NA` is a null slot.

use super::check;
use miniextendr_api::arrow_impl::{
    ArrayRef, BooleanArray, DataType, Date32Array, Field, Float64Array, Int32Array, RecordBatch,
    Schema, StringArray, TimestampSecondArray, UInt8Array, posixct_to_timestamp,
};
use std::sync::Arc;

#[test]
fn typed_arrays() {
    check(|c| {
        c.both("c(1.5, NA)", Float64Array::from(vec![Some(1.5), None]));
        c.both("double()", Float64Array::from(Vec::<f64>::new()));
        c.refuses::<Float64Array>("1L", "type mismatch: expected REALSXP, got INTSXP");

        c.both("c(1L, NA)", Int32Array::from(vec![Some(1), None]));
        c.both("integer()", Int32Array::from(Vec::<i32>::new()));
        c.refuses::<Int32Array>("1", "type mismatch: expected INTSXP, got REALSXP");

        c.both(
            "c(TRUE, NA, FALSE)",
            BooleanArray::from(vec![Some(true), None, Some(false)]),
        );
        c.both("logical()", BooleanArray::from(Vec::<bool>::new()));
        c.refuses::<BooleanArray>("1L", "type mismatch: expected LGLSXP, got INTSXP");

        c.both(
            "c('a', NA, '')",
            StringArray::from(vec![Some("a"), None, Some("")]),
        );
        c.both("character()", StringArray::from(Vec::<&str>::new()));
        c.refuses::<StringArray>("1L", "type mismatch: expected STRSXP, got INTSXP");

        c.both("as.raw(c(1, 255))", UInt8Array::from(vec![1, 255]));
        c.both("raw()", UInt8Array::from(Vec::<u8>::new()));
        // Raw has no NA, so a null byte returns as 0.
        c.returns(UInt8Array::from(vec![Some(1), None]), "as.raw(c(1, 0))");
        c.refuses::<UInt8Array>("1L", "type mismatch: expected RAWSXP, got INTSXP");
    });
}

#[test]
fn dates() {
    check(|c| {
        let not_a_date = "invalid value: expected R Date object (numeric with class 'Date')";
        c.both(
            "structure(c(0, NA, -1), class = 'Date')",
            Date32Array::from(vec![Some(0), None, Some(-1)]),
        );
        c.both(
            "structure(double(), class = 'Date')",
            Date32Array::from(Vec::<i32>::new()),
        );
        // Fractional days are dropped.
        c.reads(
            "structure(1.75, class = 'Date')",
            &Date32Array::from(vec![1]),
        );
        c.refuses::<Date32Array>("0", not_a_date);
        c.refuses::<Date32Array>("'2024-01-02'", not_a_date);
    });
}

/// A timestamp array is read by `posixct_to_timestamp`, not `TryFromSexp`.
#[test]
fn timestamps() {
    check(|c| {
        let values = || TimestampSecondArray::from(vec![Some(0), None, Some(90)]);
        let utc = ".POSIXct(c(0, NA, 90), tz = 'UTC')";
        c.returns(values().with_timezone("UTC"), utc);
        let input = super::eval(utc);
        let read = posixct_to_timestamp(input.get()).map_err(|e| e.to_string());
        if read != Ok(values().with_timezone("UTC")) {
            c.failures
                .push(format!("TimestampSecondArray: read as {read:?}"));
        }
        c.returns(
            TimestampSecondArray::from(Vec::<i64>::new()).with_timezone("UTC"),
            ".POSIXct(double(), tz = 'UTC')",
        );
        let input = super::eval("0");
        let refused = posixct_to_timestamp(input.get()).map_err(|e| e.to_string());
        let message = "invalid value: expected R POSIXct object (numeric with class 'POSIXct')";
        if refused != Err(message.to_string()) {
            c.failures
                .push(format!("TimestampSecondArray: `0` gave {refused:?}"));
        }
    });
}

/// `ArrayRef` picks the array from the R vector's type.
#[test]
fn dynamic_arrays() {
    check(|c| {
        let cases: [(&str, ArrayRef); 5] = [
            (
                "c(1.5, NA)",
                Arc::new(Float64Array::from(vec![Some(1.5), None])),
            ),
            ("c(1L, NA)", Arc::new(Int32Array::from(vec![Some(1), None]))),
            (
                "c(TRUE, NA)",
                Arc::new(BooleanArray::from(vec![Some(true), None])),
            ),
            (
                "c('a', NA)",
                Arc::new(StringArray::from(vec![Some("a"), None])),
            ),
            ("as.raw(1)", Arc::new(UInt8Array::from(vec![1]))),
        ];
        for (src, array) in cases {
            c.both(src, array);
        }
        c.reads(
            "integer()",
            &(Arc::new(Int32Array::from(Vec::<i32>::new())) as ArrayRef),
        );
        c.refuses::<ArrayRef>(
            "list(1)",
            "invalid value: unsupported R type for Arrow conversion: VECSXP",
        );
        c.refuses::<ArrayRef>(
            "NULL",
            "invalid value: unsupported R type for Arrow conversion: NILSXP",
        );
    });
}

#[test]
fn record_batches() {
    check(|c| {
        // A column's field is nullable when the column holds an `NA`.
        let schema = |nullable| {
            Arc::new(Schema::new(vec![
                Field::new("a", DataType::Int32, nullable),
                Field::new("b", DataType::Utf8, nullable),
            ]))
        };
        let batch = || {
            RecordBatch::try_new(
                schema(true),
                vec![
                    Arc::new(Int32Array::from(vec![Some(1), None, Some(3)])) as ArrayRef,
                    Arc::new(StringArray::from(vec![Some("x"), Some("y"), None])) as ArrayRef,
                ],
            )
            .unwrap()
        };
        c.both(
            "data.frame(a = c(1L, NA, 3L), b = c('x', 'y', NA))",
            batch(),
        );
        // A plain named list of equal-length columns reads the same way.
        c.reads("list(a = c(1L, NA, 3L), b = c('x', 'y', NA))", &batch());
        c.both(
            "data.frame(a = integer(), b = character())",
            RecordBatch::new_empty(schema(false)),
        );
        c.refuses::<RecordBatch>(
            "list(a = 1:2, b = 1:3)",
            "invalid value: column 'b' has length 3 but column 'a' has length 2",
        );
        c.refuses::<RecordBatch>("1L", "type mismatch: expected VECSXP, got INTSXP");
    });
}
