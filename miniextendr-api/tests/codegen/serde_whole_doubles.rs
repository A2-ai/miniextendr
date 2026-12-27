//! `from_r` reads a whole R double wherever the Rust type asks for an integer:
//! one rule for scalars, for the elements of a vector, and for every width.
#![cfg(feature = "serde")]

use crate::r_test_utils;

use std::fmt::Debug;

use miniextendr_api::OwnedProtect;
use miniextendr_api::expression::r_eval_str_global;
use miniextendr_api::serde::{RSerdeError, from_r};
use serde::Deserialize;
use serde::de::DeserializeOwned;

fn eval(src: &str) -> OwnedProtect {
    unsafe {
        OwnedProtect::new(r_eval_str_global(src).unwrap_or_else(|e| panic!("`{src}` failed: {e}")))
    }
}

fn read<T: DeserializeOwned>(src: &str) -> Result<T, String> {
    from_r(eval(src).get()).map_err(|e| e.to_string())
}

/// `T` reads 3 (`low`) and 100 (`high`) as a scalar and as elements of a
/// vector, tuple, array and list, from doubles and from integers.
fn reads_everywhere<T: DeserializeOwned + PartialEq + Debug + Copy>(low: T, high: T) {
    let name = std::any::type_name::<T>();
    for suffix in ["", "L"] {
        assert_eq!(read::<T>(&format!("3{suffix}")), Ok(low), "{name}{suffix}");
        assert_eq!(read(&format!("3{suffix}")), Ok(Some(low)), "{name}{suffix}");
        let vector = format!("c(3{suffix}, 100{suffix})");
        assert_eq!(read(&vector), Ok(vec![low, high]), "{name}{suffix}");
        assert_eq!(read(&vector), Ok((low, high)), "{name}{suffix}");
        assert_eq!(read(&vector), Ok([low, high]), "{name}{suffix}");
        assert_eq!(
            read(&format!("c(3{suffix}, NA)")),
            Ok(vec![Some(low), None]),
            "{name}{suffix}"
        );
        assert_eq!(
            read(&format!("list(3{suffix}, 100{suffix})")),
            Ok(vec![low, high]),
            "{name}{suffix}"
        );
        assert_eq!(
            read::<Vec<T>>(&format!("c(3{suffix}, NA)")),
            Err("unexpected NA value".into()),
            "{name}{suffix}"
        );
    }
    assert_eq!(read::<T>("NA_real_"), Err("unexpected NA value".into()));
}

#[test]
fn whole_doubles_read_as_every_integer_type() {
    r_test_utils::with_r_thread(|| {
        reads_everywhere::<i8>(3, 100);
        reads_everywhere::<i16>(3, 100);
        reads_everywhere::<i32>(3, 100);
        reads_everywhere::<i64>(3, 100);
        reads_everywhere::<isize>(3, 100);
        reads_everywhere::<u8>(3, 100);
        reads_everywhere::<u16>(3, 100);
        reads_everywhere::<u32>(3, 100);
        reads_everywhere::<u64>(3, 100);
        reads_everywhere::<usize>(3, 100);
    });
}

#[derive(Deserialize, Debug, PartialEq)]
struct Pair(u8, i64);

#[derive(Deserialize, Debug, PartialEq)]
struct Run {
    seed: u64,
    tries: u8,
    offset: i16,
    sizes: Vec<u32>,
    range: (u16, u16),
    pair: Pair,
    grid: Vec<Vec<u64>>,
    skip: Option<Vec<Option<i8>>>,
}

#[test]
fn whole_doubles_fill_the_integer_fields_of_a_struct() {
    r_test_utils::with_r_thread(|| {
        let run = read::<Run>(
            "list(seed = 42, tries = 3, offset = -7, sizes = c(10, 20), range = c(1, 5), \
             pair = c(2, -9), grid = list(c(1, 2), 3), skip = c(-1, NA))",
        );
        assert_eq!(
            run,
            Ok(Run {
                seed: 42,
                tries: 3,
                offset: -7,
                sizes: vec![10, 20],
                range: (1, 5),
                pair: Pair(2, -9),
                grid: vec![vec![1, 2], vec![3]],
                skip: Some(vec![Some(-1), None]),
            })
        );
    });
}

