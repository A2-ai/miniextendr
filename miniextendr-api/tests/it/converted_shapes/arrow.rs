//! Arrow arrays and record batches: an `NA` is a null slot.

use super::check;
use miniextendr_api::arrow_impl::arrow_array::{
    Array, ArrowPrimitiveType, BinaryArray, BinaryViewArray, Date64Array, Decimal32Array,
    Decimal64Array, Decimal128Array, Decimal256Array, DurationMicrosecondArray,
    DurationMillisecondArray, DurationNanosecondArray, DurationSecondArray, FixedSizeBinaryArray,
    FixedSizeListArray, Float16Array, Float32Array, Int8Array, Int16Array, Int64Array,
    LargeBinaryArray, LargeListArray, LargeStringArray, ListArray, NullArray, PrimitiveArray,
    RecordBatchIterator, StringViewArray, StructArray, Time32MillisecondArray, Time32SecondArray,
    Time64MicrosecondArray, Time64NanosecondArray, UInt16Array, UInt32Array, UInt64Array,
    ffi_stream::FFI_ArrowArrayStream, new_null_array, types,
};
use miniextendr_api::arrow_impl::arrow_buffer::{self, NullBuffer, OffsetBuffer, i256};
use miniextendr_api::arrow_impl::arrow_schema::{ArrowError, IntervalUnit, TimeUnit};
use miniextendr_api::arrow_impl::{
    ArrayRef, BooleanArray, DataType, Date32Array, DictionaryArray, Field, Float64Array,
    Int32Array, RecordBatch, RecordBatches, Schema, StringArray, StringDictionaryArray,
    TimestampMicrosecondArray, TimestampMillisecondArray, TimestampNanosecondArray,
    TimestampSecondArray, UInt8Array, difftime_to_duration, posixct_to_timestamp,
};
use miniextendr_api::condition::RConditionData;
use miniextendr_api::{IntoR, SexpExt, TryFromSexp};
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
        // A fractional day is the day R prints: `as.Date(-0.5)` is 1969-12-31.
        c.reads(
            "structure(c(1.75, -0.5, -1.25, NaN), class = 'Date')",
            &Date32Array::from(vec![Some(1), Some(-1), Some(-2), None]),
        );
        // R counts days in an integer too, also in an ALTREP one.
        c.reads(
            "structure(c(18000L, NA, -1L), class = 'Date')",
            &Date32Array::from(vec![Some(18000), None, Some(-1)]),
        );
        c.reads(
            "structure(1:3, class = 'Date')",
            &Date32Array::from(vec![1, 2, 3]),
        );
        c.reads(
            "structure(integer(), class = c('IDate', 'Date'))",
            &Date32Array::from(Vec::<i32>::new()),
        );
        c.reads(
            "structure(c(-2147483648, 2147483647.5), class = 'Date')",
            &Date32Array::from(vec![i32::MIN, i32::MAX]),
        );
        c.refuses::<Date32Array>(
            "structure(c(0, Inf, 2147483648, NA, -Inf, -2147483649), class = 'Date')",
            "invalid value: infinite date (elements 2, 5); \
             date outside the range of Arrow's Date32 (elements 3, 6)",
        );
        c.refuses::<Date32Array>(
            "structure(rep(Inf, 12), class = 'Date')",
            "invalid value: infinite date (elements 1, 2, 3, 4, 5, 6, 7, 8, 9, 10); and 2 more",
        );
        c.refuses::<Date32Array>("0", not_a_date);
        c.refuses::<Date32Array>("'2024-01-02'", not_a_date);
    });
}

/// A POSIXct is read by `posixct_to_timestamp`, not `TryFromSexp`.
#[test]
fn posixct_columns() {
    check(|c| {
        let micros = |values: Vec<Option<i64>>| Ok(TimestampMicrosecondArray::from(values));
        let cases = [
            (
                ".POSIXct(c(0, NA, 90, NaN), tz = 'UTC')",
                micros(vec![Some(0), None, Some(90_000_000), None]).map(|a| a.with_timezone("UTC")),
            ),
            // Rounded to the nearest microsecond, before the epoch too.
            (
                ".POSIXct(c(1.75, -0.25, 6e-7, 4e-7, -6e-7, 7258118400.123457))",
                micros(vec![
                    Some(1_750_000),
                    Some(-250_000),
                    Some(1),
                    Some(0),
                    Some(-1),
                    Some(7_258_118_400_123_457),
                ]),
            ),
            (
                "structure(c(5L, NA, -5L), class = c('POSIXct', 'POSIXt'), tzone = 'Asia/Tokyo')",
                micros(vec![Some(5_000_000), None, Some(-5_000_000)])
                    .map(|a| a.with_timezone("Asia/Tokyo")),
            ),
            (
                "structure(integer(), class = c('POSIXct', 'POSIXt'), tzone = '')",
                micros(vec![]),
            ),
            (
                ".POSIXct(c(-Inf, 0, 1e13, Inf, NA))",
                Err(
                    "invalid value: infinite time (elements 1, 4); time outside the range of an \
                     Arrow microsecond timestamp (element 3)"
                        .to_string(),
                ),
            ),
            (
                "0",
                Err(
                    "invalid value: expected R POSIXct object (numeric with class 'POSIXct')"
                        .to_string(),
                ),
            ),
        ];
        for (src, expected) in cases {
            let input = super::eval(src);
            let got = posixct_to_timestamp(input.get()).map_err(|e| e.to_string());
            if got != expected {
                c.failures
                    .push(format!("`{src}` read as {got:?}, not {expected:?}"));
            }
        }
    });
}

