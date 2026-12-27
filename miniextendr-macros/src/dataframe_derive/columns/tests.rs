use super::*;

#[test]
fn projection_keeps_the_users_struct_and_consumes_only_field_options() {
    let item = syn::parse_quote! {
        #[derive(Default)]
        pub struct Doses {
            /// Administered dose.
            #[dataframe(rename = "dose.mg")]
            pub(crate) dose: Option<RVector<Option<f64>>>,
        }
    };
    let file: syn::File = syn::parse2(expand(item, true).unwrap()).unwrap();
    let syn::Item::Struct(item) = &file.items[0] else {
        panic!("expected a struct")
    };
    assert!(item.attrs[0].path().is_ident("derive"));
    let dose = item.fields.iter().next().unwrap();
    assert!(matches!(dose.vis, syn::Visibility::Restricted(_)));
    assert_eq!(dose.attrs.len(), 1);
    assert!(dose.attrs[0].path().is_ident("doc"));
}

#[test]
fn duplicate_r_labels_are_rejected_after_renaming() {
    let item = syn::parse_quote! {
        struct Bad { r#type: RVector<String>, #[dataframe(rename = "type")] kind: RVector<i32> }
    };
    assert_eq!(
        expand(item, false).unwrap_err().to_string(),
        "duplicate column `type`"
    );
}

#[test]
fn row_only_options_are_not_silently_ignored() {
    let item = syn::parse_quote! { struct Bad { #[dataframe(skip)] id: RVector<i32> } };
    assert!(
        expand(item, false)
            .unwrap_err()
            .to_string()
            .contains("only `rename`")
    );
}
