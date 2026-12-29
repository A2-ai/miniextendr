mod frame_wrappers;
mod generated_std_names;
mod return_markers;

use crate::miniextendr_fn::{MiniextendrFnAttrs, MiniextendrFunctionParsed};
/// `_: ...` (rustc's fix for a bare `...`, #1743) and a bare `...` (which
/// rustc only lets through when the crate allows `varargs_without_pattern`)
/// both bind the synthetic `__miniextendr_dots`.
#[test]
fn parsed_fn_rewrites_unnamed_dots_to_dots_arg() {
    assert_unnamed_dots_rewritten(quote::quote! { fn f(a: i32, _: ...) -> i32 { a } });
    assert_unnamed_dots_rewritten(quote::quote! { fn f(a: i32, ...) -> i32 { a } });
}

fn assert_unnamed_dots_rewritten(item: proc_macro2::TokenStream) {
    let parsed: MiniextendrFunctionParsed = syn::parse2(item).unwrap();

    assert!(parsed.has_dots());
    assert_eq!(parsed.dots_ident().unwrap(), "__miniextendr_dots");
    assert!(parsed.item().sig.variadic.is_none());

    let last = parsed.inputs().last().unwrap();
    let syn::FnArg::Typed(pat_type) = last else {
        panic!("expected a typed arg");
    };
    let syn::Pat::Ident(pat_ident) = pat_type.pat.as_ref() else {
        panic!("expected ident pattern");
    };
    assert_eq!(pat_ident.ident, "__miniextendr_dots");
    // The synthetic binding is recognised as the dots parameter, so it never
    // gets a generated `@param miniextendr_dots` line.
    assert!(parsed.is_dots_param(&pat_ident.ident));

    let syn::Type::Reference(r) = pat_type.ty.as_ref() else {
        panic!("expected reference type");
    };
    let syn::Type::Path(tp) = r.elem.as_ref() else {
        panic!("expected path type");
    };
    assert_eq!(
        tp.path
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect::<Vec<_>>(),
        vec!["miniextendr_api", "dots", "Dots"]
    );
}

#[test]
fn parsed_fn_rewrites_named_dots_to_named_dots_arg() {
    let parsed: MiniextendrFunctionParsed =
        syn::parse2(quote::quote! { fn f(a: i32, dots: ...) -> i32 { a } }).unwrap();

    assert!(parsed.has_dots());
    assert_eq!(parsed.dots_ident().unwrap(), "dots");

    let last = parsed.inputs().last().unwrap();
    let syn::FnArg::Typed(pat_type) = last else {
        panic!("expected a typed arg");
    };
    let syn::Pat::Ident(pat_ident) = pat_type.pat.as_ref() else {
        panic!("expected ident pattern");
    };
    assert_eq!(pat_ident.ident, "dots");
}