/// A difftime is read by `difftime_to_duration`, in its own units.
#[test]
fn difftime_columns() {
    check(|c| {
        let micros = |values: Vec<Option<i64>>| Ok(DurationMicrosecondArray::from(values));
        let cases = [
            (
                "as.difftime(c(5, NA, -0.5, NaN), units = 'mins')",
                micros(vec![Some(300_000_000), None, Some(-30_000_000), None]),
            ),
            (
                "as.difftime(c(0, 1.5, 6e-7, 4e-7), units = 'secs')",
                micros(vec![Some(0), Some(1_500_000), Some(1), Some(0)]),
            ),
            (
                "as.difftime(1, units = 'hours')",
                micros(vec![Some(3_600_000_000)]),
            ),
            (
                "as.difftime(c(1, 0.1), units = 'days')",
                micros(vec![Some(86_400_000_000), Some(8_640_000_000)]),
            ),
            (
                "as.difftime(1L, units = 'weeks')",
                micros(vec![Some(604_800_000_000)]),
            ),
            (
                "as.difftime(c(2L, NA), units = 'mins')",
                micros(vec![Some(120_000_000), None]),
            ),
            ("as.difftime(double(), units = 'days')", micros(vec![])),
            (
                "as.difftime(c(-Inf, 0, 1e13, Inf, NA), units = 'days')",
                Err(
                    "invalid value: infinite duration (elements 1, 4); duration outside the range \
                     of an Arrow microsecond duration (element 3)"
                        .to_string(),
                ),
            ),
            (
                "structure(1, class = 'difftime', units = 'years')",
                Err(
                    "invalid value: difftime has units \"years\", expected \"secs\", \"mins\", \
                     \"hours\", \"days\" or \"weeks\""
                        .to_string(),
                ),
            ),
            (
                "0",
                Err(
                    "invalid value: expected R difftime object (numeric with class 'difftime')"
                        .to_string(),
                ),
            ),
        ];
        for (src, expected) in cases {
            let input = super::eval(src);
            let got = difftime_to_duration(input.get()).map_err(|e| e.to_string());
            if got != expected {
                c.failures
                    .push(format!("`{src}` read as {got:?}, not {expected:?}"));
            }
        }
    });
}

/// Every timestamp array returns as a POSIXct on its own, not only as a column.
#[test]
fn timestamps() {
    check(|c| {
        let utc = ".POSIXct(c(0, NA, 90), tz = 'UTC')";
        c.returns(
            TimestampSecondArray::from(vec![Some(0), None, Some(90)]).with_timezone("UTC"),
            utc,
        );
        c.returns(
            TimestampMicrosecondArray::from(vec![Some(0), None, Some(90_000_000)])
                .with_timezone("UTC"),
            utc,
        );
        c.returns(
            TimestampMillisecondArray::from(Vec::<i64>::new()),
            ".POSIXct(double())",
        );
        // Each is the double nearest to the time, a nanosecond count past 2^53
        // included.
        let now = 1_766_650_000_123_457;
        c.returns(
            TimestampMicrosecondArray::from(vec![now]),
            ".POSIXct(1766650000.123457)",
        );
        c.returns(
            TimestampNanosecondArray::from(vec![now * 1000]),
            ".POSIXct(1766650000.123457)",
        );
    });
}

/// `Float16Array` from `f32`s: the `half` crate behind it is not a dependency.
fn float16(values: &[Option<f32>]) -> Float16Array {
    type F16 = <types::Float16Type as ArrowPrimitiveType>::Native;
    values.iter().map(|v| v.map(F16::from_f32)).collect()
}

