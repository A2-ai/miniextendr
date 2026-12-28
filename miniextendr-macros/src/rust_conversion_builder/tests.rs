use super::*;

impl RustConversionBuilder {
    fn with_coerce_param(self, name: String) -> Self {
        self.with_conversion(
            name,
            Conversion::from_path(&syn::parse_quote!(coerce)).expect("coerce policy"),
        )
    }
}

fn parse_param(s: &str) -> syn::FnArg {
    let sig: syn::Signature = syn::parse_str(&format!("fn test({})", s)).unwrap();
    sig.inputs.into_iter().next().unwrap()
}

#[test]
fn test_unit_type() {
    let builder = RustConversionBuilder::new();
    let param = parse_param("_unused: ()");
    if let syn::FnArg::Typed(pat_type) = param {
        let sexp_ident = syn::Ident::new("arg_0", proc_macro2::Span::call_site());
        let stmts = builder.build_conversion(&pat_type, &sexp_ident);
        assert_eq!(stmts.len(), 1);
        assert!(stmts[0].to_string().contains("let"));
    }
}

#[test]
fn test_basic_conversion() {
    let builder = RustConversionBuilder::new();
    let param = parse_param("x: i32");
    if let syn::FnArg::Typed(pat_type) = param {
        let sexp_ident = syn::Ident::new("arg_0", proc_macro2::Span::call_site());
        let stmts = builder.build_conversion(&pat_type, &sexp_ident);
        assert_eq!(stmts.len(), 2);
        assert!(stmts[1].to_string().contains("__mx_bind_call"));
        assert!(stmts[0].to_string().contains("TryFromSexp"));
    }
}

#[test]
fn test_slice_conversion() {
    let builder = RustConversionBuilder::new();
    let param = parse_param("x: &[i32]");
    if let syn::FnArg::Typed(pat_type) = param {
        let sexp_ident = syn::Ident::new("arg_0", proc_macro2::Span::call_site());
        let stmts = builder.build_conversion(&pat_type, &sexp_ident);
        assert_eq!(stmts.len(), 1);
        assert!(stmts[0].to_string().contains("TryFromRoot"));
    }
}

#[test]
fn test_str_conversion_main_thread_borrows_zero_copy() {
    // Main-thread path (`build_conversion`): `&str` borrows R's CHARSXP pool
    // directly — a single zero-copy `TryFromRoot` binding, no `String` allocation.
    let builder = RustConversionBuilder::new();
    let param = parse_param("s: &str");
    if let syn::FnArg::Typed(pat_type) = param {
        let sexp_ident = syn::Ident::new("arg_0", proc_macro2::Span::call_site());
        let stmts = builder.build_conversion(&pat_type, &sexp_ident);
        assert_eq!(stmts.len(), 1); // single zero-copy borrow
        let s = stmts[0].to_string();
        assert!(s.contains("TryFromRoot"));
        // No owning-String detour and no Borrow trait on the main-thread path.
        assert!(!s.contains("String"));
        assert!(!s.contains("Borrow"));
    }
}

