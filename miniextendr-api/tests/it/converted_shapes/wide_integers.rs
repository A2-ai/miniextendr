//! `i128` and `u128`: decimal text to R; decimal text or whole numbers back.

use super::check;

const I128_MIN: &str = "-170141183460469231731687303715884105728";
const I128_MAX: &str = "170141183460469231731687303715884105727";
const U128_MAX: &str = "340282366920938463463374607431768211455";

#[test]
fn text_is_the_r_form_at_the_limits() {
    check(|c| {
        c.both(&format!("'{I128_MIN}'"), i128::MIN);
        c.both(&format!("'{I128_MAX}'"), i128::MAX);
        c.both(&format!("'{U128_MAX}'"), u128::MAX);
        // A value an R integer holds is text too, so the type never varies.
        c.both("'0'", 0i128);
        c.both("'0'", 0u128);
        c.both("'-1'", -1i128);

        c.both(&format!("'{I128_MIN}'"), Some(i128::MIN));
        c.both(&format!("'{U128_MAX}'"), Some(u128::MAX));
        c.both::<Option<i128>>("NA_character_", None);
        c.both::<Option<u128>>("NA_character_", None);

        c.both(
            &format!("c('{I128_MIN}', '5', '{I128_MAX}')"),
            vec![i128::MIN, 5, i128::MAX],
        );
        c.both(&format!("c('0', '{U128_MAX}')"), vec![0, u128::MAX]);
        c.both::<Vec<i128>>("character()", vec![]);
        c.both::<Vec<u128>>("character()", vec![]);

        c.both(&format!("c('{I128_MIN}', NA)"), vec![Some(i128::MIN), None]);
        c.both(&format!("c(NA, '{U128_MAX}')"), vec![None, Some(u128::MAX)]);
        c.both::<Vec<Option<i128>>>("character()", vec![]);
        c.both::<Vec<Option<u128>>>("NA_character_", vec![None]);
    });
}

#[test]
fn derived_containers() {
    check(|c| {
        c.both("c('1', '-2')", Box::<[i128]>::from([1, -2]));
        c.both("c('1', NA)", Box::<[Option<u128>]>::from([Some(1), None]));
        c.both("c('1', '-2')", [1i128, -2]);
        c.both("character()", [0u128; 0]);
        c.reads("c(1, 2, 3)", &[1u128, 2, 3]);
        c.refuses::<[i128; 3]>("c('1', '2')", "length mismatch: expected 3, got 2");
        c.refuses::<[u128; 2]>(
            "c('1', '-2')",
            "invalid value: invalid non-negative integer: \
             invalid digit found in string (element 2)",
        );
        c.returns(&[1i128, i128::MAX][..], &format!("c('1', '{I128_MAX}')"));

        c.both("c('1', '2')", Some(vec![1i128, 2]));
        c.both::<Option<Vec<i128>>>("NULL", None);
        c.both(
            "list(c('1', '2'), character())",
            vec![vec![1u128, 2], vec![]],
        );
        c.both(
            "list(a = '7')",
            std::collections::BTreeMap::from([("a".to_string(), 7i128)]),
        );
    });
}

/// Integer and double input follows the rule of the checked 64-bit readers.
#[test]
fn whole_numbers() {
    check(|c| {
        c.reads("7L", &7i128);
        c.reads("-7L", &-7i128);
        c.reads("7L", &7u128);
        c.reads("-0", &0u128);
        c.reads("c(1L, -2147483647L)", &vec![1i128, -2_147_483_647]);

        // 2^53 and its neighbours, and a whole double above it: a double is
        // read as the integer it is.
        let two53 = 1i128 << 53;
        c.reads("2^53 - 1", &(two53 - 1));
        c.reads("2^53", &two53);
        c.reads("2^53 + 2", &(two53 + 2));
        c.reads("-2^53", &-two53);
        c.reads("c(2^53, 2^64)", &vec![1u128 << 53, 1 << 64]);

        // The doubles at the limits.
        c.reads("-2^127", &i128::MIN);
        c.reads("2^127 - 2^74", &(i128::MAX - (1 << 74) + 1));
        c.reads("2^127", &(1u128 << 127));
        c.reads("2^128 - 2^75", &(u128::MAX - (1 << 75) + 1));
        for past in ["2^127", "-2^127 * (1 + 2^-52)", "-Inf"] {
            c.refuses::<i128>(past, "invalid value: value out of range");
        }
        c.refuses::<u128>("2^128", "invalid value: value out of range");
        c.refuses::<u128>("Inf", "invalid value: value out of range");

        // The same input reads as `i64` and `u64` where those hold the value.
        c.reads("c(2^53, -2^53, 3)", &vec![1i64 << 53, -(1 << 53), 3]);
        c.reads("c(2^53, -2^53, 3)", &vec![two53, -two53, 3]);

        c.reads("c(1L, NA)", &vec![Some(1i128), None]);
        c.reads("c(1, NA)", &vec![Some(1u128), None]);
        c.reads("integer()", &Vec::<i128>::new());
        c.reads("double()", &Vec::<Option<u128>>::new());
        c.reads("5", &Some(5i128));
        for missing in ["NULL", "NA", "NA_integer_", "NA_real_", "NA_character_"] {
            c.reads::<Option<i128>>(missing, &None);
            c.reads::<Option<u128>>(missing, &None);
        }
    });
}