/// An array of every Arrow type with an R equivalent, and that equivalent. An
/// array has four rows, the second a null.
fn four_rows_of_each_type() -> Vec<(ArrayRef, &'static str)> {
    // Rows of 2, 0, 1 and 2 items, the third row a null over an item.
    let items = || {
        Arc::new(Int32Array::from(vec![
            Some(1),
            None,
            Some(3),
            Some(4),
            Some(5),
        ]))
    };
    let row_lengths = [2, 0, 1, 2];
    let row_nulls = || Some(NullBuffer::from(vec![true, true, false, true]));
    let item = || Arc::new(Field::new_list_field(DataType::Int32, true));
    let lists = "list(c(1L, NA), integer(), NULL, c(4L, 5L))";
    let bytes = || {
        vec![
            Some(&b"\x01\xff"[..]),
            None,
            Some(&b"\x00\x02"[..]),
            Some(&b"\x03\x04"[..]),
        ]
    };
    let raws = "list(as.raw(c(1, 255)), NULL, as.raw(c(0, 2)), as.raw(3:4))";
    let mut varying = bytes();
    varying[2] = Some(b"");
    let varying_raws = "list(as.raw(c(1, 255)), NULL, raw(), as.raw(3:4))";

    vec![
        (Arc::new(NullArray::new(4)), "rep(NA, 4)"),
        (
            Arc::new(BooleanArray::from(vec![
                Some(true),
                None,
                Some(false),
                None,
            ])),
            "c(TRUE, NA, FALSE, NA)",
        ),
        (
            Arc::new(Int8Array::from(vec![Some(-128), None, Some(127), Some(0)])),
            "c(-128L, NA, 127L, 0L)",
        ),
        (
            Arc::new(Int16Array::from(vec![Some(-32768), None, Some(1), Some(0)])),
            "c(-32768L, NA, 1L, 0L)",
        ),
        (
            Arc::new(UInt16Array::from(vec![Some(65535), None, Some(1), Some(0)])),
            "c(65535L, NA, 1L, 0L)",
        ),
        (
            Arc::new(UInt32Array::from(vec![
                Some(u32::MAX),
                None,
                Some(1),
                Some(0),
            ])),
            "c(4294967295, NA, 1, 0)",
        ),
        (
            Arc::new(Int64Array::from(vec![
                Some(-(1 << 53)),
                None,
                Some(1),
                Some(0),
            ])),
            "c(-2^53, NA, 1, 0)",
        ),
        (
            Arc::new(UInt64Array::from(vec![
                Some(u64::MAX),
                None,
                Some(1),
                Some(0),
            ])),
            "c(2^64, NA, 1, 0)",
        ),
        (
            Arc::new(float16(&[Some(1.5), None, Some(-0.25), Some(65504.0)])),
            "c(1.5, NA, -0.25, 65504)",
        ),
        (
            Arc::new(Float32Array::from(vec![
                Some(0.5),
                None,
                Some(f32::NAN),
                Some(f32::INFINITY),
            ])),
            "c(0.5, NA, NaN, Inf)",
        ),
        (
            Arc::new(
                Decimal32Array::from(vec![Some(15), None, Some(-999_999_999), Some(0)])
                    .with_precision_and_scale(9, 2)
                    .unwrap(),
            ),
            "c(0.15, NA, -9999999.99, 0)",
        ),
        // `10^18 - 1` is past 2^53.
        (
            Arc::new(
                Decimal64Array::from(vec![
                    Some(15),
                    None,
                    Some(999_999_999_999_999_999),
                    Some(-1),
                ])
                .with_precision_and_scale(18, 1)
                .unwrap(),
            ),
            "c(1.5, NA, 1e17, -0.1)",
        ),
        // The last value has more digits than a double: it is the nearest
        // one, `123456789012345678901234567.89`.
        (
            Arc::new(
                Decimal128Array::from(vec![
                    Some(15),
                    None,
                    Some(-10),
                    Some(12_345_678_901_234_567_890_123_456_789),
                ])
                .with_precision_and_scale(38, 2)
                .unwrap(),
            ),
            "c(0.15, NA, -0.1, 0x1.987bf7c563caap+86)",
        ),
        (
            Arc::new(
                Decimal128Array::from(vec![Some(7), None, Some(-3), Some(0)])
                    .with_precision_and_scale(5, -2)
                    .unwrap(),
            ),
            "c(700, NA, -300, 0)",
        ),
        // `i128::MAX / 10` is `17014118346046923173168730371588410572.7`.
        (
            Arc::new(
                Decimal256Array::from(vec![
                    Some(i256::from_i128(1)),
                    None,
                    Some(i256::from_i128(i128::MAX)),
                    Some(i256::from_i128(-25)),
                ])
                .with_precision_and_scale(76, 1)
                .unwrap(),
            ),
            "c(0.1, NA, 0x1.999999999999ap+123, -2.5)",
        ),
        (
            Arc::new(LargeStringArray::from(vec![
                Some("a"),
                None,
                Some(""),
                Some("\u{e9}"),
            ])),
            "c('a', NA, '', '\\u00e9')",
        ),
        (
            Arc::new(StringViewArray::from(vec![
                Some("short"),
                None,
                Some("longer than the twelve bytes of an inlined view"),
                Some(""),
            ])),
            "c('short', NA, 'longer than the twelve bytes of an inlined view', '')",
        ),
        (Arc::new(BinaryArray::from(varying.clone())), varying_raws),
        (
            Arc::new(LargeBinaryArray::from(varying.clone())),
            varying_raws,
        ),
        (Arc::new(BinaryViewArray::from(varying)), varying_raws),
        (Arc::new(FixedSizeBinaryArray::from(bytes())), raws),
        (
            Arc::new(Date32Array::from(vec![Some(1), None, Some(-1), Some(0)])),
            "structure(c(1, NA, -1, 0), class = 'Date')",
        ),
        (
            Arc::new(Date64Array::from(vec![
                Some(86_400_000),
                None,
                Some(-86_400_000),
                Some(0),
            ])),
            "structure(c(1, NA, -1, 0), class = 'Date')",
        ),
        (
            Arc::new(
                TimestampSecondArray::from(vec![Some(1), None, Some(-1), Some(0)])
                    .with_timezone("UTC"),
            ),
            ".POSIXct(c(1, NA, -1, 0), tz = 'UTC')",
        ),
        (
            Arc::new(TimestampMillisecondArray::from(vec![
                Some(1_250),
                None,
                Some(-250),
                Some(0),
            ])),
            ".POSIXct(c(1.25, NA, -0.25, 0))",
        ),
        (
            Arc::new(
                TimestampMicrosecondArray::from(vec![Some(1_500_000), None, Some(-1), Some(0)])
                    .with_timezone("Europe/Copenhagen"),
            ),
            ".POSIXct(c(1.5, NA, -1e-6, 0), tz = 'Europe/Copenhagen')",
        ),
        (
            Arc::new(TimestampNanosecondArray::from(vec![
                Some(1),
                None,
                Some(-1),
                Some(0),
            ])),
            ".POSIXct(c(1e-9, NA, -1e-9, 0))",
        ),
        (
            Arc::new(Time32SecondArray::from(vec![
                Some(60),
                None,
                Some(1),
                Some(0),
            ])),
            "as.difftime(c(60, NA, 1, 0), units = 'secs')",
        ),
        (
            Arc::new(Time32MillisecondArray::from(vec![
                Some(1_500),
                None,
                Some(1),
                Some(0),
            ])),
            "as.difftime(c(1.5, NA, 1e-3, 0), units = 'secs')",
        ),
        (
            Arc::new(Time64MicrosecondArray::from(vec![
                Some(1_500_000),
                None,
                Some(1),
                Some(0),
            ])),
            "as.difftime(c(1.5, NA, 1e-6, 0), units = 'secs')",
        ),
        (
            Arc::new(Time64NanosecondArray::from(vec![
                Some(1),
                None,
                Some(5),
                Some(0),
            ])),
            "as.difftime(c(1e-9, NA, 5e-9, 0), units = 'secs')",
        ),
        (
            Arc::new(DurationSecondArray::from(vec![
                Some(-90),
                None,
                Some(1),
                Some(0),
            ])),
            "as.difftime(c(-90, NA, 1, 0), units = 'secs')",
        ),
        (
            Arc::new(DurationMillisecondArray::from(vec![
                Some(-1_500),
                None,
                Some(1),
                Some(0),
            ])),
            "as.difftime(c(-1.5, NA, 1e-3, 0), units = 'secs')",
        ),
        (
            Arc::new(DurationMicrosecondArray::from(vec![
                Some(-1_500_000),
                None,
                Some(1),
                Some(0),
            ])),
            "as.difftime(c(-1.5, NA, 1e-6, 0), units = 'secs')",
        ),
        (
            Arc::new(DurationNanosecondArray::from(vec![
                Some(-1),
                None,
                Some(1),
                Some(0),
            ])),
            "as.difftime(c(-1e-9, NA, 1e-9, 0), units = 'secs')",
        ),
        (
            Arc::new(ListArray::new(
                item(),
                OffsetBuffer::from_lengths(row_lengths),
                items(),
                row_nulls(),
            )),
            lists,
        ),
        (
            Arc::new(LargeListArray::new(
                item(),
                OffsetBuffer::from_lengths(row_lengths),
                items(),
                row_nulls(),
            )),
            lists,
        ),
        (
            Arc::new(FixedSizeListArray::new(
                item(),
                1,
                Arc::new(items().slice(0, 4)),
                row_nulls(),
            )),
            "list(1L, NA_integer_, NULL, 4L)",
        ),
    ]
}

