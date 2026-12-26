use super::*;

fn lit(text: &str) -> LitStr {
    LitStr::new(text, Span::call_site())
}

fn written(kind: Option<(VctrsKind, &str)>, base: Option<&str>, ptype: Option<&str>) -> Written {
    Written {
        kind: kind.map(|(kind, text)| (kind, "kind", lit(text))),
        base: base.map(lit),
        ptype: ptype.map(lit),
    }
}

/// What the options resolve to for the payload described by `words`.
fn resolve(written: &Written, words: &str) -> Result<Shape, String> {
    let payload = Payload::all()
        .into_iter()
        .find(|payload| payload.words == words)
        .unwrap_or_else(|| panic!("no payload is {words}"));
    written
        .resolve(&payload, "the field `x`")
        .map_err(|(_, message)| message)
}

fn shape(kind: VctrsKind, base: Option<&str>, ptype: Option<&str>) -> Shape {
    Shape {
        kind,
        base: base.map(str::to_string),
        ptype: ptype.map(str::to_string),
    }
}

#[test]
fn the_type_fills_in_what_the_attribute_leaves_out() {
    let nothing = Written::default();
    assert_eq!(
        resolve(&nothing, "an integer vector"),
        Ok(shape(VctrsKind::Vctr, Some("integer"), None))
    );
    assert_eq!(
        resolve(&nothing, "a complex vector"),
        Ok(shape(VctrsKind::Vctr, Some("complex"), None))
    );
    assert_eq!(
        resolve(&nothing, "a list of character vectors"),
        Ok(shape(VctrsKind::ListOf, None, Some("character()")))
    );
    assert_eq!(
        resolve(&nothing, "a list of lists"),
        Ok(shape(VctrsKind::ListOf, None, Some("list()")))
    );
    assert_eq!(
        resolve(&nothing, "a record"),
        Ok(shape(VctrsKind::Rcrd, None, None))
    );
}

/// What agrees resolves to what the attribute alone means, spelled as written.
#[test]
fn an_agreeing_attribute_keeps_its_spelling() {
    assert_eq!(
        resolve(&written(None, Some("numeric"), None), "a double vector"),
        Ok(shape(VctrsKind::Vctr, Some("numeric"), None))
    );
    let list = written(
        Some((VctrsKind::ListOf, "listof")),
        None,
        Some("integer(0)"),
    );
    assert_eq!(
        resolve(&list, "a list of integer vectors"),
        Ok(shape(VctrsKind::ListOf, None, Some("integer(0)")))
    );
    // An expression that isn't an empty vector may be right for any element.
    let dates = written(None, None, Some("vctrs::new_date()"));
    assert_eq!(
        resolve(&dates, "a list of double vectors"),
        Ok(shape(VctrsKind::ListOf, None, Some("vctrs::new_date()")))
    );
}

/// All three kinds are lists in R, so the attribute may choose among them.
#[test]
fn a_list_payload_takes_any_kind() {
    let vctr = written(Some((VctrsKind::Vctr, "vctr")), None, None);
    let record = written(Some((VctrsKind::Rcrd, "rcrd")), None, None);
    for words in ["a list of integer vectors", "a record"] {
        assert_eq!(
            resolve(&vctr, words),
            Ok(shape(VctrsKind::Vctr, Some("list"), None))
        );
        assert_eq!(
            resolve(&record, words),
            Ok(shape(VctrsKind::Rcrd, None, None))
        );
    }
    // `base` alone means a vctr, for a list too.
    assert_eq!(
        resolve(
            &written(None, Some("list"), None),
            "a list of integer vectors"
        ),
        Ok(shape(VctrsKind::Vctr, Some("list"), None))
    );
}

#[test]
fn a_contradiction_names_the_option_and_the_payload() {
    let message = resolve(&written(None, Some("double"), None), "an integer vector").unwrap_err();
    assert_eq!(
        message,
        "`base = \"double\"` contradicts the type of the field `x`: it is an integer vector in R. \
         Without `base`, the type decides"
    );
    for (options, words) in [
        (
            written(Some((VctrsKind::ListOf, "list_of")), None, None),
            "an integer vector",
        ),
        (
            written(Some((VctrsKind::Rcrd, "rcrd")), None, None),
            "a raw vector",
        ),
        (written(None, Some("interger"), None), "an integer vector"),
        (written(None, Some("double"), None), "a record"),
        (
            written(None, None, Some("numeric()")),
            "a list of integer vectors",
        ),
    ] {
        let message = resolve(&options, words).unwrap_err();
        assert!(message.contains("contradicts"), "{message}");
        assert!(message.contains(words), "{message}");
    }
    let message = resolve(&written(None, None, Some("integer()")), "an integer vector");
    assert!(message.unwrap_err().contains("a list_of's elements"));
}

#[test]
fn a_list_of_needs_a_prototype_from_somewhere() {
    let list = written(Some((VctrsKind::ListOf, "list_of")), None, None);
    assert!(!list.is_complete());
    let message = resolve(&list, "a list of records").unwrap_err();
    assert!(message.contains("needs `ptype = \"...\"`"), "{message}");
    let list = written(Some((VctrsKind::ListOf, "list_of")), None, Some("point()"));
    assert!(list.is_complete());
    assert!(resolve(&list, "a list of records").is_ok());
}

#[test]
fn an_attribute_that_says_everything_is_only_checked() {
    assert!(written(None, Some("double"), None).is_complete());
    assert!(written(Some((VctrsKind::Rcrd, "rcrd")), None, None).is_complete());
    assert!(!Written::default().is_complete());
    assert!(!written(Some((VctrsKind::Vctr, "vctr")), None, None).is_complete());
    assert!(!written(None, None, Some("integer()")).is_complete());
}

/// Every payload is either refused by the check or has a rendering, and the
/// match over the renderings is exhaustive without an unreachable arm.
#[test]
fn renderings_and_conflicts_cover_every_payload() {
    for options in [
        Written::default(),
        written(Some((VctrsKind::Vctr, "vctr")), None, None),
        written(Some((VctrsKind::ListOf, "list_of")), None, None),
        written(None, None, Some("integer()")),
    ] {
        let all = Payload::all().len();
        let renderings = options.renderings(|shape| shape);
        let conflicts = options.conflicts("x").to_string().matches("panic").count();
        assert_eq!(renderings.len() + conflicts, all);
        let picked = pick(&renderings, |_| quote!(0)).unwrap().to_string();
        assert_eq!(
            picked.contains("_ => :: core :: unreachable"),
            conflicts > 0
        );
    }
    assert!(pick::<Shape>(&[], |_| quote!(0)).is_none());
}
