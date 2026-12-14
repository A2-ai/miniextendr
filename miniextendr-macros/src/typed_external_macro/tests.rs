use super::*;

#[test]
fn same_site_registrations_include_the_concrete_type_in_the_symbol() {
    // All tokens have the same synthetic span, as can happen in another macro.
    let first = syn::parse_quote!(Packet<i32>);
    let second = syn::parse_quote!(Packet<String>);
    let symbol = crate::naming::snapshot_reg_fn_ident;
    assert_ne!(symbol(&first), symbol(&second));
}

#[test]
fn qualified_impl_keeps_the_existing_display_and_id() {
    let generated = impl_typed_external(quote::quote!(m::W<T>))
        .expect("concrete type")
        .to_string();
    assert!(generated.contains(r#"b"m :: W<T>\0""#));
    // Both TYPE_NAME and the last part of TYPE_ID_CSTR use this spelling.
    assert_eq!(generated.matches(r#""m :: W<T>""#).count(), 2);
}

#[test]
fn explicit_registration_names_the_instantiation_and_keeps_its_impl() {
    let ty = syn::parse_quote!(std::vec::Vec<model::Row>);
    let tokens = register_external_snapshot(&ty).to_string();
    assert!(tokens.contains("std::vec::Vec<model::Row>"));
    assert!(tokens.contains("MX_ALTREP_REGISTRATIONS"));
    assert!(tokens.contains("SnapshotProbe"));
    assert!(!tokens.contains("impl "));
}