/// Every Arrow type with an R equivalent. The slices `[1, 3)` and `[0, 0)` of an
/// array return what R's own subsets of the expected value are.
#[test]
fn arrow_types_to_r() {
    check(|c| {
        for (array, src) in four_rows_of_each_type() {
            c.returns(array.clone(), src);
            c.returns(array.slice(1, 2), &format!("({src})[2:3]"));
            c.returns(array.slice(0, 0), &format!("({src})[0]"));
        }
    });
}

/// String dictionaries of any integer key and string type are factors.
#[test]
fn dictionaries() {
    fn dictionary<K: types::ArrowDictionaryKeyType>(
        keys: PrimitiveArray<K>,
        values: impl Array + 'static,
    ) -> ArrayRef {
        Arc::new(DictionaryArray::<K>::new(keys, Arc::new(values)))
    }
    check(|c| {
        let factor = "factor(c('b', NA, 'a'), levels = c('b', 'a'))";
        let strings = || StringArray::from(vec!["b", "a"]);
        let large = || LargeStringArray::from(vec!["b", "a"]);
        let views = || StringViewArray::from(vec!["b", "a"]);
        let cases = [
            dictionary(Int8Array::from(vec![Some(0), None, Some(1)]), strings()),
            dictionary(Int16Array::from(vec![Some(0), None, Some(1)]), strings()),
            dictionary(Int32Array::from(vec![Some(0), None, Some(1)]), strings()),
            dictionary(Int64Array::from(vec![Some(0), None, Some(1)]), strings()),
            dictionary(UInt8Array::from(vec![Some(0), None, Some(1)]), strings()),
            dictionary(UInt16Array::from(vec![Some(0), None, Some(1)]), strings()),
            dictionary(UInt32Array::from(vec![Some(0), None, Some(1)]), large()),
            dictionary(UInt64Array::from(vec![Some(0), None, Some(1)]), views()),
            // The dictionary's own null is `NA`, and a repeated value has the
            // level of its first occurrence: R's levels are distinct.
            dictionary(
                Int32Array::from(vec![Some(2), Some(1), Some(3)]),
                StringArray::from(vec![Some("b"), None, Some("b"), Some("a")]),
            ),
        ];
        for array in cases {
            c.returns(array.clone(), factor);
            c.returns(array.slice(1, 2), &format!("({factor})[2:3]"));
            c.returns(array.slice(0, 0), &format!("({factor})[0]"));
        }
        c.returns(
            dictionary(
                Int32Array::from(vec![None, None]),
                StringArray::from(Vec::<&str>::new()),
            ),
            "factor(c(NA, NA), levels = character())",
        );

        // Any other value type is an error, for the typed array as well.
        let doubles = StringDictionaryArray::new(
            Int32Array::from(vec![0]),
            Arc::new(Float64Array::from(vec![2.5])),
        );
        let message = "no R conversion for Arrow type Dictionary(Int32, Float64)";
        for refused in [
            (Arc::new(doubles.clone()) as ArrayRef).try_into_sexp(),
            doubles.try_into_sexp(),
        ] {
            let refused = refused.map(|_| ()).map_err(|e| e.message());
            if refused != Err(message.to_string()) {
                c.failures
                    .push(format!("a dictionary of doubles gave {refused:?}"));
            }
        }
    });
}