#[test]
fn parsed_fn_rewrites_wildcards_and_tracks_per_param_coerce() {
    let parsed: MiniextendrFunctionParsed = syn::parse2(quote::quote! {
        fn f(#[miniextendr(coerce)] _: u16, _: i32) {}
    })
    .unwrap();

    assert!(parsed.has_coerce_attr("__unused0"));
    assert!(!parsed.has_coerce_attr("__unused1"));

    let args: Vec<&syn::FnArg> = parsed.inputs().iter().collect();
    let syn::FnArg::Typed(first) = args[0] else {
        panic!("expected typed arg");
    };
    let syn::Pat::Ident(first_ident) = first.pat.as_ref() else {
        panic!("expected ident pattern");
    };
    assert_eq!(first_ident.ident, "__unused0");
    assert!(
        first.attrs.is_empty(),
        "the per-parameter attribute is consumed"
    );
}

/// The choice parameters of a function are listed in signature order, not in
/// the order of the per-parameter `HashMap` (which differs between maps and
/// between compiler runs). The standalone wrapper emits its write-time
/// `match_arg` entries in this order. Each parse builds a new map; twenty
/// parses coming out in signature order by chance would be about one in 12^20.
#[test]
fn parsed_fn_lists_choice_params_in_signature_order() {
    for _ in 0..20 {
        let parsed: MiniextendrFunctionParsed = syn::parse2(quote::quote! {
            fn f(
                #[miniextendr(match_arg)] zeta: Mode,
                #[miniextendr(choices("x", "y"))] omega: String,
                #[miniextendr(match_arg)] alpha: Mode,
                #[miniextendr(choices("p", "q"))] beta: String,
                #[miniextendr(match_arg)] mid: Mode,
            ) {}
        })
        .unwrap();
        let match_arg: Vec<&str> = parsed.match_arg_params().map(String::as_str).collect();
        assert_eq!(match_arg, ["zeta", "alpha", "mid"]);
        let choices: Vec<&str> = parsed
            .choices_params()
            .map(|(name, _)| name.as_str())
            .collect();
        assert_eq!(choices, ["omega", "beta"]);
    }
}

/// The generated code binds `__mx_*` and `__miniextendr_*` names itself,
/// unnamed dots among them (#1677). Near misses stay parameters.
#[test]
fn parsed_fn_refuses_parameters_with_a_framework_prefix() {
    for (item, name) in [
        (
            quote::quote! { fn f(__miniextendr_dots: i32, _: ...) {} },
            "__miniextendr_dots",
        ),
        (
            quote::quote! { fn f(__miniextendr_dots: i32, ...) {} },
            "__miniextendr_dots",
        ),
        (quote::quote! { fn f(__mx_x: i32) {} }, "__mx_x"),
        (quote::quote! { fn f(__mx_rest: &Dots) {} }, "__mx_rest"),
    ] {
        let err = syn::parse2::<MiniextendrFunctionParsed>(item)
            .err()
            .unwrap()
            .to_string();
        assert!(
            err.contains(&format!("parameter `{name}` starts with `__m")),
            "got: {err}"
        );
    }
    for item in [
        quote::quote! { fn f(_: ...) {} },
        quote::quote! { fn f(__x: i32, _mx_x: i32, __mx: i32, miniextendr_x: i32) {} },
    ] {
        syn::parse2::<MiniextendrFunctionParsed>(item).unwrap();
    }
}

#[test]
fn parsed_fn_errors_on_non_ident_dots_pattern() {
    let err = syn::parse2::<MiniextendrFunctionParsed>(quote::quote! {
        fn f((a, b): ...) {}
    })
    .err()
    .unwrap();

    assert_eq!(
        err.to_string(),
        "variadic pattern must be a simple identifier (`args: ...`) or `_` (`_: ...`)"
    );
}

// region: the `&Dots` parameter at any position

fn inputs_of(sig: &str) -> syn::punctuated::Punctuated<syn::FnArg, syn::token::Comma> {
    syn::parse_str::<syn::Signature>(&format!("fn f({sig})"))
        .unwrap()
        .inputs
}

/// `find_dots_param` finds the `&Dots` parameter by type, wherever it sits,
/// under any path spelling.
#[test]
fn find_dots_param_by_type_at_any_position() {
    use crate::miniextendr_fn::{dots_index, find_dots_param};
    for (sig, ident, index) in [
        ("x: i32, y: f64", None, None),
        ("x: i32, rest: &Dots", Some("rest"), Some(1)),
        ("x: i32, rest: &Dots, flag: bool", Some("rest"), Some(1)),
        ("rest: &Dots, x: i32", Some("rest"), Some(0)),
        (
            "x: i32, rest: &::miniextendr_api::dots::Dots, flag: bool",
            Some("rest"),
            Some(1),
        ),
        (
            "&self, n: i32, rest: &Dots, flag: bool",
            Some("rest"),
            Some(2),
        ),
    ] {
        let inputs = inputs_of(sig);
        let found = find_dots_param(&inputs).expect(sig);
        assert_eq!(found.map(|i| i.to_string()).as_deref(), ident, "{sig}");
        assert_eq!(dots_index(&inputs), index, "{sig}");
    }
}

/// A method for a replacement generic (a name ending in `<-`) takes the new
/// value last, as the R formal `value` (#1853); other generics take any
/// signature.
#[test]
fn replacement_method_takes_value_last() {
    use crate::miniextendr_fn::check_replacement_value_param;
    let check = |generic: &str, sig: &str| {
        check_replacement_value_param(
            generic,
            &inputs_of(sig),
            &Default::default(),
            proc_macro2::Span::call_site(),
        )
        .map_err(|err| err.to_string())
    };
    for (generic, sig) in [
        ("$<-", "x: List, name: &str, value: SEXP"),
        ("[<-", "x: List, i: SEXP, rest: &Dots, value: SEXP"),
        ("names<-", "x: List, _value: Vec<String>"),
        ("[[<-", "&mut self, i: i32, value: f64"),
        ("$", "x: List, name: &str"),
        ("format", "x: SEXP, rest: &Dots"),
        // `NArgs` is no R formal (#1860), so it may follow `value`.
        (
            "[<-",
            "x: SEXP, i: SEXP, j: Missing<SEXP>, value: SEXP, n: NArgs",
        ),
        (
            "[[<-",
            "&mut self, i: i32, value: f64, n: miniextendr_api::NArgs",
        ),
    ] {
        assert_eq!(check(generic, sig), Ok(()), "{generic}: {sig}");
    }
    for (generic, sig, found) in [
        (
            "$<-",
            "x: List, name: &str, v: SEXP",
            "but the last R argument is `v`",
        ),
        (
            "[<-",
            "x: List, i: SEXP, value: SEXP, rest: &Dots",
            "but the last R argument is `...`",
        ),
        (
            "names<-",
            "&mut self",
            "but it takes no new-value parameter",
        ),
        (
            "[<-",
            "x: SEXP, i: SEXP, n: NArgs",
            "but the last R argument is `i`",
        ),
    ] {
        let msg = check(generic, sig).expect_err(sig);
        assert!(
            msg.starts_with(&format!(
                "an S3 method for the replacement generic `{generic}` must take the new value \
                 as its last parameter, named `value`, {found}. R passes the new value as \
                 `value = `"
            )),
            "{msg}"
        );
        assert!(
            msg.contains("`R CMD check` requires the last argument"),
            "{msg}"
        );
    }
}

/// `NArgs` (#1860): at most one per signature, no per-parameter option on it
/// (the function forms and a method's `defaults(..)` / `no_na(..)` alike),
/// and none on an `extern "C-unwind"` function. `&NArgs` and `Option<NArgs>`
/// are no marker, so they are not checked here.
#[test]
fn nargs_parameter_checks() {
    use crate::miniextendr_fn::check_nargs_params;
    let check = |sig: &str, with_options: &[&str]| {
        check_nargs_params(&inputs_of(sig), |name| with_options.contains(&name))
            .map_err(|err| err.to_string())
    };
    for sig in [
        "x: SEXP, n: NArgs",
        "n: miniextendr_api::NArgs, x: SEXP",
        "&self, i: i32, nargs: NArgs",
        "x: SEXP, a: &NArgs, b: Option<NArgs>",
        "x: SEXP",
    ] {
        assert_eq!(check(sig, &[]), Ok(()), "{sig}");
    }
    assert_eq!(check("x: SEXP, n: NArgs", &["x"]), Ok(()));

    let msg = check("x: SEXP, n: NArgs, m: NArgs", &[]).expect_err("two NArgs");
    assert!(
        msg.contains(
            "a `#[miniextendr]` function takes at most one `NArgs` parameter: `n` already \
             receives `nargs()`, and `m` would receive the same count"
        ),
        "{msg}"
    );
    let msg = check("x: SEXP, n: NArgs", &["n"]).expect_err("an option on NArgs");
    assert!(
        msg.contains("do not apply to the `NArgs` parameter `n`: it is no R argument"),
        "{msg}"
    );

    // The method path: `finalize_method_param_attrs` checks the same, with
    // the method-level forms naming the parameter.
    let sig: syn::Signature = syn::parse_quote!(fn at(&self, i: i32, nargs: NArgs));
    let defaults: std::collections::HashMap<String, String> =
        [("nargs".to_string(), "2L".to_string())].into();
    let msg = crate::miniextendr_fn::finalize_method_param_attrs(
        &mut std::collections::HashMap::new(),
        &sig.inputs,
        &[],
        &defaults,
        false,
        proc_macro2::Span::call_site(),
    )
    .expect_err("defaults(nargs = ..)")
    .to_string();
    assert!(msg.contains("the `NArgs` parameter `nargs`"), "{msg}");
    let mut per_param = parse_method_checks(quote::quote! { no_na(nargs) }).expect("parses");
    let msg = crate::miniextendr_fn::finalize_method_param_attrs(
        &mut per_param,
        &sig.inputs,
        &[],
        &std::collections::HashMap::new(),
        false,
        proc_macro2::Span::call_site(),
    )
    .expect_err("no_na(nargs)")
    .to_string();
    assert!(msg.contains("the `NArgs` parameter `nargs`"), "{msg}");

    // An extern function has no generated wrapper to pass `nargs()`; the parse
    // refuses it before the generic "parameters must be SEXP" check.
    let msg = syn::parse2::<MiniextendrFunctionParsed>(quote::quote! {
        #[unsafe(no_mangle)]
        extern "C-unwind" fn C_f(x: SEXP, n: NArgs) -> SEXP { x }
    })
    .err()
    .expect("NArgs on extern")
    .to_string();
    assert!(
        msg.starts_with("`NArgs` on an `extern \"C-unwind\"` function"),
        "{msg}"
    );
}

/// `LazyDots` (#1892): found as the dots by type at any position, at most one
/// `...` with `&Dots`, by value only, no per-parameter option (the function
/// forms and a method's), no `typed_list!`, no trait method.
#[test]
fn lazy_dots_parameter_checks() {
    use crate::miniextendr_fn::{
        DotsKind, check_lazy_dots_params, dots_index, dots_kind, find_dots_param,
        refuse_lazy_dots_in_trait_method, typed_list_on_lazy_dots, validate_param_type,
    };
    for (sig, ident, index) in [
        ("x: i32, rest: LazyDots", Some("rest"), Some(1)),
        ("rest: LazyDots<'_>, x: i32", Some("rest"), Some(0)),
        (
            "&self, n: i32, rest: miniextendr_api::LazyDots, flag: bool",
            Some("rest"),
            Some(2),
        ),
        ("x: i32, rest: &LazyDots", None, None),
    ] {
        let inputs = inputs_of(sig);
        let found = find_dots_param(&inputs).expect(sig);
        assert_eq!(found.map(|i| i.to_string()).as_deref(), ident, "{sig}");
        assert_eq!(dots_index(&inputs), index, "{sig}");
    }
    let ty = |s: &str| syn::parse_str::<syn::Type>(s).unwrap();
    assert_eq!(dots_kind(&ty("LazyDots")), Some(DotsKind::Lazy));
    assert_eq!(dots_kind(&ty("&Dots")), Some(DotsKind::Forced));
    assert_eq!(dots_kind(&ty("&LazyDots")), None);
    assert_eq!(dots_kind(&ty("Option<LazyDots>")), None);
    assert_eq!(DotsKind::Lazy.r_call_arg(), "environment()");
    assert_eq!(DotsKind::Forced.r_call_arg(), "list(...)");

    // One `...` per function, `&Dots` and `LazyDots` together included; two
    // `&Dots` keep their message.
    let msg = find_dots_param(&inputs_of("a: &Dots, b: LazyDots"))
        .expect_err("two dots")
        .to_string();
    assert_eq!(
        msg,
        "a function takes at most one `...`: `a` (`&Dots`) and `b` (`LazyDots`) are both R's \
         `...`; keep one"
    );
    let msg = find_dots_param(&inputs_of("a: &Dots, b: &Dots"))
        .expect_err("two &Dots")
        .to_string();
    assert!(msg.ends_with("both have type `&Dots`; keep one"), "{msg}");

    // By value only, and no option.
    let check = |sig: &str, with_options: &[&str]| {
        check_lazy_dots_params(&inputs_of(sig), |name| with_options.contains(&name))
            .map_err(|err| err.to_string())
    };
    for sig in [
        "x: SEXP, rest: LazyDots",
        "rest: LazyDots<'_>, n: NArgs",
        "x: SEXP, rest: &Dots",
        "x: SEXP, rest: Missing<LazyDots>",
    ] {
        assert_eq!(check(sig, &[]), Ok(()), "{sig}");
    }
    assert_eq!(check("x: SEXP, rest: LazyDots", &["x"]), Ok(()));
    for sig in [
        "rest: &LazyDots",
        "rest: Option<LazyDots>",
        "rest: Vec<LazyDots<'_>>",
    ] {
        let msg = check(sig, &[]).expect_err(sig);
        assert!(
            msg.starts_with("`LazyDots` must be the parameter's whole type, taken by value"),
            "{sig}: {msg}"
        );
    }
    let msg = check("x: SEXP, rest: LazyDots", &["rest"]).expect_err("an option");
    assert!(
        msg.contains("do not apply to the `LazyDots` parameter `rest`: it is R's `...`"),
        "{msg}"
    );
    let msg = validate_param_type(&ty("Missing<LazyDots>"), proc_macro2::Span::call_site())
        .expect_err("Missing<LazyDots>")
        .to_string();
    assert!(
        msg.starts_with("`Missing<LazyDots>` is not a parameter type"),
        "{msg}"
    );

    // The method path: `finalize_method_param_attrs` checks the same.
    let sig: syn::Signature = syn::parse_quote!(fn f(&self, n: i32, rest: LazyDots));
    let mut per_param = parse_method_checks(quote::quote! { no_na(rest) }).expect("parses");
    let msg = crate::miniextendr_fn::finalize_method_param_attrs(
        &mut per_param,
        &sig.inputs,
        &[],
        &std::collections::HashMap::new(),
        false,
        proc_macro2::Span::call_site(),
    )
    .expect_err("no_na(rest)")
    .to_string();
    assert!(msg.contains("the `LazyDots` parameter `rest`"), "{msg}");

    // `typed_list!` validates a forced list.
    assert!(typed_list_on_lazy_dots(&inputs_of("rest: &Dots"), None).is_none());
    let msg = typed_list_on_lazy_dots(&inputs_of("rest: LazyDots"), None)
        .expect("refused")
        .to_string();
    assert!(
        msg.starts_with("`dots = typed_list!(..)` validates the forced"),
        "{msg}"
    );

    // Trait methods, in any shape.
    assert!(refuse_lazy_dots_in_trait_method(&inputs_of("&self, x: i32")).is_ok());
    for sig in ["&self, rest: LazyDots", "&self, rest: &LazyDots"] {
        let msg = refuse_lazy_dots_in_trait_method(&inputs_of(sig))
            .expect_err(sig)
            .to_string();
        assert!(
            msg.starts_with("a trait method cannot take `LazyDots`"),
            "{msg}"
        );
    }
}

/// The RNG guard (#2002): `&RngGuard` turns `rng` on, appears at most once,
/// takes no per-parameter option, and no other shape names the guard; trait
/// methods take none.
#[test]
fn rng_guard_parameter_checks() {
    use crate::miniextendr_fn::{manages_rng, refuse_rng_guard_in_trait_method};
    let check = |sig: &str, rng: Option<bool>, with_options: &[&str]| {
        manages_rng(&inputs_of(sig), rng, |name| with_options.contains(&name))
            .map_err(|err| err.to_string())
    };
    for sig in [
        "rng: &RngGuard, n: i32",
        "n: i32, rng: &'a miniextendr_api::RngGuard, x: f64",
        "&self, rng: &::miniextendr_api::rng::RngGuard",
    ] {
        assert_eq!(check(sig, None, &[]), Ok(true), "{sig}");
        assert_eq!(check(sig, Some(true), &[]), Ok(true), "{sig}");
        let msg = check(sig, Some(false), &[]).expect_err(sig);
        assert!(msg.contains("`rng = false` says not to"), "{msg}");
    }
    assert_eq!(check("n: i32", None, &[]), Ok(false));
    assert_eq!(check("n: i32", Some(false), &[]), Ok(false));
    assert_eq!(check("n: i32", Some(true), &[]), Ok(true));
    assert_eq!(check("n: i32, rng: &RngGuard", None, &["n"]), Ok(true));

    let msg = check("a: &RngGuard, b: &RngGuard", None, &[]).expect_err("two guards");
    assert!(
        msg.starts_with("a `#[miniextendr]` function takes at most one `&RngGuard` parameter"),
        "{msg}"
    );
    let msg = check("n: i32, rng: &RngGuard", None, &["rng"]).expect_err("an option");
    assert!(
        msg.contains("do not apply to the `&RngGuard` parameter `rng`: it is no R argument"),
        "{msg}"
    );
    for sig in [
        "rng: &mut RngGuard",
        "rng: RngGuard",
        "rng: Option<&RngGuard>",
    ] {
        let msg = check(sig, None, &[]).expect_err(sig);
        assert!(
            msg.starts_with("take the RNG guard as `&RngGuard`"),
            "{sig}: {msg}"
        );
    }

    // Trait methods, in any shape.
    assert!(refuse_rng_guard_in_trait_method(&inputs_of("&self, x: i32")).is_ok());
    for sig in ["&self, rng: &RngGuard", "rng: &mut RngGuard"] {
        let msg = refuse_rng_guard_in_trait_method(&inputs_of(sig))
            .expect_err(sig)
            .to_string();
        assert!(
            msg.starts_with("a trait method cannot take `&RngGuard`"),
            "{msg}"
        );
    }
}

/// Keep the number of linkme type checks independent of the calling convention.
#[test]
fn one_registration_per_free_function() {
    use quote::quote;
    for (attr, calls) in [(quote!(), 2), (quote!(c_symbol = "FUNCTION"), 1)] {
        let expanded = super::expand_fn(attr, quote! { pub fn sample(x: i32) -> i32 { x } });
        let tokens = normalize_tokens(expanded);
        assert_eq!(tokens.matches("distributed_slice(").count(), 1, "{tokens}");
        assert!(tokens.contains("registry::MX_FREE_FUNCTIONS"), "{tokens}");
        assert_eq!(
            tokens.matches("sys::R_CallMethodDef{").count(),
            calls,
            "{tokens}"
        );
    }
}

/// A function that takes the guard has the wrapper `rng` gives it, in C and in
/// R: the state is loaded, passed, and saved after a panic too.
#[test]
fn rng_guard_parameter_is_the_rng_option() {
    use quote::quote;
    let item = quote!(
        pub fn draw(n: i32, rng: &RngGuard) -> f64 {
            rng.unif_rand()
        }
    );
    let expand = |attr| {
        let expanded: proc_macro2::TokenStream = super::expand_fn(attr, item.clone());
        normalize_tokens(expanded)
    };
    let tokens = expand(quote!());
    assert_eq!(tokens, expand(quote!(rng)));
    assert!(tokens.contains("PutRNGstate"), "{tokens}");
}

// region: rng(seed = ..) (#2198)

/// The R wrapper text of an expansion: the string literal that defines a
/// function.
fn r_wrapper_text(tokens: proc_macro2::TokenStream) -> Option<String> {
    tokens.into_iter().find_map(|tree| match tree {
        proc_macro2::TokenTree::Group(group) => r_wrapper_text(group.stream()),
        proc_macro2::TokenTree::Literal(lit) => {
            syn::parse2::<syn::LitStr>(proc_macro2::TokenTree::Literal(lit).into())
                .ok()
                .map(|lit| lit.value())
                .filter(|text| text.contains(" <- function("))
        }
        _ => None,
    })
}

/// The `#[miniextendr]` R wrapper of the function `item`.
fn fn_r_wrapper(attr: proc_macro2::TokenStream, item: proc_macro2::TokenStream) -> String {
    let expanded: proc_macro2::TokenStream = super::expand_fn(attr, item);
    r_wrapper_text(expanded.clone()).unwrap_or_else(|| panic!("no R wrapper in\n{expanded}"))
}

/// Where the guards stay in R (here `call = none`, which passes the arguments),
/// a lone integer vector's whole-number scan is left to the conversion, and
/// only there.
#[test]
fn integer_vector_scan_stays_before_other_work() {
    use quote::quote;

    let one = quote! { pub fn f(x: Vec<i64>) {} };
    let wrapper = fn_r_wrapper(quote!(call = none, preconditions), one.clone());
    assert!(
        wrapper.contains("!is.object(x) || all(is.na(x) | x == trunc(x))"),
        "{wrapper}"
    );
    let shadowed = fn_r_wrapper(
        quote!(call = none, preconditions, coerce),
        quote! { pub fn f(#[miniextendr(r_name = "is.object")] x: Vec<i32>) {} },
    );
    assert!(
        shadowed.contains("!base::is.object(is.object)"),
        "{shadowed}"
    );

    for (attrs, item) in [
        (
            quote!(call = none, preconditions),
            quote! { pub fn f(x: Vec<i64>, y: i32) {} },
        ),
        (
            quote!(call = none, preconditions),
            quote! { pub fn f(y: i32, x: Vec<i64>) {} },
        ),
        (
            quote!(call = none, preconditions),
            quote! { pub fn f(#[miniextendr(no_na)] x: Vec<i64>) {} },
        ),
        (
            quote!(call = none, preconditions),
            quote! { pub fn f(x: Vec<u16>) {} },
        ),
        (
            quote!(call = none, preconditions, coerce),
            quote! { pub fn f(x: i32) {} },
        ),
        (
            quote!(call = none, preconditions, r_post_checks = "stop('later')"),
            one.clone(),
        ),
        (quote!(call = none, preconditions, rng), one.clone()),
        (quote!(call = none, preconditions, check_interrupt), one),
    ] {
        let wrapper = fn_r_wrapper(attrs, item);
        assert!(
            wrapper.contains("all(is.na(x) | x == trunc(x))"),
            "{wrapper}"
        );
        assert!(!wrapper.contains("is.object(x)"), "{wrapper}");
    }
}

/// The `compile_error!` messages `#[miniextendr]` gives for the function
/// `item`.
fn fn_compile_errors(
    attr: proc_macro2::TokenStream,
    item: proc_macro2::TokenStream,
) -> Vec<String> {
    fn messages(tokens: proc_macro2::TokenStream, out: &mut Vec<String>) {
        let mut after_compile_error = false;
        for tree in tokens {
            match tree {
                proc_macro2::TokenTree::Ident(ident) => {
                    after_compile_error = ident == "compile_error";
                }
                proc_macro2::TokenTree::Group(group) if after_compile_error => {
                    let lit: syn::LitStr = syn::parse2(group.stream()).expect("a message");
                    out.push(lit.value());
                    after_compile_error = false;
                }
                proc_macro2::TokenTree::Group(group) => messages(group.stream(), out),
                _ => {}
            }
        }
    }
    let expanded: proc_macro2::TokenStream = super::expand_fn(attr, item);
    let mut out = Vec::new();
    messages(expanded, &mut out);
    out
}

/// Under `rng(seed = <param>)` a standalone wrapper writes the seed contract
/// of `stats::simulate()`: the prelude after the argument checks, with no
/// type check on the seed (`set.seed()` validates it), and the `seed`
/// attribute on the result, which the function reaches only when its frame
/// entry raised no condition (it passes its frame). The function spells
/// `preconditions, no_coerce, no_strict`: the argument checks are part of
/// the contract, so the snapshot holds whatever the
/// `no-preconditions-default`, `coerce-default` and `strict-default`
/// features of this build say.
#[test]
fn rng_seed_standalone_wrapper() {
    let wrapper = fn_r_wrapper(
        quote::quote!(rng(seed = seed), preconditions, no_coerce, no_strict),
        quote::quote! {
            pub fn seeded_draws(
                n: i32,
                #[miniextendr(default = "NULL")] seed: Option<i64>,
                rng: &RngGuard,
            ) -> Vec<f64> {
                unimplemented!()
            }
        },
    );
    insta::assert_snapshot!(wrapper);
    let at = |needle: &str| {
        wrapper
            .find(needle)
            .unwrap_or_else(|| panic!("no `{needle}` in\n{wrapper}"))
    };
    assert!(at(".miniextendr_arg_error(\"n\"") < at("if (!exists(\".Random.seed\""));
    assert!(at("set.seed(seed)") < at(".val <- .Call("));
    assert!(at(".val <- .Call(") < at("attr(.val, \"seed\") <-"));
    assert!(
        !wrapper.contains(".miniextendr_arg_error(\"seed\""),
        "the seed has no type check\n{wrapper}"
    );
}

#[test]
fn rng_seed_keeps_the_authors_param_doc() {
    let wrapper = fn_r_wrapper(
        quote::quote!(rng(seed = seed)),
        quote::quote! {
            /// @param seed A required integer seed.
            pub fn seeded_draw(seed: i32, rng: &RngGuard) -> f64 {
                unimplemented!()
            }
        },
    );
    assert!(
        wrapper.contains("@param seed A required integer seed."),
        "{wrapper}"
    );
    assert_eq!(wrapper.matches("@param seed ").count(), 1, "{wrapper}");
}

/// The same contract on an `s3(...)` method, the `simulate()` method's shape,
/// with the same options spelled.
#[test]
fn rng_seed_s3_method_wrapper() {
    let wrapper = fn_r_wrapper(
        quote::quote!(
            rng(seed = seed),
            s3(generic = "simulate", class = "mx_fit"),
            preconditions,
            no_coerce,
            no_strict
        ),
        quote::quote! {
            pub fn simulate_mx_fit(
                _object: SEXP,
                #[miniextendr(default = "1")] nsim: usize,
                #[miniextendr(default = "NULL")] seed: Option<i64>,
                _dots: &Dots,
                rng: &RngGuard,
            ) -> Vec<f64> {
                unimplemented!()
            }
        },
    );
    insta::assert_snapshot!(wrapper);
    assert!(
        wrapper.contains("simulate.mx_fit <- function(object, nsim = 1, seed = NULL, ...)"),
        "{wrapper}"
    );
}

/// Plain `rng` keeps its wrapper: no seed contract.
#[test]
fn rng_without_seed_writes_no_contract() {
    let wrapper = fn_r_wrapper(
        quote::quote!(rng),
        quote::quote! {
            pub fn draws(n: i32, seed: Option<i64>, rng: &RngGuard) -> Vec<f64> {
                unimplemented!()
            }
        },
    );
    for needle in [
        ".Random.seed",
        "set.seed",
        "attr(.val, \"seed\")",
        ".mx_rng_state",
    ] {
        assert!(!wrapper.contains(needle), "`{needle}` in\n{wrapper}");
    }
}

/// `rng(seed = ..)` names an R argument the wrapper evaluates, on a function
/// whose result can carry the attribute; every problem is reported at once.
#[test]
fn rng_seed_refusals() {
    let errors = |attr: proc_macro2::TokenStream, item: proc_macro2::TokenStream| {
        fn_compile_errors(attr, item)
    };
    let both = errors(
        quote::quote!(rng(seed = sed)),
        quote::quote! { pub fn f(seed: Option<i64>) {} },
    );
    assert_eq!(both.len(), 2, "{both:?}");
    assert!(
        both[0].starts_with("`rng(seed = sed)` names no parameter of this function"),
        "{both:?}"
    );
    assert!(
        both[1].starts_with("`rng(seed = ..)` records the seed in the result's `seed` attribute"),
        "{both:?}"
    );
    for (seed, item) in [
        (
            quote::quote!(rng),
            quote::quote! { pub fn f(n: i32, rng: &RngGuard) -> f64 { 0.0 } },
        ),
        (
            quote::quote!(dots),
            quote::quote! { pub fn f(dots: &Dots) -> f64 { 0.0 } },
        ),
        (
            quote::quote!(n),
            quote::quote! { pub fn f(n: NArgs) -> f64 { 0.0 } },
        ),
        (
            quote::quote!(expr),
            quote::quote! { pub fn f(expr: Quoted) -> f64 { 0.0 } },
        ),
    ] {
        let found = errors(quote::quote!(rng(seed = #seed)), item);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].contains("needs an R argument the wrapper evaluates"),
            "{found:?}"
        );
    }
    for item in [
        quote::quote! { pub fn f(seed: Option<i64>) -> Result<(), String> { Ok(()) } },
        quote::quote! { pub fn f(seed: Option<i64>) -> Invisible<()> { Invisible(()) } },
    ] {
        let found = errors(quote::quote!(rng(seed = seed)), item);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("a unit return is `NULL`"), "{found:?}");
    }

    // The option's own spelling.
    for (attr, message) in [
        (
            quote::quote!(rng(sed = seed)),
            "unknown `rng(...)` option; expected `seed = <parameter>`",
        ),
        (
            quote::quote!(rng()),
            "`rng(...)` takes `seed = <parameter>`",
        ),
        (
            quote::quote!(rng(seed = "seed")),
            "`rng(seed = ..)` names the seed parameter by its Rust name",
        ),
        (
            quote::quote!(rng(seed = a, seed = b)),
            "`seed` is set more than once",
        ),
    ] {
        let err = match syn::parse2::<MiniextendrFnAttrs>(attr) {
            Ok(_) => panic!("accepted: {message}"),
            Err(err) => err.to_string(),
        };
        assert!(err.starts_with(message), "{err}");
    }
    let attrs: MiniextendrFnAttrs =
        syn::parse2(quote::quote!(rng(seed = seed), rng = false)).expect("parses");
    assert_eq!(attrs.rng, Some(true), "`rng(seed = ..)` implies `rng`");
}

// endregion

// region: explicit class wrapping of free functions (#2265)

/// A free function's `WrapAs*` return names its class through the write-time
/// class registry, so the class's `class = "..."` rename applies; the marker
/// and the attribute spelling agree. A bare class return stays an unclassed
/// pointer.
#[test]
fn free_function_wraps_name_the_class_through_the_registry() {
    let marker = fn_r_wrapper(
        quote::quote!(),
        quote::quote! {
            pub fn make_engine() -> WrapAsS3<Engine> { unimplemented!() }
        },
    );
    let attribute = fn_r_wrapper(
        quote::quote!(wrap = "s3"),
        quote::quote! {
            pub fn make_engine() -> Engine { unimplemented!() }
        },
    );
    let wrap = "structure(.val, class = \".__MX_CLASS_REF_OR_BARE_Engine__\")";
    assert!(marker.contains(wrap), "{marker}");
    assert!(attribute.contains(wrap), "{attribute}");

    let r6 = fn_r_wrapper(
        quote::quote!(),
        quote::quote! {
            pub fn make_board() -> Option<WrapAsR6<Board>> { unimplemented!() }
        },
    );
    assert!(
        r6.contains("if (is.null(.val)) NULL else .__MX_CLASS_REF_CTOR.Board__$new(.ptr = .val)"),
        "{r6}"
    );

    let bare = fn_r_wrapper(
        quote::quote!(),
        quote::quote! {
            pub fn make_bare() -> Engine { unimplemented!() }
        },
    );
    assert!(!bare.contains("__MX_CLASS_REF"), "{bare}");
}

// endregion

/// A function takes at most one `...`: two `&Dots` parameters, or Rust `...`
/// next to an explicit `&Dots`, are compile errors.
#[test]
fn parsed_fn_refuses_a_second_dots_parameter() {
    let err = |tokens: proc_macro2::TokenStream| {
        syn::parse2::<MiniextendrFunctionParsed>(tokens)
            .err()
            .expect("must be rejected")
            .to_string()
    };
    let msg = err(quote::quote! { fn f(x: i32, a: &Dots, b: &Dots) {} });
    assert!(
        msg.contains("a function takes at most one `...`: `a` and `b` both have type `&Dots`"),
        "{msg}"
    );
    let msg = err(quote::quote! { fn f(a: &Dots, ...) {} });
    assert!(
        msg.contains("this function already takes `...` as `a: &Dots`; remove one of them"),
        "{msg}"
    );
    let msg = err(quote::quote! { fn f(a: &Dots, more: ...) {} });
    assert!(msg.contains("already takes `...` as `a: &Dots`"), "{msg}");
}

/// An explicit `&Dots` parameter is the dots wherever it sits: the rewrite
/// leaves it alone, and it is the dots binding (no `@param` filler, main
/// thread, `dots_typed` source).
#[test]
fn parsed_fn_explicit_dots_at_any_position() {
    for tokens in [
        quote::quote! { fn f(x: i32, rest: &Dots) {} },
        quote::quote! { fn f(x: i32, rest: &Dots, flag: bool) {} },
        quote::quote! { fn f(rest: &Dots, x: i32) {} },
    ] {
        let parsed: MiniextendrFunctionParsed = syn::parse2(tokens.clone()).expect("parses");
        assert!(parsed.has_dots(), "{tokens}");
        assert_eq!(parsed.dots_ident().unwrap(), "rest", "{tokens}");
        let rest = syn::Ident::new("rest", proc_macro2::Span::call_site());
        assert!(parsed.is_dots_param(&rest), "{tokens}");
        let x = syn::Ident::new("x", proc_macro2::Span::call_site());
        assert!(!parsed.is_dots_param(&x), "{tokens}");
        // The rewrite added no parameter: the signature is the user's.
        let original = syn::parse2::<syn::ItemFn>(tokens.clone()).unwrap();
        assert_eq!(parsed.inputs(), &original.sig.inputs, "{tokens}");
    }
}

/// The standalone wrapper of a middle `&Dots`: `...` / `list(...)` at its
/// position, the formal after it keeping its default.
#[test]
fn parsed_fn_mid_dots_formals_and_call_args() {
    let parsed: MiniextendrFunctionParsed = syn::parse2(quote::quote! {
        fn probe(x: i32, rest: &Dots, #[miniextendr(default = "FALSE")] flag: bool) -> i32 {
            x
        }
    })
    .expect("parses");
    let builder = crate::r_wrapper_builder::RArgumentBuilder::new(parsed.inputs())
        .with_defaults(parsed.param_defaults());
    assert_eq!(builder.build_formals(), "x, ..., flag = FALSE");
    assert_eq!(builder.build_call_args(), "x, list(...), flag");
}

/// A default on a parameter with leading underscores is its formal's: the
/// defaults, keyed by Rust name, are keyed by formal for the builder
/// (`Formals::rekey`), so `_seed`'s is `seed`'s.
#[test]
fn parsed_fn_default_on_an_underscored_param() {
    let parsed: MiniextendrFunctionParsed = syn::parse2(quote::quote! {
        fn probe(
            #[miniextendr(default = "NULL")] _seed: Option<i64>,
            #[miniextendr(default = "1L")] __n: i32,
        ) -> i32 {
            0
        }
    })
    .expect("parses");
    let formals = parsed.formals();
    let builder = crate::r_wrapper_builder::RArgumentBuilder::new(parsed.inputs())
        .with_formals(formals.clone())
        .with_defaults(formals.rekey(parsed.param_defaults()));
    assert_eq!(builder.build_formals(), "seed = NULL, n = 1L");
}

// endregion

/// A parameter whose R argument (leading underscores dropped) is an R reserved
/// word, starts with a digit, or repeats another parameter's is a compile
/// error: the wrappers file would not parse. Dots become `...` and are exempt.
#[test]
fn parsed_fn_rejects_unparsable_r_formals() {
    let err = |tokens: proc_macro2::TokenStream| {
        syn::parse2::<MiniextendrFunctionParsed>(tokens)
            .err()
            .expect("must be rejected")
            .to_string()
    };
    for (tokens, formal) in [
        (
            quote::quote!(
                fn f(_if: i32) {}
            ),
            "if",
        ),
        (
            quote::quote!(
                fn f(r#in: i32) {}
            ),
            "in",
        ),
        (
            quote::quote!(
                fn f(_for: i32) {}
            ),
            "for",
        ),
        (
            quote::quote!(
                fn f(__function: i32) {}
            ),
            "function",
        ),
        (
            quote::quote!(
                fn f(_TRUE: bool) {}
            ),
            "TRUE",
        ),
        (
            quote::quote!(
                fn f(_NA_integer_: i32) {}
            ),
            "NA_integer_",
        ),
    ] {
        let msg = err(tokens);
        assert!(
            msg.contains(&format!(
                "becomes the R argument `{formal}`, which is an R reserved word"
            )) && msg.contains(&format!("for example `{formal}_`")),
            "{msg}"
        );
    }
    let msg = err(quote::quote!(
        fn f(_1: i32) {}
    ));
    assert!(
        msg.contains("parameter `_1` becomes the R argument `1`, which starts with a digit"),
        "{msg}"
    );
    let msg = err(quote::quote!(
        fn f(x: i32, _x: i32) {}
    ));
    assert!(
        msg.contains("parameters `x` and `_x` both become the R argument `x`"),
        "{msg}"
    );
    let msg = err(quote::quote!(
        fn f(__: i32, ___: i32) {}
    ));
    assert!(msg.contains("both become the R argument `arg`"), "{msg}");

    // Words that are only reserved in Rust, spelled raw, and names that merely
    // contain a reserved word are fine; so is a dots binding named like one.
    for tokens in [
        quote::quote!(
            fn f(r#type: i32, r#match: i32, iffy: i32, if_: i32) {}
        ),
        quote::quote!(
            fn f(x: i32, _if: ...) {}
        ),
        quote::quote!(
            fn f(_self: i32, _private: i32) {}
        ),
    ] {
        syn::parse2::<MiniextendrFunctionParsed>(tokens).expect("accepted");
    }
}

/// An `@export` tag on a function that is not `pub` is refused, unless
/// `export` asks for it (#1770). The wrappers of the accepted ones carry the
/// tag as before.
/// A method of `pkg::generic` with an `@export` tag is registered once, when
/// `pkg` loads. roxygen2 would write a second, immediate registration for the
/// tag, and the package would not load.
#[test]
fn export_tag_on_a_delayed_s3_method_is_its_registration() {
    for (attr, tags) in [
        (
            quote::quote!(s3(generic = "generics::augment", class = "my_fit")),
            quote::quote! {
                /// Augment.
                /// @export
            },
        ),
        (
            quote::quote!(r_name = "augment.my_fit"),
            quote::quote! {
                /// Augment.
                /// @export
                /// @exportS3Method generics::augment my_fit
            },
        ),
    ] {
        let expanded: proc_macro2::TokenStream = super::expand_fn(
            attr.clone(),
            quote::quote! { #tags pub fn augment_my_fit(x: SEXP, _dots: ...) -> SEXP { x } },
        );
        let wrapper = r_wrapper_text(expanded).expect("an R wrapper");
        let exports: Vec<&str> = wrapper
            .lines()
            .filter(|line| line.starts_with("#' @export"))
            .collect();
        assert_eq!(
            exports,
            ["#' @exportS3Method generics::augment my_fit"],
            "{attr}: {wrapper}"
        );
    }
}

#[test]
fn export_tag_needs_pub_or_the_export_option() {
    let expand = |attr: proc_macro2::TokenStream, item: proc_macro2::TokenStream| {
        let expanded: proc_macro2::TokenStream = super::expand_fn(attr, item);
        expanded.to_string()
    };
    for (attr, item) in [
        (
            quote::quote!(),
            quote::quote! {
                /// Add one.
                /// @export
                fn add_one(x: i32) -> i32 { x }
            },
        ),
        (
            quote::quote!(),
            quote::quote! {
                /** Add one.
                    @export */
                pub(crate) fn add_one(x: i32) -> i32 { x }
            },
        ),
        (
            quote::quote!(doc = "@title Add one\n@export"),
            quote::quote! {
                fn add_one(x: i32) -> i32 { x }
            },
        ),
    ] {
        let expanded = expand(attr, item);
        assert!(
            expanded.contains("compile_error")
                && expanded.contains("`add_one` has an `@export` tag but is not `pub`")
                && expanded.contains("`#[miniextendr(export)]`"),
            "{expanded}"
        );
    }
    for (attr, item, exported) in [
        (
            quote::quote!(),
            quote::quote! {
                /// Add one.
                /// @export
                pub fn add_one(x: i32) -> i32 { x }
            },
            true,
        ),
        (
            quote::quote!(export),
            quote::quote! {
                /// Add one.
                /// @export
                fn add_one(x: i32) -> i32 { x }
            },
            true,
        ),
        // `doc` replaces the comment, tag included.
        (
            quote::quote!(doc = "@title Add one"),
            quote::quote! {
                /// @export
                fn add_one(x: i32) -> i32 { x }
            },
            false,
        ),
        // A mention inside a line is no tag.
        (
            quote::quote!(),
            quote::quote! {
                /// Add one; there is no @export here.
                fn add_one(x: i32) -> i32 { x }
            },
            false,
        ),
    ] {
        let wrapper = fn_r_wrapper(attr, item);
        assert_eq!(wrapper.contains("#' @export"), exported, "{wrapper}");
    }
}

// region: per-parameter preconditions (#1566 §2)

fn parsed_fn(tokens: proc_macro2::TokenStream) -> MiniextendrFunctionParsed {
    syn::parse2::<MiniextendrFunctionParsed>(tokens).expect("should parse")
}

fn arg_types(inputs: &syn::punctuated::Punctuated<syn::FnArg, syn::token::Comma>) -> Vec<String> {
    inputs
        .iter()
        .filter_map(|arg| match arg {
            syn::FnArg::Typed(pt) => Some(crate::type_inspect::type_display(&pt.ty)),
            syn::FnArg::Receiver(_) => None,
        })
        .collect()
}

#[test]
fn conversion_markers_keep_missing_and_select_the_reader_before_defaults() {
    let parsed = parsed_fn(quote::quote! {
        fn f(
            #[miniextendr(strict)] a: Checked<Strict<i64>>,
            #[miniextendr(coerce)] b: Lax<u64>,
            c: Missing<Strict<usize>>,
            d: Missing<Lax<i32>>,
            #[miniextendr(no_strict)] e: i64,
            #[miniextendr(no_coerce)] f: i64,
        ) {}
    });
    assert_eq!(
        arg_types(parsed.inputs()),
        ["i64", "u64", "Missing<usize>", "Missing<i32>", "i64", "i64"]
    );
    let policy = |name| parsed.param_attrs(name).unwrap().conversion;
    for default in [true, false] {
        let strict = |name| {
            policy(name)
                .strict_input(default, &syn::parse_quote!(i64), &syn::parse_quote!(value))
                .is_some()
        };
        for name in ["a", "c"] {
            assert!(strict(name));
            assert!(!policy(name).coerce(default));
        }
        for name in ["b", "d"] {
            assert!(!strict(name));
            assert!(policy(name).coerce(default));
        }
        assert!(!strict("e"));
        assert_eq!(policy("e").coerce(default), default);
        assert_eq!(strict("f"), default);
        assert!(!policy("f").coerce(default));
    }
}

/// `Checked<T>` / `Unchecked<T>` are peeled once, at parse: `inputs()` (what
/// the R wrapper, the checks and the conversion see) has the inner type, the
/// re-emitted item keeps the marker, and the marker is the parameter's
/// precondition decision.
#[test]
fn parsed_fn_peels_param_markers() {
    use crate::type_inspect::ParamMarker;
    let parsed = parsed_fn(quote::quote! {
        fn f(n: Checked<i32>, xs: miniextendr_api::Unchecked<Vec<f64>>, tol: f64, s: Checked<&str>) {}
    });
    assert_eq!(
        arg_types(parsed.inputs()),
        ["i32", "Vec<f64>", "f64", "&str"]
    );
    assert_eq!(
        arg_types(&parsed.item().sig.inputs),
        [
            "Checked<i32>",
            "miniextendr_api::Unchecked<Vec<f64>>",
            "f64",
            "Checked<&str>"
        ]
    );
    assert_eq!(
        parsed.param_markers(),
        [
            ("n".to_string(), vec![ParamMarker::Checked]),
            ("xs".to_string(), vec![ParamMarker::Unchecked]),
            ("s".to_string(), vec![ParamMarker::Checked]),
        ]
    );
    let prec = |p: &str| parsed.param_attrs(p).and_then(|a| a.preconditions);
    assert_eq!(prec("n"), Some(true));
    assert_eq!(prec("xs"), Some(false));
    assert_eq!(prec("tol"), None);
    assert_eq!(prec("s"), Some(true));
}

/// The per-parameter `preconditions` / `no_preconditions`: bare, last one
/// wins across one attribute and across several, next to the other options,
/// and one decision with an agreeing marker.
#[test]
fn parsed_fn_per_param_preconditions_last_wins() {
    let parsed = parsed_fn(quote::quote! {
        fn f(
            #[miniextendr(preconditions)] a: i32,
            #[miniextendr(no_preconditions)] b: f64,
            #[miniextendr(preconditions, no_preconditions)] c: i32,
            #[miniextendr(no_preconditions)]
            #[miniextendr(preconditions)]
            d: i32,
            #[miniextendr(preconditions)] e: Checked<i32>,
            #[miniextendr(no_na, no_preconditions)] g: Vec<f64>,
            #[miniextendr(coerce, preconditions)] h: Checked<u16>,
        ) {}
    });
    let prec = |p: &str| parsed.param_attrs(p).and_then(|a| a.preconditions);
    assert_eq!(prec("a"), Some(true));
    assert_eq!(prec("b"), Some(false));
    assert_eq!(prec("c"), Some(false));
    assert_eq!(prec("d"), Some(true));
    assert_eq!(prec("e"), Some(true));
    assert_eq!(prec("g"), Some(false));
    assert!(parsed.param_attrs("g").unwrap().checks.no_na);
    assert_eq!(prec("h"), Some(true));
    assert!(parsed.has_coerce_attr("h"));
    // The keyword leaves no attribute on the re-emitted parameter.
    assert!(
        parsed
            .item()
            .sig
            .inputs
            .iter()
            .all(|arg| matches!(arg, syn::FnArg::Typed(pt) if pt.attrs.is_empty()))
    );
}

/// Every rank-1 spelling that cannot be honoured, with the error that says why.
#[test]
fn parsed_fn_precondition_spelling_errors() {
    for (tokens, expected) in [
        (
            quote::quote! { fn f(#[miniextendr(no_preconditions)] n: Checked<i32>) {} },
            "the `Checked` parameter `n` keeps the R-side type checks but \
             `#[miniextendr(no_preconditions)]` drops them; keep one of them",
        ),
        (
            quote::quote! { fn f(#[miniextendr(preconditions)] n: Unchecked<i32>) {} },
            "the `Unchecked` parameter `n` drops the R-side type checks but \
             `#[miniextendr(preconditions)]` keeps them",
        ),
        (
            quote::quote! { fn f(x: Checked<SEXP>) {} },
            "`Checked<SEXP>` on parameter `x`: `SEXP` has no R-side type check to keep or drop",
        ),
        (
            quote::quote! { fn f(#[miniextendr(no_preconditions)] x: Missing<i32>) {} },
            "`#[miniextendr(no_preconditions)]` on parameter `x`: `Missing<i32>` has no R-side type check",
        ),
        (
            quote::quote! { fn f(x: Unchecked<ExternalPtr<Foo>>) {} },
            "`ExternalPtr<Foo>` has no R-side type check",
        ),
        (
            quote::quote! { fn f(x: i32, #[miniextendr(preconditions)] rest: &Dots) {} },
            "`&Dots` has no R-side type check",
        ),
        // An `Either` has no type-derived check (its `no_na` is checked in
        // Rust, after the conversion), so no rank-1 spelling meets `no_na`.
        (
            quote::quote! { fn f(x: Checked<Either<AsNumeric, DataFrame>>) {} },
            "`Checked<Either<AsNumeric, DataFrame>>` on parameter `x`: \
             `Either<AsNumeric, DataFrame>` has no R-side type check to keep or drop",
        ),
        (
            quote::quote! {
                fn f(#[miniextendr(no_na, no_preconditions)] x: Either<AsNumeric, DataFrame>) {}
            },
            "`#[miniextendr(no_preconditions)]` on parameter `x`: \
             `Either<AsNumeric, DataFrame>` has no R-side type check",
        ),
        // The `= bool` form is the function attribute's; alone or next to a
        // parameter option, it is an error, not a silently dropped decision.
        (
            quote::quote! { fn f(#[miniextendr(preconditions = false)] x: f64) {} },
            "`preconditions = ...` on a parameter",
        ),
        (
            quote::quote! { fn f(#[miniextendr(no_na, no_preconditions = true)] x: f64) {} },
            "`no_preconditions = ...` on a parameter",
        ),
        (
            quote::quote! { fn f(#[miniextendr(match_arg)] mode: Checked<Mode>) {} },
            "`Checked<Mode>` on parameter `mode`: a match_arg/choices parameter is validated by \
             `match.arg()`",
        ),
        (
            quote::quote! {
                fn f(#[miniextendr(choices("a", "b"), no_preconditions)] mode: String) {}
            },
            "`#[miniextendr(no_preconditions)]` on parameter `mode`: a match_arg/choices parameter",
        ),
        (
            quote::quote! { fn f(x: Option<Checked<i32>>) {} },
            "put `Checked` outermost: `Checked<Option<T>>`",
        ),
        (
            quote::quote! { fn f(x: Checked<Unchecked<i32>>) {} },
            "at most one precondition marker per parameter",
        ),
        (
            quote::quote! { extern "C-unwind" fn f(x: Checked<i32>) -> SEXP { x } },
            "`Checked<T>` on an `extern \"C-unwind\"` function",
        ),
    ] {
        let err = param_attr_error(tokens);
        assert!(err.contains(expected), "expected `{expected}` in: {err}");
    }
}

/// A marker's rebinding follows the parameter's last statement: the
/// conversion, its `no_na` check and its lifetime binding.
#[test]
fn param_marker_rebind_follows_the_last_statement() {
    use crate::type_inspect::ParamMarker;
    let builder = crate::RustConversionBuilder::new()
        .with_param_markers("s".into(), vec![ParamMarker::Checked])
        .with_param_markers("n".into(), vec![ParamMarker::Unchecked])
        .with_no_na("n".into(), None);
    let pat = |tokens: proc_macro2::TokenStream| -> syn::PatType { syn::parse2(tokens).unwrap() };
    let sexp: syn::Ident = syn::parse_quote!(arg_0);
    let rebind_s = "let s = :: miniextendr_api :: Checked (s) ;";
    let rebind_n = "let n = :: miniextendr_api :: Unchecked (n) ;";

    let main = builder.build_conversion(&pat(quote::quote!(s: &str)), &sexp);
    assert_eq!(main.last().unwrap().to_string(), rebind_s);

    let stmts = builder.build_conversion(&pat(quote::quote!(n: f64)), &sexp);
    assert_eq!(stmts.len(), 4, "conversion, no_na check, lifetime, rebind");
    assert!(stmts[1].to_string().contains("__mx_has_na"));
    assert!(stmts[2].to_string().contains("__mx_bind_call"));
    assert_eq!(stmts[3].to_string(), rebind_n);
    // The conversion names the inner type in `e$rust_type`.
    assert!(stmts[0].to_string().contains("\"f64\""), "{}", stmts[0]);

    let unmarked = builder.build_conversion(&pat(quote::quote!(x: i32)), &sexp);
    assert!(
        unmarked
            .iter()
            .all(|t| !t.to_string().contains("from_inner"))
    );
}

/// `NonNa<T>` peels like the precondition markers, in its own family, and is
/// the parameter's `no_na` check: alone, under `Unchecked`, and next to the
/// `no_na(message = ..)` keyword.
#[test]
fn parsed_fn_non_na_marker_is_no_na() {
    use crate::type_inspect::ParamMarker;
    let parsed = parsed_fn(quote::quote! {
        fn f(
            x: NonNa<f64>,
            ys: Unchecked<NonNa<Vec<f64>>>,
            #[miniextendr(no_na(message = "give a name"))] s: NonNa<String>,
            tol: f64,
        ) {}
    });
    assert_eq!(
        arg_types(parsed.inputs()),
        ["f64", "Vec<f64>", "String", "f64"]
    );
    assert_eq!(
        parsed.param_markers(),
        [
            ("x".to_string(), vec![ParamMarker::NonNa]),
            (
                "ys".to_string(),
                vec![ParamMarker::Unchecked, ParamMarker::NonNa]
            ),
            ("s".to_string(), vec![ParamMarker::NonNa]),
        ]
    );
    let checks = |p: &str| parsed.param_attrs(p).map(|a| a.checks.clone());
    assert!(checks("x").unwrap().no_na);
    assert!(checks("ys").unwrap().no_na);
    assert_eq!(
        parsed.param_attrs("ys").and_then(|a| a.preconditions),
        Some(false)
    );
    let s = checks("s").unwrap();
    assert!(s.no_na);
    assert_eq!(s.no_na_message.as_deref(), Some("give a name"));
    assert!(parsed.param_attrs("tol").is_none());
}

/// What `NonNa<T>` refuses: an `Option` inside it, two of it, a place a
/// marker cannot go, and an `extern` function.
#[test]
fn parsed_fn_non_na_marker_errors() {
    for (tokens, expected) in [
        (
            quote::quote! { fn f(x: NonNa<Option<f64>>) {} },
            "`NonNa<Option<T>>`: a value without `NA` leaves `Option` only `NULL`",
        ),
        (
            quote::quote! { fn f(x: Checked<NonNa<Option<i32>>>) {} },
            "`NonNa<Option<T>>`",
        ),
        (
            quote::quote! { fn f(x: NonNa<NonNa<f64>>) {} },
            "one `NonNa` already refuses an `NA`",
        ),
        (
            quote::quote! { fn f(x: Option<NonNa<f64>>) {} },
            "put `NonNa` outermost",
        ),
        (
            quote::quote! { extern "C-unwind" fn f(x: NonNa<SEXP>) -> SEXP { x } },
            "`NonNa<T>` on an `extern \"C-unwind\"` function",
        ),
    ] {
        let err = param_attr_error(tokens);
        assert!(err.contains(expected), "expected `{expected}` in: {err}");
    }
}

/// `range` and `finite` come from the parameter, `InRange` and `Finite` from
/// its type, which may name a constant as a limit.
#[test]
fn parsed_fn_limits() {
    use crate::type_inspect::ParamMarker;
    let parsed = parsed_fn(quote::quote! {
        fn f(
            #[miniextendr(range = 1.0.., finite)] a: f64,
            b: InRange<Option<u32>, 0, MAX>,
            c: Finite<f64>,
        ) {}
    });
    assert_eq!(arg_types(parsed.inputs()), ["f64", "Option<u32>", "f64"]);
    let limits = &parsed.param_attrs("a").unwrap().limits;
    assert!(limits.finite);
    assert!(matches!(limits.range, Some(syn::Expr::Range(_))));
    assert_eq!(
        parsed.param_markers(),
        [
            ("b".to_string(), vec![ParamMarker::InRange]),
            ("c".to_string(), vec![ParamMarker::Finite]),
        ]
    );
}

/// `range(.., message = "...")` and `finite(message = "...")` on a parameter,
/// in one attribute or two, with the message on either side of the range.
#[test]
fn parsed_fn_limits_messages() {
    let parsed = parsed_fn(quote::quote! {
        fn f(
            #[miniextendr(range(1..=24, message = "a"), finite)] a: f64,
            #[miniextendr(range(message = "b", 0.0..), finite(message = "c"))] b: f64,
            #[miniextendr(finite)]
            #[miniextendr(finite(message = "d"))]
            c: f64,
            #[miniextendr(range((Excluded(0.0), Excluded(1.0))))] d: f64,
        ) {}
    });
    let limits = |param: &str| {
        let limits = &parsed.param_attrs(param).unwrap().limits;
        (
            limits.range.is_some(),
            limits.range_message.as_deref(),
            limits.finite,
            limits.finite_message.as_deref(),
        )
    };
    assert_eq!(limits("a"), (true, Some("a"), true, None));
    assert_eq!(limits("b"), (true, Some("b"), true, Some("c")));
    assert_eq!(limits("c"), (false, None, true, Some("d")));
    assert_eq!(limits("d"), (true, None, false, None));
}

/// The C wrapper checks a `NonNa` argument before converting it and
/// rebuilds the value unchecked after the conversion; the message is
/// `no_na`'s, the author's when given.
#[test]
fn non_na_check_precedes_the_conversion() {
    use crate::type_inspect::ParamMarker;
    let builder = crate::RustConversionBuilder::new()
        .with_param_markers("x".into(), vec![ParamMarker::NonNa])
        .with_no_na("x".into(), None)
        .with_param_markers("s".into(), vec![ParamMarker::NonNa])
        .with_no_na("s".into(), Some("give a name".into()));
    let pat = |tokens: proc_macro2::TokenStream| -> syn::PatType { syn::parse2(tokens).unwrap() };
    let sexp: syn::Ident = syn::parse_quote!(arg_0);

    let main = builder.build_conversion(&pat(quote::quote!(x: Vec<f64>)), &sexp);
    let first = main.first().unwrap().to_string();
    assert!(
        first.contains(":: miniextendr_api :: from_r :: __mx_any_na (arg_0)"),
        "{first}"
    );
    assert!(first.contains("\"'x' must not contain NA\""), "{first}");
    assert_eq!(
        main.last().unwrap().to_string(),
        "let x = unsafe { :: miniextendr_api :: NonNa :: new_unchecked (x) } ;"
    );

    let stmts = builder.build_conversion(&pat(quote::quote!(s: &str)), &sexp);
    assert!(stmts[0].to_string().contains("__mx_any_na (arg_0)"));
    assert!(stmts[0].to_string().contains("\"give a name\""));
    assert_eq!(
        stmts.last().unwrap().to_string(),
        "let s = unsafe { :: miniextendr_api :: NonNa :: new_unchecked (s) } ;"
    );

    let unmarked = crate::RustConversionBuilder::new()
        .with_no_na("x".into(), None)
        .build_conversion(&pat(quote::quote!(x: Vec<f64>)), &sexp);
    assert!(
        unmarked
            .iter()
            .all(|t| !t.to_string().contains("__mx_any_na")),
        "the keyword alone keeps the R guard and the post-conversion check"
    );
}

/// The R wrapper of a `NonNa` parameter has `no_na`'s guard.
#[test]
fn non_na_r_wrapper_has_the_no_na_guard() {
    let wrapper = fn_r_wrapper(
        quote::quote! {},
        quote::quote! { pub fn total(xs: NonNa<Vec<f64>>) -> f64 { xs.iter().sum() } },
    );
    assert!(wrapper.contains("anyNA(xs)"), "{wrapper}");
    assert!(
        wrapper.contains("'xs' must not contain NA") || wrapper.contains("must not contain NA"),
        "{wrapper}"
    );
}
// endregion

// region: per-parameter `inherits` / `no_na` and their messages

/// The `inherits` / `no_na` spellings of one parameter, keyed by R name.
fn param_checks(
    tokens: proc_macro2::TokenStream,
) -> std::collections::HashMap<String, crate::r_preconditions::ExplicitChecks> {
    syn::parse2::<MiniextendrFunctionParsed>(tokens)
        .expect("should parse")
        .explicit_checks()
}

/// The error a parameter attribute raises, as text.
fn param_attr_error(tokens: proc_macro2::TokenStream) -> String {
    syn::parse2::<MiniextendrFunctionParsed>(tokens)
        .err()
        .expect("should fail")
        .to_string()
}

/// Every spelling of `inherits` / `no_na` lands in the same checks: the
/// #1586 forms without a message, and `class = ` / positional classes or
/// `no_na(...)` with one. One message covers every class of the check, and
/// the checks of two attributes on one parameter merge.
#[test]
fn parsed_fn_param_check_spellings() {
    let checks = param_checks(quote::quote! {
        fn f(
            #[miniextendr(inherits = "a")] a: List,
            #[miniextendr(inherits("b1", "b2"))] b: List,
            #[miniextendr(inherits(class = "c", message = "`c` must be a `c`; see c()."))] c: List,
            #[miniextendr(inherits("d1", class = "d2", message = "one for both"))] d: List,
            #[miniextendr(no_na)] e: f64,
            #[miniextendr(no_na(message = "no NA in `g`"))] g: f64,
            #[miniextendr(no_na(message = "n"), inherits(class = "h", message = "i"))] h: Vec<f64>,
            #[miniextendr(inherits("k1"))]
            #[miniextendr(inherits(class = "k2", message = "m"))]
            k: List,
        ) {}
    });
    let classes = |p: &str| checks[p].inherits.clone().unwrap();
    let inherits_message = |p: &str| checks[p].inherits_message.as_deref();
    let no_na_message = |p: &str| checks[p].no_na_message.as_deref();

    assert_eq!(classes("a"), ["a"]);
    assert_eq!(inherits_message("a"), None);
    assert_eq!(classes("b"), ["b1", "b2"]);
    assert_eq!(inherits_message("b"), None);
    assert_eq!(classes("c"), ["c"]);
    assert_eq!(inherits_message("c"), Some("`c` must be a `c`; see c()."));
    assert_eq!(classes("d"), ["d1", "d2"]);
    assert_eq!(inherits_message("d"), Some("one for both"));
    assert!(checks["e"].no_na && checks["e"].inherits.is_none());
    assert_eq!(no_na_message("e"), None);
    assert!(checks["g"].no_na);
    assert_eq!(no_na_message("g"), Some("no NA in `g`"));
    assert!(checks["h"].no_na);
    assert_eq!(no_na_message("h"), Some("n"));
    assert_eq!(classes("h"), ["h"]);
    assert_eq!(inherits_message("h"), Some("i"));
    assert_eq!(classes("k"), ["k1", "k2"]);
    assert_eq!(inherits_message("k"), Some("m"));

    // `class = "a, b"` is one class at parameter level (no comma splitting).
    let checks = param_checks(quote::quote! {
        fn f(#[miniextendr(inherits(class = "a, b", message = "m"))] x: List) {}
    });
    assert_eq!(checks["x"].inherits.clone().unwrap(), ["a, b"]);
}

/// The forms a message cannot take, each with an error that says why.
#[test]
fn parsed_fn_param_check_message_errors() {
    for (tokens, expected) in [
        (
            quote::quote! { fn f(#[miniextendr(inherits(class = "a", message = ""))] x: List) {} },
            "`message` in `inherits(...)` must not be empty",
        ),
        (
            quote::quote! { fn f(#[miniextendr(no_na(message = "  "))] x: f64) {} },
            "`message` in `no_na(...)` must not be empty",
        ),
        (
            quote::quote! { fn f(#[miniextendr(inherits(message = "m"))] x: List) {} },
            "`message` in `inherits(...)` needs a class to check",
        ),
        (
            quote::quote! { fn f(#[miniextendr(inherits(class = "a", msg = "m"))] x: List) {} },
            "unknown `inherits` option `msg`",
        ),
        (
            quote::quote! { fn f(#[miniextendr(no_na(msg = "m"))] x: f64) {} },
            "unknown `no_na` option; expected `message = \"...\"`",
        ),
        (
            quote::quote! {
                fn f(#[miniextendr(inherits("a", message = "m", message = "n"))] x: List) {}
            },
            "`message` is given more than once in `inherits(...)`",
        ),
        (
            quote::quote! {
                fn f(
                    #[miniextendr(inherits("a", message = "m"))]
                    #[miniextendr(inherits("b", message = "n"))]
                    x: List,
                ) {}
            },
            "`inherits` is given more than one `message` on this parameter",
        ),
        (
            quote::quote! { fn f(#[miniextendr(no_na(message = "a\0b"))] x: f64) {} },
            "must not contain a NUL character",
        ),
        (
            quote::quote! { fn f(#[miniextendr(inherits(1))] x: List) {} },
            "expected identifier",
        ),
    ] {
        let err = param_attr_error(tokens);
        assert!(err.contains(expected), "expected `{expected}` in: {err}");
    }
}

/// `not_inherits` takes every parameter-level spelling of `inherits` and
/// lands in its own fields: a bare class, positional classes, `class = `
/// keys, one `message` for all of them, and the merge of two attributes. A
/// parameter with only `not_inherits` gets checks (#1815).
#[test]
fn parsed_fn_param_not_inherits_spellings() {
    let checks = param_checks(quote::quote! {
        fn f(
            #[miniextendr(not_inherits = "a")] a: List,
            #[miniextendr(not_inherits("b1", "b2"))] b: List,
            #[miniextendr(not_inherits(class = "c", message = "`c` must not be a `c`"))] c: List,
            #[miniextendr(not_inherits("d1", class = "d2", message = "one for both"))] d: List,
            #[miniextendr(inherits = "e1", not_inherits = "e2")] e: List,
            #[miniextendr(not_inherits("k1"))]
            #[miniextendr(not_inherits(class = "k2", message = "m"))]
            #[miniextendr(inherits(class = "k3", message = "i"), no_na)]
            k: Vec<f64>,
            plain: f64,
        ) {}
    });
    let refused = |p: &str| checks[p].not_inherits.clone().unwrap();
    let message = |p: &str| checks[p].not_inherits_message.as_deref();

    assert_eq!(refused("a"), ["a"]);
    assert_eq!(message("a"), None);
    assert!(checks["a"].inherits.is_none() && !checks["a"].no_na);
    assert_eq!(refused("b"), ["b1", "b2"]);
    assert_eq!(refused("c"), ["c"]);
    assert_eq!(message("c"), Some("`c` must not be a `c`"));
    assert_eq!(refused("d"), ["d1", "d2"]);
    assert_eq!(message("d"), Some("one for both"));
    assert_eq!(checks["e"].inherits.clone().unwrap(), ["e1"]);
    assert_eq!(refused("e"), ["e2"]);
    assert_eq!(refused("k"), ["k1", "k2"]);
    assert_eq!(message("k"), Some("m"));
    assert_eq!(checks["k"].inherits.clone().unwrap(), ["k3"]);
    assert_eq!(checks["k"].inherits_message.as_deref(), Some("i"));
    assert!(checks["k"].no_na);
    assert!(!checks.contains_key("plain"));
}

/// The rejected `not_inherits` forms on a parameter, each with an error that
/// says why: the `inherits` errors under the `not_inherits` name, an empty
/// class list, the variadic parameter, and a class named by both checks.
#[test]
fn parsed_fn_param_not_inherits_errors() {
    for (tokens, expected) in [
        (
            quote::quote! { fn f(#[miniextendr(not_inherits(class = "a", message = ""))] x: List) {} },
            "`message` in `not_inherits(...)` must not be empty",
        ),
        (
            quote::quote! { fn f(#[miniextendr(not_inherits(message = "m"))] x: List) {} },
            "`message` in `not_inherits(...)` needs a class to check",
        ),
        (
            quote::quote! { fn f(#[miniextendr(not_inherits(class = "a", msg = "m"))] x: List) {} },
            "unknown `not_inherits` option `msg`",
        ),
        (
            quote::quote! {
                fn f(
                    #[miniextendr(not_inherits("a", message = "m"))]
                    #[miniextendr(not_inherits("b", message = "n"))]
                    x: List,
                ) {}
            },
            "`not_inherits` is given more than one `message` on this parameter",
        ),
        (
            quote::quote! { fn f(#[miniextendr(not_inherits = "")] x: List) {} },
            "`not_inherits` on parameter `x` needs one or more non-empty class names",
        ),
        (
            quote::quote! { fn f(#[miniextendr(not_inherits())] x: List) {} },
            "`not_inherits` on parameter `x` needs one or more non-empty class names",
        ),
        (
            quote::quote! { fn f(#[miniextendr(not_inherits = "a")] d: &Dots) {} },
            "`inherits` / `not_inherits` / `no_na` / `range` / `finite` cannot apply to the variadic (...) parameter",
        ),
        (
            quote::quote! { fn f(#[miniextendr(inherits = "a", not_inherits = "a")] x: List) {} },
            "class `a` is in both `inherits` and `not_inherits` on parameter `x`",
        ),
        (
            quote::quote! {
                fn f(
                    #[miniextendr(not_inherits("b", "a"))]
                    #[miniextendr(inherits(class = "a", message = "m"))]
                    x: List,
                ) {}
            },
            "class `a` is in both `inherits` and `not_inherits` on parameter `x`",
        ),
    ] {
        let err = param_attr_error(tokens);
        assert!(err.contains(expected), "expected `{expected}` in: {err}");
    }
}

/// The method-level spellings shared by impl and trait methods:
/// `no_na(p, q(message = ...))`,
/// `inherits(p = "a, b", q(class = "a, b", message = ...))` and
/// `not_inherits(...)` (the same shape), with the classes of a method-level
/// entry split on commas.
#[test]
fn method_level_param_check_spellings_and_errors() {
    let parse = parse_method_checks;

    let per_param = parse(quote::quote! {
        no_na(p, q(message = "no NA in `q`")),
        inherits(p = "a, b", q(class = "c, d", message = "`q` must be a c or d"), r(class = "e")),
        not_inherits(
            p = "difftime, Date",
            s(class = "difftime, Date, POSIXt", message = "`s` is a time"),
        ),
        not_inherits(p(class = "POSIXt"))
    })
    .expect("should parse");
    let checks = |p: &str| &per_param[p].checks;
    assert!(checks("p").no_na && checks("p").no_na_message.is_none());
    assert_eq!(checks("p").inherits.clone().unwrap(), ["a", "b"]);
    assert!(checks("p").inherits_message.is_none());
    assert_eq!(checks("q").no_na_message.as_deref(), Some("no NA in `q`"));
    assert_eq!(checks("q").inherits.clone().unwrap(), ["c", "d"]);
    assert_eq!(
        checks("q").inherits_message.as_deref(),
        Some("`q` must be a c or d")
    );
    assert_eq!(checks("r").inherits.clone().unwrap(), ["e"]);
    assert!(!checks("r").no_na);
    // `not_inherits` lands in its own fields; two entries on one parameter
    // merge, and leave `inherits` alone.
    assert_eq!(
        checks("p").not_inherits.clone().unwrap(),
        ["difftime", "Date", "POSIXt"]
    );
    assert!(checks("p").not_inherits_message.is_none());
    assert_eq!(
        checks("s").not_inherits.clone().unwrap(),
        ["difftime", "Date", "POSIXt"]
    );
    assert_eq!(
        checks("s").not_inherits_message.as_deref(),
        Some("`s` is a time")
    );
    assert!(checks("s").inherits.is_none() && checks("s").inherits_message.is_none());
    assert!(checks("q").not_inherits.is_none());

    for (tokens, expected) in [
        (
            quote::quote! { not_inherits(q(message = "m")) },
            "`not_inherits(q(...))` needs `class = \"...\"`",
        ),
        (
            quote::quote! { not_inherits(q(class = "a", msg = "m")) },
            "unknown `not_inherits` option",
        ),
        (
            quote::quote! { not_inherits(q(class = ", ")) },
            "`not_inherits(param = \"...\")` needs one or more class names",
        ),
        (
            quote::quote! { not_inherits(q(class = "a", message = "")) },
            "`message` in `not_inherits(...)` must not be empty",
        ),
        (
            quote::quote! { not_inherits(q(class = "a", message = "m"), q(class = "b", message = "n")) },
            "`not_inherits` is given more than one `message`",
        ),
        (
            quote::quote! { inherits(q(message = "m")) },
            "`inherits(q(...))` needs `class = \"...\"`",
        ),
        (
            quote::quote! { inherits(q(class = "a", msg = "m")) },
            "unknown `inherits` option",
        ),
        (
            quote::quote! { no_na(q(msg = "m")) },
            "unknown `no_na` option",
        ),
        (
            quote::quote! { no_na(q(message = "")) },
            "must not be empty",
        ),
        (
            quote::quote! { inherits(q) },
            "expected `q = \"cls\"` or `q(class = \"cls\", message = \"...\")`",
        ),
        (
            quote::quote! { inherits(q(class = "", message = "m")) },
            "needs one or more class names",
        ),
        (
            quote::quote! { no_na(q(message = "a"), q(message = "b")) },
            "`no_na` is given more than one `message`",
        ),
    ] {
        let err = parse(tokens).expect_err("should fail");
        assert!(err.contains(expected), "expected `{expected}` in: {err}");
    }
}

/// The method-level `no_na(...)` / `inherits(...)` / `not_inherits(...)`
/// options in `tokens`, parsed as the impl and trait method parsers do, by
/// parameter; or the error, as text.
fn parse_method_checks(
    tokens: proc_macro2::TokenStream,
) -> Result<std::collections::HashMap<String, crate::miniextendr_fn::ParamAttrs>, String> {
    use syn::parse::Parser as _;
    let mut per_param = std::collections::HashMap::new();
    syn::meta::parser(|meta| {
        if meta.path.is_ident("no_na") {
            crate::miniextendr_fn::parse_method_no_na(&meta, &mut per_param)
        } else {
            let check = crate::miniextendr_fn::ClassCheck::of(&meta.path)
                .expect("inherits or not_inherits");
            crate::miniextendr_fn::parse_method_class_check(&meta, &mut per_param, check)
        }
    })
    .parse2(tokens)
    .map(|()| per_param)
    .map_err(|e| e.to_string())
}

/// The classes and message of each `when(...)` hint, in order.
fn hint_list(checks: &crate::r_preconditions::ExplicitChecks) -> Vec<(Vec<String>, String)> {
    checks
        .inherits_hints
        .iter()
        .map(|h| (h.classes.clone(), h.message.clone()))
        .collect()
}

/// `when(...)` hints in a parameter-level `inherits(...)` (#1824): classes
/// spelled as in `inherits(...)` (string literals and repeated `class = `,
/// no comma splitting), a message each, in the order written, also across
/// two attributes. The check's own message stays optional.
#[test]
fn parsed_fn_param_inherits_hints() {
    let checks = param_checks(quote::quote! {
        fn f(
            #[miniextendr(inherits(
                class = "pkg_model",
                message = "`a` must be a `pkg_model`",
                when(class = "data.frame", message = "a data frame"),
                when("pkg_fit", class = "pkg_results", message = "a fit"),
            ))]
            a: List,
            #[miniextendr(inherits("pkg_model", when(class = "a, b", message = "m")))]
            b: List,
            #[miniextendr(inherits(class = "k1", when(class = "df", message = "one")))]
            #[miniextendr(inherits = "k2")]
            #[miniextendr(inherits(class = "k3", when(class = "tbl", message = "two")))]
            k: List,
            #[miniextendr(inherits = "plain")] plain: List,
        ) {}
    });
    let strings = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(checks["a"].inherits.clone().unwrap(), ["pkg_model"]);
    assert_eq!(
        checks["a"].inherits_message.as_deref(),
        Some("`a` must be a `pkg_model`")
    );
    assert_eq!(
        hint_list(&checks["a"]),
        [
            (strings(&["data.frame"]), "a data frame".to_string()),
            (strings(&["pkg_fit", "pkg_results"]), "a fit".to_string()),
        ]
    );
    assert!(checks["b"].inherits_message.is_none());
    assert_eq!(
        hint_list(&checks["b"]),
        [(strings(&["a, b"]), "m".to_string())]
    );
    assert_eq!(checks["k"].inherits.clone().unwrap(), ["k1", "k2", "k3"]);
    assert_eq!(
        hint_list(&checks["k"]),
        [
            (strings(&["df"]), "one".to_string()),
            (strings(&["tbl"]), "two".to_string()),
        ]
    );
    assert!(checks["plain"].inherits_hints.is_empty());
}

/// The rejected `when(...)` forms on a parameter, each with an error that
/// says why.
#[test]
fn parsed_fn_param_inherits_hint_errors() {
    for (tokens, expected) in [
        (
            quote::quote! {
                fn f(#[miniextendr(inherits("a", when(class = "df")))] x: List) {}
            },
            "`when(...)` needs a `message = \"...\"`",
        ),
        (
            quote::quote! {
                fn f(#[miniextendr(inherits("a", when(message = "m")))] x: List) {}
            },
            "`when(...)` needs the classes it is for",
        ),
        (
            quote::quote! {
                fn f(#[miniextendr(inherits(when(class = "df", message = "m")))] x: List) {}
            },
            "`when(...)` in `inherits(...)` needs a class to check",
        ),
        (
            quote::quote! {
                fn f(#[miniextendr(inherits("a", when(class = "", message = "m")))] x: List) {}
            },
            "a class name in `when(...)` must not be empty",
        ),
        (
            quote::quote! {
                fn f(#[miniextendr(inherits("a", when(class = "df", message = " ")))] x: List) {}
            },
            "`message` in `when(...)` must not be empty; it is the message a value of those \
             classes gets",
        ),
        (
            quote::quote! {
                fn f(
                    #[miniextendr(inherits("a", when("df", message = "m", message = "n")))]
                    x: List,
                ) {}
            },
            "`message` is given more than once in `when(...)`",
        ),
        (
            quote::quote! {
                fn f(#[miniextendr(inherits("a", when(class = "df", msg = "m")))] x: List) {}
            },
            "unknown `when` option `msg`",
        ),
        (
            quote::quote! {
                fn f(#[miniextendr(not_inherits("a", when(class = "df", message = "m")))] x: List) {}
            },
            "`when(...)` is an `inherits` option",
        ),
        (
            quote::quote! {
                fn f(
                    #[miniextendr(inherits("a", "b", when(class = "df", class = "b", message = "m")))]
                    x: List,
                ) {}
            },
            "class `b` is in both `inherits` and a `when(...)` hint on parameter `x`",
        ),
        (
            quote::quote! {
                fn f(
                    #[miniextendr(inherits("a", when(class = "b", message = "m")))]
                    #[miniextendr(inherits = "b")]
                    x: List,
                ) {}
            },
            "class `b` is in both `inherits` and a `when(...)` hint on parameter `x`",
        ),
        (
            quote::quote! {
                fn f(#[miniextendr(inherits(class = "a", mesage = "m"))] x: List) {}
            },
            "expected class names (`\"cls\"` or `class = \"cls\"`), `when(...)` hints and an \
             optional `message = \"...\"`",
        ),
    ] {
        let err = param_attr_error(tokens);
        assert!(err.contains(expected), "expected `{expected}` in: {err}");
    }
    // A hint class that `not_inherits` refuses is no conflict.
    let checks = param_checks(quote::quote! {
        fn f(
            #[miniextendr(inherits("a", when(class = "old", message = "m")), not_inherits = "old")]
            x: List,
        ) {}
    });
    assert_eq!(checks["x"].not_inherits.clone().unwrap(), ["old"]);
}

/// `when(...)` hints in a method-level `inherits(p(...))`: the classes are
/// one comma-separated string, as the entry's own, and the rejected forms
/// mirror the parameter level's. The conflict with a required class is
/// checked once the method's attributes are merged
/// ([`crate::miniextendr_fn::finalize_method_param_attrs`]).
#[test]
fn method_level_inherits_hints() {
    let per_param = parse_method_checks(quote::quote! {
        inherits(model(
            class = "pkg_model",
            message = "need a pkg_model",
            when(class = "data.frame", message = "a data frame"),
            when(class = "pkg_fit, pkg_results", message = "a fit"),
        )),
        inherits(model(class = "pkg_model2", when(class = "tbl", message = "a tibble")))
    })
    .expect("should parse");
    let checks = &per_param["model"].checks;
    let strings = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        checks.inherits.clone().unwrap(),
        ["pkg_model", "pkg_model2"]
    );
    assert_eq!(checks.inherits_message.as_deref(), Some("need a pkg_model"));
    assert_eq!(
        hint_list(checks),
        [
            (strings(&["data.frame"]), "a data frame".to_string()),
            (strings(&["pkg_fit", "pkg_results"]), "a fit".to_string()),
            (strings(&["tbl"]), "a tibble".to_string()),
        ]
    );

    for (tokens, expected) in [
        (
            quote::quote! { inherits(q(class = "a", when(class = "df"))) },
            "`when(...)` needs a `message = \"...\"`",
        ),
        (
            quote::quote! { inherits(q(class = "a", when(message = "m"))) },
            "`when(...)` needs the classes it is for",
        ),
        (
            quote::quote! { inherits(q(when(class = "df", message = "m"))) },
            "`inherits(q(...))` needs `class = \"...\"`",
        ),
        (
            quote::quote! { inherits(q(class = "a", when(class = ", ", message = "m"))) },
            "`when(class = \"...\")` needs one or more class names",
        ),
        (
            quote::quote! { inherits(q(class = "a", when(class = "df", message = ""))) },
            "`message` in `when(...)` must not be empty",
        ),
        (
            quote::quote! { inherits(q(class = "a", when(class = "df", msg = "m"))) },
            "unknown `when` option",
        ),
        (
            quote::quote! { not_inherits(q(class = "a", when(class = "df", message = "m"))) },
            "`when(...)` is an `inherits` option",
        ),
        (
            quote::quote! { inherits(q(class = "a", mesage = "m")) },
            "expected `class = \"...\"`, `when(...)` hints and an optional `message = \"...\"`",
        ),
    ] {
        let err = parse_method_checks(tokens).expect_err("should fail");
        assert!(err.contains(expected), "expected `{expected}` in: {err}");
    }

    // The conflict check runs on the merged method attributes.
    let mut per_param = parse_method_checks(quote::quote! {
        inherits(model(class = "pkg_model", when(class = "pkg_old", message = "m"))),
        inherits(model = "pkg_old")
    })
    .expect("should parse");
    let sig: syn::Signature = syn::parse_quote!(fn fit(&self, model: List));
    let err = crate::miniextendr_fn::finalize_method_param_attrs(
        &mut per_param,
        &sig.inputs,
        &[],
        &std::collections::HashMap::new(),
        false,
        proc_macro2::Span::call_site(),
    )
    .expect_err("pkg_old is required and hinted")
    .to_string();
    assert!(
        err.contains("class `pkg_old` is in both `inherits` and a `when(...)` hint"),
        "{err}"
    );
}

/// `match_arg` and `choices(...)` parameters skip their type-derived checks
/// under their R names, the names `build_precondition_checks` compares: a
/// leading underscore is dropped (`_mode` is the R formal `mode`).
#[test]
fn parsed_fn_precondition_skips_use_r_names() {
    let parsed: MiniextendrFunctionParsed = syn::parse2(quote::quote! {
        fn f(
            #[miniextendr(match_arg)] _mode: Mode,
            #[miniextendr(choices("low", "high"))] _level: String,
            label: String,
        ) {}
    })
    .expect("should parse");
    let skip = parsed.precondition_skip_params();
    let expected: std::collections::HashSet<String> =
        ["mode", "level"].map(String::from).into_iter().collect();
    assert_eq!(skip, expected);

    // Only `label` reaches the type-derived checks.
    let output = crate::r_preconditions::build_precondition_checks(
        &parsed.item().sig.inputs,
        &skip,
        &crate::r_preconditions::PreconditionOptions::default(),
    );
    let guards = output.guards(None);
    assert!(guards.iter().all(|g| g.contains("label")), "{guards:?}");
    assert!(output.fallback_params.is_empty());
}

// endregion

// region: the formal of a `Missing<..>` choice reads as omitted (#2152)

/// Check the `.mx_absent_<p>` flag `flag` in generated wrapper text (#2182):
/// each binding is a line of its own, followed by the check it guards at the
/// same indentation, and the text reads the flag at as many `.Call()`
/// arguments as it binds it, so no body reads a flag it doesn't bind.
pub(crate) fn assert_absent_flag_bound(wrapper: &str, flag: &str) {
    let lines: Vec<&str> = wrapper.lines().collect();
    let indent = |line: &str| line.len() - line.trim_start().len();
    let bindings: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| {
            line.trim_start()
                .starts_with(&format!("{flag} <- missing("))
        })
        .map(|(i, _)| i)
        .collect();
    assert!(!bindings.is_empty(), "no `{flag}` binding in:\n{wrapper}");
    for &i in &bindings {
        let check = lines.get(i + 1).copied().unwrap_or_default();
        assert!(
            check.trim_start().starts_with(&format!("if (!{flag}")),
            "`{flag}` binding not followed by its check in:\n{wrapper}"
        );
        assert_eq!(
            indent(lines[i]),
            indent(check),
            "`{flag}` binding and its check indented apart in:\n{wrapper}"
        );
    }
    assert_eq!(
        wrapper
            .matches(&format!("if ({flag}) quote(expr=) else "))
            .count(),
        bindings.len(),
        "`{flag}` bound and read a different number of times in:\n{wrapper}"
    );
}

/// Only a single-choice `Missing<..>` parameter with a formal reads a value
/// `identical()` to it as omitted: through its placeholder for `match_arg`,
/// its literal vector for `choices(...)`. Its prelude compares the argument
/// once, before the check, into `.mx_absent_<p>` (#2182); the check skips a
/// flagged value and the `.Call()` argument forwards the sentinel for it.
#[test]
fn parsed_fn_absent_formals() {
    let parsed = parsed_fn(quote::quote! {
        fn f(
            #[miniextendr(match_arg)] mode: Missing<Mode>,
            #[miniextendr(match_arg)] opt: Missing<Option<Mode>>,
            #[miniextendr(match_arg)] either: Missing<Either<Mode, DataFrame>>,
            #[miniextendr(choices("red", "green"))] color: Missing<String>,
            #[miniextendr(choices("only"), r_name = "one.choice")] one: Missing<String>,
            #[miniextendr(match_arg, several_ok)] modes: Missing<Vec<Mode>>,
            #[miniextendr(match_arg, no_default)] bare: Missing<Mode>,
            #[miniextendr(match_arg)] plain: Mode,
            #[miniextendr(match_arg)] nullable: Option<Mode>,
        ) {}
    });
    let absent = parsed.absent_formals();
    let want: std::collections::HashSet<String> = ["mode", "opt", "either", "color", "one.choice"]
        .into_iter()
        .map(String::from)
        .collect();
    assert_eq!(absent, want);

    let call_args = crate::r_wrapper_builder::RArgumentBuilder::new(parsed.inputs())
        .with_formals(parsed.formals())
        .with_absent_formals(absent)
        .build_call_args_vec();
    assert_eq!(
        call_args,
        [
            "if (.mx_absent_mode) quote(expr=) else mode",
            "if (.mx_absent_opt) quote(expr=) else opt",
            "if (.mx_absent_either) quote(expr=) else either",
            "if (.mx_absent_color) quote(expr=) else color",
            "if (.mx_absent_one.choice) quote(expr=) else one.choice",
            "if (missing(modes)) quote(expr=) else modes",
            "if (missing(bare)) quote(expr=) else bare",
            "plain",
            "nullable",
        ]
    );

    // The prelude binds the flag right before the check, which skips the
    // same value, and only there.
    let placeholder = |p: &str| crate::match_arg_keys::choices_placeholder("C_f", p);
    let attribution = crate::r_wrapper_builder::CallAttribution::Wrapper;
    let lines = |p: &str, choices: &str| {
        let attrs = parsed.param_attrs(p).unwrap();
        attribution.match_arg_lines(&parsed.formals().of(p), choices, None, attrs)
    };
    assert_eq!(
        lines("opt", &placeholder("opt")),
        [
            format!(
                ".mx_absent_opt <- missing(opt) || identical(opt, {})",
                placeholder("opt")
            ),
            format!(
                "if (!.mx_absent_opt && !is.null(opt) && \
                 !(is.logical(opt) && length(opt) == 1L && is.na(opt))) \
                 opt <- .miniextendr_match_arg(opt, {}, \"opt\")",
                placeholder("opt")
            ),
        ]
    );
    assert_eq!(
        lines("either", &placeholder("either")),
        [
            format!(
                ".mx_absent_either <- missing(either) || identical(either, {})",
                placeholder("either")
            ),
            format!(
                "if (!.mx_absent_either && (is.character(either) || is.factor(either))) \
                 either <- .miniextendr_match_arg(either, {}, \"either\")",
                placeholder("either")
            ),
        ]
    );
    assert_eq!(
        lines("color", "c(\"red\", \"green\")"),
        [
            ".mx_absent_color <- missing(color) || identical(color, c(\"red\", \"green\"))",
            "if (!.mx_absent_color) \
             color <- .miniextendr_match_arg(color, c(\"red\", \"green\"), \"color\")",
        ]
    );
    assert_eq!(
        lines("one", "c(\"only\")"),
        [
            ".mx_absent_one.choice <- missing(one.choice) || identical(one.choice, c(\"only\"))",
            "if (!.mx_absent_one.choice) \
             one.choice <- .miniextendr_match_arg(one.choice, c(\"only\"), \"one.choice\")",
        ]
    );
    for p in ["modes", "bare"] {
        let lines = lines(p, &placeholder(p));
        assert_eq!(lines.len(), 1, "{p}: {lines:?}");
        assert!(lines[0].starts_with(&format!("if (!missing({p})) ")), "{p}");
    }
}

// endregion

// region: a default on a `Missing<T>` parameter (#2161)

/// `default = "..."` on a `Missing<T>` parameter only writes the formal: the
/// call argument still tests `missing()` first, with no `identical()`
/// against the default, so an omitted argument is `Absent` and every supplied
/// value `Present`. The generated `@param` text says what omission means.
#[test]
fn parsed_fn_missing_default() {
    let parsed = parsed_fn(quote::quote! {
        fn f(
            #[miniextendr(default = "1e-8")] tol: Missing<f64>,
            #[miniextendr(default = "NULL")] weights: Missing<Option<Vec<f64>>>,
            #[miniextendr(default = "getOption(\"pkg.n\", 3L)")] n: Missing<i32>,
            plain: Missing<f64>,
        ) {}
    });
    let builder = crate::r_wrapper_builder::RArgumentBuilder::new(parsed.inputs())
        .with_defaults(parsed.param_defaults())
        .with_absent_formals(parsed.absent_formals());
    assert_eq!(
        builder.build_formals(),
        "tol = 1e-8, weights = NULL, n = getOption(\"pkg.n\", 3L), plain"
    );
    assert_eq!(
        builder.build_call_args_vec(),
        [
            "if (missing(tol)) quote(expr=) else tol",
            "if (missing(weights)) quote(expr=) else weights",
            "if (missing(n)) quote(expr=) else n",
            "if (missing(plain)) quote(expr=) else plain",
        ]
    );
    let docs = parsed.missing_default_param_docs();
    let mut names: Vec<&str> = docs.keys().map(String::as_str).collect();
    names.sort_unstable();
    assert_eq!(names, ["n", "tol", "weights"]);
    assert!(
        docs.values()
            .all(|doc| doc == crate::miniextendr_fn::MISSING_DEFAULT_PARAM_DOC)
    );
}

/// A `match_arg` parameter under `Missing<..>` still refuses a `default`: an
/// omitted argument is `Absent`, so the default would pick no choice. (A
/// standalone `choices(...)` parameter refuses `default` in any form.)
#[test]
fn parsed_fn_missing_choice_refuses_default() {
    for tokens in [
        quote::quote! { fn f(#[miniextendr(match_arg, default = "\"Safe\"")] mode: Missing<Mode>) {} },
        quote::quote! { fn f(#[miniextendr(match_arg, default = "NULL")] mode: Missing<Option<Mode>>) {} },
        quote::quote! {
            fn f(#[miniextendr(match_arg, default = "\"x\"")] mode: Missing<Either<Mode, DataFrame>>) {}
        },
    ] {
        let err = param_attr_error(tokens);
        assert!(
            err.starts_with(
                "`Missing<..>` parameter `mode` with match_arg/choices cannot have a default"
            ),
            "{err}"
        );
    }
}

// endregion

#[test]
fn literal_aliases_are_grouped_by_choice_but_absent_from_help() {
    let parsed = parsed_fn(quote::quote! {
        fn f(
            #[miniextendr(aliases(grey = "gray", "light gray" = "gray"))]
            #[miniextendr(choices("red", "gray"), aliases(r = "red"))]
            #[miniextendr(aliases("listed" = "gray", listed = false))]
            color: String,
        ) {}
    });
    let attr = parsed.param_attrs("color").unwrap();
    assert_eq!(
        crate::choice_aliases::r_args(&attr.aliases),
        r#", aliases = base::c("r" = "red", "grey" = "gray", "light gray" = "gray", "listed" = "gray"), listed = " (or \"r\" for \"red\", \"grey\" for \"gray\", \"light gray\" for \"gray\")""#
    );
    assert_eq!(
        attr.literal_choices_doc().unwrap(),
        r#"One of "red", "gray"."#
    );
}

#[test]
fn literal_aliases_require_choices_and_exact_unambiguous_spellings() {
    for (attr, expected) in [
        (quote::quote!(aliases()), "at least one"),
        (quote::quote!(aliases(listed = false)), "at least one"),
        (
            quote::quote!(aliases(grey = "gray", listed = false, listed = true)),
            "given twice",
        ),
        (
            quote::quote!(aliases(grey = "gray", listed = "false")),
            "expected boolean",
        ),
        (
            quote::quote!(aliases("a\0b" = "gray")),
            "cannot contain NUL",
        ),
        (
            quote::quote!(aliases(grey = "gray"), aliases(grey = "red")),
            "given more than once",
        ),
        (quote::quote!(aliases(grey = "grey")), "not a choice"),
        (quote::quote!(aliases(gr = "red")), "prefix"),
        (quote::quote!(aliases = "grey"), "write `aliases"),
    ] {
        let err = param_attr_error(quote::quote! {
            fn f(#[miniextendr(choices("red", "gray"), #attr)] color: String) {}
        });
        assert!(err.contains(expected), "{err}");
    }
    for attr in [
        quote::quote!(aliases(grey = "gray")),
        quote::quote!(match_arg, aliases(grey = "gray")),
    ] {
        let err = param_attr_error(quote::quote! {
            fn f(#[miniextendr(#attr)] color: Color) {}
        });
        assert!(err.contains("requires literal `choices"), "{err}");
    }
}

#[test]
fn option_names_follow_the_formal_and_signature_order() {
    let parsed = parsed_fn(quote::quote! {
        fn f(
            #[miniextendr(match_arg, r_name = "z.name", option = "pkg.z")] z: Mode,
            #[miniextendr(choices("low", "high"), several_ok)]
            #[miniextendr(option = "pkg.a")] a: Vec<String>,
            #[miniextendr(match_arg)] other: Mode,
        ) {}
    });
    assert_eq!(
        parsed.choice_options(),
        [
            ("z.name".to_string(), "pkg.z".to_string()),
            ("a".to_string(), "pkg.a".to_string())
        ],
    );
}

/// An option is read where its parameter is first evaluated without one: in
/// front of the parameter's first explicit guard, or of its own choice check
/// when it has no guard. The read evaluates the argument, so an earlier
/// parameter is refused before a later argument is evaluated (#2254).
#[test]
fn option_is_read_at_its_parameters_first_check() {
    let wrapper = fn_r_wrapper(
        quote::quote!(),
        quote::quote! {
            pub fn f(
                #[miniextendr(choices("low", "high"), option = "pkg.level", no_na)] level: String,
                #[miniextendr(choices("light", "dark"), option = "pkg.tint")] tint: Option<String>,
                #[miniextendr(match_arg, option = "pkg.mode")] mode: Mode,
            ) {}
        },
    );
    let lines: Vec<&str> = wrapper.lines().map(str::trim_start).collect();
    let position = |prefix: &str| {
        let found: Vec<usize> = (0..lines.len())
            .filter(|&i| lines[i].starts_with(prefix))
            .collect();
        assert_eq!(found.len(), 1, "`{prefix}` in:\n{wrapper}");
        found[0]
    };
    for (param, first_check) in [
        ("level", "if (!isTRUE(!anyNA(level)))"),
        ("tint", "if (!is.null(.mx_option_tint) || "),
        ("mode", "mode <- .miniextendr_match_arg(mode, "),
    ] {
        let label = position(&format!(".mx_option_{param} <- if (!is.null(.mx_option)) "));
        assert_eq!(
            position(&format!(
                ".mx_option <- if (missing({param}) || is.null({param})) base::getOption("
            )),
            label - 1,
            "{wrapper}"
        );
        assert_eq!(position(first_check), label + 1, "{wrapper}");
    }
    assert!(
        position("level <- .miniextendr_match_arg(level, ")
            < position(".mx_option <- if (missing(tint) "),
        "{wrapper}"
    );
}

#[test]
fn option_requires_one_nonempty_name_and_a_choice() {
    for (tokens, expected) in [
        (
            quote::quote! { fn f(#[miniextendr(option = "pkg.x")] x: i32) {} },
            "requires `match_arg` or `choices(...)`",
        ),
        (
            quote::quote! { fn f(#[miniextendr(match_arg, option = "")] x: Mode) {} },
            "nonempty",
        ),
        (
            quote::quote! { fn f(#[miniextendr(match_arg, option = "a\0b")] x: Mode) {} },
            "no NUL",
        ),
        (
            quote::quote! { fn f(#[miniextendr(match_arg, option = 2)] x: Mode) {} },
            "expected `option =",
        ),
        (
            quote::quote! { fn f(#[miniextendr(match_arg, option)] x: Mode) {} },
            "expected `option =",
        ),
        (
            quote::quote! { fn f(#[miniextendr(match_arg, option = "x", option = "y")] x: Mode) {} },
            "only one R option",
        ),
        (
            quote::quote! { fn f(#[miniextendr(match_arg, option = "x")] #[miniextendr(option = "y")] x: Mode) {} },
            "only one R option",
        ),
    ] {
        let err = param_attr_error(tokens);
        assert!(err.contains(expected), "{err}");
    }
}

// region: `no_default` on a choice parameter (#1828)

/// `no_default` reads the same in one attribute or its own, on `match_arg`
/// (with `several_ok`) and `choices(...)`, and leaves the choice formal out.
#[test]
fn parsed_fn_no_default_spellings() {
    let parsed = parsed_fn(quote::quote! {
        fn f(
            #[miniextendr(match_arg, no_default)] mode: Missing<Mode>,
            #[miniextendr(match_arg, several_ok)]
            #[miniextendr(no_default)]
            modes: Missing<Option<Either<Vec<Mode>, DataFrame>>>,
            #[miniextendr(choices("red", "green"), no_default)] color: String,
            #[miniextendr(match_arg)] plain: Mode,
        ) {}
    });
    for name in ["mode", "modes", "color"] {
        let attrs = parsed.param_attrs(name).expect("choice param");
        assert!(attrs.no_default, "{name}");
        assert_eq!(attrs.choice_formal("c(\"a\")"), None, "{name}");
    }
    let plain = parsed.param_attrs("plain").expect("choice param");
    assert!(!plain.no_default);
    assert_eq!(plain.choice_formal("c(\"a\")").as_deref(), Some("c(\"a\")"));
    // The omission note goes; the other accepted values stay.
    let modes = parsed.param_attrs("modes").unwrap();
    assert_eq!(modes.choice_doc_suffix(), ", a data frame, or NULL");
    assert_eq!(parsed.param_attrs("mode").unwrap().choice_doc_suffix(), "");
}

/// `no_default` is refused on a parameter that is no choice, and with a
/// `default`, whichever choice keyword it joins; each error names the
/// parameter.
#[test]
fn parsed_fn_no_default_errors() {
    let err = param_attr_error(quote::quote! {
        fn f(#[miniextendr(no_default)] n: i32) {}
    });
    assert!(
        err.contains("`no_default` on parameter `n`, which is neither `match_arg` nor `choices`"),
        "{err}"
    );
    for tokens in [
        quote::quote! { fn f(#[miniextendr(match_arg, no_default, default = "\"Fast\"")] mode: Mode) {} },
        quote::quote! { fn f(#[miniextendr(choices("a", "b"), no_default, default = "\"a\"")] mode: String) {} },
    ] {
        let err = param_attr_error(tokens);
        assert!(
            err.contains("cannot combine `no_default` and `default = \"...\"` on parameter `mode`"),
            "{err}"
        );
    }
}

// endregion

#[test]
fn miniextendr_attr_rejects_unknown_options() {
    let err = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(typo))
        .err()
        .unwrap();
    assert!(err.to_string().contains("unknown `#[miniextendr]` option"));
}

/// The worker options are gone (#2117): each is an unknown option.
#[test]
fn miniextendr_attr_rejects_the_worker_options() {
    for option in [
        quote::quote!(worker),
        quote::quote!(no_worker),
        quote::quote!(worker = true),
        quote::quote!(no_worker = false),
    ] {
        let err = syn::parse2::<MiniextendrFnAttrs>(option.clone())
            .err()
            .unwrap_or_else(|| panic!("`{option}` must error"));
        assert!(
            err.to_string().contains("unknown `#[miniextendr]` option"),
            "{option}: {err}"
        );
    }
}

/// `defaults(...)` is a method option. A function used to accept and drop it,
/// so the formal kept no default; it now points at the parameter spelling.
#[test]
fn miniextendr_attr_refuses_defaults_on_a_function() {
    let err = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(defaults(n = "1")))
        .err()
        .expect("`defaults(...)` on a function must error");
    assert!(
        err.to_string()
            .contains("put `#[miniextendr(default = \"...\")]` on the parameter"),
        "{err}"
    );
}

#[test]
fn miniextendr_attr_rejects_option_arguments() {
    let err = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(invisible("string_value")))
        .err()
        .unwrap();
    assert!(
        err.to_string()
            .contains("does not accept parenthesized arguments")
    );
}

#[test]
fn miniextendr_attr_accepts_multiple_flags() {
    let attrs = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(coerce, invisible))
        .expect("should parse multiple flags");
    assert!(attrs.coerce_all);
    assert_eq!(attrs.force_invisible, Some(true));
}

#[test]
fn miniextendr_attr_accepts_unwrap_in_r() {
    // Tagged-condition transport is now the only mode; `unwrap_in_r` is
    // orthogonal (Result-as-value vs Result-as-error-boundary) and stands alone.
    let attrs = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(unwrap_in_r))
        .expect("should parse unwrap_in_r");
    assert!(attrs.unwrap_in_r);
}

#[test]
fn miniextendr_attr_postfix_parses_and_rejects_conflicts() {
    let attrs = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(noexport, postfix = "_impl"))
        .expect("should parse postfix");
    assert_eq!(attrs.postfix.as_deref(), Some("_impl"));
    assert!(attrs.noexport);
    assert!(attrs.r_name.is_none());

    let err = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(postfix = "_impl", r_name = "f2"))
        .err()
        .expect("postfix + r_name must fail");
    assert!(
        err.to_string().contains("both set the R wrapper name"),
        "{err}"
    );

    let err = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(
        postfix = "_impl",
        s3(generic = "print", class = "widget")
    ))
    .err()
    .expect("postfix + s3 must fail");
    assert!(
        err.to_string().contains("cannot be used with `s3("),
        "{err}"
    );

    let err = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(postfix = ""))
        .err()
        .expect("empty postfix must fail");
    assert!(err.to_string().contains("must not be empty"), "{err}");

    let err = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(postfix = "-impl"))
        .err()
        .expect("non-identifier postfix must fail");
    assert!(
        err.to_string().contains("valid R identifier fragment"),
        "{err}"
    );
}

#[test]
fn miniextendr_attr_serde_error_forms() {
    // Option list: the only accepted form. Unset options stay `None`; the
    // runtime supplies the `kind` tag and the macro the `<crate>_error` prefix.
    let attrs = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(serde_error(tag = "type")))
        .expect("should parse nested serde_error");
    let spec = attrs.serde_error.expect("serde_error set");
    assert_eq!(spec.tag.as_deref(), Some("type"));
    assert_eq!(spec.prefix, None);
    let attrs = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(serde_error(
        tag = "type",
        prefix = "engine"
    )))
    .expect("should parse nested serde_error");
    let spec = attrs.serde_error.expect("serde_error set");
    assert_eq!(spec.tag.as_deref(), Some("type"));
    assert_eq!(spec.prefix.as_deref(), Some("engine"));

    // The serde path is on for every eligible error type under the `serde`
    // feature, so the flag forms carry no information and are rejected.
    for input in [
        quote::quote!(serde_error),
        quote::quote!(serde_error = true),
        quote::quote!(serde_error = false),
        quote::quote!(serde_error()),
    ] {
        let text = input.to_string();
        let err = syn::parse2::<MiniextendrFnAttrs>(input)
            .err()
            .unwrap_or_else(|| panic!("`{text}` must fail"));
        assert!(err.to_string().contains("is not a switch"), "{text}: {err}");
        assert!(
            err.to_string().contains("serde_error(shape = ENGINE)"),
            "{text}: {err}"
        );
    }
}

/// `serde_error(shape = PATH)` (#2207): a named `SerdeErrorShape`, alone or
/// with the function's own options.
#[test]
fn miniextendr_attr_serde_error_shape() {
    use crate::miniextendr_fn::FieldType;

    let attrs = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(serde_error(shape = ENGINE)))
        .expect("shape alone");
    let spec = attrs.serde_error.expect("serde_error set");
    assert_eq!(spec.shape, Some(syn::parse_quote!(ENGINE)));
    assert!(spec.own_shape().is_none(), "no options of its own");

    let attrs = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(serde_error(
        shape = crate::errors::ENGINE,
        as_double("n"),
        prefix = "rate"
    )))
    .expect("shape + own options");
    let spec = attrs.serde_error.expect("serde_error set");
    assert_eq!(spec.shape, Some(syn::parse_quote!(crate::errors::ENGINE)));
    assert_eq!(spec.types, [(FieldType::Double, "n".to_string())]);
    assert_eq!(spec.prefix.as_deref(), Some("rate"));

    // Not a path, or twice.
    for input in [
        quote::quote!(serde_error(shape = "ENGINE")),
        quote::quote!(serde_error(shape(ENGINE))),
        quote::quote!(serde_error(shape)),
        quote::quote!(serde_error(shape = <T as Tr>::ENGINE)),
    ] {
        let text = input.to_string();
        let err = syn::parse2::<MiniextendrFnAttrs>(input)
            .err()
            .unwrap_or_else(|| panic!("`{text}` must fail"));
        assert!(
            err.to_string()
                .contains("takes the path of a `SerdeErrorShape` const"),
            "{text}: {err}"
        );
    }
    let err = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(serde_error(shape = A, shape = B)))
        .err()
        .expect("two shapes");
    assert!(err.to_string().contains("shape is given twice"), "{err}");
}

/// `serde_error(as_character(..), as_integer(..), as_double(..), as_logical(..))`
/// (#2207): each lists payload fields, keyed like `skip` / `rename`.
#[test]
fn miniextendr_attr_serde_error_as_options() {
    use crate::miniextendr_fn::FieldType;

    let attrs = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(serde_error(
        as_character("rule", "column"),
        as_integer("n"),
        as_double("rate"),
        as_logical("exact"),
        rename(rule = "rules"),
        as_character("source")
    )))
    .expect("every as_* option");
    let spec = attrs.serde_error.expect("serde_error set");
    assert_eq!(
        spec.types,
        [
            (FieldType::Character, "rule".to_string()),
            (FieldType::Character, "column".to_string()),
            (FieldType::Integer, "n".to_string()),
            (FieldType::Double, "rate".to_string()),
            (FieldType::Logical, "exact".to_string()),
            (FieldType::Character, "source".to_string()),
        ]
    );
    // A type and a rename of one field compose.
    assert_eq!(spec.rename, [("rule".to_string(), "rules".to_string())]);
}

/// Conflicts among the function's own options: every one is reported, each on
/// the token that repeats or contradicts an earlier option.
#[test]
fn miniextendr_attr_serde_error_as_options_refusals_are_batched() {
    let err = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(serde_error(
        as_integer("n"),
        as_double("n"),
        skip("rule"),
        as_character("rule"),
        as_logical("flag"),
        skip("flag"),
        as_integer("m", "m"),
        as_double = "x",
        as_logical(),
        as_character("")
    )))
    .err()
    .expect("conflicts must fail");
    let messages: Vec<String> = err.into_iter().map(|e| e.to_string()).collect();
    assert_eq!(
        messages,
        [
            "serde_error names `n` in both as_integer and as_double; a field has one R type",
            "serde_error names `rule` in both skip and as_character; a skipped field has no R type",
            "serde_error names `flag` in both as_logical and skip; a skipped field has no R type",
            "serde_error as_integer names `m` twice",
            "serde_error as_double takes a list of field names: `as_double(\"rule\")`",
            "serde_error as_logical needs at least one field name: `as_logical(\"message\")`",
            "serde_error as_character field name must not be empty",
        ]
    );
}

#[test]
fn miniextendr_attr_serde_error_rejects_bad_input() {
    let err = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(serde_error(tags = "x")))
        .err()
        .expect("unknown nested key must fail");
    assert!(
        err.to_string().contains(
            "expected `shape`, `tag`, `prefix`, `skip(...)`, `rename(...)`, `as_character(...)`"
        ),
        "{err}"
    );

    let err = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(serde_error(prefix = "")))
        .err()
        .expect("empty prefix must fail");
    assert!(err.to_string().contains("must not be empty"), "{err}");

    let err =
        syn::parse2::<MiniextendrFnAttrs>(quote::quote!(serde_error(prefix = "p"), unwrap_in_r))
            .err()
            .expect("serde_error + unwrap_in_r must fail");
    assert!(
        err.to_string()
            .contains("cannot be used with `unwrap_in_r`"),
        "{err}"
    );
}

/// `serde_error(skip(...), rename(...))` (#1457): payload-field control.
#[test]
fn miniextendr_attr_serde_error_skip_and_rename() {
    let attrs = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(serde_error(
        skip("message", "source"),
        rename(detail = "info", "kebab-name" = "kebab", line = "at"),
        prefix = "engine"
    )))
    .expect("should parse skip + rename");
    let spec = attrs.serde_error.expect("serde_error set");
    assert_eq!(spec.skip, ["message", "source"]);
    assert_eq!(
        spec.rename,
        [
            ("detail".to_string(), "info".to_string()),
            ("kebab-name".to_string(), "kebab".to_string()),
            ("line".to_string(), "at".to_string()),
        ]
    );
    assert_eq!(spec.prefix.as_deref(), Some("engine"));
    assert_eq!(spec.tag, None);

    // Rust keywords are accepted as field names (`type` is a common one).
    let attrs = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(serde_error(rename(type = "ty"))))
        .expect("keyword field name");
    let spec = attrs.serde_error.expect("serde_error set");
    assert_eq!(spec.rename, [("type".to_string(), "ty".to_string())]);
}

#[test]
fn miniextendr_attr_serde_error_skip_rename_rejects_bad_input() {
    fn err_of(tokens: proc_macro2::TokenStream) -> String {
        syn::parse2::<MiniextendrFnAttrs>(tokens)
            .err()
            .expect("must fail")
            .to_string()
    }

    // Wrong shapes point at the right one.
    let err = err_of(quote::quote!(serde_error(skip = "message")));
    assert!(err.contains("skip(\"message\")"), "{err}");
    let err = err_of(quote::quote!(serde_error(rename = "detail")));
    assert!(err.contains("rename(message = \"detail\")"), "{err}");
    let err = err_of(quote::quote!(serde_error(skip())));
    assert!(err.contains("at least one field name"), "{err}");
    let err = err_of(quote::quote!(serde_error(rename())));
    assert!(err.contains("at least one pair"), "{err}");

    // Names.
    let err = err_of(quote::quote!(serde_error(skip(""))));
    assert!(err.contains("must not be empty"), "{err}");
    let err = err_of(quote::quote!(serde_error(rename(message = ""))));
    assert!(err.contains("must not be empty"), "{err}");
    let err = err_of(quote::quote!(serde_error(skip("a", "a"))));
    assert!(err.contains("names `a` twice"), "{err}");
    let err = err_of(quote::quote!(serde_error(rename(a = "b", a = "c"))));
    assert!(err.contains("names `a` twice"), "{err}");

    // A rename target may not be one of the condition's own slots.
    for reserved in ["message", "call", "kind"] {
        let target = syn::LitStr::new(reserved, proc_macro2::Span::call_site());
        let err = err_of(quote::quote!(serde_error(rename(other = #target))));
        assert!(err.contains("is reserved"), "{reserved}: {err}");
    }

    // Skip and rename of the same field contradict each other.
    let err = err_of(quote::quote!(serde_error(
        skip("message"),
        rename(message = "detail")
    )));
    assert!(err.contains("both skip and rename"), "{err}");
}

#[test]
fn miniextendr_attr_call_parses_and_validates() {
    use crate::r_wrapper_builder::CallAttribution;

    let attrs = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(noexport, call = caller))
        .expect("should parse call = caller");
    assert_eq!(attrs.call_attribution, Some(CallAttribution::Caller));

    let attrs = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(internal, call = "caller"))
        .expect("string form parses too");
    assert_eq!(attrs.call_attribution, Some(CallAttribution::Caller));

    let attrs = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(call = wrapper)).unwrap();
    assert_eq!(attrs.call_attribution, Some(CallAttribution::Wrapper));
    // Saying nothing leaves the decision to the marker / crate default
    // (`None` here).
    let attrs = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(noexport)).unwrap();
    assert_eq!(attrs.call_attribution, None);
    // Attribution and preconditions are independent knobs.
    let attrs =
        syn::parse2::<MiniextendrFnAttrs>(quote::quote!(noexport, no_preconditions, call = caller))
            .expect("no_preconditions + call = caller parses");
    assert_eq!(attrs.call_attribution, Some(CallAttribution::Caller));
    assert_eq!(attrs.preconditions, Some(false));

    let err = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(call = caller))
        .err()
        .expect("call = caller without noexport/internal must fail");
    assert!(
        err.to_string().contains("add `noexport` or `internal`"),
        "{err}"
    );

    // `call = none` (#1851): accepted on any standalone function, S3 methods
    // included, in both forms.
    let attrs = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(call = none)).unwrap();
    assert_eq!(attrs.call_attribution, Some(CallAttribution::NoCall));
    let attrs = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(
        s3(generic = "summary", class = "thing"),
        call = "none"
    ))
    .unwrap();
    assert_eq!(attrs.call_attribution, Some(CallAttribution::NoCall));
    // Not with `call_arg`: `.call` would name a call `none` never reports.
    let err = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(call_arg, call = none))
        .err()
        .expect("call_arg + call = none must fail");
    assert!(
        err.to_string()
            .contains("`call_arg` cannot be combined with `call = none`"),
        "{err}"
    );

    for value in [
        quote::quote!(parent),
        quote::quote!(self),
        quote::quote!("self"),
    ] {
        let err = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(call = #value))
            .err()
            .expect("unknown attribution must fail");
        assert!(
            err.to_string().contains(
                "accepts `wrapper` (the call as written, the default), `caller` (attribute \
                 conditions to the wrapper's caller) or `none` (conditions carry no call)"
            ),
            "{err}"
        );
    }

    let err = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(call = wrapper, call = wrapper))
        .err()
        .expect("two `call = ...` must fail");
    assert!(err.to_string().contains("set more than once"), "{err}");
}

/// `call_arg` (#1834): a flag on any standalone function, exported ones
/// included; refused with `call = caller`, whose wrapper already takes
/// `.call`, and on S3 methods.
#[test]
fn miniextendr_attr_call_arg_parses_and_validates() {
    use crate::r_wrapper_builder::CallAttribution;

    let attrs = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(call_arg)).unwrap();
    assert!(attrs.call_arg);
    assert_eq!(attrs.call_attribution, None);
    let attrs = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(call_arg = false)).unwrap();
    assert!(!attrs.call_arg);
    let attrs =
        syn::parse2::<MiniextendrFnAttrs>(quote::quote!(noexport, call = wrapper, call_arg))
            .unwrap();
    assert!(attrs.call_arg);
    assert_eq!(attrs.call_attribution, Some(CallAttribution::Wrapper));
    assert!(
        !syn::parse2::<MiniextendrFnAttrs>(quote::quote!())
            .unwrap()
            .call_arg
    );

    let err = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(noexport, call = caller, call_arg))
        .err()
        .expect("call_arg with call = caller must fail");
    assert!(
        err.to_string()
            .contains("`call_arg` cannot be combined with `call = caller`"),
        "{err}"
    );

    let err = syn::parse2::<MiniextendrFnAttrs>(quote::quote!(
        call_arg,
        s3(generic = "print", class = "thing")
    ))
    .err()
    .expect("call_arg on an S3 method must fail");
    assert!(
        err.to_string()
            .contains("`call_arg` cannot be used with `s3(...)`"),
        "{err}"
    );
}

#[test]
fn err_parts_mode_expr_selects_the_serde_path() {
    use crate::c_wrapper_builder::ErrPartsMode;
    use crate::miniextendr_fn::{FieldType, SerdeErrorSpec};

    // No options: the runtime probe, handed the `<crate>_error` prefix for
    // its serde arms and the crate marker that declared shapes are keyed by.
    let mode = ErrPartsMode::from_spec(None);
    let ErrPartsMode::Probe { prefix } = &mode else {
        panic!("no spec must select the probe: {mode:?}");
    };
    assert!(prefix.ends_with("_error"), "{prefix}");
    let probe = normalize_tokens(mode.expr());
    assert!(
        probe.contains(&format!(
            "__mx_result_err_parts!(__mx_err,\"{prefix}\",crate::__MiniextendrInitMarker)"
        )),
        "{probe}"
    );
    assert!(!probe.contains("serde_err_parts"), "{probe}");

    // The function's own options become an inline const shape, the last one
    // `serde_err_parts` applies, after the shape declared for the error type;
    // the crate prefix is the fallback.
    let spec = SerdeErrorSpec {
        tag: Some("type".into()),
        prefix: Some("engine".into()),
        skip: vec!["message".into()],
        rename: vec![("source".into(), "cause".into())],
        types: vec![
            (FieldType::Integer, "n".into()),
            (FieldType::Character, "rule".into()),
            (FieldType::Integer, "m".into()),
        ],
        ..SerdeErrorSpec::default()
    };
    const DECLARED: &str =
        "::miniextendr_api::__mx_declared_serde_shape!(__mx_err,crate::__MiniextendrInitMarker)";
    let mode = ErrPartsMode::from_spec(Some(&spec));
    let ErrPartsMode::Serde { prefix, spec: kept } = &mode else {
        panic!("a spec must select serde_err_parts: {mode:?}");
    };
    assert!(prefix.ends_with("_error"), "{prefix}");
    assert_eq!(kept, &spec);
    let serde = normalize_tokens(mode.expr());
    assert!(
        serde.contains(
            "const__MX_SERDE_ERROR_SHAPE:::miniextendr_api::condition::SerdeErrorShape=\
             ::miniextendr_api::condition::SerdeErrorShape::new().tag(\"type\")\
             .prefix(\"engine\").skip(&[\"message\"]).rename(&[(\"source\",\"cause\")])\
             .as_integer(&[\"n\",\"m\"]).as_character(&[\"rule\"]);"
        ),
        "{serde}"
    );
    assert!(
        serde.contains(&format!(
            "::miniextendr_api::condition::serde_err_parts(&__mx_err,\"{prefix}\",&[{DECLARED},&__MX_SERDE_ERROR_SHAPE])"
        )),
        "{serde}"
    );
    assert!(!serde.contains("__mx_result_err_parts"), "{serde}");

    // A named shape alone: no inline const, the path passed as written.
    let spec = SerdeErrorSpec {
        shape: Some(syn::parse_quote!(crate::errors::ENGINE)),
        ..SerdeErrorSpec::default()
    };
    let serde = normalize_tokens(ErrPartsMode::from_spec(Some(&spec)).expr());
    assert!(!serde.contains("const"), "{serde}");
    assert!(
        serde.contains(&format!(
            "serde_err_parts(&__mx_err,\"{prefix}\",&[{DECLARED},&crate::errors::ENGINE])"
        )),
        "{serde}"
    );

    // Both: the declared shape, the named shape, then the function's options.
    let spec = SerdeErrorSpec {
        shape: Some(syn::parse_quote!(ENGINE)),
        types: vec![(FieldType::Double, "n".into())],
        ..SerdeErrorSpec::default()
    };
    let serde = normalize_tokens(ErrPartsMode::from_spec(Some(&spec)).expr());
    assert!(
        serde.contains("SerdeErrorShape::new().as_double(&[\"n\"]);"),
        "{serde}"
    );
    assert!(
        serde.contains(&format!("&[{DECLARED},&ENGINE,&__MX_SERDE_ERROR_SHAPE])")),
        "{serde}"
    );
}

#[test]
fn dots_validation_stmt_raises_argument_condition_with_display_message() {
    // Audit A8: `#[miniextendr(dots = typed_list!(...))]` used to inject
    // `.expect("dots validation failed")`, which Debug-formats the
    // `TypedListError` and leaks PascalCase enum-variant names (e.g.
    // `Missing { name: "x" }`) into the R-visible message — a different
    // style than the direct `typed_list!` path, which already goes through
    // `TypedListError`'s human-phrased `Display` impl. Pin that the
    // generated statement uses `unwrap_or_else` + `{e}` (Display) instead
    // of `expect` (Debug).
    let dots_param = syn::Ident::new("__miniextendr_dots", proc_macro2::Span::call_site());
    // The real `spec_tokens` is the whole `typed_list!(...)` invocation captured
    // as an expression (see `dots_spec` in miniextendr_fn.rs), not the bare spec
    // interior — pass the same shape so `parse_quote!` sees valid Rust.
    let spec_tokens = quote::quote! { typed_list!(x => numeric()) };

    let stmt = crate::build_dots_validation_stmt(
        &syn::punctuated::Punctuated::new(),
        &dots_param,
        &spec_tokens,
    )
    .unwrap();
    let s = normalize_tokens(quote::quote! { #stmt });

    assert!(s.contains("unwrap_or_else"));
    assert!(s.contains(
        "::miniextendr_api::arg_error!(param=\"...\",\"dotsvalidationfailed:{__mx_err}\")"
    ));
    assert!(!s.contains(".expect("));
}

#[test]
fn parsed_fn_adds_inline_never_for_rust_abi() {
    let mut parsed: MiniextendrFunctionParsed = syn::parse2(quote::quote! { fn f() {} }).unwrap();
    parsed.add_inline_never_if_needed();

    let has_inline_never = parsed.item().attrs.iter().any(|attr| {
        attr.path().is_ident("inline")
            && matches!(&attr.meta, syn::Meta::List(list)
                if list.tokens.to_string() == "never")
    });
    assert!(
        has_inline_never,
        "should add #[inline(never)] to Rust ABI functions"
    );
}

#[test]
fn parsed_fn_preserves_explicit_inline() {
    let mut parsed: MiniextendrFunctionParsed =
        syn::parse2(quote::quote! { #[inline(always)] fn f() {} }).unwrap();
    parsed.add_inline_never_if_needed();

    // Should not add inline(never) since inline(always) is already present
    let inline_count = parsed
        .item()
        .attrs
        .iter()
        .filter(|attr| attr.path().is_ident("inline"))
        .count();
    assert_eq!(
        inline_count, 1,
        "should preserve existing #[inline] attribute"
    );
}

#[test]
fn parsed_fn_no_inline_for_extern_c() {
    let mut parsed: MiniextendrFunctionParsed =
        syn::parse2(quote::quote! { extern "C-unwind" fn f() {} }).unwrap();
    parsed.add_inline_never_if_needed();

    let has_inline = parsed
        .item()
        .attrs
        .iter()
        .any(|attr| attr.path().is_ident("inline"));
    assert!(
        !has_inline,
        "should not add #[inline] to extern C functions"
    );
}

fn normalize_tokens(ts: proc_macro2::TokenStream) -> String {
    ts.to_string()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}

#[test]
fn derive_into_list_omits_skipped_named_fields() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        struct Foo {
            a: i32,
            #[list(skip)]
            b: i32,
        }
    })
    .unwrap();

    let expanded = crate::list_derive::derive_into_list(input).unwrap();
    let s = normalize_tokens(expanded);

    assert!(s.contains("\"a\""));
    assert!(!s.contains("\"b\""));
}

#[test]
fn derive_try_from_list_defaults_skipped_named_fields() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        struct Foo {
            a: i32,
            #[list(skip)]
            b: i32,
        }
    })
    .unwrap();

    let expanded = crate::list_derive::derive_try_from_list(input).unwrap();
    let s = normalize_tokens(expanded);

    // Only the read field is looked up; the skipped one is never named, so a
    // repeated `b` in the list is ignored like any other unknown name.
    assert!(s.contains("__mx_field_positions([\"a\"])"));
    assert!(!s.contains("\"b\""));
    assert!(s.contains("b:::core::default::Default::default()"));
}

#[test]
fn derive_try_from_list_looks_fields_up_in_one_sorted_pass() {
    // #1754: the derive hands `List::__mx_field_positions` the field names
    // sorted (it binary-searches them), and each field reads the slot of its
    // own name in that order.
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        struct Foo {
            zeta: f64,
            alpha: f64,
            r#type: f64,
        }
    })
    .unwrap();

    let expanded = crate::list_derive::derive_try_from_list(input).unwrap();
    let s = normalize_tokens(expanded);

    assert!(s.contains("__mx_field_positions([\"alpha\",\"type\",\"zeta\"])?"));
    assert!(s.contains("letzeta:f64={let__elem=__mx_positions[2usize]"));
    assert!(s.contains("letalpha:f64={let__elem=__mx_positions[0usize]"));
    assert!(s.contains("letr#type:f64={let__elem=__mx_positions[1usize]"));
    assert!(s.contains("MissingField(::std::string::String::from(\"type\"))"));
}

#[test]
fn derive_try_from_list_does_not_pin_error_type() {
    // Regression for #861: the per-field bound must not pin
    // `TryFromSexp::Error = SexpError`, otherwise fields like `Vec<f64>`
    // (whose error is `SexpTypeError`) fail to compile with E0271. Instead we
    // bound `TryFromSexp` and require the field error convert into `SexpError`.
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        struct Foo {
            estimate: Vec<f64>,
            sigma: f64,
        }
    })
    .unwrap();

    let expanded = crate::list_derive::derive_try_from_list(input).unwrap();
    let s = normalize_tokens(expanded);

    // No equality bound on the associated Error type.
    assert!(!s.contains("TryFromSexp<Error="));
    // Convertibility bound is present for the numeric-vector field.
    assert!(s.contains("SexpError:::core::convert::From<<Vec<f64>as"));
    // Conversion happens at extraction time.
    assert!(s.contains("Box::new(::miniextendr_api::from_r::SexpError::from(__e))"));
}

/// An absent field reads as `NULL` when its type is written as an optional
/// one, and is a `MissingField` error otherwise.
#[test]
fn derive_try_from_list_reads_absent_optional_fields_as_null() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        struct Foo {
            a: f64,
            b: Option<f64>,
            c: miniextendr_api::Nullable<String>,
        }
    })
    .unwrap();
    let s = normalize_tokens(crate::list_derive::derive_try_from_list(input).unwrap());

    assert_eq!(s.matches("MissingField").count(), 1, "{s}");
    assert!(
        s.contains(r#"MissingField(::std::string::String::from("a"))"#),
        "{s}"
    );
    assert_eq!(
        s.matches(".unwrap_or(::miniextendr_api::SEXP::nil())")
            .count(),
        2,
        "{s}"
    );
}

#[test]
fn derive_into_list_omits_skipped_tuple_fields() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        struct Foo(i32, #[list(skip)] i32, i32);
    })
    .unwrap();

    let expanded = crate::list_derive::derive_into_list(input).unwrap();
    let s = normalize_tokens(expanded);

    assert!(s.contains("into_sexp(__mx_row.0)"));
    assert!(s.contains("into_sexp(__mx_row.2)"));
    assert!(!s.contains("__mx_row.1"));
    assert!(!s.contains("StaticStrings"));
}

#[test]
fn derive_try_from_list_defaults_skipped_tuple_fields() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        struct Foo(i32, #[list(skip)] i32, i32);
    })
    .unwrap();

    let expanded = crate::list_derive::derive_try_from_list(input).unwrap();
    let s = normalize_tokens(expanded);

    assert!(s.contains("expected:2"));
    assert!(s.contains("get_index::<i32>(0isize)"));
    assert!(s.contains("get_index::<i32>(1isize)"));
    assert!(!s.contains("(2isize)"));
    assert!(s.contains("Self(_field0,::core::default::Default::default(),_field2)"));
}

#[test]
fn list_attrs_error_on_unknown_options() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        struct Foo {
            #[list(typo)]
            a: i32,
        }
    })
    .unwrap();

    let err = crate::list_derive::derive_into_list(input).unwrap_err();
    assert!(
        err.to_string()
            .contains("supported: skip, skip_read, skip_write")
    );
}

#[test]
fn list_skip_directions_are_independent() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        struct Foo(A, #[list(skip_read)] B, #[list(skip_write)] C, #[list(skip)] D, E);
    })
    .unwrap();

    // Written: A, B, E. Only those need `IntoR`.
    let s = normalize_tokens(crate::list_derive::derive_into_list(input.clone()).unwrap());
    for (field, ty, written) in [
        (0, "A", true),
        (1, "B", true),
        (2, "C", false),
        (3, "D", false),
        (4, "E", true),
    ] {
        assert_eq!(s.contains(&format!("__mx_row.{field}")), written, "{s}");
        assert_eq!(
            s.contains(&format!("{ty}:::miniextendr_api::into_r::IntoR")),
            written,
            "{s}"
        );
    }

    // Read: A, C, E, at positions 0, 1, 2. Only B and D need `Default`.
    let s = normalize_tokens(crate::list_derive::derive_try_from_list(input).unwrap());
    assert!(s.contains("expected:3"));
    for (field, ty, position) in [(0, "A", 0), (2, "C", 1), (4, "E", 2)] {
        assert!(
            s.contains(&format!(
                "let_field{field}:{ty}=__mx_list.get_index::<{ty}>({position}isize)"
            )),
            "{s}"
        );
        assert!(
            !s.contains(&format!("{ty}:::core::default::Default")),
            "{s}"
        );
    }
    for ty in ["B", "D"] {
        assert!(s.contains(&format!("{ty}:::core::default::Default")), "{s}");
        assert!(
            !s.contains(&format!("{ty}:::miniextendr_api::from_r::TryFromSexp")),
            "{s}"
        );
    }
}

#[test]
fn list_skip_read_with_skip_write_is_skip() {
    let both: syn::DeriveInput = syn::parse2(quote::quote! {
        struct Foo { a: i32, #[list(skip_read, skip_write)] b: B }
    })
    .unwrap();
    let skip: syn::DeriveInput = syn::parse2(quote::quote! {
        struct Foo { a: i32, #[list(skip)] b: B }
    })
    .unwrap();

    for derive in [
        crate::list_derive::derive_into_list,
        crate::list_derive::derive_try_from_list,
    ] {
        assert_eq!(
            derive(both.clone()).unwrap().to_string(),
            derive(skip.clone()).unwrap().to_string()
        );
    }
}

// region: ALTREP derive macro tests

#[test]
fn test_derive_altrep_integer_basic() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        pub struct TestData {
            len: usize,
        }
    })
    .unwrap();

    let output = crate::altrep_derive::derive_altrep_integer(input).unwrap();
    let output_str = output.to_string();

    // Should generate AltrepLen impl
    assert!(output_str.contains("AltrepLen"));
    assert!(output_str.contains("fn altrep_len"));

    // Should generate AltIntegerData impl
    assert!(output_str.contains("AltIntegerData"));
    assert!(output_str.contains("fn elt"));

    // Path (a) / #711: the integer family emits the underlying trait-impl
    // macros directly — it no longer delegates to impl_altinteger_from_data!.
    assert!(
        !output_str.contains("impl_altinteger_from_data"),
        "migrated integer family must not delegate to the declarative macro"
    );
    assert!(output_str.contains("__impl_altrep_base"));
    assert!(output_str.contains("__impl_altvec_materializing_dataptr"));
    assert!(output_str.contains("__impl_altinteger_methods"));
    assert!(output_str.contains("impl_inferbase_integer"));

    // Registration: TypedExternal
    assert!(
        output_str.contains("TypedExternal"),
        "AltrepInteger derive must generate TypedExternal impl"
    );

    // Registration: AltrepClass
    assert!(
        output_str.contains("AltrepClass"),
        "AltrepInteger derive must generate AltrepClass impl"
    );

    // Each DLL load gets fresh class handles, even if R skipped the unload hook.
    assert!(
        output_str.contains("RegisterAltrep") && output_str.contains("ClassCell"),
        "AltrepInteger derive must register through a per-load ClassCell"
    );

    // Registration: IntoR / into_sexp conversion
    assert!(
        output_str.contains("IntoR"),
        "AltrepInteger derive must generate IntoR impl"
    );
    assert!(
        output_str.contains("into_sexp"),
        "AltrepInteger derive must generate into_sexp method"
    );

    assert!(
        !output_str.contains("MX_ALTREP_REGISTRATIONS"),
        "AltrepInteger without a reader should register on first use"
    );

    // Registration: Ref and Mut accessor types
    assert!(
        output_str.contains("TestDataRef"),
        "AltrepInteger derive must generate Ref accessor type"
    );
    assert!(
        output_str.contains("TestDataMut"),
        "AltrepInteger derive must generate Mut accessor type"
    );
}

#[test]
fn test_derive_altrep_integer_with_elt_field() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        #[altrep(elt = "value")]
        pub struct ConstantData {
            value: i32,
            len: usize,
        }
    })
    .unwrap();

    let output = crate::altrep_derive::derive_altrep_integer(input).unwrap();
    let output_str = output.to_string();

    // Should use field for elt()
    assert!(output_str.contains("self . value"));
}

#[test]
fn test_derive_altrep_integer_with_options() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        #[altrep(dataptr, serialize)]
        pub struct VecData {
            data: Vec<i32>,
            len: usize,
        }
    })
    .unwrap();

    let output = crate::altrep_derive::derive_altrep_integer(input).unwrap();
    let output_str = output.to_string();

    // Should pass options to macro
    assert!(output_str.contains("dataptr"));
    assert!(output_str.contains("serialize"));
    assert!(output_str.contains("MX_ALTREP_REGISTRATIONS"));
}

#[test]
fn test_derive_altrep_logical_basic() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        pub struct TestLogical {
            len: usize,
        }
    })
    .unwrap();

    let output = crate::altrep_derive::derive_altrep_logical(input).unwrap();
    let output_str = output.to_string();

    // Should generate AltrepLen impl
    assert!(output_str.contains("AltrepLen"));
    assert!(output_str.contains("fn altrep_len"));

    // Should generate AltLogicalData impl with default NA
    assert!(output_str.contains("AltLogicalData"));
    assert!(output_str.contains("Logical :: Na"));

    // #933: the logical family emits the underlying trait-impl macros
    // directly — it no longer delegates to impl_altlogical_from_data!.
    assert!(
        !output_str.contains("impl_altlogical_from_data"),
        "migrated logical family must not delegate to the declarative macro"
    );
    assert!(output_str.contains("__impl_altrep_base"));
    assert!(output_str.contains("__impl_altvec_materializing_dataptr"));
    assert!(output_str.contains("__impl_altlogical_methods"));
    assert!(output_str.contains("impl_inferbase_logical"));

    // Registration checks: every family derive must generate registration code
    assert!(
        output_str.contains("TypedExternal"),
        "AltrepLogical derive must generate TypedExternal impl"
    );
    assert!(
        output_str.contains("AltrepClass"),
        "AltrepLogical derive must generate AltrepClass impl"
    );
    assert!(
        output_str.contains("RegisterAltrep"),
        "AltrepLogical derive must generate RegisterAltrep impl"
    );
    assert!(
        output_str.contains("IntoR"),
        "AltrepLogical derive must generate IntoR impl"
    );
    assert!(
        output_str.contains("into_sexp"),
        "AltrepLogical derive must generate into_sexp method"
    );
    assert!(
        !output_str.contains("MX_ALTREP_REGISTRATIONS"),
        "AltrepLogical without a reader should register on first use"
    );
    assert!(
        output_str.contains("TestLogicalRef"),
        "AltrepLogical derive must generate Ref accessor type"
    );
    assert!(
        output_str.contains("TestLogicalMut"),
        "AltrepLogical derive must generate Mut accessor type"
    );
}

#[test]
fn test_derive_altrep_logical_with_elt_field() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        #[altrep(elt = "value")]
        pub struct LogicalValue {
            value: miniextendr_api::altrep_data::Logical,
            len: usize,
        }
    })
    .unwrap();

    let output = crate::altrep_derive::derive_altrep_logical(input).unwrap();
    let output_str = normalize_tokens(output);

    // Should use field conversion via Into<Logical>
    assert!(output_str.contains("::core::convert::Into::into(self.value)"));
}

#[test]
fn test_derive_altrep_logical_with_options() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        #[altrep(dataptr)]
        pub struct LogicalVecData {
            value: bool,
            len: usize,
        }
    })
    .unwrap();

    let output = crate::altrep_derive::derive_altrep_logical(input).unwrap();
    let output_str = output.to_string();

    // Should pass options to macro
    assert!(output_str.contains("dataptr"));
}
#[test]
fn test_derive_altrep_real_generates_registration() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        pub struct TestReal {
            len: usize,
        }
    })
    .unwrap();

    let output = crate::altrep_derive::derive_altrep_real(input).unwrap();
    let output_str = output.to_string();

    // Low-level traits — #933: direct emit, no declarative-macro delegation
    assert!(output_str.contains("AltrepLen"));
    assert!(output_str.contains("AltRealData"));
    assert!(
        !output_str.contains("impl_altreal_from_data"),
        "migrated real family must not delegate to the declarative macro"
    );
    assert!(output_str.contains("__impl_altrep_base"));
    assert!(output_str.contains("__impl_altvec_materializing_dataptr"));
    assert!(output_str.contains("__impl_altreal_methods"));
    assert!(output_str.contains("impl_inferbase_real"));

    // Registration: TypedExternal, AltrepClass, RegisterAltrep, IntoR, Ref/Mut
    assert!(
        output_str.contains("TypedExternal"),
        "AltrepReal derive must generate TypedExternal impl"
    );
    assert!(
        output_str.contains("AltrepClass"),
        "AltrepReal derive must generate AltrepClass impl"
    );
    assert!(
        output_str.contains("RegisterAltrep"),
        "AltrepReal derive must generate RegisterAltrep impl"
    );
    assert!(
        output_str.contains("IntoR"),
        "AltrepReal derive must generate IntoR impl"
    );
    assert!(
        output_str.contains("into_sexp"),
        "AltrepReal derive must generate into_sexp method"
    );
    assert!(
        !output_str.contains("MX_ALTREP_REGISTRATIONS"),
        "AltrepReal without a reader should register on first use"
    );
    assert!(
        output_str.contains("TestRealRef"),
        "AltrepReal derive must generate Ref accessor type"
    );
    assert!(
        output_str.contains("TestRealMut"),
        "AltrepReal derive must generate Mut accessor type"
    );
}

#[test]
fn test_derive_altrep_raw_generates_registration() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        pub struct TestRaw {
            len: usize,
        }
    })
    .unwrap();

    let output = crate::altrep_derive::derive_altrep_raw(input).unwrap();
    let output_str = output.to_string();

    // Low-level traits — #933: direct emit, no declarative-macro delegation
    assert!(output_str.contains("AltrepLen"));
    assert!(output_str.contains("AltRawData"));
    assert!(
        !output_str.contains("impl_altraw_from_data"),
        "migrated raw family must not delegate to the declarative macro"
    );
    assert!(output_str.contains("__impl_altrep_base"));
    assert!(output_str.contains("__impl_altvec_materializing_dataptr"));
    assert!(output_str.contains("__impl_altraw_methods"));
    assert!(output_str.contains("impl_inferbase_raw"));

    // Registration
    assert!(
        output_str.contains("TypedExternal"),
        "AltrepRaw derive must generate TypedExternal impl"
    );
    assert!(
        output_str.contains("AltrepClass"),
        "AltrepRaw derive must generate AltrepClass impl"
    );
    assert!(
        output_str.contains("RegisterAltrep"),
        "AltrepRaw derive must generate RegisterAltrep impl"
    );
    assert!(
        output_str.contains("IntoR"),
        "AltrepRaw derive must generate IntoR impl"
    );
    assert!(
        output_str.contains("into_sexp"),
        "AltrepRaw derive must generate into_sexp method"
    );
    assert!(
        !output_str.contains("MX_ALTREP_REGISTRATIONS"),
        "AltrepRaw without a reader should register on first use"
    );
    assert!(
        output_str.contains("TestRawRef"),
        "AltrepRaw derive must generate Ref accessor type"
    );
    assert!(
        output_str.contains("TestRawMut"),
        "AltrepRaw derive must generate Mut accessor type"
    );
}

#[test]
fn test_derive_altrep_string_generates_registration() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        pub struct TestString {
            len: usize,
        }
    })
    .unwrap();

    let output = crate::altrep_derive::derive_altrep_string(input).unwrap();
    let output_str = output.to_string();

    // Low-level traits — #933: direct emit, no declarative-macro delegation.
    // String's default arm routes through the whole-vector STRSXP
    // materialization macro (no typed contiguous dataptr).
    assert!(output_str.contains("AltrepLen"));
    assert!(output_str.contains("AltStringData"));
    assert!(
        !output_str.contains("impl_altstring_from_data"),
        "migrated string family must not delegate to the declarative macro"
    );
    assert!(output_str.contains("__impl_altrep_base"));
    assert!(output_str.contains("__impl_altvec_string_dataptr"));
    assert!(output_str.contains("__impl_altstring_methods"));
    assert!(output_str.contains("impl_inferbase_string"));

    // Registration
    assert!(
        output_str.contains("TypedExternal"),
        "AltrepString derive must generate TypedExternal impl"
    );
    assert!(
        output_str.contains("AltrepClass"),
        "AltrepString derive must generate AltrepClass impl"
    );
    assert!(
        output_str.contains("RegisterAltrep"),
        "AltrepString derive must generate RegisterAltrep impl"
    );
    assert!(
        output_str.contains("IntoR"),
        "AltrepString derive must generate IntoR impl"
    );
    assert!(
        output_str.contains("into_sexp"),
        "AltrepString derive must generate into_sexp method"
    );
    assert!(
        !output_str.contains("MX_ALTREP_REGISTRATIONS"),
        "AltrepString without a reader should register on first use"
    );
    assert!(
        output_str.contains("TestStringRef"),
        "AltrepString derive must generate Ref accessor type"
    );
    assert!(
        output_str.contains("TestStringMut"),
        "AltrepString derive must generate Mut accessor type"
    );
}

#[test]
fn test_derive_altrep_complex_generates_registration() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        pub struct TestComplex {
            len: usize,
        }
    })
    .unwrap();

    let output = crate::altrep_derive::derive_altrep_complex(input).unwrap();
    let output_str = output.to_string();

    // Low-level traits — #933: direct emit, no declarative-macro delegation
    assert!(output_str.contains("AltrepLen"));
    assert!(output_str.contains("AltComplexData"));
    assert!(
        !output_str.contains("impl_altcomplex_from_data"),
        "migrated complex family must not delegate to the declarative macro"
    );
    assert!(output_str.contains("__impl_altrep_base"));
    assert!(output_str.contains("__impl_altvec_materializing_dataptr"));
    assert!(output_str.contains("__impl_altcomplex_methods"));
    assert!(output_str.contains("impl_inferbase_complex"));

    // Registration
    assert!(
        output_str.contains("TypedExternal"),
        "AltrepComplex derive must generate TypedExternal impl"
    );
    assert!(
        output_str.contains("AltrepClass"),
        "AltrepComplex derive must generate AltrepClass impl"
    );
    assert!(
        output_str.contains("RegisterAltrep"),
        "AltrepComplex derive must generate RegisterAltrep impl"
    );
    assert!(
        output_str.contains("IntoR"),
        "AltrepComplex derive must generate IntoR impl"
    );
    assert!(
        output_str.contains("into_sexp"),
        "AltrepComplex derive must generate into_sexp method"
    );
    assert!(
        !output_str.contains("MX_ALTREP_REGISTRATIONS"),
        "AltrepComplex without a reader should register on first use"
    );
    assert!(
        output_str.contains("TestComplexRef"),
        "AltrepComplex derive must generate Ref accessor type"
    );
    assert!(
        output_str.contains("TestComplexMut"),
        "AltrepComplex derive must generate Mut accessor type"
    );
}
// endregion

// region: ALTREP list registration test

#[test]
fn test_derive_altrep_list_generates_registration() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        pub struct TestListData {
            len: usize,
        }
    })
    .unwrap();

    let output = crate::altrep_derive::derive_altrep_list(input).unwrap();
    let output_str = output.to_string();

    // Must generate registration (not just low-level traits)
    assert!(
        output_str.contains("TypedExternal"),
        "AltrepList derive must generate TypedExternal"
    );
    assert!(
        output_str.contains("AltrepClass"),
        "AltrepList derive must generate AltrepClass"
    );
    assert!(
        output_str.contains("RegisterAltrep"),
        "AltrepList derive must generate RegisterAltrep"
    );
    assert!(
        output_str.contains("IntoR"),
        "AltrepList derive must generate IntoR"
    );
    assert!(
        output_str.contains("into_sexp"),
        "AltrepList derive must generate into_sexp"
    );
    assert!(
        !output_str.contains("MX_ALTREP_REGISTRATIONS"),
        "AltrepList without a reader should register on first use"
    );
    assert!(
        output_str.contains("TestListDataRef"),
        "AltrepList derive must generate Ref accessor type"
    );
    assert!(
        output_str.contains("TestListDataMut"),
        "AltrepList derive must generate Mut accessor type"
    );

    // Low-level list traits — #933: direct emit, no declarative-macro delegation
    assert!(output_str.contains("AltrepLen"));
    assert!(output_str.contains("AltListData"));
    assert!(
        !output_str.contains("impl_altlist_from_data"),
        "migrated list family must not delegate to the declarative macro"
    );
    assert!(output_str.contains("__impl_altrep_base"));
    assert!(output_str.contains("AltList"));
    assert!(output_str.contains("with_reader"));
    assert!(output_str.contains("impl_inferbase_list"));
}
// endregion

// region: ALTREP class attribute tests

#[test]
fn test_derive_altrep_class_attr() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        #[altrep(class = "CustomName")]
        pub struct TestData {
            data: Vec<i32>,
            len: usize,
        }
    })
    .unwrap();

    let output = crate::altrep::derive_altrep(input).unwrap();
    let output_str = output.to_string();

    assert!(
        output_str.contains("CustomName"),
        "class name must appear in output"
    );
    assert!(
        output_str.contains("TypedExternal"),
        "must generate TypedExternal"
    );
    assert!(
        output_str.contains("RegisterAltrep"),
        "must generate RegisterAltrep"
    );
}

#[test]
fn test_derive_altrep_family_class_attr() {
    // Test that family-specific derives also respect #[altrep(class = "...")]
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        #[altrep(class = "MyCustomInteger")]
        pub struct CustomIntData {
            len: usize,
        }
    })
    .unwrap();

    let output = crate::altrep_derive::derive_altrep_integer(input).unwrap();
    let output_str = output.to_string();

    assert!(
        output_str.contains("MyCustomInteger"),
        "family derive must use custom class name from #[altrep(class = ...)]"
    );
    assert!(output_str.contains("TypedExternal"));
    assert!(output_str.contains("RegisterAltrep"));
    assert!(output_str.contains("IntoR"));
}
// endregion

// region: ALTREP guard mode tests

#[test]
fn test_derive_altrep_integer_unsafe_guard() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        #[altrep(r#unsafe)]
        pub struct FastData {
            len: usize,
        }
    })
    .unwrap();

    let output = crate::altrep_derive::derive_altrep_integer(input).unwrap();
    let output_str = output.to_string();

    // Non-default guard: should expand individual macros, not impl_altinteger_from_data!
    assert!(!output_str.contains("impl_altinteger_from_data"));
    assert!(output_str.contains("__impl_altrep_base"));
    assert!(output_str.contains("Unsafe"));
    assert!(output_str.contains("__impl_altvec_materializing_dataptr"));
}

