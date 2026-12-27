//! `num_rational::Ratio`: `"p/q"` text to R; that text or whole numbers back.

use super::check;
use miniextendr_api::num_rational_impl::Ratio;

macro_rules! every_shape {
    ($int:ty) => {
        check(|c| {
            type R = Ratio<$int>;
            let r = |p: i32, q: i32| R::new(p.into(), q.into());

            c.both("'1/3'", r(1, 3));
            c.both("'-7/2'", r(-7, 2));
            c.both("'5'", r(5, 1));
            c.both("'0'", r(0, 1));
            c.reads("'4/-6'", &r(-2, 3));
            c.reads("7L", &r(7, 1));
            c.reads("-7", &r(-7, 1));

            c.both("'1/3'", Some(r(1, 3)));
            c.both::<Option<R>>("NA_character_", None);
            for missing in ["NULL", "NA", "NA_integer_", "NA_real_"] {
                c.reads::<Option<R>>(missing, &None);
            }

            c.both("c('1/2', '3', '-1/4')", vec![r(1, 2), r(3, 1), r(-1, 4)]);
            c.both::<Vec<R>>("character()", vec![]);
            c.reads("c(1, -2)", &vec![r(1, 1), r(-2, 1)]);
            c.reads("integer()", &Vec::<R>::new());
            c.both("c('1/2', NA)", vec![Some(r(1, 2)), None]);
            c.reads("c(1L, NA)", &vec![Some(r(1, 1)), None]);
            c.reads("c(NA, 2)", &vec![None, Some(r(2, 1))]);

            c.both("c('1/2', '3')", Box::<[R]>::from([r(1, 2), r(3, 1)]));
            c.both("c('1/2', '3')", [r(1, 2), r(3, 1)]);
            c.returns(&[r(1, 2)][..], "'1/2'");
            c.both("c('1/2', '3')", Some(vec![r(1, 2), r(3, 1)]));

            let whole = "not a whole number, write a fraction as text such as \"1/3\"";
            let form = "invalid fraction: expected \"p/q\" or \"p\" with whole numbers";
            c.refuses::<R>("0.5", &format!("invalid value: {whole}"));
            c.refuses::<Option<R>>("1/3", &format!("invalid value: {whole}"));
            c.refuses::<R>("NaN", "invalid value: NaN cannot be converted");
            c.refuses::<R>("Inf", "invalid value: value out of range");
            c.refuses::<R>("'1/0'", "invalid value: invalid fraction: zero denominator");
            c.refuses::<R>("'0.5'", &format!("invalid value: {form}"));
            c.refuses::<R>("''", &format!("invalid value: {form}"));
            c.refuses::<R>("TRUE", "type mismatch: expected INTSXP, got LGLSXP");
            c.refuses::<R>("NA_character_", "unexpected NA value in STRSXP");
            c.refuses::<Vec<R>>(
                "c('1/2', '1/0', NA, 'x', '2/0')",
                &format!(
                    "invalid value: invalid fraction: zero denominator (elements 2, 5); \
                     NA is not allowed (element 3); {form} (element 4)"
                ),
            );
            c.refuses::<Vec<Option<R>>>(
                "c(NA, 0.5, 1, 0.25)",
                &format!("invalid value: {whole} (elements 2, 4)"),
            );
            c.refuses::<[R; 2]>("'1/2'", "length mismatch: expected 2, got 1");
        });
    };
}

#[test]
fn small_fractions() {
    every_shape!(i32);
}

#[test]
fn wide_fractions() {
    every_shape!(i64);
}

#[cfg(feature = "num-bigint")]
#[test]
fn big_fractions() {
    every_shape!(miniextendr_api::BigInt);
}

/// What the integer type cannot hold, and what the reduction must not wrap.
#[test]
fn limits() {
    check(|c| {
        c.both("'-9223372036854775808'", Ratio::from_integer(i64::MIN));
        c.both("'1/9223372036854775807'", Ratio::new_raw(1, i64::MAX));
        c.reads("-2^63", &Ratio::from_integer(i64::MIN));
        c.reads("-2^31", &Ratio::from_integer(i32::MIN));
        for (src, what) in [
            ("'1/-9223372036854775808'", "invalid fraction: "),
            ("'-9223372036854775808/-1'", "invalid fraction: "),
            ("'9223372036854775808'", "invalid fraction: "),
            ("2^63", ""),
        ] {
            c.refuses::<Ratio<i64>>(src, &format!("invalid value: {what}value out of range"));
        }
        c.refuses::<Ratio<i32>>("2^31", "invalid value: value out of range");

        #[cfg(feature = "num-bigint")]
        c.both(
            "'-9223372036854775808/9223372036854775809'",
            miniextendr_api::BigRational::new(
                i64::MIN.into(),
                miniextendr_api::BigInt::from(1u64 << 63) + 1,
            ),
        );
    });
}
