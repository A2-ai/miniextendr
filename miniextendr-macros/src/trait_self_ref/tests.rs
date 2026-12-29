use super::*;

#[test]
fn native_preflight_preserves_argument_positions_around_self_references() {
    let types: [syn::Type; 3] = [
        syn::parse_quote!(&Self),
        syn::parse_quote!((&mut i32, &i32)),
        syn::parse_quote!(&mut Self),
    ];
    let argv = format_ident!("argv");
    let output = native_borrow_checks(
        types
            .iter()
            .enumerate()
            .map(|(i, ty)| (i, format!("arg{i}"), ty, false)),
        &argv,
        None,
    );
    let expected = quote! { <(&mut i32, &i32) as ::miniextendr_api::TryFromSexp>::NATIVE_BORROW };
    let output = output.to_string();
    assert!(output.contains(&expected.to_string()));
    // The argument converts through its own `TryFromSexp`, so the check may
    // prepare it (#1504): its slot is read inside the check's `unsafe`.
    assert!(output.contains(&quote! { (unsafe { *argv.add(1usize) }, "arg1") }.to_string()));
    assert!(output.contains("__mx_prepared_1"));
    assert!(output.contains("select_one"));
    assert!(output.contains("assert_one"));
    assert!(!output.contains("arg0"));
    assert!(!output.contains("arg2"));
    assert!(native_borrow_checks([(0, "other".into(), &types[0], false)], &argv, None).is_empty());
}

/// The dots and a borrowed external value convert nothing, so the alias
/// preflight skips them; a `coerce` reference converts and is checked
/// (#2134).
#[test]
fn native_preflight_skips_dots_and_external_values() {
    let dots: syn::Type = syn::parse_quote!(&Dots);
    let other: syn::Type = syn::parse_quote!(&mut Counter);
    let argv = format_ident!("argv");
    assert!(
        native_borrow_checks(
            [
                (0, "dots".into(), &dots, false),
                (1, "other".into(), &other, false)
            ],
            &argv,
            None,
        )
        .is_empty()
    );
    let output =
        native_borrow_checks([(0, "values".into(), &other, true)], &argv, None).to_string();
    assert!(
        output.contains("< & mut Counter as :: miniextendr_api :: TryFromSexp > :: NATIVE_BORROW"),
        "{output}"
    );
}

/// How a shim reads each kind of argument (#2134): the dots from their
/// list, an external value as its object's handle (through the witness of a
/// copied signature), `&Self` and `coerce` references as before.
#[test]
fn shim_arguments_by_kind() {
    let argv = format_ident!("argv");
    let impl_ty = format_ident!("Host");
    let read = |ty: syn::Type, target: Option<&syn::Ident>, convert: bool| {
        argument(
            &format_ident!("x"),
            "x",
            &ty,
            &impl_ty,
            0,
            &argv,
            target,
            convert,
        )
        .to_string()
    };
    let dots = read(syn::parse_quote!(&Dots), None, false);
    assert!(
        dots.contains("let __mx_dots_x = :: miniextendr_api :: dots :: Dots { inner : unsafe { * argv . add (0usize) } } ; let x = & __mx_dots_x ;"),
        "{dots}"
    );
    let external = read(syn::parse_quote!(&mut Counter), None, false);
    assert!(external.contains("let mut __mx_ptr_x"), "{external}");
    assert!(
        external.contains("__mx_external_arg :: < Counter > (unsafe { * argv . add (0usize) })"),
        "{external}"
    );
    assert!(external.contains("conversion_error_class"), "{external}");
    let target = format_ident!("__mx_type_x");
    let inherited = read(syn::parse_quote!(Option<&Counter>), Some(&target), false);
    assert!(
        inherited
            .contains("__mx_type_x . optional_external_handle (unsafe { * argv . add (0usize) })"),
        "{inherited}"
    );
    let own = read(syn::parse_quote!(&Self), None, false);
    assert!(own.contains("ExternalPtr < Host >"), "{own}");
    let converted = read(syn::parse_quote!(&Values), None, true);
    assert!(converted.contains("try_from_root"), "{converted}");
    let nullable = read(syn::parse_quote!(Nullable<&Values>), Some(&target), true);
    assert!(nullable.contains("__mx_type_x . rooted ("), "{nullable}");
}

/// The borrow names `T` unless a witness inferred the handle's type.
#[test]
fn external_borrows_name_or_infer_the_value() {
    let impl_ty = format_ident!("Host");
    let ty: syn::Type = syn::parse_quote!(&Self);
    assert!(external_borrow(&format_ident!("x"), &ty, false, &impl_ty, false).is_empty());
    let ty: syn::Type = syn::parse_quote!(Option<&Self>);
    let named = external_borrow(&format_ident!("x"), &ty, false, &impl_ty, false).to_string();
    assert!(named.contains("__mx_borrow :: < Host >"), "{named}");
    let ty: syn::Type = syn::parse_quote!(&mut Counter);
    let inferred = external_borrow(&format_ident!("x"), &ty, false, &impl_ty, true).to_string();
    assert!(
        inferred.contains("__mx_borrow_mut (& mut __mx_ptr_x)"),
        "{inferred}"
    );
    assert!(!inferred.contains("::<"), "{inferred}");
    assert!(external_borrow(&format_ident!("x"), &ty, true, &impl_ty, false).is_empty());
}

#[test]
fn shared_pairs_need_no_guard_but_every_mutable_pair_does() {
    let handles = vec![
        (format_ident!("left"), false, "left".into()),
        (format_ident!("r#type"), false, "type".into()),
    ];
    assert!(
        alias_checks(
            &quote!(Counter),
            &handles,
            Some((quote!(data.cast_const()), false))
        )
        .is_empty()
    );
    let output = alias_checks(
        &quote!(Counter),
        &handles,
        Some((quote!(data.cast_const()), true)),
    )
    .to_string();
    assert_eq!(output.matches(":: core :: assert !").count(), 2);
    assert!(output.contains("'self' and 'left'"));
    assert!(output.contains("'self' and 'type'"));
    let mut handles = handles;
    handles[1].1 = true;
    let output = alias_checks(
        &quote!(Counter),
        &handles,
        Some((quote!(data.cast_const()), true)),
    )
    .to_string();
    assert_eq!(output.matches(":: core :: assert !").count(), 3);
    assert!(output.contains("'left' and 'type'"));
}

#[test]
fn self_arguments_hold_their_borrow_for_the_shim() {
    let output = borrow(&format_ident!("r#type"), true).to_string();
    assert!(output.contains("__extptr_type . borrow_mut ()"), "{output}");
    assert!(
        output.contains("let r#type = & mut * __mx_guard_type"),
        "{output}"
    );
    let output = borrow(&format_ident!("other"), false).to_string();
    assert!(output.contains("__extptr_other . borrow ()"), "{output}");
    assert!(
        output.contains("let other = & * __mx_guard_other"),
        "{output}"
    );
}