#[test]
fn test_derive_altrep_integer_r_unwind_guard() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        #[altrep(r_unwind)]
        pub struct SafeData {
            len: usize,
        }
    })
    .unwrap();

    let output = crate::altrep_derive::derive_altrep_integer(input).unwrap();
    let output_str = output.to_string();

    // RUnwind is the default guard. Pre-#711 this used the high-level
    // impl_altinteger_from_data! macro; the integer family now emits the
    // underlying __impl_* macros directly (with the default RUnwind guard).
    assert!(!output_str.contains("impl_altinteger_from_data"));
    assert!(output_str.contains("__impl_altrep_base"));
    assert!(output_str.contains("__impl_altvec_materializing_dataptr"));
    assert!(output_str.contains("RUnwind"));
}

#[test]
fn test_derive_altrep_integer_rust_unwind_guard_uses_expanded_path() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        #[altrep(rust_unwind)]
        pub struct DefaultData {
            len: usize,
        }
    })
    .unwrap();

    let output = crate::altrep_derive::derive_altrep_integer(input).unwrap();
    let output_str = output.to_string();

    // rust_unwind is non-default (RUnwind is default) — should use expanded path
    assert!(!output_str.contains("impl_altinteger_from_data"));
    assert!(output_str.contains("__impl_altrep_base"));
    assert!(output_str.contains("RustUnwind"));
    assert!(output_str.contains("__impl_altvec_materializing_dataptr"));
}

