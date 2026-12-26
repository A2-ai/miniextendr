use super::*;

/// `s` parsed, or the reason it was refused.
fn parse<T: ParseRStr>(s: &str) -> Result<T, String> {
    T::parse_r_str(s).map_err(|e| e.to_string())
}

#[test]
fn text_is_reduced_with_a_positive_denominator() {
    macro_rules! rows {
        ($int:ty) => {
            for (text, reduced) in [
                ("1/3", "1/3"),
                ("6/4", "3/2"),
                ("-6/4", "-3/2"),
                ("6/-4", "-3/2"),
                ("-6/-4", "3/2"),
                ("8/4", "2"),
                ("5", "5"),
                ("0/7", "0"),
                ("-0", "0"),
                ("+1/+2", "1/2"),
            ] {
                let value = parse::<Ratio<$int>>(text);
                assert_eq!(
                    value.map(|v| v.to_string()),
                    Ok(reduced.to_string()),
                    "{text}"
                );
            }
            for (text, reason) in [
                ("", FORM),
                ("/", FORM),
                ("1/", FORM),
                ("/2", FORM),
                ("1/2/3", FORM),
                ("1 / 2", FORM),
                ("0.5", FORM),
                ("1/2.0", FORM),
                ("NaN", FORM),
                ("1/0", ZERO_DENOMINATOR),
                ("0/0", ZERO_DENOMINATOR),
                ("0/-0", ZERO_DENOMINATOR),
            ] {
                assert_eq!(
                    parse::<Ratio<$int>>(text),
                    Err(reason.to_string()),
                    "{text}"
                );
            }
        };
    }
    rows!(i32);
    rows!(i64);
    #[cfg(feature = "num-bigint")]
    rows!(BigInt);
}

/// The least value of a signed type has no positive counterpart, so reducing
/// in the type itself would overflow.
#[test]
fn reducing_the_least_value_never_overflows() {
    macro_rules! rows {
        ($int:ty) => {
            let (min, max) = (<$int>::MIN, <$int>::MAX);
            let out_of_range = Err("value out of range".to_string());
            for (text, expected) in [
                (format!("{min}"), Ok(Ratio::new_raw(min, 1))),
                (format!("{min}/2"), Ok(Ratio::new_raw(min / 2, 1))),
                (format!("{min}/3"), Ok(Ratio::new_raw(min, 3))),
                (format!("{min}/{min}"), Ok(Ratio::new_raw(1, 1))),
                (format!("0/{min}"), Ok(Ratio::new_raw(0, 1))),
                (format!("2/{min}"), Ok(Ratio::new_raw(-1, min / -2))),
                (format!("{max}/{min}"), out_of_range.clone()),
                (format!("1/{min}"), out_of_range.clone()),
                (format!("{min}/-1"), out_of_range.clone()),
                (format!("{min}/-2"), Ok(Ratio::new_raw(min / -2, 1))),
                (format!("{max}/{max}"), Ok(Ratio::new_raw(1, 1))),
                (format!("1/{max}"), Ok(Ratio::new_raw(1, max))),
                (format!("{max}0"), out_of_range.clone()),
                (format!("1/{max}0"), out_of_range.clone()),
            ] {
                let value = parse::<Ratio<$int>>(&text);
                // Compare the parts: `Ratio`'s own `==` divides.
                assert_eq!(
                    value.map(<($int, $int)>::from),
                    expected.map(<($int, $int)>::from),
                    "{text}"
                );
            }
        };
    }
    rows!(i32);
    rows!(i64);
}

#[test]
fn whole_doubles_become_whole_fractions() {
    let half: Result<Ratio<i64>, _> = 0.5.try_coerce();
    assert_eq!(half, Err(FractionError(CoerceError::PrecisionLoss)));
    assert_eq!(
        half.unwrap_err().to_string(),
        "not a whole number, write a fraction as text such as \"1/3\""
    );
    let nan: Result<Ratio<i64>, _> = f64::NAN.try_coerce();
    assert_eq!(nan.unwrap_err().to_string(), "NaN cannot be converted");

    let least: Result<Ratio<i32>, _> = f64::from(i32::MIN).try_coerce();
    assert_eq!(least, Ok(Ratio::from_integer(i32::MIN)));
    let past: Result<Ratio<i32>, _> = (f64::from(i32::MAX) + 1.0).try_coerce();
    assert_eq!(past, Err(FractionError(CoerceError::Overflow)));
    let past: Result<Ratio<i64>, _> = 2f64.powi(63).try_coerce();
    assert_eq!(past, Err(FractionError(CoerceError::Overflow)));
}

#[cfg(feature = "num-bigint")]
#[test]
fn big_fractions_have_no_range() {
    let text = "-9223372036854775808/-1";
    assert_eq!(
        parse::<BigRational>(text).unwrap().to_string(),
        "9223372036854775808"
    );
    let whole: BigRational = 2f64.powi(100).try_coerce().unwrap();
    assert_eq!(whole.to_string(), "1267650600228229401496703205376");
}
