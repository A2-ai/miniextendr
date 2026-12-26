use super::*;

#[test]
fn test_stage_parse() {
    let parse = |stage: &str| {
        LifecycleStage::parse(&syn::LitStr::new(stage, proc_macro2::Span::call_site()))
    };
    for stage in [
        LifecycleStage::Experimental,
        LifecycleStage::Stable,
        LifecycleStage::Superseded,
        LifecycleStage::SoftDeprecated,
        LifecycleStage::Deprecated,
        LifecycleStage::Defunct,
    ] {
        assert_eq!(parse(&stage.to_string()).unwrap(), stage);
    }
    let err = parse("unknown").unwrap_err().to_string();
    assert!(err.starts_with("invalid lifecycle stage"), "{err}");
}

/// [`LifecycleSpec::resolve`] on an option and the item's attributes, as the
/// R line for `old_fn`.
fn resolved(option: Option<syn::Meta>, attrs: &[syn::Attribute]) -> Result<Option<String>, String> {
    option
        .map(|meta| LifecycleSpec::parse_meta(&meta))
        .transpose()
        .and_then(|option| LifecycleSpec::resolve(None, option, attrs))
        .map(|spec| spec.and_then(|spec| spec.r_prelude("old_fn")))
        .map_err(|err| err.to_string())
}