#[test]
fn refused_scalars() {
    check(|c| {
        macro_rules! both_types {
            ($src:expr, $message:expr) => {{
                c.refuses::<i128>($src, $message);
                c.refuses::<u128>($src, $message);
                c.refuses::<Option<i128>>($src, $message);
                c.refuses::<Option<u128>>($src, $message);
            }};
        }
        both_types!("1.5", "invalid value: precision loss");
        both_types!("NaN", "invalid value: NaN cannot be converted");
        both_types!("TRUE", "type mismatch: expected INTSXP, got LGLSXP");
        both_types!("as.raw(1)", "type mismatch: expected INTSXP, got RAWSXP");
        both_types!("list(1)", "type mismatch: expected INTSXP, got VECSXP");
        both_types!("c('1', '2')", "length mismatch: expected 1, got 2");
        both_types!("c(1, 2)", "length mismatch: expected 1, got 2");
        both_types!(
            "as.Date('2026-01-01')",
            "invalid value: got an object of class \"Date\""
        );
        c.refuses::<u128>("-1L", "invalid value: value out of range");
        c.refuses::<u128>("-1", "invalid value: value out of range");

        let digits = "invalid digit found in string";
        for text in [
            "''", "' 1'", "'1.0'", "'1e3'", "'1L'", "'0x10'", "'NA'", "'-'",
        ] {
            let reason = if text == "''" {
                "cannot parse integer from empty string"
            } else {
                digits
            };
            c.refuses::<i128>(text, &format!("invalid value: invalid integer: {reason}"));
            c.refuses::<u128>(
                text,
                &format!("invalid value: invalid non-negative integer: {reason}"),
            );
        }
        c.refuses::<u128>(
            "'-1'",
            &format!("invalid value: invalid non-negative integer: {digits}"),
        );
        // One past each limit.
        c.refuses::<i128>(
            "'170141183460469231731687303715884105728'",
            "invalid value: invalid integer: number too large to fit in target type",
        );
        c.refuses::<i128>(
            "'-170141183460469231731687303715884105729'",
            "invalid value: invalid integer: number too small to fit in target type",
        );
        c.refuses::<u128>(
            "'340282366920938463463374607431768211456'",
            "invalid value: invalid non-negative integer: \
             number too large to fit in target type",
        );
        for (missing, storage) in [
            ("NA_character_", "STRSXP"),
            ("NA_integer_", "INTSXP"),
            ("NA_real_", "REALSXP"),
        ] {
            let message = format!("unexpected NA value in {storage}");
            c.refuses::<i128>(missing, &message);
            c.refuses::<u128>(missing, &message);
        }
    });
}

/// Every failing element is in the one error, with its position.
#[test]
fn refused_vectors() {
    check(|c| {
        c.refuses::<Vec<i128>>(
            "c('1', 'x', NA, '', 'y')",
            "invalid value: invalid integer: invalid digit found in string (elements 2, 5); \
             NA is not allowed (element 3); \
             invalid integer: cannot parse integer from empty string (element 4)",
        );
        c.refuses::<Vec<u128>>(
            "c(1, -1, 2.5, NA, NaN, 2^128)",
            "invalid value: value out of range (elements 2, 6); precision loss (element 3); \
             NA is not allowed (element 4); NaN cannot be converted (element 5)",
        );
        c.refuses::<Vec<i128>>("c(1L, NA)", "invalid value: NA is not allowed (element 2)");
        c.refuses::<Vec<Option<i128>>>(
            "c(NA, 'x', '1', '2.5')",
            "invalid value: invalid integer: invalid digit found in string (elements 2, 4)",
        );
        c.refuses::<Vec<Option<u128>>>(
            "c(NA, -1L, 1L)",
            "invalid value: value out of range (element 2)",
        );
        for src in ["c(TRUE, NA)", "NA"] {
            let message = "type mismatch: expected INTSXP, got LGLSXP";
            c.refuses::<Vec<i128>>(src, message);
            c.refuses::<Vec<Option<u128>>>(src, message);
        }
        c.refuses::<Vec<Option<i128>>>("NULL", "type mismatch: expected INTSXP, got NILSXP");
        c.refuses::<Vec<i128>>(
            "as.Date(c('2026-01-01', NA))",
            "invalid value: got an object of class \"Date\"",
        );
        c.refuses::<Vec<i128>>("factor('1')", "invalid value: got a factor");
    });
}