/// An element reaches the type through a newtype, as a scalar does.
#[test]
fn a_newtype_reads_a_scalar_and_an_element() {
    #[derive(Deserialize, Debug, PartialEq)]
    struct Id(u64);
    #[derive(Deserialize, Debug, PartialEq)]
    struct Meters(f64);

    r_test_utils::with_r_thread(|| {
        assert_eq!(read("5"), Ok(Id(5)));
        assert_eq!(read("c(5, 6)"), Ok(vec![Id(5), Id(6)]));
        assert_eq!(read("c(NA, 6)"), Ok(vec![None, Some(Id(6))]));
        assert_eq!(read("c(0.5, 6)"), Ok(vec![Meters(0.5), Meters(6.0)]));
        refuses::<Vec<Id>>("c(5, -6)", "-6 is out of range for u64 (element 2)");
    });
}

/// A vector's element is not an object for an `RObject` to hold.
#[test]
fn an_element_is_no_robject() {
    r_test_utils::with_r_thread(|| {
        let error = from_r::<Vec<miniextendr_api::serde::RObject>>(eval("c(5, 6)").get())
            .unwrap_err()
            .to_string();
        assert!(error.contains("expected an R object"), "{error}");
    });
}

#[test]
fn the_limits_of_each_type_are_exact() {
    r_test_utils::with_r_thread(|| {
        assert_eq!(read("c(-128, 127)"), Ok(vec![i8::MIN, i8::MAX]));
        assert_eq!(read("c(-32768, 32767)"), Ok(vec![i16::MIN, i16::MAX]));
        // serde's `i32` holds the value R's integer type reserves for `NA`.
        assert_eq!(read("c(-2^31, 2^31 - 1)"), Ok(vec![i32::MIN, i32::MAX]));
        assert_eq!(read("-2^31"), Ok(i32::MIN));
        assert_eq!(read("c(-2^63, 2^62)"), Ok(vec![i64::MIN, 1 << 62]));
        assert_eq!(read("c(0, 255)"), Ok(vec![0, u8::MAX]));
        assert_eq!(read("c(0, 65535)"), Ok(vec![0, u16::MAX]));
        assert_eq!(read("c(0, 2^32 - 1)"), Ok(vec![0, u32::MAX]));
        assert_eq!(read("c(-0, 2^63)"), Ok(vec![0, 1_u64 << 63]));
    });
}

/// `src` is refused as a `T` with `message`.
fn refuses<T: DeserializeOwned + Debug>(src: &str, message: &str) {
    match from_r::<T>(eval(src).get()) {
        Err(e @ RSerdeError::NotInteger { .. }) => assert_eq!(e.to_string(), message, "{src}"),
        other => panic!("{src}: {other:?}"),
    }
}

#[test]
fn a_refused_number_is_named_with_its_position() {
    r_test_utils::with_r_thread(|| {
        refuses::<u8>("300", "300 is out of range for u8");
        refuses::<u8>("300L", "300 is out of range for u8");
        refuses::<u64>("-1", "-1 is out of range for u64");
        refuses::<i32>("2^31", "2147483648 is out of range for i32");
        refuses::<i64>("2^63", "9.223372036854776e18 is out of range for i64");
        // R's decimal parser can round 1e300 differently across platforms.
        // Supply the exact binary64 value whose shortest spelling is 1e300.
        refuses::<u64>("0x1.7e43c8800759cp+996", "1e300 is out of range for u64");
        refuses::<i16>("2.5", "2.5 is not a whole number");
        refuses::<i64>("NaN", "NaN is not a whole number");
        refuses::<u32>("Inf", "Inf is not a whole number");
        refuses::<u32>("-Inf", "-Inf is not a whole number");

        refuses::<Vec<u8>>("c(1, 300, 2.5)", "300 is out of range for u8 (element 2)");
        refuses::<Vec<u64>>("c(1L, -1L)", "-1 is out of range for u64 (element 2)");
        refuses::<Vec<i64>>("c(1, 2, 2.5)", "2.5 is not a whole number (element 3)");
        refuses::<Vec<i32>>("c(NaN, 1)", "NaN is not a whole number (element 1)");
        refuses::<(u8, u8)>("c(1, -1)", "-1 is out of range for u8 (element 2)");
        refuses::<Vec<Option<u8>>>("c(NA, 1e3)", "1000 is out of range for u8 (element 2)");
        refuses::<Vec<u8>>("256", "256 is out of range for u8");
    });
}