/// A struct is a nested data frame, and a null struct is `NA` in every field.
#[test]
fn structs() {
    check(|c| {
        let inner = StructArray::new(
            vec![Field::new("z", DataType::Utf8, true)].into(),
            vec![Arc::new(StringArray::from(vec!["p", "q", "r"])) as ArrayRef],
            Some(NullBuffer::from(vec![true, true, false])),
        );
        let array: ArrayRef = Arc::new(StructArray::new(
            vec![
                Field::new("x", DataType::Int32, true),
                Field::new("n", DataType::Null, true),
                Field::new("s", inner.data_type().clone(), true),
            ]
            .into(),
            vec![
                Arc::new(Int32Array::from(vec![Some(1), Some(2), None])) as ArrayRef,
                Arc::new(NullArray::new(3)),
                Arc::new(inner),
            ],
            Some(NullBuffer::from(vec![true, false, true])),
        ));
        let frame = |n: usize, x: &str, z: &str| {
            format!(
                "structure(list(x = {x}, n = rep(NA, {n}), s = data.frame(z = {z})), \
                 class = 'data.frame', row.names = seq_len({n}))"
            )
        };
        let whole = frame(3, "c(1L, NA, NA)", "c('p', NA, NA)");
        c.returns(array.clone(), &whole);
        c.returns(
            array.slice(1, 2),
            &frame(2, "c(NA_integer_, NA)", "c(NA_character_, NA)"),
        );
        c.returns(array.slice(0, 0), &frame(0, "integer()", "character()"));

        // As a column, and inside a list.
        let field = Field::new("s", array.data_type().clone(), true);
        c.returns(
            RecordBatch::try_new(Arc::new(Schema::new(vec![field])), vec![array.clone()]).unwrap(),
            &format!("structure(list(s = {whole}), class = 'data.frame', row.names = 1:3)"),
        );
        let lists = ListArray::new(
            Arc::new(Field::new_list_field(array.data_type().clone(), true)),
            OffsetBuffer::from_lengths([2, 1]),
            array,
            None,
        );
        c.returns(
            Arc::new(lists) as ArrayRef,
            &format!(
                "list({}, {})",
                frame(2, "c(1L, NA)", "c('p', NA)"),
                frame(1, "NA_integer_", "NA_character_")
            ),
        );
    });
}

/// A type without an R equivalent is an error, never `NA`, also in an array
/// without values, and one error names every such column.
#[test]
fn unsupported_types() {
    check(|c| {
        let interval = DataType::Interval(IntervalUnit::DayTime);
        let columns = [
            ("ok", DataType::Int32),
            ("gap", interval.clone()),
            (
                "s",
                DataType::Struct(
                    vec![
                        Field::new("a", DataType::Int32, true),
                        Field::new("b", DataType::Interval(IntervalUnit::YearMonth), true),
                    ]
                    .into(),
                ),
            ),
            ("l", DataType::new_list(interval.clone(), true)),
        ];
        for rows in [0, 2] {
            let fields = columns
                .iter()
                .map(|(name, data_type)| Field::new(*name, data_type.clone(), true))
                .collect::<Vec<_>>();
            let arrays = columns
                .iter()
                .map(|(_, data_type)| new_null_array(data_type, rows))
                .collect();
            let refused = RecordBatch::try_new(Arc::new(Schema::new(fields)), arrays)
                .unwrap()
                .try_into_sexp()
                .map(|_| ())
                .map_err(|e| e.message());
            let message = "no R conversion for column 'gap' of Arrow type Interval(DayTime), \
                 column 's$b' of Arrow type Interval(YearMonth), \
                 column 'l' of Arrow type List(Interval(DayTime))";
            if refused != Err(message.to_string()) {
                c.failures
                    .push(format!("a batch of {rows} rows gave {refused:?}"));
            }
        }
        let refused = new_null_array(&interval, 1)
            .try_into_sexp()
            .map(|_| ())
            .map_err(|e| e.message());
        if refused != Err("no R conversion for Arrow type Interval(DayTime)".to_string()) {
            c.failures
                .push(format!("an interval array gave {refused:?}"));
        }
    });
}

/// Four `integer64` values, built from their bits as bit64 stores them: 5, NA,
/// -1 and `2^53 + 1`, which no double holds.
const INTEGER64: &str = "structure(readBin(as.raw(c(5, rep(0, 7), rep(0, 7), 128, \
     rep(255, 8), 1, 0, 0, 0, 0, 0, 32, 0)), 'double', 4L, endian = 'little'), \
     class = 'integer64')";

/// `ArrayRef` reads a class that changes what the numbers mean, as a column does.
#[test]
fn classed_arrays() {
    check(|c| {
        let int64 = || Int64Array::from(vec![Some(5), None, Some(-1), Some((1 << 53) + 1)]);
        let cases: [(&str, ArrayRef); 8] = [
            (
                "factor(c('b', NA, 'a'), levels = c('b', 'a', 'c'))",
                Arc::new(StringDictionaryArray::new(
                    Int32Array::from(vec![Some(0), None, Some(1)]),
                    Arc::new(StringArray::from(vec!["b", "a", "c"])),
                )),
            ),
            (
                "structure(c(-0.5, NA), class = 'Date')",
                Arc::new(Date32Array::from(vec![Some(-1), None])),
            ),
            (
                "structure(18000L, class = c('IDate', 'Date'))",
                Arc::new(Date32Array::from(vec![18000])),
            ),
            (
                ".POSIXct(c(1.75, NA), tz = 'UTC')",
                Arc::new(
                    TimestampMicrosecondArray::from(vec![Some(1_750_000), None])
                        .with_timezone("UTC"),
                ),
            ),
            (INTEGER64, Arc::new(int64())),
            (
                "structure(double(), class = 'integer64')",
                Arc::new(Int64Array::from(Vec::<i64>::new())),
            ),
            (
                "as.difftime(c(5, NA), units = 'mins')",
                Arc::new(DurationMicrosecondArray::from(vec![
                    Some(300_000_000),
                    None,
                ])),
            ),
            // A class without an array of its own is ignored.
            (
                "structure(c(5, NA), class = 'noquote')",
                Arc::new(Float64Array::from(vec![Some(5.0), None])),
            ),
        ];
        for (src, array) in cases {
            c.reads(src, &array);
            let nullable = array.logical_null_count() > 0;
            let field = Field::new("x", array.data_type().clone(), nullable);
            c.reads(
                &format!("list(x = {src})"),
                &RecordBatch::try_new(Arc::new(Schema::new(vec![field])), vec![array]).unwrap(),
            );
        }
        // An int64 returns as a double, 2^53 + 1 as its neighbour.
        c.returns(Arc::new(int64()) as ArrayRef, "c(5, NA, -1, 2^53)");
        c.refuses::<ArrayRef>(
            "structure(c(0, Inf), class = 'Date')",
            "invalid value: infinite date (element 2)",
        );
        // A duration returns in seconds, whatever its units were.
        c.returns(
            Arc::new(DurationMicrosecondArray::from(vec![300_000_000])) as ArrayRef,
            "as.difftime(300, units = 'secs')",
        );
        c.refuses::<RecordBatch>(
            "list(a = as.difftime(Inf, units = 'mins'), \
                  b = structure(1, class = 'difftime', units = 'years'))",
            "invalid value: column 'a': infinite duration (element 1); column 'b': difftime has \
             units \"years\", expected \"secs\", \"mins\", \"hours\", \"days\" or \"weeks\"",
        );

        // Any other vector still returns as the object it came from.
        for src in [
            "c(1.5, NA)",
            "c(1L, NA)",
            "as.raw(1:2)",
            "structure(5, class = 'noquote')",
        ] {
            let input = super::eval(src);
            let array = <ArrayRef as TryFromSexp>::try_from_sexp(input.get()).unwrap();
            if array.into_sexp() != input.get() {
                c.failures.push(format!("`{src}` was copied"));
            }
        }
    });
}

