use super::*;

#[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
struct TestStruct {
    name: String,
    value: i32,
    enabled: bool,
}

#[test]
fn rserialize_to_json() {
    let data = TestStruct {
        name: "test".to_string(),
        value: 42,
        enabled: true,
    };
    let json = data.to_json().unwrap();
    assert_eq!(json, r#"{"name":"test","value":42,"enabled":true}"#);
}

#[test]
fn rserialize_to_json_pretty() {
    let data = TestStruct {
        name: "test".to_string(),
        value: 42,
        enabled: true,
    };
    let json = data.to_json_pretty().unwrap();
    assert!(json.contains('\n'));
    assert!(json.contains("  ")); // Indentation
    assert!(json.contains("\"name\": \"test\""));
}

#[test]
fn rdeserialize_from_json() {
    let json = r#"{"name":"hello","value":123,"enabled":false}"#;
    let data: Option<TestStruct> = RDeserialize::from_json(json);
    assert!(data.is_some());
    let data = data.unwrap();
    assert_eq!(data.name, "hello");
    assert_eq!(data.value, 123);
    assert!(!data.enabled);
}

#[test]
fn rdeserialize_from_json_result() {
    let json = r#"{"name":"world","value":456,"enabled":true}"#;
    let result: Result<TestStruct, String> = RDeserialize::from_json_result(json);
    assert!(result.is_ok());
    let data = result.unwrap();
    assert_eq!(data.name, "world");
}

#[test]
fn rdeserialize_invalid_json() {
    let invalid = "not valid json";
    let data: Option<TestStruct> = RDeserialize::from_json(invalid);
    assert!(data.is_none());

    let result: Result<TestStruct, String> = RDeserialize::from_json_result(invalid);
    assert!(result.is_err());
    assert!(result.unwrap_err().contains("expected"));
}

#[test]
fn rdeserialize_missing_field() {
    let json = r#"{"name":"test"}"#; // Missing value and enabled
    let data: Option<TestStruct> = RDeserialize::from_json(json);
    assert!(data.is_none());
}

#[test]
fn roundtrip() {
    let original = TestStruct {
        name: "roundtrip".to_string(),
        value: 999,
        enabled: true,
    };
    let json = original.to_json().unwrap();
    let parsed: TestStruct = RDeserialize::from_json(&json).unwrap();
    assert_eq!(original, parsed);
}

#[test]
fn serialize_vec() {
    let data = vec![1, 2, 3, 4, 5];
    let json = data.to_json().unwrap();
    assert_eq!(json, "[1,2,3,4,5]");
}

#[test]
fn deserialize_vec() {
    let json = "[10,20,30]";
    let data: Option<Vec<i32>> = RDeserialize::from_json(json);
    assert_eq!(data, Some(vec![10, 20, 30]));
}

#[test]
fn serialize_option() {
    let some_val: Option<i32> = Some(42);
    let none_val: Option<i32> = None;

    assert_eq!(some_val.to_json().unwrap(), "42");
    assert_eq!(none_val.to_json().unwrap(), "null");
}

#[test]
fn deserialize_option() {
    let data: Option<Option<i32>> = RDeserialize::from_json("42");
    assert_eq!(data, Some(Some(42)));

    let data: Option<Option<i32>> = RDeserialize::from_json("null");
    assert_eq!(data, Some(None));
}

#[test]
fn serialize_nested() {
    #[derive(Serialize)]
    struct Outer {
        inner: Inner,
    }
    #[derive(Serialize)]
    struct Inner {
        x: i32,
    }

    let data = Outer {
        inner: Inner { x: 100 },
    };
    let json = data.to_json().unwrap();
    assert_eq!(json, r#"{"inner":{"x":100}}"#);
}

#[test]
fn serialize_with_special_chars() {
    let data = TestStruct {
        name: "hello\nworld\t\"quoted\"".to_string(),
        value: 0,
        enabled: false,
    };
    let json = data.to_json().unwrap();
    // Special chars should be escaped
    assert!(json.contains("\\n"));
    assert!(json.contains("\\t"));
    assert!(json.contains("\\\""));
}

// region: JsonValue tests

#[test]
fn json_value_adapter_null() {
    let v = JsonValue::Null;
    assert!(RJsonValueOps::is_null(&v));
    assert!(!RJsonValueOps::is_boolean(&v));
    assert_eq!(RJsonValueOps::type_name(&v), "null");
}

#[test]
fn json_value_adapter_bool() {
    let v = JsonValue::Bool(true);
    assert!(RJsonValueOps::is_boolean(&v));
    assert_eq!(RJsonValueOps::as_bool(&v), Some(true));
}

#[test]
fn json_value_adapter_number() {
    let v = serde_json::json!(42);
    assert!(RJsonValueOps::is_number(&v));
    assert_eq!(RJsonValueOps::as_i64(&v), Some(42));
    assert_eq!(RJsonValueOps::as_f64(&v), Some(42.0));

    let v = serde_json::json!(std::f64::consts::PI);
    assert!(RJsonValueOps::is_number(&v));
    assert_eq!(RJsonValueOps::as_f64(&v), Some(std::f64::consts::PI));
}

#[test]
fn json_value_adapter_string() {
    let v = serde_json::json!("hello");
    assert!(RJsonValueOps::is_string(&v));
    assert_eq!(RJsonValueOps::as_str(&v), Some("hello".to_string()));
}

#[test]
fn json_value_adapter_array() {
    let v = serde_json::json!([1, 2, 3]);
    assert!(RJsonValueOps::is_array(&v));
    assert_eq!(RJsonValueOps::array_len(&v), Some(3_usize));
    assert_eq!(
        RJsonValueOps::array_len(&JsonValue::Array(Vec::new())),
        Some(0)
    );
    assert_eq!(
        RJsonValueOps::array_len(&JsonValue::String(String::new())),
        None
    );
}

#[test]
fn json_value_adapter_object() {
    let v = serde_json::json!({"a": 1, "b": 2});
    assert!(RJsonValueOps::is_object(&v));
    let keys = RJsonValueOps::object_keys(&v);
    assert!(keys.contains(&"a".to_string()));
    assert!(keys.contains(&"b".to_string()));
}

#[test]
fn json_value_to_string() {
    let v = serde_json::json!({"x": 1});
    let s = RJsonValueOps::to_json_string(&v);
    assert!(s.contains("\"x\""));
    assert!(s.contains("1"));
}

#[test]
fn real_to_json_normal() {
    let opts = JsonOptions::default();
    let result = real_to_json(std::f64::consts::PI, &opts);
    assert!(result.is_ok());
    let val = result.unwrap();
    assert!(RJsonValueOps::is_number(&val));
}

#[test]
fn real_to_json_nan_strict() {
    let opts = JsonOptions {
        nan: SpecialFloatHandling::Error,
        ..Default::default()
    };
    let result = real_to_json(f64::NAN, &opts);
    assert!(result.is_err());
}

/// A computed NA (`NA_real_ * 1`, bits `0x7FF8_0000_0000_07A2`) takes the NA
/// branch, not the NaN one.
#[test]
fn real_to_json_computed_na_is_na() {
    let opts = JsonOptions {
        na: NaHandling::String("NA".into()),
        nan: SpecialFloatHandling::String,
        ..Default::default()
    };
    let computed = f64::from_bits(0x7FF8_0000_0000_07A2);
    let na = real_to_json(computed, &opts).expect("NA is representable");
    assert_eq!(na, JsonValue::String("NA".into()));
    let nan = real_to_json(f64::NAN, &opts).expect("NaN is representable");
    assert_eq!(nan, JsonValue::String("NaN".into()));
}

#[test]
fn real_to_json_nan_permissive() {
    let opts = JsonOptions {
        nan: SpecialFloatHandling::Null,
        ..Default::default()
    };
    let result = real_to_json(f64::NAN, &opts);
    assert!(result.is_ok());
    assert!(RJsonValueOps::is_null(&result.unwrap()));
}

#[test]
fn real_to_json_inf_permissive() {
    let opts = JsonOptions {
        inf: SpecialFloatHandling::Null,
        ..Default::default()
    };
    let result = real_to_json(f64::INFINITY, &opts);
    assert!(result.is_ok());
    assert!(RJsonValueOps::is_null(&result.unwrap()));
}

/// The first magnitude at which a double stands for more than one integer:
/// 2^53 + 1 rounds to it.
const TWO_53: f64 = 9_007_199_254_740_992.0;

#[test]
fn whole_doubles_become_integers_only_when_exact() {
    let integer = JsonOptions::new().whole_number(WholeNumberHandling::Integer);
    for (value, expected) in [
        (0.0, 0_i64),
        (5.0, 5),
        (-5.0, -5),
        (3e9, 3_000_000_000),
        (TWO_53 - 1.0, 9_007_199_254_740_991),
        (1.0 - TWO_53, -9_007_199_254_740_991),
    ] {
        let json = real_to_json(value, &integer).unwrap();
        assert_eq!(json, serde_json::json!(expected), "{value}");
        // As unsigned too, unless negative.
        assert_eq!(json.as_u64(), u64::try_from(expected).ok(), "{value}");
        let json = real_to_json(value, &JsonOptions::new()).unwrap();
        assert!(json.is_f64(), "{value}");
    }
    for value in [
        -0.0,
        0.5,
        -2.5,
        f64::MIN_POSITIVE,
        TWO_53,
        -TWO_53,
        1e300,
        f64::MAX,
    ] {
        let json = real_to_json(value, &integer).unwrap();
        assert!(json.is_f64(), "{value}: {json}");
        let back = json.as_f64().unwrap();
        assert_eq!(back.to_bits(), value.to_bits(), "{value}");
    }
}

/// The option changes finite whole numbers only.
#[test]
fn whole_numbers_leave_missing_and_special_values_to_their_options() {
    let opts = JsonOptions::strict().whole_number(WholeNumberHandling::Integer);
    for value in [crate::altrep_traits::NA_REAL, f64::NAN, f64::INFINITY] {
        assert!(real_to_json(value, &opts).is_err(), "{value}");
    }
}

/// The presets keep doubles as floats.
#[test]
fn presets_write_floats() {
    for opts in [
        JsonOptions::new(),
        JsonOptions::strict(),
        JsonOptions::permissive(),
    ] {
        assert!(matches!(opts.whole_number, WholeNumberHandling::Float));
        assert_eq!(real_to_json(5.0, &opts).unwrap().to_string(), "5.0");
    }
}
// endregion

// region: NA_integer_ exclusion

#[test]
fn json_number_fits_i32_excludes_na_integer() {
    // i32::MIN is NA_integer_ in R - must not be treated as integer
    let n = serde_json::Number::from(i32::MIN as i64);
    assert!(!json_number_fits_i32(&n));

    // i32::MIN + 1 should still work
    let n = serde_json::Number::from(i32::MIN as i64 + 1);
    assert!(json_number_fits_i32(&n));

    // i32::MAX should work
    let n = serde_json::Number::from(i32::MAX as i64);
    assert!(json_number_fits_i32(&n));

    // i32::MAX + 1 should not fit
    let n = serde_json::Number::from(i32::MAX as i64 + 1);
    assert!(!json_number_fits_i32(&n));
}
// endregion

#[cfg(not(miri))]
#[test]
fn string_runs_stay_character_and_mixed_arrays_stay_lists() {
    crate::tests::with_r_thread(|| unsafe {
        let values = ["é", "é", "", "λ"].map(|s| JsonValue::String(s.into()));
        let text = OwnedProtect::new(json_array_to_sexp(&values, &JsonOptions::default()));
        let mixed = OwnedProtect::new(json_array_to_sexp(
            &[values[0].clone(), JsonValue::Bool(true)],
            &JsonOptions::default(),
        ));
        crate::sys::R_gc();
        assert_eq!(text.get().type_of(), SEXPTYPE::STRSXP);
        assert_eq!(text.get().string_elt(0), text.get().string_elt(1));
        assert_eq!(text.get().string_elt_str(2), Some(""));
        assert_eq!(text.get().string_elt_str(3), Some("λ"));
        assert_eq!(mixed.get().type_of(), SEXPTYPE::VECSXP);
        assert_eq!(mixed.get().vector_elt(0).string_elt_str(0), Some("é"));
        assert_eq!(mixed.get().vector_elt(1).logical_elt(0), 1);
    });
}

/// With `ArrayHandling::List` an array is a list at every depth, whatever its
/// elements, and a value outside an array is as before.
#[cfg(not(miri))]
#[test]
fn arrays_stay_lists_when_asked() {
    crate::tests::with_r_thread(|| unsafe {
        let value = serde_json::json!({"a": [1, 2], "b": ["x"], "c": [[true, false], []], "d": 5});
        let opts = JsonOptions::new().array(ArrayHandling::List);
        for (opts, expected) in [
            (
                opts,
                "list(a = list(1L, 2L), b = list('x'), c = list(list(TRUE, FALSE), list()), d = 5L)",
            ),
            (
                JsonOptions::default(),
                "list(a = 1:2, b = 'x', c = list(c(TRUE, FALSE), list()), d = 5L)",
            ),
        ] {
            let got = OwnedProtect::new(json_into_sexp_with(&value, &opts));
            let expected = crate::expression::r_eval_str_global(expected).unwrap();
            let expected = OwnedProtect::new(expected);
            assert!(bool::from(crate::sys::R_compute_identical(
                got.get(),
                expected.get(),
                0
            )));
        }
    });
}

// region: RJsonBridge roundtrip tests

#[test]
fn bridge_returns_the_serializers_error_for_non_string_keys() {
    let bad_keys = std::collections::BTreeMap::from([((3, 5), 6)]);
    let error = serde_json::to_value(&bad_keys).unwrap_err();
    assert_eq!(bad_keys.to_r_list().unwrap_err(), error.to_string());
}

#[test]
fn bridge_preserves_custom_serialization_errors() {
    #[derive(Deserialize)]
    struct Refuse;

    impl Serialize for Refuse {
        fn serialize<S: serde::Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
            Err(serde::ser::Error::custom("deliberate refusal"))
        }
    }

    assert_eq!(Refuse.to_r_list().unwrap_err(), "deliberate refusal");
}

#[cfg(not(miri))]
#[test]
fn bridge_roundtrips_a_named_r_list() {
    crate::tests::with_r_thread(|| {
        let original = TestStruct {
            name: "bridge".into(),
            value: 42,
            enabled: true,
        };
        let list = crate::Preserved::new(original.to_r_list().unwrap());
        assert_eq!(TestStruct::from_r_list(*list).unwrap(), original);
    });
}

#[test]
fn bridge_to_value_roundtrip() {
    // Test that struct -> Value -> struct roundtrips correctly
    let original = TestStruct {
        name: "bridge".to_string(),
        value: 42,
        enabled: true,
    };

    // Serialize to serde_json::Value
    let value = serde_json::to_value(&original).unwrap();
    assert!(value.is_object());
    let obj = value.as_object().unwrap();
    assert_eq!(obj.get("name").unwrap().as_str().unwrap(), "bridge");
    assert_eq!(obj.get("value").unwrap().as_i64().unwrap(), 42);
    assert!(obj.get("enabled").unwrap().as_bool().unwrap());

    // Deserialize back
    let parsed: TestStruct = serde_json::from_value(value).unwrap();
    assert_eq!(original, parsed);
}

#[test]
fn bridge_nested_struct() {
    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    struct Outer {
        label: String,
        inner: Inner,
        items: Vec<i32>,
    }
    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    struct Inner {
        x: f64,
        y: f64,
    }

    let original = Outer {
        label: "point".into(),
        inner: Inner { x: 1.5, y: 2.5 },
        items: vec![10, 20, 30],
    };

    let value = serde_json::to_value(&original).unwrap();
    let parsed: Outer = serde_json::from_value(value).unwrap();
    assert_eq!(original, parsed);
}

#[test]
fn bridge_with_options() {
    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    struct Config {
        name: String,
        debug: Option<bool>,
        max_retries: Option<u32>,
    }

    let cfg = Config {
        name: "app".into(),
        debug: Some(true),
        max_retries: None,
    };

    let value = serde_json::to_value(&cfg).unwrap();
    let obj = value.as_object().unwrap();
    assert_eq!(obj.get("debug").unwrap(), &serde_json::json!(true));
    assert_eq!(obj.get("max_retries").unwrap(), &JsonValue::Null);

    let parsed: Config = serde_json::from_value(value).unwrap();
    assert_eq!(cfg, parsed);
}

#[test]
fn bridge_enum_variants() {
    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    #[serde(tag = "type")]
    enum Shape {
        Circle { radius: f64 },
        Rect { width: f64, height: f64 },
    }

    let circle = Shape::Circle { radius: 5.0 };
    let value = serde_json::to_value(&circle).unwrap();
    let parsed: Shape = serde_json::from_value(value).unwrap();
    assert_eq!(circle, parsed);

    let rect = Shape::Rect {
        width: 3.0,
        height: 4.0,
    };
    let value = serde_json::to_value(&rect).unwrap();
    let parsed: Shape = serde_json::from_value(value).unwrap();
    assert_eq!(rect, parsed);
}

#[test]
fn bridge_vec_of_structs() {
    let items = vec![
        TestStruct {
            name: "a".into(),
            value: 1,
            enabled: true,
        },
        TestStruct {
            name: "b".into(),
            value: 2,
            enabled: false,
        },
    ];

    let value = serde_json::to_value(&items).unwrap();
    assert!(value.is_array());
    let arr = value.as_array().unwrap();
    assert_eq!(arr.len(), 2);

    let parsed: Vec<TestStruct> = serde_json::from_value(value).unwrap();
    assert_eq!(items, parsed);
}
// endregion
