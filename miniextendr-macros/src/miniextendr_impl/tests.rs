use super::*;

// region: Helper function for parsing impl blocks

fn default_impl_attrs(class_system: ClassSystem) -> ImplAttrs {
    ImplAttrs {
        class_system,
        class_name: None,
        vctrs_attrs: VctrsAttrs::default(),
        vctrs_written: Default::default(),
        r6_inherit: None,
        r6_portable: None,
        r6_cloneable: None,
        r6_lock_objects: None,
        r6_lock_class: None,
        s7_parent: None,
        s7_parent_args: None,
        s7_abstract: false,
        s7_unqualified_class: false,
        s7_field_syntax: false,
        r_data_accessors: RDataAccessors::Off,
        field_lookup: FieldLookup::default(),
        list_methods: false,
        selective: false,
        field_fallback: None,
        strict: false,
        // Methods coerce only when they say so, whatever the `coerce-default`
        // feature of this build says, so the snapshots are the same under both.
        method_coerce_default: false,
        // The impl keeps the checks, whatever the `no-preconditions-default`
        // feature of this build says, so the snapshots are the same under both.
        preconditions: Some(true),
        no_call: false,
        internal: false,
        noexport: false,
        blanket: false,
    }
}

fn parse_impl(class_system: ClassSystem, code: syn::ItemImpl) -> ParsedImpl {
    let attrs = default_impl_attrs(class_system);
    ParsedImpl::parse(attrs, code).expect("failed to parse impl")
}

fn parse_impl_with_class_name(
    class_system: ClassSystem,
    class_name: &str,
    code: syn::ItemImpl,
) -> ParsedImpl {
    let mut attrs = default_impl_attrs(class_system);
    attrs.class_name = Some(class_name.to_string());
    ParsedImpl::parse(attrs, code).expect("failed to parse impl")
}
// endregion

#[test]
fn impl_params_are_kept_only_for_classes_with_shared_arguments() {
    for system in [
        ClassSystem::S3,
        ClassSystem::S7,
        ClassSystem::Vctrs,
        ClassSystem::R6,
        ClassSystem::Env,
        ClassSystem::S4,
    ] {
        let parsed = parse_impl(
            system,
            syn::parse_quote! {
                /// @param n Number of repetitions.
                impl Foo {
                    pub fn repeat_it(n: i32) {}
                }
            },
        );
        let shared = !matches!(system, ClassSystem::Env | ClassSystem::S4);
        assert_eq!(parsed.param_warnings.is_empty(), shared, "{system:?}");
        assert_eq!(
            crate::roxygen::param_documented(&parsed.doc_tags, "n"),
            shared,
            "{system:?}"
        );
    }
}

// region: Impl-method dots support

#[test]
fn impl_method_rewrites_raw_variadic_in_reemitted_impl() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl DotsThing {
            pub fn collect(&self, dots: ...) -> i32 {
                unimplemented!()
            }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let method = &parsed.methods[0];

    assert!(method.has_dots);
    assert!(method.sig.variadic.is_none());

    let syn::ImplItem::Fn(reemitted) = &parsed.original_impl.items[0] else {
        panic!("expected reemitted method");
    };
    assert!(reemitted.sig.variadic.is_none());

    let Some(syn::FnArg::Typed(last)) = reemitted.sig.inputs.last() else {
        panic!("expected trailing dots arg");
    };
    let syn::Pat::Ident(pat_ident) = last.pat.as_ref() else {
        panic!("expected dots ident");
    };
    assert_eq!(pat_ident.ident, "dots");
    assert!(crate::miniextendr_fn::is_dots_type(last.ty.as_ref()));
}

/// `_: ...` on a method binds `__miniextendr_dots`, as on a function, and the
/// R formal is plain `...` (#1743).
#[test]
fn impl_method_wild_dots_bind_the_synthetic_name() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl WildDotsThing {
            pub fn new(_: ...) -> Self {
                unimplemented!()
            }

            pub fn collect(&self, n: i32, _: ...) -> i32 {
                n
            }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);
    for method in &parsed.methods {
        assert!(method.has_dots);
        assert!(method.sig.variadic.is_none());
    }
    let syn::ImplItem::Fn(reemitted) = &parsed.original_impl.items[1] else {
        panic!("expected reemitted method");
    };
    let Some(syn::FnArg::Typed(last)) = reemitted.sig.inputs.last() else {
        panic!("expected trailing dots arg");
    };
    let syn::Pat::Ident(pat_ident) = last.pat.as_ref() else {
        panic!("expected dots ident");
    };
    assert_eq!(pat_ident.ident, "__miniextendr_dots");

    let wrapper = generate_r6_r_wrapper(&parsed);
    assert!(wrapper.contains("initialize = function(..., .ptr = NULL)"));
    assert!(wrapper.contains("WildDotsThing$set(\"public\", \"collect\", function(n, ...)"));
}

#[test]
fn r6_dots_constructor_and_method_emit_variadic_r_wrappers() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl R6DotsThing {
            pub fn new(dots: ...) -> Self {
                unimplemented!()
            }

            pub fn collect(&self, dots: ...) -> i32 {
                unimplemented!()
            }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let wrapper = generate_r6_r_wrapper(&parsed);

    assert!(wrapper.contains("initialize = function(..., .ptr = NULL)"));
    assert!(wrapper.contains("R6DotsThing$set(\"public\", \"collect\", function(...)"));
    assert!(
        wrapper.contains(
            ".Call(C_miniextendr_macros_R6DotsThing__new, .call = sys.call(), list(...))"
        )
    );
    assert!(
        wrapper.contains(
            ".Call(C_miniextendr_macros_R6DotsThing__collect, .call = sys.call(), private$.ptr, list(...))"
        )
    );
}

#[test]
fn s3_user_dots_suppress_duplicate_dispatch_dots() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl S3DotsThing {
            pub fn new(dots: ...) -> Self {
                unimplemented!()
            }

            pub fn collect(&self, dots: ...) -> i32 {
                unimplemented!()
            }
        }
    };

    let parsed = parse_impl(ClassSystem::S3, item_impl);
    let wrapper = generate_s3_r_wrapper(&parsed);

    assert!(wrapper.contains("new_s3dotsthing <- function(...)"));
    assert!(wrapper.contains("collect.S3DotsThing <- function(x, ...)"));
    assert!(
        wrapper.contains(
            ".Call(C_miniextendr_macros_S3DotsThing__new, .call = sys.call(), list(...))"
        )
    );
    assert!(wrapper.contains(
        ".Call(C_miniextendr_macros_S3DotsThing__collect, .call = environment(), x, list(...))"
    ));
    assert!(!wrapper.contains("function(x, ..., ...)"));
}

#[test]
fn s4_user_dots_emit_variadic_without_duplicate_dispatch_dots() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl S4DotsThing {
            pub fn new(dots: ...) -> Self {
                unimplemented!()
            }

            pub fn collect(&self, dots: ...) -> i32 {
                unimplemented!()
            }
        }
    };

    let parsed = parse_impl(ClassSystem::S4, item_impl);
    let wrapper = generate_s4_r_wrapper(&parsed);

    assert!(wrapper.contains("S4DotsThing <- function(...)"));
    assert!(
        wrapper.contains("methods::setMethod(\"s4_collect\", \"S4DotsThing\", function(x, ...)")
    );
    assert!(
        wrapper.contains(
            ".Call(C_miniextendr_macros_S4DotsThing__new, .call = sys.call(), list(...))"
        )
    );
    assert!(wrapper.contains(".Call(C_miniextendr_macros_S4DotsThing__collect"));
    assert!(wrapper.contains("list(...)"));
    assert!(!wrapper.contains("function(x, ..., ...)"));
}

#[test]
fn s7_user_dots_emit_variadic_without_duplicate_dispatch_dots() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl S7DotsThing {
            pub fn new(dots: ...) -> Self {
                unimplemented!()
            }

            pub fn collect(&self, dots: ...) -> i32 {
                unimplemented!()
            }
        }
    };

    let parsed = parse_impl(ClassSystem::S7, item_impl);
    let wrapper = generate_s7_r_wrapper(&parsed);

    assert!(wrapper.contains("constructor = function(..., .ptr = NULL)"));
    assert!(wrapper.contains("list(...)"));
    // The S7 generic and per-class fast-path shortcut both carry a single `...`.
    assert!(!wrapper.contains("function(x, ..., ...)"));
    assert!(!wrapper.contains("function(self, ..., ...)"));
}

#[test]
fn env_user_dots_emit_variadic_in_constructor_and_method() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl EnvDotsThing {
            pub fn new(dots: ...) -> Self {
                unimplemented!()
            }

            pub fn collect(&self, dots: ...) -> i32 {
                unimplemented!()
            }
        }
    };

    let parsed = parse_impl(ClassSystem::Env, item_impl);
    let wrapper = generate_env_r_wrapper(&parsed);

    assert!(wrapper.contains("EnvDotsThing$new <- function(...)"));
    assert!(wrapper.contains("EnvDotsThing$collect <- function(...)"));
    assert!(wrapper.contains(
        ".Call(C_miniextendr_macros_EnvDotsThing__collect, .call = sys.call(), .mx_self, list(...))"
    ));
    assert!(!wrapper.contains("function(..., ...)"));
}

#[test]
fn vctrs_user_dots_emit_variadic_in_constructor_and_static_helper() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl VctrsDotsThing {
            pub fn new(x: f64, dots: ...) -> Vec<f64> {
                unimplemented!()
            }

            pub fn combine(amounts: Vec<f64>, dots: ...) -> Vec<f64> {
                unimplemented!()
            }
        }
    };

    let vctrs_attrs = VctrsAttrs {
        kind: VctrsKind::Vctr,
        base: Some("double".to_string()),
        inherit_base_type: Some(false),
        ptype: None,
        abbr: Some("vdt".to_string()),
    };

    let parsed = parse_impl_vctrs(vctrs_attrs, item_impl);
    let wrapper = generate_vctrs_r_wrapper(&parsed);

    assert!(wrapper.contains("new_vctrsdotsthing <- function(x, ...)"));
    assert!(wrapper.contains("vctrsdotsthing_combine <- function(amounts, ...)"));
    assert!(wrapper.contains(
        ".Call(C_miniextendr_macros_VctrsDotsThing__new, .call = sys.call(), x, list(...))"
    ));
    assert!(wrapper.contains("list(...)"));
    assert!(!wrapper.contains("function(amounts, ..., ...)"));
}

#[test]
fn impl_method_dots_sugar_injects_dots_typed_binding() {
    // `#[miniextendr(dots = typed_list!(...))]` on an impl method should inject
    // the `dots_typed` binding at the top of the re-emitted Rust body, exactly
    // like the standalone-fn path. Because injection happens on the single
    // `original_impl` node, this holds for all six class systems by
    // construction, so one class system exercises the shared path.
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl SugarDotsThing {
            #[miniextendr(dots = typed_list!(scale => numeric()))]
            pub fn scaled(&self, dots: ...) -> f64 {
                unimplemented!()
            }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let syn::ImplItem::Fn(reemitted) = &parsed.original_impl.items[0] else {
        panic!("expected reemitted method");
    };
    let first = reemitted
        .block
        .stmts
        .first()
        .expect("injected dots_typed statement");
    let rendered = quote::quote!(#first).to_string();
    assert!(
        rendered.contains("dots_typed"),
        "expected injected dots_typed binding, got: {rendered}"
    );
    assert!(
        rendered.contains("typed_list"),
        "expected typed_list spec in binding, got: {rendered}"
    );
}

#[test]
fn impl_method_dots_sugar_injects_binding_for_explicit_dots_param() {
    // The sugar resolves its dots ident from `find_dots_param`, which covers
    // both the rewritten `...` path and an explicit `&Dots` parameter at any
    // position. Injection must land on the explicit-param method the same way.
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl ExplicitSugarDots {
            #[miniextendr(dots = typed_list!(scale => numeric()))]
            pub fn scaled(&self, my_dots: &Dots) -> f64 {
                unimplemented!()
            }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let syn::ImplItem::Fn(reemitted) = &parsed.original_impl.items[0] else {
        panic!("expected reemitted method");
    };
    let first = reemitted
        .block
        .stmts
        .first()
        .expect("injected dots_typed statement");
    let rendered = quote::quote!(#first).to_string();
    assert!(
        rendered.contains("dots_typed") && rendered.contains("my_dots"),
        "expected dots_typed binding over `my_dots`, got: {rendered}"
    );
}

#[test]
fn impl_method_dots_sugar_without_dots_param_errors() {
    // The sugar requires the method to actually take a dots parameter (`...`
    // or a `&Dots` parameter); using it on a method with no dots parameter
    // is a clear compile error rather than a silently-dropped attribute.
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl NoDotsSugar {
            #[miniextendr(dots = typed_list!(scale => numeric()))]
            pub fn oops(&self, x: i32) -> i32 {
                x
            }
        }
    };

    let attrs = default_impl_attrs(ClassSystem::R6);
    let err = ParsedImpl::parse(attrs, item_impl)
        .expect_err("dots sugar without a dots parameter must error");
    assert!(
        err.to_string()
            .contains("requires the method to take a dots parameter"),
        "unexpected error: {err}"
    );
}

/// A middle `&Dots` method parameter is the method's one `...`, at its own
/// position, in every class system: no second dispatch `...`, and `flag`
/// after it (matched by name only in R).
#[test]
fn mid_dots_method_param_is_the_one_dots_in_every_class_system() {
    let instance: syn::ItemImpl = syn::parse_quote! {
        impl MidDots {
            pub fn new() -> Self {
                unimplemented!()
            }

            #[miniextendr(defaults(flag = "FALSE"))]
            pub fn collect(&self, n: i32, rest: &Dots, flag: bool) -> i32 {
                unimplemented!()
            }
        }
    };
    for (system, generate) in [
        (
            ClassSystem::Env,
            generate_env_r_wrapper as fn(&ParsedImpl) -> String,
        ),
        (ClassSystem::R6, generate_r6_r_wrapper),
        (ClassSystem::S3, generate_s3_r_wrapper),
        (ClassSystem::S4, generate_s4_r_wrapper),
        (ClassSystem::S7, generate_s7_r_wrapper),
    ] {
        let parsed = parse_impl(system, instance.clone());
        let wrapper = generate(&parsed);
        assert!(
            wrapper.contains("n, ..., flag = FALSE)"),
            "{system:?}: formals\n{wrapper}"
        );
        assert!(
            wrapper.contains("n, list(...), flag)"),
            "{system:?}: .Call args\n{wrapper}"
        );
        assert!(
            !wrapper.contains("..., ...") && !wrapper.contains("flag = FALSE, ..."),
            "{system:?}: a second `...`\n{wrapper}"
        );
    }

    // vctrs impls take no instance methods: a static helper.
    let vctrs: syn::ItemImpl = syn::parse_quote! {
        impl VctrsMidDots {
            pub fn new(x: f64) -> Vec<f64> {
                unimplemented!()
            }

            #[miniextendr(defaults(flag = "FALSE"))]
            pub fn combine(amounts: Vec<f64>, rest: &Dots, flag: bool) -> Vec<f64> {
                unimplemented!()
            }
        }
    };
    let vctrs_attrs = VctrsAttrs {
        kind: VctrsKind::Vctr,
        base: Some("double".to_string()),
        inherit_base_type: Some(false),
        ptype: None,
        abbr: None,
    };
    let wrapper = generate_vctrs_r_wrapper(&parse_impl_vctrs(vctrs_attrs, vctrs));
    assert!(
        wrapper.contains("vctrsmiddots_combine <- function(amounts, ..., flag = FALSE)"),
        "{wrapper}"
    );
    assert!(wrapper.contains("amounts, list(...), flag)"), "{wrapper}");
}

/// A method takes at most one `...` too.
#[test]
fn impl_method_refuses_a_second_dots_parameter() {
    for (item_impl, expected) in [
        (
            syn::parse_quote! {
                impl TwoDots {
                    pub fn collect(&self, a: &Dots, b: &Dots) -> i32 {
                        unimplemented!()
                    }
                }
            },
            "a function takes at most one `...`: `a` and `b` both have type `&Dots`",
        ),
        (
            syn::parse_quote! {
                impl TwoDots {
                    pub fn collect(&self, a: &Dots, ...) -> i32 {
                        unimplemented!()
                    }
                }
            },
            "this function already takes `...` as `a: &Dots`",
        ),
    ] {
        let err = ParsedImpl::parse(default_impl_attrs(ClassSystem::R6), item_impl)
            .expect_err("a second dots parameter must error");
        assert!(
            err.to_string().contains(expected),
            "unexpected error: {err}"
        );
    }
}

// endregion

// region: The RNG guard parameter (#2002)

/// Under `rng`, a `&RngGuard` parameter is no R formal in any class system,
/// and the C wrapper passes a guard made at the call in its position, after
/// the wrapper loaded the state.
#[test]
fn rng_guard_method_param_is_no_formal_in_every_class_system() {
    let instance: syn::ItemImpl = syn::parse_quote! {
        impl Sampler {
            pub fn new() -> Self {
                unimplemented!()
            }

            #[miniextendr(rng)]
            pub fn draw(&self, n: i32, rng: &RngGuard, scale: f64) -> Vec<f64> {
                unimplemented!()
            }
        }
    };
    for (system, generate) in [
        (
            ClassSystem::Env,
            generate_env_r_wrapper as fn(&ParsedImpl) -> String,
        ),
        (ClassSystem::R6, generate_r6_r_wrapper),
        (ClassSystem::S3, generate_s3_r_wrapper),
        (ClassSystem::S4, generate_s4_r_wrapper),
        (ClassSystem::S7, generate_s7_r_wrapper),
    ] {
        let parsed = parse_impl(system, instance.clone());
        let method = parsed.methods.iter().find(|m| m.ident == "draw").unwrap();
        assert_eq!(method.rng_guard, Some(1), "{system:?}");
        let wrapper = generate(&parsed);
        assert!(
            wrapper.contains("n, scale)"),
            "{system:?}: formals\n{wrapper}"
        );
        assert!(
            !wrapper.contains("rng"),
            "{system:?}: a guard formal\n{wrapper}"
        );

        let c_wrapper = c_wrapper_tokens(&parsed, "draw");
        assert!(
            c_wrapper.contains(
                "__mx_self_ref . draw (n , & unsafe { :: miniextendr_api :: rng :: RngGuard :: \
                 __mx_loaded_by_wrapper () } , scale)"
            ),
            "{system:?}: the call\n{c_wrapper}"
        );
        assert!(
            !c_wrapper.contains("let rng"),
            "{system:?}: no conversion for the guard\n{c_wrapper}"
        );
        let loaded = c_wrapper.find("GetRNGstate_unchecked").expect("loads");
        let made = c_wrapper.find("__mx_loaded_by_wrapper").expect("made");
        let saved = c_wrapper.find("PutRNGstate_unchecked").expect("saves");
        assert!(loaded < made && made < saved, "{system:?}\n{c_wrapper}");
    }

    // vctrs impls take no instance methods: the constructor.
    let vctrs: syn::ItemImpl = syn::parse_quote! {
        impl Noise {
            #[miniextendr(rng)]
            pub fn new(rng: &RngGuard, n: i32) -> Vec<f64> {
                unimplemented!()
            }
        }
    };
    let vctrs_attrs = VctrsAttrs {
        kind: VctrsKind::Vctr,
        base: Some("double".to_string()),
        inherit_base_type: Some(false),
        ptype: None,
        abbr: None,
    };
    let parsed = parse_impl_vctrs(vctrs_attrs, vctrs);
    let wrapper = generate_vctrs_r_wrapper(&parsed);
    assert!(wrapper.contains("new_noise <- function(n"), "{wrapper}");
    assert!(!wrapper.contains("rng"), "{wrapper}");
    let c_wrapper = c_wrapper_tokens(&parsed, "new");
    assert!(
        c_wrapper.contains(
            "Noise :: new (& unsafe { :: miniextendr_api :: rng :: RngGuard :: \
             __mx_loaded_by_wrapper () } , n)"
        ),
        "{c_wrapper}"
    );
}

/// A method's guard is the `rng` option: the C wrapper is the same with and
/// without it.
#[test]
fn rng_guard_method_param_is_the_rng_option() {
    let bare = parse_impl(
        ClassSystem::Env,
        syn::parse_quote! {
            impl Sampler {
                pub fn draw(&self, rng: &RngGuard) -> f64 { unimplemented!() }
            }
        },
    );
    let option = parse_impl(
        ClassSystem::Env,
        syn::parse_quote! {
            impl Sampler {
                #[miniextendr(rng)]
                pub fn draw(&self, rng: &RngGuard) -> f64 { unimplemented!() }
            }
        },
    );
    let tokens = c_wrapper_tokens(&bare, "draw");
    assert!(tokens.contains("PutRNGstate"), "{tokens}");
    assert_eq!(tokens, c_wrapper_tokens(&option, "draw"));
}

/// A method's guard takes none of the method-level parameter options.
#[test]
fn rng_guard_method_param_errors() {
    for (item_impl, expected) in [
        (
            syn::parse_quote! {
                impl Sampler {
                    #[miniextendr(rng, defaults(rng = "1"))]
                    pub fn draw(&self, rng: &RngGuard) -> f64 {
                        unimplemented!()
                    }
                }
            },
            "do not apply to the `&RngGuard` parameter `rng`",
        ),
        (
            syn::parse_quote! {
                impl Sampler {
                    #[miniextendr(rng, no_na(rng))]
                    pub fn draw(&self, rng: &RngGuard) -> f64 {
                        unimplemented!()
                    }
                }
            },
            "do not apply to the `&RngGuard` parameter `rng`",
        ),
        (
            syn::parse_quote! {
                impl Sampler {
                    #[miniextendr(rng)]
                    pub fn draw(&self, rng: &mut RngGuard) -> f64 {
                        unimplemented!()
                    }
                }
            },
            "take the RNG guard as `&RngGuard`",
        ),
    ] {
        let err = ParsedImpl::parse(default_impl_attrs(ClassSystem::Env), item_impl)
            .expect_err("a misused guard must error");
        assert!(
            err.to_string().contains(expected),
            "unexpected error: {err}"
        );
    }
}

/// A method-level default on a parameter with leading underscores is its
/// formal's: the method's defaults are keyed by formal for the wrapper
/// (`Formals::rekey`).
#[test]
fn method_default_on_an_underscored_param() {
    let parsed = parse_impl(
        ClassSystem::Env,
        syn::parse_quote! {
            impl Sampler {
                pub fn new() -> Self {
                    unimplemented!()
                }

                #[miniextendr(defaults(_n = "1L"))]
                pub fn draw(&self, _n: i32) -> i32 {
                    unimplemented!()
                }
            }
        },
    );
    let wrapper = generate_env_r_wrapper(&parsed);
    assert!(wrapper.contains("function(n = 1L)"), "{wrapper}");
}

/// `rng(seed = ..)` is for standalone functions and their `s3(...)` methods
/// (#2198): an impl method refuses it in both option forms, spanned on the
/// option.
#[test]
fn rng_seed_refused_on_impl_methods() {
    for (system, item_impl) in [
        (
            ClassSystem::Env,
            syn::parse_quote! {
                impl Sampler {
                    #[miniextendr(rng(seed = seed))]
                    pub fn draw(&self, seed: Option<i64>, rng: &RngGuard) -> f64 {
                        unimplemented!()
                    }
                }
            },
        ),
        (
            ClassSystem::R6,
            syn::parse_quote! {
                impl Sampler {
                    #[miniextendr(r6(rng(seed = seed)))]
                    pub fn draw(&self, seed: Option<i64>) -> f64 {
                        unimplemented!()
                    }
                }
            },
        ),
    ] {
        let err = ParsedImpl::parse(default_impl_attrs(system), item_impl)
            .expect_err("`rng(seed = ..)` on a method must error");
        assert!(
            err.to_string().starts_with(
                "`rng(seed = ..)` is for standalone functions and their `s3(...)` methods, \
                 not an impl method"
            ),
            "{system:?}: {err}"
        );
    }
}

// endregion

// region: Env class system tests

#[test]
fn env_wrappers_preserve_static_params() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl ReceiverCounter {
            pub fn new(initial: i32) -> Self {
                unimplemented!()
            }

            pub fn add(&self, amount: i32) -> i32 {
                amount
            }

            pub fn default_counter(step: i32) -> Self {
                unimplemented!()
            }
        }
    };

    let parsed = parse_impl(ClassSystem::Env, item_impl);
    let wrapper = generate_env_r_wrapper(&parsed);

    assert!(wrapper.contains("ReceiverCounter$new <- function(initial)"));
    assert!(wrapper.contains("ReceiverCounter$add <- function(amount)"));
    assert!(wrapper.contains("ReceiverCounter$default_counter <- function(step)"));
}

#[test]
fn env_wrapper_full_snapshot() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new(value: i32) -> Self { unimplemented!() }
            pub fn get(&self) -> i32 { unimplemented!() }
            pub fn increment(&mut self) { unimplemented!() }
            pub fn add(&mut self, n: i32) -> i32 { unimplemented!() }
            pub fn from_string(s: String) -> Self { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::Env, item_impl);
    let wrapper = generate_env_r_wrapper(&parsed);

    // Verify class environment creation
    assert!(wrapper.contains("Counter <- new.env(parent = emptyenv())"));

    // Verify constructor
    assert!(wrapper.contains("Counter$new <- function(value)"));
    assert!(wrapper.contains(".Call(C_miniextendr_macros_Counter__new"));
    assert!(wrapper.contains("class(.val) <- \"Counter\""));

    // Verify instance methods
    assert!(wrapper.contains("Counter$get <- function()"));
    assert!(wrapper.contains("Counter$increment <- function()"));
    assert!(wrapper.contains("Counter$add <- function(n)"));
    assert!(
        wrapper.contains(".Call(C_miniextendr_macros_Counter__get, .call = sys.call(), .mx_self)")
    );
    assert!(
        wrapper.contains(
            ".Call(C_miniextendr_macros_Counter__increment, .call = sys.call(), .mx_self)"
        )
    );
    assert!(
        wrapper
            .contains(".Call(C_miniextendr_macros_Counter__add, .call = sys.call(), .mx_self, n)")
    );

    // Verify static methods
    assert!(wrapper.contains("Counter$from_string <- function(s)"));
    assert!(
        wrapper.contains(".Call(C_miniextendr_macros_Counter__from_string, .call = sys.call(), s)")
    );

    // Verify $ dispatch
    assert!(wrapper.contains("`$.Counter` <- function(self, name)"));
    // `[[` is the same lookup with `exact` (ignored), refusing every other
    // argument (#2174).
    assert!(
        wrapper.contains(
            "`[[.Counter` <- function(self, name, ..., exact = TRUE) {\n  if (...length()) .miniextendr_check_dots(...names(), ...length(), c(\"self\", \"name\", \"exact\"), call = environment())\n  .miniextendr_env_method(self, name, Counter)\n}"
        ),
        "{wrapper}"
    );
}

#[test]
fn env_wrapper_with_custom_class_name() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl MyRustType {
            pub fn new() -> Self { unimplemented!() }
        }
    };

    let parsed = parse_impl_with_class_name(ClassSystem::Env, "RCounter", item_impl);
    let wrapper = generate_env_r_wrapper(&parsed);

    assert!(wrapper.contains("RCounter <- new.env(parent = emptyenv())"));
    assert!(wrapper.contains("RCounter$new <- function()"));
    assert!(wrapper.contains("class(.val) <- \"RCounter\""));
}

/// Method-level `inherits(p(class = ..., message = ...))` /
/// `no_na(p(message = ...))`: the author's message reaches the guard
/// verbatim, next to the generated wording of a check without one.
#[test]
fn env_method_checks_take_custom_messages() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Holder {
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(
                inherits(x(class = "mx_a, mx_b", message = "`x` must be an mx object; see mx()."), z = "mx_z"),
                no_na(y(message = "`y` must not be NA"), z)
            )]
            pub fn add(&mut self, x: List, y: f64, z: Vec<f64>) -> f64 { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::Env, item_impl);
    let wrapper = generate_env_r_wrapper(&parsed);
    for guard in [
        "if (!isTRUE(inherits(x, c(\"mx_a\", \"mx_b\")))) .miniextendr_arg_error(\"x\", message = \"`x` must be an mx object; see mx().\")",
        "if (!isTRUE(!anyNA(y))) .miniextendr_arg_error(\"y\", message = \"`y` must not be NA\")",
        "if (!isTRUE(!anyNA(z))) .miniextendr_arg_error(\"z\", \"must not contain NA\")",
        "if (!isTRUE(inherits(z, \"mx_z\"))) .miniextendr_arg_error(\"z\", \"must inherit from 'mx_z'\")",
    ] {
        assert!(wrapper.contains(guard), "missing `{guard}` in:\n{wrapper}");
    }

    // A typo in the parameter name is still caught.
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Holder {
            #[miniextendr(no_na(yy(message = "m")))]
            pub fn add(&mut self, y: f64) -> f64 { unimplemented!() }
        }
    };
    let Err(err) = ParsedImpl::parse(default_impl_attrs(ClassSystem::Env), item_impl) else {
        panic!("an unknown parameter name must be rejected");
    };
    assert!(
        err.to_string().contains("non-existent parameter `yy`"),
        "{err}"
    );
}

/// Method-level `not_inherits(p = "...")` / `not_inherits(p(class = ...,
/// message = ...))` (#1815): the refusal precedes the parameter's type
/// checks, which keep their wording, and composes with `inherits` and
/// `no_na`. A parameter-name typo and a class in both lists are rejected.
#[test]
fn env_method_not_inherits() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Holder {
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(
                not_inherits(
                    tau(class = "difftime, Date, POSIXt", message = "`tau` must be a plain number"),
                    x = "mx_old"
                ),
                inherits(x = "mx_obj"),
                no_na(tau)
            )]
            pub fn set(&mut self, tau: Option<AsNumeric>, x: List) -> f64 { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::Env, item_impl);
    let wrapper = generate_env_r_wrapper(&parsed);
    let guards = [
        "if (!is.null(tau)) {",
        "if (!isTRUE(!anyNA(tau))) .miniextendr_arg_error(\"tau\", \"must not be NA\")",
        "if (!isTRUE(!inherits(tau, c(\"difftime\", \"Date\", \"POSIXt\")))) .miniextendr_arg_error(\"tau\", message = \"`tau` must be a plain number\")",
        "if (!isTRUE((is.logical(tau) && length(tau) == 1L && is.na(tau)) || is.numeric(tau) || is.logical(tau) || is.character(tau) || is.factor(tau))) .miniextendr_arg_error(\"tau\", \"must be NULL or numeric, logical, character, or factor\")",
        "if (!isTRUE(inherits(x, \"mx_obj\"))) .miniextendr_arg_error(\"x\", \"must inherit from 'mx_obj'\")",
        "if (!isTRUE(!inherits(x, \"mx_old\"))) .miniextendr_arg_error(\"x\", \"must not inherit from 'mx_old'\")",
        "if (!is.list(x)) .miniextendr_arg_error(\"x\", \"must be a list\")",
    ];
    let positions: Vec<usize> = guards
        .iter()
        .map(|guard| {
            wrapper
                .find(guard)
                .unwrap_or_else(|| panic!("missing `{guard}` in:\n{wrapper}"))
        })
        .collect();
    assert!(
        positions.windows(2).all(|w| w[0] < w[1]),
        "guards out of order in:\n{wrapper}"
    );

    for (item_impl, expected) in [
        (
            syn::parse_quote! {
                impl Holder {
                    #[miniextendr(not_inherits(taux = "Date"))]
                    pub fn set(&mut self, tau: f64) -> f64 { unimplemented!() }
                }
            },
            "non-existent parameter `taux`",
        ),
        (
            syn::parse_quote! {
                impl Holder {
                    #[miniextendr(inherits(x = "mx_a, mx_b"), not_inherits(x = "mx_b"))]
                    pub fn set(&mut self, x: List) -> f64 { unimplemented!() }
                }
            },
            "class `mx_b` is in both `inherits` and `not_inherits` on parameter `x`",
        ),
    ] {
        let item_impl: syn::ItemImpl = item_impl;
        let Err(err) = ParsedImpl::parse(default_impl_attrs(ClassSystem::Env), item_impl) else {
            panic!("`{expected}` must be rejected");
        };
        assert!(err.to_string().contains(expected), "{err}");
    }
}
// endregion

// region: R6 class system tests

#[test]
fn r6_wrapper_full_snapshot() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new(value: i32) -> Self { unimplemented!() }
            pub fn get(&self) -> i32 { unimplemented!() }
            pub fn increment(&mut self) { unimplemented!() }
            pub fn from_value(v: i32) -> Self { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let wrapper = generate_r6_r_wrapper(&parsed);

    // Verify R6Class definition
    assert!(wrapper.contains("Counter <- R6::R6Class(\"Counter\","));

    // Verify public list
    assert!(wrapper.contains("public = list("));

    // Verify initialize with .ptr parameter (because from_value returns Self)
    assert!(wrapper.contains("initialize = function(value, .ptr = NULL)"));
    assert!(wrapper.contains("if (!is.null(.ptr))"));
    assert!(wrapper.contains("private$.ptr <- .ptr"));
    assert!(wrapper.contains(".val <- .Call(C_miniextendr_macros_Counter__new"));
    assert!(wrapper.contains("private$.ptr <- .val"));

    // Verify public instance methods migrate to top-level `$set("public", ...)` blocks (#369)
    assert!(wrapper.contains("Counter$set(\"public\", \"get\", function()"));
    assert!(wrapper.contains("Counter$set(\"public\", \"increment\", function()"));
    assert!(
        wrapper
            .contains(".Call(C_miniextendr_macros_Counter__get, .call = sys.call(), private$.ptr)")
    );
    assert!(wrapper.contains(
        ".Call(C_miniextendr_macros_Counter__increment, .call = sys.call(), private$.ptr)"
    ));

    // Verify private list
    assert!(wrapper.contains("private = list("));
    assert!(wrapper.contains(".ptr = NULL"));

    // Verify class options
    assert!(wrapper.contains("lock_objects = TRUE"));
    assert!(wrapper.contains("lock_class = FALSE"));
    assert!(wrapper.contains("cloneable = FALSE"));

    // Verify static methods as separate functions
    assert!(wrapper.contains("Counter$from_value <- function(v)"));
    assert!(
        wrapper.contains(".Call(C_miniextendr_macros_Counter__from_value, .call = sys.call(), v)")
    );
}

#[test]
fn r6_wrapper_private_methods() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new() -> Self { unimplemented!() }
            pub fn get(&self) -> i32 { unimplemented!() }
            fn internal_compute(&self) -> i32 { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let wrapper = generate_r6_r_wrapper(&parsed);

    // Public method migrates to a top-level `$set("public", ...)` block (#369)
    assert!(wrapper.contains("Counter$set(\"public\", \"get\", function()"));

    // So does the private method, to a `$set("private", ...)` block (#1776)
    assert!(wrapper.contains("Counter$set(\"private\", \"internal_compute\", function()"));
    assert!(!wrapper.contains("internal_compute = function()"));
}

#[test]
fn r6_private_method_keeps_argument_checks() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Scaler {
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(not_inherits(factor = "difftime"))]
            fn scale(&self, factor: f64) -> f64 { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let wrapper = generate_r6_r_wrapper(&parsed);

    // A private method gets the same prelude as a public one: the explicit
    // class check, then the type-derived checks.
    let body = wrapper
        .split("Scaler$set(\"private\", \"scale\", function(factor) {")
        .nth(1)
        .expect("private method's `$set` block")
        .split("\n})")
        .next()
        .unwrap();
    assert!(body.contains("!inherits(factor, \"difftime\")"), "{body}");
    assert!(body.contains("length(factor) == 1L"), "{body}");
    assert!(
        body.find("!inherits(factor").unwrap() < body.find(".Call(").unwrap(),
        "{body}"
    );
}

#[test]
fn r6_wrapper_roxygen_imports() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new() -> Self { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let wrapper = generate_r6_r_wrapper(&parsed);

    assert!(wrapper.contains("@importFrom R6 R6Class"));
}

#[test]
fn r6_wrapper_inherit() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Child {
            pub fn new() -> Self { unimplemented!() }
            pub fn child_method(&self) -> i32 { unimplemented!() }
        }
    };

    let mut attrs = default_impl_attrs(ClassSystem::R6);
    attrs.r6_inherit = Some("ParentClass".to_string());
    let parsed = ParsedImpl::parse(attrs, item_impl).unwrap();
    let wrapper = generate_r6_r_wrapper(&parsed);

    // inherit = uses a placeholder; resolver replaces at wrapper write time
    assert!(
        wrapper
            .contains("Child <- R6::R6Class(\"Child\", inherit = .__MX_CLASS_REF_ParentClass__,")
    );
}

#[test]
fn r6_wrapper_cloneable_and_locks() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl MyClass {
            pub fn new() -> Self { unimplemented!() }
        }
    };

    let mut attrs = default_impl_attrs(ClassSystem::R6);
    attrs.r6_cloneable = Some(true);
    attrs.r6_lock_objects = Some(false);
    attrs.r6_lock_class = Some(true);
    let parsed = ParsedImpl::parse(attrs, item_impl).unwrap();
    let wrapper = generate_r6_r_wrapper(&parsed);

    assert!(wrapper.contains("cloneable = TRUE"));
    assert!(wrapper.contains("lock_objects = FALSE,"));
    // The class is created unlocked so `$set()` can add methods; `lock_class = TRUE`
    // is re-applied via a trailing `MyClass$lock()` (#369).
    assert!(wrapper.contains("lock_class = FALSE,"));
    assert!(wrapper.contains("MyClass$lock()"));
}

#[test]
fn r6_wrapper_non_portable() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl MyClass {
            pub fn new() -> Self { unimplemented!() }
        }
    };

    let mut attrs = default_impl_attrs(ClassSystem::R6);
    attrs.r6_portable = Some(false);
    let parsed = ParsedImpl::parse(attrs, item_impl).unwrap();
    let wrapper = generate_r6_r_wrapper(&parsed);

    assert!(wrapper.contains("portable = FALSE,"));
}

#[test]
fn r6_wrapper_defaults_unchanged() {
    // Verify that default R6 options match the old hardcoded values
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl MyClass {
            pub fn new() -> Self { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let wrapper = generate_r6_r_wrapper(&parsed);

    // Defaults: lock_objects=TRUE, lock_class=FALSE, cloneable=FALSE
    assert!(wrapper.contains("lock_objects = TRUE,"));
    assert!(wrapper.contains("lock_class = FALSE,"));
    assert!(wrapper.contains("cloneable = FALSE"));
    // No inherit or portable=FALSE by default
    assert!(!wrapper.contains("inherit ="));
    assert!(!wrapper.contains("portable = FALSE"));
}

#[test]
fn r6_active_binding_noexport_emits_field_internal() {
    // `#[miniextendr(noexport)]` on an R6 active binding emits a minimal
    // `#' @field name (internal)` description. The roxygen2 8.0.0 NEWS claims
    // `@field name NULL` is the opt-out, but in practice `r6_resolve_fields`
    // still warns "Undocumented R6 active binding" for that form because
    // `expected` is introspected from the class definition and is not pruned
    // in sync with the NULL-description discard. A minimal real description
    // satisfies the warning and keeps the binding clearly marked as internal.
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Sensor {
            pub fn new(v: f64, r: i32) -> Self { unimplemented!() }
            #[miniextendr(r6(active))]
            pub fn value(&self) -> f64 { unimplemented!() }
            #[miniextendr(r6(active), noexport)]
            pub fn raw_bytes(&self) -> i32 { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let wrapper = generate_r6_r_wrapper(&parsed);

    // Exported active binding: normal `@field name <description>` form.
    // (Default text when no doc comment provided is "Active binding.")
    assert!(
        wrapper.contains("#' @field value Active binding."),
        "exported active binding must have '@field value Active binding.'\n{}",
        wrapper
    );

    // Noexported active binding: minimal `(internal)` description.
    assert!(
        wrapper.contains("#' @field raw_bytes (internal)"),
        "noexported active binding must emit '@field raw_bytes (internal)'\n{}",
        wrapper
    );

    assert!(
        wrapper.contains(
            "#' @field value Active binding.\n\
             #' @field raw_bytes (internal)\n\
             #' @export\n\
             Sensor <- R6::R6Class"
        ),
        "active-binding fields must live on the class documentation block\n{}",
        wrapper
    );
    assert!(
        ["value", "raw_bytes"].iter().all(|binding| {
            let marker = format!("Sensor$set(\"active\", \"{binding}\"");
            let before_call = wrapper
                .split(&marker)
                .next()
                .expect("active binding call must exist");
            before_call
                .lines()
                .rev()
                .find(|line| !line.is_empty())
                .is_some_and(|line| !line.starts_with("#'"))
        }),
        "dynamic active-binding calls must not have adjacent roxygen blocks\n{}",
        wrapper
    );

    // Must NOT emit "Active binding." for the noexported binding, and must NOT
    // emit the old `NULL`-opt-out form.
    assert!(
        !wrapper.contains("#' @field raw_bytes Active binding."),
        "noexported active binding must not have regular description\n{}",
        wrapper
    );
    assert!(
        !wrapper.contains("#' @field raw_bytes NULL"),
        "noexported active binding must not use the (broken) NULL opt-out\n{}",
        wrapper
    );
}

#[test]
fn r6_active_binding_reuses_explicit_class_field_doc() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        /// @field reading User-authored class-level documentation.
        impl Sensor {
            pub fn new() -> Self { unimplemented!() }
            /// Getter prose must not create a duplicate field tag.
            #[miniextendr(r6(active, prop = "reading"))]
            pub fn value(&self) -> f64 { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let wrapper = generate_r6_r_wrapper(&parsed);

    assert_eq!(
        wrapper
            .matches("#' @field reading User-authored class-level documentation.")
            .count(),
        1,
        "an explicit class-level field must not be duplicated\n{}",
        wrapper
    );
    assert!(
        !wrapper.contains("#' @field value"),
        "the Rust getter name must not leak when prop renames the binding\n{}",
        wrapper
    );
}

#[test]
fn r6_active_binding_uses_renamed_property_in_generated_field_doc() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Sensor {
            pub fn new() -> Self { unimplemented!() }
            /// Current sensor reading.
            #[miniextendr(r6(active, prop = "reading"))]
            pub fn value(&self) -> f64 { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let wrapper = generate_r6_r_wrapper(&parsed);

    assert!(
        wrapper.contains("#' @field reading Current sensor reading."),
        "generated field documentation must use the R-visible property name\n{}",
        wrapper
    );
    assert!(
        !wrapper.contains("#' @field value"),
        "the Rust getter name must not leak into generated field documentation\n{}",
        wrapper
    );
}

#[test]
fn r6_active_binding_internal_emits_field_internal() {
    // `#[miniextendr(internal)]` on an R6 active binding emits the same
    // `#' @field name (internal)` form as `noexport`.
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Device {
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(r6(active))]
            pub fn status(&self) -> i32 { unimplemented!() }
            #[miniextendr(r6(active), internal)]
            pub fn debug_ptr(&self) -> i32 { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let wrapper = generate_r6_r_wrapper(&parsed);

    assert!(
        wrapper.contains("#' @field debug_ptr (internal)"),
        "internal active binding must emit '@field debug_ptr (internal)'\n{}",
        wrapper
    );
    assert!(
        !wrapper.contains("#' @field debug_ptr Active binding."),
        "internal active binding must not have regular description\n{}",
        wrapper
    );
    assert!(
        !wrapper.contains("#' @field debug_ptr NULL"),
        "internal active binding must not use the (broken) NULL opt-out\n{}",
        wrapper
    );
}

#[test]
fn r6_active_binding_setter_emits_preconditions_and_condition_guard() {
    // Audit 2026-07-06 finding 4: the setter branch of a combined
    // getter/setter active binding used to be a bare `.Call()` — no
    // precondition (unlike the standalone `set_*` method) and no
    // `rust_condition_value` re-raise guard, so `obj$prop <- <bad value>`
    // silently discarded the transported conversion error.
    //
    // The setter's Rust parameter is deliberately NOT named `value` here: the
    // active binding's formal is always `value`, so the emitted checks must be
    // renamed to match (a check referencing `temp` would error at runtime).
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Temperature {
            pub fn new(celsius: f64) -> Self { unimplemented!() }
            #[miniextendr(r6(active))]
            pub fn celsius(&self) -> f64 { unimplemented!() }
            #[miniextendr(r6(setter, prop = "celsius"))]
            pub fn set_celsius(&mut self, temp: f64) { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let wrapper = generate_r6_r_wrapper(&parsed);

    // Setter branch: precondition guards referencing the binding's `value`
    // formal (not the Rust parameter name `temp`).
    assert!(
        wrapper.contains(
            "  } else {\n\
             \x20   if (!is.double(value)) .miniextendr_arg_error(\"value\", \"must be double\")\n\
             \x20   if (!isTRUE(length(value) == 1L)) .miniextendr_arg_error(\"value\", \"must have length 1\")\n"
        ),
        "active-binding setter branch must emit the standalone setter's precondition guards, renamed to 'value'\n{}",
        wrapper
    );
    // The standalone `set_celsius` method keeps its own `temp` formal; only
    // the active-binding `$set("active", ...)` block must not reference the Rust
    // parameter name.
    let active_section = wrapper
        .split("$set(\"active\"")
        .nth(1)
        .expect("wrapper must contain an active binding $set call");
    assert!(
        !active_section.contains("temp"),
        "active-binding preconditions must not reference the Rust parameter name 'temp'\n{}",
        active_section
    );

    // Setter branch: `.Call()` result must be captured and guarded so a
    // transported Rust condition re-raises instead of being discarded. In the
    // `$set("active", ...)` block the setter branch body sits at 4-space indent.
    assert!(
        wrapper.contains("    .val <- .Call(C_miniextendr_macros_Temperature__set_celsius"),
        "setter branch must capture the .Call result in .val\n{}",
        wrapper
    );

    // Getter branch of the combined binding gets the same guard as the
    // getter-only active-binding path (4-space indent inside the `$set` block).
    assert!(
        wrapper.contains("    .val <- .Call(C_miniextendr_macros_Temperature__celsius"),
        "getter branch must capture the .Call result in .val\n{}",
        wrapper
    );
}

/// Under the impl's `no_preconditions` the setter branch of an active binding
/// drops its type guards, as the standalone `set_*` method does; the
/// condition re-raise guard stays.
#[test]
fn r6_active_binding_setter_follows_no_preconditions() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Temperature {
            pub fn new(celsius: f64) -> Self { unimplemented!() }
            #[miniextendr(r6(active))]
            pub fn celsius(&self) -> f64 { unimplemented!() }
            #[miniextendr(r6(setter, prop = "celsius"))]
            pub fn set_celsius(&mut self, value: f64) { unimplemented!() }
        }
    };
    let mut attrs = default_impl_attrs(ClassSystem::R6);
    attrs.preconditions = Some(false);
    let parsed = ParsedImpl::parse(attrs, item_impl).expect("failed to parse impl");
    let wrapper = generate_r6_r_wrapper(&parsed);

    let active_section = wrapper
        .split("$set(\"active\"")
        .nth(1)
        .expect("wrapper must contain an active binding $set call");
    assert!(!active_section.contains("is.double("), "{active_section}");
    assert!(!wrapper.contains("is.double("), "{wrapper}");
    assert!(
        active_section.contains("    .val <- .Call(C_miniextendr_macros_Temperature__set_celsius"),
        "{active_section}"
    );
}
// endregion

// region: method-level and per-parameter preconditions (#1566 §2)

/// A method's own `preconditions` / `no_preconditions` and each parameter's
/// (`Checked<T>` / `Unchecked<T>`, the `preconditions(p)` /
/// `no_preconditions(p)` lists) come before the impl block's, in every class
/// system; the other parameters follow the impl.
#[test]
fn method_and_param_preconditions_override_the_impl() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Sampler {
            pub fn new(start: i32) -> Self { unimplemented!() }
            #[miniextendr(preconditions(n))]
            pub fn draw(&self, n: i32, scale: f64) -> f64 { unimplemented!() }
            pub fn reseed(&mut self, seed: Checked<i32>) { unimplemented!() }
            #[miniextendr(preconditions)]
            pub fn keep_all(&self, a: i32) { unimplemented!() }
            pub fn plain(&self, b: f64) { unimplemented!() }
        }
    };
    for (system, generate) in [
        (
            ClassSystem::Env,
            generate_env_r_wrapper as fn(&ParsedImpl) -> String,
        ),
        (ClassSystem::R6, generate_r6_r_wrapper),
        (ClassSystem::S3, generate_s3_r_wrapper),
        (ClassSystem::S4, generate_s4_r_wrapper),
        (ClassSystem::S7, generate_s7_r_wrapper),
    ] {
        let mut attrs = default_impl_attrs(system);
        attrs.preconditions = Some(false);
        let parsed = ParsedImpl::parse(attrs, item_impl.clone()).expect("parses");
        let wrapper = generate(&parsed);
        for kept in ["is.integer(n)", "is.integer(seed)", "is.integer(a)"] {
            assert!(wrapper.contains(kept), "{system:?}: {kept}\n{wrapper}");
        }
        for dropped in ["is.double(scale)", "is.double(b)"] {
            assert!(
                !wrapper.contains(dropped),
                "{system:?}: {dropped}\n{wrapper}"
            );
        }
        // The constructor follows the impl.
        assert!(
            !wrapper.contains("is.integer(start)"),
            "{system:?}\n{wrapper}"
        );
    }
}

/// Under an impl that keeps the checks, the method's `no_preconditions`, a
/// `no_preconditions(p)` entry and an `Unchecked<T>` parameter drop them; the
/// named checks (`no_na`) stay.
#[test]
fn method_and_param_no_preconditions_drop_the_checks() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Sampler {
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(no_preconditions)]
            pub fn skip_all(&self, a: i32, b: f64) { unimplemented!() }
            #[miniextendr(no_preconditions(x), no_na(x))]
            pub fn skip_one(&self, x: Vec<f64>, y: f64) { unimplemented!() }
            pub fn unchecked(&self, u: Unchecked<i32>, v: i32) { unimplemented!() }
            #[miniextendr(no_preconditions, preconditions(k))]
            pub fn keep_one(&self, k: i32, j: i32) { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let wrapper = generate_r6_r_wrapper(&parsed);
    for dropped in [
        "is.integer(a)",
        "is.double(b)",
        "is.double(x)",
        "is.integer(u)",
        "is.integer(j)",
    ] {
        assert!(!wrapper.contains(dropped), "{dropped}\n{wrapper}");
    }
    for kept in [
        "is.double(y)",
        "is.integer(v)",
        "is.integer(k)",
        "!anyNA(x)",
    ] {
        assert!(wrapper.contains(kept), "{kept}\n{wrapper}");
    }
}

/// The pair follows the last-wins rule at method level and in the list form.
#[test]
fn method_preconditions_pair_is_last_wins() {
    let method_attrs = |attrs: proc_macro2::TokenStream| {
        let attr: syn::Attribute = syn::parse_quote!(#[miniextendr(#attrs)]);
        ParsedMethod::parse_method_attrs(&[attr], false, false).expect("parses")
    };
    assert_eq!(
        method_attrs(quote::quote!(no_preconditions)).preconditions,
        Some(false)
    );
    assert_eq!(
        method_attrs(quote::quote!(no_preconditions, preconditions)).preconditions,
        Some(true)
    );
    assert_eq!(method_attrs(quote::quote!(rng)).preconditions, None);
    let listed = method_attrs(quote::quote!(preconditions(x, y), no_preconditions(x)));
    assert_eq!(listed.per_param["x"].preconditions, Some(false));
    assert_eq!(listed.per_param["y"].preconditions, Some(true));
    assert_eq!(listed.preconditions, None, "a list is not the bare form");
}

/// The marker wraps the converted value back for the call, and the
/// conversion names the inner type (`e$rust_type`).
#[test]
fn method_param_marker_converts_the_inner_type() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Sampler {
            pub fn new() -> Self { unimplemented!() }
            pub fn reseed(&mut self, seed: Checked<i32>) { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::Env, item_impl);
    let method = parsed
        .methods
        .iter()
        .find(|m| m.ident == "reseed")
        .expect("reseed");
    assert_eq!(
        crate::type_inspect::type_display(match &method.sig.inputs[0] {
            syn::FnArg::Typed(pt) => pt.ty.as_ref(),
            syn::FnArg::Receiver(_) => unreachable!("receiver stripped"),
        }),
        "i32"
    );
    let c_wrapper = generate_method_c_wrapper(&parsed, method)
        .unwrap()
        .0
        .to_string();
    assert!(
        c_wrapper.contains("let seed = :: miniextendr_api :: Checked (seed) ;"),
        "{c_wrapper}"
    );
    assert!(c_wrapper.contains("let seed : i32 ="), "{c_wrapper}");
    assert!(!c_wrapper.contains("Checked < i32 >"), "{c_wrapper}");
}

/// A method's `NonNa<T>` parameter is its `no_na(p)`: the C wrapper checks
/// the argument before converting the inner type and rebuilds the value.
#[test]
fn method_non_na_marker_is_no_na() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Sampler {
            pub fn new() -> Self { unimplemented!() }
            pub fn scale(&self, by: NonNa<f64>) -> f64 { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::Env, item_impl);
    let method = parsed
        .methods
        .iter()
        .find(|m| m.ident == "scale")
        .expect("scale");
    assert!(method.method_attrs.per_param["by"].checks.no_na);
    let c_wrapper = generate_method_c_wrapper(&parsed, method)
        .unwrap()
        .0
        .to_string();
    assert!(c_wrapper.contains("__mx_any_na"), "{c_wrapper}");
    assert!(c_wrapper.contains("let by : f64 ="), "{c_wrapper}");
    assert!(
        c_wrapper
            .contains("let by = unsafe { :: miniextendr_api :: NonNa :: new_unchecked (by) } ;"),
        "{c_wrapper}"
    );
}

/// The rank-1 spellings on a method: a marker and a `no_preconditions(p)`
/// entry that disagree, an entry naming no parameter, and a spelling with
/// nothing to act on.
#[test]
fn method_precondition_spelling_errors() {
    let parse_err = |item_impl: syn::ItemImpl| {
        ParsedImpl::parse(default_impl_attrs(ClassSystem::R6), item_impl)
            .expect_err("rejected")
            .to_string()
    };
    let err = parse_err(syn::parse_quote! {
        impl S {
            #[miniextendr(no_preconditions(seed))]
            pub fn reseed(&mut self, seed: Checked<i32>) {}
        }
    });
    assert!(
        err.contains(
            "the `Checked` parameter `seed` keeps the R-side type checks but \
             `no_preconditions(seed)` drops them"
        ),
        "{err}"
    );
    let err = parse_err(syn::parse_quote! {
        impl S {
            #[miniextendr(preconditions(sed))]
            pub fn reseed(&mut self, seed: i32) {}
        }
    });
    assert!(
        err.contains("(no_)preconditions references non-existent parameter `sed`"),
        "{err}"
    );
    let err = parse_err(syn::parse_quote! {
        impl S {
            #[miniextendr(no_preconditions(raw))]
            pub fn take(&self, raw: SEXP) {}
        }
    });
    assert!(
        err.contains("`no_preconditions(raw)` on parameter `raw`: `SEXP` has no R-side type check"),
        "{err}"
    );
    // An `Either` has no type-derived check either: its `no_na` is checked in
    // Rust, after the conversion, whatever the precondition spelling.
    let err = parse_err(syn::parse_quote! {
        impl S {
            #[miniextendr(no_na(x), no_preconditions(x))]
            pub fn take(&self, x: Either<AsNumeric, DataFrame>) {}
        }
    });
    assert!(
        err.contains(
            "`no_preconditions(x)` on parameter `x`: `Either<AsNumeric, DataFrame>` has no \
             R-side type check"
        ),
        "{err}"
    );
    let err = parse_err(syn::parse_quote! {
        impl S {
            #[miniextendr(match_arg(mode))]
            pub fn pick(&self, mode: Unchecked<Mode>) {}
        }
    });
    assert!(err.contains("validated by `match.arg()`"), "{err}");
}

/// An R6 active-binding setter's own `Unchecked` parameter drops the checks
/// of the binding's setter branch, whatever the parameter is called there.
#[test]
fn r6_active_binding_setter_follows_its_param_marker() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Temperature {
            pub fn new(celsius: f64) -> Self { unimplemented!() }
            #[miniextendr(r6(active))]
            pub fn celsius(&self) -> f64 { unimplemented!() }
            #[miniextendr(r6(setter, prop = "celsius"))]
            pub fn set_celsius(&mut self, degrees: Unchecked<f64>) { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let wrapper = generate_r6_r_wrapper(&parsed);
    let active_section = wrapper
        .split("$set(\"active\"")
        .nth(1)
        .expect("wrapper must contain an active binding $set call");
    assert!(
        !active_section.contains("is.double(value)"),
        "{active_section}"
    );
    // The constructor keeps its checks.
    assert!(wrapper.contains("is.double(celsius)"), "{wrapper}");
}
// endregion

// region: method-level coerce and the coerce-default feature

/// The impl options of the feature tests below: `preconditions` keeps the
/// checks they read under the `no-preconditions-default` feature too.
fn parsed_coerce_feature_attrs() -> ImplAttrs {
    syn::parse2(quote::quote!(r6, preconditions)).unwrap()
}

/// An impl whose methods take an `i32` each: `plain` spells nothing,
/// `coerced` spells `coerce` and `exact` spells `no_coerce`.
fn coerce_sampler() -> syn::ItemImpl {
    syn::parse_quote! {
        impl Sampler {
            pub fn new() -> Self { unimplemented!() }
            pub fn plain(&self, a: i32) { unimplemented!() }
            #[miniextendr(coerce)]
            pub fn coerced(&self, b: i32) { unimplemented!() }
            #[miniextendr(no_coerce)]
            pub fn exact(&self, c: i32) { unimplemented!() }
        }
    }
}

/// Whether the R-side check of the `i32` argument `param` in `wrapper` takes
/// what a coercing conversion takes (whole-number doubles, logicals, raws)
/// or integers only.
fn int_check_coerces(wrapper: &str, param: &str) -> bool {
    let exact = format!("if (!is.integer({param})) ");
    let coercing = format!("if (!isTRUE(is.integer({param}) || is.logical({param}) || ");
    match (wrapper.contains(&exact), wrapper.contains(&coercing)) {
        (true, false) => false,
        (false, true) => true,
        _ => panic!("no single check of `{param}` in\n{wrapper}"),
    }
}

/// A method that spells neither `coerce` nor `no_coerce` takes the impl's
/// `method_coerce_default`; a method's own spelling comes first.
#[test]
fn method_coerce_spelling_beats_the_impl_default() {
    for method_coerce_default in [false, true] {
        let mut attrs = default_impl_attrs(ClassSystem::R6);
        attrs.method_coerce_default = method_coerce_default;
        let parsed = ParsedImpl::parse(attrs, coerce_sampler()).expect("parses");
        let wrapper = generate_r6_r_wrapper(&parsed);
        assert_eq!(
            int_check_coerces(&wrapper, "a"),
            method_coerce_default,
            "{wrapper}"
        );
        assert!(int_check_coerces(&wrapper, "b"), "{wrapper}");
        assert!(!int_check_coerces(&wrapper, "c"), "{wrapper}");
    }
}

/// Under the `coerce-default` feature an impl's methods coerce unless they
/// spell `no_coerce`.
///
/// Run with: `cargo test -p miniextendr-macros --features coerce-default`
#[cfg(feature = "coerce-default")]
#[test]
fn coerce_default_impl_methods_coerce() {
    let attrs = parsed_coerce_feature_attrs();
    assert!(attrs.method_coerce_default);
    let parsed = ParsedImpl::parse(attrs, coerce_sampler()).expect("parses");
    let wrapper = generate_r6_r_wrapper(&parsed);
    assert!(int_check_coerces(&wrapper, "a"), "{wrapper}");
    assert!(!int_check_coerces(&wrapper, "c"), "{wrapper}");
}

/// Without the `coerce-default` feature an impl's methods coerce only when
/// they spell `coerce`.
#[cfg(not(feature = "coerce-default"))]
#[test]
fn default_impl_methods_do_not_coerce() {
    let attrs = parsed_coerce_feature_attrs();
    assert!(!attrs.method_coerce_default);
    let parsed = ParsedImpl::parse(attrs, coerce_sampler()).expect("parses");
    let wrapper = generate_r6_r_wrapper(&parsed);
    assert!(!int_check_coerces(&wrapper, "a"), "{wrapper}");
    assert!(int_check_coerces(&wrapper, "b"), "{wrapper}");
}
// endregion

// region: S3 class system tests

#[test]
fn s3_wrapper_full_snapshot() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new(value: i32) -> Self { unimplemented!() }
            pub fn get(&self) -> i32 { unimplemented!() }
            pub fn increment(&mut self) { unimplemented!() }
            pub fn zero() -> Self { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::S3, item_impl);
    let wrapper = generate_s3_r_wrapper(&parsed);

    // Verify constructor (lowercase convention)
    assert!(wrapper.contains("new_counter <- function(value)"));
    assert!(wrapper.contains(".val <- .Call(C_miniextendr_macros_Counter__new"));
    assert!(wrapper.contains("structure(.val, class = \"Counter\")"));

    // Verify S3 generics are created
    assert!(wrapper.contains("get <- function(x, ...) UseMethod(\"get\")"));
    assert!(wrapper.contains("increment <- function(x, ...) UseMethod(\"increment\")"));

    // Verify S3 methods
    assert!(wrapper.contains("#' @method get Counter"));
    assert!(wrapper.contains("get.Counter <- function(x, ...)"));
    assert!(wrapper.contains(".Call(C_miniextendr_macros_Counter__get, .call = environment(), x)"));

    assert!(wrapper.contains("#' @method increment Counter"));
    assert!(wrapper.contains("increment.Counter <- function(x, ...)"));
    assert!(
        wrapper
            .contains(".Call(C_miniextendr_macros_Counter__increment, .call = environment(), x)")
    );

    // Verify static methods with prefix
    assert!(wrapper.contains("counter_zero <- function()"));

    // Verify class environment for trait namespace compatibility
    assert!(wrapper.contains("Counter <- new.env(parent = emptyenv())"));
}

#[test]
fn s3_wrapper_generic_override() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new() -> Self { unimplemented!() }

            #[miniextendr(s3(generic = "print"))]
            pub fn show(&self) -> String { unimplemented!() }

            #[miniextendr(s3(generic = "length"))]
            pub fn len(&self) -> i32 { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::S3, item_impl);
    let wrapper = generate_s3_r_wrapper(&parsed);

    // Should NOT create new generics for print and length (they exist in base R)
    assert!(!wrapper.contains("print <- function(x, ...) UseMethod(\"print\")"));
    assert!(!wrapper.contains("length <- function(x, ...) UseMethod(\"length\")"));

    // Should create S3 methods using the generic name
    assert!(wrapper.contains("#' @method print Counter"));
    assert!(wrapper.contains("print.Counter <- function(x, ...)"));
    assert!(wrapper.contains("#' @method length Counter"));
    assert!(wrapper.contains("length.Counter <- function(x, ...)"));
}

#[test]
fn s3_wrapper_package_qualified_generic() {
    // #2154: a method on `pkg::generic` is named after the bare generic and
    // registered lazily, `S3method(pkg::generic, Class)`, with no generic of
    // its own and no `@importFrom`.
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new() -> Self { unimplemented!() }

            /// Rebuild.
            /// @export
            #[miniextendr(s3(generic = "dplyr::dplyr_reconstruct"))]
            pub fn reconstruct(&self, template: SEXP) -> SEXP { unimplemented!() }

            #[miniextendr(s3(generic = "vctrs::vec_ptype2", class = "Counter.Counter"))]
            pub fn ptype2(&self, y: SEXP) -> SEXP { unimplemented!() }
        }
    };

    let wrapper = generate_s3_r_wrapper(&parse_impl(ClassSystem::S3, item_impl));

    assert!(wrapper.contains("dplyr_reconstruct.Counter <- function(x, template, ...)"));
    assert!(wrapper.contains("#' @method dplyr_reconstruct Counter"));
    assert!(wrapper.contains("#' @exportS3Method dplyr::dplyr_reconstruct Counter"));
    // The method name and its registration agree on a class override.
    assert!(wrapper.contains("vec_ptype2.Counter.Counter <- function(x, y, ...)"));
    assert!(wrapper.contains("#' @method vec_ptype2 Counter.Counter"));
    assert!(wrapper.contains("#' @exportS3Method vctrs::vec_ptype2 Counter.Counter"));
    // The author's `@export` is this registration, not one of its own.
    let block = wrapper
        .split("dplyr_reconstruct.Counter <- function")
        .next()
        .and_then(|before| before.rsplit("\n\n").next())
        .expect("the method's roxygen block");
    assert!(!block.lines().any(|line| line == "#' @export"), "{block}");
    assert!(!wrapper.contains("dplyr::dplyr_reconstruct."), "{wrapper}");
    assert!(!wrapper.contains("UseMethod(\"dplyr_reconstruct\")"));
    assert!(!wrapper.contains("@importFrom"));
    assert!(!wrapper.contains("#' @method vec_ptype2 Counter\n"));
}

#[test]
fn s3_internal_keeps_s3method_export() {
    // Regression: #431. `internal` on an S3 impl must suppress NAMESPACE
    // export of the bare generic (so `R CMD check --as-cran` doesn't flag
    // an exported-but-undocumented generic) while keeping `S3method()`
    // registration on each method — otherwise dispatch on instances of the
    // class breaks for the package's own tests and any downstream caller.
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new() -> Self { unimplemented!() }
            pub fn get(&self) -> i32 { unimplemented!() }
        }
    };
    let mut attrs = default_impl_attrs(ClassSystem::S3);
    attrs.internal = true;
    let parsed = ParsedImpl::parse(attrs, item_impl).expect("parse");
    let wrapper = generate_s3_r_wrapper(&parsed);

    // Generic is defined but NOT exported.
    assert!(wrapper.contains("get <- function(x, ...) UseMethod(\"get\")"));
    assert!(
        !wrapper.contains("#' @export get"),
        "internal S3 must not export the bare generic"
    );

    // The method block keeps `#' @method get Counter` + `#' @export` so
    // roxygen2 emits `S3method(get, Counter)` in NAMESPACE.
    assert!(wrapper.contains("#' @method get Counter"));
    let method_export = wrapper
        .lines()
        .skip_while(|l| !l.contains("#' @method get Counter"))
        .take(6)
        .any(|l| l.trim() == "#' @export");
    assert!(
        method_export,
        "internal S3 must keep S3method() registration\n--- wrapper ---\n{wrapper}"
    );
}
// endregion

// region: S4 class system tests

#[test]
fn s4_wrapper_full_snapshot() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new(value: i32) -> Self { unimplemented!() }
            pub fn get(&self) -> i32 { unimplemented!() }
            pub fn increment(&mut self) { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::S4, item_impl);
    let wrapper = generate_s4_r_wrapper(&parsed);

    // Verify setClass
    assert!(wrapper.contains("methods::setClass(\"Counter\", slots = c(ptr = \"externalptr\"))"));

    // Verify @importFrom methods
    assert!(wrapper.contains("@importFrom methods setClass setGeneric setMethod new"));

    // Verify @slot documentation
    assert!(wrapper.contains("@slot ptr External pointer to Rust `Counter` struct"));

    // Verify constructor
    assert!(wrapper.contains("Counter <- function(value)"));
    assert!(wrapper.contains(".val <- .Call(C_miniextendr_macros_Counter__new"));
    assert!(wrapper.contains("methods::new(\"Counter\", ptr = .val)"));

    // Verify S4 generics: guarded by a namespace-local exists() check. A bare
    // isGeneric() sees an attached installed copy and starves setMethod under
    // load_all(); isGeneric(where=) routes through package resolution and
    // breaks mid-install (findpack). exists() is a plain env lookup (#1158).
    assert!(wrapper.contains(
        "if (!exists(\"s4_get\", where = topenv(environment()), inherits = FALSE)) methods::setGeneric(\"s4_get\", function(x, ...) standardGeneric(\"s4_get\"))"
    ));
    assert!(wrapper.contains(
        "if (!exists(\"s4_increment\", where = topenv(environment()), inherits = FALSE)) methods::setGeneric(\"s4_increment\", function(x, ...) standardGeneric(\"s4_increment\"))"
    ));

    // Verify setMethod calls
    assert!(wrapper.contains("methods::setMethod(\"s4_get\", \"Counter\""));
    assert!(wrapper.contains("methods::setMethod(\"s4_increment\", \"Counter\""));

    // Verify @exportMethod tags
    assert!(wrapper.contains("@exportMethod s4_get"));
    assert!(wrapper.contains("@exportMethod s4_increment"));
}

#[test]
fn s4_generic_names_follow_r_method_names() {
    for (method, generic) in [
        (
            quote::quote! { pub fn r#type(&self) -> i32 { 0 } },
            "s4_type",
        ),
        (
            quote::quote! {
                #[miniextendr(r_name = "kind")]
                pub fn r#type(&self) -> i32 { 0 }
            },
            "s4_kind",
        ),
        (
            quote::quote! {
                #[miniextendr(postfix = "_code")]
                pub fn r#type(&self) -> i32 { 0 }
            },
            "s4_type_code",
        ),
        (
            // `r_name` next to `generic` is a parse error, so the override
            // stands alone and is used verbatim.
            quote::quote! {
                #[miniextendr(s4(generic = "category"))]
                pub fn r#type(&self) -> i32 { 0 }
            },
            "category",
        ),
    ] {
        let parsed = parse_impl(
            ClassSystem::S4,
            syn::parse_quote! { impl Counter { #method } },
        );
        let wrapper = generate_s4_r_wrapper(&parsed);
        // The package's own generic is defined unless the namespace has it;
        // an explicit one only when no function of that name is visible and
        // no other package's generic is, since it may be another package's
        // (#1677); an installed copy's generic does not count (#1158).
        let condition = if generic == "category" {
            format!(
                "!exists(\"{generic}\", mode = \"function\") && !(methods::isGeneric(\"{generic}\") && \
                 methods::getGeneric(\"{generic}\")@package != environmentName(topenv(environment())))"
            )
        } else {
            format!("!exists(\"{generic}\", where = topenv(environment()), inherits = FALSE)")
        };
        for expected in [
            format!(
                "if ({condition}) methods::setGeneric(\"{generic}\", function(x, ...) standardGeneric(\"{generic}\"))"
            ),
            format!("methods::setMethod(\"{generic}\", \"Counter\""),
            format!("#' @exportMethod {generic}\n"),
            format!("#' @aliases {generic},Counter-method\n"),
        ] {
            assert!(wrapper.contains(&expected), "missing {expected}: {wrapper}");
        }
        assert!(!wrapper.contains("s4_r#"), "{wrapper}");
    }
}

#[test]
fn s4_generic_collisions_are_rejected_within_one_block() {
    for (members, generic, first, second) in [
        (
            quote::quote! {
                pub fn kind(&self) -> i32 { 0 }
                #[miniextendr(r_name = "kind")]
                pub fn r#type(&self) -> i32 { 0 }
            },
            "s4_kind",
            "kind",
            "r#type",
        ),
        (
            quote::quote! {
                #[miniextendr(r_name = "size")]
                pub fn len(&self) -> i32 { 0 }
                #[miniextendr(r_name = "size")]
                pub fn count(&self) -> i32 { 0 }
            },
            "s4_size",
            "len",
            "count",
        ),
        // A postfix lands on another method's default generic.
        (
            quote::quote! {
                pub fn value_code(&self) -> i32 { 0 }
                #[miniextendr(postfix = "_code")]
                pub fn value(&self) -> i32 { 0 }
            },
            "s4_value_code",
            "value_code",
            "value",
        ),
        (
            quote::quote! {
                #[miniextendr(s4(generic = "describe"))]
                pub fn summary(&self) -> i32 { 0 }
                #[miniextendr(s4(generic = "describe"))]
                pub fn detail(&self) -> i32 { 0 }
            },
            "describe",
            "summary",
            "detail",
        ),
    ] {
        let parsed = parse_impl(
            ClassSystem::S4,
            syn::parse_quote! { impl Counter { #members } },
        );
        let message = check_s4_generics(&parsed)
            .expect_err("two methods for one generic and class")
            .to_string();
        assert!(
            message.contains(&format!(
                "S4 generic `{generic}` gets a method for `Counter`"
            )),
            "{message}"
        );
        assert!(
            message.contains(&format!("both `{first}` and `{second}`")),
            "{message}"
        );
    }
}

#[test]
fn s4_generic_collisions_allow_distinct_generics() {
    for members in [
        // The override replaces the default name, so `s4_kind` stays free.
        quote::quote! {
            pub fn kind(&self) -> i32 { 0 }
            #[miniextendr(s4(generic = "category"))]
            pub fn r#type(&self) -> i32 { 0 }
        },
        // An explicit generic `kind` is not the default `s4_kind`.
        quote::quote! {
            pub fn kind(&self) -> i32 { 0 }
            #[miniextendr(s4(generic = "kind"))]
            pub fn category(&self) -> i32 { 0 }
        },
        // Skipped and static methods emit no `setMethod()`.
        quote::quote! {
            pub fn kind(&self) -> i32 { 0 }
            #[miniextendr(skip, s4(generic = "s4_kind"))]
            pub fn hidden(&self) -> i32 { 0 }
            #[miniextendr(r_name = "kind")]
            pub fn make() -> i32 { 0 }
        },
    ] {
        let parsed = parse_impl(
            ClassSystem::S4,
            syn::parse_quote! { impl Counter { #members } },
        );
        check_s4_generics(&parsed).expect("one method per generic");
    }
    for system in [
        ClassSystem::Env,
        ClassSystem::R6,
        ClassSystem::S3,
        ClassSystem::S7,
    ] {
        let parsed = parse_impl(
            system,
            syn::parse_quote! {
                impl Counter {
                    pub fn kind(&self) -> i32 { 0 }
                    #[miniextendr(r_name = "size")]
                    pub fn len(&self) -> i32 { 0 }
                }
            },
        );
        check_s4_generics(&parsed).expect("only S4 emits setMethod()");
    }
}

/// The doubled `s4_` is judged on the generic the wrapper defines, not on the
/// Rust identifier (#1770).
#[test]
fn s4_generic_with_a_doubled_prefix_is_refused() {
    let check = |system: ClassSystem, member: proc_macro2::TokenStream| {
        check_s4_generics(&parse_impl(
            system,
            syn::parse_quote! { impl Counter { #member } },
        ))
    };
    for (member, method, name) in [
        (
            quote::quote! { pub fn s4_get(&self) -> i32 { 0 } },
            "s4_get",
            "s4_get",
        ),
        (
            quote::quote! { pub fn s4_take(self) -> i32 { 0 } },
            "s4_take",
            "s4_take",
        ),
        (
            quote::quote! {
                #[miniextendr(r_name = "s4_get")]
                pub fn get(&self) -> i32 { 0 }
            },
            "get",
            "s4_get",
        ),
        (
            quote::quote! {
                #[miniextendr(postfix = "_code")]
                pub fn s4(&self) -> i32 { 0 }
            },
            "s4",
            "s4_code",
        ),
    ] {
        let message = check(ClassSystem::S4, member)
            .expect_err("the generic has a doubled prefix")
            .to_string();
        for expected in [
            format!("the S4 generic of `{method}` would be `s4_{name}`"),
            format!("Remove `s4_` from the name to get the generic `{name}`"),
            format!("`#[miniextendr(s4(generic = \"{name}\"))]`"),
        ] {
            assert!(message.contains(&expected), "missing {expected}: {message}");
        }
    }
    for member in [
        // The R name has no prefix, whatever the Rust name.
        quote::quote! {
            #[miniextendr(r_name = "get")]
            pub fn s4_get(&self) -> i32 { 0 }
        },
        // An explicit generic is used as written.
        quote::quote! {
            #[miniextendr(s4(generic = "s4_get"))]
            pub fn s4_get(&self) -> i32 { 0 }
        },
        quote::quote! {
            #[miniextendr(s4(generic = "s4_s4_get"))]
            pub fn get(&self) -> i32 { 0 }
        },
        // `Counter_s4_get()` is a static function, `Counter()` the constructor.
        quote::quote! { pub fn s4_get() -> i32 { 0 } },
        quote::quote! { pub fn s4_from_value(value: i32) -> Self { Counter } },
        quote::quote! { pub fn s4get(&self) -> i32 { 0 } },
    ] {
        check(ClassSystem::S4, member).expect("no doubled prefix");
    }
    for system in [
        ClassSystem::Env,
        ClassSystem::R6,
        ClassSystem::S3,
        ClassSystem::S7,
    ] {
        check(system, quote::quote! { pub fn s4_get(&self) -> i32 { 0 } })
            .expect("only S4 puts the prefix in front");
    }
}

/// A vctrs object is its payload vector: a constructor returns that vector,
/// never a pointer, and no method takes a receiver.
#[test]
fn vctrs_impls_refuse_pointer_constructors_and_receivers() {
    let parse = |system: ClassSystem, member: proc_macro2::TokenStream| {
        ParsedImpl::parse(
            default_impl_attrs(system),
            syn::parse_quote! { impl Money { #member } },
        )
    };
    for output in [
        quote::quote!(Self),
        quote::quote!(Money),
        quote::quote!(Box<Self>),
        quote::quote!(Result<Self, String>),
        quote::quote!(Option<Money>),
        quote::quote!(miniextendr_api::ExternalPtr<Self>),
    ] {
        let message = parse(
            ClassSystem::Vctrs,
            quote::quote! { pub fn new(x: Vec<f64>) -> #output { todo!() } },
        )
        .expect_err("a pointer is no vctrs payload")
        .to_string();
        assert!(
            message.contains("vctrs constructor `new` cannot return `Self`, `Money`"),
            "{output}: {message}"
        );
    }
    for (receiver, spelling) in [
        (quote::quote!(&self), "&self"),
        (quote::quote!(&mut self), "&mut self"),
        (quote::quote!(self), "self"),
        (
            quote::quote!(self: ExternalPtrRef<'_, Self>),
            "self: ExternalPtrRef<'_, Self>",
        ),
        (
            quote::quote!(self: ExternalPtr<Self>),
            "self: ExternalPtr<Self>",
        ),
    ] {
        let message = parse(
            ClassSystem::Vctrs,
            quote::quote! { pub fn value(#receiver) -> f64 { 0.0 } },
        )
        .expect_err("there is no Rust value to borrow")
        .to_string();
        assert!(
            message.contains(&format!(
                "vctrs impl method `value` uses a `{spelling}` receiver"
            )),
            "{message}"
        );
    }

    parse(
        ClassSystem::Vctrs,
        quote::quote! {
            pub fn new(x: Vec<f64>) -> Vec<f64> { x }
            pub fn scale(x: Vec<f64>, by: f64) -> Vec<f64> { x }
        },
    )
    .expect("a payload constructor and a static method");
    parse(
        ClassSystem::R6,
        quote::quote! {
            pub fn new() -> Self { Money }
            pub fn value(&self) -> f64 { 0.0 }
        },
    )
    .expect("only vctrs has no Rust value");
}

/// The pair is refused in either order; each option alone is not (#1770).
#[test]
fn impl_internal_and_noexport_exclude_each_other() {
    for options in [
        quote::quote!(internal, noexport),
        quote::quote!(noexport, s7, internal),
    ] {
        let message = syn::parse2::<ImplAttrs>(options)
            .expect_err("the pair is redundant")
            .to_string();
        assert!(
            message.contains("`internal` and `noexport` cannot be used together"),
            "{message}"
        );
    }
    let internal = syn::parse2::<ImplAttrs>(quote::quote!(s7, internal)).unwrap();
    assert!(internal.internal && !internal.noexport);
    let noexport = syn::parse2::<ImplAttrs>(quote::quote!(noexport)).unwrap();
    assert!(!noexport.internal && noexport.noexport);
}

#[test]
fn s4_owned_generic_requires_an_instance_method_and_a_local_name() {
    for (system, attrs, inputs) in [
        (
            ClassSystem::S4,
            quote::quote!(s4(own)),
            quote::quote!(&self),
        ),
        (
            ClassSystem::S4,
            quote::quote!(s4(generic = "foreign::measure", own)),
            quote::quote!(&self),
        ),
        (
            ClassSystem::S4,
            quote::quote!(s4(generic = "measure", own)),
            quote::quote!(),
        ),
        (
            ClassSystem::S3,
            quote::quote!(s4(generic = "measure", own)),
            quote::quote!(&self),
        ),
    ] {
        let item = syn::parse_quote! { impl Counter { #[miniextendr(#attrs)] pub fn inspect(#inputs) -> i32 { 1 } } };
        let parsed = parse_impl(system, item);
        assert!(
            check_method_formals(&parsed)
                .unwrap_err()
                .to_string()
                .contains("requires an S4 instance method")
        );
    }
}

#[test]
fn s4_wrapper_generic_override() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new() -> Self { unimplemented!() }

            #[miniextendr(s4(generic = "show"))]
            pub fn display(&self) { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::S4, item_impl);
    let wrapper = generate_s4_r_wrapper(&parsed);

    // Should use "show" generic instead of "s4_display"
    assert!(wrapper.contains("methods::setMethod(\"show\", \"Counter\""));
    assert!(wrapper.contains("@exportMethod show"));
}
// endregion

// region: S7 class system tests

#[test]
fn s7_wrapper_full_snapshot() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new(value: i32) -> Self { unimplemented!() }
            pub fn get(&self) -> i32 { unimplemented!() }
            pub fn increment(&mut self) { unimplemented!() }
            pub fn from_parts(a: i32, b: i32) -> Self { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::S7, item_impl);
    let wrapper = generate_s7_r_wrapper(&parsed);

    // Verify S7 class definition
    assert!(wrapper.contains("Counter <- S7::new_class(\"Counter\","));

    // Verify @importFrom S7
    assert!(
        wrapper
            .contains("@importFrom S7 new_class class_any new_object S7_object new_generic method")
    );

    // Verify properties
    assert!(wrapper.contains("properties = list("));
    assert!(wrapper.contains(".ptr = S7::class_any"));

    // Verify constructor with .ptr param (because from_parts returns Self)
    assert!(wrapper.contains("constructor = function(value, .ptr = NULL)"));
    assert!(wrapper.contains("if (!is.null(.ptr))"));
    assert!(wrapper.contains("S7::new_object(S7::S7_object(), .ptr = .ptr)"));
    assert!(wrapper.contains(".val <- .Call(C_miniextendr_macros_Counter__new"));
    assert!(wrapper.contains("S7::new_object(S7::S7_object(), .ptr = .val)"));

    // Verify S7 generics use the usability classifier (#1114): a plain base
    // closure like `get` must not be treated as a usable generic. The leading
    // statement is an `if (!base::exists(...))` (never a top-level assignment,
    // which roxygen2 would document), with the classifier in the `else if`,
    // wrapped in `local()` so `.mx_gen` doesn't leak into the namespace
    // (#1261 item 1).
    assert!(wrapper.contains("if (!base::exists(\"get\", mode = \"function\")) {"));
    assert!(wrapper.contains(
        "} else if (local({ .mx_gen <- base::get(\"get\", mode = \"function\"); !(inherits(.mx_gen, \"S7_generic\") || is.primitive(.mx_gen) || isTRUE(utils::isS3stdGeneric(.mx_gen)) || methods::isGeneric(\"get\")) })) {"
    ));
    assert!(
        wrapper.contains(
            "  get <- S7::new_generic(\"get\", \"x\", function(x, ...) S7::S7_dispatch())"
        )
    );
    // When the local generic masks an existing function, a class_any fallback
    // delegates ordinary calls to it (keeps `get(...)`/`var(1:10)` working).
    // `local()` + eager `.mx_masked <-` avoids the unforced-promise capture bug.
    assert!(
        wrapper.contains(
            "    S7::method(.mx_g, S7::class_any) <- function(x, ...) .mx_masked(x, ...)"
        )
    );
    assert!(wrapper.contains("if (!base::exists(\"increment\", mode = \"function\")) {"));
    assert!(wrapper.contains(
        "} else if (local({ .mx_gen <- base::get(\"increment\", mode = \"function\"); !(inherits(.mx_gen, \"S7_generic\") || is.primitive(.mx_gen) || isTRUE(utils::isS3stdGeneric(.mx_gen)) || methods::isGeneric(\"increment\")) })) {"
    ));
    assert!(wrapper.contains(
        "  increment <- S7::new_generic(\"increment\", \"x\", function(x, ...) S7::S7_dispatch())"
    ));

    // Verify S7 method definitions
    assert!(wrapper.contains("S7::`method<-`(get, Counter, value = function(x, ...)"));
    assert!(wrapper.contains("S7::`method<-`(increment, Counter, value = function(x, ...)"));
    assert!(
        wrapper.contains(".Call(C_miniextendr_macros_Counter__get, .call = sys.call(), x@.ptr)")
    );
    assert!(
        wrapper
            .contains(".Call(C_miniextendr_macros_Counter__increment, .call = sys.call(), x@.ptr)")
    );

    // Verify static methods
    assert!(wrapper.contains("Counter_from_parts <- function(a, b)"));
}

#[test]
fn s7_wrapper_generic_override() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new() -> Self { unimplemented!() }

            #[miniextendr(s7(generic = "base::print"))]
            pub fn show(&self) { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::S7, item_impl);
    let wrapper = generate_s7_r_wrapper(&parsed);

    // The descriptor carries the dispatch arguments without occupying a local binding.
    for expected in [
        "S7::`method<-`(S7::new_external_generic(\"base\", \"print\", \"x\"), Counter, value = function(x, ...)",
        "#' @name Counter-print",
        "#' @aliases Counter$print",
    ] {
        assert!(
            wrapper.contains(expected),
            "missing `{expected}`:\n{wrapper}"
        );
    }
    assert!(!wrapper.contains("print <- "), "{wrapper}");
    assert!(!wrapper.contains("export(print)"), "{wrapper}");
    assert!(!wrapper.contains("generic=\"print\""), "{wrapper}");
    assert!(!wrapper.contains("base::print"), "{wrapper}");
}

/// `s7(generic = "pkg::name")` for a package that is not loaded yet: the
/// external generic identifies the provider and carries the method's dispatch arguments.
#[test]
fn s7_external_generic_carries_dispatch_args() {
    let wrapper = generate_s7_r_wrapper(&parse_impl(
        ClassSystem::S7,
        syn::parse_quote! {
            impl Bag {
                #[miniextendr(s7(generic = "generics::tidy"))]
                pub fn tidy(&self) -> i32 { 0 }

                #[miniextendr(s7(generic = "pkgx::compare", dispatch = "x, y"))]
                pub fn compare(&self, y: i32) -> bool { true }
            }
        },
    ));
    for expected in [
        "S7::`method<-`(S7::new_external_generic(\"generics\", \"tidy\", \"x\"), Bag, value = function(x, ...) {",
        "S7::`method<-`(S7::new_external_generic(\"pkgx\", \"compare\", c(\"x\", \"y\")), list(Bag, S7::class_any), value = function(x, y, ...) {",
        // The Rust names keep their shortcuts.
        "Bag_tidy <- function(.mx_self, ...) {",
        "Bag_compare <- function(.mx_self, y, ...) {",
    ] {
        assert!(
            wrapper.contains(expected),
            "missing `{expected}`:\n{wrapper}"
        );
    }
    assert!(!wrapper.contains("@evalNamespace"), "{wrapper}");
    assert!(!wrapper.contains(".__MX_GENERIC_DOC__"), "{wrapper}");
}

/// An unqualified `s7(generic = ...)` names the package's own generic, like
/// `r_name`: a brand-new operator is defined, exported and documented.
#[test]
fn s7_unqualified_generic_override_defines_a_new_generic() {
    let wrapper = generate_s7_r_wrapper(&parse_impl(
        ClassSystem::S7,
        syn::parse_quote! {
            impl Bag {
                #[miniextendr(s7(generic = "%mx_cat%"))]
                pub fn concat(&self, other: Vec<f64>) -> Vec<f64> { other }
            }
        },
    ));
    for expected in [
        ".__MX_GENERIC_DOC__(kind=\"S7\", generic=\"%mx_cat%\", class=\"Bag\", export=true, dispatch=\"x\", no_dots=false)",
        "#' @evalNamespace if (base::exists(\"%mx_cat%\", inherits = FALSE)) \"export(\\\"%mx_cat%\\\")\" else base::character()",
        "if (!base::exists(\"%mx_cat%\", mode = \"function\")) {",
        "  `%mx_cat%` <- S7::new_generic(\"%mx_cat%\", \"x\", function(x, ...) S7::S7_dispatch())",
        "S7::`method<-`(`%mx_cat%`, Bag, value = function(x, other, ...) {",
        "Bag_concat <- function(.mx_self, other, ...) {",
    ] {
        assert!(
            wrapper.contains(expected),
            "missing `{expected}`:\n{wrapper}"
        );
    }
    assert!(!wrapper.contains("new_external_generic"), "{wrapper}");
}

/// `s7(no_shortcut)` suppresses the `<ClassName>_<method>` fast-dispatch
/// shortcut while keeping the S7 generic + method registration (#986).
#[test]
fn s7_no_shortcut_suppresses_shortcut() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new() -> Self { unimplemented!() }
            pub fn get(&self) -> i32 { unimplemented!() }
            #[miniextendr(s7(no_shortcut))]
            pub fn increment(&mut self) { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::S7, item_impl);
    let wrapper = generate_s7_r_wrapper(&parsed);

    // `get` still gets its shortcut.
    assert!(
        wrapper.contains("Counter_get <- function(.mx_self, ...)"),
        "un-annotated method should keep its shortcut, got:\n{}",
        wrapper
    );
    // `increment` does not.
    assert!(
        !wrapper.contains("Counter_increment <- function"),
        "no_shortcut must suppress the Counter_increment shortcut, got:\n{}",
        wrapper
    );
    // The generic + method registration for `increment` must still exist.
    assert!(
        wrapper.contains("S7::`method<-`(increment, Counter, value = function(x, ...)"),
        "no_shortcut must not remove the dispatched method, got:\n{}",
        wrapper
    );
}

/// A static method `r_name`-aliased onto an instance method's shortcut name is
/// a compile error (#986): both would emit `Counter_value` and the last one
/// would silently win at R load time.
#[test]
fn s7_shortcut_collision_with_static_is_error() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn value(&self) -> i32 { unimplemented!() }
            #[miniextendr(s7(r_name = "value"))]
            pub fn make() -> i32 { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::S7, item_impl);
    let err = check_s7_shortcut_collisions(&parsed).expect_err("collision must be detected");
    let msg = err.to_string();
    assert!(
        msg.contains("Counter_value") && msg.contains("no_shortcut"),
        "error should name the colliding function and suggest no_shortcut, got: {msg}"
    );
}

/// `s7(no_shortcut)` resolves a would-be shortcut/static collision.
#[test]
fn s7_no_shortcut_resolves_collision() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            #[miniextendr(s7(no_shortcut))]
            pub fn value(&self) -> i32 { unimplemented!() }
            #[miniextendr(s7(r_name = "value"))]
            pub fn make() -> i32 { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::S7, item_impl);
    check_s7_shortcut_collisions(&parsed).expect("no_shortcut should resolve the collision");
}

/// Non-S7 class systems never collide on shortcut names (no shortcuts emitted).
#[test]
fn s7_shortcut_collision_check_ignores_other_class_systems() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn value(&self) -> i32 { unimplemented!() }
            #[miniextendr(env(r_name = "value"))]
            pub fn make() -> i32 { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::Env, item_impl);
    check_s7_shortcut_collisions(&parsed).expect("non-S7 systems are exempt");
}
// endregion

// region: S7 operator generics (#1475)

/// Parse `impl Foo { <attr> pub fn operator(&self, i: i32) -> i32 }` under S7.
fn parse_s7_operator(attr: proc_macro2::TokenStream) -> ParsedImpl {
    parse_impl(
        ClassSystem::S7,
        syn::parse_quote! {
            impl Foo {
                #attr
                pub fn operator(&self, i: i32) -> i32 { i }
            }
        },
    )
}

/// A base operator (`[`, `[[`, `$`) always exists, so a method on it attaches
/// straight to base's generic under a backtick-quoted symbol: nothing is
/// defined, exported or documented as a package generic, whether the operator
/// is spelled `r_name` or `s7(generic = ...)` (bare or `base::`-qualified).
#[test]
fn s7_base_operator_methods_attach_to_the_base_generic() {
    for generic in ["[", "[[", "$"] {
        let qualified = format!("base::{generic}");
        for attr in [
            quote::quote!(#[miniextendr(r_name = #generic)]),
            quote::quote!(#[miniextendr(s7(generic = #generic))]),
            quote::quote!(#[miniextendr(s7(generic = #qualified))]),
        ] {
            let wrapper = generate_s7_r_wrapper(&parse_s7_operator(attr));
            // The method block sits right above `S7::method(...)`, so it opts
            // out of the `\usage` roxygen2 would derive from it.
            assert!(
                wrapper.contains(&format!(
                    "#' @usage NULL\nS7::`method<-`(`{generic}`, Foo, value = function(x, i, ...) {{"
                )),
                "{wrapper}"
            );
            for absent in [
                "@rawNamespace",
                ".__MX_GENERIC_DOC__",
                "base::exists(",
                "S7::new_generic(",
                "new_external_generic",
            ] {
                assert!(
                    !wrapper.contains(absent),
                    "unexpected `{absent}`:\n{wrapper}"
                );
            }
        }
    }
}

/// An operator R name emits no `Foo_[[` fast-path shortcut (that name is not
/// syntactic R); `s7(generic = ...)` on an ordinary Rust name keeps the
/// `Foo_<rust name>` shortcut.
#[test]
fn s7_operator_r_names_skip_the_shortcut() {
    for generic in ["[", "[[", "$", "%custom%"] {
        let wrapper = generate_s7_r_wrapper(&parse_s7_operator(
            quote::quote!(#[miniextendr(r_name = #generic)]),
        ));
        assert!(
            !wrapper.contains(&format!("Foo_{generic}")),
            "no shortcut for an operator name:\n{wrapper}"
        );
        assert!(!wrapper.contains("Fast-path shortcut"), "{wrapper}");

        let wrapper = generate_s7_r_wrapper(&parse_s7_operator(
            quote::quote!(#[miniextendr(s7(generic = #generic))]),
        ));
        for expected in [
            "Foo_operator <- function(.mx_self, i, ...) {",
            "#' @export Foo_operator",
        ] {
            assert!(
                wrapper.contains(expected),
                "missing `{expected}`:\n{wrapper}"
            );
        }
    }
}

#[test]
fn s7_methods_without_shortcuts_keep_authored_params_in_details() {
    for attr in [
        quote::quote!(#[miniextendr(r_name = "[[")]),
        quote::quote!(#[miniextendr(r_name = "%custom%")]),
        quote::quote!(#[miniextendr(s7(no_shortcut))]),
    ] {
        let parsed = parse_s7_operator(quote::quote! {
            /// @param i A single position.
            #attr
        });
        let wrapper = generate_s7_r_wrapper(&parsed);
        assert!(wrapper.contains(r"#' @details \code{"), "{wrapper}");
        assert!(
            wrapper.contains(r"\item{\code{i}}{A single position.}"),
            "{wrapper}"
        );
        assert_eq!(wrapper.matches("A single position.").count(), 1);
        assert!(!wrapper.contains("@param i "), "{wrapper}");
    }
}

/// A package-local operator (`%custom%`) is the package's own generic under
/// either spelling: defined under a backtick-quoted symbol and exported as a
/// quoted NAMESPACE string.
#[test]
fn s7_custom_operator_generics_are_quoted_and_exported() {
    for attr in [
        quote::quote!(#[miniextendr(r_name = "%custom%")]),
        quote::quote!(#[miniextendr(s7(generic = "%custom%"))]),
    ] {
        let wrapper = generate_s7_r_wrapper(&parse_s7_operator(attr));
        for expected in [
            "#' @evalNamespace if (base::exists(\"%custom%\", inherits = FALSE)) \"export(\\\"%custom%\\\")\" else base::character()",
            "if (!base::exists(\"%custom%\", mode = \"function\")) {",
            "  `%custom%` <- S7::new_generic(\"%custom%\", \"x\", function(x, ...) S7::S7_dispatch())",
            "  `%custom%` <- local({",
            "    .mx_masked <- base::get(\"%custom%\", mode = \"function\")",
            "S7::`method<-`(`%custom%`, Foo, value = function(x, i, ...) {",
        ] {
            assert!(
                wrapper.contains(expected),
                "missing `{expected}`:\n{wrapper}"
            );
        }
    }
}

/// A static method's R name is its only access path, so an operator `r_name`
/// keeps the function and quotes its definition in every class system.
#[test]
fn operator_r_names_quote_static_and_member_definitions() {
    let item = || -> syn::ItemImpl {
        syn::parse_quote! {
            impl Foo {
                #[miniextendr(r_name = "[[")]
                pub fn at(i: i32) -> i32 { i }
            }
        }
    };
    for (class_system, definition) in [
        (ClassSystem::S7, "`Foo_[[` <- function(i) {"),
        (ClassSystem::S4, "`Foo_[[` <- function(i) {"),
        (ClassSystem::S3, "`foo_[[` <- function(i) {"),
        (ClassSystem::Env, "Foo$`[[` <- function(i) {"),
        (ClassSystem::R6, "Foo$`[[` <- function(i) {"),
    ] {
        let parsed = parse_impl(class_system, item());
        let wrapper = match class_system {
            ClassSystem::S7 => generate_s7_r_wrapper(&parsed),
            ClassSystem::S4 => generate_s4_r_wrapper(&parsed),
            ClassSystem::S3 => generate_s3_r_wrapper(&parsed),
            ClassSystem::Env => generate_env_r_wrapper(&parsed),
            _ => generate_r6_r_wrapper(&parsed),
        };
        assert!(wrapper.contains(definition), "{class_system:?}:\n{wrapper}");
    }

    let mut vctrs_attrs = default_impl_attrs(ClassSystem::Vctrs);
    vctrs_attrs.vctrs_attrs.base = Some("double".to_string());
    let parsed = ParsedImpl::parse(
        vctrs_attrs,
        syn::parse_quote! {
            impl Foo {
                pub fn new(x: Vec<f64>) -> Vec<f64> { x }
                #[miniextendr(r_name = "[[")]
                pub fn at(i: i32) -> i32 { i }
            }
        },
    )
    .expect("vctrs impl parses");
    let wrapper = generate_vctrs_r_wrapper(&parsed);
    assert!(wrapper.contains("`foo_[[` <- function(i) {"), "{wrapper}");

    // An R6 private member is named by a string; an env-class `$` member is
    // an R symbol.
    let wrapper = generate_r6_r_wrapper(&parse_impl(
        ClassSystem::R6,
        syn::parse_quote! {
            impl Foo {
                #[miniextendr(r6(private, r_name = "%custom%"))]
                pub fn secret(&self) -> i32 { 1 }
            }
        },
    ));
    assert!(
        wrapper.contains("Foo$set(\"private\", \"%custom%\", function() {"),
        "{wrapper}"
    );
    let wrapper = generate_env_r_wrapper(&parse_impl(
        ClassSystem::Env,
        syn::parse_quote! {
            impl Foo {
                #[miniextendr(r_name = "[[")]
                pub fn at(&self, i: i32) -> i32 { i }
            }
        },
    ));
    assert!(wrapper.contains("Foo$`[[` <- function(i) {"), "{wrapper}");
}

/// The shortcut's \usage is the only place an S7 method's formals are
/// documented, so its block carries the method's `@param` tags (and none of
/// its prose, which the generic block already renders on the class page).
#[test]
fn s7_shortcut_docs_carry_the_method_param_tags() {
    let parsed = parse_impl(
        ClassSystem::S7,
        syn::parse_quote! {
            impl Foo {
                /// Values at positions.
                /// @param i Integer positions to keep.
                #[miniextendr(s7(generic = "["))]
                pub fn subset(&self, i: Vec<i32>, n: i32) -> Vec<f64> { unimplemented!() }
            }
        },
    );
    let wrapper = generate_s7_r_wrapper(&parsed);
    let shortcut_block = wrapper
        .split("#' Fast-path shortcut for the `subset` S7 method on `Foo`.")
        .nth(1)
        .and_then(|rest| rest.split("Foo_subset <- function(").next())
        .expect("shortcut block");
    assert!(
        shortcut_block.contains("#' @param i Integer positions to keep."),
        "{shortcut_block}"
    );
    assert!(
        !shortcut_block.contains("@param i (undocumented)"),
        "{shortcut_block}"
    );
    // Formals the method did not document still get a placeholder.
    assert!(
        shortcut_block.contains("#' @param n (undocumented)"),
        "{shortcut_block}"
    );
    assert!(
        !shortcut_block.contains("Values at positions."),
        "{shortcut_block}"
    );
    // The S7 method block itself stays free of @param (no \usage there).
    let method_block = wrapper
        .split("#' @name Foo-[")
        .nth(1)
        .and_then(|rest| rest.split("S7::`method<-`(`[`, Foo,").next())
        .expect("method block");
    assert!(!method_block.contains("@param"), "{method_block}");
}

/// The shortcut follows its method's page tags (#2068) but not a `@noRd`:
/// it is exported with the class, so a shortcut without a page would be an
/// undocumented code object in R CMD check.
#[test]
fn s7_shortcut_of_a_no_rd_method_keeps_its_page() {
    let parsed = parse_impl(
        ClassSystem::S7,
        syn::parse_quote! {
            impl Foo {
                pub fn new() -> Self { unimplemented!() }
                /// @noRd
                pub fn hidden(&self) -> i32 { unimplemented!() }
            }
        },
    );
    let wrapper = generate_s7_r_wrapper(&parsed);
    let shortcut_block = wrapper
        .split("#' Fast-path shortcut for the `hidden` S7 method on `Foo`.")
        .nth(1)
        .and_then(|rest| rest.split("Foo_hidden <- function(").next())
        .expect("shortcut block");
    assert!(!shortcut_block.contains("@noRd"), "{shortcut_block}");
    assert!(
        shortcut_block.contains("#' @rdname Foo"),
        "{shortcut_block}"
    );
    assert!(
        shortcut_block.contains("#' @export Foo_hidden"),
        "{shortcut_block}"
    );
}

/// Syntactic names keep the bare spelling (no churn in ordinary wrappers).
#[test]
fn s7_syntactic_names_stay_bare() {
    let wrapper = generate_s7_r_wrapper(&parse_s7_operator(
        quote::quote!(#[miniextendr(r_name = "at")]),
    ));
    for expected in [
        "#' @evalNamespace if (base::exists(\"at\", inherits = FALSE)) \"export(at)\" else base::character()",
        "  at <- S7::new_generic(\"at\", \"x\", function(x, ...) S7::S7_dispatch())",
        "S7::`method<-`(at, Foo, value = function(x, i, ...) {",
        "Foo_at <- function(.mx_self, i, ...) {",
    ] {
        assert!(
            wrapper.contains(expected),
            "missing `{expected}`:\n{wrapper}"
        );
    }
    // The package's own generic keeps its binding.
    assert!(!wrapper.contains("base::rm("), "{wrapper}");
}

/// A registration on a base operator leaves its S3 method table in base (#1853).
#[test]
fn s7_base_operator_method_leaves_no_namespace_binding() {
    for (attr, op) in [
        (quote::quote!(#[miniextendr(r_name = "[[")]), "[["),
        (quote::quote!(#[miniextendr(s7(generic = "["))]), "["),
        (quote::quote!(#[miniextendr(s7(generic = "base::$"))]), "$"),
    ] {
        let wrapper = generate_s7_r_wrapper(&parse_s7_operator(attr));
        assert!(
            wrapper.contains(&format!("S7::`method<-`(`{op}`, Foo, value = function(")),
            "{wrapper}"
        );
        assert!(!wrapper.contains(&format!("`{op}` <-")), "{wrapper}");
    }
}

/// An instance `r_name = "[["` emits no shortcut, so it cannot collide with a
/// static method that owns `Foo_[[`.
#[test]
fn s7_operator_instance_method_does_not_collide_with_static() {
    let parsed = parse_impl(
        ClassSystem::S7,
        syn::parse_quote! {
            impl Foo {
                #[miniextendr(r_name = "[[")]
                pub fn at(&self, i: i32) -> i32 { i }
                #[miniextendr(r_name = "[[")]
                pub fn make(i: i32) -> i32 { i }
            }
        },
    );
    check_s7_shortcut_collisions(&parsed).expect("no shortcut for `[[`, so no collision");
}

/// Parse an S7 impl whose single instance method takes `params` and carries
/// `attr`, for the dispatch-validation tests.
fn parse_s7_method(attr: proc_macro2::TokenStream, params: proc_macro2::TokenStream) -> ParsedImpl {
    parse_impl(
        ClassSystem::S7,
        syn::parse_quote! {
            impl Money {
                #attr
                pub fn op(&self, #params) -> i32 { 0 }
            }
        },
    )
}

/// The `Ops` operators and `%*%` get a two-class `(e1, e2)` / `(x, y)` method on
/// base's generic: the receiver takes the left operand's name, the Rust
/// operand parameter is the right one, and nothing is defined or exported.
/// The method has no `...`: S7 1.0 defines these generics without it and
/// refuses a method whose formals are not exactly the pair. The shortcut, a
/// plain function, keeps its `...`.
#[test]
fn s7_ops_operator_methods_dispatch_on_both_operands() {
    for op in [
        "+", "-", "*", "/", "^", "%%", "%/%", "==", "!=", "<", "<=", ">=", ">", "&", "|",
    ] {
        for attr in [
            quote::quote!(#[miniextendr(r_name = #op)]),
            quote::quote!(#[miniextendr(s7(generic = #op))]),
            quote::quote!(#[miniextendr(s7(generic = #op, dispatch = "e1, e2"))]),
        ] {
            let parsed = parse_s7_method(attr, quote::quote!(e2: f64));
            check_s7_dispatch(&parsed).expect("an `e2` operand is accepted");
            let wrapper = generate_s7_r_wrapper(&parsed);
            let symbol = format!("`{op}`");
            for expected in [
                format!(
                    "#' @usage NULL\nS7::`method<-`({symbol}, list(Money, S7::class_any), value = function(e1, e2) {{"
                ),
                "e1@.ptr, e2)".to_string(),
            ] {
                assert!(
                    wrapper.contains(&expected),
                    "missing `{expected}`:\n{wrapper}"
                );
            }
            for absent in ["@evalNamespace", ".__MX_GENERIC_DOC__", "S7::new_generic("] {
                assert!(
                    !wrapper.contains(absent),
                    "unexpected `{absent}`:\n{wrapper}"
                );
            }
        }
    }

    let parsed = parse_s7_method(
        quote::quote!(#[miniextendr(s7(generic = "%*%"))]),
        quote::quote!(y: f64),
    );
    check_s7_dispatch(&parsed).expect("a `y` operand is accepted for `%*%`");
    let wrapper = generate_s7_r_wrapper(&parsed);
    assert!(
        wrapper
            .contains("S7::`method<-`(`%*%`, list(Money, S7::class_any), value = function(x, y) {"),
        "{wrapper}"
    );
    // The Rust name keeps its shortcut with a dotted receiver.
    assert!(
        wrapper.contains("Money_op <- function(.mx_self, y, ...) {"),
        "{wrapper}"
    );
}

/// S7 dispatches unary signs on the binary generic's missing second
/// argument. The wrapper must never force or forward that argument.
#[test]
fn s7_unary_operator_methods_take_only_the_receiver() {
    for (op, dispatch, signature) in [
        ("!", "e1", "Money"),
        ("+", "e1, e2", "list(Money, S7::class_missing)"),
        ("-", "e1, e2", "list(Money, S7::class_missing)"),
    ] {
        let base = format!("base::{op}");
        for (attr, shortcut) in [
            (quote::quote!(#[miniextendr(r_name = #op)]), false),
            (quote::quote!(#[miniextendr(s7(generic = #op))]), true),
            (
                quote::quote!(#[miniextendr(s7(generic = #base, dispatch = #dispatch))]),
                true,
            ),
        ] {
            let parsed = parse_s7_method(attr, quote::quote!());
            check_s7_dispatch(&parsed).expect("a receiver alone is accepted");
            let wrapper = generate_s7_r_wrapper(&parsed);
            let registration =
                format!("S7::`method<-`(`{op}`, {signature}, value = function({dispatch}) {{");
            let body = wrapper
                .split_once(&registration)
                .unwrap_or_else(|| panic!("missing `{registration}` in {wrapper}"))
                .1
                .split_once("\n})")
                .unwrap()
                .0;
            assert!(body.contains("e1@.ptr)"), "{body}");
            assert!(!body.contains("e2"), "{body}");
            assert_eq!(
                wrapper.contains("Money_op <- function(.mx_self, ...)"),
                shortcut,
                "{wrapper}"
            );
            for absent in ["@evalNamespace", ".__MX_GENERIC_DOC__", "S7::new_generic("] {
                assert!(!wrapper.contains(absent), "{wrapper}");
            }
        }
    }
}

/// Hidden arguments are still passed to Rust and do not supply an R operand.
#[test]
fn s7_unary_sign_with_nargs() {
    let parsed = parse_s7_method(
        quote::quote!(#[miniextendr(r_name = "-")]),
        quote::quote!(n: miniextendr_api::NArgs),
    );
    check_s7_dispatch(&parsed).unwrap();
    let wrapper = generate_s7_r_wrapper(&parsed);
    assert!(
        wrapper.contains("list(Money, S7::class_missing), value = function(e1, e2)"),
        "{wrapper}"
    );
    assert!(wrapper.contains("e1@.ptr, nargs())"), "{wrapper}");
}

#[test]
fn s7_unary_and_binary_signs_have_distinct_member_names() {
    for op in ["+", "-"] {
        let parsed = parse_impl(
            ClassSystem::S7,
            syn::parse_quote! {
                impl Money {
                    #[miniextendr(r_name = #op)]
                    pub fn unary(&self) -> i32 { 0 }
                    #[miniextendr(r_name = #op)]
                    pub fn binary(&self, e2: i32) -> i32 { e2 }
                }
            },
        );
        check_s7_dispatch(&parsed).unwrap();
        check_s7_shortcut_collisions(&parsed).unwrap();
        let both = generate_s7_class(&parsed);
        for (params, rhs) in [
            (quote::quote!(), "class_missing"),
            (quote::quote!(e2: i32), "class_any"),
        ] {
            let other = generate_s7_class(&parse_s7_method(
                quote::quote!(#[miniextendr(s7(generic = #op))]),
                params,
            ));
            // A second block implementing the same arity still collides.
            assert_eq!(
                shared_member_names(&both, &other),
                [format!(
                    "the S7 method of `{op}` for `list(Money, S7::{rhs})`"
                )]
            );
        }
    }
}

/// A void `&mut self` operator method hands back its receiver, which is named
/// after the first dispatch argument.
#[test]
fn s7_dispatch_receiver_is_the_chain_value() {
    let parsed = parse_impl(
        ClassSystem::S7,
        syn::parse_quote! {
            impl Money {
                #[miniextendr(s7(generic = "+"))]
                pub fn bump(&mut self, e2: f64) {}
            }
        },
    );
    let wrapper = generate_s7_r_wrapper(&parsed);
    let method = wrapper
        .split("S7::`method<-`(`+`, list(Money, S7::class_any), value = function(e1, e2) {")
        .nth(1)
        .and_then(|rest| rest.split("\n})\n").next())
        .expect("method body");
    assert!(method.contains("e1"), "{method}");
    assert!(!method.contains("invisible(x)"), "{method}");
}

/// Operator methods S7 cannot register stay a compile error, each naming the
/// fix: an operand on `!`, R's `...`, a wrongly named or missing operand, a
/// second operand, a conflicting `dispatch` and `fallback`.
#[test]
fn s7_ops_operator_misuse_is_a_compile_error() {
    let err = |attr: proc_macro2::TokenStream, params: proc_macro2::TokenStream| {
        check_s7_dispatch(&parse_s7_method(attr, params))
            .expect_err("must be rejected")
            .to_string()
    };

    let msg = err(
        quote::quote!(#[miniextendr(r_name = "!")]),
        quote::quote!(e2: f64),
    );
    assert!(msg.contains("S7's `!` generic is unary"), "{msg}");

    // Ops / `%*%` generics have no `...`, so neither can the method.
    for (attr, params, op) in [
        (
            quote::quote!(#[miniextendr(s7(generic = "+"))]),
            quote::quote!(e2: f64, _dots: &miniextendr_api::Dots),
            "S7's `+` generic is `function(e1, e2)`, without `...`",
        ),
        (
            quote::quote!(#[miniextendr(s7(generic = "%*%"))]),
            quote::quote!(y: f64, _dots: &miniextendr_api::Dots),
            "S7's `%*%` generic is `function(x, y)`, without `...`",
        ),
    ] {
        let msg = err(attr, params);
        assert!(
            msg.contains(op) && msg.contains("cannot take R's `...`"),
            "{msg}"
        );
    }

    let msg = err(
        quote::quote!(#[miniextendr(r_name = "+")]),
        quote::quote!(other: f64),
    );
    assert!(
        msg.contains("the right operand of `op` must be named `e2`")
            && msg.contains("Rename the parameter `other` to `e2`"),
        "{msg}"
    );

    let msg = err(
        quote::quote!(#[miniextendr(s7(generic = "%*%"))]),
        quote::quote!(e2: f64),
    );
    assert!(msg.contains("must be named `y`"), "{msg}");

    let msg = err(
        quote::quote!(#[miniextendr(r_name = "==")]),
        quote::quote!(e2: f64, tolerance: f64),
    );
    assert!(
        msg.contains("takes exactly one parameter besides the receiver")
            && msg.contains("`e2`, `tolerance`"),
        "{msg}"
    );

    for op in [
        "*", "/", "^", "%%", "%/%", "==", "!=", "<", "<=", ">=", ">", "&", "|", "%*%",
    ] {
        let msg = err(quote::quote!(#[miniextendr(r_name = #op)]), quote::quote!());
        assert!(
            msg.contains("has no parameters besides the receiver"),
            "{msg}"
        );
    }

    for (op, wrong) in [("!", "e1, e2"), ("+", "e1"), ("-", "e1")] {
        let msg = err(
            quote::quote!(#[miniextendr(s7(generic = #op, dispatch = #wrong))]),
            quote::quote!(),
        );
        assert!(msg.contains(&format!("S7 dispatches `{op}`")), "{msg}");
        let msg = err(
            quote::quote!(#[miniextendr(s7(generic = #op, fallback))]),
            quote::quote!(),
        );
        assert!(msg.contains("`s7(fallback)` cannot be combined"), "{msg}");
        let parsed = parse_s7_method(
            quote::quote!(#[miniextendr(r_name = #op, dots = empty)]),
            quote::quote!(),
        );
        check_dots_policies(&parsed).expect_err("no dispatch dots on unary operators");
    }

    let msg = err(
        quote::quote!(#[miniextendr(s7(generic = "+", dispatch = "x, y"))]),
        quote::quote!(y: f64),
    );
    assert!(msg.contains("S7 dispatches `+` on `e1` and `e2`"), "{msg}");

    let msg = err(
        quote::quote!(#[miniextendr(s7(fallback, r_name = "<"))]),
        quote::quote!(e2: f64),
    );
    assert!(
        msg.contains("`s7(fallback)` cannot be combined with the `<` operator"),
        "{msg}"
    );

    let msg = err(
        quote::quote!(#[miniextendr(s7(generic = "[[", dispatch = "x, i"))]),
        quote::quote!(i: i32),
    );
    assert!(msg.contains("on its first argument only"), "{msg}");

    // Static methods (plain functions) and other class systems are unaffected.
    let statics = parse_impl(
        ClassSystem::S7,
        syn::parse_quote! {
            impl Money {
                #[miniextendr(r_name = "+")]
                pub fn plus(i: i32) -> i32 { i }
            }
        },
    );
    check_s7_dispatch(&statics).expect("static methods are plain functions");
    let s3 = parse_impl(
        ClassSystem::S3,
        syn::parse_quote! {
            impl Money {
                #[miniextendr(r_name = "+")]
                pub fn plus(&self, i: i32) -> i32 { i }
            }
        },
    );
    check_s7_dispatch(&s3).expect("non-S7 systems are exempt");
}

/// `s7(dispatch = "...")` is name-based: the first name is the receiver and
/// the rest must be the method's leading parameters, in order, without
/// defaults; `no_dots` needs every formal to be a dispatch argument.
#[test]
fn s7_dispatch_names_are_validated() {
    let err = |spec: &str, params: proc_macro2::TokenStream| {
        check_s7_dispatch(&parse_s7_method(
            quote::quote!(#[miniextendr(s7(dispatch = #spec))]),
            params,
        ))
        .expect_err("must be rejected")
        .to_string()
    };
    let ok = |spec: &str, params: proc_macro2::TokenStream| {
        check_s7_dispatch(&parse_s7_method(
            quote::quote!(#[miniextendr(s7(dispatch = #spec))]),
            params,
        ))
        .expect("accepted");
    };

    ok("x, other", quote::quote!(other: i32));
    ok("x, other", quote::quote!(other: i32, sep: String));
    ok("obj", quote::quote!(n: i32));
    ok("a, b, c", quote::quote!(b: i32, c: i32));

    let msg = err("x, y", quote::quote!(other: i32));
    assert!(
        msg.contains("dispatch argument `y` must be parameter 1 of the method, found `other`"),
        "{msg}"
    );
    let msg = err("x, other, more", quote::quote!(other: i32));
    assert!(
        msg.contains("dispatch argument `more` must be parameter 2"),
        "{msg}"
    );
    let msg = err("x, sep", quote::quote!(other: i32, sep: String));
    assert!(msg.contains("found `other`"), "{msg}");
    let msg = err("other, other", quote::quote!(other: i32));
    assert!(msg.contains("names `other` twice"), "{msg}");
    // The receiver named like a parameter is `check_method_formals`' job.
    let msg = check_method_formals(&parse_s7_method(
        quote::quote!(#[miniextendr(s7(dispatch = "other"))]),
        quote::quote!(other: i32),
    ))
    .expect_err("receiver named like a parameter")
    .to_string();
    assert!(
        msg.contains("parameter `other` becomes the R argument `other`, which is the receiver"),
        "{msg}"
    );
    let msg = err("x, ...", quote::quote!(other: i32));
    assert!(
        msg.contains("`...` is not a syntactic R argument name"),
        "{msg}"
    );
    let msg = err("x,", quote::quote!(other: i32));
    assert!(msg.contains("is not a syntactic R argument name"), "{msg}");

    let parsed = parse_impl(
        ClassSystem::S7,
        syn::parse_quote! {
            impl Money {
                #[miniextendr(s7(dispatch = "x, other"), defaults(other = "1L"))]
                pub fn op(&self, other: i32) -> i32 { 0 }
            }
        },
    );
    let msg = check_s7_dispatch(&parsed).expect_err("default").to_string();
    assert!(
        msg.contains("`other` has a default value (`other = 1L`)"),
        "{msg}"
    );

    let parsed = parse_s7_method(
        quote::quote!(#[miniextendr(s7(dispatch = "x, other", no_dots))]),
        quote::quote!(other: i32, sep: String),
    );
    let msg = check_s7_dispatch(&parsed)
        .expect_err("no_dots extra")
        .to_string();
    assert!(msg.contains("but `sep` is not one"), "{msg}");
    check_s7_dispatch(&parse_s7_method(
        quote::quote!(#[miniextendr(s7(dispatch = "x, other", no_dots))]),
        quote::quote!(other: i32),
    ))
    .expect("every formal is a dispatch argument");
}
// endregion

// region: Several impl blocks of one type (#1776)

/// The impl blocks of one type need no names: their C wrappers are named by
/// the type and the method, and the wrapper writer merges the blocks. The old
/// `label = "..."` option is an unknown key.
#[test]
fn impl_label_option_is_an_unknown_key() {
    let err = syn::parse_str::<ImplAttrs>(r#"env, label = "core""#).unwrap_err();
    assert!(
        err.to_string()
            .starts_with("unknown impl block option `label`"),
        "{err}"
    );
}

/// The member names two blocks of one type bind under one R name: the wrapper
/// writer refuses the second block when they meet (#1776), so both blocks
/// must spell the name alike, whichever path (constructor, static, instance
/// method) emits it.
fn shared_member_names(first: &ClassWrapper, second: &ClassWrapper) -> Vec<String> {
    first
        .member_names
        .iter()
        .filter(|name| second.member_names.contains(name))
        .cloned()
        .collect()
}

/// The private lambdas raise a tagged condition from the Rust side instead of
/// dropping it: a failed finalizer is reported, never silent (#1675).
#[test]
fn r6_finalizer_raises_a_rust_condition() {
    let parsed = parse_impl(
        ClassSystem::R6,
        syn::parse_quote! {
            impl Counter {
                pub fn new() -> Self { unimplemented!() }
                #[miniextendr(r6(finalize))]
                pub fn close(&mut self) {}
            }
        },
    );
    let wrapper = generate_r6_class(&parsed).render();
    assert!(
        wrapper.contains(
            "Counter$set(\"private\", \"finalize\", function() { .val <- \
             .Call(C_miniextendr_macros_Counter__close, .call = NULL, private$.ptr); \
             if (inherits(.val, \"rust_condition_value\") && .miniextendr_marked(.val)) \
             return(.miniextendr_raise_condition(.val, NULL)); invisible(NULL) })"
        ),
        "{wrapper}"
    );
}

/// The `deep_clone` handler is the private `deep_clone` member only, like the
/// finalizer: not also a public method.
#[test]
fn r6_deep_clone_is_not_a_public_method() {
    let parsed = parse_impl(
        ClassSystem::R6,
        syn::parse_quote! {
            impl Counter {
                #[miniextendr(r6(deep_clone))]
                pub fn clone_field(&self, name: &str, value: SEXP) -> SEXP { value }
            }
        },
    );
    let class = generate_r6_class(&parsed);
    let wrapper = class.render();
    assert!(
        wrapper.contains(
            "Counter$set(\"private\", \"deep_clone\", function(name, value) { .val <- \
             .Call(C_miniextendr_macros_Counter__clone_field, .call = NULL, private$.ptr, name, value); \
             if (inherits(.val, \"rust_condition_value\")) .miniextendr_value(.val, NULL) else .val })"
        ),
        "{wrapper}"
    );
    assert!(
        !wrapper.contains("\"public\", \"clone_field\""),
        "{wrapper}"
    );
    assert_eq!(class.member_names, ["the R6 member `deep_clone`"]);
}

/// An impl block's doc comment is its `class_docs`, which the wrapper writer
/// puts at the docs marker of the class's roxygen block with every other
/// block's (#1776): documenting a second block is not defining the class.
#[test]
fn impl_docs_are_class_docs_in_every_class_system() {
    let vctrs_attrs = || VctrsAttrs {
        kind: VctrsKind::Vctr,
        base: Some("double".to_string()),
        inherit_base_type: None,
        ptype: None,
        abbr: None,
    };
    for system in [
        ClassSystem::Env,
        ClassSystem::R6,
        ClassSystem::S3,
        ClassSystem::S4,
        ClassSystem::S7,
        ClassSystem::Vctrs,
    ] {
        let parse = |code: syn::ItemImpl| match system {
            ClassSystem::Vctrs => parse_impl_vctrs(vctrs_attrs(), code),
            _ => parse_impl(system, code),
        };
        let documented = parse(syn::parse_quote! {
            /// More counter functions.
            /// @concept counting
            impl Counter {
                pub fn origin() -> i32 { 0 }
            }
        });
        assert!(documented.class_definitions().is_empty(), "{system:?}");
        let generate = match system {
            ClassSystem::Env => generate_env_class,
            ClassSystem::R6 => generate_r6_class,
            ClassSystem::S3 => generate_s3_class,
            ClassSystem::S4 => generate_s4_class,
            ClassSystem::S7 => generate_s7_class,
            ClassSystem::Vctrs => generate_vctrs_class,
        };
        assert_eq!(
            generate(&documented).class_docs,
            [
                "#' @description More counter functions.",
                "#' @concept counting"
            ],
            "{system:?}"
        );

        // A vctrs constructor returns the vector payload.
        let ctor: syn::ItemImpl = if system == ClassSystem::Vctrs {
            syn::parse_quote! {
                /// Counters.
                /// @family counters
                impl Counter {
                    pub fn new(x: f64) -> Vec<f64> { unimplemented!() }
                }
            }
        } else {
            syn::parse_quote! {
                /// Counters.
                /// @family counters
                impl Counter {
                    pub fn new() -> Self { unimplemented!() }
                }
            }
        };
        let class = generate(&parse(ctor));
        assert_eq!(
            class.class_docs,
            ["#' @description Counters.", "#' @family counters"],
            "{system:?}"
        );
        assert_eq!(
            class
                .head
                .iter()
                .filter(|l| *l == CLASS_DOCS_MARKER)
                .count(),
            1,
            "{system:?}"
        );
        assert!(
            class
                .head
                .iter()
                .any(|l| l.starts_with(CLASS_DEFAULT_PREFIX) && l.contains("#' @title ")),
            "{system:?}: {:#?}",
            class.head
        );
        assert!(
            class
                .render()
                .contains("#' @description Counters.\n#' @family counters\n"),
            "{system:?}"
        );
    }
}

#[test]
fn member_names_match_across_impl_blocks() {
    // Env, with a class override: the constructor binds `RCounter$new`, and so
    // does a static renamed to `new` in a block without a constructor.
    let ctor = parse_impl_with_class_name(
        ClassSystem::Env,
        "RCounter",
        syn::parse_quote! {
            impl Counter {
                pub fn new() -> Self { unimplemented!() }
            }
        },
    );
    let renamed_static = parse_impl_with_class_name(
        ClassSystem::Env,
        "RCounter",
        syn::parse_quote! {
            impl Counter {
                #[miniextendr(r_name = "new")]
                pub fn make() -> i32 { 0 }
            }
        },
    );
    assert_eq!(
        shared_member_names(
            &generate_env_class(&ctor),
            &generate_env_class(&renamed_static)
        ),
        ["`RCounter$new`"]
    );

    // R6: an instance method and one renamed to its name.
    let value = parse_impl(
        ClassSystem::R6,
        syn::parse_quote! {
            impl Counter {
                pub fn value(&self) -> i32 { 0 }
            }
        },
    );
    let renamed = parse_impl(
        ClassSystem::R6,
        syn::parse_quote! {
            impl Counter {
                #[miniextendr(r_name = "value")]
                pub fn get(&self) -> i32 { 0 }
            }
        },
    );
    assert_eq!(
        shared_member_names(&generate_r6_class(&value), &generate_r6_class(&renamed)),
        ["the R6 member `value`"]
    );

    // S4: both methods dispatch through the generic `s4_x`.
    let x = parse_impl(
        ClassSystem::S4,
        syn::parse_quote! {
            impl Counter {
                pub fn x(&self) -> i32 { 0 }
            }
        },
    );
    let renamed = parse_impl(
        ClassSystem::S4,
        syn::parse_quote! {
            impl Counter {
                #[miniextendr(r_name = "x")]
                pub fn peek(&self) -> i32 { 0 }
            }
        },
    );
    assert_eq!(
        shared_member_names(&generate_s4_class(&x), &generate_s4_class(&renamed)),
        ["the S4 method of `s4_x` for `Counter`"]
    );
}
// endregion

// region: Parameter defaults tests

#[test]
fn parameter_defaults_in_r_wrapper() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new() -> Self { unimplemented!() }

            #[miniextendr(defaults(step = "1L", verbose = "FALSE"))]
            pub fn increment(&mut self, step: i32, verbose: bool) { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::Env, item_impl);
    let wrapper = generate_env_r_wrapper(&parsed);

    // R wrapper should include defaults
    assert!(wrapper.contains("Counter$increment <- function(step = 1L, verbose = FALSE)"));
}

#[test]
fn parameter_defaults_r6() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new() -> Self { unimplemented!() }

            #[miniextendr(defaults(n = "10L"))]
            pub fn add(&mut self, n: i32) -> i32 { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let wrapper = generate_r6_r_wrapper(&parsed);

    // R6 method should include default (now emitted as a `$set("public", ...)` block, #369)
    assert!(wrapper.contains("Counter$set(\"public\", \"add\", function(n = 10L)"));
}
// endregion

// region: Roxygen propagation tests

#[test]
fn roxygen_tags_propagate_to_wrapper() {
    // The roxygen system propagates explicit @tags (like @param, @return)
    // Plain doc comments are NOT automatically converted to @description
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            /// @param value Initial value
            /// @return The new Counter instance
            pub fn new(value: i32) -> Self { unimplemented!() }

            /// @return The counter value
            pub fn get(&self) -> i32 { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::Env, item_impl);
    let wrapper = generate_env_r_wrapper(&parsed);

    // For env-class, @param tags are converted to \describe blocks (avoids R CMD check warning)
    assert!(
        wrapper.contains("\\item{\\code{value}}{Initial value}"),
        "wrapper should contain param as \\describe item"
    );
    assert!(
        wrapper.contains("#' @return The counter value"),
        "wrapper should contain @return tag"
    );

    // Generated tags should be present
    assert!(wrapper.contains("#' @name Counter$new"));
    assert!(wrapper.contains("#' @name Counter$get"));
    assert!(wrapper.contains("#' @rdname Counter"));
    // `@source` is opt-in per crate (`source_tags = true`, #1552).
    assert!(!wrapper.contains("#' @source"));
    assert!(wrapper.contains("#' @export"));
}
// endregion

// region: Return strategy tests (method chaining, Self returns)

#[test]
fn returns_self_method_chains_in_env() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new() -> Self { unimplemented!() }
            pub fn increment(&mut self) -> Self { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::Env, item_impl);
    let wrapper = generate_env_r_wrapper(&parsed);

    // increment returns Self, so it should return self (the R object, not the .Call result)
    // The return strategy should handle this
    assert!(wrapper.contains("Counter$increment <- function()"));
}

#[test]
fn self_ref_builder_returns_object_in_s3() {
    // `&mut self -> &mut Self` builder methods must compose under R's native
    // pipe: the generated S3 free function takes the object first and returns
    // the (same) object, so chaining works.
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Builder {
            pub fn new() -> Self { unimplemented!() }
            pub fn set_width(&mut self, w: i32) -> &mut Self { unimplemented!() }
            pub fn finish(&self) -> String { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::S3, item_impl);
    let wrapper = generate_s3_r_wrapper(&parsed);

    // The builder step is a free function dispatching on `x` and returning `x`
    // (the same handle), not the raw `.Call()` result.
    assert!(wrapper.contains("set_width.Builder <- function(x, w, ...)"));
    let set_width_body = wrapper
        .split("set_width.Builder <- function(x, w, ...) {")
        .nth(1)
        .expect("set_width method body");
    let set_width_body = set_width_body.split('}').next().unwrap();
    assert!(
        set_width_body.lines().any(|l| l.trim() == "x"),
        "self-ref builder should return `x`, got:\n{set_width_body}"
    );
    // The terminal accessor returns the converted value directly.
    assert!(wrapper.contains("finish.Builder <- function(x, ...)"));
}

#[test]
fn self_ref_builder_uses_self_handle_return() {
    use crate::c_wrapper_builder::ReturnHandling;

    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Builder {
            pub fn set_width(&mut self, w: i32) -> &mut Self { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::S3, item_impl);
    let method = parsed
        .methods
        .iter()
        .find(|m| m.ident == "set_width")
        .unwrap();
    assert!(method.returns_self_ref());
    assert!(!method.returns_self());

    let tokens = crate::miniextendr_impl::generate_method_c_wrapper(&parsed, method)
        .unwrap()
        .0
        .to_string();
    // The C wrapper hands the same SEXP handle back (no clone / rewrap).
    assert!(tokens.contains("self_sexp"));

    // And the strategy resolves to ChainableMutation (returns the object).
    assert_eq!(
        crate::ReturnStrategy::for_method(method),
        crate::ReturnStrategy::ChainableMutation
    );
    // Sanity: SelfHandle exists and is distinct.
    let _ = ReturnHandling::SelfHandle;
}

/// Audit A4: a static returning `Result<Self, E>` (e.g. `from_r`) must wrap its
/// successful return exactly like a bare-`Self`-returning constructor (e.g.
/// `new`) — a usable class object, not a bare `ExternalPtr`. The C wrapper still
/// raises on `Err` via the normal `Result` error path.
#[test]
fn result_self_static_wraps_like_constructor() {
    use crate::c_wrapper_builder::ReturnHandling;

    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl SerdeRPoint {
            pub fn new(x: f64, y: f64) -> Self { unimplemented!() }
            pub fn from_r(sexp: SEXP) -> Result<Self, String> { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::Env, item_impl);
    let from_r = parsed.methods.iter().find(|m| m.ident == "from_r").unwrap();

    // Detected as a `Result<Self, E>` return, not a bare `Self` return.
    assert!(from_r.returns_result_self());
    assert!(!from_r.returns_self());

    // C-wrapper return handling wraps `Ok(Self)` in an ExternalPtr, distinct
    // from the plain `Result<T, E> -> IntoR` path.
    assert!(matches!(
        crate::c_wrapper_builder::detect_return_handling(&from_r.sig.output, None),
        ReturnHandling::ResultExternalPtr
    ));

    // R-side strategy matches the bare-Self constructor path.
    let new_method = parsed.methods.iter().find(|m| m.ident == "new").unwrap();
    assert_eq!(
        crate::ReturnStrategy::for_method(from_r),
        crate::ReturnStrategy::for_method(new_method)
    );
    assert_eq!(
        crate::ReturnStrategy::for_method(from_r),
        crate::ReturnStrategy::ReturnSelf
    );

    // The generated Env wrapper wraps the successful result in the class,
    // exactly like `$new()`.
    let wrapper = generate_env_r_wrapper(&parsed);
    let from_r_body = wrapper
        .split("SerdeRPoint$from_r <- function(sexp) {")
        .nth(1)
        .expect("from_r method body")
        .split("\n}")
        .next()
        .expect("from_r method body");
    assert!(
        from_r_body.contains("class(.val) <- \"SerdeRPoint\""),
        "from_r should wrap its successful return like a class constructor, got:\n{from_r_body}"
    );
}

/// #1164: a static returning `Option<Self>` (e.g. `try_find`) must wrap its
/// successful return exactly like a bare-`Self`-returning constructor (e.g.
/// `new`) — a usable class object, not a bare `ExternalPtr`. The C wrapper
/// returns `NULL` for `None` (`OptionExternalPtr`). Symmetric with the
/// `Result<Self, E>` case above (audit A4).
#[test]
fn option_self_static_wraps_like_constructor() {
    use crate::c_wrapper_builder::ReturnHandling;

    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl OptionLookup {
            pub fn new(id: i32) -> Self { unimplemented!() }
            pub fn try_find(id: i32) -> Option<Self> { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::Env, item_impl);
    let try_find = parsed
        .methods
        .iter()
        .find(|m| m.ident == "try_find")
        .unwrap();

    // Detected as an `Option<Self>` return, not a bare `Self` return.
    assert!(try_find.returns_option_self());
    assert!(!try_find.returns_self());
    assert!(!try_find.returns_result_self());

    // C-wrapper return handling wraps `Some(Self)` in an ExternalPtr, distinct
    // from the plain `Option<T> -> IntoR` unwrap path.
    assert!(matches!(
        crate::c_wrapper_builder::detect_return_handling(&try_find.sig.output, None),
        ReturnHandling::OptionExternalPtr
    ));

    // R-side strategy matches the bare-Self constructor path.
    let new_method = parsed.methods.iter().find(|m| m.ident == "new").unwrap();
    assert_eq!(
        crate::ReturnStrategy::for_method(try_find),
        crate::ReturnStrategy::for_method(new_method)
    );
    assert_eq!(
        crate::ReturnStrategy::for_method(try_find),
        crate::ReturnStrategy::ReturnSelf
    );

    // The generated Env wrapper wraps the successful result in the class,
    // exactly like `$new()`.
    let wrapper = generate_env_r_wrapper(&parsed);
    let try_find_body = wrapper
        .split("OptionLookup$try_find <- function(id) {")
        .nth(1)
        .expect("try_find method body")
        .split("\n}")
        .next()
        .expect("try_find method body");
    assert!(
        try_find_body.contains("class(.val) <- \"OptionLookup\""),
        "try_find should wrap its successful return like a class constructor, got:\n{try_find_body}"
    );
}

#[test]
fn other_class_return_strategy_detects_bare_capitalized_type_only() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Builder {
            pub fn build(&self) -> Board { unimplemented!() }
            pub fn label(&self) -> String { unimplemented!() }
            pub fn many(&self) -> Vec<Board> { unimplemented!() }
            pub fn count(&self) -> i32 { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let build = parsed.methods.iter().find(|m| m.ident == "build").unwrap();
    assert_eq!(build.return_class().unwrap().1.to_string(), "Board");
    assert_eq!(
        crate::ReturnStrategy::for_method(build),
        crate::ReturnStrategy::ReturnOtherClass
    );

    for name in ["label", "many", "count"] {
        let method = parsed.methods.iter().find(|m| m.ident == name).unwrap();
        assert!(
            !matches!(
                method.return_class(),
                Some((crate::ReturnStrategy::ReturnOtherClass, _))
            ),
            "{name} should not be treated as a scalar cross-class return"
        );
    }
    for name in ["label", "count"] {
        let method = parsed.methods.iter().find(|m| m.ident == name).unwrap();
        assert_eq!(
            crate::ReturnStrategy::for_method(method),
            crate::ReturnStrategy::Direct
        );
    }
    // `Vec<Board>` takes the list-shaped strategy (#1284), not the scalar one.
    let many = parsed.methods.iter().find(|m| m.ident == "many").unwrap();
    assert_eq!(
        crate::ReturnStrategy::for_method(many),
        crate::ReturnStrategy::ReturnOtherClassList { optional: false }
    );
}

#[test]
fn other_class_return_strategy_detects_option_and_result_containers() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Builder {
            pub fn maybe(&self) -> Option<Board> { unimplemented!() }
            pub fn checked(&self) -> Result<Board, String> { unimplemented!() }
            pub fn null_on_err(&self) -> Result<Board, ()> { unimplemented!() }
            pub fn maybe_self(&self) -> Option<Self> { unimplemented!() }
            pub fn maybe_scalar(&self) -> Option<i32> { unimplemented!() }
            pub fn many(&self) -> Vec<Board> { unimplemented!() }
            pub fn maybe_many(&self) -> Option<Vec<Board>> { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);

    for name in ["maybe", "checked"] {
        let method = parsed.methods.iter().find(|m| m.ident == name).unwrap();
        assert_eq!(
            method.return_class().unwrap().1.to_string(),
            "Board",
            "{name} should resolve the Ok/Some type argument as the cross-class target"
        );
        assert_eq!(
            crate::ReturnStrategy::for_method(method),
            crate::ReturnStrategy::ReturnOtherClass
        );
    }

    for name in [
        "null_on_err",
        "maybe_self",
        "maybe_scalar",
        "many",
        "maybe_many",
    ] {
        let method = parsed.methods.iter().find(|m| m.ident == name).unwrap();
        assert!(
            !matches!(
                method.return_class(),
                Some((crate::ReturnStrategy::ReturnOtherClass, _))
            ),
            "{name} should not be treated as a scalar cross-class return"
        );
    }

    // `Option<Self>` still takes the `ReturnSelf` strategy (checked before
    // class wrapping in `ReturnStrategy::for_method`).
    let maybe_self = parsed
        .methods
        .iter()
        .find(|m| m.ident == "maybe_self")
        .unwrap();
    assert_eq!(
        crate::ReturnStrategy::for_method(maybe_self),
        crate::ReturnStrategy::ReturnSelf
    );

    for name in ["null_on_err", "maybe_scalar"] {
        let method = parsed.methods.iter().find(|m| m.ident == name).unwrap();
        assert_eq!(
            crate::ReturnStrategy::for_method(method),
            crate::ReturnStrategy::Direct
        );
    }

    // `Vec<Board>` / `Option<Vec<Board>>` take the list-shaped strategy (#1284).
    for name in ["many", "maybe_many"] {
        let method = parsed.methods.iter().find(|m| m.ident == name).unwrap();
        assert_eq!(
            crate::ReturnStrategy::for_method(method),
            crate::ReturnStrategy::ReturnOtherClassList { optional: false }
        );
    }
}

#[test]
fn list_return_strategy_detects_vec_of_class_shapes() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Builder {
            pub fn many(&self) -> Vec<Board> { unimplemented!() }
            pub fn maybe_many(&self) -> Option<Vec<Board>> { unimplemented!() }
            pub fn checked_many(&self) -> Result<Vec<Board>, String> { unimplemented!() }
            pub fn null_on_err_many(&self) -> Result<Vec<Board>, ()> { unimplemented!() }
            pub fn many_handles(&self) -> Vec<ExternalPtr<Board>> { unimplemented!() }
            pub fn many_selves(&self) -> Vec<Self> { unimplemented!() }
            pub fn many_scalars(&self) -> Vec<i32> { unimplemented!() }
            pub fn many_strings(&self) -> Vec<String> { unimplemented!() }
            pub fn maybe_many_scalars(&self) -> Option<Vec<i32>> { unimplemented!() }
            pub fn many_options(&self) -> Vec<Option<Board>> { unimplemented!() }
            pub fn checked_options(&self) -> Result<Vec<Option<Board>>, String> { unimplemented!() }
            pub fn maybe_options(&self) -> Option<Vec<Option<ExternalPtr<Board>>>> { unimplemented!() }
            pub fn optional_selves(&self) -> Vec<std::option::Option<Self>> { unimplemented!() }
            pub fn optional_numbers(&self) -> Vec<Option<i32>> { unimplemented!() }
            pub fn nested_options(&self) -> Vec<Option<Option<Board>>> { unimplemented!() }
            pub fn null_on_err_options(&self) -> Result<Vec<Option<Board>>, ()> { unimplemented!() }
            pub fn nested_many(&self) -> Vec<Vec<Board>> { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);

    // `Vec<ExternalPtr<Class>>` (#1375) resolves through the same path as
    // `Vec<Class>` — `inner_class_ident` peels the `ExternalPtr` segment.
    for name in ["many", "maybe_many", "checked_many", "many_handles"] {
        let method = parsed.methods.iter().find(|m| m.ident == name).unwrap();
        assert_eq!(
            method.return_class().unwrap().1.to_string(),
            "Board",
            "{name} should resolve the Vec element type as the cross-class target"
        );
        assert_eq!(
            crate::ReturnStrategy::for_method(method),
            crate::ReturnStrategy::ReturnOtherClassList { optional: false }
        );
        // The two families never overlap on one method.
        assert!(!matches!(
            method.return_class(),
            Some((crate::ReturnStrategy::ReturnOtherClass, _))
        ));
    }

    for (name, class) in [
        ("many_options", "Board"),
        ("checked_options", "Board"),
        ("maybe_options", "Board"),
        ("optional_selves", "Self"),
    ] {
        let method = parsed.methods.iter().find(|m| m.ident == name).unwrap();
        assert_eq!(method.return_class().unwrap().1, class);
        assert_eq!(
            crate::ReturnStrategy::for_method(method),
            crate::ReturnStrategy::ReturnOtherClassList { optional: true }
        );
    }

    // The writer substitutes the enclosing Rust type for the inferred `Self`.
    let many_selves = parsed
        .methods
        .iter()
        .find(|m| m.ident == "many_selves")
        .unwrap();
    assert_eq!(many_selves.return_class().unwrap().1, "Self");
    assert_eq!(
        crate::ReturnStrategy::for_method(many_selves),
        crate::ReturnStrategy::ReturnOtherClassList { optional: false }
    );

    for name in [
        "null_on_err_many",
        "many_scalars",
        "many_strings",
        "maybe_many_scalars",
        "optional_numbers",
        "nested_options",
        "null_on_err_options",
        "nested_many",
    ] {
        let method = parsed.methods.iter().find(|m| m.ident == name).unwrap();
        assert!(
            !matches!(
                method.return_class(),
                Some((crate::ReturnStrategy::ReturnOtherClassList { .. }, _))
            ),
            "{name} should not be treated as a list cross-class return"
        );
        assert_eq!(
            crate::ReturnStrategy::for_method(method),
            crate::ReturnStrategy::Direct
        );
    }
}

#[test]
fn scalar_return_strategy_detects_external_ptr_handle_shapes() {
    // #1375: the explicit-handle spelling `ExternalPtr<Class>` wraps
    // identically to a bare `Class` return (`IntoR for ExternalPtr<T>`
    // already produces a bare `EXTPTRSXP`), including through the
    // `Option`/`Result` wrappers recognized for the
    // bare-name case.
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Builder {
            pub fn handle(&self) -> ExternalPtr<Board> { unimplemented!() }
            pub fn maybe_handle(&self) -> Option<ExternalPtr<Board>> { unimplemented!() }
            pub fn checked_handle(&self) -> Result<ExternalPtr<Board>, String> { unimplemented!() }
            pub fn null_on_err_handle(&self) -> Result<ExternalPtr<Board>, ()> { unimplemented!() }
            pub fn maybe_self(&self) -> Option<ExternalPtr<Self>> { unimplemented!() }
            pub fn checked_selves(&self) -> Result<Vec<ExternalPtr<Self>>, String> { unimplemented!() }
            pub fn null_self(&self) -> Result<ExternalPtr<Self>, ()> { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);

    for name in ["handle", "maybe_handle", "checked_handle"] {
        let method = parsed.methods.iter().find(|m| m.ident == name).unwrap();
        assert_eq!(
            method.return_class().unwrap().1.to_string(),
            "Board",
            "{name} should resolve the ExternalPtr-wrapped type as the cross-class target"
        );
        assert_eq!(
            crate::ReturnStrategy::for_method(method),
            crate::ReturnStrategy::ReturnOtherClass
        );
        assert!(!matches!(
            method.return_class(),
            Some((crate::ReturnStrategy::ReturnOtherClassList { .. }, _))
        ));
    }

    for (name, expected) in [
        ("maybe_self", crate::ReturnStrategy::ReturnOtherClass),
        (
            "checked_selves",
            crate::ReturnStrategy::ReturnOtherClassList { optional: false },
        ),
    ] {
        let method = parsed.methods.iter().find(|m| m.ident == name).unwrap();
        let (strategy, class) = method.return_class().unwrap();
        assert_eq!(strategy, expected);
        assert_eq!(class, "Self");
    }
    let null_self = parsed
        .methods
        .iter()
        .find(|m| m.ident == "null_self")
        .unwrap();
    assert!(null_self.return_class().is_none());

    // `Result<ExternalPtr<Board>, ()>` keeps the existing NULL-on-Err
    // exclusion — the unit-error check runs before peeling ExternalPtr.
    let null_on_err = parsed
        .methods
        .iter()
        .find(|m| m.ident == "null_on_err_handle")
        .unwrap();
    assert!(null_on_err.return_class().is_none());
    assert_eq!(
        crate::ReturnStrategy::for_method(null_on_err),
        crate::ReturnStrategy::Direct
    );
}

/// An `Option` method converts as a function's (#2088), so `.val` is `NULL`
/// for `None`: every class system lets it through the cross-class wrap
/// instead of constructing from it (or `lapply` turning it into `list()`).
/// The wrap of a non-`Option` return is unguarded.
#[test]
fn optional_class_returns_let_null_through_in_every_class_system() {
    let vctrs_attrs = || VctrsAttrs {
        kind: VctrsKind::Vctr,
        base: Some("double".to_string()),
        inherit_base_type: None,
        ptype: None,
        abbr: None,
    };
    let statics: syn::ItemImpl = syn::parse_quote! {
        impl Builder {
            pub fn maybe_many() -> Option<Vec<Board>> { unimplemented!() }
            pub fn many() -> Vec<Board> { unimplemented!() }
            pub fn maybe_handle() -> Option<ExternalPtr<Board>> { unimplemented!() }
            pub fn handle() -> ExternalPtr<Board> { unimplemented!() }
            pub fn maybe_selves() -> Option<Vec<Self>> { unimplemented!() }
            pub fn some_boards() -> Vec<Option<Board>> { unimplemented!() }
            pub fn maybe_boards() -> Option<Vec<Option<Board>>> { unimplemented!() }
            pub fn selves() -> Vec<Self> { unimplemented!() }
        }
    };
    let instance: syn::ItemImpl = syn::parse_quote! {
        impl Builder {
            pub fn new() -> Self { unimplemented!() }
            pub fn maybe_many(&self) -> Option<Vec<Board>> { unimplemented!() }
            pub fn many(&self) -> Vec<Board> { unimplemented!() }
            pub fn maybe_handle(&self) -> Option<ExternalPtr<Board>> { unimplemented!() }
            pub fn handle(&self) -> ExternalPtr<Board> { unimplemented!() }
            pub fn maybe_selves(&self) -> Option<Vec<Self>> { unimplemented!() }
            pub fn some_boards(&self) -> Vec<Option<Board>> { unimplemented!() }
            pub fn maybe_boards(&self) -> Option<Vec<Option<Board>>> { unimplemented!() }
            pub fn selves(&self) -> Vec<Self> { unimplemented!() }
        }
    };
    for system in [
        ClassSystem::Env,
        ClassSystem::R6,
        ClassSystem::S3,
        ClassSystem::S4,
        ClassSystem::S7,
        ClassSystem::Vctrs,
    ] {
        let mut wrappers = vec![];
        for code in [&statics, &instance] {
            // vctrs methods take no receiver.
            if system == ClassSystem::Vctrs && std::ptr::eq(code, &instance) {
                continue;
            }
            wrappers.push(match system {
                ClassSystem::Env => generate_env_r_wrapper(&parse_impl(system, code.clone())),
                ClassSystem::R6 => generate_r6_r_wrapper(&parse_impl(system, code.clone())),
                ClassSystem::S3 => generate_s3_r_wrapper(&parse_impl(system, code.clone())),
                ClassSystem::S4 => generate_s4_r_wrapper(&parse_impl(system, code.clone())),
                ClassSystem::S7 => generate_s7_r_wrapper(&parse_impl(system, code.clone())),
                ClassSystem::Vctrs => {
                    generate_vctrs_r_wrapper(&parse_impl_vctrs(vctrs_attrs(), code.clone()))
                }
            });
        }
        for wrapper in wrappers {
            for marker in [
                ".__MX_WRAP_LIST_RETURN_Board__(.val)",
                ".__MX_WRAP_RETURN_Board__(.val)",
                ".__MX_WRAP_LIST_RETURN_Builder__(.val)",
                ".__MX_WRAP_LIST_RETURN_OPTIONAL.Board__(.val)",
            ] {
                let all = wrapper.matches(marker).count();
                let guarded = wrapper
                    .matches(&format!("if (is.null(.val)) NULL else {marker}"))
                    .count();
                assert!(all > 0, "{system:?} {marker}:\n{wrapper}");
                assert_eq!(all, 2 * guarded, "{system:?} {marker}:\n{wrapper}");
            }
        }
    }
}

#[test]
fn r6_list_return_emits_write_time_list_marker() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Builder {
            pub fn new() -> Self { unimplemented!() }
            pub fn build_many(&self, n: i32) -> Vec<Board> { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let wrapper = generate_r6_r_wrapper(&parsed);
    let body = wrapper
        .split("$set(\"public\", \"build_many\", function(")
        .nth(1)
        .expect("build_many R6 method")
        .split("\n})")
        .next()
        .expect("build_many method body");

    assert!(
        body.contains(".__MX_WRAP_LIST_RETURN_Board__(.val)"),
        "R6 Vec<Class> return should emit the write-time list marker, got:\n{body}"
    );
    assert!(
        !body.contains(".__MX_WRAP_RETURN_Board__"),
        "list returns must not emit the scalar marker (the scalar resolver \
         would consume it), got:\n{body}"
    );
}

#[test]
fn r6_other_class_return_emits_write_time_marker() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Builder {
            pub fn new() -> Self { unimplemented!() }
            pub fn build(&self) -> Board { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let wrapper = generate_r6_r_wrapper(&parsed);
    let body = wrapper
        .split("$set(\"public\", \"build\", function(")
        .nth(1)
        .expect("build R6 method")
        .split("\n})")
        .next()
        .expect("build method body");

    assert!(
        body.contains(".__MX_WRAP_RETURN_Board__(.val)"),
        "R6 cross-class return should emit write-time wrap marker, got:\n{body}"
    );
    assert!(
        !body.contains("Builder$new(.ptr = .val)"),
        "cross-class returns must not wrap as the receiver class, got:\n{body}"
    );
}

#[test]
fn r6_external_ptr_scalar_return_emits_write_time_marker() {
    // #1375: `-> ExternalPtr<Class>` must emit the same scalar marker as
    // `-> Class`, not a bare unwrapped pointer.
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Builder {
            pub fn new() -> Self { unimplemented!() }
            pub fn handle(&self) -> ExternalPtr<Board> { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let wrapper = generate_r6_r_wrapper(&parsed);
    let body = wrapper
        .split("$set(\"public\", \"handle\", function(")
        .nth(1)
        .expect("handle R6 method")
        .split("\n})")
        .next()
        .expect("handle method body");

    assert!(
        body.contains(".__MX_WRAP_RETURN_Board__(.val)"),
        "R6 ExternalPtr<Class> return should emit the write-time scalar marker, got:\n{body}"
    );
}

#[test]
fn r6_external_ptr_list_return_emits_write_time_list_marker() {
    // #1375: `-> Vec<ExternalPtr<Class>>` must emit the same list marker as
    // `-> Vec<Class>`.
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Builder {
            pub fn new() -> Self { unimplemented!() }
            pub fn build_many_handles(&self, n: i32) -> Vec<ExternalPtr<Board>> { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let wrapper = generate_r6_r_wrapper(&parsed);
    let body = wrapper
        .split("$set(\"public\", \"build_many_handles\", function(")
        .nth(1)
        .expect("build_many_handles R6 method")
        .split("\n})")
        .next()
        .expect("build_many_handles method body");

    assert!(
        body.contains(".__MX_WRAP_LIST_RETURN_Board__(.val)"),
        "R6 Vec<ExternalPtr<Class>> return should emit the write-time list marker, got:\n{body}"
    );
    assert!(
        !body.contains(".__MX_WRAP_RETURN_Board__"),
        "list returns must not emit the scalar marker, got:\n{body}"
    );
}

#[test]
fn r6_vec_self_return_emits_write_time_list_marker_with_receiver_class() {
    // #1375: `-> Vec<Self>` inside `impl Board` must substitute the receiver
    // class name ("Board") into the write-time list marker even though the
    // syntactic detector can't see it — `ReturnStrategy::for_method` routes
    // through the inferred list strategy, and `with_return_class_from_method`
    // substitutes `type_ident.to_string()`.
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Board {
            pub fn new() -> Self { unimplemented!() }
            pub fn replicate(&self, n: i32) -> Vec<Self> { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let wrapper = generate_r6_r_wrapper(&parsed);
    let body = wrapper
        .split("$set(\"public\", \"replicate\", function(")
        .nth(1)
        .expect("replicate R6 method")
        .split("\n})")
        .next()
        .expect("replicate method body");

    assert!(
        body.contains(".__MX_WRAP_LIST_RETURN_Board__(.val)"),
        "R6 Vec<Self> return should emit the write-time list marker keyed on \
         the receiver's Rust type name, got:\n{body}"
    );
}

#[test]
fn r6_vec_self_return_uses_rust_type_name_not_class_name_override() {
    // Regression guard for the type_ident-vs-class_name distinction: the
    // write-time resolver keys `.__MX_WRAP_LIST_RETURN_<...>__` off the Rust
    // struct name (`ClassNameEntry::rust_type`), not the R-facing class name
    // `#[miniextendr(r6(class = "..."))]` can override. Substituting the
    // wrong one here would silently fail to resolve at write time.
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Board {
            pub fn new() -> Self { unimplemented!() }
            pub fn replicate(&self, n: i32) -> Vec<ExternalPtr<Self>> { unimplemented!() }
        }
    };

    let parsed = parse_impl_with_class_name(ClassSystem::R6, "RenamedBoard", item_impl);
    let wrapper = generate_r6_r_wrapper(&parsed);
    let body = wrapper
        .split("$set(\"public\", \"replicate\", function(")
        .nth(1)
        .expect("replicate R6 method")
        .split("\n})")
        .next()
        .expect("replicate method body");

    assert!(
        body.contains(".__MX_WRAP_LIST_RETURN_Board__(.val)"),
        "the list marker must key off the Rust type name (\"Board\"), not the \
         overridden R class name (\"RenamedBoard\"), got:\n{body}"
    );
    assert!(
        !body.contains(".__MX_WRAP_LIST_RETURN_RenamedBoard__"),
        "must not substitute the R-facing class-name override, got:\n{body}"
    );
}

#[test]
fn r6_class_without_constructor_still_has_ptr_initialize() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Landing {
            pub fn value(&self) -> i32 { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let wrapper = generate_r6_r_wrapper(&parsed);
    assert!(
        wrapper.contains("initialize = function(.ptr = NULL)"),
        "R6 classes without `new` need a .ptr initialize hatch, got:\n{wrapper}"
    );
}

#[test]
fn s7_class_without_constructor_still_has_ptr_constructor() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Landing {
            pub fn value(&self) -> i32 { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::S7, item_impl);
    let wrapper = generate_s7_r_wrapper(&parsed);
    assert!(
        wrapper.contains("constructor = function(.ptr = NULL)"),
        "S7 classes without `new` need a .ptr constructor hatch, got:\n{wrapper}"
    );
}

#[test]
fn returns_unit_method_in_r6() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new() -> Self { unimplemented!() }
            pub fn reset(&mut self) { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let wrapper = generate_r6_r_wrapper(&parsed);

    // reset returns unit, should hand back `self` for chaining
    assert!(wrapper.contains("Counter$set(\"public\", \"reset\", function()"));
}

/// Self-ref builders (`&mut self -> &mut Self`) on R6 must chain via the
/// receiver (`self`), NOT `Class$new(.ptr = .val)`.
///
/// R6 is already reference-semantic: the C wrapper returns the same
/// `private$.ptr` handle, so re-wrapping with `Class$new(.ptr = .val)` would
/// mint a *new* R6 environment around the same pointer — breaking object
/// identity (`obj |> set_x(1) |> get_x()` would read through a different
/// wrapper than `obj`). `ReturnStrategy::for_method` routes self-ref builders
/// to `ChainableMutation`, whose R6 tail is `self` (visible unless the method
/// is marked, #1213). This test pins that wiring so a future regression that
/// minted duplicate wrappers is caught.
#[test]
fn method_return_builder_r6_self_ref_chains_self() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Builder {
            pub fn new() -> Self { unimplemented!() }
            pub fn set_width(&mut self, w: i32) -> &mut Self { unimplemented!() }
            pub fn finish(&self) -> i32 { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::R6, item_impl);

    // Sanity: the strategy itself resolves to ChainableMutation, not ReturnSelf.
    let set_width = parsed
        .methods
        .iter()
        .find(|m| m.ident == "set_width")
        .unwrap();
    assert!(set_width.returns_self_ref());
    assert!(!set_width.returns_self());
    assert_eq!(
        crate::ReturnStrategy::for_method(set_width),
        crate::ReturnStrategy::ChainableMutation
    );

    let wrapper = generate_r6_r_wrapper(&parsed);

    // Isolate the body of the `set_width` R6 method (now a `$set("public", ...)` block, #369).
    let body = wrapper
        .split("$set(\"public\", \"set_width\", function(")
        .nth(1)
        .expect("set_width R6 method")
        .split("\n})")
        .next()
        .expect("set_width method body");

    // The self-ref builder chains the receiver — `self`, visibly (#1213).
    assert!(
        body.lines().any(|l| l.trim() == "self"),
        "R6 self-ref builder should chain via `self`, got:\n{body}"
    );
    assert!(
        !body.contains("invisible("),
        "unmarked receiver tails are visible (#1213), got:\n{body}"
    );
    // It must NOT mint a new R6 wrapper around the same pointer.
    assert!(
        !body.contains("$new(.ptr"),
        "R6 self-ref builder must not re-wrap via `Builder$new(.ptr = .val)` \
         (would break object identity), got:\n{body}"
    );

    // The owned-`Self` constructor still uses the ReturnSelf path (`$new(.ptr`)
    // somewhere in the wrapper — confirms the two paths are genuinely distinct.
    let new_method = parsed.methods.iter().find(|m| m.ident == "new").unwrap();
    assert!(new_method.returns_self());
    assert_eq!(
        crate::ReturnStrategy::for_method(new_method),
        crate::ReturnStrategy::ReturnSelf
    );
}

/// Body of one R6 `$set("public", <name>, function(...) { ... })` block.
fn r6_method_body<'a>(wrapper: &'a str, name: &str) -> &'a str {
    wrapper
        .split(&format!("$set(\"public\", \"{name}\", function("))
        .nth(1)
        .unwrap_or_else(|| panic!("no R6 method `{name}` in:\n{wrapper}"))
        .split("\n})")
        .next()
        .expect("method body")
}

/// #1213: receiver-returning tails are visible by default; `Invisible<()>`,
/// `Invisible<&mut Self>`, `Invisible<Self>`, `Invisible<T>` and the
/// `invisible` option (class-prefixed or top-level) wrap the tail in
/// `invisible(...)`; `Visible<()>` is the explicit visible spelling. The
/// marker is peeled before the return-shape predicates run.
#[test]
fn r6_visibility_markers_and_option_wrap_the_tail() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new() -> Self { unimplemented!() }
            pub fn tick(&mut self) {}
            pub fn tick_quietly(&mut self) -> Invisible<()> { unimplemented!() }
            #[miniextendr(r6(invisible))]
            pub fn tick_attr(&mut self) {}
            #[miniextendr(invisible)]
            pub fn tick_attr_top(&mut self) {}
            pub fn add(&mut self, k: i32) -> Invisible<&mut Self> { unimplemented!() }
            pub fn peek(&self) -> ::miniextendr_api::Invisible<i32> { unimplemented!() }
            pub fn snapshot(&self) -> Invisible<Self> { unimplemented!() }
            pub fn loud_unit(&self) -> Visible<()> { unimplemented!() }
            #[miniextendr(r6(invisible))]
            pub fn agreeing(&self) -> Invisible<i32> { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let m = |name: &str| {
        parsed
            .methods
            .iter()
            .find(|m| m.ident == name)
            .unwrap_or_else(|| panic!("method {name}"))
    };

    // Parse-time facts: the marker is recorded and peeled.
    assert_eq!(m("tick").markers.invisible, None);
    assert!(!m("tick").is_invisible());
    assert_eq!(m("tick_quietly").markers.invisible, Some(true));
    assert!(
        m("tick_quietly").returns_unit(),
        "marker peeled before returns_unit"
    );
    assert!(m("tick_attr").is_invisible());
    assert!(m("tick_attr_top").is_invisible());
    assert!(
        m("add").returns_self_ref(),
        "marker peeled before returns_self_ref"
    );
    assert!(
        m("snapshot").returns_self(),
        "marker peeled before returns_self"
    );
    assert_eq!(m("loud_unit").markers.invisible, Some(false));
    assert!(!m("loud_unit").is_invisible());
    assert!(m("agreeing").is_invisible());
    for name in ["tick", "tick_quietly", "tick_attr", "tick_attr_top", "add"] {
        assert_eq!(
            crate::ReturnStrategy::for_method(m(name)),
            crate::ReturnStrategy::ChainableMutation,
            "{name}"
        );
    }
    assert_eq!(
        crate::ReturnStrategy::for_method(m("snapshot")),
        crate::ReturnStrategy::ReturnSelf
    );

    // Generated R: only the marked / opted-in methods wrap the tail.
    let wrapper = generate_r6_r_wrapper(&parsed);
    let last = |name: &str| {
        r6_method_body(&wrapper, name)
            .lines()
            .last()
            .map(str::trim)
            .unwrap_or("")
            .to_string()
    };
    assert_eq!(last("tick"), "self");
    assert_eq!(last("tick_quietly"), "invisible(self)");
    assert_eq!(last("tick_attr"), "invisible(self)");
    assert_eq!(last("tick_attr_top"), "invisible(self)");
    assert_eq!(last("add"), "invisible(self)");
    assert_eq!(last("peek"), "invisible(.val)");
    assert_eq!(
        last("snapshot"),
        "invisible(.miniextendr_namespace$Counter$new(.ptr = .val))"
    );
    assert_eq!(
        last("loud_unit"),
        crate::method_return_builder::plain_return("", "sys.call()")
    );
    assert_eq!(last("agreeing"), "invisible(.val)");

    // The C wrapper unwraps the marker before conversion.
    let tokens = c_wrapper_tokens(&parsed, "peek");
    assert!(
        tokens.contains("__mx_into_value"),
        "marker unwrapped in call glue: {tokens}"
    );
    let tokens = c_wrapper_tokens(&parsed, "tick");
    assert!(
        !tokens.contains("__mx_into_value"),
        "no marker, no unwrap: {tokens}"
    );
}

/// #1213: a marker that cannot be honoured is a parse error.
#[test]
fn visibility_marker_conflicts_are_rejected() {
    let parse = |code: syn::ItemImpl| ParsedImpl::parse(default_impl_attrs(ClassSystem::R6), code);

    let err = parse(syn::parse_quote! {
        impl C {
            #[miniextendr(r6(visible))]
            pub fn f(&self) -> Invisible<i32> { unimplemented!() }
        }
    })
    .expect_err("marker and option disagree");
    assert!(err.to_string().contains("disagree"), "{err}");

    let err = parse(syn::parse_quote! {
        impl C {
            pub fn f(&self) -> Invisible<Visible<i32>> { unimplemented!() }
        }
    })
    .expect_err("nested markers");
    assert!(err.to_string().contains("cannot be nested"), "{err}");

    let err = parse(syn::parse_quote! {
        impl C {
            pub fn f(&self, x: Invisible<i32>) {}
        }
    })
    .expect_err("marker in argument position");
    assert!(err.to_string().contains("parameter type"), "{err}");
}
// endregion

// region: vctrs class system tests

fn parse_impl_vctrs(vctrs_attrs: VctrsAttrs, code: syn::ItemImpl) -> ParsedImpl {
    let mut attrs = default_impl_attrs(ClassSystem::Vctrs);
    attrs.vctrs_attrs = vctrs_attrs;
    ParsedImpl::parse(attrs, code).expect("failed to parse impl")
}

#[test]
fn vctrs_wrapper_vctr_full_snapshot() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Percent {
            pub fn new(x: f64) -> Vec<f64> { unimplemented!() }
            // Static helpers — &self is not allowed on vctrs impls
            pub fn scale(amounts: Vec<f64>, factor: f64) -> Vec<f64> { unimplemented!() }
        }
    };

    let vctrs_attrs = VctrsAttrs {
        kind: VctrsKind::Vctr,
        base: Some("double".to_string()),
        inherit_base_type: Some(false),
        ptype: None,
        abbr: Some("pct".to_string()),
    };

    let parsed = parse_impl_vctrs(vctrs_attrs, item_impl);
    let wrapper = generate_vctrs_r_wrapper(&parsed);

    // Verify constructor (vctrs convention: new_<class>)
    assert!(wrapper.contains("new_percent <- function(x)"));
    assert!(wrapper.contains(".val <- .Call(C_miniextendr_macros_Percent__new"));
    assert!(
        wrapper.contains("vctrs::new_vctr(.val, class = \"Percent\", inherit_base_type = FALSE)")
    );

    // Verify vec_ptype_abbr
    assert!(wrapper.contains("vec_ptype_abbr.Percent <- function(x, ...) \"pct\""));

    // Verify vec_ptype2 self-coercion
    assert!(wrapper.contains("#' @method vec_ptype2 Percent.Percent"));
    assert!(wrapper.contains("vec_ptype2.Percent.Percent <- function(x, y, ...) vctrs::new_vctr(double(), class = \"Percent\", inherit_base_type = FALSE)"));

    // Verify vec_cast self-coercion
    assert!(wrapper.contains("#' @method vec_cast Percent.Percent"));
    assert!(wrapper.contains("vec_cast.Percent.Percent <- function(x, to, ...) x"));

    // Verify static helper emitted as regular function
    assert!(wrapper.contains("percent_scale <- function(amounts, factor)"));

    // Verify imports
    assert!(wrapper.contains("@importFrom vctrs"));
}

#[test]
fn vctrs_wrapper_rcrd_full_snapshot() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Rational {
            pub fn new(n: i32, d: i32) -> Vec<i32> { unimplemented!() }
            // Static helpers — &self is not allowed on vctrs impls
            pub fn numerator(n: Vec<i32>, _d: Vec<i32>) -> Vec<i32> { unimplemented!() }
        }
    };

    let vctrs_attrs = VctrsAttrs {
        kind: VctrsKind::Rcrd,
        base: None,
        inherit_base_type: None,
        ptype: None,
        abbr: Some("rat".to_string()),
    };

    let parsed = parse_impl_vctrs(vctrs_attrs, item_impl);
    let wrapper = generate_vctrs_r_wrapper(&parsed);

    // Verify constructor uses new_rcrd
    assert!(wrapper.contains("new_rational <- function(n, d)"));
    assert!(wrapper.contains("vctrs::new_rcrd(.val, class = \"Rational\")"));

    // Verify vec_ptype_abbr
    assert!(wrapper.contains("vec_ptype_abbr.Rational <- function(x, ...) \"rat\""));

    // Verify vec_ptype2 for record uses x[0] pattern
    assert!(wrapper.contains("vec_ptype2.Rational.Rational <- function(x, y, ...) x[0]"));

    // Verify vec_cast self-coercion
    assert!(wrapper.contains("vec_cast.Rational.Rational <- function(x, to, ...) x"));

    // A static helper is exported, like the S3 / S4 / S7 static methods.
    assert!(
        wrapper.contains("#' @export\nrational_numerator <- function(n, d)"),
        "{wrapper}"
    );
}

#[test]
fn vctrs_wrapper_list_of_full_snapshot() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl IntList {
            pub fn new(data: Vec<Vec<i32>>) -> Vec<Vec<i32>> { unimplemented!() }
            // Static helper — &self is not allowed on vctrs impls
            pub fn len(data: Vec<Vec<i32>>) -> i32 { unimplemented!() }
        }
    };

    let vctrs_attrs = VctrsAttrs {
        kind: VctrsKind::ListOf,
        base: None,
        inherit_base_type: None,
        ptype: Some("integer()".to_string()),
        abbr: Some("int[]".to_string()),
    };

    let parsed = parse_impl_vctrs(vctrs_attrs, item_impl);
    let wrapper = generate_vctrs_r_wrapper(&parsed);

    // Verify constructor uses new_list_of with ptype
    assert!(wrapper.contains("new_intlist <- function(data)"));
    assert!(wrapper.contains("vctrs::new_list_of(.val, class = \"IntList\", ptype = integer())"));

    // Verify vec_ptype_abbr
    assert!(wrapper.contains("vec_ptype_abbr.IntList <- function(x, ...) \"int[]\""));

    // Verify vec_ptype2 for list_of
    assert!(wrapper.contains("vec_ptype2.IntList.IntList <- function(x, y, ...) vctrs::new_list_of(list(), class = \"IntList\", ptype = integer())"));

    // Verify vec_cast self-coercion
    assert!(wrapper.contains("vec_cast.IntList.IntList <- function(x, to, ...) x"));
}

#[test]
fn vctrs_wrapper_no_abbr() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Simple {
            pub fn new(x: f64) -> Vec<f64> { unimplemented!() }
        }
    };

    let vctrs_attrs = VctrsAttrs {
        kind: VctrsKind::Vctr,
        base: None,
        inherit_base_type: None,
        ptype: None,
        abbr: None, // No abbreviation
    };

    let parsed = parse_impl_vctrs(vctrs_attrs, item_impl);
    let wrapper = generate_vctrs_r_wrapper(&parsed);

    // Should NOT have vec_ptype_abbr
    assert!(!wrapper.contains("vec_ptype_abbr.Simple"));

    // But should still have ptype2 and cast
    assert!(wrapper.contains("vec_ptype2.Simple.Simple"));
    assert!(wrapper.contains("vec_cast.Simple.Simple"));
}

#[test]
fn vctrs_protocol_method_override() {
    // vctrs protocol overrides must use static methods (&self receivers are refused).
    // The vctrs(format) attribute maps a static method to the format.<Class> S3 method.
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Currency {
            pub fn new(amounts: Vec<f64>) -> Vec<f64> { unimplemented!() }

            // Static helper: regular function named currency_symbol
            pub fn symbol(amounts: Vec<f64>) -> Vec<String> { unimplemented!() }

            // vctrs protocol override: maps to format.Currency
            #[miniextendr(vctrs(format))]
            pub fn format_currency(amounts: Vec<f64>) -> Vec<String> { unimplemented!() }
        }
    };

    let vctrs_attrs = VctrsAttrs {
        kind: VctrsKind::Vctr,
        base: Some("double".to_string()),
        inherit_base_type: None,
        ptype: None,
        abbr: Some("$".to_string()),
    };

    let parsed = parse_impl_vctrs(vctrs_attrs, item_impl);
    let wrapper = generate_vctrs_r_wrapper(&parsed);

    // format_currency method should be generated as format.Currency, not format_currency.Currency
    assert!(wrapper.contains("#' @method format Currency"));
    // Protocol methods get a trailing `...` so `format(x, nsmall = 2)` doesn't error
    // with "unused argument (nsmall = 2)" when R dispatches to format.Currency.
    assert!(wrapper.contains("format.Currency <- function(amounts, ...)"));

    // Should NOT create a new S3 generic for "format" (it's a base R function)
    assert!(!wrapper.contains("format <- function(x, ...) UseMethod(\"format\")"));

    // symbol static helper (non-protocol) should keep fixed formals — no trailing `...`
    assert!(wrapper.contains("currency_symbol <- function(amounts)"));
    assert!(!wrapper.contains("currency_symbol <- function(amounts, ...)"));
}

/// #1180: a `#[miniextendr(vctrs(...), noexport)]` impl must not contribute to
/// any Rd page — the self-coercion blocks (`vec_ptype_abbr` / `vec_ptype2` /
/// `vec_cast`) and static-method docs all collapse to `@noRd`, matching the
/// other five class generators' `class_has_no_rd || (noexport && !internal)`
/// fold. `@method` + `@export` S3method() registration pairs survive
/// (NAMESPACE dispatch plumbing, not Rd/export() surface) and the R functions
/// themselves are still emitted.
#[test]
fn vctrs_noexport_suppresses_all_rd() {
    // No constructor on purpose: the class-doc header goes through the shared
    // ClassDocBuilder (audit A10's path); this test pins the blocks the vctrs
    // generator owns itself.
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Hidden {
            // Static helper — &self is not allowed on vctrs impls
            pub fn payload_sum(values: Vec<f64>) -> f64 { unimplemented!() }
        }
    };
    let mut attrs = default_impl_attrs(ClassSystem::Vctrs);
    attrs.vctrs_attrs = VctrsAttrs {
        kind: VctrsKind::Vctr,
        base: Some("double".to_string()),
        inherit_base_type: None,
        ptype: None,
        abbr: Some("hid".to_string()),
    };
    attrs.noexport = true;
    let parsed = ParsedImpl::parse(attrs, item_impl).expect("failed to parse impl");
    let wrapper = generate_vctrs_r_wrapper(&parsed);

    assert!(
        wrapper.contains("#' @noRd"),
        "noexport must emit @noRd, got:\n{wrapper}"
    );
    for tag in ["@rdname", "@title", "@description", "@param"] {
        assert!(
            !wrapper.contains(tag),
            "noexport must not emit `{tag}` (no Rd contribution), got:\n{wrapper}"
        );
    }
    // The R functions themselves are still emitted (callable via :::)…
    assert!(wrapper.contains("vec_ptype_abbr.Hidden <- function(x, ...) \"hid\""));
    assert!(wrapper.contains("vec_ptype2.Hidden.Hidden <- function(x, y, ...)"));
    assert!(wrapper.contains("vec_cast.Hidden.Hidden <- function(x, to, ...) x"));
    // …the @method + @export S3method() registration pairs survive the gate
    // (dispatch from the vctrs namespace requires them; roxygen2 warns on
    // recognized-but-unregistered S3 methods)…
    assert!(wrapper.contains("#' @method vec_ptype_abbr Hidden\n#' @export"));
    assert!(wrapper.contains("#' @method vec_ptype2 Hidden.Hidden\n#' @export"));
    assert!(wrapper.contains("#' @method vec_cast Hidden.Hidden\n#' @export"));
    // …while the plain-function static helper gets @noRd and no @export at all.
    assert!(
        wrapper.contains("#' @noRd\nhidden_payload_sum <- function(values)"),
        "static helper must be @noRd with no @export, got:\n{wrapper}"
    );
}

/// #1180: a user-written `@noRd` on the impl block engages the same gate as
/// `noexport` — every block (constructor included, via ClassDocBuilder)
/// collapses to `@noRd`.
#[test]
fn vctrs_class_no_rd_tag_suppresses_all_rd() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        /// @noRd
        impl Quiet {
            pub fn new(values: Vec<f64>) -> Vec<f64> { unimplemented!() }
        }
    };
    let mut attrs = default_impl_attrs(ClassSystem::Vctrs);
    attrs.vctrs_attrs = VctrsAttrs {
        kind: VctrsKind::Vctr,
        base: Some("double".to_string()),
        inherit_base_type: None,
        ptype: None,
        abbr: Some("qt".to_string()),
    };
    let parsed = ParsedImpl::parse(attrs, item_impl).expect("failed to parse impl");
    let wrapper = generate_vctrs_r_wrapper(&parsed);

    assert!(
        wrapper.contains("#' @noRd"),
        "@noRd class must emit @noRd, got:\n{wrapper}"
    );
    for tag in ["@rdname", "@title"] {
        assert!(
            !wrapper.contains(tag),
            "@noRd class must not emit `{tag}`, got:\n{wrapper}"
        );
    }
    // Constructor is emitted but carries no @export (ClassDocBuilder gates it).
    assert!(wrapper.contains("new_quiet <- function(values)"));
    assert!(
        !wrapper.contains("#' @export\nnew_quiet <- function"),
        "@noRd class constructor must not be exported, got:\n{wrapper}"
    );
    // Self-coercion keeps its S3method() registration pair.
    assert!(wrapper.contains("#' @method vec_ptype2 Quiet.Quiet\n#' @export"));
    assert!(wrapper.contains("vec_ptype2.Quiet.Quiet <- function(x, y, ...)"));
}

/// Companion: `#[miniextendr(vctrs(...), internal)]` stays documented — the
/// self-coercion blocks keep `@rdname`/`@param`, no `@noRd` anywhere; the
/// class-level export() surface is suppressed while S3method() registration
/// stays (#431 semantics: internal keeps dispatch working).
#[test]
fn vctrs_internal_stays_documented() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Gauge {
            pub fn new(values: Vec<f64>) -> Vec<f64> { unimplemented!() }
        }
    };
    let mut attrs = default_impl_attrs(ClassSystem::Vctrs);
    attrs.vctrs_attrs = VctrsAttrs {
        kind: VctrsKind::Vctr,
        base: Some("double".to_string()),
        inherit_base_type: None,
        ptype: None,
        abbr: Some("gau".to_string()),
    };
    attrs.internal = true;
    let parsed = ParsedImpl::parse(attrs, item_impl).expect("failed to parse impl");
    let wrapper = generate_vctrs_r_wrapper(&parsed);

    assert!(
        wrapper.contains("#' @rdname Gauge"),
        "internal must keep @rdname (stays documented), got:\n{wrapper}"
    );
    assert!(
        wrapper.contains("#' @keywords internal"),
        "internal must add @keywords internal on the class block, got:\n{wrapper}"
    );
    assert!(
        !wrapper.contains("#' @noRd"),
        "internal must NOT emit @noRd, got:\n{wrapper}"
    );
    assert!(
        !wrapper.contains("#' @export\nnew_gauge <- function"),
        "internal class constructor must not be exported, got:\n{wrapper}"
    );
    assert!(
        wrapper.contains("#' @method vec_ptype2 Gauge.Gauge"),
        "internal must keep the S3method() registration pair, got:\n{wrapper}"
    );
}
// endregion

// region: S7 property class type tests

#[test]
fn s7_property_class_types() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Range {
            pub fn new(start: f64, end: f64) -> Self { unimplemented!() }

            #[miniextendr(s7(getter))]
            pub fn length(&self) -> f64 { unimplemented!() }

            #[miniextendr(s7(getter, prop = "midpoint"))]
            pub fn get_midpoint(&self) -> f64 { unimplemented!() }

            #[miniextendr(s7(setter, prop = "midpoint"))]
            pub fn set_midpoint(&mut self, value: f64) { unimplemented!() }

            #[miniextendr(s7(getter))]
            pub fn is_valid(&self) -> bool { unimplemented!() }

            #[miniextendr(s7(getter))]
            pub fn name(&self) -> String { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::S7, item_impl);
    let wrapper = generate_s7_r_wrapper(&parsed);

    // Debug: print the generated wrapper
    eprintln!("Generated S7 wrapper:\n{}", wrapper);

    // Verify class types are included in property definitions
    assert!(
        wrapper.contains("length = S7::new_property(class = S7::class_double, getter ="),
        "length property missing class type"
    );
    assert!(
        wrapper.contains("midpoint = S7::new_property(class = S7::class_double, getter ="),
        "midpoint property missing class type"
    );
    assert!(
        wrapper.contains("is_valid = S7::new_property(class = S7::class_logical, getter ="),
        "is_valid property missing class type"
    );
    assert!(
        wrapper.contains("name = S7::new_property(class = S7::class_character, getter ="),
        "name property missing class type"
    );

    // Verify imports include the class types
    assert!(
        wrapper.contains("class_double"),
        "missing class_double import"
    );
    assert!(
        wrapper.contains("class_logical"),
        "missing class_logical import"
    );
    assert!(
        wrapper.contains("class_character"),
        "missing class_character import"
    );
}

#[test]
fn s7_property_option_class_type() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Container {
            pub fn new() -> Self { unimplemented!() }

            #[miniextendr(s7(getter))]
            pub fn maybe_value(&self) -> Option<i32> { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::S7, item_impl);
    let wrapper = generate_s7_r_wrapper(&parsed);

    // Option<i32> should map to NULL | S7::class_integer
    assert!(
        wrapper
            .contains("maybe_value = S7::new_property(class = NULL | S7::class_integer, getter =")
    );
}

#[test]
fn s7_property_mirrors_s7_tests_rs() {
    // This test mirrors the exact structure of s7_tests.rs::S7Range
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl S7Range {
            pub fn new(start: f64, end: f64) -> Self {
                S7Range { start, end }
            }

            #[miniextendr(s7(getter))]
            pub fn length(&self) -> f64 {
                self.end - self.start
            }

            #[miniextendr(s7(getter, prop = "midpoint"))]
            pub fn get_midpoint(&self) -> f64 {
                (self.start + self.end) / 2.0
            }

            #[miniextendr(s7(setter, prop = "midpoint"))]
            pub fn set_midpoint(&mut self, value: f64) {
                let half_length = (self.end - self.start) / 2.0;
                self.start = value - half_length;
                self.end = value + half_length;
            }

            pub fn s7_start(&self) -> f64 {
                self.start
            }
        }
    };

    let parsed = parse_impl(ClassSystem::S7, item_impl);

    // Debug: check method attributes
    for method in &parsed.methods {
        if method.ident == "length" {
            eprintln!(
                "length method attrs: s7_getter={}, s7_setter={}",
                method.method_attrs.s7.getter, method.method_attrs.s7.setter
            );
            eprintln!("length return type: {:?}", method.sig.output);
        }
    }

    let wrapper = generate_s7_r_wrapper(&parsed);
    eprintln!("Generated wrapper for S7Range:\n{}", wrapper);

    // Should have class type for length property
    assert!(
        wrapper.contains("length = S7::new_property(class = S7::class_double"),
        "length property should have class = S7::class_double"
    );
}
// endregion

// region: S7 type mapping tests

#[test]
fn s7_type_mapping_scalars() {
    use super::rust_type_to_s7_class;

    // Integer types
    let ty: syn::Type = syn::parse_quote!(i32);
    assert_eq!(
        rust_type_to_s7_class(&ty),
        Some("S7::class_integer".to_string())
    );

    let ty: syn::Type = syn::parse_quote!(i16);
    assert_eq!(
        rust_type_to_s7_class(&ty),
        Some("S7::class_integer".to_string())
    );

    // Float types
    let ty: syn::Type = syn::parse_quote!(f64);
    assert_eq!(
        rust_type_to_s7_class(&ty),
        Some("S7::class_double".to_string())
    );

    let ty: syn::Type = syn::parse_quote!(f32);
    assert_eq!(
        rust_type_to_s7_class(&ty),
        Some("S7::class_double".to_string())
    );

    // Logical
    let ty: syn::Type = syn::parse_quote!(bool);
    assert_eq!(
        rust_type_to_s7_class(&ty),
        Some("S7::class_logical".to_string())
    );

    // Raw
    let ty: syn::Type = syn::parse_quote!(u8);
    assert_eq!(
        rust_type_to_s7_class(&ty),
        Some("S7::class_raw".to_string())
    );

    // Character
    let ty: syn::Type = syn::parse_quote!(String);
    assert_eq!(
        rust_type_to_s7_class(&ty),
        Some("S7::class_character".to_string())
    );
}

#[test]
fn s7_type_mapping_references() {
    use super::rust_type_to_s7_class;

    // &str maps to character
    let ty: syn::Type = syn::parse_quote!(&str);
    assert_eq!(
        rust_type_to_s7_class(&ty),
        Some("S7::class_character".to_string())
    );
}

#[test]
fn s7_type_mapping_vec() {
    use super::rust_type_to_s7_class;

    // Vec<i32> -> class_integer
    let ty: syn::Type = syn::parse_quote!(Vec<i32>);
    assert_eq!(
        rust_type_to_s7_class(&ty),
        Some("S7::class_integer".to_string())
    );

    // Vec<f64> -> class_double
    let ty: syn::Type = syn::parse_quote!(Vec<f64>);
    assert_eq!(
        rust_type_to_s7_class(&ty),
        Some("S7::class_double".to_string())
    );

    // Vec<String> -> class_character
    let ty: syn::Type = syn::parse_quote!(Vec<String>);
    assert_eq!(
        rust_type_to_s7_class(&ty),
        Some("S7::class_character".to_string())
    );
}

#[test]
fn s7_type_mapping_option() {
    use super::rust_type_to_s7_class;

    // Option<i32> -> NULL | class_integer
    let ty: syn::Type = syn::parse_quote!(Option<i32>);
    assert_eq!(
        rust_type_to_s7_class(&ty),
        Some("NULL | S7::class_integer".to_string())
    );

    // Option<String> -> NULL | class_character
    let ty: syn::Type = syn::parse_quote!(Option<String>);
    assert_eq!(
        rust_type_to_s7_class(&ty),
        Some("NULL | S7::class_character".to_string())
    );
}

#[test]
fn s7_type_mapping_result() {
    use super::rust_type_to_s7_class;

    // Result<i32, E> -> class_integer (from Ok type)
    let ty: syn::Type = syn::parse_quote!(Result<i32, String>);
    assert_eq!(
        rust_type_to_s7_class(&ty),
        Some("S7::class_integer".to_string())
    );
}

#[test]
fn s7_type_mapping_unknown() {
    use super::rust_type_to_s7_class;

    // Bare PascalCase types emit the quiet-fallback CLASS_REF placeholder
    // (#203). The wrapper writer's resolver substitutes it with the registered R class
    // name for S7 types, or `S7::class_any` for unregistered / non-S7 ones.
    let ty: syn::Type = syn::parse_quote!(MyCustomType);
    assert_eq!(
        rust_type_to_s7_class(&ty),
        Some(".__MX_CLASS_REF_OR_ANY_MyCustomType__".to_string())
    );

    // Generic types (path with args) still return None so the caller omits
    // the `class =` entirely — S7 defaults to class_any in that case too.
    let ty: syn::Type = syn::parse_quote!(ExternalPtr<Foo>);
    assert_eq!(rust_type_to_s7_class(&ty), None);
}
// endregion

// region: S7 Phase 2: validation/defaults/required/frozen/deprecated tests

#[test]
fn s7_property_default_value() {
    let impl_code: syn::ItemImpl = syn::parse_quote! {
        impl Range {
            #[miniextendr(s7(getter, default = "0.0"))]
            pub fn score(&self) -> f64 { self.score }
        }
    };
    let parsed = parse_impl(ClassSystem::S7, impl_code);
    let wrapper = generate_s7_r_wrapper(&parsed);

    // Should include default = 0.0 in property definition
    assert!(
        wrapper.contains("default = 0.0"),
        "Expected default value in property, got:\n{}",
        wrapper
    );
}

#[test]
fn s7_property_required() {
    let impl_code: syn::ItemImpl = syn::parse_quote! {
        impl User {
            #[miniextendr(s7(getter, required))]
            pub fn id(&self) -> String { self.id.clone() }
        }
    };
    let parsed = parse_impl(ClassSystem::S7, impl_code);
    let wrapper = generate_s7_r_wrapper(&parsed);

    // Should include error message for required property
    assert!(
        wrapper.contains("@id is required"),
        "Expected required error in property, got:\n{}",
        wrapper
    );
    assert!(
        wrapper.contains("stop("),
        "Expected stop() call for required property, got:\n{}",
        wrapper
    );
}

#[test]
fn s7_property_frozen() {
    let impl_code: syn::ItemImpl = syn::parse_quote! {
        impl Config {
            #[miniextendr(s7(getter, frozen))]
            pub fn created_at(&self) -> f64 { self.created_at }

            #[miniextendr(s7(setter, prop = "created_at"))]
            pub fn set_created_at(&mut self, value: f64) { self.created_at = value; }
        }
    };
    let parsed = parse_impl(ClassSystem::S7, impl_code);
    let wrapper = generate_s7_r_wrapper(&parsed);

    // Should include frozen check in setter
    assert!(
        wrapper.contains("is frozen"),
        "Expected frozen error message in setter, got:\n{}",
        wrapper
    );
    assert!(
        wrapper.contains("cannot be modified"),
        "Expected frozen check in setter, got:\n{}",
        wrapper
    );
}

#[test]
fn s7_property_deprecated() {
    let impl_code: syn::ItemImpl = syn::parse_quote! {
        impl Legacy {
            #[miniextendr(s7(getter, deprecated = "Use 'value' instead"))]
            pub fn old_value(&self) -> i32 { self.value }
        }
    };
    let parsed = parse_impl(ClassSystem::S7, impl_code);
    let wrapper = generate_s7_r_wrapper(&parsed);

    // Should include deprecation warning in getter
    assert!(
        wrapper.contains("is deprecated"),
        "Expected deprecation warning in getter, got:\n{}",
        wrapper
    );
    assert!(
        wrapper.contains("Use 'value' instead"),
        "Expected deprecation message in getter, got:\n{}",
        wrapper
    );
    assert!(
        wrapper.contains("warning("),
        "Expected warning() call for deprecated property, got:\n{}",
        wrapper
    );
}

#[test]
fn s7_property_validator() {
    let impl_code: syn::ItemImpl = syn::parse_quote! {
        impl Score {
            #[miniextendr(s7(getter))]
            pub fn score(&self) -> f64 { self.score }

            #[miniextendr(s7(setter, prop = "score"))]
            pub fn set_score(&mut self, value: f64) { self.score = value; }

            #[miniextendr(s7(validate, prop = "score"))]
            pub fn validate_score(value: f64) -> Result<(), String> {
                if value < 0.0 || value > 100.0 {
                    Err("score must be between 0 and 100".into())
                } else {
                    Ok(())
                }
            }
        }
    };
    let parsed = parse_impl(ClassSystem::S7, impl_code);
    let wrapper = generate_s7_r_wrapper(&parsed);

    // S7 ignores a validator on a property with a getter: the setter runs it,
    // and raises its `Err`, before the value reaches Rust.
    assert!(!wrapper.contains("validator ="), "{wrapper}");
    let raise = "if (inherits(.val, \"rust_condition_value\") && .miniextendr_marked(.val)) \
                 return(.miniextendr_raise_condition(.val, NULL))";
    assert!(
        wrapper.contains(&format!(
            "setter = function(self, value) {{ .val <- \
             .Call(C_miniextendr_macros_Score__validate_score, .call = NULL, value); {raise}; \
             .val <- .Call(C_miniextendr_macros_Score__set_score, .call = NULL, self@.ptr, value); \
             {raise}; self }}"
        )),
        "{wrapper}"
    );
}

/// S7 stores a property without a getter itself, and validates it.
#[test]
fn s7_validator_without_a_getter_stays_with_s7() {
    let parsed = parse_impl(
        ClassSystem::S7,
        syn::parse_quote! {
            impl Score {
                #[miniextendr(s7(validate, prop = "score"))]
                pub fn validate_score(value: f64) -> Result<(), String> { Ok(()) }
            }
        },
    );
    let wrapper = generate_s7_r_wrapper(&parsed);
    assert!(
        wrapper.contains("validator = function(value) { .val <- "),
        "{wrapper}"
    );
}

/// `-> Self` replaces the pointer of the assigned object; a setter that
/// changes the Rust value in place keeps it.
#[test]
fn s7_setter_return_type_decides_where_the_value_goes() {
    let class = |attr: &str, sig: &str| {
        ParsedImpl::parse(
            syn::parse_str(attr).unwrap(),
            syn::parse_str(&format!(
                "impl Score {{ #[miniextendr({attr}(setter, prop = \"score\"))] \
                 pub fn set({sig} {{ unimplemented!() }} }}"
            ))
            .unwrap(),
        )
    };
    for (sig, replaces) in [
        ("&self, value: f64) -> Self", true),
        ("&self, value: f64) -> Result<Self, String>", true),
        ("&self, value: f64) -> ExternalPtr<Self>", true),
        ("&self, value: f64) -> Score", true),
        ("self, value: f64) -> Self", false),
        ("&mut self, value: f64) -> &mut Self", false),
        ("&mut self, value: f64) -> Result<(), String>", false),
        ("&mut self, value: f64)", false),
    ] {
        let wrapper = generate_s7_r_wrapper(&class("s7", sig).unwrap());
        assert_eq!(
            wrapper.contains("; self@.ptr <- .val; self }"),
            replaces,
            "{sig}: {wrapper}"
        );
    }
    // S7 calls the setter with `value`, whatever Rust calls it.
    let wrapper = generate_s7_r_wrapper(&class("s7", "&mut self, new_score: f64)").unwrap());
    assert!(
        wrapper.contains("Score__set, .call = NULL, self@.ptr, value)"),
        "{wrapper}"
    );
    for (attr, sig) in [
        ("s7", "&mut self, value: f64) -> f64"),
        ("s7", "&self, value: f64) -> Option<Self>"),
        ("s7", "&self, value: f64) -> Other"),
        ("s7", "&mut self, value: f64) -> MyResult<()>"),
    ] {
        let err = class(attr, sig).expect_err(sig).to_string();
        assert!(err.contains("would be dropped"), "{sig}: {err}");
    }
    for sig in ["&mut self)", "&mut self, a: f64, b: f64)", "value: f64)"] {
        let err = class("s7", sig).expect_err(sig).to_string();
        assert!(err.contains("the object and the new value"), "{sig}: {err}");
    }
    // `x$set(5)` returns the value of an R6 setter.
    for sig in [
        "&self, value: f64) -> Self",
        "&mut self, value: f64) -> f64",
    ] {
        class("r6", sig).expect(sig);
    }
}

#[test]
fn s7_field_syntax_and_unqualified_class_are_opt_in() {
    let class = |attr: &str| {
        let parsed = ParsedImpl::parse(
            syn::parse_str(attr).unwrap(),
            syn::parse_quote! {
                impl Score { pub fn new() -> Self { unimplemented!() } }
            },
        )
        .unwrap();
        (generate_s7_r_wrapper(&parsed), parsed.class_settings())
    };
    let (plain, settings) = class("s7");
    assert!(!plain.contains("package = NULL") && !plain.contains("miniextendr_s7_field"));
    assert!(!settings.contains("unqualified_class"), "{settings}");

    let (wrapper, settings) = class("s7(unqualified_class, field_syntax)");
    assert!(settings.contains("unqualified_class") && settings.contains("field_syntax"));
    for expected in [
        "Score <- S7::new_class(\"Score\",\n  package = NULL,\n",
        "#' @method $ Score\n#' @export\n`$.Score` <- function(x, name) {\n",
        "#' @exportS3Method utils::.DollarNames Score\n.DollarNames.Score <- ",
        "  S7::prop(x, .miniextendr_s7_field(x, i, environment())) <- value\n  x\n}",
    ] {
        assert!(wrapper.contains(expected), "{expected}: {wrapper}");
    }
    // Unregistered, R would find them nowhere.
    let (hidden, _) = class("s7(field_syntax), noexport");
    assert!(hidden.contains("#' @noRd\n#' @method $ Score\n#' @export\n"));
    assert_eq!(
        class("s7(unqualified_class = true, field_syntax = false)").1,
        class("s7(unqualified_class)").1
    );
}

#[test]
fn s7_field_syntax_refuses_a_second_method() {
    ParsedImpl::parse(
        syn::parse_quote!(s7(field_syntax)),
        syn::parse_quote! {
            impl Score {
                #[miniextendr(s7(generic = "other::names"))]
                pub fn read(&self) -> i32 { 1 }
            }
        },
    )
    .expect("another package's generic");
    for attr in [
        "r_name = \"$\"",
        "s7(generic = \"names\")",
        "s7(generic = \"utils::.DollarNames\")",
        "as = \"list\"",
    ] {
        let parse = |class: &str| {
            ParsedImpl::parse(
                syn::parse_str(class).unwrap(),
                syn::parse_str(&format!(
                    "impl Score {{ #[miniextendr({attr})] pub fn read(&self) -> Vec<i32> {{ vec![] }} }}"
                ))
                .unwrap(),
            )
        };
        parse("s7").expect(attr);
        let err = parse("s7(field_syntax)").expect_err(attr).to_string();
        assert!(
            err.contains("`s7(field_syntax)` generates"),
            "{attr}: {err}"
        );
    }
}

#[test]
fn s7_properties_keep_the_declaration_order() {
    let parsed = parse_impl(
        ClassSystem::S7,
        syn::parse_quote! {
            impl Score {
                #[miniextendr(s7(getter))]
                pub fn steps(&self) -> i32 { 1 }
                #[miniextendr(s7(getter))]
                pub fn area(&self) -> i32 { 1 }
                #[miniextendr(s7(setter, prop = "steps"))]
                pub fn set_steps(&mut self, value: i32) {}
            }
        },
    );
    let wrapper = generate_s7_r_wrapper(&parsed);
    let at = |name: &str| wrapper.find(name).expect(name);
    assert!(at("    steps = S7::new_property(") < at("    area = S7::new_property("));
}

#[test]
fn s7_validator_that_cannot_run_is_refused() {
    let parse = |setter: &str, ret: &str| {
        ParsedImpl::parse(
            syn::parse_quote!(s7),
            syn::parse_str(&format!(
                "impl Score {{ \
                 #[miniextendr(s7(getter))] pub fn score(&self) -> f64 {{ 0.0 }} {setter} \
                 #[miniextendr(s7(validate, prop = \"score\"))] \
                 pub fn check(value: f64) -> {ret} {{ unimplemented!() }} }}"
            ))
            .unwrap(),
        )
    };
    let setter = "#[miniextendr(s7(setter, prop = \"score\"))] \
                  pub fn set(&mut self, value: f64) {}";
    assert!(parse(setter, "Result<(), String>").is_ok());
    let err = parse("", "Result<(), String>").err().unwrap().to_string();
    assert!(err.contains("`score` has a getter but no setter"), "{err}");
    let twice = format!(
        "{setter} #[miniextendr(s7(validate, prop = \"score\"))] \
         pub fn other(value: f64) -> Result<(), String> {{ Ok(()) }}"
    );
    let err = parse(&twice, "Result<(), String>").err().unwrap();
    assert!(err.to_string().contains("two validators"), "{err}");
    for inputs in ["&self, value: f64", "", "value: f64, other: f64"] {
        let err = ParsedImpl::parse(
            syn::parse_quote!(s7),
            syn::parse_str(&format!(
                "impl Score {{ #[miniextendr(s7(validate, prop = \"score\"))] \
                 pub fn check({inputs}) -> Result<(), String> {{ Ok(()) }} }}"
            ))
            .unwrap(),
        )
        .expect_err(inputs);
        assert!(err.to_string().contains("only the new value"), "{err}");
    }
    let new = "pub fn new(score: f64) -> Self { unimplemented!() }";
    let wrapper = generate_s7_r_wrapper(&parse(new, "Result<(), String>").unwrap());
    let order: Vec<_> = [
        "Score__new,",
        ".mx_ptr <- .val",
        "Score__score, .call = NULL, .mx_ptr)",
        "Score__check, .call = NULL, .val)",
        "S7::new_object(S7::S7_object(), .ptr = .mx_ptr)",
    ]
    .map(|line| wrapper.find(line).expect(line))
    .into();
    assert!(order.is_sorted(), "{wrapper}");
    let err = parse(setter, "Vec<String>").err().unwrap().to_string();
    assert!(err.contains("returns `Result<(), E>`"), "{err}");
}

#[test]
fn s7_property_combined_patterns() {
    // Test combining default + deprecated
    let impl_code: syn::ItemImpl = syn::parse_quote! {
        impl Config {
            #[miniextendr(s7(getter, default = "\"default\"", deprecated = "Will be removed"))]
            pub fn legacy_name(&self) -> String { self.name.clone() }
        }
    };
    let parsed = parse_impl(ClassSystem::S7, impl_code);
    let wrapper = generate_s7_r_wrapper(&parsed);

    // Should have both default and deprecation
    assert!(
        wrapper.contains("default = \"default\""),
        "Expected default value, got:\n{}",
        wrapper
    );
    assert!(
        wrapper.contains("Will be removed"),
        "Expected deprecation message, got:\n{}",
        wrapper
    );
}
// endregion

// region: S7 Phase 3: Generic dispatch control tests

#[test]
fn s7_generic_no_dots() {
    let impl_code: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            #[miniextendr(s7(no_dots))]
            pub fn length(&self) -> i32 { self.len }
        }
    };
    let parsed = parse_impl(ClassSystem::S7, impl_code);
    let wrapper = generate_s7_r_wrapper(&parsed);

    // Should have generic without ... in signature
    assert!(
        wrapper.contains("function(x) S7::S7_dispatch()"),
        "Expected no_dots generic, got:\n{}",
        wrapper
    );
    // Should NOT have ... in the generic definition
    assert!(
        !wrapper.contains("function(x, ...) S7::S7_dispatch()"),
        "Expected no_dots to remove ..., got:\n{}",
        wrapper
    );
}

/// `s7(dispatch = "x, other")`: a two-argument generic, a list signature with
/// `S7::class_any` for the non-receiver argument, and method formals that
/// start with the dispatch arguments (receiver first, then the dispatch
/// parameter, then the rest). The shadow fallback and the generic doc marker
/// use the same arguments.
#[test]
fn s7_generic_multi_dispatch() {
    let impl_code: syn::ItemImpl = syn::parse_quote! {
        impl Dog {
            #[miniextendr(s7(dispatch = "x, other"))]
            pub fn compare(&self, other: i32, scale: f64) -> i32 { 0 }
        }
    };
    let parsed = parse_impl(ClassSystem::S7, impl_code);
    check_s7_dispatch(&parsed).expect("valid dispatch");
    let wrapper = generate_s7_r_wrapper(&parsed);

    for expected in [
        ".__MX_GENERIC_DOC__(kind=\"S7\", generic=\"compare\", class=\"Dog\", export=true, dispatch=\"x,other\", no_dots=false)",
        "  compare <- S7::new_generic(\"compare\", c(\"x\", \"other\"), function(x, other, ...) S7::S7_dispatch())",
        "    S7::method(.mx_g, list(S7::class_any, S7::class_any)) <- function(x, other, ...) .mx_masked(x, other, ...)",
        "S7::`method<-`(compare, list(Dog, S7::class_any), value = function(x, other, scale, ...) {",
        "x@.ptr, other, scale)",
        "Dog_compare <- function(.mx_self, other, scale, ...) {",
    ] {
        assert!(
            wrapper.contains(expected),
            "missing `{expected}`:\n{wrapper}"
        );
    }
}

/// A custom receiver name (`s7(dispatch = "obj")`) is threaded through the
/// generic, the method formals, the `@.ptr` extraction and a fallback's
/// `inherits()` guard.
#[test]
fn s7_dispatch_renames_the_receiver() {
    let impl_code: syn::ItemImpl = syn::parse_quote! {
        impl Dog {
            #[miniextendr(s7(dispatch = "obj"))]
            pub fn size(&self, n: i32) -> i32 { 0 }

            #[miniextendr(s7(dispatch = "obj", fallback))]
            pub fn any_size(&self) -> i32 { 0 }
        }
    };
    let parsed = parse_impl(ClassSystem::S7, impl_code);
    check_s7_dispatch(&parsed).expect("valid dispatch");
    let wrapper = generate_s7_r_wrapper(&parsed);
    for expected in [
        "  size <- S7::new_generic(\"size\", \"obj\", function(obj, ...) S7::S7_dispatch())",
        "S7::`method<-`(size, Dog, value = function(obj, n, ...) {",
        "obj@.ptr, n)",
        "S7::`method<-`(any_size, S7::class_any, value = function(obj, ...) {",
        "if (inherits(obj, \"S7_object\")) obj@.ptr else .miniextendr_arg_error(\"obj\", paste0(\"must be an S7 object, got \", class(obj)[[1L]]))",
    ] {
        assert!(
            wrapper.contains(expected),
            "missing `{expected}`:\n{wrapper}"
        );
    }
    assert!(!wrapper.contains("x@.ptr"), "{wrapper}");
    // The class has no constructor; only its guard calls `stop()`.
    let methods = wrapper.replace(&super::no_constructor_guard("Dog"), "");
    assert!(!methods.contains("stop("), "{wrapper}");
}

/// `no_dots` with multi-dispatch: the generic and the method share the exact
/// formals S7 requires when the generic lacks `...`.
#[test]
fn s7_generic_multi_dispatch_no_dots() {
    let impl_code: syn::ItemImpl = syn::parse_quote! {
        impl Matrix {
            #[miniextendr(s7(dispatch = "x, other", no_dots))]
            pub fn multiply(&self, other: i32) -> i32 { 0 }
        }
    };
    let parsed = parse_impl(ClassSystem::S7, impl_code);
    check_s7_dispatch(&parsed).expect("valid dispatch");
    let wrapper = generate_s7_r_wrapper(&parsed);

    for expected in [
        "S7::new_generic(\"multiply\", c(\"x\", \"other\"), function(x, other) S7::S7_dispatch())",
        "S7::`method<-`(multiply, list(Matrix, S7::class_any), value = function(x, other) {",
        "dispatch=\"x,other\", no_dots=true)",
    ] {
        assert!(
            wrapper.contains(expected),
            "missing `{expected}`:\n{wrapper}"
        );
    }
}

#[test]
fn s7_generic_fallback() {
    let impl_code: syn::ItemImpl = syn::parse_quote! {
        impl Printer {
            #[miniextendr(s7(fallback))]
            pub fn describe(&self) -> String { "unknown".to_string() }
        }
    };
    let parsed = parse_impl(ClassSystem::S7, impl_code);
    let wrapper = generate_s7_r_wrapper(&parsed);

    // Should register method for class_any instead of Printer
    assert!(
        wrapper.contains("S7::`method<-`(describe, S7::class_any,"),
        "Expected fallback to class_any, got:\n{}",
        wrapper
    );
    // Fallback should use safe self extraction (inherits check), not raw x@.ptr
    assert!(
        wrapper.contains("inherits(x, \"S7_object\")"),
        "Expected safe self extraction with inherits check, got:\n{}",
        wrapper
    );
    assert!(
        !wrapper.contains(".Call(wrap__Printer__describe, x@.ptr,"),
        "Fallback should NOT use raw x@.ptr in .Call, got:\n{}",
        wrapper
    );
    // A non-S7 receiver raises the shared argument error on `x` (#1591), not
    // a plain `stop()`.
    assert!(
        wrapper.contains(
            "if (inherits(x, \"S7_object\")) x@.ptr else .miniextendr_arg_error(\"x\", paste0(\"must be an S7 object, got \", class(x)[[1L]]))"
        ),
        "Expected the receiver check to raise the argument error, got:\n{}",
        wrapper
    );
    // The class has no constructor; only its guard calls `stop()`.
    let methods = wrapper.replace(&super::no_constructor_guard("Printer"), "");
    assert!(!methods.contains("stop("), "{wrapper}");
}

#[test]
fn s7_generic_override_fallback() {
    let impl_code: syn::ItemImpl = syn::parse_quote! {
        impl Printer {
            #[miniextendr(s7(generic = "base::print", fallback))]
            pub fn print_it(&self) -> String { "printed".to_string() }
        }
    };
    let parsed = parse_impl(ClassSystem::S7, impl_code);
    let wrapper = generate_s7_r_wrapper(&parsed);

    // Generic-override + fallback should use class_any, not Printer
    assert!(
        wrapper.contains(
            "S7::`method<-`(S7::new_external_generic(\"base\", \"print\", \"x\"), S7::class_any,"
        ),
        "Expected generic-override fallback to class_any, got:\n{}",
        wrapper
    );
    // Should also use safe self extraction
    assert!(
        wrapper.contains("inherits(x, \"S7_object\")"),
        "Expected safe self extraction in generic-override fallback, got:\n{}",
        wrapper
    );
}
// endregion

// region: S7 Phase 4: convert() methods from Rust From/TryFrom patterns

#[test]
fn s7_convert_from() {
    // Test convert_from: converts FROM another type TO this type
    // Pattern: static method takes OtherType and returns Self
    let impl_code: syn::ItemImpl = syn::parse_quote! {
        impl Point3D {
            pub fn new(x: f64, y: f64, z: f64) -> Self { Self { x, y, z } }

            #[miniextendr(s7(convert_from = "Point2D"))]
            pub fn from_2d(p: Point2D) -> Self { Self { x: 0.0, y: 0.0, z: 0.0 } }
        }
    };
    let parsed = parse_impl(ClassSystem::S7, impl_code);
    let wrapper = generate_s7_r_wrapper(&parsed);

    // Should generate S7::`method<-`(S7::convert, list(.__MX_CLASS_REF_Point2D__, Point3D), value
    // from_type is a cross-reference → placeholder; resolver replaces at wrapper write time.
    assert!(
        wrapper.contains(
            "S7::`method<-`(S7::convert, list(.__MX_CLASS_REF_Point2D__, Point3D), value"
        ),
        "Expected placeholder for cross-ref in convert method, got:\n{}",
        wrapper
    );
    // The method should call the C wrapper with from@.ptr
    assert!(
        wrapper.contains("from@.ptr"),
        "Expected from@.ptr in convert call, got:\n{}",
        wrapper
    );
}

#[test]
fn s7_convert_to() {
    // Test convert_to: converts FROM this type TO another type
    // Pattern: instance method takes &self and returns OtherType
    let impl_code: syn::ItemImpl = syn::parse_quote! {
        impl Point3D {
            pub fn new(x: f64, y: f64, z: f64) -> Self { Self { x, y, z } }

            #[miniextendr(s7(convert_to = "Point2D"))]
            pub fn to_2d(&self) -> Point2D { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::S7, impl_code);
    let wrapper = generate_s7_r_wrapper(&parsed);

    // Should generate S7::`method<-`(S7::convert, list(Point3D, .__MX_CLASS_REF_Point2D__), value
    // to_type is a cross-reference → placeholder; resolver replaces at wrapper write time.
    assert!(
        wrapper.contains(
            "S7::`method<-`(S7::convert, list(Point3D, .__MX_CLASS_REF_Point2D__), value"
        ),
        "Expected placeholder for cross-ref in convert method, got:\n{}",
        wrapper
    );
    // The method should call the C wrapper with from@.ptr
    assert!(
        wrapper.contains("from@.ptr"),
        "Expected from@.ptr in convert call, got:\n{}",
        wrapper
    );
}

#[test]
fn s7_convert_bidirectional() {
    // Test both convert_from and convert_to on the same class
    let impl_code: syn::ItemImpl = syn::parse_quote! {
        impl Celsius {
            pub fn new(value: f64) -> Self { Self { value } }

            #[miniextendr(s7(convert_from = "Fahrenheit"))]
            pub fn from_fahrenheit(f: Fahrenheit) -> Self { unimplemented!() }

            #[miniextendr(s7(convert_to = "Fahrenheit"))]
            pub fn to_fahrenheit(&self) -> Fahrenheit { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::S7, impl_code);
    let wrapper = generate_s7_r_wrapper(&parsed);

    // Both cross-references use placeholders; resolver replaces at wrapper write time.
    assert!(
        wrapper.contains(
            "S7::`method<-`(S7::convert, list(.__MX_CLASS_REF_Fahrenheit__, Celsius), value"
        ),
        "Expected placeholder for Fahrenheit in convert_from, got:\n{}",
        wrapper
    );
    assert!(
        wrapper.contains(
            "S7::`method<-`(S7::convert, list(Celsius, .__MX_CLASS_REF_Fahrenheit__), value"
        ),
        "Expected placeholder for Fahrenheit in convert_to, got:\n{}",
        wrapper
    );
}

#[test]
fn s7_convert_from_and_to_mutually_exclusive() {
    // Test that specifying both convert_from and convert_to on the same method is an error
    let impl_code: syn::ItemImpl = syn::parse_quote! {
        impl Converter {
            pub fn new() -> Self { Self {} }

            // This should be invalid - can't have both on same method
            #[miniextendr(s7(convert_from = "TypeA", convert_to = "TypeB"))]
            pub fn invalid_convert(&self) -> TypeB { unimplemented!() }
        }
    };

    // This should fail during parsing/validation
    let result = std::panic::catch_unwind(|| parse_impl(ClassSystem::S7, impl_code));

    // The parse_impl function should panic or return an error for this invalid config
    // If it doesn't panic, we need to check the behavior differently
    if result.is_ok() {
        // If parsing succeeded, the validation should have caught this
        // The current implementation validates during parse_impl
        panic!("Expected error when both convert_from and convert_to are specified on same method");
    }
}

#[test]
fn s7_wrapper_parent() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Circle {
            pub fn new(radius: f64) -> Self { unimplemented!() }
            pub fn area(&self) -> f64 { unimplemented!() }
        }
    };

    let mut attrs = default_impl_attrs(ClassSystem::S7);
    attrs.s7_parent = Some("Shape".to_string());
    let parsed = ParsedImpl::parse(attrs, item_impl).unwrap();
    let wrapper = generate_s7_r_wrapper(&parsed);

    // parent = uses a placeholder; resolver replaces at wrapper write time
    assert!(
        wrapper.contains("Circle <- S7::new_class(\"Circle\", parent = .__MX_CLASS_REF_Shape__,")
    );

    for expected in [
        ".mx_class <- .__MX_CLASS_REF_CTOR.Shape__",
        "function(.ptr) .mx_class@constructor()",
        "S7::new_object(.mx_parent_part(.ptr = .ptr), .ptr = .ptr)",
        "S7::new_object(.mx_parent_part(.ptr = .val), .ptr = .val)",
    ] {
        assert!(
            wrapper.contains(expected),
            "missing `{expected}`:\n{wrapper}"
        );
    }

    // A subclass without a constructor wraps its pointer the same way.
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Circle {
            pub fn area(&self) -> f64 { unimplemented!() }
        }
    };
    let mut attrs = default_impl_attrs(ClassSystem::S7);
    attrs.s7_parent = Some("Shape".to_string());
    let parsed = ParsedImpl::parse(attrs, item_impl).unwrap();
    let wrapper = generate_s7_r_wrapper(&parsed);
    assert!(wrapper.contains("S7::new_object(.mx_parent_part(.ptr = .ptr), .ptr = .ptr)"));

    // A qualified parent from another package, possibly written by hand in R,
    // passes through verbatim; whether it is abstract is read from the class
    // object when the subclass is constructed.
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Circle {
            pub fn new(radius: f64) -> Self { unimplemented!() }
        }
    };
    let mut attrs = default_impl_attrs(ClassSystem::S7);
    attrs.s7_parent = Some("other.Base".to_string());
    let parsed = ParsedImpl::parse(attrs, item_impl.clone()).unwrap();
    let wrapper = generate_s7_r_wrapper(&parsed);
    assert!(
        wrapper.contains(r#".mx_class <- base::get("other.Base", envir = .miniextendr_namespace)"#)
    );

    let mut attrs = default_impl_attrs(ClassSystem::S7);
    attrs.s7_parent = Some("otherpkg::Base".to_string());
    let parsed = ParsedImpl::parse(attrs, item_impl).unwrap();
    let wrapper = generate_s7_r_wrapper(&parsed);
    assert!(
        wrapper.contains("Circle <- S7::new_class(\"Circle\", parent = otherpkg::Base,"),
        "{wrapper}"
    );
    assert!(wrapper.contains(".mx_class <- otherpkg::Base"), "{wrapper}");
}

#[test]
fn s7_parent_arguments_apply_to_both_constructor_paths() {
    // Argument order in the attribute does not matter. The class settings
    // must include the arguments so that split impls agree on the initializer.
    // The wrapper writer compares the parent by itself.
    let attrs = syn::parse_str(
        r#"s7(parent_args = "label = 'child', source = .ptr", parent = "otherpkg::Base")"#,
    )
    .unwrap();
    let parsed = ParsedImpl::parse(
        attrs,
        syn::parse_quote! {
            impl Child {
                pub fn new() -> Self { unimplemented!() }
            }
        },
    )
    .unwrap();
    assert_eq!(
        parsed.class_settings(),
        r#"s7(parent_args = "label = 'child', source = .ptr")"#
    );
    let wrapper = generate_s7_r_wrapper(&parsed);
    for expected in [
        ".mx_class <- otherpkg::Base",
        ".mx_parent_part <- function(.ptr) .mx_class@constructor(label = 'child', source = .ptr)",
        "S7::new_object(.mx_parent_part(.ptr = .ptr), .ptr = .ptr)",
        "S7::new_object(.mx_parent_part(.ptr = .val), .ptr = .val)",
    ] {
        assert!(
            wrapper.contains(expected),
            "missing {expected} in {wrapper}"
        );
    }
    assert!(!wrapper.contains("S7::prop_info("));
}

#[test]
fn s7_parent_arguments_require_one_nonempty_value() {
    for (input, message) in [
        (
            r#"s7(parent = "Base", parent_args = " ")"#,
            "must not be empty",
        ),
        (
            r#"s7(parent = "Base", parent_args = "x = 1", parent_args = "y = 2")"#,
            "duplicate",
        ),
    ] {
        let err = syn::parse_str::<ImplAttrs>(input).unwrap_err();
        assert!(err.to_string().contains(message), "{err}");
    }
}

/// The rendering for a type whose `RSubclass` impl names the parent is the
/// one of the attribute, with the parent's name left to the wrapper writer.
#[test]
fn typed_parent_renders_as_the_attribute_does() {
    let methods: [syn::ItemImpl; 2] = [
        syn::parse_quote! {
            /// A circle.
            impl Circle {
                pub fn new(radius: f64) -> Self { unimplemented!() }
                pub fn unit() -> Self { unimplemented!() }
                pub fn grow(&mut self, by: f64) { unimplemented!() }
                pub fn area(&self) -> f64 { unimplemented!() }
            }
        },
        syn::parse_quote! {
            impl Circle {
                pub fn area(&self) -> f64 { unimplemented!() }
            }
        },
    ];
    for (silent, named) in [
        ("s7", r#"s7(parent = "Shape")"#),
        ("s7(abstract)", r#"s7(parent = "Shape", abstract)"#),
        (
            r#"s7(parent_args = "x = 1")"#,
            r#"s7(parent = "Shape", parent_args = "x = 1")"#,
        ),
        ("r6", r#"r6(inherit = "Shape")"#),
        (
            "r6(portable = false, cloneable)",
            r#"r6(inherit = "Shape", portable = false, cloneable)"#,
        ),
    ] {
        for methods in &methods {
            let parse =
                |attrs| ParsedImpl::parse(syn::parse_str(attrs).unwrap(), methods.clone()).unwrap();
            let mut attribute = parse(named);
            let (attribute_text, None) = generate_class_wrapper(&mut attribute) else {
                panic!("a block that names its parent has one rendering");
            };
            let mut typed = parse(silent);
            let (plain, Some(subclass)) = generate_class_wrapper(&mut typed) else {
                panic!("a block that names no parent has a rendering for each case");
            };
            assert_eq!(typed.class_settings(), attribute.class_settings());
            assert!(typed.parent_name_mut().unwrap().is_none());

            let written = subclass.render().replace("11.__mx_parent__", "Shape__");
            assert_eq!(written, attribute_text.render());
            assert!(!plain.render().contains("__mx_parent"));
        }
    }

    // The other class systems have no parent, so there is nothing to choose.
    for system in ["env", "s3", "s4"] {
        let mut parsed =
            ParsedImpl::parse(syn::parse_str(system).unwrap(), methods[0].clone()).unwrap();
        assert!(generate_class_wrapper(&mut parsed).1.is_none());
    }
}

#[test]
fn s7_wrapper_abstract() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Shape {
            pub fn new() -> Self { unimplemented!() }
        }
    };

    let mut attrs = default_impl_attrs(ClassSystem::S7);
    attrs.s7_abstract = true;
    let parsed = ParsedImpl::parse(attrs, item_impl).unwrap();
    let wrapper = generate_s7_r_wrapper(&parsed);

    assert!(wrapper.contains("abstract = TRUE,"));
}

#[test]
fn s7_wrapper_defaults_no_parent_no_abstract() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl MyClass {
            pub fn new() -> Self { unimplemented!() }
        }
    };

    let parsed = parse_impl(ClassSystem::S7, item_impl);
    let wrapper = generate_s7_r_wrapper(&parsed);

    // No parent or abstract by default
    assert!(!wrapper.contains("parent ="));
    assert!(!wrapper.contains("abstract = TRUE"));
}
// endregion

// region: ImplAttrs parsing tests

#[test]
fn class_overrides_are_valid_r_bindings_in_every_system() {
    for system in ["env", "r6", "s3", "s4", "s7", "vctrs"] {
        for name in ["my-rec", "2d_point", "if", "", "...", "..1"] {
            let input = format!("{system}, class = {name:?}");
            let err = syn::parse_str::<ImplAttrs>(&input).expect_err(&input);
            assert!(err.to_string().contains("R class binding"), "{err}");
        }
        let attrs: ImplAttrs =
            syn::parse_str(&format!(r#"{system}, class = "Model.v2_a""#)).unwrap();
        assert_eq!(attrs.class_name.as_deref(), Some("Model.v2_a"));
    }
}

#[test]
fn parse_r6_with_options() {
    let attrs: ImplAttrs =
        syn::parse_str("r6(inherit = \"ParentClass\", cloneable, lock_class = true)").unwrap();
    assert_eq!(attrs.class_system, ClassSystem::R6);
    assert_eq!(attrs.r6_inherit, Some("ParentClass".to_string()));
    assert_eq!(attrs.r6_cloneable, Some(true));
    assert_eq!(attrs.r6_lock_class, Some(true));
    assert_eq!(attrs.r6_portable, None);
    assert_eq!(attrs.r6_lock_objects, None);
}

#[test]
fn parse_r6_plain() {
    let attrs: ImplAttrs = syn::parse_str("r6").unwrap();
    assert_eq!(attrs.class_system, ClassSystem::R6);
    assert_eq!(attrs.r6_inherit, None);
    assert_eq!(attrs.r6_cloneable, None);
}

#[test]
fn parse_s7_with_parent() {
    let attrs: ImplAttrs = syn::parse_str("s7(parent = \"Shape\")").unwrap();
    assert_eq!(attrs.class_system, ClassSystem::S7);
    assert_eq!(attrs.s7_parent, Some("Shape".to_string()));
    assert!(!attrs.s7_abstract);
}

#[test]
fn parse_s7_abstract() {
    let attrs: ImplAttrs = syn::parse_str("s7(abstract)").unwrap();
    assert_eq!(attrs.class_system, ClassSystem::S7);
    assert!(attrs.s7_abstract);
}

#[test]
fn parse_s7_parent_and_abstract() {
    let attrs: ImplAttrs = syn::parse_str("s7(parent = \"Base\", abstract)").unwrap();
    assert_eq!(attrs.class_system, ClassSystem::S7);
    assert_eq!(attrs.s7_parent, Some("Base".to_string()));
    assert!(attrs.s7_abstract);
}
// endregion

// region: r_data_accessors parsing tests

#[test]
fn parse_r6_with_r_data_accessors() {
    let attrs: ImplAttrs = syn::parse_str("r6(r_data_accessors)").unwrap();
    assert_eq!(attrs.class_system, ClassSystem::R6);
    assert_eq!(attrs.r_data_accessors, RDataAccessors::GetSet);
}

#[test]
fn parse_r6_with_r_data_accessors_and_options() {
    let attrs: ImplAttrs = syn::parse_str("r6(cloneable, lock_class, r_data_accessors)").unwrap();
    assert_eq!(attrs.class_system, ClassSystem::R6);
    assert_eq!(attrs.r_data_accessors, RDataAccessors::GetSet);
    assert_eq!(attrs.r6_cloneable, Some(true));
    assert_eq!(attrs.r6_lock_class, Some(true));
}

#[test]
fn parse_s7_with_r_data_accessors() {
    let attrs: ImplAttrs = syn::parse_str("s7(r_data_accessors)").unwrap();
    assert_eq!(attrs.class_system, ClassSystem::S7);
    assert_eq!(attrs.r_data_accessors, RDataAccessors::GetSet);
}

#[test]
fn parse_r6_without_r_data_accessors() {
    let attrs: ImplAttrs = syn::parse_str("r6(cloneable)").unwrap();
    assert_eq!(attrs.class_system, ClassSystem::R6);
    assert_eq!(attrs.r_data_accessors, RDataAccessors::Off);
}
// endregion

// region: R6 r_data_accessors wrapper generation test

#[test]
fn r6_wrapper_r_data_accessors() {
    let code: syn::ItemImpl = syn::parse_quote! {
        impl MyType {
            pub fn new() -> Self { Self }
        }
    };

    let mut attrs = default_impl_attrs(ClassSystem::R6);
    attrs.r_data_accessors = RDataAccessors::GetSet;
    let parsed = ParsedImpl::parse(attrs, code).unwrap();
    let wrapper = generate_r6_r_wrapper(&parsed);

    // Should contain the call to .rdata_active_bindings_MyType
    assert!(
        wrapper.contains(".rdata_active_bindings_MyType(MyType)"),
        "Expected .rdata_active_bindings_MyType(MyType) in:\n{}",
        wrapper
    );
}

#[test]
fn r6_wrapper_no_r_data_accessors() {
    let code: syn::ItemImpl = syn::parse_quote! {
        impl MyType {
            pub fn new() -> Self { Self }
        }
    };

    let attrs = default_impl_attrs(ClassSystem::R6);
    let parsed = ParsedImpl::parse(attrs, code).unwrap();
    let wrapper = generate_r6_r_wrapper(&parsed);

    // Should NOT contain the call to .rdata_active_bindings
    assert!(
        !wrapper.contains(".rdata_active_bindings"),
        "Should not have .rdata_active_bindings in:\n{}",
        wrapper
    );
}
// endregion

// region: S7 r_data_accessors wrapper generation test

#[test]
fn s7_wrapper_r_data_accessors() {
    let code: syn::ItemImpl = syn::parse_quote! {
        impl MyType {
            pub fn new() -> Self { Self }
        }
    };

    let mut attrs = default_impl_attrs(ClassSystem::S7);
    attrs.r_data_accessors = RDataAccessors::GetSet;
    let parsed = ParsedImpl::parse(attrs, code).unwrap();
    let wrapper = generate_s7_r_wrapper(&parsed);

    // Should use c(list(...), .rdata_properties_MyType) pattern
    assert!(
        wrapper.contains("properties = c(list("),
        "Expected 'properties = c(list(' in:\n{}",
        wrapper
    );
    assert!(
        wrapper.contains(".rdata_properties_MyType)"),
        "Expected '.rdata_properties_MyType)' in:\n{}",
        wrapper
    );
}

#[test]
fn s7_wrapper_no_r_data_accessors() {
    let code: syn::ItemImpl = syn::parse_quote! {
        impl MyType {
            pub fn new() -> Self { Self }
        }
    };

    let attrs = default_impl_attrs(ClassSystem::S7);
    let parsed = ParsedImpl::parse(attrs, code).unwrap();
    let wrapper = generate_s7_r_wrapper(&parsed);

    // Should use regular properties = list(...) pattern
    assert!(
        wrapper.contains("properties = list("),
        "Expected 'properties = list(' in:\n{}",
        wrapper
    );
    assert!(
        !wrapper.contains(".rdata_properties"),
        "Should not have .rdata_properties in:\n{}",
        wrapper
    );
}
// endregion

// region: Insta snapshot tests for R wrapper output stability
//
// These tests capture the full generated R wrapper output as snapshots.
// Run `cargo insta review` to review and accept changes after modifying codegen.

#[test]
fn snapshot_env_basic() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            /// Create a new counter
            /// @param value Initial value
            pub fn new(value: i32) -> Self { unimplemented!() }
            /// Get the current value
            pub fn get(&self) -> i32 { unimplemented!() }
            /// Increment by one
            pub fn increment(&mut self) { unimplemented!() }
            /// Add a value and return the result
            pub fn add(&mut self, n: i32) -> i32 { unimplemented!() }
            /// Create from string
            pub fn from_string(s: String) -> Self { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::Env, item_impl);
    insta::assert_snapshot!(generate_env_r_wrapper(&parsed));
}

#[test]
fn snapshot_env_defaults() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Widget {
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(defaults(step = "1L", verbose = "FALSE"))]
            pub fn update(&mut self, step: i32, verbose: bool) { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::Env, item_impl);
    insta::assert_snapshot!(generate_env_r_wrapper(&parsed));
}

/// Omittable choice parameters on methods (#1551): the formal keeps the
/// choice vector, the prelude skips the check for an omitted argument, and the
/// `.Call()` forwards the missing-argument sentinel.
#[test]
fn snapshot_env_match_arg_omitted() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Picker {
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(match_arg(mode), choices(color = "red, green"))]
            pub fn pick(&self, mode: Missing<Option<Mode>>, color: Missing<String>) -> String {
                unimplemented!()
            }
            #[miniextendr(match_arg_several_ok(modes))]
            pub fn pick_many(&self, modes: Missing<Vec<Mode>>) -> String { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::Env, item_impl);
    insta::assert_snapshot!(generate_env_r_wrapper(&parsed));
    let inline = parse_impl(
        ClassSystem::Env,
        syn::parse_quote! {
            impl Picker {
                pub fn new() -> Self { unimplemented!() }
                pub fn pick(
                    &self,
                    #[miniextendr(match_arg)] mode: Missing<Option<Mode>>,
                    #[miniextendr(choices("red", "green"))] color: Missing<String>,
                ) -> String { unimplemented!() }
                pub fn pick_many(
                    &self,
                    #[miniextendr(match_arg, several_ok)] modes: Missing<Vec<Mode>>,
                ) -> String { unimplemented!() }
            }
        },
    );
    assert_eq!(
        generate_env_r_wrapper(&parsed),
        generate_env_r_wrapper(&inline)
    );
}

/// The formal of a single-choice `Missing<..>` parameter reads as omitted in
/// every class system (#2152): the prelude compares the argument with it once,
/// into `.mx_absent_<p>` (#2182), skips the check for a flagged value, and
/// the `.Call()` argument forwards the sentinel for it. A `several_ok` list
/// keeps the plain forwarding.
#[test]
fn method_choice_formal_reads_as_omitted_in_each_class_system() {
    let placeholder =
        crate::match_arg_keys::choices_placeholder("C_miniextendr_macros_Picker__pick", "mode");
    for system in [
        ClassSystem::Env,
        ClassSystem::R6,
        ClassSystem::S3,
        ClassSystem::S4,
        ClassSystem::S7,
        ClassSystem::Vctrs,
    ] {
        // A vctrs impl takes static methods only.
        let code = if system == ClassSystem::Vctrs {
            syn::parse_quote! {
                impl Picker {
                    #[miniextendr(match_arg(mode), choices(color = "red, green"))]
                    pub fn pick(mode: Missing<Mode>, color: Missing<Either<String, f64>>) -> String {
                        unimplemented!()
                    }
                    #[miniextendr(match_arg_several_ok(modes))]
                    pub fn pick_many(modes: Missing<Vec<Mode>>) -> String { unimplemented!() }
                }
            }
        } else {
            syn::parse_quote! {
                impl Picker {
                    #[miniextendr(match_arg(mode), choices(color = "red, green"))]
                    pub fn pick(&self, mode: Missing<Mode>, color: Missing<Either<String, f64>>) -> String {
                        unimplemented!()
                    }
                    #[miniextendr(match_arg_several_ok(modes))]
                    pub fn pick_many(&self, modes: Missing<Vec<Mode>>) -> String { unimplemented!() }
                }
            }
        };
        let parsed = parse_impl(system, code);
        let wrapper = match system {
            ClassSystem::Env => generate_env_r_wrapper(&parsed),
            ClassSystem::R6 => generate_r6_r_wrapper(&parsed),
            ClassSystem::S3 => generate_s3_r_wrapper(&parsed),
            ClassSystem::S4 => generate_s4_r_wrapper(&parsed),
            ClassSystem::S7 => generate_s7_r_wrapper(&parsed),
            ClassSystem::Vctrs => generate_vctrs_r_wrapper(&parsed),
        };
        for line in [
            format!(".mx_absent_mode <- missing(mode) || identical(mode, {placeholder})"),
            format!(
                "if (!.mx_absent_mode) mode <- .miniextendr_match_arg(mode, {placeholder}, \"mode\""
            ),
            "if (.mx_absent_mode) quote(expr=) else mode".to_string(),
            ".mx_absent_color <- missing(color) || identical(color, c(\"red\", \"green\"))"
                .to_string(),
            "if (!.mx_absent_color && (is.character(color) || is.factor(color))) \
             color <- .miniextendr_match_arg(color"
                .to_string(),
            "if (.mx_absent_color) quote(expr=) else color".to_string(),
            "if (!missing(modes)) modes <- .miniextendr_match_arg_several(modes".to_string(),
            "if (missing(modes)) quote(expr=) else modes".to_string(),
        ] {
            assert!(
                wrapper.contains(&line),
                "{system:?}: missing `{line}` in:\n{wrapper}"
            );
        }
        for flag in [".mx_absent_mode", ".mx_absent_color"] {
            crate::tests::assert_absent_flag_bound(&wrapper, flag);
        }
        assert!(
            !wrapper.contains("identical(modes"),
            "{system:?}:\n{wrapper}"
        );
    }
}

/// An S7 property getter / setter lambda runs no prelude, so it reads no
/// `.mx_absent_<p>` flag (#2182): a `Missing<..>` choice parameter of the
/// setter is forwarded as omitted only when it is (`without_prelude`).
#[test]
fn s7_property_lambdas_read_no_absent_flag() {
    let parsed = parse_impl(
        ClassSystem::S7,
        syn::parse_quote! {
            impl Dial {
                pub fn new() -> Self { unimplemented!() }
                #[miniextendr(s7(getter, prop = "mode"))]
                pub fn get_mode(&self) -> String { unimplemented!() }
                #[miniextendr(s7(setter, prop = "mode"), match_arg(value))]
                pub fn set_mode(&mut self, value: Missing<Mode>) { unimplemented!() }
            }
        },
    );
    let wrapper = generate_s7_r_wrapper(&parsed);
    assert!(
        wrapper.contains("self@.ptr, if (missing(value)) quote(expr=) else value)"),
        "{wrapper}"
    );
    assert!(!wrapper.contains(".mx_absent_"), "{wrapper}");
}

/// `defaults(p = ...)` on a method's `Missing<T>` parameter (#2161) in every
/// class system: the formal shows the default, the `.Call()` argument tests
/// `missing()` only (no `identical()` against the default), and the
/// undocumented parameter gets the omission note.
#[test]
fn method_missing_default_in_each_class_system() {
    for system in [
        ClassSystem::Env,
        ClassSystem::R6,
        ClassSystem::S3,
        ClassSystem::S4,
        ClassSystem::S7,
        ClassSystem::Vctrs,
    ] {
        // A vctrs impl takes static methods only.
        let code = if system == ClassSystem::Vctrs {
            syn::parse_quote! {
                impl Fitter {
                    #[miniextendr(defaults(tol = "1e-8", weights = "NULL"))]
                    pub fn fit(tol: Missing<f64>, weights: Missing<Option<Vec<f64>>>) -> f64 {
                        unimplemented!()
                    }
                }
            }
        } else {
            syn::parse_quote! {
                impl Fitter {
                    #[miniextendr(defaults(tol = "1e-8", weights = "NULL"))]
                    pub fn fit(&self, tol: Missing<f64>, weights: Missing<Option<Vec<f64>>>) -> f64 {
                        unimplemented!()
                    }
                }
            }
        };
        let parsed = parse_impl(system, code);
        let wrapper = match system {
            ClassSystem::Env => generate_env_r_wrapper(&parsed),
            ClassSystem::R6 => generate_r6_r_wrapper(&parsed),
            ClassSystem::S3 => generate_s3_r_wrapper(&parsed),
            ClassSystem::S4 => generate_s4_r_wrapper(&parsed),
            ClassSystem::S7 => generate_s7_r_wrapper(&parsed),
            ClassSystem::Vctrs => generate_vctrs_r_wrapper(&parsed),
        };
        for line in [
            "tol = 1e-8, weights = NULL",
            "if (missing(tol)) quote(expr=) else tol, if (missing(weights)) quote(expr=) else weights",
        ] {
            assert!(
                wrapper.contains(line),
                "{system:?}: missing `{line}` in:\n{wrapper}"
            );
        }
        assert!(!wrapper.contains("identical("), "{system:?}:\n{wrapper}");
        // An S4 method has no usage entry, so no argument docs.
        assert_eq!(
            wrapper
                .matches(crate::miniextendr_fn::MISSING_DEFAULT_PARAM_DOC)
                .count(),
            if system == ClassSystem::S4 { 0 } else { 2 },
            "{system:?}:\n{wrapper}"
        );
    }
}

/// A method's choice parameter under `Missing<..>` refuses a default, as on a
/// standalone function (#2161).
#[test]
fn method_missing_choice_refuses_default() {
    for item_impl in [
        syn::parse_quote! {
            impl S {
                #[miniextendr(match_arg(mode), defaults(mode = "\"Safe\""))]
                pub fn pick(&self, mode: Missing<Mode>) {}
            }
        },
        syn::parse_quote! {
            impl S {
                #[miniextendr(choices(level = "low, high"), defaults(level = "\"low\""))]
                pub fn pick(&self, level: Missing<String>) {}
            }
        },
    ] {
        let err = ParsedImpl::parse(default_impl_attrs(ClassSystem::Env), item_impl)
            .expect_err("rejected")
            .to_string();
        assert!(err.starts_with("`Missing<..>` parameter `"), "{err}");
        assert!(
            err.contains("with match_arg/choices cannot have a default"),
            "{err}"
        );
    }
}

/// `no_default(p)` on a method's choice parameters (#1828): each formal is the
/// bare name, while the prelude still spells the choice list out (the
/// placeholder for `match_arg`) and the `.Call()` still forwards the
/// missing-argument sentinel for `Missing<..>`.
#[test]
fn snapshot_env_match_arg_no_default() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Picker {
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(match_arg(mode), choices(color = "red, green"), no_default(mode, color))]
            pub fn pick(&self, mode: Missing<Mode>, color: String) -> String {
                unimplemented!()
            }
            #[miniextendr(no_default(modes), match_arg_several_ok(modes))]
            pub fn pick_many(&self, modes: Missing<Option<Either<Vec<Mode>, DataFrame>>>) -> String {
                unimplemented!()
            }
        }
    };
    let parsed = parse_impl(ClassSystem::Env, item_impl);
    let wrapper = generate_env_r_wrapper(&parsed);
    assert!(
        wrapper.contains("function(mode, color)"),
        "bare choice formals:\n{wrapper}"
    );
    assert!(
        wrapper.contains("function(modes)"),
        "bare several_ok formal:\n{wrapper}"
    );
    insta::assert_snapshot!(wrapper);
}

/// Under `no_default(p)` a method's generated choice text keeps the other
/// accepted values and drops the omission note (#1828).
#[test]
fn method_no_default_choice_text_drops_the_omission_note() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Picker {
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(choices(color = "red, green"), no_default(color))]
            pub fn pick(&self, color: Missing<Option<String>>) -> String { unimplemented!() }
        }
    };
    let wrapper = generate_r6_r_wrapper(&parse_impl(ClassSystem::R6, item_impl));
    assert!(
        wrapper.contains("@param color One of \"red\", \"green\", or NULL."),
        "{wrapper}"
    );
    assert!(!wrapper.contains("omitting the argument"), "{wrapper}");
    assert!(wrapper.contains("function(color)"), "{wrapper}");
}

#[test]
fn method_aliases_follow_their_named_literal_parameters() {
    let item = syn::parse_quote! {
        impl Picker {
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(
                aliases(level(middle = "mid"), colors(grey = "gray", listed = false)),
                choices_several_ok(colors = "red, gray"),
                choices(level = "low, mid")
            )]
            pub fn pick(&self, level: String, colors: Vec<String>) {}
        }
    };
    let wrapper = generate_env_r_wrapper(&parse_impl(ClassSystem::Env, item));
    assert!(
        wrapper.contains(
            r#"aliases = base::c("middle" = "mid"), listed = " (or \"middle\" for \"mid\")""#
        ),
        "{wrapper}"
    );
    assert!(
        wrapper.contains(r#"aliases = base::c("grey" = "gray"))"#),
        "{wrapper}"
    );
}

#[test]
fn method_choice_options_require_a_real_choice_parameter() {
    for (attr, expected) in [
        (
            quote::quote!(aliases(other(middle = "mid"))),
            "non-existent parameter `other`",
        ),
        (
            quote::quote!(aliases(level(middle = "mid"))),
            "requires literal `choices(...)`",
        ),
        (
            quote::quote!(
                match_arg(level),
                choices(level = "low, mid"),
                aliases(level(middle = "mid"))
            ),
            "without `match_arg`",
        ),
        (
            quote::quote!(choices(level = "low, mid"), aliases(level(middle = "high"))),
            "not a choice",
        ),
        (
            quote::quote!(option(other = "pkg.level")),
            "non-existent parameter `other`",
        ),
        (
            quote::quote!(option(level = "pkg.level")),
            "requires `match_arg` or `choices(...)`",
        ),
        (
            quote::quote!(
                choices(level = "low, high"),
                option(level = "a", level = "b")
            ),
            "only one R option",
        ),
    ] {
        let item = syn::parse_quote! {
            impl Picker {
                #[miniextendr(#attr)]
                pub fn pick(&self, level: String) {}
            }
        };
        let err = ParsedImpl::parse(default_impl_attrs(ClassSystem::Env), item).unwrap_err();
        assert!(err.to_string().contains(expected), "{err}");
    }
}

/// A method reads an option where a standalone wrapper does: in front of the
/// parameter's first explicit guard, or of its own choice check when it has
/// no guard, so `level` is refused before `tint` is evaluated (#2254).
#[test]
fn method_option_is_read_at_its_parameters_first_check() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Picker {
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(
                choices(level = "low, high", tint = "light, dark"),
                option(level = "pkg.level", tint = "pkg.tint"),
                no_na(level)
            )]
            pub fn pick(&self, level: String, tint: Option<String>) -> String { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::Env, item_impl);
    let wrapper = generate_env_r_wrapper(&parsed);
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

/// The setter branch of an R6 active binding has the setter's guards but no
/// choice check, so the option of a parameter without a guard is read there,
/// once, before the `.Call()`.
#[test]
fn r6_active_binding_setter_reads_its_choice_option() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Gauge {
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(r6(active))]
            pub fn level(&self) -> String { unimplemented!() }
            #[miniextendr(
                r6(setter, prop = "level"),
                choices(level = "low, high"),
                option(level = "pkg.level")
            )]
            pub fn set_level(&mut self, level: String) { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let wrapper = generate_r6_r_wrapper(&parsed);
    let active = wrapper
        .split("$set(\"active\"")
        .nth(1)
        .expect("wrapper must contain an active binding $set call");
    let read = ".mx_option <- if (missing(value) || is.null(value)) base::getOption(\"pkg.level\")\n\
                \x20   .mx_option_value <- if (!is.null(.mx_option)) ";
    assert_eq!(active.matches(read).count(), 1, "{active}");
    assert!(
        active.find(read) < active.find(".val <- .Call(C_miniextendr_macros_Gauge__set_level"),
        "{active}"
    );
}

/// The method-level `no_default(p)` is refused where it cannot apply (#1828):
/// on a parameter that is no choice, with a `defaults(p = ...)`, and on a
/// name that is no parameter. Each message names the parameter.
#[test]
fn method_no_default_errors() {
    let parse_err = |item_impl: syn::ItemImpl| {
        ParsedImpl::parse(default_impl_attrs(ClassSystem::Env), item_impl)
            .expect_err("rejected")
            .to_string()
    };
    let err = parse_err(syn::parse_quote! {
        impl S {
            #[miniextendr(no_default(n))]
            pub fn take(&self, n: i32) {}
        }
    });
    assert!(
        err.contains(
            "`no_default(n)` on parameter `n`, which is neither `match_arg` nor `choices`"
        ),
        "{err}"
    );
    let err = parse_err(syn::parse_quote! {
        impl S {
            #[miniextendr(choices(mode = "a, b"), no_default(mode), defaults(mode = "\"a\""))]
            pub fn take(&self, mode: String) {}
        }
    });
    assert!(
        err.contains(
            "cannot combine `no_default(mode)` and `defaults(mode = ...)` on parameter `mode`"
        ),
        "{err}"
    );
    let err = parse_err(syn::parse_quote! {
        impl S {
            #[miniextendr(match_arg(mode), no_default(mdoe))]
            pub fn take(&self, mode: Mode) {}
        }
    });
    assert!(
        err.contains("no_default/inherits/not_inherits/no_na/range/finite/(no_)preconditions references non-existent parameter `mdoe`"),
        "{err}"
    );
}

/// `several_ok` choice lists with another kind of value on a method (#1612):
/// the prelude matches only character or factor input (behind `!missing()`
/// for the omittable one), and the formals keep the choice vectors.
#[test]
fn snapshot_env_match_arg_several_either() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Picker {
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(match_arg_several_ok(modes), choices_several_ok(tags = "a, b"))]
            pub fn pick(
                &self,
                modes: Either<Vec<Mode>, DataFrame>,
                tags: Missing<Either<Vec<String>, f64>>,
            ) -> String {
                unimplemented!()
            }
        }
    };
    let parsed = parse_impl(ClassSystem::Env, item_impl);
    insta::assert_snapshot!(generate_env_r_wrapper(&parsed));
}

/// A method's `choices(...)` parameter gets the same auto `@param` text as a
/// standalone function's (`One of "a", "b"` plus the layer suffix), and a
/// `match_arg` one the write-time placeholder, on every generator that
/// auto-documents method params (S3, S7 generic shortcut, R6).
#[test]
fn method_choice_params_get_choice_text() {
    let item_impl = || -> syn::ItemImpl {
        syn::parse_quote! {
            impl Picker {
                pub fn new() -> Self { unimplemented!() }
                #[miniextendr(match_arg(mode), choices(color = "red, green"), choices_several_ok(tags = "a, b"))]
                pub fn pick(
                    &self,
                    mode: Missing<Option<Mode>>,
                    color: Missing<String>,
                    tags: Vec<String>,
                ) -> String {
                    unimplemented!()
                }
            }
        }
    };
    let color = "@param color One of \"red\", \"green\"; omitting the argument or passing the whole list means no choice.";
    let tags = "@param tags One or more of \"a\", \"b\".";
    let mode = "@param mode .__MX_MATCH_ARG_PARAM_DOC_C_miniextendr_macros_Picker__pick.mode.";
    for (class_system, wrapper) in [
        (
            ClassSystem::S3,
            generate_s3_r_wrapper(&parse_impl(ClassSystem::S3, item_impl())),
        ),
        (
            ClassSystem::S7,
            generate_s7_r_wrapper(&parse_impl(ClassSystem::S7, item_impl())),
        ),
        (
            ClassSystem::R6,
            generate_r6_r_wrapper(&parse_impl(ClassSystem::R6, item_impl())),
        ),
    ] {
        for line in [color, tags, mode] {
            assert!(
                wrapper.contains(line),
                "{class_system:?}: missing `{line}` in:\n{wrapper}"
            );
        }
    }

    // Env methods have no usage section: the same text is a `\describe` item,
    // and no `@param` line is emitted.
    let env = generate_env_r_wrapper(&parse_impl(ClassSystem::Env, item_impl()));
    let pick_block = env
        .split("# Picker::pick ")
        .nth(1)
        .and_then(|rest| rest.split("Picker$pick <- function(").next())
        .expect("Picker$pick block");
    for item in [
        "\\item{\\code{color}}{One of \"red\", \"green\"; omitting the argument or passing the whole list means no choice.}",
        "\\item{\\code{tags}}{One or more of \"a\", \"b\".}",
        "\\item{\\code{mode}}{.__MX_MATCH_ARG_PARAM_DOC_C_miniextendr_macros_Picker__pick.mode.}",
    ] {
        assert!(
            pick_block.contains(item),
            "Env: missing `{item}` in:\n{env}"
        );
    }
    assert!(
        !pick_block.contains("@param"),
        "Env: no @param line in:\n{env}"
    );
}

/// Commas inside a choice vector belong to the default. Each constructor
/// argument gets its own entry without treating a choice as a formal.
#[test]
fn constructor_choice_defaults_keep_their_commas() {
    let item: syn::ItemImpl = syn::parse_quote! {
        impl Picker {
            #[miniextendr(choices(color = "red, green, blue"))]
            pub fn new(color: String, size: i32) -> Self { unimplemented!() }
        }
    };
    for wrapper in [
        generate_r6_r_wrapper(&parse_impl(ClassSystem::R6, item.clone())),
        generate_s7_r_wrapper(&parse_impl(ClassSystem::S7, item)),
    ] {
        assert!(
            wrapper.contains(r#"@param color One of "red", "green", "blue"."#),
            "{wrapper}"
        );
        assert!(!wrapper.contains("@param \""), "{wrapper}");
    }
}

/// S3 and vctrs constructors document their own formals on the class block:
/// choice text for a choice parameter (the same line a method gets),
/// `(undocumented)` for a plain one.
#[test]
fn constructor_choice_params_get_choice_text() {
    // An S3 constructor returns `Self`, a vctrs one the vector payload.
    let item_impl = |ret: syn::Type| -> syn::ItemImpl {
        syn::parse_quote! {
            impl Picker {
                #[miniextendr(match_arg(mode), choices(color = "red, green"))]
                pub fn new(mode: Missing<Option<Mode>>, color: Missing<String>, size: i32) -> #ret {
                    unimplemented!()
                }
            }
        }
    };
    let lines = [
        "#' @param mode .__MX_MATCH_ARG_PARAM_DOC_C_miniextendr_macros_Picker__new.mode.",
        "#' @param color One of \"red\", \"green\"; omitting the argument or passing the whole list means no choice.",
        "#' @param size (undocumented)",
    ];
    let mut vctrs_attrs = default_impl_attrs(ClassSystem::Vctrs);
    vctrs_attrs.vctrs_attrs = VctrsAttrs {
        kind: VctrsKind::Vctr,
        base: Some("double".to_string()),
        inherit_base_type: None,
        ptype: None,
        abbr: None,
    };
    for (class_system, wrapper) in [
        (
            ClassSystem::S3,
            generate_s3_r_wrapper(&parse_impl(
                ClassSystem::S3,
                item_impl(syn::parse_quote!(Self)),
            )),
        ),
        (
            ClassSystem::Vctrs,
            generate_vctrs_r_wrapper(
                &ParsedImpl::parse(vctrs_attrs, item_impl(syn::parse_quote!(Vec<f64>))).unwrap(),
            ),
        ),
    ] {
        let class_block = wrapper
            .split("new_picker <- function(")
            .next()
            .expect("constructor block");
        for line in lines {
            assert!(
                class_block.contains(&format!("{line}\n")),
                "{class_system:?}: missing `{line}` in:\n{wrapper}"
            );
        }
        let export = class_block.find("#' @export").expect("@export");
        assert!(
            class_block.find(lines[2]).expect("size") < export,
            "{class_system:?}: @param after @export in:\n{wrapper}"
        );
    }
}

/// A method's choice parameters come out in signature order: first the
/// `match_arg` checks, then the `choices` ones, each group in the order of the
/// signature, the same as a standalone function. The C helpers of the
/// `match_arg` parameters follow the signature too. The per-parameter map is a
/// `HashMap`, whose order differs between maps (and between compiler runs), so
/// before this the wrapper text could change from one build to the next. Each
/// parse builds a new map; twenty parses of these five parameters coming out
/// in signature order by chance would be about one in 12^20.
#[test]
fn method_choice_params_emit_in_signature_order() {
    let position = |haystack: &str, needle: &str| {
        haystack
            .find(needle)
            .unwrap_or_else(|| panic!("missing `{needle}` in:\n{haystack}"))
    };
    for _ in 0..20 {
        let parsed = parse_impl(
            ClassSystem::Env,
            syn::parse_quote! {
                impl Picker {
                    pub fn new() -> Self { unimplemented!() }
                    #[miniextendr(match_arg(zeta, alpha, mid), choices(omega = "x, y", beta = "p, q"))]
                    pub fn pick(
                        &self,
                        zeta: Mode,
                        omega: String,
                        alpha: Mode,
                        beta: String,
                        mid: Mode,
                    ) -> String {
                        unimplemented!()
                    }
                }
            },
        );

        let wrapper = generate_env_r_wrapper(&parsed);
        let prelude: Vec<usize> = ["zeta", "alpha", "mid", "omega", "beta"]
            .iter()
            .map(|name| position(&wrapper, &format!("{name} <- .miniextendr_match_arg")))
            .collect();
        assert!(
            prelude.is_sorted(),
            "prelude out of signature order:\n{wrapper}"
        );

        let tokens = c_wrapper_tokens(&parsed, "pick");
        let method = parsed
            .methods
            .iter()
            .find(|m| m.sig.ident == "pick")
            .unwrap();
        let c_ident = method.c_wrapper_ident(&parsed.type_ident).to_string();
        let entries: Vec<usize> = ["zeta", "alpha", "mid"]
            .iter()
            .map(|name| {
                let placeholder = crate::match_arg_keys::choices_placeholder(&c_ident, name);
                position(&tokens, &placeholder)
            })
            .collect();
        assert!(
            entries.is_sorted(),
            "match_arg entries out of signature order:\n{tokens}"
        );
        assert!(!tokens.contains("__match_arg_choices__"));
        assert!(!tokens.contains("choices_sexp"));
        assert!(tokens.contains("MX_MATCH_ARG_CHOICES"));
        assert!(tokens.contains("MX_MATCH_ARG_PARAM_DOCS"));
    }
}

#[test]
fn snapshot_r6_basic() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            /// Create a new counter
            /// @param value Initial value
            pub fn new(value: i32) -> Self { unimplemented!() }
            /// Get the current value
            pub fn get(&self) -> i32 { unimplemented!() }
            /// Increment by one
            pub fn increment(&mut self) { unimplemented!() }
            /// Create from value (static factory)
            pub fn from_value(v: i32) -> Self { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::R6, item_impl);
    insta::assert_snapshot!(generate_r6_r_wrapper(&parsed));
}

#[test]
fn snapshot_r6_with_options() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Child {
            pub fn new() -> Self { unimplemented!() }
            pub fn greet(&self) -> String { unimplemented!() }
        }
    };
    let mut attrs = default_impl_attrs(ClassSystem::R6);
    attrs.r6_inherit = Some("ParentClass".to_string());
    attrs.r6_cloneable = Some(true);
    attrs.r6_lock_class = Some(true);
    let parsed = ParsedImpl::parse(attrs, item_impl).unwrap();
    insta::assert_snapshot!(generate_r6_r_wrapper(&parsed));
}

#[test]
fn snapshot_r6_active_bindings() {
    // Pins the combined getter/setter active-binding emission: the setter
    // branch must carry the standalone setter's precondition guards
    // (renamed to the binding's `value` formal) and both branches must guard
    // the `.Call()` result against transported Rust conditions (audit
    // 2026-07-06 finding 4).
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Temperature {
            /// Create a new temperature.
            /// @param celsius Temperature in Celsius.
            pub fn new(celsius: f64) -> Self { unimplemented!() }
            /// Temperature in Celsius.
            #[miniextendr(r6(active))]
            pub fn celsius(&self) -> f64 { unimplemented!() }
            /// Set the temperature in Celsius.
            #[miniextendr(r6(setter, prop = "celsius"))]
            pub fn set_celsius(&mut self, value: f64) { unimplemented!() }
            /// Temperature in Fahrenheit (read-only).
            #[miniextendr(r6(active))]
            pub fn fahrenheit(&self) -> f64 { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::R6, item_impl);
    insta::assert_snapshot!(generate_r6_r_wrapper(&parsed));
}

#[test]
fn snapshot_r6_private_methods() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Secure {
            pub fn new() -> Self { unimplemented!() }
            pub fn public_api(&self) -> i32 { unimplemented!() }
            fn internal_compute(&self) -> i32 { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::R6, item_impl);
    insta::assert_snapshot!(generate_r6_r_wrapper(&parsed));
}

#[test]
fn snapshot_s3_basic() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new(value: i32) -> Self { unimplemented!() }
            pub fn get(&self) -> i32 { unimplemented!() }
            pub fn increment(&mut self) { unimplemented!() }
            pub fn zero() -> Self { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::S3, item_impl);
    insta::assert_snapshot!(generate_s3_r_wrapper(&parsed));
}

#[test]
fn snapshot_s4_basic() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new(value: i32) -> Self { unimplemented!() }
            pub fn get(&self) -> i32 { unimplemented!() }
            pub fn increment(&mut self) { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::S4, item_impl);
    insta::assert_snapshot!(generate_s4_r_wrapper(&parsed));
}

#[test]
fn snapshot_s7_basic() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new(value: i32) -> Self { unimplemented!() }
            pub fn get(&self) -> i32 { unimplemented!() }
            pub fn increment(&mut self) { unimplemented!() }
            pub fn from_parts(a: i32, b: i32) -> Self { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::S7, item_impl);
    insta::assert_snapshot!(generate_s7_r_wrapper(&parsed));
}

#[test]
fn snapshot_s7_properties() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Range {
            pub fn new(start: f64, end: f64) -> Self { unimplemented!() }

            #[miniextendr(s7(getter))]
            pub fn length(&self) -> f64 { unimplemented!() }

            #[miniextendr(s7(getter, prop = "midpoint"))]
            pub fn get_midpoint(&self) -> f64 { unimplemented!() }

            #[miniextendr(s7(setter, prop = "midpoint"))]
            pub fn set_midpoint(&mut self, value: f64) { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::S7, item_impl);
    insta::assert_snapshot!(generate_s7_r_wrapper(&parsed));
}

/// Snapshot: S7 class with `r_data_accessors` and NO impl-block properties.
/// Verifies that the sidecar prop docs placeholder is emitted.
#[test]
fn snapshot_s7_sidecar_only_props() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl SidecarOnly {
            pub fn new(value: i32) -> Self { unimplemented!() }
        }
    };
    let mut attrs = default_impl_attrs(ClassSystem::S7);
    attrs.r_data_accessors = RDataAccessors::GetSet;
    let parsed = ParsedImpl::parse(attrs, item_impl).unwrap();
    insta::assert_snapshot!(generate_s7_r_wrapper(&parsed));
}

/// Snapshot: S7 class with `r_data_accessors` AND impl-block properties.
/// Verifies impl-block @prop lines come first, then sidecar placeholder.
#[test]
fn snapshot_s7_sidecar_and_impl_props() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Mixed {
            pub fn new(x: f64) -> Self { unimplemented!() }

            /// The computed length.
            #[miniextendr(s7(getter))]
            pub fn length(&self) -> f64 { unimplemented!() }
        }
    };
    let mut attrs = default_impl_attrs(ClassSystem::S7);
    attrs.r_data_accessors = RDataAccessors::GetSet;
    let parsed = ParsedImpl::parse(attrs, item_impl).unwrap();
    insta::assert_snapshot!(generate_s7_r_wrapper(&parsed));
}

/// Snapshot: S7 class with constructor params that have defaults and varargs.
/// In-scope NIT from #379: constructor-param @param doc coverage for these cases.
#[test]
fn snapshot_s7_prop_tags_with_defaults_and_varargs() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl WithDefaults {
            /// Constructor with defaults.
            /// @param name Character name.
            /// @param ... Additional parameters.
            pub fn new(name: String, scale: f64, mode: Option<i32>) -> Self { unimplemented!() }

            #[miniextendr(s7(getter))]
            pub fn name(&self) -> String { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::S7, item_impl);
    insta::assert_snapshot!(generate_s7_r_wrapper(&parsed));
}

/// Snapshot: S7 class with documented impl-block properties.
/// Verifies that getter doc comments are propagated to @prop lines.
#[test]
fn snapshot_s7_documented_props() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Documented {
            pub fn new() -> Self { unimplemented!() }

            /// The integer count value.
            #[miniextendr(s7(getter))]
            pub fn count(&self) -> i32 { unimplemented!() }

            #[miniextendr(s7(setter))]
            pub fn count(&mut self, value: i32) { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::S7, item_impl);
    insta::assert_snapshot!(generate_s7_r_wrapper(&parsed));
}

/// Snapshot: S7 class where a getter has a multi-paragraph doc comment.
/// Verifies that paragraph 2+ is preserved in the @prop line (fix for #579).
#[test]
fn snapshot_s7_prop_multi_paragraph_doc() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl MultiParaProp {
            pub fn new(start: f64, end: f64) -> Self { unimplemented!() }

            /// Computed length of the range.
            ///
            /// This is a read-only computed property.
            /// It returns end minus start.
            #[miniextendr(s7(getter))]
            pub fn length(&self) -> f64 { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::S7, item_impl);
    let output = generate_s7_r_wrapper(&parsed);
    // Multi-paragraph doc: para 1 on @prop line, para 2 as continuation
    assert!(
        output.contains("@prop length Computed length of the range"),
        "first paragraph missing from @prop: {}",
        output
    );
    assert!(
        output.contains("read-only computed property"),
        "second paragraph missing from @prop continuation: {}",
        output
    );
}

#[test]
fn snapshot_vctrs_vctr() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Percent {
            pub fn new(x: f64) -> Vec<f64> { unimplemented!() }
            // Static methods only — &self not allowed on vctrs impls
            pub fn value(amounts: Vec<f64>) -> Vec<f64> { unimplemented!() }
            pub fn scale(amounts: Vec<f64>, factor: f64) -> Vec<f64> { unimplemented!() }
        }
    };
    let vctrs_attrs = VctrsAttrs {
        kind: VctrsKind::Vctr,
        base: Some("double".to_string()),
        inherit_base_type: Some(false),
        ptype: None,
        abbr: Some("pct".to_string()),
    };
    let mut attrs = default_impl_attrs(ClassSystem::Vctrs);
    attrs.vctrs_attrs = vctrs_attrs;
    let parsed = ParsedImpl::parse(attrs, item_impl).unwrap();
    insta::assert_snapshot!(generate_vctrs_r_wrapper(&parsed));
}

#[test]
fn snapshot_vctrs_rcrd() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Rational {
            pub fn new(n: i32, d: i32) -> Vec<i32> { unimplemented!() }
            // Static helper — &self not allowed on vctrs impls
            pub fn numerator(n: Vec<i32>) -> Vec<i32> { unimplemented!() }
        }
    };
    let vctrs_attrs = VctrsAttrs {
        kind: VctrsKind::Rcrd,
        base: None,
        inherit_base_type: None,
        ptype: None,
        abbr: Some("rat".to_string()),
    };
    let mut attrs = default_impl_attrs(ClassSystem::Vctrs);
    attrs.vctrs_attrs = vctrs_attrs;
    let parsed = ParsedImpl::parse(attrs, item_impl).unwrap();
    insta::assert_snapshot!(generate_vctrs_r_wrapper(&parsed));
}
// endregion

// region: internal / noexport export-control (audit A10)

fn simple_counter_impl() -> syn::ItemImpl {
    syn::parse_quote! {
        impl Counter {
            pub fn new(value: i32) -> Self { unimplemented!() }
            pub fn get(&self) -> i32 { unimplemented!() }
        }
    }
}

/// Audit A10: a `#[miniextendr(<class>, noexport)]` impl block must produce no
/// Rd contribution at all — its class-doc block carries `@noRd` and no
/// `@title`/`@name`/`@rdname`, and no `@export` anywhere.
#[test]
fn class_generators_noexport_suppresses_all_rd() {
    type Gen = fn(&ParsedImpl) -> String;
    let cases: &[(ClassSystem, Gen)] = &[
        (ClassSystem::Env, generate_env_r_wrapper as Gen),
        (ClassSystem::R6, generate_r6_r_wrapper as Gen),
        (ClassSystem::S3, generate_s3_r_wrapper as Gen),
        (ClassSystem::S4, generate_s4_r_wrapper as Gen),
        (ClassSystem::S7, generate_s7_r_wrapper as Gen),
    ];
    for (class_system, generator) in cases {
        let mut attrs = default_impl_attrs(*class_system);
        attrs.noexport = true;
        let parsed = ParsedImpl::parse(attrs, simple_counter_impl()).unwrap();
        let wrapper = generator(&parsed);

        assert!(
            wrapper.contains("@noRd"),
            "{class_system:?}: noexport must emit @noRd, got:\n{wrapper}"
        );
        assert!(
            !wrapper.contains("@rdname") && !wrapper.contains("@title"),
            "{class_system:?}: noexport must not emit @rdname/@title (no Rd contribution), got:\n{wrapper}"
        );
        assert!(
            !wrapper.contains("@keywords internal"),
            "{class_system:?}: noexport must not add @keywords internal, got:\n{wrapper}"
        );
        // Env keeps `@export` ONLY for the `$.<Class>` / `[[.<Class>` dispatch
        // S3 methods (S3method() entries, required for the class to function);
        // S3-class noexport drops even dispatch registration (see #431), and
        // tells roxygen2 so.
        if !matches!(class_system, ClassSystem::Env) {
            assert!(
                wrapper
                    .lines()
                    .filter(|line| line.starts_with("#' @export"))
                    .all(|line| *class_system == ClassSystem::S3
                        && line == "#' @exportS3Method NULL"),
                "{class_system:?}: noexport must not emit @export, got:\n{wrapper}"
            );
        }
    }
}

/// Companion: `#[miniextendr(<class>, internal)]` stays documented — the
/// class-doc block keeps `@rdname` and gains `@keywords internal`; no plain
/// class-level `@export`.
#[test]
fn class_generators_internal_stays_documented() {
    type Gen = fn(&ParsedImpl) -> String;
    let cases: &[(ClassSystem, Gen)] = &[
        (ClassSystem::Env, generate_env_r_wrapper as Gen),
        (ClassSystem::R6, generate_r6_r_wrapper as Gen),
        (ClassSystem::S3, generate_s3_r_wrapper as Gen),
        (ClassSystem::S4, generate_s4_r_wrapper as Gen),
        (ClassSystem::S7, generate_s7_r_wrapper as Gen),
    ];
    for (class_system, generator) in cases {
        let mut attrs = default_impl_attrs(*class_system);
        attrs.internal = true;
        let parsed = ParsedImpl::parse(attrs, simple_counter_impl()).unwrap();
        let wrapper = generator(&parsed);

        assert!(
            wrapper.contains("@rdname"),
            "{class_system:?}: internal must keep @rdname (stays documented), got:\n{wrapper}"
        );
        assert!(
            wrapper.contains("@keywords internal"),
            "{class_system:?}: internal must add @keywords internal, got:\n{wrapper}"
        );
        assert!(
            !wrapper.contains("@noRd"),
            "{class_system:?}: internal must NOT emit @noRd, got:\n{wrapper}"
        );
    }
}

/// The S4 generator strips the auto-added class-level `@export` by popping the
/// last ClassDocBuilder line. With `internal` set the builder emits no
/// `@export`, so a blind pop used to delete `@keywords internal` instead —
/// regression guard for the conditional pop.
#[test]
fn s4_internal_keeps_keywords_internal_on_class_block() {
    let mut attrs = default_impl_attrs(ClassSystem::S4);
    attrs.internal = true;
    let parsed = ParsedImpl::parse(attrs, simple_counter_impl()).unwrap();
    let wrapper = generate_s4_r_wrapper(&parsed);

    let set_class_pos = wrapper
        .find("methods::setClass")
        .expect("setClass must be emitted");
    let class_block = &wrapper[..set_class_pos];
    assert!(
        class_block.contains("@keywords internal"),
        "S4 internal class block must keep @keywords internal, got:\n{class_block}"
    );
}

// endregion

// region: consuming `self` receivers (#1432) and fallible in-place steps (#1433)

fn consuming_builder_impl() -> syn::ItemImpl {
    syn::parse_quote! {
        impl Builder {
            pub fn new() -> Self { unimplemented!() }
            /// `self -> Self`: written back into the same handle.
            pub fn with_step(mut self, v: i32) -> Self { unimplemented!() }
            /// `self -> Result<Self, E>`: runs on a clone, overwritten on Ok.
            pub fn try_step(mut self, v: i32) -> Result<Self, String> { unimplemented!() }
            /// `self -> Option<Self>`.
            pub fn maybe_step(mut self, v: i32) -> Option<Self> { unimplemented!() }
            /// Terminal consume: the handle is left consumed.
            pub fn finish(self) -> i32 { unimplemented!() }
            /// Fallible in-place (#1433).
            pub fn checked_bump(&mut self, v: i32) -> Result<&mut Self, String> { unimplemented!() }
            /// Option in-place (#1433).
            pub fn maybe_bump(&mut self, v: i32) -> Option<&mut Self> { unimplemented!() }
        }
    }
}

/// `#[miniextendr(postfix = "_impl")]` on a method appends to the Rust name
/// for the R-facing method (#1451); `r_name` still wins when both paths are
/// compared, and unannotated methods keep the Rust name.
#[test]
fn method_postfix_renames_the_r_method() {
    let parsed = parse_impl(
        ClassSystem::S3,
        syn::parse_quote! {
            impl Widget {
                pub fn new(n: i32) -> Self { unimplemented!() }
                #[miniextendr(postfix = "_impl")]
                pub fn bump(&self, by: i32) -> i32 { unimplemented!() }
                #[miniextendr(r_name = "peek_at")]
                pub fn peek(&self) -> i32 { unimplemented!() }
                pub fn plain(&self) -> i32 { unimplemented!() }
            }
        },
    );
    let name = |n: &str| {
        parsed
            .methods
            .iter()
            .find(|m| m.ident == n)
            .unwrap()
            .r_method_name()
    };
    assert_eq!(name("bump"), "bump_impl");
    assert_eq!(name("peek"), "peek_at");
    assert_eq!(name("plain"), "plain");

    let wrapper = generate_s3_r_wrapper(&parsed);
    assert!(
        wrapper.contains("bump_impl.Widget <- function(x, by, ...)"),
        "{wrapper}"
    );
    assert!(!wrapper.contains("bump.Widget <- function"), "{wrapper}");
    // `r_name` on an S3 instance method also names the generic (previously
    // the Rust ident leaked through `generic_name()`).
    assert!(
        wrapper.contains("peek_at.Widget <- function(x, ...)"),
        "{wrapper}"
    );
    assert!(!wrapper.contains("peek.Widget <- function"), "{wrapper}");
    // The C symbol keeps the Rust name.
    let tokens = c_wrapper_tokens(&parsed, "bump");
    assert!(tokens.contains("Widget__bump"), "{tokens}");
    assert!(!tokens.contains("bump_impl"), "{tokens}");
}

/// `postfix` cannot combine with another naming source on a method.
#[test]
fn method_postfix_validation() {
    let err = ParsedImpl::parse(
        default_impl_attrs(ClassSystem::S3),
        syn::parse_quote! {
            impl Widget {
                #[miniextendr(postfix = "_impl", r_name = "bump2")]
                pub fn bump(&self, by: i32) -> i32 { unimplemented!() }
            }
        },
    )
    .expect_err("postfix + r_name must fail");
    assert!(
        err.to_string().contains("both set the R method name"),
        "{err}"
    );

    let err = ParsedImpl::parse(
        default_impl_attrs(ClassSystem::S3),
        syn::parse_quote! {
            impl Widget {
                #[miniextendr(s3(generic = "format"), postfix = "_impl")]
                pub fn bump(&self, by: i32) -> i32 { unimplemented!() }
            }
        },
    )
    .expect_err("postfix + generic must fail");
    assert!(err.to_string().contains("`postfix` and `generic`"), "{err}");

    let err = ParsedImpl::parse(
        default_impl_attrs(ClassSystem::S3),
        syn::parse_quote! {
            impl Widget {
                #[miniextendr(postfix = "")]
                pub fn bump(&self, by: i32) -> i32 { unimplemented!() }
            }
        },
    )
    .expect_err("empty postfix must fail");
    assert!(err.to_string().contains("must not be empty"), "{err}");
}

/// Snapshot the slots independently of unrelated class boilerplate. Constructors
/// and statics have separate emitters in each of the six class systems.
#[test]
fn impl_call_none_covers_constructors_statics_and_guards() {
    let mut calls = Vec::new();
    for system in ["env", "r6", "s3", "s4", "s7", "vctrs"] {
        let attrs = syn::parse_str(&format!("{system}, call = none, preconditions")).unwrap();
        let methods: syn::ItemImpl = if system == "vctrs" {
            syn::parse_quote! {
                impl Score {
                    pub fn new(n: i32) -> Vec<i32> { unimplemented!() }
                    pub fn limit(n: i32) -> i32 { n }
                }
            }
        } else {
            syn::parse_quote! {
                impl Score {
                    pub fn new(n: i32) -> Self { unimplemented!() }
                    pub fn limit(n: i32) -> i32 { n }
                }
            }
        };
        let mut parsed = ParsedImpl::parse(attrs, methods).unwrap();
        let wrapper = generate_class_wrapper(&mut parsed).0.render();
        for line in wrapper.lines().filter(|line| line.contains(".Call(")) {
            calls.push(format!("{system} {}", line.trim()));
        }
        assert!(
            wrapper.contains(".miniextendr_raise_condition(.val, NULL)"),
            "{wrapper}"
        );
        assert!(
            wrapper.contains(".miniextendr_value(.val, NULL)"),
            "{wrapper}"
        );
        assert!(
            wrapper.contains("\"must have length 1\", NULL)"),
            "{wrapper}"
        );
    }
    insta::assert_snapshot!(calls.join("\n"));
}

#[test]
fn method_call_none_overrides_dispatch_without_affecting_siblings() {
    let mut parsed = parse_impl(
        ClassSystem::S3,
        syn::parse_quote! {
            impl Score {
                #[miniextendr(s3(call = none), choices(label = "low,high"), dots = empty)]
                pub fn select(&self, label: String) -> i32 { unimplemented!() }
                #[miniextendr(call = "none", as = "character")]
                pub fn text(&self) -> String { unimplemented!() }
                pub fn read(&self) -> i32 { unimplemented!() }
            }
        },
    );
    let wrapper = generate_class_wrapper(&mut parsed).0.render();
    for expected in [
        "Score__select, .call = FALSE",
        "Score__text, .call = FALSE",
        "Score__read, .call = environment()",
        ".miniextendr_value(.val, environment())",
        ".miniextendr_value(.val, NULL)",
    ] {
        assert!(wrapper.contains(expected), "{expected}: {wrapper}");
    }
    for helper in [".miniextendr_match_arg(", ".miniextendr_check_dots("] {
        assert!(
            wrapper
                .lines()
                .any(|line| line.contains(helper) && line.contains("NULL")),
            "{wrapper}"
        );
    }
}

#[test]
fn r6_active_setter_and_lambda_calls_are_independent() {
    let parsed = parse_impl(
        ClassSystem::R6,
        syn::parse_quote! {
            impl Score {
                #[miniextendr(r6(active))]
                pub fn value(&self) -> f64 { unimplemented!() }
                #[miniextendr(r6(setter, prop = "value"), call = none)]
                pub fn set_value(&mut self, n: f64) { unimplemented!() }
                #[miniextendr(r6(finalize), call = none)]
                pub fn close(&mut self) {}
                #[miniextendr(r6(deep_clone), call = none)]
                pub fn clone_field(&self, name: &str, value: SEXP) -> SEXP { value }
            }
        },
    );
    let wrapper = generate_r6_r_wrapper(&parsed);
    for expected in [
        "Score__value, .call = sys.call()",
        "Score__set_value, .call = FALSE, private$.ptr, value",
        ".miniextendr_arg_error(\"value\", \"must be double\", NULL)",
        "Score__close, .call = FALSE",
        "Score__clone_field, .call = FALSE",
    ] {
        assert!(wrapper.contains(expected), "{expected}: {wrapper}");
    }
}

#[test]
fn s7_call_none_includes_properties_converters_and_shortcuts() {
    let parsed = ParsedImpl::parse(
        syn::parse_quote!(s7, call = none),
        syn::parse_quote! {
            impl Score {
                #[miniextendr(s7(getter, prop = "score"))]
                pub fn get_score(&self) -> f64 { unimplemented!() }
                #[miniextendr(s7(setter, prop = "score"))]
                pub fn set_score(&mut self, value: f64) { unimplemented!() }
                #[miniextendr(s7(validate, prop = "score"))]
                pub fn validate_score(value: f64) -> Result<(), String> { unimplemented!() }
                #[miniextendr(s7(convert_from = "Point"))]
                pub fn from_point(p: Point) -> Self { unimplemented!() }
                #[miniextendr(s7(convert_to = "Point"))]
                pub fn to_point(&self) -> Point { unimplemented!() }
                pub fn read(&self) -> i32 { unimplemented!() }
            }
        },
    )
    .unwrap();
    let wrapper = generate_s7_r_wrapper(&parsed);
    for method in [
        "get_score",
        "set_score",
        "validate_score",
        "from_point",
        "to_point",
    ] {
        assert!(
            wrapper.contains(&format!("Score__{method}, .call = FALSE")),
            "{wrapper}"
        );
    }
    assert_eq!(
        wrapper.matches("Score__read, .call = FALSE").count(),
        2,
        "{wrapper}"
    );
    assert!(!wrapper.contains(".val, sys.call()"), "{wrapper}");
}

#[test]
fn impl_call_option_requires_none_and_rejects_duplicates() {
    for (attrs, expected) in [
        ("r6, call = caller", "call = none"),
        ("env, call = wrapper", "call = none"),
        ("s3, call = none, call = none", "more than once"),
    ] {
        let err = syn::parse_str::<ImplAttrs>(attrs).err().unwrap();
        assert!(err.to_string().contains(expected), "{err}");
    }
}

/// `call = caller` is a standalone-fn option; on a method it is rejected with a
/// message that names the alternative rather than the generic unknown-option list.
#[test]
fn method_call_caller_is_rejected_clearly() {
    for code in [
        quote::quote! {
            impl Widget {
                #[miniextendr(noexport, call = caller)]
                pub fn bump(&self, by: i32) -> i32 { unimplemented!() }
            }
        },
        quote::quote! {
            impl Widget {
                #[miniextendr(s3(call = caller))]
                pub fn bump(&self, by: i32) -> i32 { unimplemented!() }
            }
        },
    ] {
        let err = ParsedImpl::parse(
            default_impl_attrs(ClassSystem::S3),
            syn::parse2(code).unwrap(),
        )
        .expect_err("call = caller on a method must fail");
        assert!(
            err.to_string().contains("only supported on standalone"),
            "{err}"
        );
    }
}

/// `#[miniextendr(serde_error(..))]` on a method swaps the `Err` arm from the
/// runtime probe to a direct `serde_err_parts` call carrying the options
/// (#1449, #1457, #2207); methods without it keep the probe, whose serde arm is
/// automatic under the `serde` feature.
#[test]
fn method_serde_error_selects_serde_err_parts() {
    let parsed = parse_impl(
        ClassSystem::S3,
        syn::parse_quote! {
            impl Checker {
                pub fn new(max: f64) -> Self { unimplemented!() }
                #[miniextendr(serde_error(prefix = "engine"))]
                pub fn check(&self, v: f64) -> Result<f64, EngineError> { unimplemented!() }
                #[miniextendr(serde_error(tag = "type", prefix = "engine"))]
                pub fn check_unit(&self, v: f64) -> Result<(), EngineError> { unimplemented!() }
                #[miniextendr(serde_error(skip("message"), rename(source = "cause")))]
                pub fn parse(&self, v: f64) -> Result<f64, EngineError> { unimplemented!() }
                #[miniextendr(serde_error(shape = ENGINE))]
                pub fn shaped(&self, v: f64) -> Result<f64, EngineError> { unimplemented!() }
                #[miniextendr(serde_error(shape = ENGINE, as_double("n")))]
                pub fn shaped_own(&self, v: f64) -> Result<f64, EngineError> { unimplemented!() }
                #[miniextendr(serde_error(shape = Self::SHAPE))]
                pub fn shaped_self(&self, v: f64) -> Result<f64, EngineError> { unimplemented!() }
                pub fn plain(&self, v: f64) -> Result<f64, EngineError> { unimplemented!() }
                pub fn probe(&self, v: f64) -> Result<f64, String> { unimplemented!() }
            }
        },
    );
    let flat = |name: &str| -> String {
        c_wrapper_tokens(&parsed, name)
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect()
    };

    let tokens = flat("check");
    assert!(tokens.contains("serde_err_parts"), "{tokens}");
    assert!(!tokens.contains("__mx_result_err_parts"), "{tokens}");
    assert!(
        tokens.contains("SerdeErrorShape::new().prefix(\"engine\");"),
        "{tokens}"
    );
    assert!(
        tokens.contains(
            "__mx_declared_serde_shape!(__mx_err,crate::__MiniextendrInitMarker),&__MX_SERDE_ERROR_SHAPE])"
        ),
        "{tokens}"
    );

    let tokens = flat("check_unit");
    assert!(
        tokens.contains("SerdeErrorShape::new().tag(\"type\").prefix(\"engine\");"),
        "{tokens}"
    );

    // skip / rename land on the inline shape (#1457).
    let tokens = flat("parse");
    assert!(
        tokens.contains(".skip(&[\"message\"]).rename(&[(\"source\",\"cause\")]);"),
        "{tokens}"
    );

    // A named shape, alone and before the method's own options (#2207).
    let tokens = flat("shaped");
    assert!(
        tokens.contains(
            "__mx_declared_serde_shape!(__mx_err,crate::__MiniextendrInitMarker),&ENGINE])"
        ),
        "{tokens}"
    );
    assert!(!tokens.contains("__MX_SERDE_ERROR_SHAPE"), "{tokens}");
    let tokens = flat("shaped_own");
    assert!(
        tokens.contains("SerdeErrorShape::new().as_double(&[\"n\"]);"),
        "{tokens}"
    );
    assert!(
        tokens.contains("__mx_declared_serde_shape!(__mx_err,crate::__MiniextendrInitMarker),&ENGINE,&__MX_SERDE_ERROR_SHAPE])"),
        "{tokens}"
    );
    // `Self::` names the impl's type: the C wrapper is a free function.
    let tokens = flat("shaped_self");
    assert!(
        tokens.contains(
            "__mx_declared_serde_shape!(__mx_err,crate::__MiniextendrInitMarker),&Checker::SHAPE])"
        ),
        "{tokens}"
    );

    // No attribute: the probe, with the crate prefix for its serde arms and
    // the crate marker a declared shape is keyed by.
    for name in ["plain", "probe"] {
        let tokens = c_wrapper_tokens(&parsed, name);
        assert!(tokens.contains("__mx_result_err_parts"), "{name}: {tokens}");
        assert!(
            tokens.contains("__MiniextendrInitMarker"),
            "{name}: marker: {tokens}"
        );
        assert!(
            tokens.contains("_error\""),
            "{name}: prefix literal: {tokens}"
        );
        assert!(!tokens.contains("serde_err_parts"), "{name}: {tokens}");
    }
}

/// The `as_*` and `shape` options parse at both method spellings,
/// `#[miniextendr(serde_error(..))]` and `#[miniextendr(s3(serde_error(..)))]`,
/// with the same batched refusals (#2207).
#[test]
fn method_serde_error_as_options_and_refusals() {
    for attr in [
        quote::quote!(serde_error(shape = ENGINE, as_integer("n"))),
        quote::quote!(s3(serde_error(shape = ENGINE, as_integer("n")))),
    ] {
        let parsed = parse_impl(
            ClassSystem::S3,
            syn::parse_quote! {
                impl Checker {
                    pub fn new(max: f64) -> Self { unimplemented!() }
                    #[miniextendr(#attr)]
                    pub fn check(&self, v: f64) -> Result<f64, EngineError> { unimplemented!() }
                }
            },
        );
        let tokens: String = c_wrapper_tokens(&parsed, "check")
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        assert!(
            tokens.contains("SerdeErrorShape::new().as_integer(&[\"n\"]);"),
            "{attr}: {tokens}"
        );
        assert!(
            tokens.contains("__mx_declared_serde_shape!(__mx_err,crate::__MiniextendrInitMarker),&ENGINE,&__MX_SERDE_ERROR_SHAPE])"),
            "{attr}: {tokens}"
        );
    }

    for attr in [
        quote::quote!(serde_error(as_integer("n"), as_double("n"), skip("n"))),
        quote::quote!(s3(serde_error(as_integer("n"), as_double("n"), skip("n")))),
    ] {
        let text = attr.to_string();
        let err = ParsedImpl::parse(
            default_impl_attrs(ClassSystem::S3),
            syn::parse_quote! {
                impl Checker {
                    #[miniextendr(#attr)]
                    pub fn check(&self, v: f64) -> Result<f64, String> { unimplemented!() }
                }
            },
        )
        .err()
        .unwrap_or_else(|| panic!("`{text}` must fail"));
        let messages: Vec<String> = err.into_iter().map(|e| e.to_string()).collect();
        assert_eq!(
            messages,
            [
                "serde_error names `n` in both as_integer and as_double; a field has one R type",
                "serde_error names `n` in both as_integer and skip; a skipped field has no R type",
            ],
            "{text}"
        );
    }
}

/// `serde_error(..)` needs an `Err` arm to act on, contradicts `unwrap_in_r`,
/// and is not a switch: the bare flag and the boolean forms are rejected.
#[test]
fn method_serde_error_validation() {
    for attr in [
        quote::quote!(serde_error),
        quote::quote!(serde_error = true),
        quote::quote!(serde_error = false),
    ] {
        let attrs = default_impl_attrs(ClassSystem::S3);
        let text = attr.to_string();
        let err = ParsedImpl::parse(
            attrs,
            syn::parse_quote! {
                impl Checker {
                    #[miniextendr(#attr)]
                    pub fn check(&self, v: f64) -> Result<f64, String> { unimplemented!() }
                }
            },
        )
        .err()
        .unwrap_or_else(|| panic!("`{text}` must fail"));
        assert!(err.to_string().contains("is not a switch"), "{text}: {err}");
    }

    let attrs = default_impl_attrs(ClassSystem::S3);
    let err = ParsedImpl::parse(
        attrs,
        syn::parse_quote! {
            impl Checker {
                #[miniextendr(serde_error(prefix = "p"))]
                pub fn check(&self, v: f64) -> f64 { unimplemented!() }
            }
        },
    )
    .expect_err("non-Result output must fail");
    assert!(
        err.to_string()
            .contains("requires a `Result<T, E>` return type"),
        "{err}"
    );

    let attrs = default_impl_attrs(ClassSystem::S3);
    let err = ParsedImpl::parse(
        attrs,
        syn::parse_quote! {
            impl Checker {
                #[miniextendr(serde_error(prefix = "p"), unwrap_in_r)]
                pub fn check(&self, v: f64) -> Result<f64, String> { unimplemented!() }
            }
        },
    )
    .expect_err("serde_error + unwrap_in_r must fail");
    assert!(
        err.to_string()
            .contains("cannot be used with `unwrap_in_r`"),
        "{err}"
    );
}

fn c_wrapper_tokens(parsed: &ParsedImpl, name: &str) -> String {
    let method = parsed.methods.iter().find(|m| m.ident == name).unwrap();
    crate::miniextendr_impl::generate_method_c_wrapper(parsed, method)
        .unwrap()
        .0
        .to_string()
}

/// Every consuming receiver is an instance method (has `self_sexp`), none is
/// mistaken for a finalizer or a constructor, and the parse succeeds without
/// any marker attribute.
#[test]
fn consuming_self_receivers_parse_as_instance_methods() {
    let parsed = parse_impl(ClassSystem::S3, consuming_builder_impl());
    for name in ["with_step", "try_step", "maybe_step", "finish"] {
        let m = parsed.methods.iter().find(|m| m.ident == name).unwrap();
        assert_eq!(m.env, ReceiverKind::Value, "{name}");
        assert!(
            m.env.is_instance(),
            "{name}: consuming receiver is an instance method"
        );
        assert!(
            !m.is_finalizer(),
            "{name}: finalizer is never inferred from the receiver"
        );
        assert!(!m.is_constructor(parsed.class_system), "{name}");
    }
    assert!(parsed.finalizer().is_none());
    let names: Vec<_> = parsed
        .instance_methods()
        .map(|m| m.ident.to_string())
        .collect();
    for name in [
        "with_step",
        "try_step",
        "maybe_step",
        "finish",
        "checked_bump",
        "maybe_bump",
    ] {
        assert!(
            names.contains(&name.to_string()),
            "{name} missing from instance methods: {names:?}"
        );
    }
}

/// `self -> Self` moves the value out, writes the result back, and returns the
/// same handle; the R strategy is the chainable one (no re-wrap).
#[test]
fn consuming_self_returning_self_writes_back_same_handle() {
    let parsed = parse_impl(ClassSystem::S3, consuming_builder_impl());
    let tokens = c_wrapper_tokens(&parsed, "with_step");
    assert!(tokens.contains("take_for_consuming"), "{tokens}");
    assert!(tokens.contains("restore_after_consuming"), "{tokens}");
    assert!(
        !tokens.contains("ExternalPtr :: new"),
        "must not mint a new handle: {tokens}"
    );
    let m = parsed
        .methods
        .iter()
        .find(|m| m.ident == "with_step")
        .unwrap();
    assert_eq!(
        crate::ReturnStrategy::for_method(m),
        crate::ReturnStrategy::ChainableMutation
    );
    let wrapper = generate_s3_r_wrapper(&parsed);
    assert!(
        wrapper.contains("with_step.Builder <- function(x, v, ...)"),
        "{wrapper}"
    );
}

/// `self -> Result<Self, E>` / `Option<Self>` clone the stored value and
/// overwrite on success; `Err` raises through the Result error path and `None`
/// gives `NULL`.
#[test]
fn consuming_self_fallible_clones_and_overwrites_on_success() {
    let parsed = parse_impl(ClassSystem::R6, consuming_builder_impl());
    let tokens = c_wrapper_tokens(&parsed, "try_step");
    assert!(tokens.contains("clone_for_consuming"), "{tokens}");
    assert!(
        tokens.contains("__mx_result_err_parts"),
        "Err must raise through the classed result_err path: {tokens}"
    );
    assert!(
        !tokens.contains("take_for_consuming"),
        "fallible step must not empty the slot: {tokens}"
    );
    let tokens = c_wrapper_tokens(&parsed, "maybe_step");
    assert!(tokens.contains("clone_for_consuming"), "{tokens}");
    assert!(!tokens.contains("NONE_ERR"), "None gives NULL: {tokens}");
    for name in ["try_step", "maybe_step"] {
        let m = parsed.methods.iter().find(|m| m.ident == name).unwrap();
        assert_eq!(
            crate::ReturnStrategy::for_method(m),
            crate::ReturnStrategy::ChainableMutation,
            "{name}: consuming builder returns the receiver"
        );
    }
    let wrapper = generate_r6_r_wrapper(&parsed);
    assert!(
        !wrapper.contains("invisible(self)"),
        "receiver tails are visible by default (#1213): {wrapper}"
    );
    assert!(wrapper.lines().any(|l| l.trim() == "self"), "{wrapper}");
}

/// A terminal `self -> T` moves the value out and converts the result; the
/// slot is left consumed (no write-back).
#[test]
fn consuming_self_terminal_takes_value_without_write_back() {
    let parsed = parse_impl(ClassSystem::Env, consuming_builder_impl());
    let tokens = c_wrapper_tokens(&parsed, "finish");
    assert!(tokens.contains("take_for_consuming"), "{tokens}");
    assert!(!tokens.contains("restore_after_consuming"), "{tokens}");
    let m = parsed.methods.iter().find(|m| m.ident == "finish").unwrap();
    assert_eq!(
        crate::ReturnStrategy::for_method(m),
        crate::ReturnStrategy::Direct
    );
}

/// `&mut self -> Result<&mut Self, E>` / `Option<&mut Self>` (#1433) use the
/// self-handle strategy instead of falling through to `IntoR` (E0277).
#[test]
fn fallible_self_ref_builders_use_self_handle() {
    let parsed = parse_impl(ClassSystem::S3, consuming_builder_impl());
    let checked = parsed
        .methods
        .iter()
        .find(|m| m.ident == "checked_bump")
        .unwrap();
    assert!(checked.returns_result_self_ref());
    assert!(!checked.returns_self_ref());
    let maybe = parsed
        .methods
        .iter()
        .find(|m| m.ident == "maybe_bump")
        .unwrap();
    assert!(maybe.returns_option_self_ref());
    for name in ["checked_bump", "maybe_bump"] {
        let tokens = c_wrapper_tokens(&parsed, name);
        assert!(tokens.contains("self_sexp"), "{name}: {tokens}");
        assert!(
            !tokens.contains("IntoR :: try_into_sexp (__result)"),
            "{name} must not route the borrow through IntoR: {tokens}"
        );
        let m = parsed.methods.iter().find(|m| m.ident == name).unwrap();
        assert_eq!(
            crate::ReturnStrategy::for_method(m),
            crate::ReturnStrategy::ChainableMutation,
            "{name}"
        );
    }
    let tokens = c_wrapper_tokens(&parsed, "checked_bump");
    assert!(tokens.contains("__mx_result_err_parts"), "{tokens}");
    let tokens = c_wrapper_tokens(&parsed, "maybe_bump");
    assert!(!tokens.contains("NONE_ERR"), "None gives NULL: {tokens}");
    // The receiver doesn't stand in for `None`'s `NULL`.
    let wrapper = generate_s3_r_wrapper(&parsed);
    let maybe_bump = &wrapper[wrapper.find("maybe_bump.").expect("maybe_bump method")..];
    let guard = maybe_bump.find("if (is.null(.val)) return(NULL)");
    let chain = maybe_bump.find("\n  x\n");
    assert!(
        guard.is_some() && guard < chain,
        "guard before the receiver: {maybe_bump}"
    );
}

/// The former escape hatch (`constructor` on a `self` method) is a clear error
/// now that consuming steps need no marker.
#[test]
fn constructor_marker_on_consuming_self_is_rejected() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Builder {
            #[miniextendr(constructor)]
            pub fn with_step(mut self, v: i32) -> Result<Self, String> { unimplemented!() }
        }
    };
    let err = ParsedImpl::parse(default_impl_attrs(ClassSystem::S3), item_impl)
        .expect_err("constructor on self receiver must be rejected")
        .to_string();
    assert!(
        err.contains("takes `self` and is marked `constructor`"),
        "got: {err}"
    );
    assert!(err.contains("writes its result back"), "got: {err}");
}

/// Smart-pointer receivers cannot be handed over by the wrapper.
#[test]
fn smart_pointer_self_receiver_is_rejected() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Builder {
            pub fn consume(self: Box<Self>) -> i32 { unimplemented!() }
        }
    };
    let err = ParsedImpl::parse(default_impl_attrs(ClassSystem::S3), item_impl)
        .expect_err("Box<Self> receiver must be rejected")
        .to_string();
    assert!(err.contains("unsupported receiver type"), "got: {err}");
}

/// `self: Self` is the same as bare `self`.
#[test]
fn typed_self_value_receiver_is_consuming() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Builder {
            pub fn with_step(self: Self, v: i32) -> Self { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::S3, item_impl);
    let m = parsed
        .methods
        .iter()
        .find(|m| m.ident == "with_step")
        .unwrap();
    assert_eq!(m.env, ReceiverKind::Value);
    assert!(c_wrapper_tokens(&parsed, "with_step").contains("restore_after_consuming"));
}

// endregion

// region: per-method @rdname override (#1438)

/// A method-level `/// @rdname other` must win over the class default on every
/// class system, and must be emitted exactly once per wrapper block. The class
/// doc block still targets the class page; the S3 generic guard block is named
/// after the method (`generic.Class`), so it follows the method onto the split
/// page rather than leaving that alias on two pages.
#[test]
fn method_level_rdname_overrides_class_default_all_systems() {
    type Gen = fn(&ParsedImpl) -> String;
    let cases: &[(ClassSystem, Gen)] = &[
        (ClassSystem::Env, generate_env_r_wrapper as Gen),
        (ClassSystem::R6, generate_r6_r_wrapper as Gen),
        (ClassSystem::S3, generate_s3_r_wrapper as Gen),
        (ClassSystem::S4, generate_s4_r_wrapper as Gen),
        (ClassSystem::S7, generate_s7_r_wrapper as Gen),
    ];
    for (class_system, generator) in cases {
        let item_impl: syn::ItemImpl = syn::parse_quote! {
            impl Counter {
                pub fn new(value: i32) -> Self { unimplemented!() }
                /// Read the value.
                /// @rdname counter_get
                pub fn get(&self) -> i32 { unimplemented!() }
                /// Static helper.
                /// @rdname counter_zero
                pub fn zero() -> i32 { unimplemented!() }
            }
        };
        let parsed = parse_impl(*class_system, item_impl);
        let wrapper = generator(&parsed);

        // R6 instance methods are `Class$set(...)` blocks that roxygen2 folds
        // into the class block, so their `@rdname` is dropped (they always
        // document on the class page). S3 emits two blocks per instance method
        // (the generic guard, named `get.Counter`, and the method itself) and
        // both move to the split page. S7 emits the method
        // and a direct-call shortcut, which must follow the same page too.
        let expected_get = match class_system {
            ClassSystem::R6 => 0,
            ClassSystem::S3 | ClassSystem::S7 => 2,
            _ => 1,
        };
        assert_eq!(
            wrapper.matches("#' @rdname counter_get").count(),
            expected_get,
            "{class_system:?}: instance method @rdname override, got:\n{wrapper}"
        );
        assert_eq!(
            wrapper.matches("#' @rdname counter_zero").count(),
            1,
            "{class_system:?}: static method @rdname override must appear exactly once, got:\n{wrapper}"
        );
        // A split page needs its own @title (method prose is demoted to
        // @description and the class page no longer supplies one); the
        // generator injects the structural R name on the method block.
        // At least: class block + each split method block. (The S3 generic
        // guard drops its filler title on a split page so the method's wins.)
        let split_method_blocks = if matches!(class_system, ClassSystem::R6) {
            0
        } else {
            1
        };
        let min_titles = 1 + split_method_blocks + 1;
        assert!(
            wrapper.matches("#' @title ").count() >= min_titles,
            "{class_system:?}: split pages must carry a structural @title, got:\n{wrapper}"
        );
        assert!(
            wrapper.contains("#' @rdname Counter"),
            "{class_system:?}: class doc block must keep the class page, got:\n{wrapper}"
        );
    }
}

/// The `@rdname` value of the first `#' @rdname` line after `needle`.
fn rdname_after<'a>(wrapper: &'a str, needle: &str) -> &'a str {
    let start = wrapper
        .find(needle)
        .unwrap_or_else(|| panic!("missing `{needle}` in:\n{wrapper}"));
    wrapper[start..]
        .lines()
        .find_map(|l| l.strip_prefix("#' @rdname "))
        .unwrap_or_else(|| panic!("no @rdname after `{needle}` in:\n{wrapper}"))
}

/// The S3 generic guard is documented under the method's own name
/// (`get.Counter`, class-qualified so classes sharing a generic don't collide
/// on `\alias{get}`), which is exactly the alias the method block produces. A
/// method that splits onto its own page must take the guard block with it:
/// leaving the guard on the class page puts `\alias{get.Counter}` on two Rd
/// files, which `R CMD check` reports as "Rd files with duplicated alias".
/// Methods without an `@rdname` keep the class-page shape unchanged.
#[test]
fn s3_generic_guard_follows_split_method_page() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new(value: i32) -> Self { unimplemented!() }
            /// Read the value.
            /// @rdname counter_get
            pub fn get(&self) -> i32 { unimplemented!() }
            /// Bump the value.
            pub fn increment(&mut self) { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::S3, item_impl);
    let wrapper = generate_s3_r_wrapper(&parsed);

    // Split method: guard block and method block both target the split page.
    assert_eq!(
        rdname_after(&wrapper, "#' @name get.Counter"),
        "counter_get",
        "generic guard for a split method must follow it, got:\n{wrapper}"
    );
    assert_eq!(
        wrapper.matches("#' @rdname counter_get").count(),
        2,
        "guard block + method block on the split page, got:\n{wrapper}"
    );
    // The guard's filler title is dropped there so the method's structural
    // title (`get.Counter`) is the page title; the generic is still exported.
    assert!(
        !wrapper.contains("#' @title S3 generic for `get`"),
        "split guard block must not carry the filler title, got:\n{wrapper}"
    );
    assert!(
        wrapper.contains("#' @title get.Counter"),
        "split page keeps the method's structural title, got:\n{wrapper}"
    );
    assert!(
        wrapper.contains("#' @export get\n"),
        "generic export is unaffected by the split, got:\n{wrapper}"
    );

    // Non-split method: unchanged class-page shape.
    assert_eq!(
        rdname_after(&wrapper, "#' @name increment.Counter"),
        "Counter",
        "generic guard without a method @rdname stays on the class page, got:\n{wrapper}"
    );
    assert!(
        wrapper.contains("#' @title S3 generic for `increment`"),
        "class-page guard block keeps its title, got:\n{wrapper}"
    );
}

/// `#[miniextendr(as = "...")]` coercion methods push the method's own doc
/// tags verbatim and then inject the class defaults; a user `@rdname` (or
/// `@name`) must not be duplicated by that injection.
#[test]
fn as_coercion_method_rdname_honoured_once() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new(value: i32) -> Self { unimplemented!() }
            /// Coerce to a list.
            /// @rdname counter_as_list
            #[miniextendr(as = "list")]
            pub fn to_list(&self) -> Result<List, RCoerceError> { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::S3, item_impl);
    let wrapper = generate_as_coercion_methods(&parsed);

    assert_eq!(
        wrapper.matches("#' @rdname").count(),
        1,
        "exactly one @rdname on the coercion block, got:\n{wrapper}"
    );
    assert!(
        wrapper.contains("#' @rdname counter_as_list"),
        "user @rdname must win over the class default, got:\n{wrapper}"
    );
    assert!(
        wrapper.contains("#' @name as.list.Counter"),
        "default @name still injected when the user supplied none, got:\n{wrapper}"
    );
    assert!(
        wrapper.contains("#' @title as.list.Counter"),
        "split coercion page gets a structural @title, got:\n{wrapper}"
    );
}

/// The page of an Env, R6, S4 or S7 class documents neither `x` nor `...`, so
/// the coercion block does, unless the author did or owns the topic.
#[test]
fn as_coercion_documents_its_formals() {
    let parsed = parse_impl(
        ClassSystem::Env,
        syn::parse_quote! {
            impl Counter {
                #[miniextendr(as = "list")]
                pub fn to_list(&self) -> List { unimplemented!() }
                /// @param x A counter.
                #[miniextendr(as = "integer")]
                pub fn count(&self) -> i32 { unimplemented!() }
                /// @rdname counter_text
                #[miniextendr(as = "character")]
                pub fn text(&self) -> String { unimplemented!() }
            }
        },
    );
    let wrapper = generate_as_coercion_methods(&parsed);
    let block = |generic: &str| {
        let end = wrapper.find(&format!("as.{generic}.Counter <- ")).unwrap();
        let start = wrapper[..end].rfind("}\n").map_or(0, |i| i + 2);
        wrapper[start..end].to_owned()
    };
    let list = block("list");
    assert!(list.contains("#' @param x An object."), "{list}");
    assert!(
        list.contains("#' @param ... Additional arguments."),
        "{list}"
    );
    let integer = block("integer");
    assert_eq!(integer.matches("@param x").count(), 1, "{integer}");
    assert!(integer.contains("#' @param x A counter."), "{integer}");
    let character = block("character");
    assert!(!character.contains("@param"), "{character}");
}

#[test]
fn as_coercion_respects_class_help_and_registration() {
    let code: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            /// Coerce to a list.
            #[miniextendr(as = "list")]
            pub fn to_list(&self) -> List { unimplemented!() }
        }
    };
    let mut parsed = parse_impl(ClassSystem::S3, code);
    parsed.noexport = true;
    let wrapper = generate_as_coercion_methods(&parsed);
    assert!(
        wrapper.starts_with("#' @exportS3Method NULL\nas.list.Counter <- function(x, ...)"),
        "{wrapper}"
    );
    assert_eq!(wrapper.matches("#'").count(), 1, "{wrapper}");

    parsed.noexport = false;
    parsed.internal = true;
    let wrapper = generate_as_coercion_methods(&parsed);
    assert!(wrapper.contains("#' @export"), "{wrapper}");
    assert!(wrapper.contains("@rdname Counter"), "{wrapper}");
}

#[test]
fn as_coercion_applies_choice_formals_and_checks_before_calling_rust() {
    let parsed = parse_impl(
        ClassSystem::S3,
        syn::parse_quote! {
            impl Counter {
                #[miniextendr(as = "character", match_arg(style), no_na(separator))]
                pub fn format(&self, style: Style, separator: String) -> String { unimplemented!() }
            }
        },
    );
    let wrapper = generate_as_coercion_methods(&parsed);
    let params = wrapper
        .lines()
        .find(|line| line.starts_with("as.character.Counter <-"))
        .unwrap();
    assert!(
        params.contains("style = .__MX_MATCH_ARG_CHOICES_"),
        "{params}"
    );
    let call = wrapper.find(".Call(").unwrap();
    assert!(
        wrapper[..call].contains(".miniextendr_match_arg(style"),
        "{wrapper}"
    );
    assert!(wrapper[..call].contains("anyNA(separator)"), "{wrapper}");
}

/// Without a user tag the coercion block still lands on the class page.
#[test]
fn as_coercion_method_rdname_defaults_to_class() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new(value: i32) -> Self { unimplemented!() }
            #[miniextendr(as = "list")]
            pub fn to_list(&self) -> Result<List, RCoerceError> { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::S3, item_impl);
    let wrapper = generate_as_coercion_methods(&parsed);
    assert_eq!(
        wrapper.matches("#' @rdname Counter").count(),
        1,
        "got:\n{wrapper}"
    );
}

/// S7 `convert_from` / `convert_to` blocks emit scaffolding only, but a
/// method-level `@rdname` still decides their page.
#[test]
fn s7_convert_methods_honour_method_rdname() {
    let impl_code: syn::ItemImpl = syn::parse_quote! {
        impl Point3D {
            pub fn new(x: f64, y: f64, z: f64) -> Self { Self { x, y, z } }

            /// @rdname point_conversions
            #[miniextendr(s7(convert_from = "Point2D"))]
            pub fn from_2d(p: Point2D) -> Self { unimplemented!() }

            /// @rdname point_conversions
            #[miniextendr(s7(convert_to = "Point2D"))]
            pub fn to_2d(&self) -> Point2D { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::S7, impl_code);
    let wrapper = generate_s7_r_wrapper(&parsed);

    // The convert methods are also emitted as ordinary static / instance
    // methods (whose S7 generic legitimately stays on the class page), so only
    // the convert blocks themselves are inspected here.
    for name in ["convert-Point2D-to-Point3D", "convert-Point3D-to-Point2D"] {
        let start = wrapper
            .find(&format!("#' @name {name}"))
            .unwrap_or_else(|| panic!("missing @name {name} in:\n{wrapper}"));
        let block = &wrapper[start..(start + 200).min(wrapper.len())];
        assert!(
            block.contains("#' @rdname point_conversions"),
            "convert block {name} must use the user page, got:\n{block}"
        );
        assert!(
            block.contains(&format!("#' @title {name}")),
            "split convert block {name} gets a structural @title, got:\n{block}"
        );
    }
}

// endregion

// region: generated @param lines vs topics that document the arguments (#1590)

/// A method whose own doc comment joins a topic (`@rdname`) or inherits its
/// arguments (`@inheritParams`) gets no `(undocumented)` filler: roxygen2
/// keeps one entry per argument on the merged page, and the filler would
/// replace the topic's description. The method's own `@param` is kept once.
/// A method on the framework's class page (the class-default `@rdname`) keeps
/// the filler, since nothing else documents its arguments there.
#[test]
fn s3_method_param_filler_follows_the_methods_own_page() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            /// @param value Starting value.
            pub fn new(value: i32) -> Self { unimplemented!() }
            /// Add a step several times.
            /// @rdname counter_ops
            /// @param by Step size.
            pub fn add(&mut self, by: i32, times: i32) { unimplemented!() }
            /// Scale the value.
            pub fn scale(&mut self, factor: f64) { unimplemented!() }
            /// Clamp a value into a range.
            /// @inheritParams counter_ops
            pub fn clamp(lower: i32, upper: i32) -> i32 { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::S3, item_impl);
    let wrapper = generate_s3_r_wrapper(&parsed);

    assert_eq!(
        wrapper.matches("#' @param by Step size.").count(),
        1,
        "the method's own @param is kept once, got:\n{wrapper}"
    );
    for name in ["times", "lower", "upper"] {
        assert!(
            !wrapper.contains(&format!("#' @param {name} ")),
            "`{name}` is documented by the topic, got:\n{wrapper}"
        );
    }
    assert!(
        wrapper.contains("#' @param factor (undocumented)"),
        "class-page method keeps its filler, got:\n{wrapper}"
    );
    assert!(
        wrapper.contains("#' @param value Starting value."),
        "got:\n{wrapper}"
    );
}

#[test]
fn s7_inlined_constructor_keeps_body_but_not_page_tags() {
    let parsed = parse_impl(
        ClassSystem::S7,
        syn::parse_quote! {
            /// A gauge.
            impl Gauge {
                /// Start a gauge.
                /// @title Not the class title
                /// @param level Starting level.
                /// @returns The new gauge.
                /// @examplesIf TRUE
                /// Gauge(1)
                pub fn new(level: f64) -> Self { unimplemented!() }
            }
        },
    );
    let class = generate_s7_class(&parsed);
    // The writer uses class_docs, not the rendered head, to protect
    // authored parameters from defaults on other methods of the class.
    assert!(
        class
            .class_docs
            .iter()
            .any(|line| line == "#' @param level Starting level.")
    );
    let wrapper = class.render();
    assert!(wrapper.starts_with("# Gauge::new ("), "{wrapper}");
    for tag in [
        "@description A gauge.",
        "Start a gauge.",
        "@param level Starting level.",
        "@returns The new gauge.",
        "@examplesIf TRUE\n#' Gauge(1)",
    ] {
        assert_eq!(wrapper.matches(tag).count(), 1, "{tag}: {wrapper}");
    }
    assert!(!wrapper.contains("Not the class title"), "{wrapper}");
}

/// S7 renders constructor arguments into the class block, so the impl
/// block's own tags decide: an `@inheritParams` there leaves undocumented
/// constructor arguments to the inheritance source, while the constructor's
/// own `@param` is still forwarded. Without it the filler stays.
#[test]
fn s7_constructor_param_filler_follows_the_class_block_tags() {
    let build = |impl_doc: Option<&str>| {
        let doc = impl_doc.map(|tag| quote::quote!(#[doc = #tag]));
        let item_impl: syn::ItemImpl = syn::parse_quote! {
            /// A counter.
            #doc
            impl Counter {
                /// @param value Starting value.
                pub fn new(value: i32, step: i32) -> Self { unimplemented!() }
            }
        };
        generate_s7_r_wrapper(&parse_impl(ClassSystem::S7, item_impl))
    };

    // No author page tag, or a redundant one naming the class page itself.
    for impl_doc in [None, Some("@rdname Counter")] {
        let own_page = build(impl_doc);
        assert!(
            own_page.contains("#' @param step (undocumented)"),
            "{impl_doc:?}: got:\n{own_page}"
        );
    }

    for tag in ["@inheritParams counter_args", "@rdname counter_family"] {
        let wrapper = build(Some(tag));
        assert!(
            !wrapper.contains("#' @param step "),
            "`{tag}`: `step` comes from the other topic, got:\n{wrapper}"
        );
        assert_eq!(
            wrapper.matches("#' @param value Starting value.").count(),
            1,
            "`{tag}`: the constructor's own @param is kept once, got:\n{wrapper}"
        );
    }
}

/// The roxygen block (lines up to the definition) that documents `def` in a
/// generated wrapper.
fn block_before<'a>(wrapper: &'a str, def: &str) -> Vec<&'a str> {
    let lines: Vec<&str> = wrapper.lines().collect();
    let at = lines
        .iter()
        .position(|l| l.starts_with(def))
        .unwrap_or_else(|| panic!("no `{def}` in:\n{wrapper}"));
    let start = lines[..at]
        .iter()
        .rposition(|l| !l.starts_with("#'"))
        .map_or(0, |i| i + 1);
    lines[start..at].to_vec()
}

/// A method-level `@describeIn` lists the S3 method in the destination's
/// "Functions" section: the method block carries neither `@name` nor
/// `@rdname` (roxygen2 rejects both next to it) nor a structural title, and
/// the generic block, whose `@name` is the method's alias, follows it to the
/// destination page. On the author's topic neither block adds the structural
/// `x` / `...` lines, and both sort after the topic's own block. A method on
/// the class page keeps all of it.
#[test]
fn s3_method_describe_in_joins_the_destination_page() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new(value: i32) -> Self { unimplemented!() }
            /// @describeIn counter_ops Add a step.
            /// @param by Step size.
            pub fn bump(&mut self, by: i32) { unimplemented!() }
            /// Scale the value.
            pub fn scale(&mut self, factor: f64) { unimplemented!() }
            /// @describeIn counter_ops Build a counter from a step.
            pub fn from_step(step: i32) -> i32 { unimplemented!() }
        }
    };
    let wrapper = generate_s3_r_wrapper(&parse_impl(ClassSystem::S3, item_impl));
    let order = format!("#' {}", crate::roxygen::ORDER_AFTER_TOPIC_BLOCKS);

    let method = block_before(&wrapper, "bump.Counter <- function");
    assert!(
        method.contains(&"#' @describeIn counter_ops Add a step."),
        "{method:#?}"
    );
    assert!(method.contains(&"#' @param by Step size."), "{method:#?}");
    assert!(method.contains(&order.as_str()), "{method:#?}");
    for tag in ["@name", "@rdname", "@title", "@param x ", "@param ... "] {
        assert!(
            !method.iter().any(|l| l.starts_with(&format!("#' {tag}"))),
            "`{tag}` on a @describeIn block: {method:#?}"
        );
    }

    let generic = block_before(&wrapper, "if (!base::exists(\"bump\"");
    assert!(generic.contains(&"#' @rdname counter_ops"), "{generic:#?}");
    assert!(generic.contains(&"#' @name bump.Counter"), "{generic:#?}");
    assert!(generic.contains(&order.as_str()), "{generic:#?}");
    for tag in ["@title", "@description", "@param"] {
        assert!(
            !generic.iter().any(|l| l.starts_with(&format!("#' {tag}"))),
            "`{tag}` on a generic block that follows @describeIn: {generic:#?}"
        );
    }

    let statik = block_before(&wrapper, "counter_from_step <- function");
    assert!(statik.contains(&"#' @describeIn counter_ops Build a counter from a step."));
    assert!(statik.contains(&order.as_str()), "{statik:#?}");
    assert!(
        !statik
            .iter()
            .any(|l| l.starts_with("#' @name") || l.starts_with("#' @rdname")),
        "{statik:#?}"
    );
    // `step` is documented by the destination topic: no filler.
    assert!(
        !statik.iter().any(|l| l.starts_with("#' @param")),
        "{statik:#?}"
    );

    let class_page = block_before(&wrapper, "scale.Counter <- function");
    for line in [
        "#' @name scale.Counter",
        "#' @rdname Counter",
        "#' @param x An object.",
        "#' @param ... Additional arguments.",
        "#' @param factor (undocumented)",
    ] {
        assert!(class_page.contains(&line), "`{line}`: {class_page:#?}");
    }
    assert!(!class_page.contains(&order.as_str()), "{class_page:#?}");
}

/// A method-level `@rdname other` moves the S3 method onto the author's
/// topic, whose own block documents `x` and `...` (#1590): the structural
/// lines would replace that text, so neither block emits them.
#[test]
fn s3_method_rdname_leaves_structural_params_to_the_topic() {
    // A constructor without arguments, so the class page documents no `...`
    // of a no-constructor `new_counter(...)`.
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new() -> Self { unimplemented!() }
            /// @rdname counter_ops
            pub fn bump(&mut self) { unimplemented!() }
        }
    };
    let wrapper = generate_s3_r_wrapper(&parse_impl(ClassSystem::S3, item_impl));
    assert!(!wrapper.contains("#' @param x "), "{wrapper}");
    assert!(!wrapper.contains("#' @param ... "), "{wrapper}");
    assert_eq!(
        wrapper
            .matches(&format!("#' {}", crate::roxygen::ORDER_AFTER_TOPIC_BLOCKS))
            .count(),
        2,
        "generic and method block both sort after the topic's block:\n{wrapper}"
    );
    assert_eq!(
        wrapper.matches("#' @rdname counter_ops").count(),
        2,
        "{wrapper}"
    );
}

/// The `as.<target>()` coercion follows the same `@describeIn` rule.
#[test]
fn as_coercion_describe_in_drops_name_and_rdname() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            /// @describeIn counter_ops The counter as a list.
            #[miniextendr(as = "list")]
            pub fn to_list(&self) -> Vec<i32> { unimplemented!() }
        }
    };
    let coercion = generate_as_coercion_methods(&parse_impl(ClassSystem::S3, item_impl));
    let block = block_before(&coercion, "as.list.Counter <- function");
    assert!(block.contains(&"#' @describeIn counter_ops The counter as a list."));
    assert!(
        block.contains(&format!("#' {}", crate::roxygen::ORDER_AFTER_TOPIC_BLOCKS).as_str()),
        "{block:#?}"
    );
    assert!(
        !block.iter().any(|l| l.starts_with("#' @name")
            || l.starts_with("#' @rdname")
            || l.starts_with("#' @title")),
        "{block:#?}"
    );
}

#[test]
fn r6_method_no_rd_cannot_suppress_a_documented_class() {
    for method in [
        syn::parse_quote! { pub fn value(&self) -> i32 { 1 } },
        syn::parse_quote! { pub fn new() -> Self { unimplemented!() } },
    ] {
        let item: syn::ImplItemFn = method;
        let mut class: syn::ItemImpl = syn::parse_quote! {
            impl Counter {
                /// @noRd
                #item
            }
        };
        let r6 = || default_impl_attrs(ClassSystem::R6);
        let err = ParsedImpl::parse(r6(), class.clone())
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("@noRd") && err.contains(&item.sig.ident.to_string()),
            "{err}"
        );
        assert!(err.contains("impl block"), "{err}");
        assert!(ParsedImpl::parse(default_impl_attrs(ClassSystem::S3), class.clone()).is_ok());
        class.attrs.push(syn::parse_quote!(#[doc = " @noRd"]));
        assert!(ParsedImpl::parse(r6(), class).is_ok());
    }
    let static_method = syn::parse_quote! {
        impl Counter {
            /// @noRd
            pub fn version() -> i32 { 1 }
        }
    };
    assert!(ParsedImpl::parse(default_impl_attrs(ClassSystem::R6), static_method).is_ok());
}

/// Where the method's R wrapper has no object roxygen2 can list under the
/// destination, `@describeIn` is a compile error pointing at `@rdname`.
#[test]
fn describe_in_rejected_where_roxygen_has_no_object() {
    let reject = |class_system: ClassSystem, item_impl: syn::ItemImpl| {
        ParsedImpl::parse(default_impl_attrs(class_system), item_impl)
            .err()
            .map(|e| e.to_string())
    };
    let instance: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new() -> Self { unimplemented!() }
            /// @describeIn counter_ops Add a step.
            pub fn bump(&mut self) { unimplemented!() }
        }
    };
    let ctor: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            /// @describeIn counter_ops Make a counter.
            pub fn new() -> Self { unimplemented!() }
        }
    };
    let statik: syn::ItemImpl = syn::parse_quote! {
        impl Counter {
            pub fn new() -> Self { unimplemented!() }
            /// @describeIn counter_ops A helper.
            pub fn helper(step: i32) -> i32 { unimplemented!() }
        }
    };
    for (system, item, kind) in [
        (ClassSystem::S4, instance.clone(), "instance method"),
        (ClassSystem::S7, instance.clone(), "instance method"),
        (ClassSystem::Env, instance.clone(), "instance method"),
        (ClassSystem::R6, instance.clone(), "instance method"),
        (ClassSystem::S3, ctor.clone(), "constructor"),
        (ClassSystem::S7, ctor.clone(), "constructor"),
        (ClassSystem::Env, statik.clone(), "static method"),
        (ClassSystem::R6, statik.clone(), "static method"),
    ] {
        let err = reject(system, item).unwrap_or_else(|| panic!("{system:?} {kind} accepted"));
        assert!(err.contains("`@describeIn` is not supported"), "{err}");
        assert!(err.contains(kind), "{system:?}: {err}");
        assert!(err.contains("@rdname <topic>"), "{err}");
    }
    for (system, item) in [
        (ClassSystem::S3, instance),
        (ClassSystem::S3, statik.clone()),
        (ClassSystem::S4, statik.clone()),
        (ClassSystem::S7, statik),
        (ClassSystem::S4, ctor),
    ] {
        assert_eq!(reject(system, item), None, "{system:?}");
    }
}

/// An S7 class block on an author topic (impl-level `@rdname other`) leaves
/// `.ptr` to the topic's own block and sorts after it; on its own class page
/// it keeps the structural line.
#[test]
fn s7_class_block_on_an_author_topic_leaves_ptr_to_it() {
    let build = |impl_doc: Option<&str>| {
        let doc = impl_doc.map(|tag| quote::quote!(#[doc = #tag]));
        let item_impl: syn::ItemImpl = syn::parse_quote! {
            /// A counter.
            #doc
            impl Counter {
                /// @param value Starting value.
                pub fn new(value: i32) -> Self { unimplemented!() }
            }
        };
        generate_s7_r_wrapper(&parse_impl(ClassSystem::S7, item_impl))
    };
    let order = format!("#' {}", crate::roxygen::ORDER_AFTER_TOPIC_BLOCKS);
    for impl_doc in [None, Some("@rdname Counter")] {
        let own = build(impl_doc);
        assert!(
            own.contains("#' @param .ptr Internal pointer"),
            "{impl_doc:?}: {own}"
        );
        assert!(!own.contains(&order), "{impl_doc:?}: {own}");
    }
    let joined = build(Some("@rdname counter_family"));
    assert!(!joined.contains("#' @param .ptr "), "{joined}");
    assert!(joined.contains(&order), "{joined}");
    assert!(
        joined.contains("#' @param value Starting value."),
        "{joined}"
    );
}

// endregion

#[test]
fn r6_active_binding_setter_honours_visibility_without_changing_default() {
    for (option, output, invisible) in [
        ("", "", true),
        (", visible", "", false),
        (", invisible", "", true),
        ("", "-> Visible<()>", false),
        ("", "-> Invisible<()>", true),
    ] {
        let input = syn::parse_str(&format!(
            "impl Counter {{ #[miniextendr(r6(active))] pub fn count(&self) -> i32 {{ unimplemented!() }} #[miniextendr(r6(setter, prop = \"count\"){option})] pub fn set_count(&mut self, value: i32) {output} {{ unimplemented!() }} }}"
        )).unwrap();
        let wrapper = generate_r6_r_wrapper(&parse_impl(ClassSystem::R6, input));
        let active = wrapper
            .split("Counter$set(\"active\", \"count\"")
            .nth(1)
            .unwrap();
        assert_eq!(active.contains("invisible(self)"), invisible, "{active}");
        assert!(active.contains(".miniextendr_raise_condition(.val, sys.call())"));
        assert!(active.contains(".miniextendr_arg_error(\"value\", \"must be integer\")"));
    }
}

#[test]
fn serialize_methods_bypass_class_and_result_wrapping_in_every_class_system() {
    for system in [
        ClassSystem::Env,
        ClassSystem::R6,
        ClassSystem::S3,
        ClassSystem::S4,
        ClassSystem::S7,
        ClassSystem::Vctrs,
    ] {
        let mut code: syn::ItemImpl = syn::parse_quote! {
                impl Example {
                    #[miniextendr(serialize)]
                    pub fn snapshot(&self) -> Self { unimplemented!() }
                    #[miniextendr(serialize)]
                    pub fn fallible(&self) -> Result<Self, String> { unimplemented!() }
                    #[miniextendr(serialize)]
                    pub fn quiet(&self) -> Invisible<Self> { unimplemented!() }
                    #[miniextendr(env(serialize))]
                    pub fn nested(&self) -> Payload { unimplemented!() }
                }
        };
        if matches!(system, ClassSystem::Vctrs) {
            for item in &mut code.items {
                if let syn::ImplItem::Fn(method) = item {
                    method.sig.inputs = method
                        .sig
                        .inputs
                        .iter()
                        .filter(|arg| !matches!(arg, syn::FnArg::Receiver(_)))
                        .cloned()
                        .collect();
                }
            }
        }
        let parsed = parse_impl(system, code);
        for name in ["snapshot", "fallible", "quiet", "nested"] {
            let method = parsed.methods.iter().find(|m| m.ident == name).unwrap();
            assert!(!method.returns_self(), "{system:?}: {name}");
            assert!(method.wrapped_output_arg("Result").is_none());
            let tokens = c_wrapper_tokens(&parsed, name);
            assert!(
                tokens.contains("serde :: AsSerialize"),
                "{system:?}: {tokens}"
            );
            assert!(
                !tokens.contains("__mx_result_err_parts"),
                "{system:?}: {tokens}"
            );
        }
        assert_eq!(
            parsed
                .methods
                .iter()
                .find(|m| m.ident == "quiet")
                .unwrap()
                .markers
                .invisible,
            Some(true)
        );
    }
}

#[test]
fn explicit_return_wrap_overrides_the_enclosing_class_system() {
    for system in [
        ClassSystem::Env,
        ClassSystem::R6,
        ClassSystem::S3,
        ClassSystem::S4,
        ClassSystem::S7,
        ClassSystem::Vctrs,
    ] {
        let code = syn::parse_quote! {
            impl Factory {
                pub fn build() -> WrapAsR6<Board> { unimplemented!() }
                #[miniextendr(wrap = "r6")]
                pub fn build_attr() -> Board { unimplemented!() }
                pub fn many() -> Result<Vec<WrapAsR6<Board>>, String> { unimplemented!() }
            }
        };
        let parsed = parse_impl(system, code);
        for method in &parsed.methods {
            let plan = method.return_wrap.as_ref().unwrap();
            assert!(
                plan.r_expression(".val", Some("Factory"))
                    .contains(".__MX_CLASS_REF_CTOR.Board__$new(.ptr =")
            );
            assert!(!method.returns_self());
        }
        assert!(c_wrapper_tokens(&parsed, "many").contains("__mx_result_err_parts"));
        let wrapper = match system {
            ClassSystem::Env => generate_env_r_wrapper(&parsed),
            ClassSystem::R6 => generate_r6_r_wrapper(&parsed),
            ClassSystem::S3 => generate_s3_r_wrapper(&parsed),
            ClassSystem::S4 => generate_s4_r_wrapper(&parsed),
            ClassSystem::S7 => generate_s7_r_wrapper(&parsed),
            ClassSystem::Vctrs => generate_vctrs_r_wrapper(&parsed),
        };
        assert!(
            wrapper.contains(".__MX_CLASS_REF_CTOR.Board__$new(.ptr = .val)"),
            "{system:?}: {wrapper}"
        );
        assert!(
            wrapper.contains(
                "lapply(.val, function(.item) .__MX_CLASS_REF_CTOR.Board__$new(.ptr = .item))"
            ),
            "{system:?}: {wrapper}"
        );
        assert!(
            !wrapper.contains("__MX_WRAP"),
            "explicit returns keep the marker's class system: no registry-chosen wrap"
        );
    }
}

#[test]
fn s7_conversion_marker_and_attribute_spellings_emit_identical_r_wrappers() {
    for container in ["{}", "Result<{}, String>", "Option<{}>"] {
        let marked_to = container.replace("{}", "ConvertTo<Source>");
        let plain_to = container.replace("{}", "Source");
        let marked_from = container.replace("{}", "ConvertFrom<Self>");
        let plain_from = container.replace("{}", "Self");
        let typed = format!(
            "impl Target {{ pub fn from_source(source: ExternalPtr<Source>) -> {marked_from} {{ unimplemented!() }} pub fn to_source(&self) -> Invisible<{marked_to}> {{ unimplemented!() }} }}"
        );
        let attributed = format!(
            "impl Target {{ #[miniextendr(s7(convert_from = \"Source\"))] pub fn from_source(source: ExternalPtr<Source>) -> {plain_from} {{ unimplemented!() }} #[miniextendr(s7(convert_to = \"Source\"), invisible)] pub fn to_source(&self) -> {plain_to} {{ unimplemented!() }} }}"
        );
        let typed = parse_impl(ClassSystem::S7, syn::parse_str(&typed).unwrap());
        let attributed = parse_impl(ClassSystem::S7, syn::parse_str(&attributed).unwrap());
        let without_source_positions = |wrapper: String| {
            wrapper
                .lines()
                .filter(|line| !line.starts_with("# Target::"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert_eq!(
            without_source_positions(generate_s7_r_wrapper(&typed)),
            without_source_positions(generate_s7_r_wrapper(&attributed))
        );
        // An `Option` converts as a function's: `None` is NULL, which the
        // constructor lets through.
        let construct = ".__MX_CLASS_REF_CTOR.Source__(.ptr = .val)";
        let expected = if container.starts_with("Option") {
            format!("invisible(if (is.null(.val)) NULL else {construct})")
        } else {
            format!("invisible({construct})")
        };
        assert!(generate_s7_r_wrapper(&typed).contains(&expected));
    }
}

#[test]
fn convert_from_accepts_a_named_enclosing_return_and_borrowed_source() {
    let parsed = parse_impl(
        ClassSystem::S7,
        syn::parse_quote! {
            impl Target {
                pub fn from_source(source: &other::Source) -> ConvertFrom<Target> { unimplemented!() }
            }
        },
    );
    assert_eq!(
        parsed.methods[0].method_attrs.s7.convert_from.as_deref(),
        Some("Source")
    );
    assert!(generate_s7_r_wrapper(&parsed).contains("Target(.ptr = .val)"));
}

#[test]
fn conversion_markers_resolve_self_in_class_references() {
    let parsed = parse_impl(
        ClassSystem::S7,
        syn::parse_quote! {
            impl Target {
                pub fn identity(&self) -> ConvertTo<Self> { unimplemented!() }
            }
        },
    );
    assert_eq!(
        parsed.methods[0].method_attrs.s7.convert_to.as_deref(),
        Some("Target")
    );
    assert!(!generate_s7_r_wrapper(&parsed).contains(".__MX_CLASS_REF_Self__"));
}

#[test]
fn s7_conversion_docs_do_not_claim_the_external_generic() {
    let parsed = parse_impl(
        ClassSystem::S7,
        syn::parse_quote! {
            impl Target {
                pub fn from_source(source: ExternalPtr<Source>) -> ConvertFrom<Self> { unimplemented!() }
                pub fn to_source(&self) -> ConvertTo<Source> { unimplemented!() }
            }
        },
    );
    let wrapper = generate_s7_r_wrapper(&parsed);
    assert!(!wrapper.contains("#' @aliases convert\n"));
    for (name, direction) in [
        ("convert-Source-to-Target", "from"),
        ("convert-Target-to-Source", "to"),
    ] {
        let block = wrapper
            .split(&format!("#' @name {name}\n"))
            .nth(1)
            .unwrap()
            .split("S7::`method<-`(S7::convert,")
            .next()
            .unwrap();
        assert!(block.contains("#' @usage NULL"), "{block}");
        assert!(
            block.contains(&format!(
                "#' @section Conversion {direction} `.__MX_CLASS_REF_Source__`:"
            )),
            "{block}"
        );
        assert!(!block.contains("#' @param"), "{block}");
    }
}

#[test]
fn s3_operator_names_are_quoted_in_methods_and_generic_guards() {
    for (generic, receiver) in [
        ("[", "x"),
        ("[[", "x"),
        ("$", "x"),
        ("==", "e1"),
        ("+", "e1"),
        ("%custom%", "x"),
    ] {
        for override_generic in [true, false] {
            let attr = if override_generic {
                quote::quote!(#[miniextendr(s3(generic = #generic))])
            } else {
                quote::quote!(#[miniextendr(r_name = #generic)])
            };
            let parsed = parse_impl(
                ClassSystem::S3,
                syn::parse_quote! {
                    impl Foo {
                        #attr
                        pub fn operator(&self) -> i32 { 42 }
                    }
                },
            );
            let wrapper = generate_s3_r_wrapper(&parsed);
            assert!(
                wrapper.contains(&format!("`{generic}.Foo` <- function({receiver}, ...)")),
                "{wrapper}"
            );
            assert!(
                wrapper.contains(&format!("#' @method {generic} Foo")),
                "{wrapper}"
            );
            if !override_generic {
                assert!(
                    wrapper.contains(&format!(
                        "`{generic}` <- function({receiver}, ...) UseMethod(\"{generic}\")"
                    )),
                    "{wrapper}"
                );
            }
        }
    }
}

// region: R6 constructor member collisions (#1677)

#[test]
fn r6_initialize_collision_uses_the_emitted_member_name() {
    for method in [
        quote::quote!(
            pub fn initialize(&self) {}
        ),
        quote::quote!(
            fn initialize(&self) {}
        ),
        quote::quote!(
            #[miniextendr(r_name = "initialize")]
            pub fn reset(&self) {}
        ),
        quote::quote!(
            #[miniextendr(r6(active))]
            pub fn initialize(&self) -> i32 {
                0
            }
        ),
        quote::quote!(
            #[miniextendr(r6(active, prop = "initialize"))]
            pub fn state(&self) -> i32 {
                0
            }
        ),
    ] {
        for constructor in [
            quote::quote!(),
            quote::quote!(
                pub fn new() -> Self {
                    unimplemented!()
                }
            ),
        ] {
            let parsed = parse_impl(
                ClassSystem::R6,
                syn::parse_quote! {
                    impl Counter { #constructor #method }
                },
            );
            let message = check_r6_member_names(&parsed)
                .expect_err("initialize is occupied even without a Rust constructor")
                .to_string();
            assert!(
                message.contains("conflicts with the generated constructor"),
                "{message}"
            );
            assert!(message.contains("r_name"), "{message}");
            assert!(message.contains("r6(prop"), "{message}");
        }
    }
}

#[test]
fn r6_initialize_collision_does_not_reserve_unrelated_rust_names() {
    for method in [
        quote::quote!(
            pub fn initialize() -> i32 {
                0
            }
        ),
        quote::quote!(
            #[miniextendr(constructor)]
            pub fn initialize() -> Self {
                unimplemented!()
            }
        ),
        quote::quote!(
            #[miniextendr(skip)]
            pub fn initialize(&self) {}
        ),
        quote::quote!(
            #[miniextendr(r_name = "reset")]
            pub fn initialize(&self) {}
        ),
        quote::quote!(
            #[miniextendr(r6(active, prop = "state"))]
            pub fn initialize(&self) -> i32 {
                0
            }
        ),
    ] {
        let parsed = parse_impl(
            ClassSystem::R6,
            syn::parse_quote! {
                impl Counter { #method }
            },
        );
        check_r6_member_names(&parsed).expect("does not define the initialize member");
    }
    for system in [
        ClassSystem::Env,
        ClassSystem::S3,
        ClassSystem::S4,
        ClassSystem::S7,
    ] {
        let parsed = parse_impl(
            system,
            syn::parse_quote! {
                impl Counter { pub fn initialize(&self) {} }
            },
        );
        check_r6_member_names(&parsed).expect("only R6 injects initialize");
    }
}

/// R6 calls public and private finalizers and reads an active `finalize`.
/// Only a cloneable class's private `deep_clone` serves as its clone hook.
#[test]
fn r6_unmarked_lifecycle_hooks_are_rejected_by_their_emitted_names() {
    for (method, cloneable, hook) in [
        (
            quote::quote!(
                pub fn finalize(&self) {}
            ),
            false,
            "finalize",
        ),
        (
            quote::quote!(
                fn finalize(&self) {}
            ),
            false,
            "finalize",
        ),
        (
            quote::quote!(
                #[miniextendr(r_name = "finalize")]
                pub fn end(&self) {}
            ),
            false,
            "finalize",
        ),
        (
            quote::quote!(
                #[miniextendr(r6(active, prop = "finalize"))]
                pub fn field(&self) -> i32 {
                    0
                }
            ),
            false,
            "finalize",
        ),
        (
            quote::quote!(
                fn deep_clone(&self) {}
            ),
            true,
            "deep_clone",
        ),
        (
            quote::quote!(
                #[miniextendr(r6(private), r_name = "deep_clone")]
                pub fn copy(&self) {}
            ),
            true,
            "deep_clone",
        ),
    ] {
        let mut parsed = parse_impl(ClassSystem::R6, syn::parse_quote!(impl Counter { #method }));
        parsed.r6_cloneable = Some(cloneable);
        let message = check_class_members(&parsed)
            .expect_err("R6 would invoke this name automatically")
            .to_string();
        assert!(message.contains(&format!("r6({hook})")), "{message}");
    }
}

#[test]
fn r6_lifecycle_names_remain_available_outside_hook_positions() {
    for (method, cloneable) in [
        (
            quote::quote!(
                pub fn deep_clone(&self) {}
            ),
            true,
        ),
        (
            quote::quote!(
                fn deep_clone(&self) {}
            ),
            false,
        ),
        (
            quote::quote!(
                #[miniextendr(r6(active, prop = "deep_clone"))]
                pub fn field(&self) -> i32 {
                    0
                }
            ),
            true,
        ),
        (
            quote::quote!(
                pub fn finalize() -> i32 {
                    0
                }
            ),
            false,
        ),
        (
            quote::quote!(
                #[miniextendr(r_name = "cleanup")]
                pub fn finalize(&self) {}
            ),
            true,
        ),
        (
            quote::quote!(
                #[miniextendr(skip)]
                fn finalize(&self) {}
            ),
            true,
        ),
        (
            quote::quote!(
                #[miniextendr(r6(finalize))]
                fn finalize(&mut self) {}
            ),
            true,
        ),
    ] {
        let mut parsed = parse_impl(ClassSystem::R6, syn::parse_quote!(impl Counter { #method }));
        parsed.r6_cloneable = Some(cloneable);
        check_class_members(&parsed).expect("no accidental hook");
    }
    let parsed = parse_impl(
        ClassSystem::Env,
        syn::parse_quote!(impl Counter { pub fn finalize(&self) {} }),
    );
    check_class_members(&parsed).expect("no R6 hook on an Env object");

    let mut parsed = parse_impl(
        ClassSystem::R6,
        syn::parse_quote!(impl Counter {
            #[miniextendr(r6(deep_clone))]
            fn deep_clone(&self, name: &str, value: SEXP) -> SEXP { value }
        }),
    );
    parsed.r6_cloneable = Some(true);
    check_class_members(&parsed).expect("explicit private hook");
    let class = generate_r6_class(&parsed);
    assert_eq!(class.member_names, ["the R6 member `deep_clone`"]);
}

#[test]
fn r6_static_methods_cannot_replace_generator_bindings() {
    for (method, name) in [
        // Not the constructor: it does not return `Self`.
        (
            quote::quote!(
                pub fn new() -> i32 {
                    0
                }
            ),
            "new",
        ),
        (
            quote::quote!(
                #[miniextendr(r_name = "set")]
                pub fn configure() -> i32 {
                    0
                }
            ),
            "set",
        ),
        (
            quote::quote!(
                pub fn classname() -> String {
                    String::new()
                }
            ),
            "classname",
        ),
        (
            quote::quote!(
                #[miniextendr(postfix = "_class")]
                pub fn lock() -> i32 {
                    0
                }
            ),
            "lock_class",
        ),
    ] {
        for constructor in [
            quote::quote!(),
            quote::quote!(
                #[miniextendr(constructor)]
                pub fn create() -> Self {
                    unimplemented!()
                }
            ),
        ] {
            let parsed = parse_impl(
                ClassSystem::R6,
                syn::parse_quote! { impl Counter { #constructor #method } },
            );
            let message = check_r6_static_collisions(&parsed)
                .expect_err("a static method must not replace an R6 generator binding")
                .to_string();
            assert!(
                message.contains(&format!("R6 static method `Counter${name}`")),
                "{message}"
            );
            assert!(message.contains("r_name"), "{message}");
        }
    }
}

#[test]
fn r6_static_collisions_leave_constructors_and_members_alone() {
    for members in [
        // The constructor is `$new()` itself, not a static method.
        quote::quote! { pub fn new() -> Self { unimplemented!() } },
        // Instance methods and active bindings live on the object.
        quote::quote! {
            pub fn set(&mut self, value: i32) { let _ = value; }
            pub fn lock(&self) -> i32 { 0 }
            #[miniextendr(r6(active))]
            pub fn classname(&self) -> i32 { 0 }
        },
        quote::quote! {
            #[miniextendr(skip)]
            pub fn new() -> i32 { 0 }
            #[miniextendr(r_name = "configure")]
            pub fn set() -> i32 { 0 }
            pub fn initialize() -> i32 { 0 }
            pub fn new_counter() -> i32 { 0 }
        },
    ] {
        let parsed = parse_impl(
            ClassSystem::R6,
            syn::parse_quote! { impl Counter { #members } },
        );
        check_r6_static_collisions(&parsed).expect("no generator binding is replaced");
    }
    for system in [
        ClassSystem::Env,
        ClassSystem::S3,
        ClassSystem::S4,
        ClassSystem::S7,
    ] {
        let parsed = parse_impl(
            system,
            syn::parse_quote! { impl Counter { pub fn lock() -> i32 { 0 } } },
        );
        check_r6_static_collisions(&parsed).expect("only R6 statics land on a generator");
    }
}

// endregion

// region: Env member names

#[test]
fn env_member_collisions_follow_emitted_names() {
    for (members, name, first, second) in [
        // A constructor under another Rust name still occupies `new`.
        (
            quote::quote! {
                #[miniextendr(constructor)]
                pub fn create() -> Self { unimplemented!() }
                pub fn new() -> i32 { 0 }
            },
            "new",
            "create",
            "new",
        ),
        (
            quote::quote! {
                pub fn new() -> Self { unimplemented!() }
                #[miniextendr(r_name = "new")]
                pub fn reset(&self) {}
            },
            "new",
            "new",
            "reset",
        ),
        // Instance and static methods share the class environment.
        (
            quote::quote! {
                pub fn value(&self) -> i32 { 0 }
                #[miniextendr(env(r_name = "value"))]
                pub fn initial() -> i32 { 0 }
            },
            "value",
            "value",
            "initial",
        ),
        (
            quote::quote! {
                #[miniextendr(r_name = "[[")]
                pub fn first(&self) -> i32 { 0 }
                #[miniextendr(r_name = "[[")]
                pub fn second(&self) -> i32 { 0 }
            },
            "[[",
            "first",
            "second",
        ),
    ] {
        let parsed = parse_impl_with_class_name(
            ClassSystem::Env,
            "RenamedCounter",
            syn::parse_quote! { impl Counter { #members } },
        );
        let message = check_env_member_collisions(&parsed)
            .expect_err("an Env member must not overwrite another")
            .to_string();
        assert!(
            message.contains(&format!("RenamedCounter${name}")),
            "{message}"
        );
        assert!(
            message.contains(&format!("both `{first}` and `{second}`")),
            "{message}"
        );
        assert!(message.contains("r_name"), "{message}");
    }
}

#[test]
fn env_member_collisions_only_reserve_members_that_are_emitted() {
    for members in [
        // No constructor: a static `new` is the only `new`.
        quote::quote! {
            pub fn new() -> i32 { 0 }
        },
        // A skipped constructor defines no `Class$new`.
        quote::quote! {
            #[miniextendr(skip)]
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(r_name = "new")]
            pub fn initial() -> i32 { 0 }
        },
        // A skipped method defines nothing.
        quote::quote! {
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(skip, r_name = "new")]
            pub fn reset(&self) {}
        },
        // A renamed static `new` next to a constructor of another name.
        quote::quote! {
            #[miniextendr(constructor)]
            pub fn create() -> Self { unimplemented!() }
            #[miniextendr(r_name = "initial")]
            pub fn new() -> i32 { 0 }
        },
    ] {
        let parsed = parse_impl(
            ClassSystem::Env,
            syn::parse_quote! { impl Counter { #members } },
        );
        check_env_member_collisions(&parsed).expect("distinct emitted members");
    }
    for system in [
        ClassSystem::S3,
        ClassSystem::S4,
        ClassSystem::S7,
        ClassSystem::R6,
    ] {
        let parsed = parse_impl(
            system,
            syn::parse_quote! {
                impl Counter {
                    pub fn value(&self) -> i32 { 0 }
                    #[miniextendr(r_name = "value")]
                    pub fn initial() -> i32 { 0 }
                }
            },
        );
        check_env_member_collisions(&parsed).expect("other systems have separate namespaces");
    }
}

// endregion

// region: R formal names (receivers, R6 bindings, reserved words)

/// A method parameter must not take the R argument name the class system's
/// wrapper binds itself: the receiver (`x` for S3 / S4 / S7) or R6's
/// `self` / `private` inside the
/// class. Static methods and non-R6 constructors are plain functions.
#[test]
fn method_formals_reject_receiver_and_class_bindings() {
    let rejected = |class_system: ClassSystem, item: syn::ItemImpl, expected: &str| {
        let msg = check_method_formals(&parse_impl(class_system, item))
            .expect_err("must be rejected")
            .to_string();
        assert!(msg.contains(expected), "{class_system:?}: {msg}");
    };
    for params in [quote::quote!(_self: i32), quote::quote!(__private: i32)] {
        let item: syn::ItemImpl =
            syn::parse_quote!(impl Coll { pub fn m(&self, #params) -> i32 { 0 } });
        rejected(ClassSystem::R6, item, "binding inside the class");
    }
    rejected(
        ClassSystem::R6,
        syn::parse_quote!(impl Coll { pub fn new(_private: i32) -> Self { Coll } }),
        "is R6's `private` binding inside the class, where the generated method reads the \
         object's pointer",
    );
    rejected(
        ClassSystem::S3,
        syn::parse_quote!(impl Coll { pub fn m(&self, x: i32) -> i32 { 0 } }),
        "parameter `x` becomes the R argument `x`, which is the receiver of the generated S3 \
         method",
    );
    rejected(
        ClassSystem::S4,
        syn::parse_quote!(impl Coll { pub fn m(&self, _x: i32) -> i32 { 0 } }),
        "parameter `_x` becomes the R argument `x`, which is the receiver of the generated S4 \
         method",
    );
    rejected(
        ClassSystem::S7,
        syn::parse_quote!(impl Coll { pub fn m(&self, r#x: i32) -> i32 { 0 } }),
        "which is the receiver of the generated S7 method",
    );
    // Reserved words and repeated names, on any method.
    rejected(
        ClassSystem::R6,
        syn::parse_quote!(impl Coll { pub fn m(&self, _in: i32) -> i32 { 0 } }),
        "parameter `_in` becomes the R argument `in`, which is an R reserved word",
    );
    rejected(
        ClassSystem::S3,
        syn::parse_quote!(impl Coll { pub fn st(y: i32, __y: i32) -> i32 { 0 } }),
        "parameters `y` and `__y` both become the R argument `y`",
    );

    let accepted = |class_system: ClassSystem, item: syn::ItemImpl| {
        check_method_formals(&parse_impl(class_system, item))
            .unwrap_or_else(|e| panic!("{class_system:?}: {e}"));
    };
    for class_system in [
        ClassSystem::Env,
        ClassSystem::R6,
        ClassSystem::S3,
        ClassSystem::S4,
        ClassSystem::S7,
    ] {
        // Static methods reserve nothing.
        accepted(
            class_system,
            syn::parse_quote!(impl Coll {
                pub fn st(_self: i32, _private: i32, x: i32) -> i32 { 0 }
            }),
        );
    }
    // Constructors outside R6 are plain functions.
    for class_system in [
        ClassSystem::Env,
        ClassSystem::S3,
        ClassSystem::S4,
        ClassSystem::S7,
    ] {
        accepted(
            class_system,
            syn::parse_quote!(impl Coll {
                pub fn new(_self: i32, _private: i32, x: i32) -> Self { Coll }
            }),
        );
    }
    // Each system reserves its own names only: `x` is free on Env and R6,
    // `self` and `private` on S3.
    accepted(
        ClassSystem::Env,
        syn::parse_quote!(impl Coll { pub fn m(&self, x: i32, _self: i32, _private: i32) -> i32 { 0 } }),
    );
    accepted(
        ClassSystem::R6,
        syn::parse_quote!(impl Coll { pub fn m(&self, x: i32) -> i32 { 0 } }),
    );
    accepted(
        ClassSystem::S3,
        syn::parse_quote!(impl Coll { pub fn m(&self, _self: i32, _private: i32) -> i32 { 0 } }),
    );
    // The shortcut leaves `self` free; an explicit dispatch receiver frees `x`.
    accepted(
        ClassSystem::S7,
        syn::parse_quote!(impl Coll {
            pub fn m(&self, _self: i32) -> i32 { 0 }
        }),
    );
    accepted(
        ClassSystem::S7,
        syn::parse_quote!(impl Coll {
            #[miniextendr(s7(dispatch = "obj"))]
            pub fn m(&self, x: i32) -> i32 { 0 }
        }),
    );
}

// endregion

// region: author doc text keeps its lines in the class generators

#[test]
fn s4_method_arguments_stay_with_the_generic_on_an_author_topic() {
    let parsed = parse_impl(
        ClassSystem::S4,
        syn::parse_quote! {
            impl Gauge {
                /// @rdname gauge_adjustments
                /// @param step The change,
                ///   in percent.
                /// @examples
                /// s4_adjust(gauge, 2)
                pub fn adjust(&self, step: f64) -> f64 { step }
            }
        },
    );
    let wrapper = generate_s4_r_wrapper(&parsed);
    assert!(wrapper.contains("@rdname gauge_adjustments"), "{wrapper}");
    assert!(
        wrapper.contains(r"@details \code{s4_adjust(x, step, ...)}"),
        "{wrapper}"
    );
    assert!(
        wrapper.contains("\\item{\\code{step}}{The change,\n#'   in percent.}"),
        "{wrapper}"
    );
    assert!(!wrapper.contains("@param step"), "{wrapper}");
}

/// A wrapped constructor `@param` on an S7 class stays inside the roxygen
/// block: every line starts `#'`, none lands in wrappers.R as bare R code.
#[test]
fn s7_wrapped_constructor_param_stays_in_roxygen_block() {
    let parsed = parse_impl(
        ClassSystem::S7,
        syn::parse_quote! {
            impl Gauge {
                /// @param level The starting level,
                ///   in percent.
                ///
                ///   Clamped to 0..100.
                pub fn new(level: f64) -> Self { unimplemented!() }
            }
        },
    );
    let wrapper = generate_s7_r_wrapper(&parsed);
    let block: Vec<&str> = wrapper
        .lines()
        .skip_while(|line| !line.contains("@param level"))
        .take(4)
        .collect();
    assert_eq!(
        block,
        [
            "#' @param level The starting level,",
            "#'   in percent.",
            "#'",
            "#'   Clamped to 0..100.",
        ],
        "{wrapper}"
    );
}

/// A two-paragraph `@return` on an R6 method renders a bare `#'` between the
/// paragraphs (a roxygen2 paragraph break, no trailing whitespace).
#[test]
fn r6_method_return_keeps_its_paragraph_break() {
    let parsed = parse_impl(
        ClassSystem::R6,
        syn::parse_quote! {
            impl Tally {
                pub fn new() -> Self { unimplemented!() }
                /// @return The count.
                ///
                /// Zero before the first call.
                pub fn count(&self) -> i32 { unimplemented!() }
            }
        },
    );
    let wrapper = generate_r6_r_wrapper(&parsed);
    assert!(
        wrapper.contains("#' @return The count.\n#'\n#' Zero before the first call.\n"),
        "{wrapper}"
    );
    assert!(
        !wrapper.lines().any(|line| line.ends_with("#' ")),
        "no roxygen line ends in a trailing space:\n{wrapper}"
    );
}

/// A two-paragraph `@param` on an env method becomes one `\describe` item
/// spanning several `#'` lines, the blank line between its paragraphs a bare
/// `#'`, with no line of the block missing the prefix.
#[test]
fn env_method_param_paragraphs_stay_inside_the_describe_item() {
    let parsed = parse_impl(
        ClassSystem::Env,
        syn::parse_quote! {
            impl Stock {
                pub fn new() -> Self { unimplemented!() }
                /// @param n The amount to add.
                ///
                /// Negative amounts remove stock.
                pub fn add(&mut self, n: i32) -> i32 { unimplemented!() }
            }
        },
    );
    let wrapper = generate_env_r_wrapper(&parsed);
    assert!(
        wrapper.contains(
            "#'   \\item{\\code{n}}{The amount to add.\n#'\n#' Negative amounts remove stock.}\n#' }"
        ),
        "{wrapper}"
    );
    let block: Vec<&str> = wrapper
        .lines()
        .skip_while(|line| !line.contains("\\describe{"))
        .take_while(|line| *line != "#' }")
        .collect();
    assert!(
        !block.is_empty() && block.iter().all(|line| line.starts_with("#'")),
        "{wrapper}"
    );
}

// endregion

// region: a class without a page keeps no links (#1818)

/// An R6 class whose class block, constructor and method docs each link the
/// private Rust helper `takes_scope` from an explicit tag (whose links,
/// unlike leading prose's, do not depend on the crate's
/// `roxygen_prose_links`). R6 emits the method docs even when the class block
/// has no page (they fold into it), so the class-level page rule must reach
/// them.
fn r6_linked_class() -> syn::ItemImpl {
    syn::parse_quote! {
        /// A scoped thing.
        /// @details See [`takes_scope`].
        impl Scoped {
            /// @description Make one, see [`takes_scope`].
            pub fn new() -> Self { unimplemented!() }
            /// Whether it is scoped.
            ///
            /// @return `TRUE` when [`takes_scope`] says so.
            pub fn scoped(&self) -> bool { unimplemented!() }
        }
    }
}

/// The R6 wrapper of [`r6_linked_class`] under the impl flags.
fn r6_linked_wrapper(noexport: bool, internal: bool) -> String {
    let mut attrs = default_impl_attrs(ClassSystem::R6);
    attrs.noexport = noexport;
    attrs.internal = internal;
    let parsed = ParsedImpl::parse(attrs, r6_linked_class()).expect("failed to parse impl");
    generate_r6_r_wrapper(&parsed)
}

#[test]
fn noexport_class_and_its_methods_keep_no_links() {
    let wrapper = r6_linked_wrapper(true, false);
    assert!(wrapper.contains("#' @noRd"), "{wrapper}");
    assert!(!wrapper.contains("[`takes_scope`]"), "{wrapper}");
    assert_eq!(wrapper.matches("`takes_scope`").count(), 3, "{wrapper}");
}

#[test]
fn no_rd_class_and_its_methods_keep_no_links() {
    let mut item = r6_linked_class();
    item.attrs.push(syn::parse_quote!(#[doc = " @noRd"]));
    let parsed =
        ParsedImpl::parse(default_impl_attrs(ClassSystem::R6), item).expect("failed to parse impl");
    let wrapper = generate_r6_r_wrapper(&parsed);
    assert!(!wrapper.contains("[`takes_scope`]"), "{wrapper}");
    assert_eq!(wrapper.matches("`takes_scope`").count(), 3, "{wrapper}");
}

#[test]
fn a_class_with_a_page_keeps_its_links() {
    // Exported, and `internal` (documented under `\keyword{internal}`, which
    // wins over `noexport`): the links can render, so they stay.
    for (noexport, internal) in [(false, false), (true, true)] {
        let wrapper = r6_linked_wrapper(noexport, internal);
        assert_eq!(
            wrapper.matches("[`takes_scope`]").count(),
            3,
            "noexport = {noexport}, internal = {internal}:\n{wrapper}"
        );
    }
}

// endregion

// region: S3 methods for replacement generics (#1853)

/// The formals of the generated `<generic>.<Class>` S3 method.
fn s3_method_formals(wrapper: &str, method: &str) -> String {
    let head = format!("{} <- function(", crate::naming::r_def_name(method));
    let line = wrapper
        .lines()
        .find(|l| l.starts_with(&head))
        .unwrap_or_else(|| panic!("no `{head}` in:\n{wrapper}"));
    line[head.len()..]
        .strip_suffix(") {")
        .unwrap_or_else(|| panic!("unexpected definition line `{line}`"))
        .to_string()
}

/// `R CMD check` (`tools::checkReplaceFuns()`) requires the last formal of a
/// replacement method to be `value`, so the dispatch `...` every S3 method
/// gets goes before it; any other generic keeps `...` last.
#[test]
fn s3_replacement_method_keeps_value_last() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Slots {
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(s3(generic = "[[<-"))]
            pub fn set_at(&mut self, i: i32, value: f64) { unimplemented!() }
            #[miniextendr(s3(generic = "names<-"))]
            pub fn rename(&mut self, value: Vec<String>) { unimplemented!() }
            #[miniextendr(s3(generic = "[<-"))]
            pub fn set_many(&mut self, i: Vec<i32>, _rest: &Dots, value: Vec<f64>) {
                unimplemented!()
            }
            #[miniextendr(s3(generic = "[["))]
            pub fn at(&self, i: i32) -> f64 { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::S3, item_impl);
    let wrapper = generate_s3_r_wrapper(&parsed);
    assert_eq!(
        s3_method_formals(&wrapper, "[[<-.Slots"),
        "x, i, ..., value"
    );
    assert_eq!(
        s3_method_formals(&wrapper, "names<-.Slots"),
        "x, ..., value"
    );
    assert_eq!(s3_method_formals(&wrapper, "[<-.Slots"), "x, i, ..., value");
    assert_eq!(s3_method_formals(&wrapper, "[[.Slots"), "x, i, ...");
}

// endregion

// region: the argument-count marker on methods (#1860)

/// `NArgs` on impl-block methods: no formal, `nargs()` in the `.Call()` at its
/// position, no `@param` filler, and `value` stays the last formal of a
/// replacement method with a trailing `NArgs`. A method without it keeps its
/// wrapper (`snapshot_s3_basic` is unchanged).
#[test]
fn snapshot_s3_nargs() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Bag {
            pub fn new(values: Vec<f64>) -> Self { unimplemented!() }
            /// Element `i`; refuses `h[[i, ]]`.
            #[miniextendr(s3(generic = "[["))]
            pub fn at(&self, i: i32, nargs: NArgs) -> f64 { unimplemented!() }
            /// Replace element `i`.
            #[miniextendr(s3(generic = "[[<-"))]
            pub fn set_at(&mut self, i: i32, value: f64, _nargs: miniextendr_api::NArgs) {
                unimplemented!()
            }
        }
    };
    let parsed = parse_impl(ClassSystem::S3, item_impl);
    let wrapper = generate_s3_r_wrapper(&parsed);
    assert_eq!(s3_method_formals(&wrapper, "[[.Bag"), "x, i, ...");
    assert_eq!(s3_method_formals(&wrapper, "[[<-.Bag"), "x, i, ..., value");
    assert!(!wrapper.contains("@param nargs"), "{wrapper}");
    insta::assert_snapshot!(wrapper);
}

/// An R6 method's count is its own call's, without the object: `nargs()` in
/// the method body, no formal.
#[test]
fn r6_method_takes_nargs() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Bag {
            pub fn new(values: Vec<f64>) -> Self { unimplemented!() }
            pub fn pick(&self, i: i32, n: NArgs) -> f64 { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::R6, item_impl);
    let wrapper = generate_r6_r_wrapper(&parsed);
    assert!(wrapper.contains("\"pick\", function(i) {"), "{wrapper}");
    assert!(wrapper.contains("private$.ptr, i, nargs())"), "{wrapper}");
    assert!(!wrapper.contains("@param n "), "{wrapper}");
}

// endregion

// region: field syntax of `r_data_accessors` on S3, S4 and env (#1848)

fn parse_attrs_err(attrs: &str) -> String {
    syn::parse_str::<ImplAttrs>(attrs)
        .expect_err("expected a parse error")
        .to_string()
}

fn field_syntax_impl(class_system: ClassSystem, mode: RDataAccessors) -> ParsedImpl {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Engine {
            pub fn new(n: i32) -> Self { unimplemented!() }
            pub fn size(&self) -> i32 { unimplemented!() }
        }
    };
    let mut attrs = default_impl_attrs(class_system);
    attrs.r_data_accessors = mode;
    ParsedImpl::parse(attrs, item_impl).expect("failed to parse impl")
}

#[test]
fn parse_field_syntax_options() {
    for (attrs, system, mode) in [
        (
            "s3(r_data_accessors)",
            ClassSystem::S3,
            RDataAccessors::GetSet,
        ),
        (
            "s4(r_data_accessors)",
            ClassSystem::S4,
            RDataAccessors::GetSet,
        ),
        (
            "env(r_data_accessors)",
            ClassSystem::Env,
            RDataAccessors::GetSet,
        ),
        (
            "s3(r_data_accessors = \"get\")",
            ClassSystem::S3,
            RDataAccessors::GetOnly,
        ),
        (
            "s4(r_data_accessors = \"get\"), class = \"Motor\"",
            ClassSystem::S4,
            RDataAccessors::GetOnly,
        ),
        (
            "env(r_data_accessors = \"get\",)",
            ClassSystem::Env,
            RDataAccessors::GetOnly,
        ),
        (
            "s3(r_data_accessors = \"read_only\")",
            ClassSystem::S3,
            RDataAccessors::ReadOnly,
        ),
        (
            "s4(r_data_accessors = \"read_only\")",
            ClassSystem::S4,
            RDataAccessors::ReadOnly,
        ),
        (
            "env(r_data_accessors = \"read_only\")",
            ClassSystem::Env,
            RDataAccessors::ReadOnly,
        ),
        ("s3", ClassSystem::S3, RDataAccessors::Off),
    ] {
        let parsed: ImplAttrs = syn::parse_str(attrs).unwrap();
        assert_eq!(parsed.class_system, system, "{attrs}");
        assert_eq!(parsed.r_data_accessors, mode, "{attrs}");
    }
}

#[test]
fn parse_field_syntax_options_refusals() {
    let err = parse_attrs_err("s3(r_data)");
    assert!(err.contains("unknown s3 option: r_data"), "{err}");
    let err = parse_attrs_err("env(r_data_accessors = \"set\")");
    assert!(
        err.contains("unknown `r_data_accessors` value \"set\""),
        "{err}"
    );
    for attrs in [
        "r6(r_data_accessors = \"get\")",
        "s7(r_data_accessors = \"get\")",
        "r6(r_data_accessors = \"read_only\")",
        "s7(r_data_accessors = \"read_only\")",
    ] {
        let err = parse_attrs_err(attrs);
        assert!(
            err.contains("applies to `s3`, `s4` and `env` classes"),
            "{attrs}: {err}"
        );
        // R6 and S7 mark a field they must not write (#2268).
        assert!(err.contains("`#[r_data(read_only)]`"), "{attrs}: {err}");
    }
    let err = parse_attrs_err("s3(r_data_accessors = \"readonly\")");
    assert!(
        err.contains("`r_data_accessors = \"read_only\"` (getters, and setters that refuse)"),
        "{err}"
    );
    let err = parse_attrs_err("vctrs(r_data_accessors)");
    assert!(
        err.contains("vctrs classes have no `r_data_accessors`"),
        "{err}"
    );
}

/// Without the option an S3 / S4 class gets no field methods and an env
/// class's `$` keeps only its method lookup.
#[test]
fn field_syntax_is_opt_in() {
    let s3 = generate_s3_r_wrapper(&field_syntax_impl(ClassSystem::S3, RDataAccessors::Off));
    assert!(!s3.contains("$.Engine"), "{s3}");
    assert!(!s3.contains(".rdata_"), "{s3}");
    let s4 = generate_s4_r_wrapper(&field_syntax_impl(ClassSystem::S4, RDataAccessors::Off));
    assert!(!s4.contains(".rdata_"), "{s4}");
    let env = generate_env_r_wrapper(&field_syntax_impl(ClassSystem::Env, RDataAccessors::Off));
    assert!(!env.contains(".rdata_"), "{env}");
    assert!(!env.contains("`$<-.Engine`"), "{env}");
}

#[test]
fn s3_field_methods() {
    let wrapper =
        generate_s3_r_wrapper(&field_syntax_impl(ClassSystem::S3, RDataAccessors::GetSet));
    // R's formals, `value` last (#1853).
    assert_eq!(s3_method_formals(&wrapper, "$.Engine"), "x, name");
    assert_eq!(
        s3_method_formals(&wrapper, "[[.Engine"),
        "x, i, ..., exact = TRUE"
    );
    assert_eq!(s3_method_formals(&wrapper, "$<-.Engine"), "x, name, value");
    assert_eq!(
        s3_method_formals(&wrapper, "[[<-.Engine"),
        "x, i, ..., value"
    );
    assert_eq!(s3_method_formals(&wrapper, "as.list.Engine"), "x, ...");
    // The pointer readers raise through their method frame, including
    // when the unused-dots path must check liveness first (#1901, #2174).
    assert_eq!(
        wrapper
            .matches(".miniextendr_field_value(.val, environment())")
            .count(),
        2
    );
    assert_eq!(
        wrapper
            .matches(".miniextendr_raise_condition(.val, environment())")
            .count(),
        8
    );
    assert_eq!(
        wrapper
            .matches(".miniextendr_value(.val, environment())")
            .count(),
        3,
        "{wrapper}"
    );
    assert!(
        wrapper.contains("if (!is.character(get0(\".rdata_fields_Engine\""),
        "{wrapper}"
    );
    assert_s3_readers(&wrapper, "Engine");
    // The writer refuses any argument in `...` on the bare pointer too, with
    // the type's `field_error` classes; a list or environment receiver hands
    // them to its own `[[<-` (#2174).
    assert!(
        wrapper.contains("`[[<-.Engine` <- function(x, i, ..., value) {\n  if (typeof(x) == \"externalptr\") {\n    if (...length()) .miniextendr_check_dots(...names(), ...length(), c(\"x\", \"i\", \"value\"), class = .rdata_error_class_Engine, call = environment())\n  }\n  if (!is.character(i) || length(i) != 1L || is.na(match(i, .rdata_fields_Engine))) {\n"),
        "{wrapper}"
    );
    insta::assert_snapshot!(wrapper);
}

/// The liveness check every S3 reader starts with under `restored(refuse =
/// "every_read")` (#1901, #1919), on a pointer, list or environment receiver.
const S3_EVERY_READ_CHECK: &str =
    ".__MX_IF_LIVE__\n  if (typeof(x) %in% c(\"externalptr\", \"list\", \"environment\")";

/// Both bare-pointer reads share one entry, selected before R's field
/// switch. Lists and environments must still reach their own elements.
fn assert_s3_native_reads(wrapper: &str, class: &str, list: bool) {
    let entry = crate::naming::sidecar_read_c_name("Engine");
    let policy = if list { "TRUE" } else { "FALSE" };
    for (generic, formals) in [("$", "x, name"), ("[[", "x, i, ..., exact = TRUE")] {
        let def = crate::naming::r_def_name(&format!("{generic}.{class}"));
        let start =
            format!("{def} <- function({formals}) {{\n  if (typeof(x) == \"externalptr\") {{\n");
        let method = wrapper
            .split_once(&start)
            .unwrap_or_else(|| panic!("{start}: {wrapper}"))
            .1;
        let (pointer, other) = method.split_once("\n  }\n").unwrap();
        assert_eq!(pointer.matches(".Call(").count(), 1, "{pointer}");
        let (before, call) = pointer
            .split_once(&format!(".Call({entry}, x, environment(), quote("))
            .unwrap();
        assert!(
            call.contains(&format!("), \"{class}\", {policy})")),
            "{call}"
        );
        assert!(call.contains(".miniextendr_field_value(.val, environment())"));
        assert!(!pointer.contains("match("));
        assert!(!pointer.contains(".rdata_get_"));
        assert!(other.starts_with(S3_EVERY_READ_CHECK));
        if generic == "$" {
            assert!(call.starts_with("name)"));
            assert!(other.contains("if (is.list(x)) return(.subset2(x, name))"));
            assert!(other.contains(".rdata_get_Engine(x, name)"));
        } else {
            assert!(before.contains("if (...length()) {"));
            assert!(
                before.find(".rdata_live_Engine(x, TRUE)").unwrap()
                    < before.find(".miniextendr_check_dots(").unwrap()
            );
            assert!(before.contains("c(\"x\", \"i\", \"exact\"), class = .rdata_error_class_Engine, call = environment()"));
            assert!(call.starts_with("if (is.object(i)) .miniextendr_field_object("));
            assert!(other.contains("return(NextMethod(exact = TRUE))"));
            assert!(other.contains(".rdata_get_Engine(x, i)"));
        }
    }
}

fn assert_s3_readers(wrapper: &str, class: &str) {
    assert_s3_native_reads(wrapper, class, false);
    // No prefix match, no partial-match warning and no NULL for an unknown
    // name on a read.
    let reads_end = wrapper.find("`$<-.").unwrap_or(wrapper.len());
    for absent in ["pmatch(", "warnPartialMatchDollar", "return(NULL)"] {
        assert!(
            !wrapper[..reads_end].contains(absent),
            "{absent}: {wrapper}"
        );
    }
    assert!(
        wrapper.contains("#' @param name A field name, exactly; on the pointer itself any other name is an error."),
        "{wrapper}"
    );
    assert!(
        wrapper.contains(&format!(
            "#' @method names {class}\n#' @export\nnames.{class} <- function(x) {{\n{S3_EVERY_READ_CHECK}"
        )),
        "{wrapper}"
    );
    assert!(
        wrapper.contains("  }\n.__MX_END__\n  if (typeof(x) != \"externalptr\") return(NextMethod())\n  .rdata_fields_Engine\n}\n"),
        "{wrapper}"
    );
    assert!(
        wrapper.contains(&format!(
            "as.list.{class} <- function(x, ...) {{\n{S3_EVERY_READ_CHECK}"
        )),
        "{wrapper}"
    );
    assert!(
        wrapper.contains("  }\n.__MX_END__\n  if (is.environment(x)) return(as.list.environment(x, ...))\n  if (typeof(x) != \"externalptr\") return(NextMethod())\n  if (...length()) .miniextendr_check_dots(...names(), ...length(), \"x\", class = .rdata_error_class_Engine, call = environment())\n  .val <- .rdata_list_Engine(x)\n"),
        "{wrapper}"
    );
    assert!(wrapper.contains("  names(.val) <- .rdata_fields_Engine\n  .val\n}"));
    assert!(!wrapper.contains("for (.k in seq_along(.rdata_fields_Engine)"));
    assert!(
        wrapper.contains(&format!(
            "#' @exportS3Method utils::.DollarNames\n.DollarNames.{class} <- function(x, pattern = \"\") {{\n.__MX_IF_LIVE__\n  if (!.rdata_live_Engine(x, FALSE)) return(grep(pattern, .rdata_fields_Engine, value = TRUE))\n.__MX_END__\n  grep(pattern, c(.rdata_fields_Engine, if (typeof(x) != \"externalptr\") names(x)), value = TRUE)\n}}\n"
        )),
        "{wrapper}"
    );
    // Never the `@method` + `@export` pair, whose unqualified
    // `S3method(.DollarNames, Class)` fails to load with only base attached.
    assert!(!wrapper.contains("@method .DollarNames"), "{wrapper}");
}

/// `lookup = "list"` (#1891, #1922): on the bare pointer an unknown name
/// or `NA` reads NULL and `[[` takes a logical or a fractional position, as
/// for a list, but `$` takes an exact name only: no `pmatch()` and no
/// partial-match warning. The rest of the readers are the default's.
#[test]
fn s3_field_methods_list_lookup() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Engine {}
    };
    let mut attrs: ImplAttrs =
        syn::parse_str("s3(r_data_accessors = \"get\", lookup = \"list\")").unwrap();
    attrs.class_name = Some("engine_rec".to_string());
    attrs.preconditions = Some(true);
    assert_eq!(attrs.field_lookup, FieldLookup::List);
    let wrapper = generate_s3_r_wrapper(&ParsedImpl::parse(attrs, item_impl).unwrap());
    assert_s3_native_reads(&wrapper, "engine_rec", true);
    for absent in [
        "pmatch(",
        "warnPartialMatchDollar",
        ".rdata_no_field_Engine",
    ] {
        assert!(!wrapper.contains(absent), "{absent}: {wrapper}");
    }
    assert!(
        wrapper.contains("#' @param name A field name, exactly; on the pointer itself any other name reads `NULL`."),
        "{wrapper}"
    );
}

#[test]
fn parse_lookup_option() {
    let attrs: ImplAttrs = syn::parse_str("s3(r_data_accessors, lookup = \"strict\")").unwrap();
    assert_eq!(attrs.field_lookup, FieldLookup::Strict);
    let attrs: ImplAttrs = syn::parse_str("s3(lookup = \"list\", r_data_accessors)").unwrap();
    assert_eq!(attrs.field_lookup, FieldLookup::List);
    let attrs: ImplAttrs = syn::parse_str("s3(r_data_accessors)").unwrap();
    assert_eq!(attrs.field_lookup, FieldLookup::Strict);
    for (attrs, expected) in [
        ("s3(lookup = \"strict\")", "add `r_data_accessors`"),
        (
            "s3(r_data_accessors, lookup = \"exact\")",
            "unknown `lookup` value \"exact\"",
        ),
        (
            "s3(r_data_accessors, lookup = \"strict\", lookup = \"strict\")",
            "`lookup` is given twice",
        ),
        (
            "s4(r_data_accessors, lookup = \"strict\")",
            "unknown s4 option: lookup",
        ),
        (
            "env(r_data_accessors, lookup = \"strict\")",
            "unknown env option: lookup",
        ),
    ] {
        let err = parse_attrs_err(attrs);
        assert!(err.contains(expected), "{attrs}: {err}");
    }
    // The S3 message names the option; the others don't offer it.
    assert!(parse_attrs_err("s3(r_data_accesors)").contains("lookup = \"list\""));
    assert!(!parse_attrs_err("s4(r_data_accesors)").contains("lookup"));
}

/// `list_methods` (#2896): `length`, `[`, `c`, `unlist` and `with` on
/// `as.list(x)`, registered and documented as the other readers are, each
/// starting with the `every_read` check. `length()` counts the names and
/// reads no value. A class without the flag gets none of them.
#[test]
fn s3_field_methods_list_methods() {
    let generate = |attrs: &str| {
        let item_impl: syn::ItemImpl = syn::parse_quote! {
            impl Engine {}
        };
        let mut attrs: ImplAttrs = syn::parse_str(attrs).unwrap();
        attrs.preconditions = Some(true);
        generate_s3_r_wrapper(&ParsedImpl::parse(attrs, item_impl).unwrap())
    };
    let wrapper = generate("s3(r_data_accessors, lookup = \"list\", list_methods)");
    let plain = generate("s3(r_data_accessors, lookup = \"list\")");
    for (generic, formals, receiver) in [
        ("length", "x", "x"),
        ("[", "x, i, ...", "x"),
        ("c", "..., recursive = FALSE, use.names = TRUE", "..1"),
        ("unlist", "x, recursive = TRUE, use.names = TRUE", "x"),
        ("with", "data, expr, ...", "data"),
    ] {
        let name = crate::naming::r_def_name(&format!("{generic}.Engine"));
        assert!(
            wrapper.contains(&format!(
                "#' @method {generic} Engine\n#' @export\n{name} <- function({formals}) {{\n.__MX_IF_LIVE__\n  if (typeof({receiver}) %in% c(\"externalptr\", \"list\", \"environment\")) {{\n    .val <- .rdata_live_Engine({receiver}, TRUE)\n"
            )),
            "{generic}: {wrapper}"
        );
        assert!(
            !plain.contains(&format!("@method {generic} Engine")),
            "{generic}: {plain}"
        );
    }
    insta::assert_snapshot!(wrapper);
}

/// `list_methods` needs `r_data_accessors` and `lookup = "list"`, and is an
/// S3 option.
#[test]
fn parse_list_methods_option() {
    let attrs: ImplAttrs =
        syn::parse_str("s3(list_methods, lookup = \"list\", r_data_accessors = \"get\")").unwrap();
    assert!(attrs.list_methods);
    assert!(!attrs.selective);
    let attrs: ImplAttrs =
        syn::parse_str(r#"s3(list_methods(selective), lookup = "list", r_data_accessors)"#)
            .unwrap();
    assert!(attrs.selective);
    assert!(parse_attrs_err("s3(list_methods(typo))").contains("list_methods(selective)"));
    let attrs: ImplAttrs = syn::parse_str("s3(r_data_accessors, lookup = \"list\")").unwrap();
    assert!(!attrs.list_methods);
    for (attrs, expected) in [
        ("s3(list_methods)", "add `r_data_accessors`"),
        (
            "s3(lookup = \"list\", list_methods)",
            "`list_methods` adds `length`",
        ),
        (
            "s3(r_data_accessors, list_methods)",
            "add `lookup = \"list\"`",
        ),
        (
            "s3(r_data_accessors, lookup = \"strict\", list_methods)",
            "add `lookup = \"list\"`",
        ),
        (
            "s3(r_data_accessors, lookup = \"list\", list_methods, list_methods)",
            "`list_methods` is given twice",
        ),
        (
            "s4(r_data_accessors, list_methods)",
            "unknown s4 option: list_methods",
        ),
        (
            "env(r_data_accessors, list_methods)",
            "unknown env option: list_methods",
        ),
    ] {
        let err = parse_attrs_err(attrs);
        assert!(err.contains(expected), "{attrs}: {err}");
    }
    assert!(parse_attrs_err("s3(r_data_accesors)").contains("list_methods"));
    assert!(!parse_attrs_err("s4(r_data_accesors)").contains("list_methods"));
}

/// An impl method on a generic `list_methods` covers is refused, naming the
/// option, and is the package's own without the flag.
#[test]
fn list_methods_collisions() {
    for generic in ["length", "[", "[<-", "c", "unlist", "with"] {
        let parse = |attrs: &str| {
            let item_impl: syn::ItemImpl = syn::parse_quote! {
                impl Engine {
                    #[miniextendr(s3(generic = #generic))]
                    pub fn own(&self) -> i32 { unimplemented!() }
                }
            };
            ParsedImpl::parse(syn::parse_str(attrs).unwrap(), item_impl)
        };
        let Err(err) = parse("s3(r_data_accessors, lookup = \"list\", list_methods)") else {
            panic!("two `{generic}` methods")
        };
        let err = err.to_string();
        assert!(
            err.contains(&format!(
                "`own` defines the `{generic}` method of `Engine`, which `s3(list_methods)` generates"
            )),
            "{err}"
        );
        assert!(parse("s3(r_data_accessors, lookup = \"list\")").is_ok());
    }
}

/// The getters-only form generates the readers (`$`, `[[`, `names`,
/// `as.list`, `.DollarNames`) and no `$<-` / `[[<-`.
#[test]
fn s3_field_methods_getters_only() {
    let wrapper =
        generate_s3_r_wrapper(&field_syntax_impl(ClassSystem::S3, RDataAccessors::GetOnly));
    assert_eq!(s3_method_formals(&wrapper, "$.Engine"), "x, name");
    assert_eq!(
        s3_method_formals(&wrapper, "[[.Engine"),
        "x, i, ..., exact = TRUE"
    );
    assert_s3_readers(&wrapper, "Engine");
    assert!(!wrapper.contains("`$<-.Engine`"), "{wrapper}");
    assert!(!wrapper.contains("`[[<-.Engine`"), "{wrapper}");
    assert!(!wrapper.contains(".rdata_set_Engine"), "{wrapper}");
}

/// The read-only form (#2268) generates the readers and writers that refuse
/// every field with the derive's `.rdata_read_only_<Type>`, on the method's
/// call; a name that is not a field goes where it goes under the setters
/// (refused on the bare pointer, a list's or environment's own otherwise).
/// Nothing calls `.rdata_set_<Type>`.
#[test]
fn field_methods_read_only_form() {
    let refuse = |name: &str| format!("  .rdata_read_only_Engine({name}, x, environment())\n}}");
    let value = "#' @param value A value for a field; the fields are read-only, so the assignment is refused.";

    let s3 = generate_s3_r_wrapper(&field_syntax_impl(
        ClassSystem::S3,
        RDataAccessors::ReadOnly,
    ));
    assert_s3_readers(&s3, "Engine");
    assert_eq!(s3_method_formals(&s3, "$<-.Engine"), "x, name, value");
    assert_eq!(s3_method_formals(&s3, "[[<-.Engine"), "x, i, ..., value");
    assert!(
        s3.contains(&format!(
            "  if (is.na(match(name, .rdata_fields_Engine))) {{\n    if (typeof(x) == \"externalptr\") \
             .rdata_no_field_Engine(name, environment(), \"Engine\")\n    return(NextMethod())\n  }}\n{}",
            refuse("name")
        )),
        "{s3}"
    );
    assert!(s3.contains(&refuse("i")), "{s3}");
    assert!(s3.contains(value), "{s3}");
    assert!(!s3.contains(".rdata_set_Engine"), "{s3}");

    let s4 = generate_s4_r_wrapper(&field_syntax_impl(
        ClassSystem::S4,
        RDataAccessors::ReadOnly,
    ));
    assert!(
        s4.contains(
            "methods::setMethod(\"$<-\", \"Engine\", function(x, name, value) {\n  if (is.na(match(name, \
             .rdata_fields_Engine))) .rdata_no_field_Engine(name, environment(), \"Engine\")\n  \
             .rdata_read_only_Engine(name, x, environment())\n})"
        ),
        "{s4}"
    );
    assert!(s4.contains("#' @exportMethod $<-"), "{s4}");
    assert!(s4.contains("#' @exportMethod [[<-"), "{s4}");
    assert!(s4.contains(&refuse("i")), "{s4}");
    assert!(s4.contains(value), "{s4}");
    assert!(!s4.contains(".rdata_set_Engine"), "{s4}");

    let env = generate_env_r_wrapper(&field_syntax_impl(
        ClassSystem::Env,
        RDataAccessors::ReadOnly,
    ));
    assert!(env.contains(&refuse("name")), "{env}");
    assert!(env.contains("`[[<-.Engine` <- `$<-.Engine`"), "{env}");
    assert!(!env.contains(".rdata_set_Engine"), "{env}");

    // A class setting the blocks must agree on.
    let settings = field_syntax_impl(ClassSystem::S3, RDataAccessors::ReadOnly).class_settings();
    assert!(
        settings.contains("s3(r_data_accessors = \"read_only\")"),
        "{settings}"
    );
}

/// A package that builds its objects itself: an impl with `class = "..."`
/// and no constructor (and no methods) still emits the readers, for a
/// pointer the package classes by hand.
#[test]
fn s3_field_methods_without_a_constructor() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Engine {}
    };
    let mut attrs = default_impl_attrs(ClassSystem::S3);
    attrs.r_data_accessors = RDataAccessors::GetOnly;
    attrs.class_name = Some("engine_rec".to_string());
    let class = super::s3_class::generate_s3_class(&ParsedImpl::parse(attrs, item_impl).unwrap());
    let wrapper = class.render();
    assert!(!wrapper.contains("new_engine_rec"), "{wrapper}");
    assert_eq!(s3_method_formals(&wrapper, "$.engine_rec"), "x, name");
    assert_eq!(
        s3_method_formals(&wrapper, "[[.engine_rec"),
        "x, i, ..., exact = TRUE"
    );
    assert_s3_readers(&wrapper, "engine_rec");
    assert!(!wrapper.contains("`$<-.engine_rec`"), "{wrapper}");
    // The methods document `x` on the class page.
    assert!(
        wrapper.contains("#' @rdname engine_rec\n#' @param x An object.\n#' @param name"),
        "{wrapper}"
    );
    // The class environment, named by the class, is only the env part,
    // which the writer keeps for a trait namespace (#2289). Without one it
    // binds nothing: it would bind a same-named constructor of the package
    // a second time (#1918).
    assert!(
        class.env.join("\n").contains(
            "#' @rdname engine_rec\n#' @export\nengine_rec <- new.env(parent = emptyenv())"
        ),
        "{:?}",
        class.env
    );
    assert!(!wrapper.contains("new.env("), "{wrapper}");
    assert!(class.tail.is_empty(), "{:?}", class.tail);
}

/// A readers-only impl of a class named as its Rust type has the class
/// environment as its env part, which the wrapper writer keeps when a trait
/// impl's static methods or consts land in `Class$Trait` (#2264).
#[test]
fn s3_field_methods_without_a_constructor_mark_the_type_env() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Engine {}
    };
    let mut attrs = default_impl_attrs(ClassSystem::S3);
    attrs.r_data_accessors = RDataAccessors::GetOnly;
    let class = super::s3_class::generate_s3_class(&ParsedImpl::parse(attrs, item_impl).unwrap());
    let env = class.env.join("\n");
    assert!(
        env.contains("#' @export\nEngine <- new.env(parent = emptyenv())"),
        "{env}"
    );
    for part in [&class.head, &class.members, &class.tail] {
        assert!(!part.join("\n").contains("new.env("), "{part:?}");
    }
    assert!(class.tail.is_empty(), "{:?}", class.tail);
}

/// With a constructor the class environment holds `Class$new`, so it is
/// the tail, with that binding, and the env part is empty.
#[test]
fn s3_constructor_env_is_the_tail() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Engine {
            pub fn new(n: i32) -> Self { unimplemented!() }
        }
    };
    let class = super::s3_class::generate_s3_class(
        &ParsedImpl::parse(default_impl_attrs(ClassSystem::S3), item_impl).unwrap(),
    );
    assert!(class.env.is_empty(), "{:?}", class.env);
    assert!(
        class.tail.join("\n").contains(
            "#' @rdname Engine\n#' @export\nEngine <- new.env(parent = emptyenv())\n\n\
             Engine$new <- new_engine"
        ),
        "{:?}",
        class.tail
    );
}

/// `internal` keeps the readers on the class's page (`\keyword{internal}`),
/// as for S4: only the exports change (#1918).
#[test]
fn s3_field_methods_internal_stay_documented() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Engine {}
    };
    let mut attrs = default_impl_attrs(ClassSystem::S3);
    attrs.r_data_accessors = RDataAccessors::GetOnly;
    attrs.class_name = Some("engine_rec".to_string());
    attrs.internal = true;
    let wrapper = generate_s3_r_wrapper(&ParsedImpl::parse(attrs, item_impl).unwrap());
    assert!(
        !wrapper.contains("#' @noRd\n#' @method $ engine_rec"),
        "{wrapper}"
    );
    assert!(wrapper.contains("#' @rdname engine_rec\n"), "{wrapper}");
    assert!(
        wrapper.contains("#' @method $ engine_rec\n#' @export"),
        "{wrapper}"
    );
}

/// The helpers are named by the Rust type, the methods by the R class.
#[test]
fn s3_field_methods_under_a_class_rename() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Engine {
            pub fn new(n: i32) -> Self { unimplemented!() }
        }
    };
    let mut attrs = default_impl_attrs(ClassSystem::S3);
    attrs.r_data_accessors = RDataAccessors::GetSet;
    attrs.class_name = Some("Motor".to_string());
    let wrapper = generate_s3_r_wrapper(&ParsedImpl::parse(attrs, item_impl).unwrap());
    assert!(
        wrapper.contains("`$.Motor` <- function(x, name) {"),
        "{wrapper}"
    );
    assert!(wrapper.contains("#' @method $<- Motor"), "{wrapper}");
    assert!(wrapper.contains(".rdata_get_Engine(x, name)"), "{wrapper}");
    // The methods document `x` / `value` on the class page.
    assert!(
        wrapper.contains("#' @param value The new value of the field."),
        "{wrapper}"
    );
}

/// An impl-level `@rdname` puts the field methods on the author's topic
/// (#1900): no generated `@param` lines, and `@order NaN` so the topic's own
/// block names the page. S4 and env classes follow it too.
#[test]
fn field_methods_follow_the_impl_rdname() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        /// @rdname engine_api
        impl Engine {
            pub fn new(n: i32) -> Self { unimplemented!() }
        }
    };
    for (system, generate) in [
        (
            ClassSystem::S3,
            generate_s3_r_wrapper as fn(&ParsedImpl) -> String,
        ),
        (ClassSystem::S4, generate_s4_r_wrapper),
        (ClassSystem::Env, generate_env_r_wrapper),
    ] {
        let mut attrs = default_impl_attrs(system);
        attrs.r_data_accessors = RDataAccessors::GetSet;
        let wrapper = generate(&ParsedImpl::parse(attrs, item_impl.clone()).unwrap());
        let mut methods = 0;
        for definition in [
            "`$.Engine` <- function",
            "methods::setMethod(\"$\", \"Engine\"",
            ".DollarNames.Engine <- function",
            "`$<-.Engine` <- function",
            "methods::setMethod(\"$<-\", \"Engine\"",
            "methods::setMethod(\"[[\", \"Engine\"",
            "methods::setMethod(\"[[<-\", \"Engine\"",
        ] {
            let Some(at) = wrapper.find(definition) else {
                continue;
            };
            methods += 1;
            let block = &wrapper[wrapper[..at].rfind("\n\n").unwrap_or(0)..at];
            let block = &block[block.find("#' @rdname").expect("page tag")..];
            assert!(
                block.starts_with("#' @rdname engine_api\n#' @order NaN\n"),
                "{system:?} {definition}: {block}"
            );
            assert!(
                !block.contains("@param"),
                "{system:?} {definition}: {block}"
            );
        }
        assert!(methods >= 2, "{system:?}: {wrapper}");
    }
}

#[test]
fn s4_field_methods() {
    let wrapper =
        generate_s4_r_wrapper(&field_syntax_impl(ClassSystem::S4, RDataAccessors::GetSet));
    assert!(
        wrapper.contains("methods::setMethod(\"$\", \"Engine\", function(x, name) {"),
        "{wrapper}"
    );
    assert!(
        wrapper.contains("methods::setMethod(\"$<-\", \"Engine\", function(x, name, value) {"),
        "{wrapper}"
    );
    assert!(
        wrapper.contains(".rdata_get_Engine(x@ptr, name)"),
        "{wrapper}"
    );
    assert!(wrapper.contains("#' @exportMethod $<-"), "{wrapper}");
    for expected in [
        "methods::setMethod(\"[[\", \"Engine\", function(x, i, j, ...) {",
        "methods::setMethod(\"[[<-\", \"Engine\", function(x, i, j, ..., value) {",
        ".rdata_get_Engine(x@ptr, i)",
        ".rdata_set_Engine(x@ptr, i, value)",
        "#' @exportMethod [[",
        "#' @exportMethod [[<-",
    ] {
        assert!(
            wrapper.contains(expected),
            "missing {expected} in {wrapper}"
        );
    }
    // `.DollarNames` is an S3 method on the S4 class, registered with the
    // qualified generic; it lists the fields only (an S4 object is no list).
    let dollar_names = "#' @exportS3Method utils::.DollarNames\n.DollarNames.Engine <- function(x, pattern = \"\") {\n  grep(pattern, .rdata_fields_Engine, value = TRUE)\n}\n";
    assert!(wrapper.contains(dollar_names), "{wrapper}");
    assert!(!wrapper.contains("@method .DollarNames"), "{wrapper}");
    insta::assert_snapshot!(wrapper);

    let getters =
        generate_s4_r_wrapper(&field_syntax_impl(ClassSystem::S4, RDataAccessors::GetOnly));
    assert!(getters.contains("methods::setMethod(\"$\""), "{getters}");
    assert!(getters.contains(dollar_names), "{getters}");
    assert!(!getters.contains("methods::setMethod(\"$<-\""), "{getters}");
    assert!(getters.contains("methods::setMethod(\"[[\""), "{getters}");
    assert!(
        !getters.contains("methods::setMethod(\"[[<-\""),
        "{getters}"
    );
}

#[test]
fn env_field_methods() {
    let wrapper =
        generate_env_r_wrapper(&field_syntax_impl(ClassSystem::Env, RDataAccessors::GetSet));
    // The field branch comes before the method lookup.
    let branch = wrapper
        .find(".rdata_get_Engine(self, name)")
        .expect("field branch");
    let lookup = wrapper
        .find(".miniextendr_env_method(self, name, Engine)")
        .expect("method lookup");
    assert!(branch < lookup, "{wrapper}");
    assert!(
        wrapper.contains("`$<-.Engine` <- function(x, name, value) {"),
        "{wrapper}"
    );
    assert!(
        wrapper.contains("`[[<-.Engine` <- `$<-.Engine`"),
        "{wrapper}"
    );
    assert!(
        wrapper.contains("#' @param name A method or field name."),
        "{wrapper}"
    );
    // `[[` reads a field first too, after refusing every argument but
    // `exact`, with the type's `field_error` classes (#2174).
    assert!(
        wrapper.contains("`[[.Engine` <- function(self, name, ..., exact = TRUE) {\n  if (...length()) .miniextendr_check_dots(...names(), ...length(), c(\"self\", \"name\", \"exact\"), class = .rdata_error_class_Engine, call = environment())\n  if (!(!is.character(name) || length(name) != 1L || is.na(match(name, .rdata_fields_Engine)))) {\n    .val <- .rdata_get_Engine(self, name)\n"),
        "{wrapper}"
    );
    assert_eq!(
        wrapper.matches(".rdata_get_Engine(self, name)").count(),
        2,
        "{wrapper}"
    );
    assert!(
        wrapper.contains("#' @param exact Ignored: names match exactly."),
        "{wrapper}"
    );
    // `.DollarNames` lists the fields, then the class's methods, since `$`
    // reaches both; it follows `[[` (and ends the wrapper in the
    // getters-only form, so no trailing newline is expected).
    let dollar_names = "  .mx_member\n}\n#' @rdname Engine\n#' @param x An object.\n#' @param pattern A regular expression; the names matching it are the completions.\n#' @exportS3Method utils::.DollarNames\n.DollarNames.Engine <- function(x, pattern = \"\") {\n  grep(pattern, c(.rdata_fields_Engine, ls(Engine)), value = TRUE)\n}";
    assert!(wrapper.contains(dollar_names), "{wrapper}");
    insta::assert_snapshot!(wrapper);

    let getters = generate_env_r_wrapper(&field_syntax_impl(
        ClassSystem::Env,
        RDataAccessors::GetOnly,
    ));
    assert!(
        getters.contains(".rdata_get_Engine(self, name)"),
        "{getters}"
    );
    assert!(getters.contains(dollar_names), "{getters}");
    assert!(!getters.contains("`$<-.Engine`"), "{getters}");
}

// region: field fallback (#2150)

/// An `impl Engine {}` with the given impl attributes, for the field
/// fallback's tests.
fn fallback_impl(attrs: &str) -> ParsedImpl {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Engine {
            pub fn new() -> Self { Engine }
        }
    };
    let mut attrs: ImplAttrs = syn::parse_str(attrs).unwrap();
    attrs.preconditions = Some(true);
    ParsedImpl::parse(attrs, item_impl).unwrap()
}

/// The fallback's read of `name` on `receiver`, as the readers emit it.
fn fallback_read(receiver: &str, name: &str, indent: &str) -> String {
    let entry = crate::naming::sidecar_fallback_c_name("Engine");
    format!(
        "{indent}.val <- .Call({entry}, {receiver}, {name}, environment())\n\
         {indent}if (inherits(.val, \"rust_condition_value\") && .miniextendr_marked(.val)) return(.miniextendr_raise_condition(.val, environment()))\n\
         {indent}if (!identical(.val, environment())) return(.val)\n"
    )
}

#[test]
fn parse_field_fallback_option() {
    for (attrs, system) in [
        (
            "s3(r_data_accessors = \"get\", fallback = \"Self::column\", fallback_names = \"Self::column_names\")",
            ClassSystem::S3,
        ),
        (
            "s4(fallback_names = \"Self::column_names\", fallback = \"Self::column\", r_data_accessors)",
            ClassSystem::S4,
        ),
        (
            "env(r_data_accessors, fallback = \"Self::column\", fallback_names = \"Self::column_names\",)",
            ClassSystem::Env,
        ),
    ] {
        let parsed: ImplAttrs = syn::parse_str(attrs).unwrap();
        assert_eq!(parsed.class_system, system, "{attrs}");
        let fallback = parsed.field_fallback.expect(attrs);
        assert_eq!(fallback.get.value(), "Self::column", "{attrs}");
        assert_eq!(
            fallback.names.map(|names| names.value()).as_deref(),
            Some("Self::column_names"),
            "{attrs}"
        );
    }
    let parsed: ImplAttrs =
        syn::parse_str("s3(r_data_accessors, fallback = \"column_of\")").unwrap();
    let fallback = parsed.field_fallback.unwrap();
    assert_eq!(fallback.get.value(), "column_of");
    assert!(fallback.names.is_none());
    let parsed: ImplAttrs = syn::parse_str("s3(r_data_accessors)").unwrap();
    assert!(parsed.field_fallback.is_none());
}

#[test]
fn parse_field_fallback_option_refusals() {
    for (attrs, expected) in [
        (
            "s3(fallback = \"Self::column\")",
            "readers of `s3(r_data_accessors)`; add `r_data_accessors`",
        ),
        (
            "env(fallback = \"Self::column\")",
            "readers of `env(r_data_accessors)`; add `r_data_accessors`",
        ),
        (
            "s3(r_data_accessors, fallback_names = \"Self::column_names\")",
            "add `fallback = \"Self::f\"`",
        ),
        (
            "s3(r_data_accessors, fallback = Self::column)",
            "`fallback` takes a path to a function in a string: `fallback = \"Self::column\"`",
        ),
        (
            "s3(r_data_accessors, fallback)",
            "`fallback` takes a path to a function in a string",
        ),
        (
            "s4(r_data_accessors, fallback = \"Self::column\", fallback_names = 1)",
            "`fallback_names` takes a path to a function in a string: `fallback_names = \"Self::column_names\"`",
        ),
        (
            "s3(r_data_accessors, fallback = \"not a path\")",
            "`fallback` must be a path to a function, e.g. `Self::column`",
        ),
        (
            "s3(r_data_accessors, fallback = \"Self::a\", fallback = \"Self::b\")",
            "`fallback` is given twice",
        ),
        (
            "r6(r_data_accessors, fallback = \"Self::column\")",
            "`fallback` applies to the `$` / `[[` readers of `s3(r_data_accessors)`",
        ),
        (
            "s7(r_data_accessors, fallback_names = \"Self::column_names\")",
            "`fallback_names` applies to the `$` / `[[` readers",
        ),
        (
            "vctrs(fallback = \"Self::column\")",
            "a vctr is an R vector with no external pointer",
        ),
    ] {
        let err = parse_attrs_err(attrs);
        assert!(err.contains(expected), "{attrs}: {err}");
    }
    assert!(parse_attrs_err("s4(r_data_accesors)").contains("fallback = \"Self::f\""));
}

/// The fallback is no class setting the blocks of a type repeat: one block
/// has it, as one has the constructor, and that block's field methods call
/// it (#1776).
#[test]
fn field_fallback_is_a_class_definition() {
    let with = fallback_impl("s3(r_data_accessors, fallback = \"Self::column\")");
    let without = fallback_impl("s3(r_data_accessors)");
    assert_eq!(with.class_settings(), without.class_settings());
    assert_eq!(
        with.class_definitions(),
        ["a constructor", "the field fallback"]
    );
    assert_eq!(without.class_definitions(), ["a constructor"]);
}

/// On an S3 bare pointer a name no field has goes to the fallback, whose
/// `None` raises `miniextendr_no_field`; a list or environment receiver
/// keeps its own elements, a position counts the fields only, `names()`,
/// `as.list()` and the writes stay the fields', and `.DollarNames()` adds
/// the fallback's names on the bare pointer.
#[test]
fn s3_field_methods_with_a_fallback() {
    let wrapper = generate_s3_r_wrapper(&fallback_impl(
        "s3(r_data_accessors, fallback = \"Self::column\", fallback_names = \"Self::column_names\")",
    ));
    assert_s3_native_reads(&wrapper, "Engine", false);
    assert!(!wrapper.contains("__mx_rdata_fallback_Engine"));
    let names_entry = crate::naming::sidecar_fallback_names_c_name("Engine");
    assert!(
        wrapper.contains(&format!(
            ".DollarNames.Engine <- function(x, pattern = \"\") {{\n.__MX_IF_LIVE__\n  if (!.rdata_live_Engine(x, FALSE)) return(grep(pattern, .rdata_fields_Engine, value = TRUE))\n.__MX_END__\n  .val <- if (typeof(x) == \"externalptr\") .Call({names_entry}, x) else names(x)\n  if (inherits(.val, \"rust_condition_value\") && .miniextendr_marked(.val)) return(.miniextendr_raise_condition(.val, environment()))\n  grep(pattern, unique(c(.rdata_fields_Engine, .val)), value = TRUE)\n}}\n"
        )),
        "{wrapper}"
    );
    // The writes, `names()` and `as.list()` are those of a class without it.
    let plain = generate_s3_r_wrapper(&fallback_impl("s3(r_data_accessors)"));
    for generic in ["names", "as.list", "$<-", "[[<-"] {
        let def = format!(
            "{} <- function(",
            crate::naming::r_def_name(&format!("{generic}.Engine"))
        );
        let method = |w: &str| {
            let start = w.find(&def).unwrap_or_else(|| panic!("{def}: {w}"));
            let end = w[start..].find("\n}\n").unwrap() + start;
            w[start..end].to_string()
        };
        assert_eq!(method(&wrapper), method(&plain), "{generic}");
    }
    assert!(
        wrapper.contains("#' @param name A field name, exactly; on the pointer itself another name is read through the class's fallback, an error when it has no value for it."),
        "{wrapper}"
    );
    assert_eq!(wrapper.matches("#' @param name ").count(), 2, "{wrapper}");
    assert!(!plain.contains("fallback"), "{plain}");
}

/// Without `fallback_names`, `.DollarNames()` offers the fields only.
#[test]
fn s3_field_methods_with_a_fallback_and_no_names() {
    let wrapper = generate_s3_r_wrapper(&fallback_impl(
        "s3(r_data_accessors, fallback = \"Self::column\")",
    ));
    assert!(
        wrapper.contains("  grep(pattern, c(.rdata_fields_Engine, if (typeof(x) != \"externalptr\") names(x)), value = TRUE)\n"),
        "{wrapper}"
    );
    assert!(!wrapper.contains("__mx_rdata_names_"), "{wrapper}");
}

/// Under `lookup = "list"` the fallback's `None` reads `NULL`, as an unknown
/// name does; `NA` reads `NULL` without asking it.
#[test]
fn s3_field_methods_with_a_fallback_under_list_lookup() {
    let wrapper = generate_s3_r_wrapper(&fallback_impl(
        "s3(r_data_accessors = \"get\", lookup = \"list\", fallback = \"Self::column\")",
    ));
    assert_s3_native_reads(&wrapper, "Engine", true);
    assert!(!wrapper.contains("__mx_rdata_fallback_Engine"));
    assert!(!wrapper.contains(".rdata_no_field_Engine"), "{wrapper}");
    assert!(
        wrapper.contains("#' @param name A field name, exactly; on the pointer itself another name is read through the class's fallback, `NULL` when it has no value for it."),
        "{wrapper}"
    );
}

/// S4: `$` and `[[` consult the fallback after the liveness check, then raise
/// `miniextendr_no_field`; `.DollarNames()` adds the fallback's names.
#[test]
fn s4_field_methods_with_a_fallback() {
    let wrapper = generate_s4_r_wrapper(&fallback_impl(
        "s4(r_data_accessors, fallback = \"Self::column\", fallback_names = \"Self::column_names\")",
    ));
    let dollar = format!(
        "  if (is.na(match(name, .rdata_fields_Engine))) {{\n.__MX_IF_LIVE__\n    .val <- .rdata_live_Engine(x@ptr, TRUE)\n    if (inherits(.val, \"rust_condition_value\") && .miniextendr_marked(.val)) return(.miniextendr_raise_condition(.val, environment()))\n.__MX_END__\n{}    .rdata_no_field_Engine(name, environment(), \"Engine\")\n  }}\n",
        fallback_read("x@ptr", "name", "    ")
    );
    assert!(wrapper.contains(&dollar), "{wrapper}");
    assert!(
        wrapper.contains(&fallback_read("x@ptr", "i", "    ")),
        "{wrapper}"
    );
    let names_entry = crate::naming::sidecar_fallback_names_c_name("Engine");
    assert!(
        wrapper.contains(&format!(
            "  .val <- .Call({names_entry}, x@ptr)\n  if (inherits(.val, \"rust_condition_value\") && .miniextendr_marked(.val)) return(.miniextendr_raise_condition(.val, environment()))\n  grep(pattern, unique(c(.rdata_fields_Engine, .val)), value = TRUE)\n}}\n"
        )),
        "{wrapper}"
    );
    assert!(
        wrapper.contains("#' @param name A field name, or a name the class's fallback reads."),
        "{wrapper}"
    );
}

/// env: `$` tries the fields, then the methods, then the fallback on the
/// bare pointer, whose `None` reads `NULL`; `.DollarNames()` lists the
/// fallback's names after the methods.
#[test]
fn env_field_methods_with_a_fallback() {
    let wrapper = generate_env_r_wrapper(&fallback_impl(
        "env(r_data_accessors, fallback = \"Self::column\", fallback_names = \"Self::column_names\")",
    ));
    let lookup = format!(
        "  .mx_member <- .miniextendr_env_method(self, name, Engine)\n  if (is.null(.mx_member)) {{\n.__MX_IF_LIVE__\n    .val <- .rdata_live_Engine(self, TRUE)\n    if (inherits(.val, \"rust_condition_value\") && .miniextendr_marked(.val)) return(.miniextendr_raise_condition(.val, environment()))\n.__MX_END__\n    if (typeof(self) == \"externalptr\") {{\n{}    }}\n  }}\n  .mx_member\n}}\n",
        fallback_read("self", "name", "      ")
    );
    assert!(wrapper.contains(&lookup), "{wrapper}");
    let names_entry = crate::naming::sidecar_fallback_names_c_name("Engine");
    assert!(
        wrapper.contains(&format!(
            "  .val <- if (typeof(x) == \"externalptr\") .Call({names_entry}, x)\n  if (inherits(.val, \"rust_condition_value\") && .miniextendr_marked(.val)) return(.miniextendr_raise_condition(.val, environment()))\n  grep(pattern, unique(c(.rdata_fields_Engine, ls(Engine), .val)), value = TRUE)\n}}"
        )),
        "{wrapper}"
    );
    assert!(
        wrapper.contains(
            "#' @param name A method or field name, or a name the class's fallback reads."
        ),
        "{wrapper}"
    );
}

/// The `.Call` entries: the value borrowed through `SidecarReceiver::borrow`, the
/// path's `Self` resolved, `None` handed back as the method's sentinel, and
/// the names entry's `character(0)` for a pointer without its Rust value.
#[test]
fn field_fallback_c_entries() {
    let mut calls = Vec::new();
    let entries = field_syntax::fallback_c_entries(&fallback_impl(
        "s3(r_data_accessors, fallback = \"Self::column\", fallback_names = \"Self::column_names\")",
    ), &mut calls)
    .to_string();
    assert!(entries.contains("const __MX_FIELD_FALLBACK"));
    assert!(entries.contains("Engine :: column (__mx_value , __mx_name)"));
    // The S3 reader calls the fallback itself: only the names have an entry.
    let entry = crate::naming::sidecar_fallback_c_name("Engine");
    let names = crate::naming::sidecar_fallback_names_c_name("Engine");
    assert!(!entries.contains(&entry), "{entries}");
    assert_eq!(calls.len(), 1);
    assert!(calls[0].to_string().contains(&names), "{}", calls[0]);
    calls.clear();
    // S4 and env still use a separate .Call with a sentinel for None.
    let entries = field_syntax::fallback_c_entries(&fallback_impl(
        "s4(r_data_accessors, fallback = \"Self::column\", fallback_names = \"Self::column_names\")",
    ), &mut calls)
    .to_string();
    for expected in [
        format!(
            "fn {entry} (x : :: miniextendr_api :: SEXP , name : :: miniextendr_api :: SEXP , none : :: miniextendr_api :: SEXP ,)"
        ),
        format!("fn {names} (x : :: miniextendr_api :: SEXP ,)"),
        "SidecarReceiver :: < Engine > :: resolve (x)".to_string(),
        "match Engine :: column (__mx_value , & __mx_name)".to_string(),
        ":: core :: option :: Option :: None => none".to_string(),
        "SidecarReceiver :: < Engine > :: try_resolve (x)".to_string(),
        "Engine :: column_names (__mx_value)".to_string(),
    ] {
        assert!(entries.contains(&expected), "{expected}: {entries}");
    }
    assert!(!entries.contains("Self ::"), "{entries}");
    assert_eq!(calls.len(), 2);
    for (def, symbol, arity) in [(&calls[0], entry, 3), (&calls[1], names, 1)] {
        let def = def.to_string();
        assert!(def.contains(&format!(r#"name : c"{symbol}""#)), "{def}");
        assert!(def.contains(&format!("numArgs : {arity}")), "{def}");
    }
    calls.clear();
    assert!(
        field_syntax::fallback_c_entries(&fallback_impl("s3(r_data_accessors)"), &mut calls)
            .is_empty()
    );
    assert!(calls.is_empty());
}

// endregion

/// A method on a generic the field methods define is refused; in the
/// getters-only form a `$<-` / `[[<-` method is the point.
#[test]
fn field_methods_collide_with_impl_methods() {
    let dollar_assign: syn::ItemImpl = syn::parse_quote! {
        impl Engine {
            pub fn new(n: i32) -> Self { unimplemented!() }
            #[miniextendr(s3(generic = "$<-"))]
            pub fn assign(&mut self, name: &str, value: i32) {}
        }
    };
    let mut attrs = default_impl_attrs(ClassSystem::S3);
    attrs.r_data_accessors = RDataAccessors::GetSet;
    let err = ParsedImpl::parse(attrs, dollar_assign.clone())
        .expect_err("a collision")
        .to_string();
    assert!(
        err.contains("defines the `$<-` method of `Engine`"),
        "{err}"
    );
    assert!(err.contains("s3(r_data_accessors = \"get\")"), "{err}");

    // The read-only form generates `$<-` too (#2268).
    let mut attrs = default_impl_attrs(ClassSystem::S3);
    attrs.r_data_accessors = RDataAccessors::ReadOnly;
    let err = ParsedImpl::parse(attrs, dollar_assign.clone())
        .expect_err("a collision")
        .to_string();
    assert!(
        err.contains("defines the `$<-` method of `Engine`"),
        "{err}"
    );
    assert!(err.contains("s3(r_data_accessors = \"get\")"), "{err}");

    let mut attrs = default_impl_attrs(ClassSystem::S3);
    attrs.r_data_accessors = RDataAccessors::GetOnly;
    assert!(ParsedImpl::parse(attrs, dollar_assign).is_ok());

    let subset: syn::ItemImpl = syn::parse_quote! {
        impl Engine {
            pub fn new(n: i32) -> Self { unimplemented!() }
            #[miniextendr(s3(generic = "[["))]
            pub fn pick(&self, i: SEXP) -> SEXP { unimplemented!() }
        }
    };
    let mut attrs = default_impl_attrs(ClassSystem::S3);
    attrs.r_data_accessors = RDataAccessors::GetOnly;
    let err = ParsedImpl::parse(attrs, subset)
        .expect_err("a collision")
        .to_string();
    assert!(err.contains("defines the `[[` method of `Engine`"), "{err}");

    // The readers added by #1891 collide in both forms: `names` (a plain
    // method name dispatches under it), `as.list` and `.DollarNames`.
    for (generic, mode) in [
        ("names", RDataAccessors::GetOnly),
        ("names", RDataAccessors::GetSet),
        ("as.list", RDataAccessors::GetOnly),
        (".DollarNames", RDataAccessors::GetSet),
    ] {
        let reader: syn::ItemImpl = syn::parse_quote! {
            impl Engine {
                pub fn new(n: i32) -> Self { unimplemented!() }
                #[miniextendr(s3(generic = #generic))]
                pub fn reader(&self) -> Vec<String> { unimplemented!() }
            }
        };
        let mut attrs = default_impl_attrs(ClassSystem::S3);
        attrs.r_data_accessors = mode;
        let err = ParsedImpl::parse(attrs, reader)
            .expect_err("a collision")
            .to_string();
        assert!(
            err.contains(&format!("defines the `{generic}` method of `Engine`")),
            "{generic}: {err}"
        );
        assert!(
            !err.contains("s3(r_data_accessors = \"get\")"),
            "{generic}: no setter advice for a reader: {err}"
        );
    }
    let plain_names: syn::ItemImpl = syn::parse_quote! {
        impl Engine {
            pub fn new(n: i32) -> Self { unimplemented!() }
            pub fn names(&self) -> Vec<String> { unimplemented!() }
        }
    };
    let mut attrs = default_impl_attrs(ClassSystem::S3);
    attrs.r_data_accessors = RDataAccessors::GetOnly;
    let err = ParsedImpl::parse(attrs, plain_names)
        .expect_err("a collision")
        .to_string();
    assert!(
        err.contains("defines the `names` method of `Engine`"),
        "{err}"
    );

    // Another class's method (`class = "..."`) is no collision.
    let other_class: syn::ItemImpl = syn::parse_quote! {
        impl Engine {
            pub fn new(n: i32) -> Self { unimplemented!() }
            #[miniextendr(s3(generic = "$", class = "other"))]
            pub fn other_dollar(&self, name: &str) -> i32 { unimplemented!() }
        }
    };
    let mut attrs = default_impl_attrs(ClassSystem::S3);
    attrs.r_data_accessors = RDataAccessors::GetSet;
    assert!(ParsedImpl::parse(attrs, other_class).is_ok());

    let s4: syn::ItemImpl = syn::parse_quote! {
        impl Engine {
            pub fn new(n: i32) -> Self { unimplemented!() }
            #[miniextendr(s4(generic = "$"))]
            pub fn dollar(&self, name: &str) -> i32 { unimplemented!() }
        }
    };
    let mut attrs = default_impl_attrs(ClassSystem::S4);
    attrs.r_data_accessors = RDataAccessors::GetOnly;
    let err = ParsedImpl::parse(attrs, s4)
        .expect_err("a collision")
        .to_string();
    assert!(err.contains("`s4(r_data_accessors)`"), "{err}");

    let s4_dollar_names: syn::ItemImpl = syn::parse_quote! {
        impl Engine {
            pub fn new(n: i32) -> Self { unimplemented!() }
            #[miniextendr(s4(generic = ".DollarNames"))]
            pub fn completions(&self, pattern: &str) -> Vec<String> { unimplemented!() }
        }
    };
    let mut attrs = default_impl_attrs(ClassSystem::S4);
    attrs.r_data_accessors = RDataAccessors::GetSet;
    let err = ParsedImpl::parse(attrs, s4_dollar_names)
        .expect_err("a collision")
        .to_string();
    assert!(
        err.contains("defines the `.DollarNames` method of `Engine`"),
        "{err}"
    );
    // A getter is always generated. A setter is available to the
    // class only in the getters-only form, even with refusing writers.
    let subset: syn::ItemImpl = syn::parse_quote! {
        impl Engine {
            #[miniextendr(s4(generic = "[["))]
            pub fn get(&self, i: &str) -> i32 { unimplemented!() }
        }
    };
    let mut attrs = default_impl_attrs(ClassSystem::S4);
    attrs.r_data_accessors = RDataAccessors::GetOnly;
    let err = ParsedImpl::parse(attrs, subset).unwrap_err().to_string();
    assert!(err.contains("defines the `[[` method of `Engine`"), "{err}");

    let replace: syn::ItemImpl = syn::parse_quote! {
        impl Engine {
            #[miniextendr(s4(generic = "[[<-"))]
            pub fn set(&self, i: &str, value: i32) -> Self { unimplemented!() }
        }
    };
    for mode in [RDataAccessors::GetSet, RDataAccessors::ReadOnly] {
        let mut attrs = default_impl_attrs(ClassSystem::S4);
        attrs.r_data_accessors = mode;
        let err = ParsedImpl::parse(attrs, replace.clone())
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("defines the `[[<-` method of `Engine`"),
            "{err}"
        );
    }
    let mut attrs = default_impl_attrs(ClassSystem::S4);
    attrs.r_data_accessors = RDataAccessors::GetOnly;
    assert!(ParsedImpl::parse(attrs, replace).is_ok());

    // A method dispatching on i leaves the field method on x alone.
    let other: syn::ItemImpl = syn::parse_quote! {
        impl Engine {
            #[miniextendr(s4(generic = "[[", receiver = "i"))]
            pub fn index(&self, x: i32) -> i32 { unimplemented!() }
        }
    };
    let mut attrs = default_impl_attrs(ClassSystem::S4);
    attrs.r_data_accessors = RDataAccessors::GetSet;
    assert!(ParsedImpl::parse(attrs, other).is_ok());

    // `names` is only generated on S3.
    let s4_names: syn::ItemImpl = syn::parse_quote! {
        impl Engine {
            pub fn new(n: i32) -> Self { unimplemented!() }
            #[miniextendr(s4(generic = "names"))]
            pub fn field_names(&self) -> Vec<String> { unimplemented!() }
        }
    };
    let mut attrs = default_impl_attrs(ClassSystem::S4);
    attrs.r_data_accessors = RDataAccessors::GetSet;
    assert!(ParsedImpl::parse(attrs, s4_names).is_ok());
}

// endregion

// region: Unforced dots (`LazyDots`, #1892)

/// An impl block whose instance method takes `LazyDots` after a named formal.
fn lazy_dots_impl() -> syn::ItemImpl {
    syn::parse_quote! {
        impl Bag {
            pub fn new(values: Vec<f64>) -> Self { unimplemented!() }
            /// Count the extra arguments.
            pub fn extra(&self, n: i32, rest: LazyDots) -> i32 { unimplemented!() }
        }
    }
}

/// The method's `.Call()` passes `environment()` at the position of `...`,
/// never `list(...)`, and `has_dots` holds, so no second dispatch `...`.
fn assert_lazy_dots_wrapper(parsed: &ParsedImpl, wrapper: &str) {
    let method = parsed
        .methods
        .iter()
        .find(|m| m.ident == "extra")
        .expect("the `extra` method");
    assert!(method.has_dots);
    assert!(wrapper.contains("n, environment())"), "{wrapper}");
    assert!(!wrapper.contains("list(...)"), "{wrapper}");
    assert!(!wrapper.contains("..., ..."), "{wrapper}");
}

#[test]
fn snapshot_lazy_dots_env() {
    let parsed = parse_impl(ClassSystem::Env, lazy_dots_impl());
    let wrapper = generate_env_r_wrapper(&parsed);
    assert_lazy_dots_wrapper(&parsed, &wrapper);
    insta::assert_snapshot!(wrapper);
}

#[test]
fn snapshot_lazy_dots_r6() {
    let parsed = parse_impl(ClassSystem::R6, lazy_dots_impl());
    let wrapper = generate_r6_r_wrapper(&parsed);
    assert_lazy_dots_wrapper(&parsed, &wrapper);
    insta::assert_snapshot!(wrapper);
}

#[test]
fn snapshot_lazy_dots_s3() {
    let parsed = parse_impl(ClassSystem::S3, lazy_dots_impl());
    let wrapper = generate_s3_r_wrapper(&parsed);
    assert_lazy_dots_wrapper(&parsed, &wrapper);
    assert_eq!(s3_method_formals(&wrapper, "extra.Bag"), "x, n, ...");
    insta::assert_snapshot!(wrapper);
}

#[test]
fn snapshot_lazy_dots_s4() {
    let parsed = parse_impl(ClassSystem::S4, lazy_dots_impl());
    let wrapper = generate_s4_r_wrapper(&parsed);
    assert_lazy_dots_wrapper(&parsed, &wrapper);
    insta::assert_snapshot!(wrapper);
}

#[test]
fn snapshot_lazy_dots_s7() {
    let parsed = parse_impl(ClassSystem::S7, lazy_dots_impl());
    let wrapper = generate_s7_r_wrapper(&parsed);
    assert_lazy_dots_wrapper(&parsed, &wrapper);
    insta::assert_snapshot!(wrapper);
}

/// vctrs methods are static: a plain static helper and a `format()`
/// protocol method, each with `LazyDots`.
#[test]
fn snapshot_lazy_dots_vctrs() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl Percent {
            pub fn new(x: f64) -> Vec<f64> { unimplemented!() }
            /// Count the extra arguments.
            pub fn extra(x: Vec<f64>, rest: LazyDots) -> i32 { unimplemented!() }
            /// Format, reporting the extra arguments.
            #[miniextendr(vctrs(format))]
            pub fn format_percent(x: Vec<f64>, rest: LazyDots) -> Vec<String> { unimplemented!() }
        }
    };
    let vctrs_attrs = VctrsAttrs {
        kind: VctrsKind::Vctr,
        base: Some("double".to_string()),
        inherit_base_type: Some(false),
        ptype: None,
        abbr: Some("pct".to_string()),
    };
    let parsed = parse_impl_vctrs(vctrs_attrs, item_impl);
    let wrapper = generate_vctrs_r_wrapper(&parsed);
    for method in ["extra", "format_percent"] {
        let method = parsed
            .methods
            .iter()
            .find(|m| m.ident == method)
            .expect("method");
        assert!(method.has_dots);
    }
    assert!(wrapper.contains("x, environment())"), "{wrapper}");
    assert!(!wrapper.contains("list(...)"), "{wrapper}");
    assert_eq!(s3_method_formals(&wrapper, "format.Percent"), "x, ...");
    insta::assert_snapshot!(wrapper);
}

/// `dots = typed_list!(..)` validates a forced list: refused on a `LazyDots`
/// method; a per-parameter option or a default on it is refused too.
#[test]
fn lazy_dots_method_refusals() {
    let parse_err = |item_impl: syn::ItemImpl| {
        ParsedImpl::parse(default_impl_attrs(ClassSystem::R6), item_impl)
            .expect_err("refused")
            .to_string()
    };
    let msg = parse_err(syn::parse_quote! {
        impl Bag {
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(dots = typed_list!(x => numeric()))]
            pub fn extra(&self, rest: LazyDots) -> i32 { unimplemented!() }
        }
    });
    assert!(
        msg.starts_with("`dots = typed_list!(..)` validates the forced"),
        "{msg}"
    );
    let msg = parse_err(syn::parse_quote! {
        impl Bag {
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(no_na(rest))]
            pub fn extra(&self, rest: LazyDots) -> i32 { unimplemented!() }
        }
    });
    assert!(msg.contains("the `LazyDots` parameter `rest`"), "{msg}");
    let msg = parse_err(syn::parse_quote! {
        impl Bag {
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(defaults(rest = "1"))]
            pub fn extra(&self, rest: LazyDots) -> i32 { unimplemented!() }
        }
    });
    assert!(msg.contains("cannot have a default value"), "{msg}");
    let msg = parse_err(syn::parse_quote! {
        impl Bag {
            pub fn new() -> Self { unimplemented!() }
            pub fn extra(&self, rest: &LazyDots) -> i32 { unimplemented!() }
        }
    });
    assert!(
        msg.starts_with("`LazyDots` must be the parameter's whole type"),
        "{msg}"
    );
}

// endregion

#[test]
fn existing_generics_keep_their_receiver_formals() {
    let s3 = parse_impl(
        ClassSystem::S3,
        syn::parse_quote! {
            impl Model {
                #[miniextendr(s3(generic = "predict", receiver = "object"))]
                pub fn predict(&mut self, x: i32) {}
            }
        },
    );
    check_method_formals(&s3).unwrap();
    let r = generate_s3_r_wrapper(&s3);
    assert!(
        r.contains("predict.Model <- function(object, x, ...)"),
        "{r}"
    );
    assert!(r.contains(".call = environment(), object, x)"), "{r}");
    assert!(r.contains("  object\n}"), "{r}");

    let s4 = parse_impl(
        ClassSystem::S4,
        syn::parse_quote! {
            impl Model {
                #[miniextendr(s4(generic = "show", receiver = "object", no_dots))]
                pub fn display(&mut self) {}
            }
        },
    );
    check_method_formals(&s4).unwrap();
    let r = generate_s4_r_wrapper(&s4);
    assert!(
        r.contains("setMethod(\"show\", c(object = \"Model\"), function(object)"),
        "{r}"
    );
    // `show` is methods' generic: defined only if no function or other
    // package's generic of that name is visible, so the method attaches to it
    // instead of masking it.
    assert!(
        r.contains(
            "if (!exists(\"show\", mode = \"function\") && !(methods::isGeneric(\"show\") && \
             methods::getGeneric(\"show\")@package != environmentName(topenv(environment())))) \
             methods::setGeneric(\"show\", function(object, ...) standardGeneric(\"show\"))"
        ),
        "{r}"
    );
    assert!(!r.contains(".__MX_GENERIC_DOC__"), "{r}");
    assert!(r.contains(".call = sys.call(), object@ptr)"), "{r}");
    assert!(r.contains("  object\n})"), "{r}");
}

/// A method on one of R's own generics takes the generic's first formal as its
/// receiver, whether the method's name or a `generic` attaches it (#1677).
#[test]
fn methods_on_r_generics_take_their_receiver() {
    let s3 = parse_impl(
        ClassSystem::S3,
        syn::parse_quote! {
            impl Fit {
                pub fn summary(&self, digits: i32) -> f64 { unimplemented!() }
                pub fn close(&mut self) {}
                pub fn solve(&self, b: f64) -> f64 { unimplemented!() }
                pub fn transform(&mut self, x: f64) {}
                #[miniextendr(s3(generic = "stats::predict"))]
                pub fn forecast(&self, x: f64) -> f64 { unimplemented!() }
                #[miniextendr(s3(generic = "update", receiver = "x"))]
                pub fn refit(&self) -> f64 { unimplemented!() }
                pub fn area(&self) -> f64 { unimplemented!() }
            }
        },
    );
    check_method_formals(&s3).unwrap();
    let r = generate_s3_r_wrapper(&s3);
    for text in [
        "summary.Fit <- function(object, digits, ...) {",
        "  summary <- function(object, ...) UseMethod(\"summary\")\n",
        "    function(object, ...) .mx_masked(object, ...)\n",
        "#' @param object An object.\n",
        "close.Fit <- function(con, ...) {",
        "solve.Fit <- function(a, b, ...) {",
        ".call = environment(), a, b)",
        "transform.Fit <- function(`_data`, x, ...) {",
        ".call = environment(), `_data`, x)",
        "  `_data`\n}",
        "#' @param _data An object.\n",
        "predict.Fit <- function(object, x, ...) {",
        "update.Fit <- function(x, ...) {",
        "area.Fit <- function(x, ...) {",
        "  area <- function(x, ...) UseMethod(\"area\")\n",
    ] {
        assert!(r.contains(text), "no `{text}` in:\n{r}");
    }

    let s4 = parse_impl(
        ClassSystem::S4,
        syn::parse_quote! {
            impl Fit {
                #[miniextendr(s4(generic = "show", no_dots))]
                pub fn display(&self) {}
                #[miniextendr(s4(generic = "update", own))]
                pub fn update(&self) -> f64 { unimplemented!() }
                pub fn summary(&self) -> f64 { unimplemented!() }
            }
        },
    );
    check_method_formals(&s4).unwrap();
    let r = generate_s4_r_wrapper(&s4);
    for text in [
        "methods::setMethod(\"show\", \"Fit\", function(object) {",
        ".call = sys.call(), object@ptr)",
        // The package's own generics keep `x`.
        "methods::setMethod(\"update\", \"Fit\", function(x, ...) {",
        "methods::setMethod(\"s4_summary\", \"Fit\", function(x, ...) {",
    ] {
        assert!(r.contains(text), "no `{text}` in:\n{r}");
    }

    let s7 = parse_impl(
        ClassSystem::S7,
        syn::parse_quote! {
            impl Fit {
                pub fn summary(&self, digits: i32) -> f64 { unimplemented!() }
                #[miniextendr(s7(generic = "stats::predict"))]
                pub fn forecast(&self) -> f64 { unimplemented!() }
                pub fn transform(&self) -> f64 { unimplemented!() }
                pub fn area(&self) -> f64 { unimplemented!() }
            }
        },
    );
    check_method_formals(&s7).unwrap();
    check_s7_dispatch(&s7).unwrap();
    let r = generate_s7_r_wrapper(&s7);
    for text in [
        "S7::new_generic(\"summary\", \"object\", function(object, ...) S7::S7_dispatch())",
        "function(object, digits, ...)",
        "S7::new_external_generic(\"stats\", \"predict\", \"object\")",
        "S7::new_generic(\"transform\", \"x\", function(x, ...) S7::S7_dispatch())",
        "S7::new_generic(\"area\", \"x\", function(x, ...) S7::S7_dispatch())",
    ] {
        assert!(r.contains(text), "no `{text}` in:\n{r}");
    }

    for system in [ClassSystem::S3, ClassSystem::S7] {
        let parsed = parse_impl(
            system,
            syn::parse_quote! {
                impl Fit { pub fn summary(&self, object: i32) -> f64 { unimplemented!() } }
            },
        );
        let error = check_method_formals(&parsed).unwrap_err().to_string();
        assert!(
            error.starts_with(
                "parameter `object` becomes the R argument `object`, which is the receiver of \
                 the generated S"
            ),
            "{error}"
        );
    }
}

#[test]
fn existing_generic_receiver_cannot_hide_a_user_argument() {
    let parsed = parse_impl(
        ClassSystem::S3,
        syn::parse_quote! {
            impl Model {
                #[miniextendr(s3(generic = "predict", receiver = "object"))]
                pub fn predict(&self, _object: i32) -> i32 { 0 }
            }
        },
    );
    assert!(
        check_method_formals(&parsed)
            .unwrap_err()
            .to_string()
            .contains("R argument `object`")
    );
}

#[test]
fn s7_shortcut_keeps_user_self_separate_from_receiver() {
    let parsed = parse_impl(
        ClassSystem::S7,
        syn::parse_quote! {
            impl Counter {
                /// @param self Amount to add.
                pub fn add(&mut self, _self: i32) { }
            }
        },
    );
    check_method_formals(&parsed).unwrap();
    let wrapper = generate_s7_r_wrapper(&parsed);
    assert!(
        wrapper.contains("Counter_add <- function(.mx_self, self, ...)"),
        "{wrapper}"
    );
    assert!(wrapper.contains(".mx_self@.ptr, self)"), "{wrapper}");
    assert!(wrapper.contains("  .mx_self\n"), "{wrapper}");
    assert!(
        wrapper.contains("#' @param self Amount to add."),
        "{wrapper}"
    );
    assert!(
        wrapper.contains("#' @param .mx_self A `Counter` object."),
        "{wrapper}"
    );
}

/// Rewriting a by-value handle must preserve the mutable binding needed by
/// setters, without treating the module path as another receiver expression.
#[test]
fn handle_receiver_rewrite_keeps_mutability_and_module_paths() {
    let item = rewrite_external_ptr_receivers(syn::parse_quote! {
        impl Engine {
            fn replace(mut self: ExternalPtr<Self>) {
                Self::set_keys(&mut self, self::default_keys());
            }
        }
    });
    let expected: syn::ItemImpl = syn::parse_quote! {
        impl Engine {
            fn replace(mut __miniextendr_self: ExternalPtr<Self>) {
                Self::set_keys(&mut __miniextendr_self, self::default_keys());
            }
        }
    };
    assert_eq!(quote!(#item).to_string(), quote!(#expected).to_string());
}

// region: the constructor, declared or inferred, and classes without one

/// The R names of the block's static methods.
fn static_names(parsed: &ParsedImpl) -> Vec<String> {
    parsed.static_methods().map(|m| m.r_method_name()).collect()
}

/// The block's constructor, by Rust name.
fn constructor_name(parsed: &ParsedImpl) -> Option<String> {
    parsed.constructor().map(|m| m.ident.to_string())
}

#[test]
fn constructor_new_only() {
    let parsed = parse_impl(
        ClassSystem::Env,
        syn::parse_quote! {
            impl Counter {
                pub fn new(value: i32) -> Self { unimplemented!() }
                pub fn get(&self) -> i32 { unimplemented!() }
            }
        },
    );
    assert_eq!(constructor_name(&parsed).as_deref(), Some("new"));
    assert!(parsed.inferred_constructor().is_none());
    assert_eq!(parsed.constructor_candidates().count(), 0);
    assert_eq!(parsed.class_definitions(), ["a constructor"]);
}

#[test]
fn constructor_new_can_build_its_own_pointer() {
    for system in [
        ClassSystem::Env,
        ClassSystem::R6,
        ClassSystem::S3,
        ClassSystem::S4,
        ClassSystem::S7,
    ] {
        let parsed = parse_impl(
            system,
            syn::parse_quote! {
                impl Counter {
                    pub fn new() -> miniextendr_api::ExternalPtr<Self> { unimplemented!() }
                    pub fn from_value(value: i32) -> Self { unimplemented!() }
                }
            },
        );
        assert_eq!(
            constructor_name(&parsed).as_deref(),
            Some("new"),
            "{system:?}"
        );
        assert_eq!(static_names(&parsed), ["from_value"], "{system:?}");
        assert!(!parsed.declared_constructor().unwrap().returns_self());
        assert!(!c_wrapper_tokens(&parsed, "new").contains("ExternalPtr :: new"));
        assert!(c_wrapper_tokens(&parsed, "from_value").contains("ExternalPtr :: new"));
    }
}

#[test]
fn only_new_returning_a_direct_handle_to_self_declares_a_constructor() {
    let outputs: [syn::Type; 3] = [
        syn::parse_quote!(ExternalPtr<Other>),
        syn::parse_quote!(Option<ExternalPtr<Self>>),
        syn::parse_quote!(Result<ExternalPtr<Self>, Error>),
    ];
    for output in outputs {
        let parsed = parse_impl(
            ClassSystem::S3,
            syn::parse_quote! {
                impl Counter {
                    pub fn new() -> #output { unimplemented!() }
                    pub fn make() -> ExternalPtr<Self> { unimplemented!() }
                }
            },
        );
        assert_eq!(constructor_name(&parsed), None);
        assert_eq!(static_names(&parsed), ["new", "make"]);
    }
}

#[test]
fn constructor_marked_wins_over_new() {
    let parsed = parse_impl(
        ClassSystem::S7,
        syn::parse_quote! {
            impl Counter {
                pub fn new() -> Self { unimplemented!() }
                #[miniextendr(constructor)]
                pub fn make(value: i32) -> Self { unimplemented!() }
            }
        },
    );
    assert_eq!(constructor_name(&parsed).as_deref(), Some("make"));
    // `new` is a static method, no longer silently dropped; `make` keeps its
    // own name as a static next to the class constructor.
    assert_eq!(static_names(&parsed), ["new", "make"]);
    assert!(parsed.inferred_constructor().is_none());
}

#[test]
fn constructor_inferred_from_the_one_self_fn() {
    let mut parsed = parse_impl(
        ClassSystem::R6,
        syn::parse_quote! {
            impl Reading {
                pub fn from_value(value: f64) -> Self { unimplemented!() }
                pub fn try_parse(text: &str) -> Result<Self, String> { unimplemented!() }
                pub fn find(id: i32) -> Option<Self> { unimplemented!() }
                pub fn value(&self) -> f64 { unimplemented!() }
            }
        },
    );
    // `Result<Self, E>` / `Option<Self>` are no candidates: only bare `Self`.
    assert_eq!(constructor_name(&parsed).as_deref(), Some("from_value"));
    assert!(parsed.declared_constructor().is_none());
    // The constructor keeps its own name as a static method too.
    assert_eq!(static_names(&parsed), ["from_value", "try_parse", "find"]);
    assert_eq!(
        parsed.class_definitions(),
        ["the inferred constructor `from_value`"]
    );
    // The rendering for a type whose constructor another block declares.
    parsed.constructor_demoted = true;
    assert_eq!(constructor_name(&parsed), None);
    assert_eq!(static_names(&parsed), ["from_value", "try_parse", "find"]);
    assert!(parsed.class_definitions().is_empty());
}

#[test]
fn constructor_not_inferred_from_several_self_fns() {
    let parsed = parse_impl(
        ClassSystem::Env,
        syn::parse_quote! {
            impl Shape {
                pub fn circle(r: f64) -> Self { unimplemented!() }
                pub fn square(side: f64) -> Self { unimplemented!() }
            }
        },
    );
    assert_eq!(constructor_name(&parsed), None);
    let candidates: Vec<_> = parsed
        .constructor_candidates()
        .map(|m| m.ident.to_string())
        .collect();
    assert_eq!(candidates, ["circle", "square"]);
    assert_eq!(static_names(&parsed), ["circle", "square"]);
}

#[test]
fn constructor_new_keeps_factories_static() {
    let parsed = parse_impl(
        ClassSystem::S3,
        syn::parse_quote! {
            impl Doc {
                pub fn new() -> Self { unimplemented!() }
                pub fn from_file(path: &str) -> Self { unimplemented!() }
            }
        },
    );
    assert_eq!(constructor_name(&parsed).as_deref(), Some("new"));
    assert_eq!(static_names(&parsed), ["from_file"]);
    // A candidate still: it counts if another block of the type has none.
    assert_eq!(parsed.constructor_candidates().count(), 1);
}

#[test]
fn constructor_not_inferred_for_vctrs_or_s7_conversions() {
    let mut attrs = default_impl_attrs(ClassSystem::Vctrs);
    attrs.vctrs_attrs.base = Some("double".to_string());
    let vctrs = ParsedImpl::parse(
        attrs,
        syn::parse_quote! {
            impl Percent {
                pub fn rescale(x: Vec<f64>) -> Vec<f64> { unimplemented!() }
            }
        },
    )
    .unwrap();
    assert_eq!(vctrs.constructor_candidates().count(), 0);

    let s7 = parse_impl(
        ClassSystem::S7,
        syn::parse_quote! {
            impl Celsius {
                #[miniextendr(s7(convert_from = "Fahrenheit"))]
                pub fn from_fahrenheit(f: &Fahrenheit) -> Self { unimplemented!() }
            }
        },
    );
    assert_eq!(constructor_name(&s7), None);
}

/// A constructor keeps its own R name as a static method, unless that name is
/// `new`: env and R6 already call the constructor `Class$new`.
#[test]
fn constructor_keeps_its_own_name_unless_it_is_new() {
    let plain_new = parse_impl(
        ClassSystem::Env,
        syn::parse_quote! {
            impl Counter {
                pub fn new() -> Self { unimplemented!() }
            }
        },
    );
    assert!(static_names(&plain_new).is_empty());

    let renamed_to_new = parse_impl(
        ClassSystem::R6,
        syn::parse_quote! {
            impl Counter {
                #[miniextendr(r_name = "new")]
                pub fn make() -> Self { unimplemented!() }
            }
        },
    );
    assert_eq!(constructor_name(&renamed_to_new).as_deref(), Some("make"));
    assert!(static_names(&renamed_to_new).is_empty());

    let renamed_from_new = parse_impl(
        ClassSystem::S7,
        syn::parse_quote! {
            impl Counter {
                #[miniextendr(r_name = "create")]
                pub fn new() -> Self { unimplemented!() }
            }
        },
    );
    assert_eq!(constructor_name(&renamed_from_new).as_deref(), Some("new"));
    assert_eq!(static_names(&renamed_from_new), ["create"]);
}

/// An env class without a constructor whose own static method is named `new`
/// keeps that method as `Class$new`.
#[test]
fn env_static_new_without_constructor_is_class_new() {
    let parsed = parse_impl(
        ClassSystem::Env,
        syn::parse_quote! {
            impl Handle {
                pub fn new() -> i32 { unimplemented!() }
                pub fn id(&self) -> i32 { unimplemented!() }
            }
        },
    );
    let wrapper = generate_env_r_wrapper(&parsed);
    assert_eq!(wrapper.matches("Handle$new <- ").count(), 1, "{wrapper}");
}

/// One spelling selects the constructor in every class system, also over a
/// method named `new`.
#[test]
fn constructor_marker_is_shared_by_all_class_systems() {
    for system in [
        ClassSystem::Env,
        ClassSystem::R6,
        ClassSystem::S7,
        ClassSystem::S3,
        ClassSystem::S4,
        ClassSystem::Vctrs,
    ] {
        // A vctrs constructor returns the vector payload.
        let output: syn::Type = if system == ClassSystem::Vctrs {
            syn::parse_quote!(Vec<f64>)
        } else {
            syn::parse_quote!(Self)
        };
        let parsed = parse_impl(
            system,
            syn::parse_quote! {
                impl Reading {
                    pub fn new(x: f64) -> #output { todo!() }
                    #[miniextendr(constructor)]
                    pub fn make(value: f64) -> #output { todo!() }
                }
            },
        );
        let constructor = parsed.constructor().expect("a marked constructor");
        assert_eq!(constructor.ident, "make", "{system:?}");
    }
}

#[test]
fn constructor_marked_twice_is_refused() {
    let two = ParsedImpl::parse(
        default_impl_attrs(ClassSystem::Env),
        syn::parse_quote! {
            impl Counter {
                #[miniextendr(constructor)]
                pub fn make() -> Self { unimplemented!() }
                #[miniextendr(constructor)]
                pub fn build() -> Self { unimplemented!() }
            }
        },
    )
    .expect_err("two marked constructors")
    .to_string();
    assert!(
        two.starts_with("`make` and `build` are both marked `#[miniextendr(constructor)]`"),
        "{two}"
    );
}

/// `parse_quote!` an inherent impl of `Reading` whose only `-> Self` fn is
/// `from_value`, for the given class system.
fn inferred_reading(class_system: ClassSystem) -> ParsedImpl {
    parse_impl(
        class_system,
        syn::parse_quote! {
            impl Reading {
                /// Read a value.
                /// @param value The value.
                pub fn from_value(value: f64) -> Self { unimplemented!() }
                pub fn value(&self) -> f64 { unimplemented!() }
            }
        },
    )
}

/// An impl of `Handle` without a constructor: its objects come from free
/// functions.
fn constructorless_handle(class_system: ClassSystem) -> ParsedImpl {
    parse_impl(
        class_system,
        syn::parse_quote! {
            impl Handle {
                pub fn id(&self) -> i32 { unimplemented!() }
            }
        },
    )
}

#[test]
fn snapshot_inferred_constructor_env() {
    insta::assert_snapshot!(generate_env_r_wrapper(&inferred_reading(ClassSystem::Env)));
}

#[test]
fn snapshot_inferred_constructor_r6() {
    insta::assert_snapshot!(generate_r6_r_wrapper(&inferred_reading(ClassSystem::R6)));
}

#[test]
fn snapshot_inferred_constructor_s3() {
    insta::assert_snapshot!(generate_s3_r_wrapper(&inferred_reading(ClassSystem::S3)));
}

#[test]
fn snapshot_inferred_constructor_s4() {
    insta::assert_snapshot!(generate_s4_r_wrapper(&inferred_reading(ClassSystem::S4)));
}

#[test]
fn snapshot_inferred_constructor_s7() {
    insta::assert_snapshot!(generate_s7_r_wrapper(&inferred_reading(ClassSystem::S7)));
}

#[test]
fn snapshot_no_constructor_env() {
    insta::assert_snapshot!(generate_env_r_wrapper(&constructorless_handle(
        ClassSystem::Env
    )));
}

#[test]
fn snapshot_no_constructor_r6() {
    insta::assert_snapshot!(generate_r6_r_wrapper(&constructorless_handle(
        ClassSystem::R6
    )));
}

#[test]
fn snapshot_no_constructor_s3() {
    insta::assert_snapshot!(generate_s3_r_wrapper(&constructorless_handle(
        ClassSystem::S3
    )));
}

#[test]
fn snapshot_no_constructor_s4() {
    insta::assert_snapshot!(generate_s4_r_wrapper(&constructorless_handle(
        ClassSystem::S4
    )));
}

#[test]
fn snapshot_no_constructor_s7() {
    insta::assert_snapshot!(generate_s7_r_wrapper(&constructorless_handle(
        ClassSystem::S7
    )));
}

/// An abstract S7 class keeps S7's own refusal to construct it.
#[test]
fn s7_abstract_class_without_constructor_keeps_s7_refusal() {
    let mut attrs = default_impl_attrs(ClassSystem::S7);
    attrs.s7_abstract = true;
    let parsed = ParsedImpl::parse(
        attrs,
        syn::parse_quote! {
            impl Shape {
                pub fn area(&self) -> f64 { unimplemented!() }
            }
        },
    )
    .unwrap();
    let wrapper = generate_s7_r_wrapper(&parsed);
    assert!(!wrapper.contains("has no constructor"), "{wrapper}");
}

/// A class without a constructor that the package names and builds itself
/// (`class = "..."`) documents its impl docs on a page named after the class,
/// titled by default, before its members' blocks.
#[test]
fn s3_no_constructor_class_docs_get_the_class_page() {
    let wrapper = generate_s3_r_wrapper(&parse_impl_with_class_name(
        ClassSystem::S3,
        "engine_rec",
        syn::parse_quote! {
            /// Engine records the package builds itself.
            impl Engine {
                pub fn origin() -> Option<Self> { unimplemented!() }
                pub fn size(&self) -> i32 { unimplemented!() }
            }
        },
    ));
    let class_block = "#' @title engine_rec S3 Class\n#' @name engine_rec\n\
                       #' @description Engine records the package builds itself.\nNULL\n";
    let at = wrapper
        .find(class_block)
        .unwrap_or_else(|| panic!("{wrapper}"));
    assert!(
        at < wrapper.find("#' @title S3 generic for `size`").unwrap(),
        "{wrapper}"
    );
    // Still no constructor, and the class environment only in the env part,
    // which the writer keeps for a trait namespace (#1918, #2289).
    assert!(!wrapper.contains("new_engine_rec"), "{wrapper}");
    assert!(!wrapper.contains("engine_rec <- new.env("), "{wrapper}");
}

/// The impl docs' own `@title` replaces the default title.
#[test]
fn s3_no_constructor_class_docs_keep_their_title() {
    let wrapper = generate_s3_r_wrapper(&parse_impl_with_class_name(
        ClassSystem::S3,
        "engine_rec",
        syn::parse_quote! {
            /// @title Engine records
            /// @description Records the package builds itself.
            impl Engine {
                pub fn origin() -> Option<Self> { unimplemented!() }
            }
        },
    ));
    assert!(
        wrapper.contains("#' @name engine_rec\n#' @title Engine records\n"),
        "{wrapper}"
    );
    assert!(!wrapper.contains("S3 Class"), "{wrapper}");
}

/// On the impl's `@rdname` topic, a page the package documents itself, the
/// impl docs add no alias and no title, and sort after the topic's blocks.
#[test]
fn s3_no_constructor_class_docs_join_the_impl_rdname_topic() {
    let wrapper = generate_s3_r_wrapper(&parse_impl_with_class_name(
        ClassSystem::S3,
        "engine_rec",
        syn::parse_quote! {
            /// Engine records the package builds itself.
            /// @rdname engine_methods
            impl Engine {
                pub fn origin() -> Option<Self> { unimplemented!() }
            }
        },
    ));
    assert!(
        wrapper.contains(
            "#' @name engine_methods\n#' @aliases NULL\n#' @order NaN\n\
             #' @description Engine records the package builds itself.\n\
             #' @rdname engine_methods\nNULL\n"
        ),
        "{wrapper}"
    );
    assert!(!wrapper.contains("S3 Class"), "{wrapper}");
}

/// Without impl docs there is no class block: nothing to put on a page
/// (#1918).
#[test]
fn s3_no_constructor_without_docs_has_no_class_block() {
    for docs in [
        syn::parse_quote! { impl Engine { pub fn origin() -> Option<Self> { unimplemented!() } } },
        syn::parse_quote! {
            /// @rdname engine_methods
            impl Engine { pub fn origin() -> Option<Self> { unimplemented!() } }
        },
    ] {
        let wrapper = generate_s3_r_wrapper(&parse_impl_with_class_name(
            ClassSystem::S3,
            "engine_rec",
            docs,
        ));
        assert!(!wrapper.contains("@name engine_rec\n"), "{wrapper}");
        assert!(!wrapper.contains("@name engine_methods"), "{wrapper}");
        assert!(!wrapper.contains("\nNULL\n"), "{wrapper}");
    }
}

/// An S3 class without a constructor named as its Rust type gets no
/// `new_<class>()` (#2069) and no `Class$new`. Its class block is on `NULL`.
#[test]
fn s3_no_constructor_binds_no_new_function() {
    let wrapper = generate_s3_r_wrapper(&constructorless_handle(ClassSystem::S3));
    assert!(!wrapper.contains("new_handle"), "{wrapper}");
    assert!(!wrapper.contains("Handle$new"), "{wrapper}");
    let block = &wrapper[wrapper.find("#' @title Handle S3 Class\n").expect(&wrapper)..];
    let block = &block[..block.find("\nNULL\n").expect(&wrapper)];
    assert!(!block.contains("@export"), "{block}");
}

/// A vctrs class without a constructor gets no `new_<class>()`, which a
/// package building its vectors in R may write itself (#2069). Named as its
/// Rust type, its class block (with the vctrs imports) is on `NULL` and
/// exports nothing; named by `class = "..."` it gets the imports in a block
/// of their own and the docs-only class block.
#[test]
fn vctrs_no_constructor_class_docs() {
    let vctrs_attrs = || VctrsAttrs {
        kind: VctrsKind::Vctr,
        base: Some("double".to_string()),
        inherit_base_type: None,
        ptype: None,
        abbr: None,
    };
    let code: syn::ItemImpl = syn::parse_quote! {
        /// Temperatures the package builds itself.
        impl Temp {
            pub fn freezing(x: Vec<f64>) -> Vec<bool> { unimplemented!() }
        }
    };
    let named = generate_vctrs_r_wrapper(&parse_impl_vctrs(vctrs_attrs(), code.clone()));
    assert!(!named.contains("new_temp"), "{named}");
    let block = &named[named.find("#' @title Temp vctrs S3 Class\n").expect(&named)..];
    let block = &block[..block.find("\nNULL\n").expect(&named)];
    assert!(
        block.contains("#' @description Temperatures the package builds itself.\n"),
        "{block}"
    );
    assert!(block.contains("#' @importFrom vctrs new_vctr"), "{block}");
    assert!(!block.contains("@export"), "{block}");

    let mut attrs = default_impl_attrs(ClassSystem::Vctrs);
    attrs.vctrs_attrs = vctrs_attrs();
    attrs.class_name = Some("temp_rec".to_string());
    let renamed = generate_vctrs_r_wrapper(&ParsedImpl::parse(attrs, code).unwrap());
    assert!(!renamed.contains("new_temp"), "{renamed}");
    assert!(
        renamed.contains("#' @importFrom vctrs new_vctr new_rcrd new_list_of vec_ptype2 vec_cast vec_ptype_abbr\nNULL\n"),
        "{renamed}"
    );
    assert!(
        renamed.contains(
            "#' @title temp_rec vctrs S3 Class\n#' @name temp_rec\n\
             #' @description Temperatures the package builds itself.\nNULL\n"
        ),
        "{renamed}"
    );
}

/// A vctrs class, with or without a constructor and named as its Rust type
/// or by `class = "..."`, has its class environment, named by the class, as
/// its env part: only a trait impl's statics and consts land in it
/// (`Class$Trait`), and the writer keeps it only for one (#2289). Under
/// `noexport` it is `@noRd` and not exported.
#[test]
fn vctrs_class_env_is_the_env_part() {
    let class = |class_name: Option<&str>, noexport: bool, code: syn::ItemImpl| {
        let mut attrs = default_impl_attrs(ClassSystem::Vctrs);
        attrs.vctrs_attrs = VctrsAttrs {
            kind: VctrsKind::Vctr,
            base: Some("double".to_string()),
            inherit_base_type: None,
            ptype: None,
            abbr: None,
        };
        attrs.class_name = class_name.map(str::to_string);
        attrs.noexport = noexport;
        super::vctrs_class::generate_vctrs_class(&ParsedImpl::parse(attrs, code).unwrap())
    };
    let with_new: syn::ItemImpl = syn::parse_quote! {
        impl Temp {
            pub fn new(x: Vec<f64>) -> Vec<f64> { unimplemented!() }
        }
    };
    let without_new: syn::ItemImpl = syn::parse_quote! {
        impl Temp {
            pub fn freezing(x: Vec<f64>) -> Vec<bool> { unimplemented!() }
        }
    };
    for (class_name, code) in [
        (None, &with_new),
        (None, &without_new),
        (Some("temp_rec"), &with_new),
        (Some("temp_rec"), &without_new),
    ] {
        let name = class_name.unwrap_or("Temp");
        let class = class(class_name, false, code.clone());
        assert_eq!(
            class.env,
            [
                format!("#' @rdname {name}\n#' @export\n{name} <- new.env(parent = emptyenv())"),
                String::new()
            ],
        );
        for part in [&class.head, &class.members, &class.tail] {
            assert!(!part.join("\n").contains("new.env("), "{part:?}");
        }
    }

    let hidden = class(None, true, with_new);
    assert_eq!(
        hidden.env,
        [
            "#' @noRd\nTemp <- new.env(parent = emptyenv())".to_string(),
            String::new()
        ],
    );
}

// endregion

#[test]
fn none_errors_use_the_resolved_inherent_method_name() {
    let parsed = parse_impl(
        ClassSystem::Env,
        syn::parse_quote! {
            impl Lookup {
                pub fn new() -> Self { unimplemented!() }
                #[miniextendr(r_name = "find_value")]
                pub fn rust_lookup(&self) -> Option<()> { None }
                #[miniextendr(postfix = "_public")]
                pub fn find(&self) -> Option<()> { None }
                #[miniextendr(r_name = "load_value")]
                pub fn rust_load() -> Option<()> { None }
                #[miniextendr(postfix = "_public")]
                pub fn load() -> Option<()> { None }
            }
        },
    );
    for (rust, r) in [
        ("rust_lookup", "find_value"),
        ("find", "find_public"),
        ("rust_load", "load_value"),
        ("load", "load_public"),
    ] {
        let tokens = c_wrapper_tokens(&parsed, rust);
        assert!(
            tokens.contains(&format!("`{r}()` returned no value")),
            "{tokens}"
        );
        assert!(
            !tokens.contains(&format!("`{rust}()` returned no value")),
            "{tokens}"
        );
        assert!(tokens.contains(&format!("Lookup__{rust}")), "{tokens}");
    }
}

// region: removed worker options (#2117)

/// The worker options are gone: each is an unknown option, in every class
/// system's nested list and as `unsafe(..)`.
#[test]
fn worker_options_are_unknown_method_options() {
    for (class, option) in [
        (ClassSystem::Env, "env"),
        (ClassSystem::R6, "r6"),
        (ClassSystem::S3, "s3"),
        (ClassSystem::S4, "s4"),
        (ClassSystem::S7, "s7"),
    ] {
        let option = syn::Ident::new(option, proc_macro2::Span::call_site());
        for flag in ["worker", "no_worker", "main_thread", "no_main_thread"] {
            let flag = syn::Ident::new(flag, proc_macro2::Span::call_site());
            let err = ParsedImpl::parse(
                default_impl_attrs(class),
                syn::parse_quote! {
                    impl Dispatch {
                        pub fn new() -> Self { unimplemented!() }
                        #[miniextendr(#option(#flag))]
                        pub fn compute() -> i32 { 1 }
                    }
                },
            )
            .expect_err("a worker option must error");
            assert!(
                err.to_string().starts_with("unknown method option"),
                "{option}({flag}): {err}"
            );
        }
    }
    let err = ParsedImpl::parse(
        default_impl_attrs(ClassSystem::Env),
        syn::parse_quote! {
            impl Dispatch {
                pub fn new() -> Self { unimplemented!() }
                #[miniextendr(unsafe(main_thread))]
                pub fn compute() -> i32 { 1 }
            }
        },
    )
    .expect_err("`unsafe(main_thread)` must error");
    assert!(err.to_string().starts_with("unknown attribute"), "{err}");
}

// endregion

// region: `dots = empty | forward(..)` on methods (#2157)

/// The check opens each class system's method body, after the lifecycle
/// notice and before the argument checks, with the wrapper's own formals to
/// suggest from; an S3 method reports the generic's call.
#[test]
fn dots_policy_check_in_each_class_system() {
    let methods = |attr: proc_macro2::TokenStream| -> syn::ItemImpl {
        syn::parse_quote! {
            impl Fit {
                pub fn new() -> Self { unimplemented!() }
                #[miniextendr(#attr, dots = empty(allow = ["optional"]))]
                pub fn level(&self, level: f64) -> f64 { unimplemented!() }
                #[miniextendr(dots = forward(allow = ["by"]))]
                pub fn add(&self, rest: &Dots) -> f64 { unimplemented!() }
            }
        }
    };
    let check = |formals: &str, call: &str| {
        format!(
            "if (...length()) .miniextendr_check_dots(...names(), ...length(), {formals}, \
             allow = \"optional\"{call})"
        )
    };
    let forward = "if (...length()) .miniextendr_check_dots(...names(), ...length(), \
                   character(), allow = \"by\", forward = TRUE";

    let s3 = generate_s3_r_wrapper(&parse_impl(
        ClassSystem::S3,
        methods(quote::quote!(s3(generic = "level"))),
    ));
    let line = format!(
        "level.Fit <- function(x, level, ...) {{\n  {}\n  if (!is.double(level))",
        check("c(\"x\", \"level\")", ", call = environment()")
    );
    assert!(s3.contains(&line), "{s3}");

    let s4 = generate_s4_r_wrapper(&parse_impl(
        ClassSystem::S4,
        methods(quote::quote!(s4(generic = "level"))),
    ));
    assert!(s4.contains(&check("c(\"x\", \"level\")", "")), "{s4}");

    let s7 = generate_s7_r_wrapper(&parse_impl(
        ClassSystem::S7,
        methods(quote::quote!(s7(generic = "level"))),
    ));
    // The S7 method and its `Fit_level()` shortcut.
    assert!(s7.contains(&check("c(\"x\", \"level\")", "")), "{s7}");
    assert!(s7.contains(&check("\"level\"", "")), "{s7}");

    // An R6 method has only the Rust signature's formals: `forward` reads the
    // method's own `...`.
    let r6: syn::ItemImpl = syn::parse_quote! {
        impl Fit {
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(dots = forward(allow = ["by"]))]
            pub fn add(&self, rest: &Dots) -> f64 { unimplemented!() }
        }
    };
    let r6 = generate_r6_r_wrapper(&parse_impl(ClassSystem::R6, r6));
    assert!(r6.contains(&format!("{forward})")), "{r6}");
}

/// `dots = empty` needs a `...` formal: the dispatch `...` of an S3, S4 or S7
/// method, or the method's own; `forward` and `data` the method's own.
#[test]
fn dots_policy_needs_a_dots_formal() {
    let check = |class_system: ClassSystem, item_impl: syn::ItemImpl| {
        super::check_dots_policies(&parse_impl(class_system, item_impl))
            .err()
            .map(|e| e.to_string())
    };
    let empty_no_dots: syn::ItemImpl = syn::parse_quote! {
        impl Fit {
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(dots = empty)]
            pub fn level(&self) -> f64 { unimplemented!() }
        }
    };
    for class_system in [ClassSystem::S3, ClassSystem::S4, ClassSystem::S7] {
        assert_eq!(check(class_system, empty_no_dots.clone()), None);
    }
    for class_system in [ClassSystem::R6, ClassSystem::Env] {
        let err = check(class_system, empty_no_dots.clone()).expect("refused");
        assert!(
            err.contains("`dots = empty` checks the R wrapper's `...`"),
            "{err}"
        );
    }
    // A static method is a plain function.
    let static_empty: syn::ItemImpl = syn::parse_quote! {
        impl Fit {
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(dots = empty)]
            pub fn make(level: f64) -> f64 { unimplemented!() }
        }
    };
    assert!(check(ClassSystem::S3, static_empty).is_some());
    // `s3(no_dots)` drops the dispatch `...`.
    let no_dispatch: syn::ItemImpl = syn::parse_quote! {
        impl Fit {
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(s3(generic = "level", no_dots), dots = empty)]
            pub fn level(&self) -> f64 { unimplemented!() }
        }
    };
    assert!(check(ClassSystem::S3, no_dispatch).is_some());
    let forward_no_dots: syn::ItemImpl = syn::parse_quote! {
        impl Fit {
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(dots = forward(allow = ["by"]))]
            pub fn level(&self) -> f64 { unimplemented!() }
        }
    };
    let err = check(ClassSystem::S3, forward_no_dots).expect("refused");
    assert!(err.contains("`dots = forward` passes arguments"), "{err}");
}

// endregion

// region: declared R formals (#1842)

/// `text` without the write-time `.__MX_..__` placeholders, which the wrapper
/// writer replaces before R reads the text, and which are keyed by Rust name.
fn without_placeholders(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find(".__MX_") {
        out.push_str(&rest[..start]);
        let after = &rest[start + ".__MX_".len()..];
        let end = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '.')))
            .unwrap_or(after.len());
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

/// No Rust parameter name (`fml_*`) reaches the R text of a class.
fn assert_no_rust_names(wrapper: &str) {
    let text = without_placeholders(wrapper);
    assert!(!text.contains("fml_"), "a Rust name reached R:\n{wrapper}");
}

/// The impl every class system's test renders: a constructor and an instance
/// method whose parameters declare dotted formals with `r_name(...)`, next to
/// a default, a `no_na` and a `match_arg`.
fn formal_impl(type_name: &str, method_attrs: proc_macro2::TokenStream) -> syn::ItemImpl {
    let ty = syn::Ident::new(type_name, proc_macro2::Span::call_site());
    syn::parse_quote! {
        impl #ty {
            #[miniextendr(r_name(fml_start = "start.value"))]
            pub fn new(fml_start: f64) -> Self { unimplemented!() }
            #[miniextendr(
                #method_attrs
                r_name(fml_na_rm = "na.rm", fml_conf_level = "conf.level"),
                r_name(fml_trim_mode = "trim.mode"),
                defaults(fml_na_rm = "FALSE"),
                no_na(fml_conf_level),
                match_arg(fml_trim_mode)
            )]
            pub fn summarise(
                &self,
                fml_na_rm: bool,
                fml_conf_level: f64,
                fml_trim_mode: Mode,
            ) -> f64 {
                unimplemented!()
            }
        }
    }
}

/// `defaults(..)` on a `Missing<T>` parameter (#2161) whose `r_name(..)` is
/// declared, in every class system: the formal shows the default under the
/// declared name, the `.Call()` argument tests `missing()` of it, and the
/// omission note documents it.
#[test]
fn method_formal_missing_default_in_each_class_system() {
    for system in [
        ClassSystem::Env,
        ClassSystem::R6,
        ClassSystem::S3,
        ClassSystem::S4,
        ClassSystem::S7,
        ClassSystem::Vctrs,
    ] {
        // A vctrs impl takes static methods only.
        let code = if system == ClassSystem::Vctrs {
            syn::parse_quote! {
                impl FmlFitter {
                    #[miniextendr(r_name(fml_tol = "tol.abs"), defaults(fml_tol = "1e-8"))]
                    pub fn fit(fml_tol: Missing<f64>) -> f64 {
                        unimplemented!()
                    }
                }
            }
        } else {
            syn::parse_quote! {
                impl FmlFitter {
                    #[miniextendr(r_name(fml_tol = "tol.abs"), defaults(fml_tol = "1e-8"))]
                    pub fn fit(&self, fml_tol: Missing<f64>) -> f64 {
                        unimplemented!()
                    }
                }
            }
        };
        let parsed = parse_impl(system, code);
        check_method_formals(&parsed).unwrap();
        let wrapper = match system {
            ClassSystem::Env => generate_env_r_wrapper(&parsed),
            ClassSystem::R6 => generate_r6_r_wrapper(&parsed),
            ClassSystem::S3 => generate_s3_r_wrapper(&parsed),
            ClassSystem::S4 => generate_s4_r_wrapper(&parsed),
            ClassSystem::S7 => generate_s7_r_wrapper(&parsed),
            ClassSystem::Vctrs => generate_vctrs_r_wrapper(&parsed),
        };
        for line in [
            "tol.abs = 1e-8",
            "if (missing(tol.abs)) quote(expr=) else tol.abs",
        ] {
            assert!(
                wrapper.contains(line),
                "{system:?}: missing `{line}` in:\n{wrapper}"
            );
        }
        // An S4 method has no usage entry, so no argument docs.
        if system != ClassSystem::S4 {
            assert!(
                wrapper.lines().any(|line| line.contains("tol.abs")
                    && line.contains(crate::miniextendr_fn::MISSING_DEFAULT_PARAM_DOC)),
                "{system:?}: no omission note on `tol.abs`:\n{wrapper}"
            );
        }
        assert_no_rust_names(&wrapper);
    }
}

/// The method's argument checks and prelude name the formals.
fn assert_formal_checks(wrapper: &str) {
    for needle in [
        "if (!is.logical(na.rm)) .miniextendr_arg_error(\"na.rm\", \"must be logical\"",
        "anyNA(conf.level)",
        ".miniextendr_arg_error(\"conf.level\"",
        "trim.mode <- .miniextendr_match_arg(trim.mode, ",
        ", \"trim.mode\"",
    ] {
        assert!(wrapper.contains(needle), "missing {needle:?}:\n{wrapper}");
    }
}

#[test]
fn env_method_formals_are_declared_names() {
    let parsed = parse_impl(ClassSystem::Env, formal_impl("FmlEnv", quote::quote!()));
    check_method_formals(&parsed).unwrap();
    let wrapper = generate_env_r_wrapper(&parsed);
    assert!(
        wrapper.contains("FmlEnv$new <- function(start.value)"),
        "{wrapper}"
    );
    assert!(
        wrapper.contains("FmlEnv$summarise <- function(na.rm = FALSE, conf.level, trim.mode = "),
        "{wrapper}"
    );
    assert!(
        wrapper.contains(".mx_self, na.rm, conf.level, trim.mode)"),
        "{wrapper}"
    );
    assert_formal_checks(&wrapper);
    assert_no_rust_names(&wrapper);
}

#[test]
fn r6_method_formals_are_declared_names() {
    let parsed = parse_impl(ClassSystem::R6, formal_impl("FmlR6", quote::quote!()));
    check_method_formals(&parsed).unwrap();
    let wrapper = generate_r6_r_wrapper(&parsed);
    assert!(
        wrapper.contains("initialize = function(start.value, .ptr = NULL)"),
        "{wrapper}"
    );
    assert!(
        wrapper.contains(
            "FmlR6$set(\"public\", \"summarise\", function(na.rm = FALSE, conf.level, \
             trim.mode = "
        ),
        "{wrapper}"
    );
    assert_formal_checks(&wrapper);
    assert_no_rust_names(&wrapper);
}

#[test]
fn s3_method_formals_are_declared_names() {
    let parsed = parse_impl(
        ClassSystem::S3,
        formal_impl("FmlS3", quote::quote!(s3(generic = "summary"),)),
    );
    check_method_formals(&parsed).unwrap();
    let wrapper = generate_s3_r_wrapper(&parsed);
    assert!(
        wrapper.contains("new_fmls3 <- function(start.value)"),
        "{wrapper}"
    );
    assert!(
        wrapper
            .contains("summary.FmlS3 <- function(object, na.rm = FALSE, conf.level, trim.mode = "),
        "{wrapper}"
    );
    assert_formal_checks(&wrapper);
    assert_no_rust_names(&wrapper);
}

#[test]
fn s4_method_formals_are_declared_names() {
    let parsed = parse_impl(ClassSystem::S4, formal_impl("FmlS4", quote::quote!()));
    check_method_formals(&parsed).unwrap();
    let wrapper = generate_s4_r_wrapper(&parsed);
    assert!(
        wrapper.contains("FmlS4 <- function(start.value)"),
        "{wrapper}"
    );
    assert!(
        wrapper.contains(
            "methods::setMethod(\"s4_summarise\", \"FmlS4\", function(x, na.rm = FALSE, \
             conf.level, trim.mode = "
        ),
        "{wrapper}"
    );
    assert_formal_checks(&wrapper);
    assert_no_rust_names(&wrapper);
}

#[test]
fn s7_method_formals_are_declared_names() {
    let parsed = parse_impl(ClassSystem::S7, formal_impl("FmlS7", quote::quote!()));
    check_method_formals(&parsed).unwrap();
    let wrapper = generate_s7_r_wrapper(&parsed);
    assert!(
        wrapper.contains("constructor = function(start.value, .ptr = NULL)"),
        "{wrapper}"
    );
    assert!(
        wrapper.contains("function(x, na.rm = FALSE, conf.level, trim.mode = "),
        "{wrapper}"
    );
    assert_formal_checks(&wrapper);
    assert_no_rust_names(&wrapper);
}

#[test]
fn vctrs_static_formals_are_declared_names() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl FmlVctrs {
            pub fn new(x: f64) -> Vec<f64> { unimplemented!() }
            #[miniextendr(r_name(fml_scale_by = "scale.by"), defaults(fml_scale_by = "1"))]
            pub fn scale(amounts: Vec<f64>, fml_scale_by: f64) -> Vec<f64> { unimplemented!() }
        }
    };
    let parsed = parse_impl_vctrs(
        VctrsAttrs {
            kind: VctrsKind::Vctr,
            base: Some("double".to_string()),
            inherit_base_type: Some(false),
            ptype: None,
            abbr: None,
        },
        item_impl,
    );
    check_method_formals(&parsed).unwrap();
    let wrapper = generate_vctrs_r_wrapper(&parsed);
    assert!(
        wrapper.contains("fmlvctrs_scale <- function(amounts, scale.by = 1)"),
        "{wrapper}"
    );
    assert!(wrapper.contains("amounts, scale.by)"), "{wrapper}");
    assert_no_rust_names(&wrapper);
}

/// A method on an existing generic with another receiver takes the generic's
/// dotted arguments (the S3_METHODS.md example).
#[test]
fn s3_receiver_method_takes_dotted_formals() {
    let parsed = parse_impl(
        ClassSystem::S3,
        syn::parse_quote! {
            impl FmlSummary {
                pub fn new() -> Self { unimplemented!() }
                #[miniextendr(
                    s3(generic = "summary", receiver = "object"),
                    r_name(fml_conf_int = "conf.int", fml_conf_level = "conf.level"),
                    defaults(fml_conf_int = "FALSE", fml_conf_level = "0.95")
                )]
                pub fn summary(&self, fml_conf_int: bool, fml_conf_level: f64) -> Vec<f64> {
                    unimplemented!()
                }
            }
        },
    );
    check_method_formals(&parsed).unwrap();
    let wrapper = generate_s3_r_wrapper(&parsed);
    assert!(
        wrapper.contains(
            "summary.FmlSummary <- function(object, conf.int = FALSE, conf.level = 0.95, ...)"
        ),
        "{wrapper}"
    );
    assert!(
        wrapper.contains("object, conf.int, conf.level)"),
        "{wrapper}"
    );
    assert_no_rust_names(&wrapper);
}

/// An `as = ".."` coercion method takes its extra formals by their declared
/// names, after `x`, with the generic's `...` last.
#[test]
fn as_coercion_formals_are_declared_names() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl FmlFit {
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(
                as = "data.frame",
                r_name(fml_row_names = "row.names", fml_optional = "optional"),
                defaults(fml_row_names = "NULL", fml_optional = "FALSE")
            )]
            pub fn as_data_frame(&self, fml_row_names: Option<Vec<String>>, fml_optional: bool) -> List {
                unimplemented!()
            }
        }
    };
    let parsed = parse_impl(ClassSystem::S3, item_impl);
    let wrapper = generate_as_coercion_methods(&parsed);
    assert!(
        wrapper.contains(
            "as.data.frame.FmlFit <- function(x, row.names = NULL, optional = FALSE, ...)"
        ),
        "{wrapper}"
    );
    assert!(wrapper.contains("x, row.names, optional)"), "{wrapper}");
    assert_no_rust_names(&wrapper);
}

/// The `set_*` method of an R6 setter takes the declared formal; its active
/// binding's formal stays `value`, R6's, and so do the binding's checks.
#[test]
fn r6_setter_formal_names_the_method_not_the_binding() {
    let item_impl: syn::ItemImpl = syn::parse_quote! {
        impl FmlTemp {
            pub fn new() -> Self { unimplemented!() }
            #[miniextendr(r6(active))]
            pub fn celsius(&self) -> f64 { unimplemented!() }
            #[miniextendr(r6(setter, prop = "celsius"), r_name(fml_temp = "new.celsius"))]
            pub fn set_celsius(&mut self, fml_temp: f64) { unimplemented!() }
        }
    };
    let parsed = parse_impl(ClassSystem::R6, item_impl);
    check_method_formals(&parsed).unwrap();
    let wrapper = generate_r6_r_wrapper(&parsed);
    assert!(
        wrapper.contains("FmlTemp$set(\"public\", \"set_celsius\", function(new.celsius)"),
        "{wrapper}"
    );
    let active = wrapper
        .split("$set(\"active\"")
        .nth(1)
        .expect("an active binding");
    assert!(
        active.contains(".miniextendr_arg_error(\"value\", \"must be double\")"),
        "{active}"
    );
    assert!(!active.contains("new.celsius"), "{active}");
    assert_no_rust_names(&wrapper);
}

/// `r_name = ".."` names the method and `r_name(p = "..")` its parameters, in
/// either order.
#[test]
fn method_and_parameter_r_names_combine() {
    for attr in [
        quote::quote!(#[miniextendr(r_name = "add.all", r_name(fml_by = "by.value"))]),
        quote::quote!(#[miniextendr(r_name(fml_by = "by.value"), r_name = "add.all")]),
    ] {
        let parsed = parse_impl(
            ClassSystem::S3,
            syn::parse_quote! {
                impl FmlBoth {
                    pub fn new() -> Self { unimplemented!() }
                    #attr
                    pub fn add(&self, fml_by: i32) {}
                }
            },
        );
        let add = parsed.methods.iter().find(|m| m.ident == "add").unwrap();
        assert_eq!(add.method_attrs.r_name.as_deref(), Some("add.all"));
        assert_eq!(add.formals().of("fml_by"), "by.value");
    }
}

/// The method-level refusals: an unknown parameter, `r_name` twice, a value
/// that is no string, the dots, and an S7 property accessor; and the
/// signature checks (a declared formal shadowing the receiver).
#[test]
fn method_formal_refusals() {
    let parse = |code: syn::ItemImpl| {
        ParsedImpl::parse(default_impl_attrs(ClassSystem::S3), code).map(|_| ())
    };
    let err = parse(syn::parse_quote! {
        impl FmlBad {
            #[miniextendr(r_name(fml_nope = "a.b"))]
            pub fn f(&self, fml_x: i32) {}
        }
    })
    .expect_err("unknown parameter");
    assert_eq!(
        err.to_string(),
        "`r_name(fml_nope = \"a.b\")` names a parameter this method doesn't have: there is no \
         `fml_nope`"
    );
    for (code, message) in [
        (
            quote::quote! {
                #[miniextendr(r_name(fml_x = "a.b"), r_name(fml_x = "c.d"))]
                pub fn f(&self, fml_x: i32) {}
            },
            "`r_name` is given twice on this parameter",
        ),
        (
            quote::quote! {
                #[miniextendr(r_name(fml_x = 1))]
                pub fn f(&self, fml_x: i32) {}
            },
            "`r_name` takes the R argument name as a string",
        ),
        (
            quote::quote! {
                #[miniextendr(r_name(rest = "rest"))]
                pub fn f(&self, rest: &Dots) {}
            },
            "`r_name` on the variadic (...) parameter `rest`",
        ),
    ] {
        let err = parse(syn::parse_quote! { impl FmlBad { #code } }).expect_err(message);
        assert!(err.to_string().contains(message), "{message}: {err}");
    }

    let s7 = parse_impl(
        ClassSystem::S7,
        syn::parse_quote! {
            impl FmlS7Prop {
                pub fn new() -> Self { unimplemented!() }
                #[miniextendr(s7(setter, prop = "level"), r_name(fml_v = "new.level"))]
                pub fn set_level(&mut self, fml_v: f64) { unimplemented!() }
            }
        },
    );
    let err = check_method_formals(&s7).expect_err("S7 accessor");
    assert!(
        err.to_string()
            .starts_with("`r_name(...)` on an S7 property getter, setter or validator"),
        "{err}"
    );

    let s3 = parse_impl(
        ClassSystem::S3,
        syn::parse_quote! {
            impl FmlRecv {
                pub fn new() -> Self { unimplemented!() }
                #[miniextendr(r_name(fml_x = "x"))]
                pub fn f(&self, fml_x: i32) {}
            }
        },
    );
    let err = check_method_formals(&s3).expect_err("receiver");
    assert_eq!(
        err.to_string(),
        "parameter `fml_x` is declared as the R argument `x`, which is the receiver of the \
         generated S3 method. Declare another formal."
    );
}

// endregion

// region: unsafe methods (#2124)

#[test]
fn unsafe_methods_need_ignore_in_every_class_system() {
    for system in [
        ClassSystem::Env,
        ClassSystem::R6,
        ClassSystem::S3,
        ClassSystem::S4,
        ClassSystem::S7,
        ClassSystem::Vctrs,
    ] {
        let error = ParsedImpl::parse(
            default_impl_attrs(system),
            syn::parse_quote! {
                impl Host {
                    pub unsafe fn unchecked() -> i32 { 1 }
                }
            },
        )
        .err()
        .unwrap_or_else(|| panic!("{system:?}: an exposed unsafe fn must be rejected"));
        let message = error.to_string();
        assert!(
            message.contains("Expose a safe fn"),
            "{system:?}: {message}"
        );
        assert!(
            message.contains("mark it `#[miniextendr(skip)]`"),
            "{system:?}: {message}"
        );

        let parsed = parse_impl(
            system,
            syn::parse_quote! {
                impl Host {
                    #[miniextendr(skip)]
                    pub unsafe fn unchecked() -> i32 { 1 }
                }
            },
        );
        assert_eq!(parsed.included_methods().count(), 0, "{system:?}");
    }
}

/// A skipped method has no wrapper, so none of the rules for an exposed
/// signature apply, whether the class system is the impl's or the default.
#[test]
fn skipped_methods_keep_any_rust_signature() {
    for system in [
        ClassSystem::Env,
        ClassSystem::R6,
        ClassSystem::S7,
        ClassSystem::S3,
        ClassSystem::S4,
        ClassSystem::Vctrs,
    ] {
        let parsed = parse_impl(
            system,
            syn::parse_quote! {
                impl Host {
                    #[miniextendr(skip)]
                    pub fn new() -> Self { Host }
                    #[miniextendr(skip)]
                    pub fn borrow(&self) -> i32 { 1 }
                    #[miniextendr(skip)]
                    pub fn boxed(self: Box<Self>) -> i32 { 1 }
                    #[miniextendr(skip)]
                    pub async fn wait<T>(self, value: T) -> T { value }
                    #[miniextendr(skip)]
                    pub fn guard(rng: &mut RngGuard, a: &Dots, b: &Dots) {}
                    #[miniextendr(skip)]
                    pub fn markers(x: Invisible<i32>, y: Checked<Checked<i32>>) -> Visible<Visible<i32>> { todo!() }
                }
            },
        );
        assert_eq!(parsed.included_methods().count(), 0, "{system:?}");
        assert!(parsed.constructor().is_none(), "{system:?}");
        assert_eq!(parsed.original_impl.items.len(), 6, "{system:?}");
    }
}

#[test]
fn class_systems_have_no_skip_or_constructor_spelling_of_their_own() {
    for (system, option) in ["env", "r6", "s3", "s4", "s7"]
        .into_iter()
        .flat_map(|system| [(system, "ignore"), (system, "constructor")])
    {
        let class = quote::format_ident!("{system}");
        let option = quote::format_ident!("{option}");
        let error = ParsedImpl::parse(
            default_impl_attrs(ClassSystem::Env),
            syn::parse_quote! {
                impl Host {
                    #[miniextendr(#class(#option))]
                    pub fn helper() -> i32 { 1 }
                }
            },
        )
        .expect_err("the class-specific spelling is gone")
        .to_string();
        assert!(
            error.contains("`skip` and `constructor` are written on their own"),
            "{system}({option}): {error}"
        );
    }
}

// endregion

#[test]
fn explicit_reference_conversion_is_shared_by_all_class_systems() {
    for system in [
        ClassSystem::Env,
        ClassSystem::R6,
        ClassSystem::S7,
        ClassSystem::S3,
        ClassSystem::S4,
        ClassSystem::Vctrs,
    ] {
        let parsed = parse_impl(
            system,
            syn::parse_quote! {
                impl Host {
                    #[miniextendr(coerce(value))]
                    pub fn read(value: &Text) -> String { value.to_owned() }
                }
            },
        );
        let method = &parsed.methods[0];
        assert!(method.method_attrs.per_param["value"].convert);
        let code = generate_method_c_wrapper(&parsed, method)
            .unwrap()
            .0
            .to_string();
        assert!(code.contains("TryFromRoot"), "{system:?}: {code}");
        assert!(!code.contains("__mx_external_arg"), "{system:?}: {code}");
    }
}

#[test]
fn literal_choice_labels_in_method_wrappers() {
    let item: syn::ItemImpl = syn::parse_quote! {
        impl Picker {
            #[miniextendr(choices(label = r#"12", C:\temp, "small""#))]
            pub fn pick(&self, label: String) -> String { label }
        }
    };
    let wrapper = generate_env_r_wrapper(&parse_impl(ClassSystem::Env, item));
    let choices = r#"c("12\"", "C:\\temp", "small")"#;
    assert!(wrapper.matches(choices).count() >= 2, "{wrapper}");
    assert!(wrapper.contains(r#"\verb{"C:\\\\temp"}"#), "{wrapper}");
}

/// A stage on a constructor, an instance method or a static one, by marker or
/// by attribute, changes neither the exports of the class nor the keywords of
/// its page.
#[test]
fn lifecycle_stages_keep_the_class_exports() {
    let exports = |class_system: ClassSystem, item: syn::ItemImpl| -> Vec<String> {
        generate_class_wrapper(&mut parse_impl(class_system, item))
            .0
            .render()
            .lines()
            .filter(|line| {
                line.starts_with("#'") && (line.contains("export") || line.contains("@keywords"))
            })
            .map(str::to_string)
            .collect()
    };
    for class_system in [
        ClassSystem::Env,
        ClassSystem::R6,
        ClassSystem::S3,
        ClassSystem::S4,
        ClassSystem::S7,
    ] {
        let plain = exports(
            class_system,
            syn::parse_quote! {
                impl Tally {
                    pub fn new() -> Self { unimplemented!() }
                    pub fn count(&self) -> i32 { unimplemented!() }
                    pub fn limit() -> i32 { unimplemented!() }
                }
            },
        );
        assert!(!plain.is_empty(), "{class_system:?}");
        let marked = exports(
            class_system,
            syn::parse_quote! {
                impl Tally {
                    pub fn new() -> Experimental<Self> { unimplemented!() }
                    pub fn count(&self) -> Experimental<i32> { unimplemented!() }
                    pub fn limit() -> Experimental<i32> { unimplemented!() }
                }
            },
        );
        assert_eq!(marked, plain, "{class_system:?}");
        let tagged = exports(
            class_system,
            syn::parse_quote! {
                impl Tally {
                    #[miniextendr(lifecycle = "experimental")]
                    pub fn new() -> Self { unimplemented!() }
                    #[miniextendr(lifecycle = "experimental")]
                    pub fn count(&self) -> i32 { unimplemented!() }
                    #[miniextendr(lifecycle = "experimental")]
                    pub fn limit() -> i32 { unimplemented!() }
                }
            },
        );
        assert_eq!(tagged, plain, "{class_system:?}");
    }
}

/// The arguments of an R function are its interface, so clippy does not count
/// them; an attribute of the author's comes later and wins.
#[test]
fn many_arguments_are_allowed() {
    let allow = |attrs: &[syn::Attribute]| {
        attrs.first().is_some_and(|attr| {
            quote::quote!(#attr)
                .to_string()
                .contains("too_many_arguments")
        })
    };
    let parsed = parse_impl(
        ClassSystem::R6,
        syn::parse_quote! {
            impl Plan {
                pub fn eight(&self, a: i32, b: i32, c: i32, d: i32, e: i32, f: i32, g: i32) {}
                pub fn seven(&self, a: i32, b: i32, c: i32, d: i32, e: i32, f: i32) {}
            }
        },
    );
    let methods: Vec<bool> = parsed
        .original_impl
        .items
        .iter()
        .map(|item| match item {
            syn::ImplItem::Fn(method) => allow(&method.attrs),
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(methods, [true, false]);

    let mut item: syn::ItemFn = syn::parse_quote! {
        #[warn(clippy::too_many_arguments)]
        fn f(a: i32, b: i32, c: i32, d: i32, e: i32, f: i32, g: i32, h: i32) {}
    };
    crate::miniextendr_fn::allow_interface_lints(&mut item.attrs, &item.sig);
    assert!(allow(&item.attrs));
    assert_eq!(item.attrs.len(), 2);
}