/// `ArrayRef` picks the array from an unclassed R vector's type.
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

        // Dates and times by class, whichever number type R counts them in.
        let zone = || Some("UTC".into());
        c.reads(
            "data.frame(d = structure(c(18000L, NA), class = 'Date'), \
             t = .POSIXct(c(0.5, NA), 'UTC'), i = .POSIXct(1:2, 'UTC'))",
            &RecordBatch::try_new(
                Arc::new(Schema::new(vec![
                    Field::new("d", DataType::Date32, true),
                    Field::new(
                        "t",
                        DataType::Timestamp(TimeUnit::Microsecond, zone()),
                        true,
                    ),
                    Field::new(
                        "i",
                        DataType::Timestamp(TimeUnit::Microsecond, zone()),
                        false,
                    ),
                ])),
                vec![
                    Arc::new(Date32Array::from(vec![Some(18000), None])) as ArrayRef,
                    Arc::new(
                        TimestampMicrosecondArray::from(vec![Some(500_000), None])
                            .with_timezone("UTC"),
                    ),
                    Arc::new(
                        TimestampMicrosecondArray::from(vec![1_000_000, 2_000_000])
                            .with_timezone("UTC"),
                    ),
                ],
            )
            .unwrap(),
        );
        // Every refused column is in the error.
        c.refuses::<RecordBatch>(
            "list(d = structure(c(0, Inf), class = 'Date'), i = 1:2, \
             t = .POSIXct(c(1e300, 0)), l = list(1, 2))",
            "invalid value: column 'd': infinite date (element 2); \
             column 't': time outside the range of an Arrow microsecond timestamp (element 1); \
             column 'l': unsupported R type for Arrow conversion: VECSXP",
        );
    });
}

// region: RecordBatches

/// A batch of one nullable column `x`.
fn one_column(array: ArrayRef) -> RecordBatch {
    RecordBatch::try_from_iter_with_nullable([("x", array, true)]).unwrap()
}

/// `src` as the column `x` of a data frame of `rows` rows.
fn one_column_frame(src: &str, rows: usize) -> String {
    format!("structure(list(x = {src}), class = 'data.frame', row.names = seq_len({rows}))")
}

/// Several batches of every convertible type, slices with an offset and an
/// empty one among them, fill one column. Without a row, or without a batch,
/// the column still has its type.
#[test]
fn batches_of_each_type() {
    check(|c| {
        for (array, src) in four_rows_of_each_type() {
            let batch = one_column(array);
            for (slices, rows) in [
                (vec![(0, 1), (1, 0), (1, 3)], "1:4"),
                (vec![(2, 2), (0, 3)], "c(3:4, 1:3)"),
                (vec![(0, 4)], "1:4"),
                (vec![(0, 0), (4, 0)], "0"),
                (vec![], "0"),
            ] {
                let nrow = slices.iter().map(|(_, len)| len).sum();
                let batches = RecordBatches::try_new(
                    batch.schema(),
                    slices.iter().map(|&(offset, len)| batch.slice(offset, len)),
                )
                .unwrap();
                c.returns(
                    batches,
                    &one_column_frame(&format!("({src})[{rows}]"), nrow),
                );
            }
        }
    });
}

/// Batches with their own dictionaries give one factor. Its levels are the
/// strings of all of them in order, those without a row included.
#[test]
fn batches_with_different_dictionaries() {
    check(|c| {
        let batch = |keys: Vec<Option<i32>>, values: Vec<Option<&str>>| {
            one_column(Arc::new(StringDictionaryArray::new(
                Int32Array::from(keys),
                Arc::new(StringArray::from(values)),
            )))
        };
        let first = batch(vec![Some(1), None, Some(0)], vec![Some("b"), Some("a")]);
        let batches = [
            first.clone(),
            // Slices of one array share its dictionary.
            first.slice(2, 1),
            batch(
                vec![Some(0), Some(1), Some(2), Some(3)],
                vec![Some("c"), Some("b"), None, Some("c")],
            ),
            batch(vec![], vec![Some("unused")]),
            first.slice(0, 1),
        ];
        c.returns(
            RecordBatches::try_new(first.schema(), batches).unwrap(),
            &one_column_frame(
                "factor(c('a', NA, 'b', 'b', 'c', 'b', NA, 'c', 'a'), \
                 levels = c('b', 'a', 'c', 'unused'))",
                9,
            ),
        );
        c.returns(
            RecordBatches::try_new(first.schema(), []).unwrap(),
            &one_column_frame("factor(character())", 0),
        );
    });
}