/// A raw element is its byte, for `u8` also as a scalar. Any other vector is
/// refused by its type.
#[test]
fn raw_reads_as_bytes_and_other_storage_is_refused() {
    r_test_utils::with_r_thread(|| {
        assert_eq!(read("as.raw(200)"), Ok(200_u8));
        assert_eq!(read("as.raw(c(1, 200))"), Ok(vec![1_u8, 200]));
        assert_eq!(read("as.raw(c(1, 200))"), Ok(vec![1_i64, 200]));
        refuses::<Vec<i8>>(
            "as.raw(c(1, 200))",
            "200 is out of range for i8 (element 2)",
        );

        let mismatch = |got: &str| {
            Some(format!(
                "type mismatch: expected integer or numeric, got {got}"
            ))
        };
        assert_eq!(read::<u64>("'5'").err(), mismatch("character"));
        assert_eq!(read::<u16>("TRUE").err(), mismatch("logical"));
        assert_eq!(read::<u32>("as.raw(1)").err(), mismatch("raw"));
        assert_eq!(read::<Vec<u64>>("c('5', '6')").err(), mismatch("character"));
        assert_eq!(
            read::<Vec<i32>>("c(TRUE, FALSE)").err(),
            mismatch("logical")
        );
        assert_eq!(
            read::<Vec<i32>>("c(NA, TRUE)"),
            Err("unexpected NA value".into())
        );
        assert_eq!(
            read::<u8>("c(1, 2)"),
            Err("type mismatch: expected scalar, got numeric".into())
        );
        // A float target still takes an integer.
        assert_eq!(read("c(1L, 2L)"), Ok(vec![1.0, 2.0]));
    });
}

#[derive(Deserialize, Debug, PartialEq)]
struct Limits {
    max: u64,
}

#[derive(Deserialize, Debug, PartialEq)]
struct Flattened {
    id: u64,
    #[serde(flatten)]
    limits: Limits,
}

#[derive(Deserialize, Debug, PartialEq)]
#[serde(tag = "kind")]
enum Tagged {
    Limit { max: u64 },
}

/// The limit the docs describe: serde stores these values before it knows the
/// field's type, and a double is a float then.
#[test]
fn a_buffered_value_keeps_its_r_type() {
    r_test_utils::with_r_thread(|| {
        let limits = || Limits { max: 9 };
        assert_eq!(
            read("list(id = 1, max = 9L)"),
            Ok(Flattened {
                id: 1,
                limits: limits()
            })
        );
        assert_eq!(
            read("list(kind = 'Limit', max = 9L)"),
            Ok(Tagged::Limit { max: 9 })
        );
        for error in [
            read::<Flattened>("list(id = 1, max = 9)").unwrap_err(),
            read::<Tagged>("list(kind = 'Limit', max = 9)").unwrap_err(),
        ] {
            assert!(error.contains("floating point `9.0`"), "{error}");
        }
    });
}

#[cfg(feature = "serde_json")]
#[test]
fn a_json_value_holds_floats() {
    r_test_utils::with_r_thread(|| {
        assert_eq!(
            read("list(n = 5, v = c(1, 2), i = 5L)"),
            Ok(serde_json::json!({"n": 5.0, "v": [1.0, 2.0], "i": 5}))
        );
    });
}