#[test]
fn test_derive_altrep_unsafe_guard_with_serialize() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        #[altrep(r#unsafe, serialize)]
        pub struct SerData {
            len: usize,
        }
    })
    .unwrap();

    let output = crate::altrep_derive::derive_altrep_integer(input).unwrap();
    let output_str = output.to_string();

    // Expanded path emits __impl_altrep_base!(Ty, Unsafe, with_serialize)
    assert!(output_str.contains("__impl_altrep_base"));
    assert!(output_str.contains("with_serialize"));
    assert!(output_str.contains("Unsafe"));
    assert!(output_str.contains("__impl_altvec_materializing_dataptr"));
}

#[test]
fn test_derive_altrep_list_with_guard() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        #[altrep(r_unwind)]
        pub struct ListData {
            len: usize,
        }
    })
    .unwrap();

    let output = crate::altrep_derive::derive_altrep_list(input).unwrap();
    let output_str = output.to_string();

    // #933: direct emit with the resolved (default RUnwind) guard
    assert!(!output_str.contains("impl_altlist_from_data"));
    assert!(output_str.contains("__impl_altrep_base"));
    assert!(output_str.contains("RUnwind"));
}
// endregion

// region: ALTREP invalid option combo tests

#[test]
fn test_derive_altrep_real_accepts_subset() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        #[altrep(subset)]
        pub struct GoodReal {
            len: usize,
        }
    })
    .unwrap();

    // subset is now supported for all atomic types including real
    crate::altrep_derive::derive_altrep_real(input).unwrap();
}

