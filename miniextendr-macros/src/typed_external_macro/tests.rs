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
fn explicit_registration_names_the_instantiation_and_keeps_its_impl() {
    let ty = syn::parse_quote!(std::vec::Vec<model::Row>);
    assert_eq!(type_display(&ty), "std::vec::Vec<model::Row>");
    let tokens = register_external_snapshot(&ty).to_string();
    assert!(tokens.contains("MX_ALTREP_REGISTRATIONS"));
    assert!(tokens.contains("SnapshotProbe"));
    assert!(!tokens.contains("impl "));
}