/// A struct column is one nested data frame over all batches, with the nulls
/// of each batch in every field.
#[test]
fn batches_of_structs() {
    check(|c| {
        let batch = |x: Vec<i32>, z: Vec<&str>, valid: Option<Vec<bool>>| {
            let z: StringDictionaryArray = z.into_iter().collect();
            one_column(Arc::new(StructArray::new(
                vec![
                    Field::new("x", DataType::Int32, true),
                    Field::new("z", z.data_type().clone(), true),
                ]
                .into(),
                vec![Arc::new(Int32Array::from(x)) as ArrayRef, Arc::new(z)],
                valid.map(NullBuffer::from),
            )))
        };
        let first = batch(vec![1, 2], vec!["p", "q"], None);
        let batches = [
            first.clone(),
            batch(vec![], vec![], None),
            batch(vec![3, 4], vec!["r", "p"], Some(vec![false, true])),
        ];
        c.returns(
            RecordBatches::try_new(first.schema(), batches).unwrap(),
            &one_column_frame(
                "structure(list(x = c(1L, 2L, NA, 4L), \
                 z = factor(c('p', 'q', NA, 'p'), levels = c('p', 'q', 'r'))), \
                 class = 'data.frame', row.names = 1:4)",
                4,
            ),
        );
    });
}

/// One batch returns R's own vectors as a `RecordBatch` does. Several are
/// copied, also when they are slices of one R vector.
#[test]
fn batches_over_r_vectors() {
    check(|c| {
        let src = "data.frame(a = c(1.5, NA, 3), b = c(1L, NA, 3L), c = as.raw(1:3))";
        let input = super::eval(src);
        let batch = RecordBatch::try_from_sexp(input.get()).unwrap();
        let halves = [batch.slice(0, 1), batch.slice(1, 2)];
        c.returns(RecordBatches::try_new(batch.schema(), halves).unwrap(), src);
        let whole = RecordBatches::try_new(batch.schema(), [batch])
            .unwrap()
            .into_sexp();
        let whole = unsafe { miniextendr_api::gc_protect::OwnedProtect::new(whole) };
        for i in 0..3 {
            if whole.get().vector_elt(i) != input.get().vector_elt(i) {
                c.failures
                    .push(format!("column {i} is a copy of the R vector"));
            }
        }
    });
}

/// A C stream gives back the batches it was made from, for every type.
#[test]
fn batches_through_a_c_stream() {
    check(|c| {
        for (array, src) in four_rows_of_each_type() {
            let batch = one_column(array);
            for batches in [vec![batch.clone(), batch.slice(1, 2)], vec![]] {
                let batches = RecordBatches::try_new(batch.schema(), batches).unwrap();
                let stream = FFI_ArrowArrayStream::from(batches.clone());
                let read = RecordBatches::try_from(stream);
                if read.as_ref().ok() != Some(&batches) {
                    c.failures.push(format!("{src} came back as {read:?}"));
                }
            }
        }

        // A stream over R vectors, read and released on another thread.
        let src = "data.frame(a = c(1.5, NA, 3), b = c('x', NA, 'z'), c = factor(c('p', 'q', NA)))";
        let input = super::eval(src);
        let batch = RecordBatch::try_from_sexp(input.get()).unwrap();
        let stream = FFI_ArrowArrayStream::from(RecordBatches::from(batch));
        let rows = std::thread::spawn(move || {
            let read = RecordBatches::try_from(stream).unwrap();
            read.batches()
                .iter()
                .map(RecordBatch::num_rows)
                .sum::<usize>()
        });
        if rows.join().unwrap() != 3 {
            c.failures.push("the other thread read other rows".into());
        }

        // Back in R, it is the data frame it was.
        let batch = RecordBatch::try_from_sexp(input.get()).unwrap();
        let stream = FFI_ArrowArrayStream::from(RecordBatches::from(batch));
        c.returns(RecordBatches::try_from(stream).unwrap(), src);
    });
}

/// The error of the stream's source, and that of a stream without one.
#[test]
fn c_stream_errors() {
    let batch = one_column(Arc::new(Int32Array::from(vec![1, 2])));
    let schema = batch.schema();
    let batches = [
        Ok(batch),
        Err(ArrowError::ComputeError("row 3 is bad".into())),
    ];
    let stream = FFI_ArrowArrayStream::new(Box::new(RecordBatchIterator::new(batches, schema)));
    let message = RecordBatches::try_from(stream).unwrap_err().to_string();
    assert!(message.contains("row 3 is bad"), "{message}");

    assert!(RecordBatches::try_from(FFI_ArrowArrayStream::empty()).is_err());
}

/// The errors are those of a single batch, with or without rows.
#[test]
fn batches_of_unsupported_types() {
    check(|c| {
        let interval = DataType::Interval(IntervalUnit::DayTime);
        let columns = |rows| {
            RecordBatch::try_from_iter_with_nullable([
                ("ok", new_null_array(&DataType::Int32, rows), true),
                ("gap", new_null_array(&interval, rows), true),
                (
                    "l",
                    new_null_array(&DataType::new_list(interval.clone(), true), rows),
                    true,
                ),
            ])
            .unwrap()
        };
        let schema = columns(0).schema();
        for batches in [vec![], vec![columns(0)], vec![columns(1), columns(2)]] {
            let refused = RecordBatches::try_new(schema.clone(), batches)
                .unwrap()
                .try_into_sexp()
                .map(|_| ())
                .map_err(|e| e.message());
            let message = "no R conversion for column 'gap' of Arrow type Interval(DayTime), \
                 column 'l' of Arrow type List(Interval(DayTime))";
            if refused != Err(message.to_string()) {
                c.failures.push(format!("the batches gave {refused:?}"));
            }
        }
    });
}