#[test]
fn test_derive_altrep_logical_accepts_subset() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        #[altrep(subset)]
        pub struct GoodLogical {
            len: usize,
        }
    })
    .unwrap();

    crate::altrep_derive::derive_altrep_logical(input).unwrap();
}

#[test]
fn test_derive_altrep_raw_accepts_subset() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        #[altrep(subset)]
        pub struct GoodRaw {
            len: usize,
        }
    })
    .unwrap();

    crate::altrep_derive::derive_altrep_raw(input).unwrap();
}

#[test]
fn test_derive_altrep_string_accepts_subset() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        #[altrep(subset)]
        pub struct GoodString {
            len: usize,
        }
    })
    .unwrap();

    crate::altrep_derive::derive_altrep_string(input).unwrap();
}

#[test]
fn test_derive_altrep_integer_rejects_dataptr_plus_subset() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        #[altrep(dataptr, subset)]
        pub struct BadCombo {
            len: usize,
        }
    })
    .unwrap();

    let err = crate::altrep_derive::derive_altrep_integer(input).unwrap_err();
    assert!(err.to_string().contains("mutually exclusive"));
}

#[test]
fn test_derive_altrep_complex_rejects_dataptr_plus_subset() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        #[altrep(dataptr, subset)]
        pub struct BadCombo {
            len: usize,
        }
    })
    .unwrap();

    let err = crate::altrep_derive::derive_altrep_complex(input).unwrap_err();
    assert!(err.to_string().contains("mutually exclusive"));
}

