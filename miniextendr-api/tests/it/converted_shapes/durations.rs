//! The duration types that convert to and from a `difftime`. They share one
//! reader and one writer, so they share these rows; only the sign and the range
//! differ.

use super::check;
use std::time::Duration;

/// Rows every duration type passes. `$of` makes a `$ty` from milliseconds and
/// `$name` is the type's name in the out-of-range error.
macro_rules! duration_rows {
    ($checks:ident, $ty:ty, $name:literal, $of:expr) => {{
        let of = $of;
        let zero = || of(0);
        let half = || of(1500);

        // region: every shape

        $checks.both("as.difftime(1.5, units = 'secs')", half());
        $checks.both("as.difftime(1.5, units = 'secs')", Some(half()));
        $checks.reads::<Option<$ty>>("NULL", &None);
        $checks.returns(None::<$ty>, "as.difftime(NA_real_, units = 'secs')");
        $checks.both(
            "as.difftime(c(0, 1.5), units = 'secs')",
            vec![zero(), half()],
        );
        $checks.both(
            "as.difftime(c(0, 1.5), units = 'secs')",
            Box::<[$ty]>::from([zero(), half()]),
        );
        $checks.both(
            "as.difftime(c(0, 1.5), units = 'secs')",
            vec![Some(zero()), Some(half())],
        );
        $checks.returns(
            vec![Some(zero()), None],
            "as.difftime(c(0, NA), units = 'secs')",
        );
        $checks.both("as.difftime(c(0, 1.5), units = 'secs')", [zero(), half()]);
        $checks.reads(
            ".difftime(c(0L, 2L), units = 'mins')",
            &[zero(), of(120_000)],
        );
        $checks.refuses::<[$ty; 3]>(
            "as.difftime(c(0, 1.5), units = 'secs')",
            "length mismatch: expected 3, got 2",
        );
        $checks.returns(None::<[$ty; 2]>, "NULL");
        $checks.returns(None::<Vec<$ty>>, "NULL");
        $checks.both::<[$ty; 0]>("as.difftime(double(), units = 'secs')", []);
        $checks.both::<Vec<$ty>>("as.difftime(double(), units = 'secs')", vec![]);
        $checks.both::<Vec<Option<$ty>>>("as.difftime(double(), units = 'secs')", vec![]);
        $checks.reads::<Vec<$ty>>(".difftime(integer(), units = 'mins')", &vec![]);

        // endregion

        // region: units, in double and integer storage

        for (unit, seconds) in [
            ("secs", 1),
            ("mins", 60),
            ("hours", 3_600),
            ("days", 86_400),
            ("weeks", 604_800),
        ] {
            // as.difftime() always makes a double, .difftime() keeps integers.
            for (make, one, value) in [
                ("as.difftime", "1.5", 1500 * seconds),
                (".difftime", "3L", 3000 * seconds),
            ] {
                let scalar = format!("{make}({one}, units = '{unit}')");
                $checks.reads(&scalar, &of(value));
                $checks.reads(&scalar, &Some(of(value)));
                let vector = format!("{make}(c(0L, {one}), units = '{unit}')");
                $checks.reads(&vector, &vec![zero(), of(value)]);
                let missing = format!("{make}(c({one}, NA), units = '{unit}')");
                $checks.reads(&missing, &vec![Some(of(value)), None]);
                $checks
                    .refuses::<Vec<$ty>>(&missing, "invalid value: NA is not allowed (element 2)");
            }
            for na in ["NA_real_", "NA_integer_", "NaN"] {
                let missing = format!(".difftime({na}, units = '{unit}')");
                $checks.reads(&missing, &None::<$ty>);
                $checks.refuses::<$ty>(&missing, "unexpected NA value in REALSXP");
            }
        }
        $checks.reads("as.difftime('0:05:00')", &of(300_000));
        $checks.reads(".POSIXct(9000) - .POSIXct(1800)", &of(7_200_000));
        $checks.reads(
            "as.Date('2024-03-01') - as.Date('2024-02-28')",
            &of(172_800_000),
        );

        // endregion

        // region: rounding to nanoseconds

        // Products that are not whole nanoseconds in binary.
        $checks.reads("as.difftime(1.9, units = 'secs')", &of(1900));
        $checks.reads("as.difftime(0.29, units = 'mins')", &of(17_400));
        $checks.reads("as.difftime(0.1, units = 'hours')", &of(360_000));
        // The fraction rounds up to a whole second.
        $checks.reads("as.difftime(1.9999999999, units = 'secs')", &of(2000));

        // endregion

        // region: a number without a class counts seconds

        $checks.reads("1.5", &half());
        $checks.reads("3L", &of(3000));
        $checks.reads("1.5", &Some(half()));
        $checks.reads("NA_integer_", &None::<$ty>);
        $checks.reads("c(1.5, 2)", &vec![half(), of(2000)]);
        $checks.reads("0:1", &vec![zero(), of(1000)]);
        $checks.reads("c(1.5, NA)", &vec![Some(half()), None]);
        $checks.reads("c(3L, NA)", &vec![Some(of(3000)), None]);

        // endregion

        // region: refused input

        for (src, message) in [
            (
                "'a'",
                "type mismatch: expected REALSXP, got STRSXP".to_string(),
            ),
            (
                "TRUE",
                "type mismatch: expected REALSXP, got LGLSXP".to_string(),
            ),
            (".Date(0)", not_a_difftime("Date")),
            (".POSIXct(NA_real_)", not_a_difftime("POSIXct")),
            ("factor('a')", not_a_difftime("factor")),
            (
                "structure(5, class = 'lag', units = 'mins')",
                not_a_difftime("lag"),
            ),
            (
                "structure(5, class = 'difftime', units = 'fortnights')",
                bad_units("\"fortnights\""),
            ),
            (
                "structure(5L, class = 'difftime', units = 'min')",
                bad_units("\"min\""),
            ),
            (
                "structure(NA_real_, class = 'difftime', units = NA_character_)",
                bad_units("NA"),
            ),
            (
                "structure(5, class = 'difftime', units = 60L)",
                bad_units("of type integer and length 1"),
            ),
            (
                "structure(5, class = 'difftime', units = c('secs', 'mins'))",
                bad_units("of type character and length 2"),
            ),
            (
                "structure(5, class = 'difftime', units = character())",
                bad_units("of type character and length 0"),
            ),
        ] {
            $checks.refuses::<$ty>(src, &message);
            $checks.refuses::<Option<$ty>>(src, &message);
            $checks.refuses::<Vec<$ty>>(src, &message);
            $checks.refuses::<Vec<Option<$ty>>>(src, &message);
        }
        for src in ["as.difftime(c(1, 2), units = 'secs')", "double()"] {
            let length = if src == "double()" { 0 } else { 2 };
            let message = format!("invalid value: expected scalar difftime, got length {length}");
            $checks.refuses::<$ty>(src, &message);
            $checks.refuses::<Option<$ty>>(src, &message);
        }

        // In range as seconds, out of range as weeks.
        for (src, seconds) in [
            (
                "as.difftime(2^50, units = 'weeks')",
                "680944263658419000000",
            ),
            ("as.difftime(Inf, units = 'mins')", "inf"),
        ] {
            let message = format!(
                "invalid value: difftime is outside the range of {}: {seconds} seconds",
                $name
            );
            $checks.refuses::<$ty>(src, &message);
            $checks.refuses::<Option<$ty>>(src, &message);
            let message = format!("{message} (element 1)");
            $checks.refuses::<Vec<$ty>>(src, &message);
            $checks.refuses::<Vec<Option<$ty>>>(src, &message);
        }

        // endregion
    }};
}

