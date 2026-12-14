use super::*;

#[test]
fn test_type_spec_names() {
    assert_eq!(TypeSpec::Any.type_name(), "any");
    assert_eq!(TypeSpec::Numeric(None).type_name(), "numeric");
    assert_eq!(TypeSpec::Numeric(Some(4)).type_name(), "numeric(4)");
    assert_eq!(
        TypeSpec::Class("data.frame").type_name(),
        "class: data.frame"
    );
}

#[test]
fn test_typed_entry_constructors() {
    let req = TypedEntry::required("foo", TypeSpec::Integer(None));
    assert_eq!(req.name, "foo");
    assert!(!req.optional);

    let opt = TypedEntry::optional("bar", TypeSpec::Character(None));
    assert_eq!(opt.name, "bar");
    assert!(opt.optional);

    let any = TypedEntry::any("baz");
    assert_eq!(any.spec, TypeSpec::Any);
    assert!(!any.optional);
}

#[test]
fn test_sexptype_name() {
    assert_eq!(sexptype_name(SEXPTYPE::REALSXP), "numeric");
    assert_eq!(sexptype_name(SEXPTYPE::INTSXP), "integer");
    assert_eq!(sexptype_name(SEXPTYPE::STRSXP), "character");
    assert_eq!(sexptype_name(SEXPTYPE::VECSXP), "list");
}

#[test]
fn the_macro_reuses_one_static_spec_per_invocation() {
    fn spec() -> &'static TypedListSpec<'static> {
        crate::typed_list!(@exact; x => numeric(4), model? => "lm")
    }
    let first = spec();
    assert!(std::ptr::eq(first, spec()));
    assert!(!first.allow_extra);
    assert_eq!(first.entries[0].spec, TypeSpec::Numeric(Some(4)));
    assert_eq!(first.entries[1].spec, TypeSpec::Class("lm"));
    assert!(first.entries[1].optional);

    let other = crate::typed_list!(x);
    assert!(other.allow_extra);
    assert_eq!(other.entries[0].spec, TypeSpec::Any);
}

#[cfg(not(miri))]
#[test]
fn validation_borrows_local_and_static_specs() {
    use crate::{OwnedProtect, dataframe::DataFrame, dots::Dots, r_eval_str_global};

    crate::tests::with_r_thread(|| unsafe {
        let root = OwnedProtect::new(r_eval_str_global("data.frame(x = 1L, y = 2)").unwrap());
        let dots = Dots { inner: root.get() };
        let frame = DataFrame::try_from_sexp(root.get()).unwrap();
        let spec = crate::typed_list!(x => integer(1), z?);
        assert!(std::ptr::eq(dots.typed(spec).unwrap().spec(), spec));
        assert!(std::ptr::eq(frame.validate(spec).unwrap().spec(), spec));

        let mut entries = vec![TypedEntry::any("x")];
        let strict = TypedListSpec::strict(&entries);
        assert!(matches!(
            dots.typed(&strict),
            Err(TypedListError::ExtraFields { names }) if names == ["y"]
        ));
        entries.push(TypedEntry::required("y", TypeSpec::Numeric(Some(1))));
        let local = TypedListSpec::new(&entries);
        let checked = dots.typed(&local).unwrap();
        assert!(std::ptr::eq(checked.spec(), &local));
        assert!(std::ptr::eq(checked.spec().entries, entries.as_slice()));
        assert_eq!(checked.get::<i32>("x").unwrap(), 1);
        assert!(matches!(
            dots.typed(crate::typed_list!(absent)),
            Err(TypedListError::Missing { name }) if name == "absent"
        ));
    });
}