#[test]
fn test_derive_altrep_list_rejects_dataptr() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        #[altrep(dataptr)]
        pub struct BadList {
            len: usize,
        }
    })
    .unwrap();

    let err = crate::altrep_derive::derive_altrep_list(input).unwrap_err();
    assert!(err.to_string().contains("not supported"));
}

#[test]
fn test_derive_altrep_list_accepts_serialize() {
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        #[altrep(serialize)]
        pub struct GoodList {
            len: usize,
        }
    })
    .unwrap();

    // serialize is now supported for list
    crate::altrep_derive::derive_altrep_list(input).unwrap();
}

#[test]
fn test_derive_altrep_real_subset_accepted_with_guard_too() {
    // subset is now supported for real, even with non-default guard
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        #[altrep(r#unsafe, subset)]
        pub struct GoodReal {
            len: usize,
        }
    })
    .unwrap();

    crate::altrep_derive::derive_altrep_real(input).unwrap();
}

#[test]
fn test_altrep_try_from_sexp_expected_tag_uses_family_base() {
    // #890: the not-an-ALTREP diagnostic must report the family's base
    // SEXPTYPE (via AltrepClass::BASE), not a hardcoded INTSXP.
    let input: syn::DeriveInput = syn::parse2(quote::quote! {
        pub struct DiagReal {
            len: usize,
        }
    })
    .unwrap();

    let expanded = crate::altrep_derive::derive_altrep_real(input).unwrap();
    let s = normalize_tokens(expanded);

    assert!(s.contains("BASE.sexptype()"));
    assert!(!s.contains("expected:SEXPTYPE::INTSXP"));
    // The data1-downcast branch legitimately expects an EXTPTRSXP.
    assert!(s.contains("expected:SEXPTYPE::EXTPTRSXP"));
}

