use super::*;

#[test]
fn string_parse_macro_describes_each_input_shape() {
    struct Code;
    crate::try_from_sexp_via_str_parse!(Code, "code", |_s| Ok::<_, &'static str>(Code));

    assert_eq!(Code::R_EXPECTATION, Some("a single string"));
    assert_eq!(
        Option::<Code>::R_EXPECTATION,
        Some("NULL or a single string")
    );
    assert_eq!(Vec::<Code>::R_EXPECTATION, Some("character"));
    assert_eq!(Vec::<Option<Code>>::R_EXPECTATION, Some("character"));
}

#[test]
fn vector_expectations_match_the_storage_of_the_inner_conversion() {
    assert_eq!(Vec::<f64>::R_EXPECTATION, Some("double"));
    assert_eq!(Vec::<Option<f64>>::R_EXPECTATION, Some("double"));
    assert_eq!(Vec::<i32>::R_EXPECTATION, Some("integer"));
    assert_eq!(
        Vec::<Option<i64>>::R_EXPECTATION,
        Some("integer or whole-number numeric")
    );
    assert_eq!(
        Vec::<Option<u16>>::R_EXPECTATION,
        Some("non-negative integer or whole-number numeric")
    );
    #[cfg(feature = "ndarray")]
    {
        assert_eq!(ndarray::Array1::<String>::R_EXPECTATION, Some("character"));
        assert_eq!(ndarray::Array1::<i32>::R_EXPECTATION, Some("integer"));
    }
    #[cfg(feature = "tinyvec")]
    assert_eq!(tinyvec::ArrayVec::<[u8; 4]>::R_EXPECTATION, Some("raw"));
    #[cfg(feature = "nalgebra")]
    assert_eq!(
        nalgebra::DVector::<Coerced<f32, f64>>::R_EXPECTATION,
        Some("double")
    );
    assert_eq!(
        std::time::Duration::R_EXPECTATION,
        Some("a single difftime or number")
    );
    assert_eq!(
        Option::<std::time::Duration>::R_EXPECTATION,
        Some("NULL or a single difftime or number")
    );
    assert_eq!(
        Vec::<Option<std::time::Duration>>::R_EXPECTATION,
        Some("a difftime or numeric")
    );
    #[cfg(feature = "time")]
    {
        assert_eq!(time::OffsetDateTime::R_EXPECTATION, Some("a single double"));
        assert_eq!(Vec::<Option<time::Date>>::R_EXPECTATION, Some("double"));
    }
    #[cfg(feature = "jiff")]
    {
        assert_eq!(jiff::Timestamp::R_EXPECTATION, Some("a single double"));
        assert_eq!(Vec::<jiff::Zoned>::R_EXPECTATION, Some("double"));
    }
    #[cfg(feature = "rust_decimal")]
    assert_eq!(
        Vec::<rust_decimal::Decimal>::R_EXPECTATION,
        Some("numeric or character")
    );
    #[cfg(feature = "regex")]
    assert_eq!(Vec::<regex::RegexSet>::R_EXPECTATION, Some("a list"));
}

#[test]
fn lossy_character_conversion_accepts_null_and_nil() {
    crate::tests::with_r_thread(|| {
        // SAFETY: this conversion explicitly accepts C null and R's nil singleton.
        unsafe {
            assert_eq!(charsxp_to_string_lossy(SEXP::null()), None);
            assert_eq!(charsxp_to_string_lossy(SEXP::nil()), None);
            assert_eq!(
                charsxp_to_string_lossy(SEXP::charsxp("abc")).as_deref(),
                Some("abc")
            );
        }
    });
}

#[test]
fn real_na_follows_r_is_na() {
    assert!(NA_REAL.is_na());
    // `NA_real_ * 1` in R: the same payload with the quiet bit set.
    assert!(f64::from_bits(0x7FF8_0000_0000_07A2).is_na());
    // `-NA_real_`: the sign bit flips, R still reads NA.
    assert!(f64::from_bits(0xFFF0_0000_0000_07A2).is_na());
    assert!(!f64::NAN.is_na());
    assert!(!1954.0f64.is_na());
    assert!(!f64::from_bits(0x0000_0000_0000_07A2).is_na());
}

#[test]
fn batched_value_error_lists_values_and_one_based_elements() {
    let mut errors = BatchedErrors::default();
    errors.push(1, || "n/a".to_string());
    errors.push(4, || "<0.1".to_string());
    assert_eq!(
        errors.value_message("non-numeric"),
        r#"non-numeric value(s): "n/a", "<0.1" (elements 2, 5)"#
    );

    let mut one = BatchedErrors::default();
    one.push(0, || "a\"b\u{a0}".to_string());
    assert_eq!(
        one.value_message("non-numeric"),
        r#"non-numeric value(s): "a\"b\u{a0}" (element 1)"#
    );
}

#[test]
fn batched_value_error_caps_the_listing() {
    let mut errors = BatchedErrors::default();
    for i in 0..12 {
        errors.push(i, || format!("x{i}"));
    }
    let msg = errors.value_message("non-numeric");
    assert!(
        msg.starts_with(r#"non-numeric value(s): "x0", "x1","#),
        "{msg}"
    );
    assert!(
        msg.ends_with(r#""x9" (elements 1, 2, 3, 4, 5, 6, 7, 8, 9, 10); and 2 more"#),
        "{msg}"
    );
    assert!(!msg.contains("x10"), "{msg}");
}

#[test]
fn batched_element_error_groups_reasons_with_one_based_positions() {
    let mut errors = BatchedErrors::default();
    errors.push(1, || "NA is not allowed".to_string());
    errors.push(2, || "value out of range".to_string());
    errors.push(4, || "NA is not allowed".to_string());
    assert_eq!(
        errors.element_message(),
        "NA is not allowed (elements 2, 5); value out of range (element 3)"
    );

    let mut one = BatchedErrors::default();
    one.push(0, || "precision loss".to_string());
    let SexpError::Elements { error, index } = one.into_element_error() else {
        unreachable!()
    };
    assert_eq!(index, [1]);
    assert_eq!(error.r_reason(false), "precision loss (element 1)");
}

#[test]
fn batched_element_error_caps_the_listing() {
    let mut errors = BatchedErrors::default();
    for i in 0..13 {
        errors.push(i, || "NA is not allowed".to_string());
    }
    assert_eq!(
        errors.element_message(),
        "NA is not allowed (elements 1, 2, 3, 4, 5, 6, 7, 8, 9, 10); and 3 more"
    );
}

/// `try_from_sexp_via_str_parse!` spells no associated item as
/// `Self::<Name>`, which is ambiguous for an enum with a variant of that
/// name (#1730): `Error` (`TryFromSexp`), `LABEL` (`ParseRStr`) and
/// `Inner` (`TryFromSexpElement`). Compiling this module is the test; the
/// downstream form is `miniextendr-macros/tests/ui/pass/assoc_item_variant_names.rs`.
mod str_parse_enum_with_assoc_item_variants {
    #[derive(Debug)]
    #[allow(clippy::upper_case_acronyms)]
    pub(super) enum Level {
        Error,
        Err,
        LABEL,
        Inner,
        Value,
    }

    impl std::str::FromStr for Level {
        type Err = String;

        fn from_str(s: &str) -> Result<Self, String> {
            match s {
                "error" => Ok(Level::Error),
                "err" => Ok(Level::Err),
                "label" => Ok(Level::LABEL),
                "inner" => Ok(Level::Inner),
                "value" => Ok(Level::Value),
                other => Err(format!("unknown level {other:?}")),
            }
        }
    }

    crate::try_from_sexp_via_str_parse!(Level, "level", |s| s.parse::<Level>());

    /// The container shapes come from the `TryFromSexpElement` blankets,
    /// and every shape reads only character input.
    #[test]
    fn containers_convert() {
        use crate::from_r::TryFromSexp;
        const {
            assert!(<Level as TryFromSexp>::CHARACTER_ONLY);
            assert!(<Option<Level> as TryFromSexp>::CHARACTER_ONLY);
            assert!(<Vec<Level> as TryFromSexp>::CHARACTER_ONLY);
            assert!(<Vec<Option<Level>> as TryFromSexp>::CHARACTER_ONLY);
        }
    }
}

fn index_field(error: &SexpError) -> crate::RValue {
    let parts = crate::__mx_conversion_err_parts!(error.clone(), false);
    let mut fields = parts.data.unwrap();
    assert_eq!(fields.len(), 1);
    let (key, value) = fields.pop().unwrap();
    assert_eq!(key, "index");
    value
}

#[test]
fn element_indices_survive_the_message_cap_and_outer_rows_win() {
    let mut batch = BatchedErrors::default();
    for i in 0..15 {
        batch.push(i * 2, || {
            assert!(i < BATCHED_ERROR_CAP);
            "bad".to_string()
        });
    }
    let error = batch.into_element_error();
    assert!(error.r_reason(false).ends_with("and 5 more"));
    let crate::RValue::Integer(index) = index_field(&error) else {
        panic!("expected integer positions")
    };
    assert_eq!(index, (1..30).step_by(2).map(Some).collect::<Vec<_>>());

    let mut rows = ElementErrors::default();
    rows.push(3, error);
    let error = rows.into_result((), "row").unwrap_err();
    assert!(matches!(index_field(&error), crate::RValue::Integer(v) if v == [Some(4)]));
}

#[test]
fn element_indices_preserve_author_fields_and_long_vector_positions() {
    let mut rows = ElementErrors::default();
    rows.push(
        3,
        SexpError::Condition(crate::condition::RError::new("bad").data("index", "custom")),
    );
    let error = rows.into_result((), "element").unwrap_err();
    assert_eq!(index_field(&error).as_str(), Some("custom"));

    let mut batch = BatchedErrors::default();
    batch.push(usize::try_from(i32::MAX).unwrap(), || "bad".into());
    let error = batch.into_value_error("invalid");
    assert!(matches!(index_field(&error), crate::RValue::Double(v) if v == [2147483648.0]));
}

#[cfg(feature = "either")]
#[test]
fn both_either_arms_report_each_bad_position_once() {
    let arm = |i| {
        let mut batch = BatchedErrors::default();
        batch.push(i, || "bad".into());
        batch.push(5, || "bad".into());
        Box::new(batch.into_element_error())
    };
    let error = SexpError::EitherConversion {
        left_error: arm(2),
        right_error: arm(0),
    };
    assert!(
        matches!(index_field(&error), crate::RValue::Integer(v) if v == [Some(1), Some(3), Some(6)])
    );
}