/// A batch must have the columns of the schema. The error names the batch, from
/// 1, and every column that differs.
#[test]
fn batches_follow_their_schema() {
    let array = |data_type: &DataType| new_null_array(data_type, 2);
    let batch = |columns: &[(&str, DataType)]| {
        RecordBatch::try_from_iter_with_nullable(
            columns.iter().map(|(name, t)| (*name, array(t), true)),
        )
        .unwrap()
    };
    let good = batch(&[
        ("a", DataType::Int32),
        ("b", DataType::Utf8),
        ("c", DataType::Date32),
    ]);
    for (bad, message) in [
        (
            batch(&[
                ("a", DataType::Int64),
                ("b", DataType::Utf8),
                ("c", DataType::Date64),
            ]),
            "column 'a' has type Int64, not Int32; column 'c' has type Date64, not Date32",
        ),
        (
            batch(&[
                ("b", DataType::Utf8),
                ("a", DataType::Int32),
                ("c", DataType::Date32),
            ]),
            "column 1 is 'b', not 'a'; column 2 is 'a', not 'b'",
        ),
        (
            batch(&[("a", DataType::Int32), ("b", DataType::Utf8)]),
            "column 'c' is missing",
        ),
        (
            batch(&[
                ("a", DataType::Int32),
                ("b", DataType::Utf8),
                ("c", DataType::Date32),
                ("d", DataType::Date32),
            ]),
            "column 'd' is not in the schema",
        ),
    ] {
        let error = RecordBatches::try_new(good.schema(), [good.clone(), bad]).unwrap_err();
        assert_eq!(
            error.to_string(),
            format!("Schema error: batch 2 does not match the schema: {message}")
        );
    }
}

/// The nullability and metadata of a column are not compared: a null is `NA`
/// whatever the schema says. Those of a field inside a struct are part of the
/// struct's type.
#[test]
fn batches_with_nulls_the_schema_does_not_declare() {
    check(|c| {
        // `try_from_iter` declares a column nullable only if it holds a null.
        let batch = |x: Vec<Option<i32>>, z: Vec<Option<&str>>| {
            RecordBatch::try_from_iter([
                ("x", Arc::new(Int32Array::from(x)) as ArrayRef),
                ("z", Arc::new(StringArray::from(z)) as ArrayRef),
            ])
            .unwrap()
        };
        let first = batch(vec![Some(1), Some(2)], vec![Some("a"), Some("b")]);
        let fields: Vec<Field> = first
            .schema()
            .fields()
            .iter()
            .map(|field| {
                let metadata = [("unit".to_string(), "mg".to_string())];
                field.as_ref().clone().with_metadata(metadata.into())
            })
            .collect();
        let schema = Arc::new(Schema::new(fields));
        if schema.fields().iter().any(|field| field.is_nullable()) {
            c.failures.push("the schema declares nulls".into());
        }
        let second = batch(vec![None, Some(4)], vec![Some("c"), None]);
        let batches = RecordBatches::try_new(schema.clone(), [first, second]).unwrap();
        if batches.schema() != &schema || batches.batches().len() != 2 {
            c.failures
                .push("the schema or a batch is another one".into());
        }
        c.returns(
            batches,
            "data.frame(x = c(1L, 2L, NA, 4L), z = c('a', 'b', 'c', NA))",
        );

        let structs = |a: Vec<Option<i32>>| {
            let a: ArrayRef = Arc::new(Int32Array::from(a));
            one_column(Arc::new(StructArray::try_from(vec![("a", a)]).unwrap()))
        };
        let (first, second) = (structs(vec![Some(1)]), structs(vec![None]));
        let refused = RecordBatches::try_new(first.schema(), [first.clone(), second.clone()])
            .map(|_| ())
            .map_err(|e| e.to_string());
        let message = format!(
            "Schema error: batch 2 does not match the schema: column 'x' has type {}, not {}",
            second.column(0).data_type(),
            first.column(0).data_type()
        );
        if refused != Err(message) {
            c.failures.push(format!("the structs gave {refused:?}"));
        }
    });
}

/// The error of a reader that fails after two batches comes back unchanged, and
/// the batches read before it are dropped. Those of a whole read are dropped by
/// the conversion.
#[test]
fn batches_from_a_reader() {
    check(|c| {
        // Arrow memory this test can see being freed.
        let values = Arc::new(vec![1, 2]);
        let batch = || {
            let data = std::ptr::NonNull::from(&values[..]).cast();
            // SAFETY: the buffer holds its owner, which outlives it.
            let buffer = unsafe {
                arrow_buffer::Buffer::from_custom_allocation(data, 8, Arc::clone(&values) as _)
            };
            one_column(Arc::new(Int32Array::new(buffer.into(), None)))
        };
        let read = |after: Option<ArrowError>| {
            let batches: Vec<_> = [Ok(batch()), Ok(batch())]
                .into_iter()
                .chain(after.map(Err))
                .chain([Ok(batch())])
                .collect();
            RecordBatches::try_from_reader(RecordBatchIterator::new(batches, batch().schema()))
        };

        let error = read(Some(ArrowError::ParseError("line 5".into()))).unwrap_err();
        if !matches!(&error, ArrowError::ParseError(e) if e == "line 5") {
            c.failures
                .push(format!("the reader's error became {error:?}"));
        }
        if Arc::strong_count(&values) != 1 {
            c.failures.push("a failed read kept its batches".into());
        }

        c.returns(
            read(None).unwrap(),
            &one_column_frame("c(1L, 2L, 1L, 2L, 1L, 2L)", 6),
        );
        if Arc::strong_count(&values) != 1 {
            c.failures.push("the conversion kept the batches".into());
        }
    });
}

// endregion
