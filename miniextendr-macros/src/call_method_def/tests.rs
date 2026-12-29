use super::call_method_def_value;

#[test]
fn registers_the_linker_symbol_with_the_given_arity() {
    let c_ident: syn::Ident = syn::parse_quote!(C_Engine__set_rate);
    let code = call_method_def_value(&c_ident, 3).to_string();
    assert!(
        code.contains(r#"name : c"C_Engine__set_rate" . as_ptr ()"#),
        "{code}"
    );
    assert!(code.contains("numArgs : 3"), "{code}");
    // The transmute names the arity in its source type, so a wrapper with
    // another parameter count fails to compile instead of registering.
    assert!(
        code.contains(
            "fn (:: miniextendr_api :: SEXP , :: miniextendr_api :: SEXP , :: miniextendr_api :: SEXP) -> :: miniextendr_api :: SEXP"
        ),
        "{code}"
    );
    assert!(!code.contains("distributed_slice"));
}
