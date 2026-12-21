use super::*;

#[test]
fn simple_factor_choice_docs_follow_the_levels() {
    let input: DeriveInput = syn::parse_quote! {
        #[r_factor(rename_all = "lower")]
        enum Level {
            /// An initial severity.
            Low,
            High,
        }
    };
    let code = derive_r_factor(input).unwrap().to_string();
    assert!(code.contains(r#"("low" , "An initial severity.")"#));
}

#[test]
fn test_interaction_levels_generation() {
    let input: DeriveInput = syn::parse_quote! {
        #[r_factor(interaction = ["Small", "Large"])]
        enum ColorSize {
            Red(Size),
            Green(Size),
            Blue(Size),
        }
    };

    let result = derive_r_factor(input).unwrap();
    let code = result.to_string();

    // Check that combined levels are generated
    assert!(code.contains("Red.Small"));
    assert!(code.contains("Red.Large"));
    assert!(code.contains("Green.Small"));
    assert!(code.contains("Green.Large"));
    assert!(code.contains("Blue.Small"));
    assert!(code.contains("Blue.Large"));

    // Check that const assertion is generated for level validation
    assert!(code.contains("const _ : () ="));
    assert!(code.contains("ACTUAL"));
    assert!(code.contains("EXPECTED"));
    assert!(code.contains("inner type level count mismatch"));
}

#[test]
fn test_interaction_custom_separator() {
    let input: DeriveInput = syn::parse_quote! {
        #[r_factor(interaction = ["X", "Y"], sep = "_")]
        enum AB {
            A(Inner),
            B(Inner),
        }
    };

    let result = derive_r_factor(input).unwrap();
    let code = result.to_string();

    // Check custom separator
    assert!(code.contains("A_X"));
    assert!(code.contains("A_Y"));
    assert!(code.contains("B_X"));
    assert!(code.contains("B_Y"));
}

#[test]
fn test_interaction_with_rename() {
    let input: DeriveInput = syn::parse_quote! {
        #[r_factor(interaction = ["S", "L"], rename_all = "lower")]
        enum ColorSize {
            Red(Size),
            Green(Size),
        }
    };

    let result = derive_r_factor(input).unwrap();
    let code = result.to_string();

    // Check renamed outer levels
    assert!(code.contains("red.S"));
    assert!(code.contains("red.L"));
    assert!(code.contains("green.S"));
    assert!(code.contains("green.L"));
}

/// The two derives and the manual opt-in emit the same scalar conversions,
/// `MatchArg` hook and concrete element impls (#2365, #2367, #2370).
#[test]
fn factor_conversions_are_shared() {
    let simple: DeriveInput = syn::parse_quote! {
        enum Size { Small, Large }
    };
    let interaction: DeriveInput = syn::parse_quote! {
        #[r_factor(interaction = ["Small", "Large"])]
        enum ColorSize { Red(Size), Green(Size) }
    };
    let manual = syn::parse_quote! { impl miniextendr_api::MatchArg for bridge::Size {} };
    for expansion in [
        derive_r_factor(simple),
        derive_r_factor(interaction),
        as_factor(manual),
    ] {
        let code = expansion.unwrap().to_string();
        assert_eq!(code.matches("IntoR for").count(), 1, "{code}");
        assert_eq!(code.matches("TryFromSexp for").count(), 1, "{code}");
        assert!(code.contains("build_levels_sexp_cached"), "{code}");
        assert!(code.contains("fn __mx_vec_into_sexp"), "{code}");
        assert!(code.contains("FactorVec (values)"), "{code}");
        assert!(code.contains("TryFromSexpElement for"), "{code}");
        assert!(code.contains("IntoRNewtype for"), "{code}");
        assert!(code.contains("IntoROptionElement for"), "{code}");
        assert!(code.contains("ArrayElement for"), "{code}");
        assert!(code.contains("FactorValue < Self >"), "{code}");
    }
}

#[test]
fn manual_conversions_go_on_the_match_arg_impl() {
    for input in [
        syn::parse_quote! { impl Size {} },
        syn::parse_quote! { impl RFactor for Size {} },
    ] {
        let err = as_factor(input).unwrap_err().to_string();
        assert!(
            err.contains("put `#[as_factor]` on `impl MatchArg for T`"),
            "{err}"
        );
    }
}