/// Build the conversion statements of one parameter, joined as a string.
fn conversion_text(builder: &RustConversionBuilder, src: &str) -> String {
    let syn::FnArg::Typed(pat_type) = parse_param(src) else {
        unreachable!()
    };
    let sexp_ident = syn::Ident::new("arg_0", proc_macro2::Span::call_site());
    builder
        .build_conversion(&pat_type, &sexp_ident)
        .iter()
        .map(|t| t.to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

/// A type without an R-facing expectation (an opaque custom type): the `Err`
/// arm names the parameter by its R formal (`_x` → `x`) in the
/// `invalid '<p>' argument` prefix, passes the Rust type (with source spacing)
/// as `e$rust_type` rather than in the message, probes without an
/// expectation, and reads the installed package's classes (#2155).
#[test]
fn test_conversion_err_arm_fallback_prefix_and_rust_type() {
    let s = conversion_text(&RustConversionBuilder::new(), "_nums: Hyperparams<i32>");
    assert!(s.contains("conversion_condition_value"), "{s}");
    // The error may still know its expectation (a `match_arg` choice error,
    // #1594): the prefix is built on the failure path, `invalid 'nums'
    // argument` when it does not.
    assert!(
        s.contains("__mx_conversion_expectation ! (__mx_err)"),
        "{s}"
    );
    assert!(
        s.contains("conversion_prefix (\"nums\" , false , __mx_expected . as_deref () ,)"),
        "{s}"
    );
    assert!(
        s.contains("__mx_conversion_err_parts ! (__mx_err , __mx_expected . is_some ())"),
        "{s}"
    );
    assert!(
        s.contains("\"nums\" , :: core :: option :: Option :: Some (\"Hyperparams<i32>\") , :: miniextendr_api :: registry :: conversion_error_class ()"),
        "{s}"
    );
    assert!(!s.contains("failed to convert"), "{s}");
}

/// A type the macro has no wording for, converted with `TryFromSexp`, is
/// asked what it declares before the error is: a `#[derive(TryFromSexp)]`
/// newtype says what its inner type does. Lifetimes are erased in the
/// lookup, and the `NULL or` of an `Option<_>` / `Missing<Option<_>>`
/// parameter stays the prefix's.
#[test]
fn test_opaque_type_failure_asks_the_type_first() {
    for (src, value, nullable) in [
        ("x: Hyperparams<i32>", "Hyperparams < i32 >", false),
        ("x: Option<DocId>", "DocId", true),
        ("x: Nullable<DocId>", "DocId", true),
        ("x: Missing<Option<Borrowed<'a>>>", "Borrowed < '_ >", true),
    ] {
        let s = conversion_text(&RustConversionBuilder::new(), src);
        assert!(
            s.contains(&format!(
                "(< {value} as :: miniextendr_api :: TryFromSexp > :: R_EXPECTATION \
                 . map (:: std :: string :: ToString :: to_string)) \
                 . or_else (|| :: miniextendr_api :: __mx_conversion_expectation ! (__mx_err))"
            )),
            "{src}: {s}"
        );
        assert!(
            s.contains(&format!(
                "conversion_prefix (\"x\" , {nullable} , __mx_expected . as_deref () ,)"
            )),
            "{src}: {s}"
        );
    }
}

/// An `Either` the macro cannot word as a whole is worded side by side at
/// run time (`from_r::either_expectation`): a side it knows by its text, an
/// opaque side by its type's `R_EXPECTATION` and its `@param` noun, an
/// `Option` / `Result<_, ()>` side as `NULL or` its value, a nested
/// `Either` side by side. So one opaque side no longer leaves the parameter
/// without an expectation.
#[test]
fn test_either_with_an_opaque_side_is_worded_side_by_side() {
    let arm = ":: miniextendr_api :: from_r :: ExpectedArm";
    let opaque = |ty: &str, noun: &str| {
        format!(
            "{arm} :: Opaque {{ declared : < {ty} as :: miniextendr_api :: TryFromSexp > \
             :: R_EXPECTATION , noun : \"{noun}\" , }}"
        )
    };
    for (src, arms) in [
        (
            "x: Either<OpaqueNumbers, DataFrame>",
            format!(
                "& {arm} :: Either (& {} , & {arm} :: Known (\"a data frame\"))",
                opaque("OpaqueNumbers", "a `OpaqueNumbers`")
            ),
        ),
        (
            "x: Missing<Either<AsNumeric, Table>>",
            format!(
                "& {arm} :: Either (& {arm} :: Known (\"a single number\") , & {})",
                opaque("Table", "a `Table`")
            ),
        ),
        (
            "x: Either<AsNumeric, Result<DataFrame, ()>>",
            format!(
                "& {arm} :: Either (& {arm} :: Known (\"a single number\") , \
                 & {arm} :: Nullable (& {arm} :: Known (\"a data frame\")))"
            ),
        ),
        (
            "x: Either<bool, Either<Route, f64>>",
            format!(
                "& {arm} :: Either (& {arm} :: Known (\"TRUE or FALSE\") , \
                 & {arm} :: Either (& {} , & {arm} :: Known (\"a single double\")))",
                opaque("Route", "a `Route`")
            ),
        ),
        (
            "x: Either<Option<Dose<'a>>, DataFrame>",
            format!(
                "& {arm} :: Either (& {arm} :: Nullable (& {}) , & {arm} :: Known (\"a data frame\"))",
                opaque("Dose < '_ >", "a `Dose<'a>`")
            ),
        ),
    ] {
        let s = conversion_text(&RustConversionBuilder::new(), src);
        assert!(
            s.contains(&format!(
                "(:: miniextendr_api :: from_r :: either_expectation (& __mx_err , {arms})) \
                 . or_else (|| :: miniextendr_api :: __mx_conversion_expectation ! (__mx_err))"
            )),
            "{src}: {s}"
        );
    }
    // An `Either` the macro words as a whole keeps its literal prefix.
    let s = conversion_text(
        &RustConversionBuilder::new(),
        "x: Either<AsNumeric, DataFrame>",
    );
    assert!(
        s.contains("\"'x' must be a single number or a data frame\""),
        "{s}"
    );
    assert!(!s.contains("either_expectation"), "{s}");
}

/// An `impl Trait` parameter gets no lookup: its binding is already the
/// compile error, and the lookup would add a second one (`impl Trait` is not
/// allowed in paths).
#[test]
fn test_impl_trait_parameter_does_not_ask_the_type() {
    for src in ["x: impl AsRef<str>", "x: Vec<impl Display>"] {
        let s = conversion_text(&RustConversionBuilder::new(), src);
        assert!(!s.contains("R_EXPECTATION"), "{src}: {s}");
        assert!(
            s.contains("__mx_conversion_expectation ! (__mx_err)"),
            "{src}: {s}"
        );
    }
}

/// Only a binding that converts with `TryFromSexp` asks the type: a
/// `several_ok` `Vec<Mode>` (`match_arg_vec_from_sexp`), a layered choice
/// and a choice `Either` name a type that need not implement it.
#[test]
fn test_other_conversion_paths_do_not_ask_the_type() {
    let several = RustConversionBuilder::new().with_match_arg_several_ok("modes".to_string());
    let layered = RustConversionBuilder::new()
        .with_layered_choice("modes".to_string(), ChoiceLeaf::MatchArgSeveral);
    let choice_either =
        RustConversionBuilder::new().with_layered_choice("modes".to_string(), ChoiceLeaf::MatchArg);
    for (builder, src) in [
        (&several, "modes: Vec<Mode>"),
        (&layered, "modes: Missing<Vec<Mode>>"),
        (&choice_either, "modes: Either<Mode, DataFrame>"),
    ] {
        let s = conversion_text(builder, src);
        assert!(!s.contains("R_EXPECTATION"), "{src}: {s}");
        assert!(!s.contains("either_expectation"), "{src}: {s}");
    }
}

/// A type with an R-facing expectation: `'<p>' must be <expected>`, the same
/// classification as the R-side check, and the probe told the expectation is
/// stated.
#[test]
fn test_conversion_err_arm_states_the_r_expectation() {
    let builder = RustConversionBuilder::new();
    for (src, prefix) in [
        ("dv: AsNumericVec", "'dv' must be numeric"),
        ("num: AsNumeric", "'num' must be a single number"),
        ("ids: AsIntegerVec", "'ids' must be integer"),
        ("id: AsInteger", "'id' must be a single whole number"),
        ("x: i32", "'x' must be a single integer"),
        ("x: Option<f64>", "'x' must be NULL or a single double"),
        ("x: Nullable<f64>", "'x' must be NULL or a single double"),
        (
            "x: Missing<Nullable<Vec<String>>>",
            "'x' must be NULL or character",
        ),
        (
            "value: Either<Nullable<i32>, String>",
            "'value' must be NULL or a single integer or a single string",
        ),
        ("s: &str", "'s' must be a single string"),
        ("flag: bool", "'flag' must be TRUE or FALSE"),
        ("xs: &[f64]", "'xs' must be double"),
        ("addr: AsFromStr<IpAddr>", "'addr' must be a single string"),
        ("addrs: AsFromStrVec<IpAddr>", "'addrs' must be character"),
        (
            "value: Either<i32, String>",
            "'value' must be a single integer or a single string",
        ),
        ("pair: (i32, String)", "'pair' must be a list of length 2"),
    ] {
        let s = conversion_text(&builder, src);
        assert!(s.contains(&format!("\"{prefix}\"")), "{src}: {s}");
        assert!(
            s.contains("__mx_conversion_err_parts ! (__mx_err , true)"),
            "{src}: {s}"
        );
    }
    // `coerce` widens the expectation with the gate.
    let s = conversion_text(
        &RustConversionBuilder::new().with_coerce_param("x".to_string()),
        "x: i32",
    );
    assert!(s.contains("\"'x' must be a single whole number\""), "{s}");
}

/// A `several_ok` fixed-size array whose selection has the wrong length is an
/// argument error too (#1591), not a panic.
#[test]
fn test_several_ok_array_length_is_an_argument_error() {
    let builder = RustConversionBuilder::new().with_match_arg_several_ok("modes".to_string());
    let s = conversion_text(&builder, "modes: [Mode; 2]");
    assert!(!s.contains("panic"), "{s}");
    assert!(s.contains("\"'modes' must be of length 2\""), "{s}");
    assert!(s.contains("got length {}"), "{s}");
    assert_eq!(s.matches("conversion_condition_value").count(), 2, "{s}");
}

/// Strict input rejections are argument errors (#1594), not panics: the
/// checked helper returns a `Result` bound like any other conversion, with
/// an expectation naming what strict accepts.
#[test]
fn test_strict_input_rejection_is_an_argument_error() {
    let builder = RustConversionBuilder::new().with_strict();
    for (src, ty, prefix) in [
        ("n: i64", "i64", "'n' must be a single whole number"),
        (
            "n: usize",
            "usize",
            "'n' must be a single non-negative whole number",
        ),
        (
            "xs: Vec<u64>",
            "Vec < u64 >",
            "'xs' must be non-negative integer or whole-number numeric",
        ),
        (
            "xs: Vec<Option<isize>>",
            "Vec < Option < isize > >",
            "'xs' must be integer or whole-number numeric",
        ),
    ] {
        let s = conversion_text(&builder, src);
        assert!(
            s.contains(&format!(
                "Strict < {ty} > as :: core :: convert :: TryFrom < _ >> :: try_from (arg_0)"
            )),
            "{src}: {s}"
        );
        assert!(s.contains(&format!("\"{prefix}\"")), "{src}: {s}");
        assert!(s.contains("conversion_condition_value"), "{src}: {s}");
        assert!(
            s.contains("__mx_conversion_err_parts ! (__mx_err , true)"),
            "{src}: {s}"
        );
        assert!(!s.contains("panic"), "{src}: {s}");
    }
}

/// Every conversion site binds a typed `let`, which the `Err` arm's probe
/// needs; borrowed slices and `&str` carry the lifetime-erased type.
#[test]
fn test_borrowed_bindings_are_typed_with_erased_lifetimes() {
    let builder = RustConversionBuilder::new();
    for (src, binding) in [
        ("x: &'a [f64]", "let x : & '_ [f64]"),
        ("s: &'a str", "let s : & '_ str"),
        ("x: &[f64]", "let x : & [f64]"),
    ] {
        let param = parse_param(src);
        let syn::FnArg::Typed(pat_type) = param else {
            unreachable!()
        };
        let sexp_ident = syn::Ident::new("arg_0", proc_macro2::Span::call_site());
        let s = builder.build_conversion(&pat_type, &sexp_ident)[0].to_string();
        assert!(s.contains(binding), "{src}: {s}");
    }
}

/// Each error arm reads the package's registered classes.
#[test]
fn test_conversion_err_arm_reads_the_package_classes() {
    let builder = RustConversionBuilder::new();
    for src in ["x: i32", "x: &[f64]", "s: &str"] {
        let param = parse_param(src);
        let syn::FnArg::Typed(pat_type) = param else {
            unreachable!()
        };
        let sexp_ident = syn::Ident::new("arg_0", proc_macro2::Span::call_site());
        let s = builder.build_conversion(&pat_type, &sexp_ident)[0].to_string();
        assert!(
            s.contains(":: miniextendr_api :: registry :: conversion_error_class ()"),
            "{src}: {s}"
        );
    }
}

#[test]
fn test_coercion() {
    let builder = RustConversionBuilder::new().with_coerce_param("x".to_string());
    let param = parse_param("x: u16");
    if let syn::FnArg::Typed(pat_type) = param {
        let sexp_ident = syn::Ident::new("arg_0", proc_macro2::Span::call_site());
        let stmts = builder.build_conversion(&pat_type, &sexp_ident);
        assert_eq!(stmts.len(), 2);
        assert!(stmts[0].to_string().contains("TryFromSexp"));
        assert!(stmts[0].to_string().contains("u16"));
        // Rust resolves the type after the macro chooses the numeric arm.
        assert!(stmts[1].to_string().contains("__mx_require_call"));
    }
}

/// The `Option<T>` / `Vec<Option<T>>` forms of the native types convert
/// through their own coerced conversions; those of the other numeric types keep
/// `TryFromSexp`, which already reads every numeric source (#2274).
#[test]
fn test_coercion_of_optional_types() {
    let builder = RustConversionBuilder::new().with_coerce_param("x".to_string());
    for (ty, helper) in [
        (
            "Option<bool>",
            &coerced_read(":: core :: option :: Option < :: core :: primitive :: bool >"),
        ),
        (
            "Vec<Option<bool>>",
            &coerced_read(
                ":: std :: vec :: Vec < :: core :: option :: Option < :: core :: primitive :: bool > >",
            ),
        ),
        (
            "Option<i32>",
            &coerced_read(":: core :: option :: Option < :: core :: primitive :: i32 >"),
        ),
        (
            "::std::vec::Vec<::core::option::Option<i32>>",
            &coerced_read(
                ":: std :: vec :: Vec < :: core :: option :: Option < :: core :: primitive :: i32 > >",
            ),
        ),
        (
            "Option<f64>",
            &coerced_read(":: core :: option :: Option < :: core :: primitive :: f64 >"),
        ),
        (
            "Vec<Option<f64>>",
            &coerced_read(
                ":: std :: vec :: Vec < :: core :: option :: Option < :: core :: primitive :: f64 > >",
            ),
        ),
    ] {
        let s = conversion_text(&builder, &format!("x: {ty}"));
        assert!(s.contains(&format!("{helper} (")), "{ty}: {s}");
    }
    for ty in ["Option<u16>", "Vec<Option<i64>>", "Option<f32>"] {
        let s = conversion_text(&builder, &format!("x: {ty}"));
        assert!(!s.contains("TryFromSexpCoerced"), "{ty}: {s}");
        assert!(s.contains("TryFromSexp :: __mx_read"), "{ty}: {s}");
    }
    // Without `coerce`, the bare conversion.
    let s = conversion_text(&RustConversionBuilder::new(), "x: Option<i32>");
    assert!(!s.contains("TryFromSexpCoerced"), "{s}");
}

/// A `Nullable<T>` converts through `Option<T>`'s coerced conversion and wraps
/// its value, under `Missing` inside the read (#2294); a non-native numeric
/// `Nullable<T>` keeps its own `TryFromSexp`, which reads every source.
#[test]
fn test_coercion_of_nullable_types() {
    let builder = RustConversionBuilder::new().with_coerce_param("x".to_string());
    let api = ":: miniextendr_api ::";
    for (ty, helper) in [
        (
            "Nullable<i32>",
            &coerced_read(":: core :: option :: Option < :: core :: primitive :: i32 >"),
        ),
        (
            "miniextendr_api::Nullable<f64>",
            &coerced_read(":: core :: option :: Option < :: core :: primitive :: f64 >"),
        ),
        (
            "Nullable<bool>",
            &coerced_read(":: core :: option :: Option < :: core :: primitive :: bool >"),
        ),
    ] {
        let s = conversion_text(&builder, &format!("x: {ty}"));
        assert!(
            s.contains(&format!(
                ":: core :: result :: Result :: map ({helper} (arg_0) , {api} Nullable)"
            )),
            "{ty}: {s}"
        );
    }
    let s = conversion_text(&builder, "x: Missing<Nullable<i32>>");
    assert!(
        s.contains(&format!(
            "{api} missing :: __mx_missing_or (arg_0 , | __mx_sexp | :: core :: result :: Result :: map ({} (__mx_sexp) , {api} Nullable) ,)",
            coerced_read(":: core :: option :: Option < :: core :: primitive :: i32 >")
        )),
        "{s}"
    );
    let s = conversion_text(&builder, "x: Nullable<u16>");
    assert!(!s.contains("TryFromSexpCoerced"), "{s}");
    assert!(s.contains("TryFromSexp :: __mx_read (arg_0)"), "{s}");
    // `Vec<Nullable<T>>` has no conversion, so no mapping either.
    assert!(
        crate::miniextendr_fn::CoercionMapping::from_type(
            &syn::parse_str("Vec<Nullable<i32>>").unwrap()
        )
        .is_none()
    );
}

/// The decoder of a layered choice parameter (#1473, #1551): one
/// `match_arg_*` helper per layer, outermost first, around the choice's own
/// decoder.
#[test]
fn test_layered_choice_decoders() {
    let decoder = |ty: &str, leaf: ChoiceLeaf| {
        let ty: syn::Type = syn::parse_str(ty).unwrap();
        let sexp = syn::Ident::new("s", proc_macro2::Span::call_site());
        layered_choice_expr(&ty, leaf, &sexp, proc_macro2::Span::call_site(), None)
            .to_string()
            .replace(' ', "")
    };
    let api = "::miniextendr_api::";
    // The list does not enter the decoder (the R prelude matched it).
    let literal = ChoiceLeaf::Literal {
        aliases: Vec::new(),
        choices: vec!["low".into()],
        several: false,
    };
    let cases = [
        (
            "Option<Mode>",
            ChoiceLeaf::MatchArg,
            format!("{api}match_arg_option_from_sexp::<Mode>(s)"),
        ),
        (
            "Missing<Mode>",
            ChoiceLeaf::MatchArg,
            format!("{api}match_arg_missing_or(s,{api}match_arg_from_sexp::<Mode>)"),
        ),
        (
            "Missing<Option<Mode>>",
            ChoiceLeaf::MatchArg,
            format!("{api}match_arg_missing_or(s,{api}match_arg_option_from_sexp::<Mode>)"),
        ),
        (
            "Missing<Vec<Mode>>",
            ChoiceLeaf::MatchArgSeveral,
            format!("{api}match_arg_missing_or(s,{api}match_arg_vec_from_sexp::<Mode>)"),
        ),
        (
            "Missing<Box<[Mode]>>",
            ChoiceLeaf::MatchArgSeveral,
            format!(
                "{api}match_arg_missing_or(s,|__mx_sexp|{api}match_arg_vec_from_sexp::<Mode>(__mx_sexp).map(::std::vec::Vec::into_boxed_slice))"
            ),
        ),
        (
            "Either<Route, DataFrame>",
            ChoiceLeaf::MatchArg,
            format!(
                "unsafe{{{api}match_arg_either_or::<_,DataFrame,_>(s,{api}match_arg_from_sexp::<Route>)}}"
            ),
        ),
        (
            "Option<Either<Route, DataFrame>>",
            ChoiceLeaf::MatchArg,
            format!(
                "{api}match_arg_null_or(s,|__mx_sexp|unsafe{{{api}match_arg_either_or::<_,DataFrame,_>(__mx_sexp,{api}match_arg_from_sexp::<Route>)}})"
            ),
        ),
        (
            "Either<String, f64>",
            literal.clone(),
            format!(
                "unsafe{{{api}match_arg_either_or::<_,f64,_>(s,<Stringas::miniextendr_api::TryFromSexp>::try_from_sexp)}}"
            ),
        ),
        // `several_ok` lists with another kind of value (#1612).
        (
            "Either<Vec<Route>, DataFrame>",
            ChoiceLeaf::MatchArgSeveral,
            format!(
                "unsafe{{{api}match_arg_either_or::<_,DataFrame,_>(s,{api}match_arg_vec_from_sexp::<Route>)}}"
            ),
        ),
        (
            "Either<Box<[Route]>, DataFrame>",
            ChoiceLeaf::MatchArgSeveral,
            format!(
                "unsafe{{{api}match_arg_either_or::<_,DataFrame,_>(s,|__mx_sexp|{api}match_arg_vec_from_sexp::<Route>(__mx_sexp).map(::std::vec::Vec::into_boxed_slice))}}"
            ),
        ),
        (
            "Missing<Either<Vec<Route>, DataFrame>>",
            ChoiceLeaf::MatchArgSeveral,
            format!(
                "{api}match_arg_missing_or(s,|__mx_sexp|unsafe{{{api}match_arg_either_or::<_,DataFrame,_>(__mx_sexp,{api}match_arg_vec_from_sexp::<Route>)}})"
            ),
        ),
        (
            "Option<Either<Vec<Route>, DataFrame>>",
            ChoiceLeaf::MatchArgSeveral,
            format!(
                "{api}match_arg_null_or(s,|__mx_sexp|unsafe{{{api}match_arg_either_or::<_,DataFrame,_>(__mx_sexp,{api}match_arg_vec_from_sexp::<Route>)}})"
            ),
        ),
        (
            "Either<Vec<String>, f64>",
            literal.clone(),
            format!(
                "unsafe{{{api}match_arg_either_or::<_,f64,_>(s,<Vec<String>as::miniextendr_api::TryFromSexp>::try_from_sexp)}}"
            ),
        ),
        // `Nullable<..>` decodes as the `Option` layer, then wraps the value
        // (#2294).
        (
            "Nullable<Mode>",
            ChoiceLeaf::MatchArg,
            format!(
                "::core::result::Result::map({api}match_arg_option_from_sexp::<Mode>(s),{api}Nullable)"
            ),
        ),
        (
            "Missing<Nullable<Mode>>",
            ChoiceLeaf::MatchArg,
            format!(
                "{api}match_arg_missing_or(s,|__mx_sexp|::core::result::Result::map({api}match_arg_option_from_sexp::<Mode>(__mx_sexp),{api}Nullable))"
            ),
        ),
        (
            "Nullable<Either<Route, DataFrame>>",
            ChoiceLeaf::MatchArg,
            format!(
                "::core::result::Result::map({api}match_arg_null_or(s,|__mx_sexp|unsafe{{{api}match_arg_either_or::<_,DataFrame,_>(__mx_sexp,{api}match_arg_from_sexp::<Route>)}}),{api}Nullable)"
            ),
        ),
    ];
    // Check decoder composition independently of the borrow binder. The
    // right arm alone uses TryFromSexp, even under several outer layers.
    let right = quote::format_ident!("__mx_right");
    for (ty, leaf, want) in cases {
        let mut actual = decoder(ty, leaf);
        let parsed = syn::parse_str(ty).unwrap();
        if let Some(arm) = crate::type_inspect::choice_layers(&parsed).either_right {
            let bind = bind_call_expr(&right, &choice_scope(), choice_argument(arm));
            let bound = quote::quote!(.map(|either| either.map_right(|#right| #bind)))
                .to_string()
                .replace(' ', "");
            assert!(actual.contains(&bound), "{ty}");
            actual = actual.replace(&bound, "");
        }
        assert_eq!(actual, want, "decoder for `{ty}`");
    }
}

/// A layered choice parameter's `Err` arm is the argument error of #1591:
/// the full Rust type as `e$rust_type` and the crate class, on every layer
/// shape the decoder composes. Without an `Either` layer a choice type has no
/// static R-facing expectation, so the prefix is built on the failure path
/// from the error (`NULL or` under `Option`, #1594), and a `match_arg` choice
/// error words the whole message as the R-side check does (#1767). With one,
/// see `test_either_choice_err_arm_names_the_whole_parameter`.
#[test]
fn test_layered_choice_err_arm_is_the_argument_error() {
    for (src, leaf, rust_type, nullable) in [
        (
            "mode: Missing<Option<Mode>>",
            ChoiceLeaf::MatchArg,
            "Missing<Option<Mode>>",
            true,
        ),
        (
            "mode: Missing<Vec<Mode>>",
            ChoiceLeaf::MatchArgSeveral,
            "Missing<Vec<Mode>>",
            false,
        ),
    ] {
        let builder = RustConversionBuilder::new().with_layered_choice("mode".to_string(), leaf);
        let s = conversion_text(&builder, src);
        assert!(s.contains("match_arg_"), "{src}: {s}");
        assert!(
            s.contains("__mx_conversion_expectation ! (__mx_err)"),
            "{src}: {s}"
        );
        assert!(
            s.contains(&format!(
                "conversion_prefix (\"mode\" , {nullable} , __mx_expected . as_deref () ,)"
            )),
            "{src}: {s}"
        );
        assert!(
            s.contains(&format!(
                "\"mode\" , :: core :: option :: Option :: Some (\"{rust_type}\") , :: miniextendr_api :: registry :: conversion_error_class ()"
            )),
            "{src}: {s}"
        );
        assert!(
            s.contains("__mx_conversion_err_parts ! (__mx_err , __mx_expected . is_some ())"),
            "{src}: {s}"
        );
        assert!(
            s.contains("__mx_conversion_arg_message ! (__mx_err , \"mode\")"),
            "{src}: {s}"
        );
    }
}

/// A type the macro words itself is never a `match_arg` type: its `Err` arm
/// does not ask the error for a whole message (#1767).
#[test]
fn test_literal_expectation_arm_has_no_whole_message_probe() {
    let s = conversion_text(&RustConversionBuilder::new(), "x: i32");
    assert!(!s.contains("__mx_conversion_arg_message"), "{s}");
    assert!(
        s.contains(
            "__mx_conversion_err_parts ! (__mx_err , true) , :: core :: option :: Option :: None"
        ),
        "{s}"
    );
}

/// A choice parameter with an `Either<.., R>` layer is refused against the
/// whole parameter, in the words of its `@param` line: the choices
/// (`MatchArg::CHOICES` of a `match_arg` type with its `MatchArg::ALIASES`,
/// the literal list of `choices(...)` with none, `one or more of` for
/// `several_ok`), then the `R` arm's noun and `NULL` under `Option`. The
/// error supplies only the reason.
#[test]
fn test_either_choice_err_arm_names_the_whole_parameter() {
    let literal = |several| ChoiceLeaf::Literal {
        aliases: Vec::new(),
        choices: vec!["low".into(), "mid".into()],
        several,
    };
    let routes = "< Route as :: miniextendr_api :: MatchArg > :: CHOICES , \
                  < Route as :: miniextendr_api :: MatchArg > :: ALIASES";
    for (src, leaf, choices, several, suffix) in [
        (
            "mode: Either<Route, DataFrame>",
            ChoiceLeaf::MatchArg,
            routes,
            false,
            ", or a data frame",
        ),
        (
            "mode: Either<Vec<Route>, DataFrame>",
            ChoiceLeaf::MatchArgSeveral,
            routes,
            true,
            ", or a data frame",
        ),
        (
            "mode: Option<Either<Route, DataFrame>>",
            ChoiceLeaf::MatchArg,
            routes,
            false,
            ", a data frame, or NULL",
        ),
        (
            "mode: Missing<Option<Either<Vec<Route>, DataFrame>>>",
            ChoiceLeaf::MatchArgSeveral,
            routes,
            true,
            ", a data frame, or NULL",
        ),
        (
            "mode: Either<String, f64>",
            literal(false),
            "& [\"low\" , \"mid\"] , & []",
            false,
            ", or a number",
        ),
        (
            "mode: Option<Either<String, f64>>",
            literal(false),
            "& [\"low\" , \"mid\"] , & []",
            false,
            ", a number, or NULL",
        ),
        (
            "mode: Missing<Either<Vec<String>, f64>>",
            literal(true),
            "& [\"low\" , \"mid\"] , & []",
            true,
            ", or a number",
        ),
    ] {
        let builder = RustConversionBuilder::new().with_layered_choice("mode".to_string(), leaf);
        let s = conversion_text(&builder, src);
        assert!(s.contains("match_arg_either_or"), "{src}: {s}");
        assert!(
            s.contains(&format!(
                "format ! (\"'{{}}' must be {{}}\" , \"mode\" , :: miniextendr_api :: match_arg :: choice_expectation ({choices} , {several} , \"{suffix}\"))"
            )),
            "{src}: {s}"
        );
        assert!(
            s.contains("__mx_conversion_err_parts ! (__mx_err , true)"),
            "{src}: {s}"
        );
        assert!(!s.contains("__mx_conversion_expectation"), "{src}: {s}");
        let rust_type = src.trim_start_matches("mode: ");
        assert!(
            s.contains(&format!(
                "\"mode\" , :: core :: option :: Option :: Some (\"{rust_type}\") , :: miniextendr_api :: registry :: conversion_error_class ()"
            )),
            "{src}: {s}"
        );
    }
}

/// One guard per leaf of an `Either` choice parameter's `R` arm, each read
/// through `EitherArmProbe` with the fallback trait in scope, naming the
/// parameter and the leaf as written; lifetimes erased in the probe, braces
/// escaped in the message. No `Either` layer, no guard.
#[test]
fn test_either_arm_guards() {
    let guards = |ty: &str| {
        let ty: syn::Type = syn::parse_str(ty).unwrap();
        either_arm_guards("route", &ty)
            .iter()
            .map(|t| t.to_string())
            .collect::<Vec<_>>()
    };

    let one = guards("Either<Route, DataFrame>");
    assert_eq!(one.len(), 1, "{one:?}");
    let g = &one[0];
    assert!(
        g.contains("use :: miniextendr_api :: match_arg :: EitherArmProbeFallback as _ ;"),
        "{g}"
    );
    assert!(
        g.contains(
            "! :: miniextendr_api :: match_arg :: EitherArmProbe :: < DataFrame > :: CHARACTER_ONLY"
        ),
        "{g}"
    );
    assert!(g.contains("const _ : () = :: core :: assert !"), "{g}");
    assert!(
        g.contains("`Either` choice parameter `route`: the other arm `DataFrame` reads only"),
        "{g}"
    );

    // Under `Missing` / `Option`: the `R` arm of the `Either` layer.
    let layered = guards("Missing<Option<Either<Route, String>>>");
    assert_eq!(layered.len(), 1, "{layered:?}");
    assert!(
        layered[0].contains("EitherArmProbe :: < String >"),
        "{layered:?}"
    );
    assert!(
        layered[0].contains("so at most NULL can reach `String`"),
        "{layered:?}"
    );

    // A nested `Either` on the `R` side: one guard per leaf, each named inside it.
    let nested = guards("Either<Route, Either<f64, String>>");
    assert_eq!(nested.len(), 2, "{nested:?}");
    assert!(
        nested[0].contains("EitherArmProbe :: < f64 >"),
        "{nested:?}"
    );
    assert!(
        nested[1].contains("EitherArmProbe :: < String >"),
        "{nested:?}"
    );
    assert!(
        nested[1].contains("the other arm's `String` (in `Either<f64, String>`)"),
        "{nested:?}"
    );

    // Lifetimes erased in the probe; the message keeps the type as written.
    let borrowed = guards("Either<Route, &'a str>");
    assert!(
        borrowed[0].contains("EitherArmProbe :: < & '_ str >"),
        "{borrowed:?}"
    );
    assert!(borrowed[0].contains("`&'a str`"), "{borrowed:?}");

    // `assert!` reads its message as a format string: braces are doubled.
    let braced = guards("Either<Route, Fixed<{ 2 + 1 }>>");
    assert!(braced[0].contains("`Fixed<{{2 + 1}}>`"), "{braced:?}");

    assert!(guards("Option<Mode>").is_empty());
    assert!(guards("Vec<Mode>").is_empty());
}

/// The layered branch emits the guards before the conversion binding, so an
/// `Either` choice parameter's statements are the guard blocks and then the
/// `let`.
#[test]
fn test_either_choice_guards_precede_the_conversion() {
    let syn::FnArg::Typed(pat_type) = parse_param("route: Either<Route, Either<f64, DataFrame>>")
    else {
        unreachable!()
    };
    let sexp_ident = syn::Ident::new("arg_0", proc_macro2::Span::call_site());
    let builder =
        RustConversionBuilder::new().with_layered_choice("route".to_string(), ChoiceLeaf::MatchArg);
    let stmts: Vec<String> = builder
        .build_conversion(&pat_type, &sexp_ident)
        .iter()
        .map(|t| t.to_string())
        .collect();
    assert_eq!(stmts.len(), 4, "{stmts:?}");
    assert!(stmts[0].contains("EitherArmProbe :: < f64 >"), "{stmts:?}");
    assert!(
        stmts[1].contains("EitherArmProbe :: < DataFrame >"),
        "{stmts:?}"
    );
    assert!(stmts[2].starts_with("let __mx_choice_scope"), "{stmts:?}");
    assert!(stmts[3].starts_with("let route"), "{stmts:?}");
    assert!(stmts[3].contains("match_arg_either_or"), "{stmts:?}");
    assert!(stmts[3].contains("__mx_require_call"), "{stmts:?}");
    assert!(stmts[3].contains("ChoiceArgument"), "{stmts:?}");
    assert_eq!(stmts[3].matches("CHARACTER_ONLY").count(), 2, "{stmts:?}");
}

#[test]
fn native_metadata_matches_selected_conversion_paths() {
    let arg = syn::Ident::new("arg_0", proc_macro2::Span::call_site());
    for (ty, specialized) in [
        ("()", true),
        ("&Dots", true),
        ("&str", true),
        ("Call", true),
        ("miniextendr_api::CallerCall", true),
        ("i64", true),
        ("u16", false),
        ("Option<i32>", true),
        ("Vec<Option<f64>>", true),
        ("Option<u16>", false),
        ("Vec<Mode>", true),
        ("Box<[Mode]>", true),
        ("[Mode; 2]", true),
        ("&[Mode]", true),
        ("&mut i32", false),
        ("HiddenBorrow", false),
    ] {
        let builder = RustConversionBuilder::new()
            .with_strict()
            .with_coerce_all()
            .with_match_arg_several_ok("x".into());
        let syn::FnArg::Typed(param) = parse_param(&format!("x: {ty}")) else {
            unreachable!()
        };
        assert_eq!(
            builder.native_borrow_metadata(&param, &arg).is_none(),
            specialized,
            "{ty}"
        );
    }
    // A layered choice parameter (#1551) decodes through `match_arg_*` helpers.
    let builder =
        RustConversionBuilder::new().with_layered_choice("x".into(), ChoiceLeaf::MatchArg);
    let syn::FnArg::Typed(param) = parse_param("x: Option<Mode>") else {
        unreachable!()
    };
    assert!(builder.native_borrow_metadata(&param, &arg).is_none());
    // Numeric coercion now delegates to TryFromSexp, as do these fallback paths.
    for ty in [
        "u16",
        "Vec<u16>",
        "&mut i32",
        "Option<&mut i32>",
        "Box<[&mut i32]>",
        "HiddenBorrow",
    ] {
        let builder = RustConversionBuilder::new().with_coerce_all();
        let syn::FnArg::Typed(param) = parse_param(&format!("x: {ty}")) else {
            unreachable!()
        };
        assert!(
            builder.native_borrow_metadata(&param, &arg).is_some(),
            "{ty}"
        );
    }
}

// region: post-conversion no_na check

/// The emitted post-conversion `no_na` check of binding `x`.
const NO_NA_CHECK: &str = ":: miniextendr_api :: TryFromSexp :: __mx_has_na (& x)";

/// A `no_na` parameter converted through plain `TryFromSexp` gets the check
/// right after its binding, returning the R guard's condition with the
/// generated message: `be` for a scalar marker, `contain` for a vector one.
#[test]
fn no_na_checks_the_converted_value() {
    for (src, message) in [
        ("x: AsNumeric", "'x' must not be NA"),
        ("x: AsNumericVec", "'x' must not contain NA"),
        ("x: AsInteger", "'x' must not be NA"),
        ("x: AsIntegerVec", "'x' must not contain NA"),
        ("x: Option<AsCharacterVec>", "'x' must not contain NA"),
        ("_x: Missing<AsCharacter>", "'x' must not be NA"),
    ] {
        let name = if src.starts_with('_') { "_x" } else { "x" };
        let builder = RustConversionBuilder::new().with_no_na(name.to_string(), None);
        let s = conversion_text(&builder, src);
        let check = NO_NA_CHECK.replace("& x", &format!("& {name}"));
        assert!(s.contains(&check), "{src}: {s}");
        assert!(
            s.contains(&format!(
                "arg_check_condition_value (\"{message}\" , \"x\" , :: miniextendr_api :: registry :: conversion_error_class () , :: core :: option :: Option :: Some (__miniextendr_call) ,)"
            )),
            "{src}: {s}"
        );
        // The check follows the conversion binding.
        let binding = s.find(&format!("let {name}")).expect("the binding");
        assert!(binding < s.find(&check).unwrap(), "{src}: {s}");
    }
}

/// No name gate: the check is emitted for a type the macro does not know (an
/// alias of a marker) and for a plain type, where the trait default `false`
/// optimises it out. Rust resolves `__mx_has_na` on the real type.
#[test]
fn no_na_check_is_type_driven_not_name_matched() {
    let builder = RustConversionBuilder::new().with_no_na("x".to_string(), None);
    for src in ["x: MyDoseAlias", "x: f64", "x: HashMap<String, Dose>"] {
        let s = conversion_text(&builder, src);
        assert!(s.contains(NO_NA_CHECK), "{src}: {s}");
    }
}

/// `no_na(message = "...")` reaches the check verbatim, and the crate class is
/// passed like on a conversion failure.
#[test]
fn no_na_check_uses_the_custom_message_and_crate_class() {
    let builder = RustConversionBuilder::new()
        .with_no_na("dose".to_string(), Some("need a dose".to_string()));
    let s = conversion_text(&builder, "dose: AsNumeric");
    assert!(
        s.contains(
            "arg_check_condition_value (\"need a dose\" , \"dose\" , :: miniextendr_api :: registry :: conversion_error_class () , :: core :: option :: Option :: Some (__miniextendr_call) ,)"
        ),
        "{s}"
    );
}

/// The message of `range` and `finite` is built on the failure path only. Two
/// limits ask the range again there; without a message nothing is added.
#[test]
fn limits_build_a_custom_message_after_the_check_failed() {
    let text = |range: Option<&str>, finite: bool, finite_message: Option<&str>| {
        let limits = crate::miniextendr_fn::Limits {
            range: Some(syn::parse_quote!(0.0..)),
            range_message: range.map(str::to_string),
            finite,
            finite_message: finite_message.map(str::to_string),
        };
        let builder = RustConversionBuilder::new().with_limits("x".to_string(), limits);
        conversion_text(&builder, "x: f64")
    };
    for (s, checks, messages) in [
        (text(None, true, None), 1, vec![]),
        (text(Some("above"), false, None), 1, vec!["above"]),
        (text(None, true, Some("fin")), 2, vec!["fin"]),
        (
            text(Some("above"), true, Some("fin")),
            2,
            vec!["above", "fin"],
        ),
    ] {
        assert_eq!(s.matches("limits :: __mx_outside").count(), checks, "{s}");
        let failed = s.find("if let").expect("the check");
        for message in &messages {
            assert!(s.find(&format!("(\"{message}\")")).unwrap() > failed, "{s}");
        }
        assert_eq!(
            s.contains("__mx_conversion_arg_message"),
            messages.is_empty(),
            "{s}"
        );
    }
}

/// Without `no_na`, or for another parameter, no check is emitted.
#[test]
fn no_na_check_only_for_listed_params() {
    let s = conversion_text(&RustConversionBuilder::new(), "x: AsNumeric");
    assert!(!s.contains("__mx_has_na"), "{s}");
    let builder = RustConversionBuilder::new().with_no_na("y".to_string(), None);
    let s = conversion_text(&builder, "x: AsNumeric");
    assert!(!s.contains("__mx_has_na"), "{s}");
}

/// The check follows the conversion: it reads the converted value.
#[test]
fn no_na_check_follows_the_conversion() {
    let builder = RustConversionBuilder::new().with_no_na("x".to_string(), None);
    let syn::FnArg::Typed(pat_type) = parse_param("x: AsNumericVec") else {
        unreachable!()
    };
    let sexp_ident = syn::Ident::new("arg_0", proc_macro2::Span::call_site());
    let stmts = builder.build_conversion(&pat_type, &sexp_ident);
    assert_eq!(stmts.len(), 3);
    assert!(stmts[2].to_string().contains("__mx_bind_call"));
    assert!(stmts[1].to_string().contains(NO_NA_CHECK), "{}", stmts[1]);

    // An `Either`: the input binding, conversion, check and lifetime binding.
    let syn::FnArg::Typed(pat_type) = parse_param("x: Either<AsNumeric, DataFrame>") else {
        unreachable!()
    };
    let stmts = builder.build_conversion(&pat_type, &sexp_ident);
    assert_eq!(stmts.len(), 4);
    assert!(stmts[3].to_string().contains("__mx_bind_call"));
    assert!(
        stmts[0].to_string().contains("let __no_na_input_x = arg_0"),
        "{}",
        stmts[0]
    );
    assert!(
        stmts[2].to_string().contains("__mx_input_has_na"),
        "{}",
        stmts[2]
    );
}

/// The special conversion arms never carry the post-conversion check: a
/// coerced type (one with a coercion mapping), a borrowed slice, a `&T`
/// borrow and a strict lossy integer are converted by their own helpers. A
/// marker with `coerce` has no coercion mapping, so it takes the plain arm
/// and is checked.
#[test]
fn no_na_check_skips_the_special_arms() {
    let coerced = RustConversionBuilder::new()
        .with_coerce_param("x".to_string())
        .with_no_na("x".to_string(), None);
    assert!(!conversion_text(&coerced, "x: f64").contains("__mx_has_na"));
    assert!(conversion_text(&coerced, "x: AsNumeric").contains(NO_NA_CHECK));
    assert!(!conversion_text(&coerced, "x: AsNumeric").contains("__mx_any_na"));

    let builder = RustConversionBuilder::new().with_no_na("x".to_string(), None);
    assert!(!conversion_text(&builder, "x: &[f64]").contains("__mx_has_na"));
    assert!(!conversion_text(&builder, "x: &i32").contains("__mx_has_na"));

    let strict = RustConversionBuilder::new()
        .with_strict()
        .with_no_na("x".to_string(), None);
    assert!(!conversion_text(&strict, "x: i64").contains("__mx_has_na"));
}

/// A `no_na` parameter that `coerce` converts through its mapping, plain,
/// `Option`, `Vec<Option<_>>`, `Missing` and the non-native numeric types
/// alike, has its argument SEXP checked before the conversion
/// (`__mx_any_na`), raising the R guard's condition: that arm has no
/// post-conversion check, and the `Option` forms read an `NA` as `None`
/// (#2274). Without `no_na`, or without `coerce`, no such check.
#[test]
fn no_na_checks_the_coerced_argument_before_conversion() {
    const ANY_NA: &str = ":: miniextendr_api :: from_r :: __mx_any_na (arg_0)";
    let coerced = RustConversionBuilder::new()
        .with_coerce_param("x".to_string())
        .with_no_na("x".to_string(), None);
    for (ty, message) in [
        ("i32", "'x' must not be NA"),
        ("Option<f64>", "'x' must not be NA"),
        ("Vec<Option<i32>>", "'x' must not contain NA"),
        ("Missing<bool>", "'x' must not be NA"),
        ("Option<u16>", "'x' must not be NA"),
    ] {
        let stmts: Vec<String> = coerced
            .build_conversion(
                &match parse_param(&format!("x: {ty}")) {
                    syn::FnArg::Typed(pt) => pt,
                    _ => unreachable!(),
                },
                &syn::Ident::new("arg_0", proc_macro2::Span::call_site()),
            )
            .iter()
            .map(ToString::to_string)
            .collect();
        if ty == "Option<u16>" {
            // The numeric converter uses TryFromSexp, even with no_na.
            assert_eq!(stmts.len(), 3, "{ty}: {stmts:?}");
            assert!(stmts[2].contains("__mx_require_call"));
        } else {
            assert_eq!(stmts.len(), 2, "{ty}: {stmts:?}");
        }
        assert!(stmts[0].contains(ANY_NA), "{ty}: {}", stmts[0]);
        assert!(
            stmts[0].contains("arg_check_condition_value"),
            "{ty}: {}",
            stmts[0]
        );
        assert!(
            stmts[0].contains(&format!("\"{message}\"")),
            "{ty}: {}",
            stmts[0]
        );
        assert!(stmts[1].starts_with("let x"), "{ty}: {}", stmts[1]);
    }
    // The author's message replaces the generated one.
    let custom = RustConversionBuilder::new()
        .with_coerce_all()
        .with_no_na("x".to_string(), Some("give a number".to_string()));
    let s = conversion_text(&custom, "x: Option<i32>");
    assert!(s.contains(ANY_NA) && s.contains("\"give a number\""), "{s}");

    let not_no_na = RustConversionBuilder::new().with_coerce_param("x".to_string());
    assert!(!conversion_text(&not_no_na, "x: Option<f64>").contains("__mx_any_na"));
    let not_coerced = RustConversionBuilder::new().with_no_na("x".to_string(), None);
    let s = conversion_text(&not_coerced, "x: Option<f64>");
    assert!(!s.contains("__mx_any_na"), "{s}");
    assert!(s.contains(NO_NA_CHECK), "{s}");
}

/// A coerced `Missing<T>` reads the sentinel as `Absent` and a present
/// argument through `T`'s coerced conversion; the non-native numeric types keep
/// `Missing<T>`'s own `TryFromSexp` (#2274).
#[test]
fn coerced_missing_wraps_the_helper() {
    let builder = RustConversionBuilder::new().with_coerce_param("x".to_string());
    for (ty, helper) in [
        ("Missing<i32>", &coerced_read(":: core :: primitive :: i32")),
        (
            "Missing<Option<f64>>",
            &coerced_read(":: core :: option :: Option < :: core :: primitive :: f64 >"),
        ),
        (
            "Missing<Vec<bool>>",
            &coerced_read(":: std :: vec :: Vec < :: core :: primitive :: bool >"),
        ),
    ] {
        let s = conversion_text(&builder, &format!("x: {ty}"));
        assert!(
            s.contains(&format!(
                ":: miniextendr_api :: missing :: __mx_missing_or (arg_0 , {helper} ,)"
            )),
            "{ty}: {s}"
        );
    }
    let s = conversion_text(&builder, "x: Missing<u16>");
    assert!(!s.contains("__mx_missing_or"), "{s}");
    assert!(s.contains("TryFromSexp :: __mx_read (arg_0)"), "{s}");
    // `Missing<T>` of a type without a mapping keeps its plain conversion.
    let s = conversion_text(&builder, "x: Missing<String>");
    assert!(!s.contains("__mx_missing_or"), "{s}");
}

/// An `Either` (also under `Missing` or `Option`) has no R guard, so its
/// check reads the input SEXP by the arm the value converted to
/// (`__mx_input_has_na`). The input is bound before the conversion, which may
/// shadow it. Every other type, `Option<DataFrame>` included, keeps the plain
/// value check.
#[test]
fn no_na_check_on_an_either_reads_the_input() {
    const INPUT_CHECK: &str =
        ":: miniextendr_api :: TryFromSexp :: __mx_input_has_na (& x , __no_na_input_x)";
    let builder = RustConversionBuilder::new().with_no_na("x".to_string(), None);
    for src in [
        "x: Either<AsNumeric, DataFrame>",
        "x: Either<Option<AsNumeric>, DataFrame>",
        "x: either::Either<Vec<f64>, List>",
        "x: Missing<Either<AsNumeric, DataFrame>>",
        "x: Option<Either<AsNumericVec, DataFrame>>",
        "x: Missing<Option<Either<f64, String>>>",
    ] {
        let s = conversion_text(&builder, src);
        let bind = s
            .find("let __no_na_input_x = arg_0")
            .expect("the input binding");
        let conversion = s.find("let x").expect("the conversion binding");
        assert!(bind < conversion, "{src}: {s}");
        assert!(s.contains(INPUT_CHECK), "{src}: {s}");
        assert!(!s.contains(NO_NA_CHECK), "{src}: {s}");
    }
    for src in [
        "x: AsNumeric",
        "x: DataFrame",
        "x: Option<DataFrame>",
        "x: Result<Either<f64, String>, ()>",
    ] {
        let s = conversion_text(&builder, src);
        assert!(s.contains(NO_NA_CHECK), "{src}: {s}");
        assert!(!s.contains("__mx_input_has_na"), "{src}: {s}");
    }
}

// endregion

/// `Quoted` / `Quosure` parameters (#1835) bind from the argument the R
/// wrapper passed unevaluated, never through `TryFromSexp`: a bare marker
/// returns R's missing-argument error as a conversion condition naming the
/// parameter, `Missing<..>` reads the sentinel as `Missing::Absent`, and
/// the borrow is inferred from the argument slot. No native-borrow query is emitted.
#[test]
fn test_unevaluated_params_bind_from_the_wrapper_argument() {
    let builder = RustConversionBuilder::new();

    let s = conversion_text(&builder, "_cond: Quoted<'a>");
    assert!(
        s.contains("let _cond = match unsafe { :: miniextendr_api :: Quoted :: __mx_from_wrapper_arg (& arg_0) }"),
        "{s}"
    );
    assert!(
        s.contains("arg_check_condition_value (\"argument \\\"cond\\\" is missing, with no default\" , \"cond\" , :: miniextendr_api :: registry :: conversion_error_class () , :: core :: option :: Option :: Some (__miniextendr_call) ,)"),
        "{s}"
    );
    assert!(!s.contains("TryFromSexp"), "{s}");

    let s = conversion_text(&builder, "cols: Missing<Quosure>");
    assert_eq!(
        s,
        "let cols = unsafe { :: miniextendr_api :: Quosure :: __mx_missing_from_wrapper_arg (& arg_0) } ;"
    );

    for src in ["cond: Quoted", "cols: Missing<Quosure<'_>>"] {
        let syn::FnArg::Typed(pat_type) = parse_param(src) else {
            unreachable!()
        };
        let sexp_ident = syn::Ident::new("arg_0", proc_macro2::Span::call_site());
        assert!(
            builder
                .native_borrow_metadata(&pat_type, &sexp_ident)
                .is_none(),
            "{src}"
        );
    }
}

#[test]
fn test_unevaluated_params_bind_in_methods() {
    let builder = RustConversionBuilder::new().with_self_type(syn::parse_quote!(Table));
    let s = conversion_text(&builder, "cond: Quoted");
    assert!(s.contains("Quoted :: __mx_from_wrapper_arg"), "{s}");
    let s = conversion_text(&builder, "cols: Missing<Quosure>");
    assert!(
        s.contains("Quosure :: __mx_missing_from_wrapper_arg"),
        "{s}"
    );
}

/// `LazyDots` (#1892) binds from the frame the R wrapper passed, never through
/// `TryFromSexp`, in every context (a standalone fn and a class method alike),
/// with lifetimes erased. No native-borrow query is emitted.
#[test]
fn test_lazy_dots_binds_from_the_wrapper_frame_in_every_context() {
    for builder in [
        RustConversionBuilder::new(),
        RustConversionBuilder::new().with_self_type(syn::parse_quote!(Table)),
    ] {
        let s = conversion_text(&builder, "rest: LazyDots<'a>");
        assert_eq!(
            s,
            "let rest : LazyDots < '_ > = unsafe { :: miniextendr_api :: LazyDots :: __mx_from_wrapper_arg (& arg_0) } ;"
        );
        let s = conversion_text(&builder, "_rest: miniextendr_api::LazyDots");
        assert_eq!(
            s,
            "let _rest : miniextendr_api :: LazyDots = unsafe { :: miniextendr_api :: LazyDots :: __mx_from_wrapper_arg (& arg_0) } ;"
        );
        let syn::FnArg::Typed(pat_type) = parse_param("rest: LazyDots") else {
            unreachable!()
        };
        let sexp_ident = syn::Ident::new("arg_0", proc_macro2::Span::call_site());
        assert!(
            builder
                .native_borrow_metadata(&pat_type, &sexp_ident)
                .is_none()
        );
    }
}

#[test]
fn borrowed_vector_views_take_a_root_from_the_live_argument_slot() {
    let builder = RustConversionBuilder::new();
    for src in [
        "x: StrVec<'a>",
        "x: miniextendr_api::RCow<'a, i32>",
        "x: std::borrow::Cow<'a, [f64]>",
        "x: Cow<'a, str>",
        "x: Option<Cow<'a, str>>",
        "x: Nullable<std::borrow::Cow<'a, str>>",
        "x: Missing<Option<Cow<'a, str>>>",
        "x: Vec<Cow<'a, str>>",
        "x: Vec<Option<Cow<'a, str>>>",
    ] {
        let code = conversion_text(&builder, src);
        assert!(code.contains("try_from_root"), "{code}");
        assert!(code.contains("__mx_roots_x . rooted (arg_0)"), "{code}");
        assert!(!code.contains("TryFromSexp"), "{code}");
        assert!(code.contains("'_"), "{code}");
        let syn::FnArg::Typed(param) = parse_param(src) else {
            unreachable!()
        };
        let metadata = builder.native_borrow_metadata(&param, &syn::parse_quote!(arg_0));
        let metadata = metadata.unwrap().to_string();
        assert!(metadata.contains("TryFromRoot"), "{metadata}");
        assert!(metadata.contains("NATIVE_BORROW"), "{metadata}");
    }
}

#[test]
fn static_borrowed_parameters_are_refused_at_their_lifetime() {
    let builder = RustConversionBuilder::new();
    for src in [
        "x: StrVec<'static>",
        "x: miniextendr_api::RCow<'static, f64>",
        "x: Cow<'static, str>",
        "x: Option<Cow<'static, str>>",
        "x: Vec<Option<Cow<'static, str>>>",
        "x: &'static [i32]",
        "x: Option<&'static str>",
        "x: Nullable<&'static str>",
        "x: Nullable<Vec<&'static str>>",
    ] {
        let code = conversion_text(&builder, src);
        assert!(code.contains("compile_error"), "{code}");
        assert!(code.contains("cannot be `'static`"), "{code}");
        assert!(!code.contains("try_from_root"), "{code}");
    }
    for src in [
        "x: Cow<'_, str>",
        "x: Option<Cow<'_, str>>",
        "x: &'a [i32]",
        "x: Option<&str>",
    ] {
        let code = conversion_text(&builder, src);
        assert!(!code.contains("compile_error"), "{code}");
    }
}

#[test]
fn main_thread_shared_references_bind_the_argument_root() {
    let builder = RustConversionBuilder::new();
    for ty in [
        "&'a i32",
        "&f64",
        "&u8",
        "&miniextendr_api::RLogical",
        "&Rcomplex",
        "&'a [i32]",
        "&[NativeNewtype]",
        "Option<&i32>",
        "Option<&[f64]>",
        "&'a str",
        "Option<&'a str>",
        "Vec<&'a str>",
        "Vec<Option<&'a [i32]>>",
        "Vec<Vec<&'a i32>>",
        "Option<Vec<Option<Vec<&'a i32>>>>",
        "Nullable<&'a str>",
        "Nullable<&[f64]>",
        "miniextendr_api::Nullable<Vec<&'a str>>",
    ] {
        let source = conversion_text(&builder, &format!("value: {ty}"));
        assert!(source.contains("TryFromRoot"), "{ty}: {source}");
        assert!(
            source.contains("__mx_roots_value . rooted (arg_0)"),
            "{ty}: {source}"
        );
        assert!(!source.contains("TryFromSexp"), "{ty}: {source}");
        let syn::FnArg::Typed(param) = parse_param(&format!("value: {ty}")) else {
            unreachable!()
        };
        // String references have no native alias metadata. Every native
        // reference must retain its metadata through the rooted converter.
        if !ty.contains("str") {
            let metadata = builder.native_borrow_metadata(&param, &syn::parse_quote!(arg_0));
            assert!(metadata.unwrap().to_string().contains("TryFromRoot"));
        }
    }
    for ty in [
        "&mut i32",
        "&mut [i32]",
        "&CustomObject",
        "Option<&mut i32>",
    ] {
        let source = conversion_text(&builder, &format!("value: {ty}"));
        assert!(!source.contains("TryFromRoot"), "{ty}: {source}");
    }
}

#[test]
fn match_arg_slices_keep_owned_selection_storage() {
    let builder = RustConversionBuilder::new().with_match_arg_several_ok("modes".into());
    for ty in ["&[Mode]", "&mut [Mode]"] {
        let source = conversion_text(&builder, &format!("modes: {ty}"));
        assert!(source.contains("match_arg_vec_from_sexp"), "{source}");
        assert!(source.contains("__storage_modes"), "{source}");
        assert!(!source.contains("TryFromRoot"), "{source}");
    }
}

#[test]
fn character_borrows_have_no_native_borrow_metadata() {
    let builder = RustConversionBuilder::new();
    for ty in [
        "&'a str",
        "Option<&'a str>",
        "std::vec::Vec<&'a str>",
        "Vec<core::option::Option<&'a str>>",
    ] {
        let syn::FnArg::Typed(param) = parse_param(&format!("text: {ty}")) else {
            unreachable!()
        };
        assert!(
            owned_string_storage(&param.ty, &syn::parse_quote!(__owned_text)).is_some(),
            "{ty}"
        );
        assert!(
            builder
                .native_borrow_metadata(&param, &syn::parse_quote!(arg_0))
                .is_none()
        );
    }
    // Other reference containers must not be mistaken for character vectors.
    for ty in [
        "Vec<&i32>",
        "Vec<&mut str>",
        "Option<Vec<&str>>",
        "Vec<Vec<&str>>",
    ] {
        let ty: syn::Type = syn::parse_str(ty).unwrap();
        assert!(owned_string_storage(&ty, &syn::parse_quote!(__owned_text)).is_none());
    }
}

/// The read a `coerce` parameter of the mapped type `ty` converts through,
/// as token text.
fn coerced_read(ty: &str) -> String {
    format!(
        "< {ty} as :: miniextendr_api :: from_r :: TryFromSexpCoerced > :: try_from_sexp_coerced"
    )
}