fn not_a_difftime(class: &str) -> String {
    format!("invalid value: got an object of class {class:?}, not a difftime")
}

fn bad_units(got: &str) -> String {
    format!(
        "invalid value: difftime has units {got}, \
         expected \"secs\", \"mins\", \"hours\", \"days\" or \"weeks\""
    )
}

/// Negative values, and the bounds of a type that counts seconds as `i64`.
#[cfg(any(feature = "jiff", feature = "time"))]
macro_rules! signed_duration_rows {
    ($checks:ident, $ty:ty, $name:literal, $of:expr) => {{
        let of = $of;
        $checks.both("as.difftime(-1.5, units = 'secs')", of(-1500));
        $checks.both(
            "as.difftime(c(-1.5, 0), units = 'secs')",
            vec![of(-1500), of(0)],
        );
        $checks.reads("as.difftime(-0.07, units = 'days')", &of(-6_048_000));
        $checks.reads(
            ".difftime(c(-2L, NA), units = 'mins')",
            &vec![Some(of(-120_000)), None],
        );
        $checks.both(
            "as.difftime(-2^63, units = 'secs')",
            <$ty>::new(i64::MIN, 0),
        );
        $checks.reads("2^63 - 1024", &<$ty>::new(i64::MAX - 1023, 0));
        for (src, seconds) in [
            ("2^63", "9223372036854776000"),
            ("-2^63 - 2048", "-9223372036854778000"),
            ("-Inf", "-inf"),
        ] {
            $checks.refuses::<$ty>(
                src,
                &format!(
                    "invalid value: difftime is outside the range of {}: {seconds} seconds",
                    $name
                ),
            );
        }
    }};
}