/// `lifecycle(...)` without a `stage` adds its details to the stage
/// `#[deprecated]` names, before the attribute's own, and is an error on an
/// item that names no stage: it would document and signal nothing.
#[test]
fn details_without_a_stage_need_one() {
    let details = syn::parse_quote!(lifecycle(with = "new_fn()"));
    assert_eq!(
        resolved(
            Some(details),
            &[syn::parse_quote!(#[deprecated(since = "1.0.0")])]
        ),
        Ok(Some(
            "lifecycle::deprecate_warn(\"1.0.0\", \"old_fn()\", \"new_fn()\")".to_string()
        ))
    );
    let details = syn::parse_quote!(lifecycle(when = "2.0.0"));
    assert_eq!(
        resolved(
            Some(details),
            &[syn::parse_quote!(#[deprecated(since = "1.0.0")])]
        ),
        Ok(Some(
            "lifecycle::deprecate_warn(\"2.0.0\", \"old_fn()\")".to_string()
        ))
    );
    let err = resolved(Some(syn::parse_quote!(lifecycle(when = "2.0.0"))), &[]).unwrap_err();
    assert!(err.starts_with("`lifecycle(...)` names no stage"), "{err}");
    assert_eq!(resolved(None, &[]), Ok(None));
}

/// A deprecation of another strength keeps the version and the note of
/// `#[deprecated]`, where its own option gives none.
#[test]
fn deprecation_stages_take_the_details_of_rust_deprecated() {
    let deprecated: [syn::Attribute; 1] =
        [syn::parse_quote!(#[deprecated(since = "1.0.0", note = "Use new_fn() instead")])];
    for (stage, signal) in [
        ("soft-deprecated", "lifecycle::deprecate_soft"),
        ("deprecated", "lifecycle::deprecate_warn"),
        ("defunct", "lifecycle::deprecate_stop"),
    ] {
        assert_eq!(
            resolved(Some(syn::parse_quote!(lifecycle = #stage)), &deprecated),
            Ok(Some(format!(
                "{signal}(\"1.0.0\", \"old_fn()\", \"new_fn()\", details = \"Use new_fn() instead\")"
            )))
        );
        assert_eq!(
            resolved(
                Some(syn::parse_quote!(lifecycle(
                    stage = #stage,
                    when = "2.0.0",
                    with = "other()",
                    details = "Gone."
                ))),
                &deprecated
            ),
            Ok(Some(format!(
                "{signal}(\"2.0.0\", \"old_fn()\", \"other()\", details = \"Gone.\")"
            )))
        );
    }
}

/// `#[deprecated]` contradicts a stage that is no deprecation, and stays a
/// message to Rust callers next to `lifecycle = "stable"`.
#[test]
fn rust_deprecated_next_to_another_stage() {
    let deprecated: [syn::Attribute; 1] = [syn::parse_quote!(#[deprecated(since = "1.0.0")])];
    for stage in ["experimental", "superseded"] {
        let err = resolved(Some(syn::parse_quote!(lifecycle = #stage)), &deprecated).unwrap_err();
        assert!(err.contains(&format!("that it is {stage}")), "{err}");
    }
    assert_eq!(
        resolved(Some(syn::parse_quote!(lifecycle = "stable")), &deprecated),
        Ok(None)
    );
}

#[test]
fn test_r_prelude_deprecated() {
    let spec = LifecycleSpec {
        when: Some("0.4.0".into()),
        with: Some("new_fn()".into()),
        ..LifecycleSpec::new(LifecycleStage::Deprecated)
    };
    let prelude = spec.r_prelude("old_fn").unwrap();
    assert!(prelude.contains("lifecycle::deprecate_warn"));
    assert!(prelude.contains("0.4.0"));
    assert!(prelude.contains("old_fn()"));
    assert!(prelude.contains("new_fn()"));
}

/// lifecycle refuses a `what` or `with` that is no call: both are accepted
/// with and without their `()`, and never get a second pair.
#[test]
fn test_r_prelude_names_are_one_call() {
    for stage in [
        LifecycleStage::Experimental,
        LifecycleStage::Superseded,
        LifecycleStage::SoftDeprecated,
        LifecycleStage::Deprecated,
        LifecycleStage::Defunct,
    ] {
        for (what, call) in [
            ("old_fn", "old_fn()"),
            ("old_fn()", "old_fn()"),
            ("old_fn(x)", "old_fn(x)"),
            ("Person$old", "Person$old()"),
            ("Person$old()", "Person$old()"),
        ] {
            let mut spec = LifecycleSpec::new(stage);
            spec.what = Some(what.into());
            let prelude = spec.r_prelude("generated").unwrap();
            assert!(
                prelude.contains(&format!("\"{call}\"")),
                "{what}: {prelude}"
            );
        }
    }
    for with in ["new_fn", "new_fn()"] {
        let mut spec = LifecycleSpec::new(LifecycleStage::Deprecated);
        spec.with = Some(with.into());
        let prelude = spec.r_prelude("old_fn").unwrap();
        assert!(
            prelude.ends_with("\"old_fn()\", \"new_fn()\")"),
            "{prelude}"
        );
    }
}

/// A generated name that R can't read bare is quoted; the part in front of a
/// method's `$` stays.
#[test]
fn test_r_prelude_quotes_operator_names() {
    for (name, call) in [
        ("old.Tally", "old.Tally()"),
        ("[[.Tally", "`[[.Tally`()"),
        ("$.Tally", "`$.Tally`()"),
        ("Tally$old", "Tally$old()"),
        ("Tally$[[", "Tally$`[[`()"),
    ] {
        let prelude = LifecycleSpec::new(LifecycleStage::Deprecated)
            .r_prelude(name)
            .unwrap();
        assert_eq!(
            prelude,
            format!("lifecycle::deprecate_warn(\"0.0.0\", \"{call}\")")
        );
    }
}

/// User text lands in R string literals: `\` and `"` are escaped, `\` first.
#[test]
fn test_r_prelude_escapes_string_arguments() {
    let spec = LifecycleSpec {
        when: Some("0.4.0".into()),
        with: Some("new_fn()".into()),
        details: Some(r#"Use "C:\data" instead."#.into()),
        ..LifecycleSpec::new(LifecycleStage::Deprecated)
    };
    let prelude = spec.r_prelude("old_fn").unwrap();
    assert!(
        prelude.contains(r#"details = "Use \"C:\\data\" instead.""#),
        "{prelude}"
    );
}

#[test]
fn test_r_prelude_experimental() {
    let spec = LifecycleSpec::new(LifecycleStage::Experimental);
    let prelude = spec.r_prelude("my_fn").unwrap();
    assert!(prelude.contains("lifecycle::signal_stage"));
    assert!(prelude.contains("experimental"));
    assert!(prelude.contains("my_fn()"));
}

#[test]
fn test_from_deprecated_note() {
    let spec = LifecycleSpec::from_deprecated(Some("1.0.0"), Some("Use bar() instead"));
    assert_eq!(spec.stage, Some(LifecycleStage::Deprecated));
    assert_eq!(spec.when, Some("1.0.0".into()));
    assert_eq!(spec.with, Some("bar()".into()));
}

/// Only a note that names a call gives the replacement, spelled as written:
/// lifecycle parses it, and stops on "the new API".
#[test]
fn test_from_deprecated_note_replacement() {
    for (note, with) in [
        ("Use newFit() instead", Some("newFit()")),
        ("use new_fit()", Some("new_fit()")),
        ("use `new_fit()` instead.", Some("new_fit()")),
        ("Use Model$fit() instead of this", Some("Model$fit()")),
        ("Use stats::nls() instead", Some("stats::nls()")),
        ("Use fit(method) instead", Some("fit(method)")),
        ("Use the new API instead", None),
        ("Use `new_fit` instead", None),
        ("use new_fit() or old_fit() instead", None),
        ("Use Fit::<f64>::new() instead", None),
        ("Renamed to new_fit()", None),
        ("", None),
    ] {
        let spec = LifecycleSpec::from_deprecated(None, Some(note));
        assert_eq!(spec.with.as_deref(), with, "{note}");
        assert_eq!(spec.details.as_deref(), Some(note));
    }
}

#[test]
fn test_import_from_fn() {
    assert_eq!(
        LifecycleStage::Experimental.import_from_fn(),
        Some("signal_stage")
    );
    assert_eq!(LifecycleStage::Stable.import_from_fn(), None);
    assert_eq!(
        LifecycleStage::Superseded.import_from_fn(),
        Some("signal_stage")
    );
    assert_eq!(
        LifecycleStage::SoftDeprecated.import_from_fn(),
        Some("deprecate_soft")
    );
    assert_eq!(
        LifecycleStage::Deprecated.import_from_fn(),
        Some("deprecate_warn")
    );
    assert_eq!(
        LifecycleStage::Defunct.import_from_fn(),
        Some("deprecate_stop")
    );
}

/// A stage says nothing about the export: `@keywords internal`, which the
/// generators read as "not exported", is the author's to write.
#[test]
fn badge_adds_no_keywords() {
    for stage in [
        LifecycleStage::Experimental,
        LifecycleStage::Superseded,
        LifecycleStage::SoftDeprecated,
        LifecycleStage::Deprecated,
        LifecycleStage::Defunct,
    ] {
        let mut tags = vec!["@title My function".to_string()];
        inject_lifecycle_badge(&mut tags, &LifecycleSpec::new(stage));
        assert!(!tags.iter().any(|t| t.starts_with("@keywords")), "{tags:?}");
    }
}

#[test]
fn test_inject_lifecycle_imports_deprecated() {
    let spec = LifecycleSpec::new(LifecycleStage::Deprecated);
    let mut tags = vec!["@title My function".to_string()];
    inject_lifecycle_badge(&mut tags, &spec);
    // Should have @importFrom lifecycle badge deprecate_warn
    let import_tag = tags
        .iter()
        .find(|t| t.starts_with("@importFrom lifecycle"))
        .expect("should have @importFrom lifecycle tag");
    assert!(import_tag.contains("badge"));
    assert!(import_tag.contains("deprecate_warn"));
}

#[test]
fn test_inject_lifecycle_imports_experimental() {
    let spec = LifecycleSpec::new(LifecycleStage::Experimental);
    let mut tags = vec!["@title My function".to_string()];
    inject_lifecycle_badge(&mut tags, &spec);
    let import_tag = tags
        .iter()
        .find(|t| t.starts_with("@importFrom lifecycle"))
        .expect("should have @importFrom lifecycle tag");
    assert!(import_tag.contains("badge"));
    assert!(import_tag.contains("signal_stage"));
}

#[test]
fn test_inject_lifecycle_imports_stable_no_import() {
    let spec = LifecycleSpec::new(LifecycleStage::Stable);
    let mut tags = vec!["@title My function".to_string()];
    inject_lifecycle_badge(&mut tags, &spec);
    // Stable stage should not add any @importFrom
    assert!(!tags.iter().any(|t| t.starts_with("@importFrom")));
}

#[test]
fn test_inject_lifecycle_imports_no_duplicates() {
    let spec = LifecycleSpec::new(LifecycleStage::Deprecated);
    let mut tags = vec![
        "@title My function".to_string(),
        "@importFrom lifecycle deprecate_warn badge".to_string(),
    ];
    inject_lifecycle_badge(&mut tags, &spec);
    // Should not add a duplicate @importFrom tag
    let import_count = tags
        .iter()
        .filter(|t| t.starts_with("@importFrom lifecycle"))
        .count();
    assert_eq!(import_count, 1);
}

#[test]
fn test_collect_lifecycle_imports_mixed_methods() {
    let specs = [
        LifecycleSpec::new(LifecycleStage::Deprecated),
        LifecycleSpec::new(LifecycleStage::Experimental),
        LifecycleSpec::new(LifecycleStage::Stable),
    ];
    let result = collect_lifecycle_imports(specs.iter());
    let import = result.expect("should produce import tag");
    // BTreeSet gives sorted order: badge, deprecate_warn, signal_stage
    assert_eq!(
        import,
        "@importFrom lifecycle badge deprecate_warn signal_stage"
    );
}

#[test]
fn test_collect_lifecycle_imports_no_lifecycle() {
    let specs: Vec<LifecycleSpec> = vec![];
    let result = collect_lifecycle_imports(specs.iter());
    assert!(result.is_none());
}

#[test]
fn test_collect_lifecycle_imports_only_stable() {
    let specs = [LifecycleSpec::new(LifecycleStage::Stable)];
    let result = collect_lifecycle_imports(specs.iter());
    assert!(result.is_none());
}