#[test]
fn test_derive_altrep_clone_duplicate_composes_and_is_opt_in() {
    let input = |options: proc_macro2::TokenStream| {
        syn::parse2::<syn::DeriveInput>(quote::quote! {
            #[altrep(len = "len", elt = "value", #options)]
            struct Value { len: usize, value: i32 }
        })
        .unwrap()
    };
    let plain = crate::altrep_derive::derive_altrep_integer(input(quote::quote! {}))
        .unwrap()
        .to_string();
    assert!(!plain.contains("HAS_DUPLICATE"));
    let cloned = crate::altrep_derive::derive_altrep_integer(input(
        quote::quote! { duplicate = "clone", serialize },
    ))
    .unwrap()
    .to_string();
    assert!(cloned.contains("duplicate_altrep_owner"));
    assert!(cloned.contains("with_serialize"));
    assert!(cloned.contains("HAS_DUPLICATE"));
    // Returning the same object from Duplicate would let an alias's element
    // and attribute edits reach the original, so there is no "shared" policy.
    for options in [
        quote::quote! { duplicate = "shared" },
        quote::quote! { duplicate = "unknown" },
        quote::quote! { duplicate = "clone", no_lowlevel },
        quote::quote! { duplicate = "clone", duplicate = "clone" },
    ] {
        assert!(crate::altrep_derive::derive_altrep_integer(input(options)).is_err());
    }
}
// endregion

// region: ALTREP sidecar storage

/// Every ALTREP family emits the ExternalPtr slot storage and Rust handle
/// accessors for `Sidecar<T>` fields, and none of the R class field wrappers.
#[test]
fn test_derive_altrep_sidecars_use_handle_storage_without_r_field_wrappers() {
    let derives = [
        crate::altrep_derive::derive_altrep_integer,
        crate::altrep_derive::derive_altrep_real,
        crate::altrep_derive::derive_altrep_logical,
        crate::altrep_derive::derive_altrep_raw,
        crate::altrep_derive::derive_altrep_string,
        crate::altrep_derive::derive_altrep_complex,
        crate::altrep_derive::derive_altrep_list,
    ];
    for derive in derives {
        let input = syn::parse_quote! {
            #[altrep(manual, no_lowlevel, class = "VisibleVector")]
            struct Owner {
                #[r_data(ref)]
                pub values: Sidecar<SEXP>,
                #[r_data(mut)]
                label: Sidecar<String>,
            }
        };
        let output = derive(input).unwrap().to_string();
        syn::parse2::<syn::File>(output.parse().unwrap()).unwrap();
        assert!(output.contains("R_SLOT_COUNT : usize = 2usize"), "{output}");
        assert!(output.contains("pub fn values (ptr :"), "{output}");
        assert!(!output.contains("fn set_values"), "{output}");
        assert!(output.contains("fn set_label (ptr :"), "{output}");
        assert!(output.contains("CARGO_PKG_VERSION"), "{output}");
        assert!(output.contains("str = \"VisibleVector\""), "{output}");
        assert!(!output.contains("IntoExternalPtr"), "{output}");
        assert!(!output.contains("__MxWrapper"), "{output}");
        assert!(!output.contains("MX_SIDECAR_ACCESSORS"), "{output}");
    }
}