#[test]
fn std_durations() {
    check(|c| {
        duration_rows!(c, Duration, "std::time::Duration", Duration::from_millis);

        c.reads("as.difftime(-0, units = 'secs')", &Duration::ZERO);
        for (src, seconds) in [
            ("as.difftime(-5, units = 'mins')", "-300"),
            (".difftime(-5L, units = 'mins')", "-300"),
            ("-0.5", "-0.5"),
            // Closer to zero than half a nanosecond.
            ("-1e-10", "-0.0000000001"),
            ("-Inf", "-inf"),
        ] {
            let message =
                format!("invalid value: difftime must not be negative, got {seconds} seconds");
            c.refuses::<Duration>(src, &message);
            c.refuses::<Option<Duration>>(src, &message);
        }
        c.refuses::<Vec<Duration>>(
            "as.difftime(c(-1, 2, NA, -1, Inf), units = 'mins')",
            "invalid value: difftime must not be negative, got -60 seconds (elements 1, 4); \
             NA is not allowed (element 3); \
             difftime is outside the range of std::time::Duration: inf seconds (element 5)",
        );
        c.refuses::<Vec<Option<Duration>>>(
            "as.difftime(c(-1, 2, NA), units = 'mins')",
            "invalid value: difftime must not be negative, got -60 seconds (element 1)",
        );

        // Whole seconds are an unsigned 64-bit integer.
        c.reads("2^64 - 2048", &Duration::from_secs(u64::MAX - 2047));
        c.refuses::<Duration>(
            "2^64",
            "invalid value: difftime is outside the range of std::time::Duration: \
             18446744073709552000 seconds",
        );
    });
}

#[cfg(feature = "time")]
#[test]
fn time_durations() {
    use miniextendr_api::time::Duration;
    check(|c| {
        duration_rows!(c, Duration, "time::Duration", Duration::milliseconds);
        signed_duration_rows!(c, Duration, "time::Duration", Duration::milliseconds);
    });
}

#[cfg(feature = "jiff")]
#[test]
fn jiff_signed_durations() {
    use miniextendr_api::jiff::SignedDuration;
    check(|c| {
        duration_rows!(
            c,
            SignedDuration,
            "jiff::SignedDuration",
            SignedDuration::from_millis
        );
        signed_duration_rows!(
            c,
            SignedDuration,
            "jiff::SignedDuration",
            SignedDuration::from_millis
        );
    });
}
