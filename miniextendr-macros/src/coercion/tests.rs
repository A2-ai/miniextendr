use super::*;
use crate::miniextendr_impl::ClassSystem;

/// `#[miniextendr(<options>)] #[doc]* impl <trait> for Person { ... }`, as the
/// trait's hidden macro passes it on.
fn trait_form(
    trait_name: &str,
    options: TokenStream,
    implementation: TokenStream,
) -> syn::Result<TokenStream> {
    let trait_name = syn::Ident::new(trait_name, Span::call_site());
    expand(syn::parse2(quote::quote! {
        #trait_name { #options } { #implementation }
    })?)
}

/// The string literals with R functions in an expansion.
fn r_functions(tokens: TokenStream) -> Vec<String> {
    tokens
        .into_iter()
        .flat_map(|token| match token {
            proc_macro2::TokenTree::Group(group) => r_functions(group.stream()),
            proc_macro2::TokenTree::Literal(literal) => {
                match syn::parse2(proc_macro2::TokenTree::Literal(literal).into()) {
                    Ok(syn::Lit::Str(text)) if text.value().contains("<- function(") => {
                        vec![text.value()]
                    }
                    _ => Vec::new(),
                }
            }
            _ => Vec::new(),
        })
        .collect()
}

/// The attribute form: an impl block of a class, and its coercion methods as
/// the class block registers them.
fn attribute_form(options: &str, implementation: TokenStream) -> (ParsedImpl, String) {
    let parsed = ParsedImpl::parse(
        syn::parse_str(options).unwrap(),
        syn::parse2(implementation).unwrap(),
    )
    .unwrap();
    let formals = crate::r_shadowing::formal_names(
        parsed.methods.iter().map(|m| (&m.sig.inputs, m.formals())),
    );
    let text = crate::r_wrapper_raw_literal(
        &crate::miniextendr_impl::generate_as_coercion_methods(&parsed),
        &formals,
    );
    let text: syn::LitStr = syn::parse2(quote::quote!(#text)).unwrap();
    (parsed, text.value())
}

const SYSTEMS: [ClassSystem; 5] = [
    ClassSystem::Env,
    ClassSystem::R6,
    ClassSystem::S3,
    ClassSystem::S4,
    ClassSystem::S7,
];

/// Both forms write the same R text for every target, class system and class
/// setting, but for the name of the `.Call` routine.
#[test]
fn both_forms_write_the_same_r_text() {
    for target in TARGETS {
        let method = syn::Ident::new(target.method, Span::call_site());
        let trait_name = syn::Ident::new(target.trait_name, Span::call_site());
        let name = target.name;
        let trait_impl = |docs: TokenStream| {
            trait_form(
                target.trait_name,
                TokenStream::new(),
                quote::quote! {
                    #docs
                    impl #trait_name for Person {
                        /// The person, converted.
                        ///
                        /// @return Something.
                        #[miniextendr(lifecycle = "deprecated", r_entry = "force(x)")]
                        fn #method(&self) -> Result<String, RCoerceError> { unimplemented!() }
                    }
                },
            )
            .unwrap()
        };
        let forms = r_functions(trait_impl(TokenStream::new()));
        let [documented, undocumented, local] = forms.as_slice() else {
            panic!("three renderings, got {forms:#?}");
        };
        for system in SYSTEMS {
            for (class_docs, class_options, trait_text) in [
                (quote::quote!(), "", documented),
                (quote::quote!(#[doc = " @noRd"]), "", undocumented),
                (quote::quote!(), ", noexport", local),
                (quote::quote!(), ", internal", documented),
            ] {
                let (_, attribute) = attribute_form(
                    &format!("{}{class_options}", system.to_ident()),
                    quote::quote! {
                        #class_docs
                        impl Person {
                            /// The person, converted.
                            ///
                            /// @return Something.
                            #[miniextendr(as = #name, lifecycle = "deprecated", r_entry = "force(x)")]
                            pub fn #method(&self) -> Result<String, RCoerceError> { unimplemented!() }
                        }
                    },
                );
                // What the wrapper writer does for the class.
                let resolved: Vec<&str> = trait_text
                    .split('\n')
                    .filter_map(|line| match line.strip_prefix(S7_LINE_PREFIX) {
                        Some(line) => (system == ClassSystem::S7).then_some(line),
                        None => Some(line),
                    })
                    .collect();
                let resolved = resolved.join("\n").replace(CLASS, "Person").replace(
                    &format!("Person__{trait_name}__{method}"),
                    &format!("Person__{method}"),
                );
                assert_eq!(resolved, attribute, "{name}, {system:?}{class_options}");
            }
        }
    }
}

/// `noexport` and `@noRd` on the impl hold whatever the class says.
#[test]
fn the_impl_can_hide_its_own_method() {
    let implementation = quote::quote! {
        impl RCoerceList for Person {
            /// All fields.
            fn as_list(&self) -> Result<List, RCoerceError> { unimplemented!() }
        }
    };
    let local = r_functions(
        trait_form(
            "RCoerceList",
            quote::quote!(noexport),
            implementation.clone(),
        )
        .unwrap(),
    );
    assert_eq!(local.len(), 3);
    // roxygen2 reports an unregistered S3 method that doesn't say so itself.
    let unregistered = |text: &str| {
        text.contains("\n#' @exportS3Method NULL\nas.list.") && text.matches("#'").count() == 1
    };
    assert!(local.iter().all(|text| unregistered(text)), "{local:#?}");

    let no_rd = r_functions(
        trait_form(
            "RCoerceList",
            TokenStream::new(),
            quote::quote!(#[doc = " @noRd"] #implementation),
        )
        .unwrap(),
    );
    for text in &no_rd[..2] {
        assert!(text.contains("#' @noRd\n#' @method as.list"), "{text}");
        assert!(!text.contains("All fields"), "{text}");
    }
    assert!(unregistered(&no_rd[2]), "{}", no_rd[2]);
}

/// A generic outside base registers when its package loads: a bare
/// `S3method(as_tibble, Person)` stops the package from loading.
#[test]
fn generics_outside_base_register_lazily() {
    for (name, registration) in [
        ("tibble", "@exportS3Method tibble::as_tibble Person"),
        (
            "data.table",
            "@exportS3Method data.table::as.data.table Person",
        ),
        ("ts", "@exportS3Method stats::as.ts Person"),
        ("array", "@method as.array Person\n#' @export"),
    ] {
        let (_, text) = attribute_form(
            "s3",
            quote::quote! {
                impl Person {
                    #[miniextendr(as = #name)]
                    pub fn convert(&self) -> List { unimplemented!() }
                }
            },
        );
        assert!(text.contains(&format!("#' {registration}\n")), "{text}");
        assert_eq!(text.matches("#' @export").count(), 1, "{text}");
    }
}

/// S7 puts the R package into the class attribute, `pkg::Person`, so the
/// method is registered under that name too. No other class system needs it.
#[test]
fn s7_registers_under_the_qualified_class_name() {
    for system in SYSTEMS {
        let (_, text) = attribute_form(
            &format!("{}, class = \"person\"", system.to_ident()),
            quote::quote! {
                impl Person {
                    #[miniextendr(as = "numeric")]
                    pub fn age(&self) -> f64 { unimplemented!() }
                    #[miniextendr(as = "tibble")]
                    pub fn row(&self) -> List { unimplemented!() }
                }
            },
        );
        let lines: Vec<&str> = text
            .lines()
            .filter(|l| l.contains("@evalNamespace"))
            .collect();
        if system != ClassSystem::S7 {
            assert!(lines.is_empty(), "{lines:#?}");
            continue;
        }
        assert_eq!(
            lines,
            [
                "#' @evalNamespace if (base::exists(\"person\", inherits = FALSE)) \
                 base::sprintf('S3method(as.double, \"%s::%s\", as.double.person)', \
                 person@package, person@name) else base::character()",
                "#' @evalNamespace if (base::exists(\"person\", inherits = FALSE)) \
                 base::sprintf('S3method(tibble::as_tibble, \"%s::%s\", as_tibble.person)', \
                 person@package, person@name) else base::character()",
            ]
        );
    }
}

/// The class decides what the impl can't know, so options about the class are
/// refused with the spelling to use.
#[test]
fn options_of_the_class_are_refused() {
    for (options, name) in [
        (quote::quote!(r6), "r6"),
        (quote::quote!(s7(parent = "Base")), "s7"),
        (quote::quote!(class = "person"), "class"),
        (quote::quote!(internal), "internal"),
        (quote::quote!(strict, blanket), "blanket"),
        (quote::quote!(no_preconditions), "no_preconditions"),
    ] {
        let error = trait_form(
            "RCoerceCharacter",
            options,
            quote::quote! {
                impl RCoerceCharacter for Person {
                    fn as_character(&self) -> Result<String, RCoerceError> { unimplemented!() }
                }
            },
        )
        .unwrap_err()
        .to_string();
        assert!(
            error.starts_with(&format!("`{name}` cannot be set")),
            "{error}"
        );
        assert!(
            error.contains("`#[miniextendr] impl RCoerceCharacter for Person`"),
            "{error}"
        );
    }
}

/// `call = none` and `strict` reach the method, as from a class's impl block.
#[test]
fn options_of_the_method_apply() {
    let tokens = trait_form(
        "RCoerceNumeric",
        quote::quote!(strict, call = none),
        quote::quote! {
            impl RCoerceNumeric for Person {
                fn as_numeric(&self) -> Result<i64, RCoerceError> { unimplemented!() }
            }
        },
    )
    .unwrap();
    assert!(
        tokens.to_string().contains("strict :: checked_"),
        "{tokens}"
    );
    let text = r_functions(tokens);
    assert!(text[0].contains(".call = FALSE"), "{}", text[0]);
}

/// A signature the trait doesn't have is left to rustc, without a wrapper
/// that would add errors of its own.
#[test]
fn a_foreign_signature_gets_no_wrapper() {
    for item in [
        quote::quote!(
            fn as_list(&mut self) -> Result<List, RCoerceError> {
                unimplemented!()
            }
        ),
        quote::quote!(
            fn as_list() -> Result<List, RCoerceError> {
                unimplemented!()
            }
        ),
        quote::quote!(
            fn to_list(&self) -> Result<List, RCoerceError> {
                unimplemented!()
            }
        ),
        TokenStream::new(),
    ] {
        let tokens = trait_form(
            "RCoerceList",
            TokenStream::new(),
            quote::quote!(impl RCoerceList for Person { #item }),
        )
        .unwrap();
        assert!(r_functions(tokens.clone()).is_empty(), "{tokens}");
        assert!(tokens.to_string().contains("impl RCoerceList for Person"));
    }
}

/// The wrapper finds a type written with a path, which the impl's module does
/// not import, and calls the trait's method, not an ordinary one of that name.
#[test]
fn the_wrapper_reaches_the_type_and_the_trait() {
    let tokens = trait_form(
        "RCoerceList",
        TokenStream::new(),
        quote::quote! {
            impl RCoerceList for super::people::Person {
                fn as_list(&self) -> Result<List, RCoerceError> { unimplemented!() }
            }
        },
    )
    .unwrap()
    .to_string();
    assert!(
        tokens.contains("use super :: people :: Person as Person ;"),
        "{tokens}"
    );
    assert!(
        tokens.contains("< Person as :: miniextendr_api :: r_coerce :: RCoerceList > :: as_list"),
        "{tokens}"
    );
    assert!(tokens.contains("Person__RCoerceList__as_list"), "{tokens}");
}

/// A return type behind an alias is still the trait's `Result`: its `Err` is
/// an R error, not a list.
#[test]
fn an_aliased_result_raises_its_error() {
    let expansion = |output: TokenStream| {
        trait_form(
            "RCoerceList",
            TokenStream::new(),
            quote::quote! {
                impl RCoerceList for Person {
                    fn as_list(&self) -> #output { unimplemented!() }
                }
            },
        )
        .unwrap()
        .to_string()
    };
    let spelled = expansion(quote::quote!(Result<List, RCoerceError>));
    let aliased = expansion(quote::quote!(Converted));
    assert!(spelled.contains("into_r_err_parts") || spelled.contains("result_err"));
    assert_eq!(
        spelled.matches("result_err").count(),
        aliased.matches("result_err").count()
    );
}

/// The attribute implements the trait for every plain `Result<T,
/// RCoerceError>`, and leaves out what the trait can't express.
#[test]
fn the_attribute_implements_the_trait_where_it_can() {
    let (parsed, text) = attribute_form(
        "s3",
        quote::quote! {
            impl Person {
                #[miniextendr(as = "character")]
                pub fn text(&self) -> Result<String, RCoerceError> { unimplemented!() }
                #[miniextendr(as = "logical")]
                pub fn any(&self) -> Result<miniextendr_api::SEXP, r_coerce::RCoerceError> { unimplemented!() }
                #[miniextendr(as = "tibble")]
                pub fn frame(&self) -> Result<List, RCoerceError> { unimplemented!() }
                #[miniextendr(as = "raw")]
                pub fn bytes<'a>(&'a self) -> Result<&'a [u8], RCoerceError> { unimplemented!() }

                #[miniextendr(as = "list")]
                pub fn plain(&self) -> List { unimplemented!() }
                #[miniextendr(as = "integer")]
                pub fn other_error(&self) -> Result<SEXP, String> { unimplemented!() }
                #[miniextendr(as = "data.frame")]
                pub fn with_argument(&self, wide: bool) -> Result<List, RCoerceError> { unimplemented!() }
                #[miniextendr(as = "vector")]
                pub fn itself(&self) -> Result<Self, RCoerceError> { unimplemented!() }
                #[miniextendr(as = "array")]
                pub fn many(&self) -> Result<Vec<Self>, RCoerceError> { unimplemented!() }
                #[miniextendr(as = "matrix", serialize)]
                pub fn serialized(&self) -> Result<Rows, RCoerceError> { unimplemented!() }
                #[miniextendr(as = "double")]
                pub fn quiet(&self) -> Invisible<Result<f64, RCoerceError>> { unimplemented!() }
                #[miniextendr(as = "complex")]
                pub fn grows(&mut self) -> Result<SEXP, RCoerceError> { unimplemented!() }
            }
        },
    );
    let impls = attribute_trait_impls(&parsed).to_string();
    let implemented: Vec<&str> = impls
        .split(":: r_coerce :: ")
        .filter_map(|rest| {
            rest.strip_suffix("")
                .and_then(|r| r.split_once(" for Person"))
        })
        .map(|(name, _)| name)
        .collect();
    assert_eq!(
        implemented,
        [
            "RCoerceCharacter",
            "RCoerceLogical",
            "RCoerceTibble",
            "RCoerceRaw",
            "RCoerceNumeric"
        ],
        "{impls}"
    );
    assert!(
        impls.contains("ReturnMarker :: __mx_into_value"),
        "the marker stays on the value: {impls}"
    );
    assert!(
        impls.contains("Result < impl :: miniextendr_api :: IntoR ,"),
        "{impls}"
    );
    // Every method has its R method, whatever Rust can say about it.
    for generic in [
        "as.character",
        "as.logical",
        "as_tibble",
        "as.raw",
        "as.list",
        "as.integer",
        "as.data.frame",
        "as.vector",
        "as.array",
        "as.matrix",
        "as.double",
        "as.complex",
    ] {
        assert!(
            text.contains(&format!("\n{generic}.Person <- function(x, ")),
            "{text}"
        );
    }
}