/// A sidecar needs `#[r_data]` and a `Sidecar<T>` type, and ALTREP has no R
/// field wrappers to name or configure.
#[test]
fn test_derive_altrep_rejects_unattached_sidecars_and_r_field_options() {
    for field in [
        quote::quote! { values: Sidecar<SEXP> },
        quote::quote! { #[r_data] values: SEXP },
        quote::quote! { #[r_data] selector: RSidecar },
        quote::quote! { #[r_data(name = "x")] values: Sidecar<SEXP> },
    ] {
        let input = syn::parse_quote! {
            #[altrep(manual, no_lowlevel)]
            struct Owner { #field }
        };
        assert!(crate::altrep_derive::derive_altrep_integer(input).is_err());
    }
}
// endregion

// region: preconditions / no_preconditions and the no-preconditions-default feature

/// Whether an item keeps its type-derived checks when nothing below it (no
/// parameter spelling) speaks: the fn / impl attribute, then the crate default
/// (`crate_default`), then this build's `no-preconditions-default` feature.
fn item_keeps_checks(
    item: Option<bool>,
    impl_level: Option<bool>,
    crate_default: Option<bool>,
) -> bool {
    crate::r_preconditions::resolve_item_type_checks(
        item,
        impl_level,
        crate_default,
        cfg!(feature = "no-preconditions-default"),
    )
}

/// Under the `no-preconditions-default` feature a bare `#[miniextendr]` drops the R-side
/// type checks, and a crate `preconditions = true` keeps them: the crate
/// default sits above the feature (#1566). The call attribution is
/// independent: it resolves to `wrapper`.
///
/// Run with: `cargo test -p miniextendr-macros --features no-preconditions-default`
#[cfg(feature = "no-preconditions-default")]
#[test]
fn no_preconditions_default_fn_attrs_drop_preconditions() {
    let attrs: MiniextendrFnAttrs = syn::parse2(quote::quote! {}).unwrap();
    assert_eq!(attrs.preconditions, None, "the attribute says nothing");
    assert!(
        !item_keeps_checks(attrs.preconditions, None, None),
        "the feature drops the checks by default"
    );
    assert!(
        item_keeps_checks(attrs.preconditions, None, Some(true)),
        "the crate default beats the feature"
    );
    assert_eq!(attrs.call_attribution, None);
    assert_eq!(
        crate::r_wrapper_builder::CallAttribution::resolve(
            None,
            attrs.call_attribution,
            None,
            false
        ),
        crate::r_wrapper_builder::CallAttribution::Wrapper,
    );
    let impl_attrs: crate::miniextendr_impl::ImplAttrs = syn::parse2(quote::quote! {}).unwrap();
    assert_eq!(impl_attrs.preconditions, None);
    assert!(!item_keeps_checks(None, impl_attrs.preconditions, None));
    // A parameter's own spelling beats the feature too.
    let sig: syn::Signature = syn::parse_str("fn f(n: i32, x: f64)").unwrap();
    let unchecked = crate::r_preconditions::unchecked_params(
        &sig.inputs,
        &Default::default(),
        |name| (name == "n").then_some(true),
        None,
        None,
        None,
    );
    assert_eq!(unchecked, ["x".to_string()].into_iter().collect());
}

/// `preconditions` restores the checks one item at a time under the feature.
#[cfg(feature = "no-preconditions-default")]
#[test]
fn no_preconditions_default_preconditions_restores_checks() {
    for input in [
        quote::quote! { preconditions },
        quote::quote! { preconditions = true },
        quote::quote! { no_preconditions = false },
    ] {
        let attrs: MiniextendrFnAttrs = syn::parse2(input.clone()).unwrap();
        assert!(
            item_keeps_checks(attrs.preconditions, None, None),
            "{input} keeps the checks"
        );
    }
    let impl_attrs: crate::miniextendr_impl::ImplAttrs =
        syn::parse2(quote::quote! { preconditions }).unwrap();
    assert!(item_keeps_checks(None, impl_attrs.preconditions, None));
}

#[cfg(not(feature = "no-preconditions-default"))]
#[test]
fn default_fn_attrs_keep_preconditions() {
    let attrs: MiniextendrFnAttrs = syn::parse2(quote::quote! {}).unwrap();
    assert_eq!(attrs.preconditions, None);
    assert!(
        item_keeps_checks(attrs.preconditions, None, None),
        "the checks are on by default"
    );
    assert!(
        !item_keeps_checks(attrs.preconditions, None, Some(false)),
        "a crate `preconditions = false` drops them"
    );
    assert_eq!(
        attrs.call_attribution, None,
        "without an explicit spelling the attribute says nothing about the call"
    );
}

/// The pair joins the shared flag table: bare and `= bool` on a fn, and the
/// last one written wins, like `coerce` / `no_coerce`.
#[test]
fn preconditions_pair_parses_on_fns_last_wins() {
    let prec = |input: proc_macro2::TokenStream| {
        syn::parse2::<MiniextendrFnAttrs>(input)
            .unwrap()
            .preconditions
    };
    assert_eq!(prec(quote::quote! { no_preconditions }), Some(false));
    assert_eq!(prec(quote::quote! { no_preconditions = true }), Some(false));
    assert_eq!(prec(quote::quote! { no_preconditions = false }), Some(true));
    assert_eq!(prec(quote::quote! { preconditions }), Some(true));
    assert_eq!(prec(quote::quote! { preconditions = true }), Some(true));
    assert_eq!(prec(quote::quote! { preconditions = false }), Some(false));
    assert_eq!(
        prec(quote::quote! { preconditions, no_preconditions }),
        Some(false)
    );
    assert_eq!(
        prec(quote::quote! { no_preconditions, preconditions }),
        Some(true)
    );
    assert_eq!(
        prec(quote::quote! { no_preconditions, no_preconditions = false }),
        Some(true)
    );
    assert_eq!(prec(quote::quote! { noexport }), None);
}

/// On an impl block the pair is bare, like every impl flag, and last-wins.
#[test]
fn preconditions_pair_parses_on_impls_last_wins() {
    let prec = |input: proc_macro2::TokenStream| {
        syn::parse2::<crate::miniextendr_impl::ImplAttrs>(input)
            .unwrap()
            .preconditions
    };
    assert_eq!(prec(quote::quote! { r6, no_preconditions }), Some(false));
    assert_eq!(prec(quote::quote! { preconditions }), Some(true));
    assert_eq!(
        prec(quote::quote! { preconditions, no_preconditions }),
        Some(false)
    );
    assert_eq!(
        prec(quote::quote! { no_preconditions, preconditions }),
        Some(true)
    );
    assert_eq!(prec(quote::quote! { r6 }), None);
}

/// A spelling the parser does not know gets the ordinary unknown-option error.
#[test]
fn unknown_fn_flags_get_the_unknown_option_error() {
    for input in [
        quote::quote! { fast },
        quote::quote! { no_fast },
        quote::quote! { no_call_attribution },
    ] {
        let err = syn::parse2::<MiniextendrFnAttrs>(input.clone())
            .err()
            .unwrap_or_else(|| panic!("{input} must fail"))
            .to_string();
        assert!(
            err.starts_with("unknown `#[miniextendr]` option; expected one of:"),
            "{err}"
        );
    }
    for input in [
        quote::quote! { fast = true },
        quote::quote! { no_call_attribution = true },
    ] {
        let err = syn::parse2::<MiniextendrFnAttrs>(input.clone())
            .err()
            .unwrap_or_else(|| panic!("{input} must fail"))
            .to_string();
        assert!(
            err.starts_with("unknown `#[miniextendr]` option `"),
            "{err}"
        );
        assert!(err.contains("preconditions, no_preconditions"), "{err}");
    }
}

/// An unknown bare impl ident is an unknown option, not an unknown class system.
#[test]
fn unknown_impl_flags_get_the_unknown_option_error() {
    for input in [
        quote::quote! { flutter },
        quote::quote! { fast },
        quote::quote! { r6, no_fast },
        quote::quote! { no_call_attribution },
    ] {
        let err = syn::parse2::<crate::miniextendr_impl::ImplAttrs>(input.clone())
            .err()
            .unwrap_or_else(|| panic!("{input} must fail"))
            .to_string();
        assert!(err.starts_with("unknown impl block option `"), "{err}");
        assert!(err.contains("preconditions, no_preconditions"), "{err}");
    }
}
// endregion

#[test]
fn serialize_attribute_accepts_boolean_forms_and_rejects_result_transport_conflicts() {
    for input in [quote::quote!(serialize), quote::quote!(serialize = true)] {
        assert!(syn::parse2::<MiniextendrFnAttrs>(input).unwrap().serialize);
    }
    assert!(
        !syn::parse2::<MiniextendrFnAttrs>(quote::quote!(serialize = false))
            .unwrap()
            .serialize
    );
    for input in [
        quote::quote!(serialize, unwrap_in_r),
        quote::quote!(serialize, serde_error(prefix = "example")),
    ] {
        let err = syn::parse2::<MiniextendrFnAttrs>(input)
            .err()
            .expect("conflict must fail");
        assert!(
            err.to_string()
                .contains("serializes the complete return value")
        );
    }
}

// region: declared R formals (#1842)

/// Every message of a parse error, combined errors included.
fn parse_errors(tokens: proc_macro2::TokenStream) -> Vec<String> {
    syn::parse2::<MiniextendrFunctionParsed>(tokens)
        .err()
        .expect("must be rejected")
        .into_iter()
        .map(|error| error.to_string())
        .collect()
}

/// `r_name = ".."` names the parameter's R formal and combines with the other
/// per-parameter options, in one attribute or in several. Defaults stay keyed
/// by Rust name; the builders take them keyed by formal, which also keeps the
/// default of a `_count` parameter (formal `count`).
#[test]
fn parsed_fn_formal_spellings() {
    let parsed = parsed_fn(quote::quote! {
        fn f(
            x: f64,
            #[miniextendr(r_name = "conf.int", default = "FALSE")] fml_conf_int: bool,
            #[miniextendr(default = "0.95")]
            #[miniextendr(r_name = "conf.level")]
            fml_conf_level: f64,
            #[miniextendr(r_name = ".data")] _fml_data: SEXP,
            plain_name: i32,
            #[miniextendr(default = "1L")] _count: i32,
        ) {}
    });
    let formals = parsed.formals();
    assert_eq!(formals.of("fml_conf_int"), "conf.int");
    assert_eq!(formals.of("fml_conf_level"), "conf.level");
    assert_eq!(formals.of("_fml_data"), ".data");
    assert_eq!(formals.of("plain_name"), "plain_name");
    assert_eq!(
        parsed
            .param_defaults()
            .get("fml_conf_int")
            .map(String::as_str),
        Some("FALSE")
    );
    let builder = crate::r_wrapper_builder::RArgumentBuilder::new(parsed.inputs())
        .with_formals(formals.clone())
        .with_defaults(formals.rekey(parsed.param_defaults()));
    // `_count`'s default is keyed `_count`; its formal is `count`.
    assert_eq!(
        builder.build_formals(),
        "x, conf.int = FALSE, conf.level = 0.95, .data, plain_name, count = 1L"
    );
    assert_eq!(
        builder.build_call_args(),
        "x, conf.int, conf.level, .data, plain_name, count"
    );
}

/// A `default` on a `Missing<T>` parameter (#2161) with a declared formal:
/// the formal shows the default under the declared name, the call argument
/// tests `missing()` of that name, and the omission note documents it.
#[test]
fn parsed_fn_formal_missing_default() {
    let parsed = parsed_fn(quote::quote! {
        fn f(
            #[miniextendr(r_name = "conf.level", default = "0.95")] fml_conf_level: Missing<f64>,
            #[miniextendr(default = "1L")] _count: Missing<i32>,
        ) {}
    });
    let formals = parsed.formals();
    let builder = crate::r_wrapper_builder::RArgumentBuilder::new(parsed.inputs())
        .with_formals(formals.clone())
        .with_defaults(formals.rekey(parsed.param_defaults()))
        .with_absent_formals(parsed.absent_formals());
    assert_eq!(builder.build_formals(), "conf.level = 0.95, count = 1L");
    assert_eq!(
        builder.build_call_args_vec(),
        [
            "if (missing(conf.level)) quote(expr=) else conf.level",
            "if (missing(count)) quote(expr=) else count",
        ]
    );
    let docs = parsed.missing_default_param_docs();
    let mut names: Vec<&str> = docs.keys().map(String::as_str).collect();
    names.sort_unstable();
    assert_eq!(names, ["conf.level", "count"]);
}

/// `rng(seed = ..)` (#2198) names the seed parameter by its Rust name; the
/// seed contract reads the parameter's declared formal, which has no type
/// check either (`set.seed()` validates it).
#[test]
fn rng_seed_reads_the_declared_formal() {
    let wrapper = fn_r_wrapper(
        quote::quote!(rng(seed = fml_seed)),
        quote::quote! {
            pub fn seeded_draws(
                n: i32,
                #[miniextendr(r_name = "seed.value", default = "NULL")] fml_seed: Option<i64>,
                rng: &RngGuard,
            ) -> Vec<f64> {
                unimplemented!()
            }
        },
    );
    for needle in [
        "seeded_draws <- function(n, seed.value = NULL)",
        "@param seed.value Supply one non-missing whole number",
        "if (is.null(seed.value)) {",
        "set.seed(seed.value)",
        ".mx_rng_state <- structure(seed.value, kind = as.list(RNGkind()))",
    ] {
        assert!(wrapper.contains(needle), "no `{needle}` in\n{wrapper}");
    }
    assert!(
        !wrapper.contains(".miniextendr_arg_error(\"seed.value\""),
        "the seed has no type check\n{wrapper}"
    );
    assert!(
        !wrapper.contains("fml_"),
        "a Rust name reached R:\n{wrapper}"
    );
}

/// A declared formal must be a syntactic R name the generated wrapper
/// doesn't use itself; each refusal names the parameter and the formal and
/// points at the literal.
#[test]
fn parsed_fn_formal_refusals() {
    for (formal, problem) in [
        ("", "is empty"),
        ("1x", "is not a syntactic R name"),
        ("conf int", "is not a syntactic R name"),
        ("_x", "is not a syntactic R name"),
        (".1x", "is not a syntactic R name"),
        ("x-y", "is not a syntactic R name"),
        ("na.rm\u{e9}", "is not a syntactic R name"),
        ("if", "is an R reserved word"),
        ("TRUE", "is an R reserved word"),
        ("NA_real_", "is an R reserved word"),
        ("...", "is R's `...`"),
        ("..1", "is R's `...`"),
        (
            ".call",
            "is the call the generated wrapper passes to `.Call()`",
        ),
        (
            ".val",
            "is where the generated wrapper keeps the result of `.Call()`",
        ),
        (
            ".ptr",
            "is the pointer argument of a generated class constructor",
        ),
        (".Generic", "is bound by R's S3 dispatch"),
        (".GenericCallEnv", "is bound by R's S3 dispatch"),
        (".mx_self", "starts with `.mx_`"),
        (".miniextendr_arg_error", "starts with `.miniextendr_`"),
        (".rdata_get_Engine", "starts with `.rdata_`"),
        (".__MX_PLACEHOLDER", "starts with `.__MX_`"),
    ] {
        let lit = syn::LitStr::new(formal, proc_macro2::Span::call_site());
        let errors = parse_errors(quote::quote! {
            fn f(#[miniextendr(r_name = #lit)] fml_arg: i32) {}
        });
        assert_eq!(errors.len(), 1, "{formal:?}: {errors:?}");
        assert!(
            errors[0].starts_with(&format!(
                "parameter `fml_arg` is declared as the R argument `{formal}`, which {problem}"
            )),
            "{formal:?}: {errors:?}"
        );
    }
}

/// Collisions between formals, declared or not; all of a signature's
/// problems are reported together.
#[test]
fn parsed_fn_formal_collisions_are_batched() {
    let errors = parse_errors(quote::quote! {
        fn f(x: i32, #[miniextendr(r_name = "x")] fml_x: i32) {}
    });
    assert_eq!(
        errors,
        [
            "parameters `x` and `fml_x` both become the R argument `x` (a declared `r_name` \
          names the R argument), and R rejects a repeated argument name. Rename one of them."
        ]
    );
    let errors = parse_errors(quote::quote! {
        fn f(
            #[miniextendr(r_name = "a.b")] fml_a: i32,
            #[miniextendr(r_name = "a.b")] fml_b: i32,
        ) {}
    });
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].starts_with("parameters `fml_a` and `fml_b` both become the R argument `a.b`")
    );

    let errors = parse_errors(quote::quote! {
        fn f(
            #[miniextendr(r_name = "if")] fml_a: i32,
            #[miniextendr(r_name = ".val")] fml_b: i32,
            _if: i32,
        ) {}
    });
    assert_eq!(errors.len(), 3, "{errors:?}");
    assert!(errors[0].contains("`fml_a` is declared as the R argument `if`"));
    assert!(errors[1].contains("`fml_b` is declared as the R argument `.val`"));
    assert!(errors[2].contains("`_if` becomes the R argument `if`"));
}

/// `r_name` given twice, a value that is no string, a formal on the dots
/// (`&Dots` or `LazyDots`, always `...`) and on an `NArgs` parameter, which is
/// no formal (refused when the function expands), are refused.
#[test]
fn parsed_fn_formal_misuse() {
    for (tokens, message) in [
        (
            quote::quote!(
                fn f(#[miniextendr(r_name = "a.b", r_name = "c.d")] x: i32) {}
            ),
            "`r_name` is given twice on this parameter",
        ),
        (
            quote::quote!(
                fn f(
                    #[miniextendr(r_name = "a.b")]
                    #[miniextendr(r_name = "c.d")]
                    x: i32,
                ) {
                }
            ),
            "`r_name` is given twice on this parameter",
        ),
        (
            quote::quote!(
                fn f(#[miniextendr(r_name = 1)] x: i32) {}
            ),
            "`r_name` takes the R argument name as a string",
        ),
        (
            quote::quote!(
                fn f(#[miniextendr(r_name = conf.int)] x: i32) {}
            ),
            "`r_name` takes the R argument name as a string",
        ),
        (
            quote::quote!(
                fn f(x: i32, #[miniextendr(r_name = "rest")] rest: &Dots) {}
            ),
            "`r_name` on the variadic (...) parameter `rest`",
        ),
        (
            quote::quote!(
                fn f(#[miniextendr(r_name = "lazy.dots")] rest: LazyDots) {}
            ),
            "`r_name` on the variadic (...) parameter `rest`",
        ),
    ] {
        let errors = parse_errors(tokens);
        assert!(
            errors.iter().any(|e| e.contains(message)),
            "{message}: {errors:?}"
        );
    }

    // The expansion checks these two against every per-parameter option.
    let parsed = parsed_fn(quote::quote! {
        fn f(x: i32, #[miniextendr(r_name = "n.args")] n: NArgs) {}
    });
    let err = crate::miniextendr_fn::check_nargs_params(parsed.inputs(), |name| {
        parsed.has_param_attrs(name)
    })
    .expect_err("NArgs takes no formal");
    assert!(err.to_string().contains("`r_name`"), "{err}");
}

/// Every R-facing name of a standalone wrapper is the declared formal: the
/// formals and `.Call()` arguments (a `Missing<T>` forwarded by its formal),
/// the guards and their argument errors, the `match_arg` skip set, the
/// `@param` fillers (an author's `@param conf.level` documents the formal), and
/// `e$param` of a conversion error raised in Rust. Only the `match_arg`
/// placeholders, replaced before R reads the text, hold the Rust name.
#[test]
fn parsed_fn_formal_reaches_every_r_name() {
    let parsed = parsed_fn(quote::quote! {
        fn f(
            x: Vec<f64>,
            #[miniextendr(r_name = "na.rm", default = "FALSE")] fml_na_rm: bool,
            #[miniextendr(r_name = "conf.level", no_na)] fml_conf_level: f64,
            #[miniextendr(r_name = "trim.mode", match_arg)] fml_trim_mode: Mode,
            #[miniextendr(r_name = "row.names")] fml_row_names: Missing<SEXP>,
        ) {}
    });
    let formals = parsed.formals();
    let builder = crate::r_wrapper_builder::RArgumentBuilder::new(parsed.inputs())
        .with_formals(formals.clone())
        .with_defaults(formals.rekey(parsed.param_defaults()));
    let r_formals = builder.build_formals();
    assert_eq!(
        r_formals,
        "x, na.rm = FALSE, conf.level, trim.mode, row.names"
    );
    let call_args = builder.build_call_args();
    assert_eq!(
        call_args,
        "x, na.rm, conf.level, trim.mode, \
         if (missing(row.names)) quote(expr=) else row.names"
    );

    let skip = parsed.precondition_skip_params();
    assert_eq!(skip, ["trim.mode".to_string()].into());
    let guards = crate::r_preconditions::build_precondition_checks(
        parsed.inputs(),
        &skip,
        &crate::r_preconditions::PreconditionOptions {
            explicit: parsed.explicit_checks(),
            formals: formals.clone(),
            ..Default::default()
        },
    )
    .guards(None)
    .join("\n");
    assert!(
        guards.contains(
            "if (!is.logical(na.rm)) .miniextendr_arg_error(\"na.rm\", \"must be logical\")"
        ),
        "{guards}"
    );
    assert!(guards.contains("anyNA(conf.level)"), "{guards}");
    assert!(
        guards.contains(".miniextendr_arg_error(\"conf.level\""),
        "{guards}"
    );

    let mut tags = vec!["@param conf.level The confidence level.".to_string()];
    let documented =
        crate::roxygen::push_fn_param_tags(&mut tags, parsed.inputs(), &parsed, "C_f", None, None)
            .unwrap();
    let doc_placeholder = crate::match_arg_keys::param_doc_placeholder("C_f", "fml_trim_mode");
    assert_eq!(documented, ["fml_trim_mode"]);
    let marker = crate::roxygen::PARAM_FILLER_MARKER;
    assert_eq!(
        tags,
        [
            "@param conf.level The confidence level.".to_string(),
            format!("{marker}@param x (no documentation available)"),
            format!("{marker}@param na.rm (no documentation available)"),
            format!("{marker}@param trim.mode {doc_placeholder}"),
            format!("{marker}@param row.names (no documentation available)"),
        ]
    );

    let syn::FnArg::Typed(na_rm) = &parsed.inputs()[1] else {
        unreachable!()
    };
    let conversion = crate::rust_conversion_builder::RustConversionBuilder::new()
        .with_formals(formals)
        .build_conversion(
            na_rm,
            &syn::Ident::new("arg_1", proc_macro2::Span::call_site()),
        )
        .iter()
        .map(ToString::to_string)
        .collect::<String>();
    assert!(conversion.contains("\"na.rm\""), "{conversion}");

    let r_text = [r_formals, call_args, guards, tags.join("\n")]
        .join("\n")
        .replace(&doc_placeholder, "");
    assert!(!r_text.contains("fml_"), "{r_text}");
    assert!(!conversion.contains("\"fml_"), "{conversion}");
}

// endregion

#[test]
fn convert_params_are_consumed_and_validate_the_reference_shape() {
    let parsed: MiniextendrFunctionParsed = syn::parse2(quote::quote! {
        fn read(#[miniextendr(coerce)] text: &Name,
                #[miniextendr(coerce)] values: Option<&mut Values>) {}
    })
    .unwrap();
    assert!(parsed.param_attrs("text").unwrap().convert);
    assert!(parsed.param_attrs("values").unwrap().convert);
    for arg in &parsed.item().sig.inputs {
        let syn::FnArg::Typed(pt) = arg else { panic!() };
        assert!(pt.attrs.is_empty());
    }
    for (input, expected) in [
        (
            quote::quote! { fn f(#[miniextendr(coerce)] x: &'static Name) {} },
            "remove the `'static`",
        ),
        (
            quote::quote! { fn f(#[miniextendr(coerce)] x: &Self) {} },
            "`Self` argument",
        ),
        (
            quote::quote! { fn f(#[miniextendr(strict, coerce)] x: &Name) {} },
            "cannot combine `strict` and `coerce`",
        ),
        (
            quote::quote! { fn f(#[miniextendr(coerce, match_arg)] x: &Name) {} },
            "cannot combine coerce and match_arg",
        ),
        (
            quote::quote! { extern "C-unwind" fn f(#[miniextendr(coerce)] x: &Name) {} },
            "requires a generated wrapper",
        ),
    ] {
        let err = syn::parse2::<MiniextendrFunctionParsed>(input)
            .err()
            .expect("must reject");
        assert!(err.to_string().contains(expected), "{err}");
    }
}

/// The parameter's type decides what its own `coerce` does (#2832): a custom
/// reference reads through its converter, a scalar or vector widens, and no
/// type does both.
#[test]
fn parameter_coerce_follows_the_type() {
    use crate::externalptr_args::coerce_selects_converter;
    use crate::miniextendr_fn::CoercionMapping;
    for (ty, converter, widens) in [
        ("&Name", true, false),
        ("&mut Name", true, false),
        ("Option<&Name>", true, false),
        ("Nullable<&mut Name>", true, false),
        ("i32", false, true),
        ("Vec<Option<f64>>", false, true),
        ("Missing<Option<u16>>", false, true),
        ("Name", false, false),
        ("&[f64]", false, false),
        ("&str", false, false),
        ("&i32", false, false),
        ("&Dots", false, false),
        ("ExternalPtr<Name>", false, false),
        ("ExternalPtrRef<'_, Name>", false, false),
        ("Missing<&Name>", false, false),
    ] {
        let parsed: syn::Type = syn::parse_str(ty).unwrap();
        assert_eq!(coerce_selects_converter(&parsed), converter, "{ty}");
        assert_eq!(
            CoercionMapping::from_type(&parsed).is_some(),
            widens,
            "{ty}"
        );
    }
    let parsed: MiniextendrFunctionParsed = syn::parse_quote! {
        #[miniextendr(coerce)]
        fn f(#[miniextendr(coerce)] n: i32, #[miniextendr(no_na)] x: &Name) {}
    };
    assert!(!parsed.param_attrs("n").unwrap().convert);
    assert!(!parsed.param_attrs("x").unwrap().convert);
}

#[test]
fn literal_choice_labels_reject_nul() {
    let errors = fn_compile_errors(
        quote::quote!(),
        quote::quote! { pub fn pick(#[miniextendr(choices("a\0b"))] label: String) -> String { label } },
    );
    assert_eq!(errors, ["choices for parameter `label` cannot contain NUL"]);
}

/// `Lazy<T>` is the type form of `prefer = "lazy"`: the same conversion of the
/// same payload, for a plain return and inside `Option` and `Result`.
#[test]
fn lazy_marker_and_attribute_generate_the_same_conversion() {
    let expand = |attr: proc_macro2::TokenStream, output: &str| {
        let output: syn::Type = syn::parse_str(output).unwrap();
        let item = quote::quote!(pub fn rows(n: i32) -> #output { unimplemented!() });
        let expanded: proc_macro2::TokenStream = super::expand_fn(attr, item);
        normalize_tokens(expanded)
    };
    for shape in ["{}", "Option<{}>", "Result<{}, String>"] {
        let plain = shape.replace("{}", "Vec<Row>");
        let marked = shape.replace("{}", "Lazy<Vec<Row>>");
        let attribute = expand(quote::quote!(prefer = "lazy"), &plain);
        assert!(
            attribute.contains("IntoLazy::into_lazy_sexp("),
            "{attribute}"
        );
        for attr in [quote::quote!(), quote::quote!(prefer = "lazy")] {
            let marker = expand(attr, &marked);
            let unmarked = marker
                .replace("Lazy<Vec<Row>>", "Vec<Row>")
                .replace(".0)", ")");
            assert_eq!(unmarked, attribute.replace(".0)", ")"), "{shape}");
        }
    }
    let conflict = expand(quote::quote!(prefer = "list"), "Lazy<Vec<Row>>");
    assert!(conflict.contains("removeoneofthem"), "{conflict}");
}
