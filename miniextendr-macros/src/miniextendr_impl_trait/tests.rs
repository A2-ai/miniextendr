use super::*;

/// [`generate_trait_r_wrapper`]'s output as the wrappers writer renders it
/// for a class named as its Rust type: every class placeholder (#2266)
/// becomes the bare Rust name, as a registry entry of an unrenamed class
/// (or a miss) gives. The tests of the placeholders themselves call the
/// generator directly.
fn render_trait_r_wrapper(
    type_ident: &syn::Ident,
    trait_name: &syn::Ident,
    methods: &[TraitMethod],
    consts: &[TraitConst],
    opts: TraitWrapperOpts,
) -> syn::Result<String> {
    generate_trait_r_wrapper(type_ident, trait_name, methods, consts, opts).map(|r| {
        bare_class_refs(&r.replace(crate::miniextendr_impl::CLASS_MEMBER_DEFAULT_PREFIX, ""))
    })
}

/// Replace each `.__MX_CLASS_REF_<Name>__` / `.__MX_CLASS_REF_OR_BARE_<Name>__`
/// placeholder in `r` with `<Name>`.
fn bare_class_refs(r: &str) -> String {
    const PREFIX: &str = ".__MX_CLASS_REF_";
    let mut out = String::with_capacity(r.len());
    let mut rest = r;
    while let Some(at) = rest.find(PREFIX) {
        out.push_str(&rest[..at]);
        let tail = &rest[at + PREFIX.len()..];
        let tail = tail.strip_prefix("OR_BARE_").unwrap_or(tail);
        let end = tail.find("__").expect("a closed class placeholder");
        out.push_str(&tail[..end]);
        rest = &tail[end + 2..];
    }
    out.push_str(rest);
    out
}

#[test]
fn test_type_to_symbol_name() {
    // Simple type
    let ty: syn::Type = syn::parse_quote!(MyType);
    assert_eq!(type_to_symbol_name(&ty), "MyType");

    // Path type
    let ty: syn::Type = syn::parse_quote!(path::to::MyType);
    assert_eq!(type_to_symbol_name(&ty), "MyType");

    let lower: syn::Type = syn::parse_quote!(mytype);
    assert_eq!(type_to_symbol_name(&lower), "mytype");
    let raw: syn::Type = syn::parse_quote!(r#type);
    assert_eq!(type_to_symbol_name(&raw), "type");
}

/// Regression test for #394: generic monomorphisations must not produce the same
/// vtable static name.  Before the fix, both `MyType<u32>` and `MyType<f64>`
/// resolved to `MYTYPE`, causing a silent collision (wrong vtable wins).
#[test]
fn test_type_to_symbol_name_generic_distinct() {
    let ty_u32: syn::Type = syn::parse_quote!(MyType<u32>);
    let ty_f64: syn::Type = syn::parse_quote!(MyType<f64>);
    let ty_plain: syn::Type = syn::parse_quote!(MyType);

    let name_u32 = type_to_symbol_name(&ty_u32);
    let name_f64 = type_to_symbol_name(&ty_f64);
    let name_plain = type_to_symbol_name(&ty_plain);

    // Both generic names must start with the base ident
    assert!(
        name_u32.starts_with("MyType_"),
        "MyType<u32> should have a hash suffix, got: {name_u32}"
    );
    assert!(
        name_f64.starts_with("MyType_"),
        "MyType<f64> should have a hash suffix, got: {name_f64}"
    );

    // The two monomorphisations must be distinct
    assert_ne!(
        name_u32, name_f64,
        "MyType<u32> and MyType<f64> must produce distinct vtable names"
    );

    // Non-generic plain type must NOT get a hash suffix (clean name for simple cases)
    assert_eq!(
        name_plain, "MyType",
        "plain MyType should not have a hash suffix"
    );

    // Hash suffix must be 16 hex chars (FNV-1a-64 output)
    let suffix_u32 = name_u32.strip_prefix("MyType_").unwrap();
    assert_eq!(
        suffix_u32.len(),
        16,
        "hash suffix must be 16 hex chars, got: {suffix_u32}"
    );
    assert!(
        suffix_u32.chars().all(|c| c.is_ascii_hexdigit()),
        "hash suffix must be lowercase hex, got: {suffix_u32}"
    );

    // Hashes must be deterministic: calling again must yield the same result
    let ty_u32_again: syn::Type = syn::parse_quote!(MyType<u32>);
    assert_eq!(
        type_to_symbol_name(&ty_u32_again),
        name_u32,
        "type_to_symbol_name must be deterministic across calls"
    );
}

/// Metadata resolution follows the trait path and preserves its spelling.
#[test]
fn tpie_invocations_accept_bare_and_qualified_trait_names() {
    for path in ["Counter", "counter", "traits::Counter", "facade::Alias"] {
        let output = generate_tpie_invocation(
            &syn::parse_str(path).unwrap(),
            &syn::parse_quote!(Host),
            &syn::parse_quote!(env),
            false,
        );
        let file: syn::File = syn::parse2(output).unwrap();
        assert_eq!(file.items.len(), 1);
        let syn::Item::Macro(invocation) = &file.items[0] else {
            panic!("metadata invocation")
        };
        assert_eq!(
            invocation.mac.path,
            syn::parse_str::<syn::Path>(path).unwrap()
        );
    }
}

/// Helper to build a simple TraitMethod for testing R wrapper generation.
fn make_test_method(name: &str, has_self: bool) -> TraitMethod {
    let ident = format_ident!("{}", name);
    let sig: syn::Signature = if has_self {
        syn::parse_quote!(fn #ident(&self) -> i32)
    } else {
        syn::parse_quote!(fn #ident() -> i32)
    };
    TraitMethod {
        inherited_signature: false,
        ident,
        sig,
        markers: Default::default(),
        has_self,
        is_mut: false,
        coerce: false,
        check_interrupt: false,
        rng: false,
        unwrap_in_r: false,
        serialize: false,
        return_wrap: None,
        param_defaults: Default::default(),
        doc_tags: vec![],
        skip: false,
        r_name: None,
        strict: false,
        lifecycle: None,
        r_entry: None,
        r_post_checks: None,
        r_on_exit: None,
        no_shortcut: false,
        generic: None,
        receiver: None,
        no_dispatch_dots: false,
        dots_policy: None,
        owns_s4_generic: false,
        per_param: Default::default(),
        preconditions: None,
        no_call: false,
    }
}

/// Helper to build TraitWrapperOpts for tests.
fn opts(
    class_system: ClassSystem,
    class_has_no_rd: bool,
    internal: bool,
    noexport: bool,
) -> TraitWrapperOpts {
    TraitWrapperOpts {
        class_system,
        class_has_no_rd,
        internal,
        noexport,
        // Checks kept under either build (see the inherent-impl test helper).
        impl_preconditions: Some(true),
    }
}

#[test]
fn trait_origins_distinguish_methods_and_record_suppressed_help() {
    let mut renamed = make_test_method("read", true);
    renamed.r_name = Some("fetch".to_owned());
    let methods = [renamed, make_test_method("create", false)];
    for system in [
        ClassSystem::Env,
        ClassSystem::S3,
        ClassSystem::S4,
        ClassSystem::S7,
        ClassSystem::R6,
        ClassSystem::Vctrs,
    ] {
        for (no_rd, internal, noexport, suffix) in [
            (false, false, false, ""),
            (true, false, false, " [noRd]"),
            (false, false, true, " [noRd]"),
            (false, true, true, ""),
        ] {
            let wrapper = render_trait_r_wrapper(
                &format_ident!("Widget"),
                &format_ident!("Access"),
                &methods,
                &[],
                opts(system, no_rd, internal, noexport),
            )
            .unwrap();
            for method in &methods {
                let expected = format!(
                    "# <Widget as Access>::{}{suffix} {}",
                    method.ident,
                    crate::source_position(method.ident.span())
                );
                assert_eq!(
                    wrapper.lines().filter(|line| *line == expected).count(),
                    1,
                    "{system:?}: {expected} in {wrapper}"
                );
            }
        }
    }
}

// S3 generates @exportMethod, S4 generates @export + @exportMethod.
// Env does not generate @export at all (uses $ dispatch), so internal/noexport
// are no-ops for Env — we test with S3 and S4 instead.

#[test]
fn test_internal_suppresses_export_s3() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let methods = vec![make_test_method("value", true)];

    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &methods,
        &[],
        opts(ClassSystem::S3, false, true, false),
    )
    .unwrap();

    assert!(
        result.contains("@keywords internal"),
        "internal should add @keywords internal for S3, got:\n{}",
        result
    );
    // The generic is not exported; the method stays registered, as on an
    // inherent `internal` S3 impl.
    assert!(
        !result.contains("@export s3_trait_Bar_value") && !result.contains("@export value"),
        "internal should not export the generic for S3, got:\n{}",
        result
    );
    let method_block = result
        .split("\n\n")
        .find(|block| block.contains("#' @method "))
        .expect("an S3 method block");
    assert!(
        method_block.contains("#' @export\n"),
        "internal should keep the S3 method registration, got:\n{}",
        result
    );
}

#[test]
fn test_noexport_suppresses_export_s3() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let methods = vec![make_test_method("value", true)];

    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &methods,
        &[],
        opts(ClassSystem::S3, false, false, true),
    )
    .unwrap();

    assert!(
        !result.contains("@keywords internal"),
        "noexport should NOT add @keywords internal for S3, got:\n{}",
        result
    );
    // The tag that tells roxygen2 the method is unregistered on purpose.
    assert_eq!(result.matches("@export").count(), 1, "{result}");
    assert!(
        result.contains("#' @exportS3Method NULL\nvalue."),
        "{result}"
    );
}

#[test]
fn test_internal_suppresses_export_s4() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let methods = vec![make_test_method("value", true)];

    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &methods,
        &[],
        opts(ClassSystem::S4, false, true, false),
    )
    .unwrap();

    assert!(
        result.contains("@keywords internal"),
        "internal should add @keywords internal for S4, got:\n{}",
        result
    );
    assert!(
        !result.contains("@export"),
        "internal should suppress all @export/@exportMethod for S4, got:\n{}",
        result
    );
}

#[test]
fn test_noexport_suppresses_export_s4() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let methods = vec![make_test_method("value", true)];

    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &methods,
        &[],
        opts(ClassSystem::S4, false, false, true),
    )
    .unwrap();

    assert!(
        !result.contains("@keywords internal"),
        "noexport should NOT add @keywords internal for S4, got:\n{}",
        result
    );
    assert!(
        !result.contains("@export"),
        "noexport should suppress @export for S4, got:\n{}",
        result
    );
}

/// Audit A10: `noexport` (without `internal`) must produce no Rd contribution
/// at all — same as a user-written `@noRd` — not just suppress `@export`.
/// Before the fix, `noexport` only stripped `@export`/`@exportMethod` lines,
/// leaving `@rdname`/`@name`/`@title` intact, so the trait's methods still
/// landed (undocumented-looking but alias-contributing) on the type's shared
/// help page.
#[test]
fn test_noexport_suppresses_all_roxygen_s4() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let methods = vec![make_test_method("value", true)];

    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &methods,
        &[],
        opts(ClassSystem::S4, false, false, true),
    )
    .unwrap();

    assert!(
        !result.contains("#'"),
        "noexport should strip ALL roxygen tags (no alias/rdname contribution) for S4, got:\n{}",
        result
    );
}

/// Companion to the above: `internal` must keep the opposite behavior — the
/// method stays documented (under `@keywords internal`), so it still
/// contributes to the type's shared `@rdname` help page.
#[test]
fn test_internal_still_contributes_rdname_s4() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let methods = vec![make_test_method("value", true)];

    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &methods,
        &[],
        opts(ClassSystem::S4, false, true, false),
    )
    .unwrap();

    assert!(
        result.contains("@rdname"),
        "internal should still contribute to the shared @rdname page for S4, got:\n{}",
        result
    );
}

/// S3/vctrs analog: `noexport` emits `@noRd` (like a user-written `@noRd`)
/// instead of merely dropping `@export`, and — unlike a plain user `@noRd` —
/// also drops the S3 dispatch-registration `@export` line (mirrors the
/// inherent-impl S3 generator's `should_register_s3method = !noexport`, #431:
/// `noexport` means zero observable NAMESPACE trace, not "undocumented but
/// still dispatchable").
#[test]
fn test_noexport_emits_no_rd_marker_s3() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let methods = vec![make_test_method("value", true)];

    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &methods,
        &[],
        opts(ClassSystem::S3, false, false, true),
    )
    .unwrap();

    assert!(
        result.contains("#' @noRd"),
        "noexport should emit @noRd for S3, got:\n{}",
        result
    );
    assert!(
        !result.contains("#' @export\n"),
        "noexport should also drop S3 dispatch @export for S3, got:\n{}",
        result
    );
}

/// `internal` keeps the `S3method()` registration of a trait method, for a
/// generic of its own and for the lazy form of another package's generic.
#[test]
fn test_internal_keeps_the_s3_registration() {
    let mut tidy = make_test_method("tidied", true);
    tidy.generic = Some("generics::tidy".to_string());
    let result = render_trait_r_wrapper(
        &format_ident!("Foo"),
        &format_ident!("Bar"),
        &[make_test_method("value", true), tidy],
        &[],
        opts(ClassSystem::S3, false, true, false),
    )
    .unwrap();
    assert!(
        result.contains("#' @method value Foo\n#' @export\n"),
        "{result}"
    );
    assert!(
        result.contains("#' @exportS3Method generics::tidy "),
        "{result}"
    );
    assert!(!result.contains("#' @export value"), "{result}");
}

/// `internal` must NOT emit `@noRd` — it stays documented (just unexported).
#[test]
fn test_internal_does_not_emit_no_rd_marker_s3() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let methods = vec![make_test_method("value", true)];

    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &methods,
        &[],
        opts(ClassSystem::S3, false, true, false),
    )
    .unwrap();

    assert!(
        !result.contains("@noRd"),
        "internal should NOT emit @noRd for S3 (stays documented), got:\n{}",
        result
    );
    assert!(
        result.contains("@rdname"),
        "internal should still contribute to the shared @rdname page for S3, got:\n{}",
        result
    );
}

#[test]
fn test_no_flags_preserves_export_s3() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let methods = vec![make_test_method("value", true)];

    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &methods,
        &[],
        opts(ClassSystem::S3, false, false, false),
    )
    .unwrap();

    assert!(
        result.contains("@export"),
        "no flags should preserve @export, got:\n{}",
        result
    );
}

#[test]
fn test_nord_takes_precedence_over_internal_env() {
    // When @noRd is set, it strips all docs — internal/noexport don't matter
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let methods = vec![make_test_method("value", true)];

    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &methods,
        &[],
        opts(ClassSystem::Env, true, true, false),
    )
    .unwrap();

    // @noRd strips all roxygen tags for non-S3 class systems
    assert!(
        !result.contains("#'"),
        "@noRd should strip all roxygen tags, got:\n{}",
        result
    );
}

#[test]
fn test_env_no_export_tags_even_without_flags() {
    // Env class system doesn't generate @export — internal/noexport are no-ops
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let methods = vec![make_test_method("value", true)];

    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &methods,
        &[],
        opts(ClassSystem::Env, false, false, false),
    )
    .unwrap();

    // Env trait wrappers use $ dispatch, no @export tags
    assert!(
        !result.contains("@export"),
        "Env trait wrappers should not have @export, got:\n{}",
        result
    );
}

/// Trait-impl S7 instance methods get a `<ClassName>_<method>` fast-dispatch
/// shortcut alongside the `s7_trait_<Trait>_<method>` generic (#987).
#[test]
fn test_s7_trait_impl_emits_fast_path_shortcut() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let methods = vec![make_test_method("value", true)];

    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &methods,
        &[],
        opts(ClassSystem::S7, false, false, false),
    )
    .unwrap();

    assert!(
        result.contains("Foo_value <- function(.mx_self, ...)"),
        "S7 trait impl should emit a Foo_value fast-path shortcut, got:\n{}",
        result
    );
    assert!(
        result.contains(
            ".Call(C_miniextendr_macros_Foo__Bar__value, .call = sys.call(), .mx_self@.ptr)"
        ),
        "shortcut should .Call through .mx_self@.ptr directly, got:\n{}",
        result
    );
    assert!(
        result.contains("Fast-path shortcut for the `value` S7 method on `Foo`"),
        "shortcut should carry the fast-path advisory doc, got:\n{}",
        result
    );
    // The generic + S7::method registration must still be present.
    assert!(
        result.contains("s7_trait_Bar_value"),
        "the dispatched generic must still exist, got:\n{}",
        result
    );
}

/// `s7(no_shortcut)` suppresses the trait-impl fast-dispatch shortcut while
/// keeping the S7 generic + method registration (#986).
#[test]
fn test_s7_trait_impl_no_shortcut_suppresses_shortcut() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let mut method = make_test_method("value", true);
    method
        .doc_tags
        .push("@param x Receiver for this method.".to_string());
    method.no_shortcut = true;

    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &[method],
        &[],
        opts(ClassSystem::S7, false, false, false),
    )
    .unwrap();

    assert!(
        result.contains(r"\item{\code{x}}{Receiver for this method.}"),
        "{result}"
    );
    assert!(!result.contains("@param x "), "{result}");
    assert!(
        !result.contains("Foo_value <- function"),
        "no_shortcut must suppress the Foo_value shortcut, got:\n{}",
        result
    );
    assert!(
        result.contains("s7_trait_Bar_value"),
        "the dispatched generic must still exist with no_shortcut, got:\n{}",
        result
    );
}

/// An operator `r_name` on a trait method (#1475): the prefixed S7 generic is
/// quoted in symbol position and gets no `Foo_[[` shortcut, and static methods
/// quote their namespace member in every class system.
#[test]
fn test_trait_operator_r_names_are_quoted() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    for generic in ["[", "[[", "$", "%custom%"] {
        let mut method = make_test_method("value", true);
        method.r_name = Some(generic.to_string());
        let wrapper = render_trait_r_wrapper(
            &type_ident,
            &trait_name,
            &[method],
            &[],
            opts(ClassSystem::S7, false, false, false),
        )
        .unwrap();
        let generic_name = format!("s7_trait_Bar_{generic}");
        for expected in [
            format!("if (!exists(\"{generic_name}\", mode = \"function\")) {{"),
            format!(
                "  `{generic_name}` <- S7::new_generic(\"{generic_name}\", \"x\", function(x, ...) S7::S7_dispatch())"
            ),
            format!("S7::`method<-`(`{generic_name}`, .s7_class_Foo, value = function(x, ...) {{"),
        ] {
            assert!(
                wrapper.contains(&expected),
                "missing `{expected}`:\n{wrapper}"
            );
        }
        assert!(!wrapper.contains(&format!("Foo_{generic}")), "{wrapper}");
        assert!(!wrapper.contains("Fast-path shortcut"), "{wrapper}");
    }

    for (class_system, definition) in [
        (ClassSystem::Env, "Foo$Bar$`[[` <- function() {"),
        (ClassSystem::S3, "Foo$Bar$`[[` <- function() {"),
        (ClassSystem::R6, "Foo$Bar$`[[` <- function() {"),
        (ClassSystem::S4, "`Foo_Bar_[[` <- function() {"),
        (ClassSystem::S7, "`Foo_Bar_[[` <- function() {"),
    ] {
        let mut method = make_test_method("make", false);
        method.r_name = Some("[[".to_string());
        let wrapper = render_trait_r_wrapper(
            &type_ident,
            &trait_name,
            &[method],
            &[],
            opts(class_system, false, false, false),
        )
        .unwrap();
        assert!(wrapper.contains(definition), "{class_system:?}:\n{wrapper}");
    }

    // Env / R6 instance members are namespace assignments too.
    for class_system in [ClassSystem::Env, ClassSystem::R6] {
        let mut method = make_test_method("value", true);
        method.r_name = Some("[[".to_string());
        let wrapper = render_trait_r_wrapper(
            &type_ident,
            &trait_name,
            &[method],
            &[],
            opts(class_system, false, false, false),
        )
        .unwrap();
        assert!(
            wrapper.contains("Foo$Bar$`[[` <- function(.mx_self) {"),
            "{class_system:?}:\n{wrapper}"
        );
    }
}

/// Void trait-impl shortcut methods chain via `.mx_self`, visibly (#1213); an
/// `Invisible<()>` return marks the tail `invisible(.mx_self)`.
#[test]
fn test_s7_trait_impl_void_shortcut_returns_self() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let ident = format_ident!("bump");
    let sig: syn::Signature = syn::parse_quote!(fn bump(&mut self));
    let mut method = make_test_method("bump", true);
    method.ident = ident;
    method.sig = sig;
    method.is_mut = true;

    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &[method],
        &[],
        opts(ClassSystem::S7, false, false, false),
    )
    .unwrap();

    assert!(
        result.contains("Foo_bump <- function(.mx_self, ...)"),
        "void method should still get a shortcut, got:\n{}",
        result
    );
    assert!(
        result.contains("  .mx_self\n"),
        "void shortcut should return `.mx_self`, got:\n{}",
        result
    );
    assert!(
        !result.contains("invisible("),
        "unmarked void shortcut must be visible (#1213), got:\n{}",
        result
    );

    // `-> Invisible<()>` (already peeled at parse time; `invisible` records it).
    let mut quiet = make_test_method("hush", true);
    quiet.sig = syn::parse_quote!(fn hush(&mut self));
    quiet.is_mut = true;
    quiet.markers.invisible = Some(true);
    // `-> Invisible<i32>`: the converted value is returned invisibly.
    let mut peek = make_test_method("peek", true);
    peek.markers.invisible = Some(true);
    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &[quiet, peek],
        &[],
        opts(ClassSystem::S7, false, false, false),
    )
    .unwrap();
    assert!(
        result.contains("  invisible(.mx_self)"),
        "marked void shortcut should return invisible(.mx_self), got:\n{}",
        result
    );
    assert!(
        result.contains("invisible(x)"),
        "marked void generic method should return invisible(x), got:\n{}",
        result
    );
    assert!(
        result.contains(&format!(
            "invisible({})",
            crate::method_return_builder::plain_return("", "sys.call()")
        )),
        "marked value method should return invisible(.val), got:\n{}",
        result
    );
}

// region: refactor/trait-method-emitter regression tests
//
// BUG1 + BUG2 from audit/2026-07-03-dogfooding-macros-codegen.md finding #1:
// the trait-impl R wrapper generators used to hand-roll receiver-ptr
// extraction via `call.replace(", x", ", .ptr")` (S4/S7/R6) and skipped the
// `precondition_checks` / `match_arg_prelude` steps that inherent methods
// get. `TraitMethodContext` (miniextendr_impl_trait/method_context.rs) fixes
// both by routing all 5 generators through the same `.Call()`/prelude
// builders the inherent-impl `MethodContext` uses.

/// BUG1 regression (S4 leg): `str::replace(", x", ", .ptr")` rewrites *every*
/// match of the substring `", x"`, so a parameter whose R name starts with
/// `x` (e.g. `x_factor`) used to be corrupted into `.ptr_factor` — a runtime
/// "object '.ptr_factor' not found" error. `TraitMethodContext::instance_call`
/// passes the receiver expression directly to `DotCallBuilder::with_self`
/// instead, so no other argument can ever be touched.
#[test]
fn test_bug1_x_prefixed_param_not_corrupted_s4() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let mut method = make_test_method("scale", true);
    method.sig = syn::parse_quote!(fn scale(&mut self, x_factor: f64));

    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &[method],
        &[],
        opts(ClassSystem::S4, false, false, false),
    )
    .unwrap();

    assert!(
        result.contains(
            ".Call(C_miniextendr_macros_Foo__Bar__scale, .call = sys.call(), .ptr, x_factor)"
        ),
        "x_factor must reach the .Call() intact, got:\n{}",
        result
    );
    assert!(
        !result.contains(".ptr_factor"),
        "x_factor must NOT be corrupted into .ptr_factor, got:\n{}",
        result
    );
}

/// BUG1 regression (S7 leg) — covers both the dispatched-generic body and the
/// fast-path shortcut, which extract the receiver via `x@.ptr` / `.mx_self@.ptr`
/// respectively.
#[test]
fn test_bug1_x_prefixed_param_not_corrupted_s7() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let mut method = make_test_method("scale", true);
    method.sig = syn::parse_quote!(fn scale(&mut self, x_factor: f64));

    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &[method],
        &[],
        opts(ClassSystem::S7, false, false, false),
    )
    .unwrap();

    assert!(
        result.contains(
            ".Call(C_miniextendr_macros_Foo__Bar__scale, .call = sys.call(), .ptr, x_factor)"
        ),
        "generic body: x_factor must reach the .Call() intact, got:\n{}",
        result
    );
    assert!(
        result.contains(
            ".Call(C_miniextendr_macros_Foo__Bar__scale, .call = sys.call(), .mx_self@.ptr, x_factor)"
        ),
        "shortcut: x_factor must reach the .Call() intact, got:\n{}",
        result
    );
    assert!(
        !result.contains(".ptr_factor"),
        "x_factor must NOT be corrupted into .ptr_factor, got:\n{}",
        result
    );
}

/// BUG1 regression (R6 leg).
#[test]
fn test_bug1_x_prefixed_param_not_corrupted_r6() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let mut method = make_test_method("scale", true);
    method.sig = syn::parse_quote!(fn scale(&mut self, x_factor: f64));

    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &[method],
        &[],
        opts(ClassSystem::R6, false, false, false),
    )
    .unwrap();

    assert!(
        result.contains(
            ".Call(C_miniextendr_macros_Foo__Bar__scale, .call = sys.call(), .ptr, x_factor)"
        ),
        "x_factor must reach the .Call() intact, got:\n{}",
        result
    );
    assert!(
        !result.contains(".ptr_factor"),
        "x_factor must NOT be corrupted into .ptr_factor, got:\n{}",
        result
    );
}

/// BUG2 regression: `trait_method_preamble_lines` (the pre-refactor prelude)
/// emitted only r_entry/on.exit/lifecycle/r_post_checks — it silently skipped
/// `precondition_checks`, so a trait method's typed params got no
/// precondition validation an identical inherent method would have.
#[test]
fn test_bug2_precondition_checks_emitted_for_trait_method() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let mut method = make_test_method("bump", true);
    method.sig = syn::parse_quote!(fn bump(&mut self, amount: i32));

    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &[method],
        &[],
        opts(ClassSystem::S3, false, false, false),
    )
    .unwrap();

    assert!(
        result.contains("if (!is.integer(amount))"),
        "trait method with a typed param should emit precondition guards, got:\n{}",
        result
    );
    assert!(
        result.contains(".miniextendr_arg_error(\"amount\", \"must be integer\", environment())"),
        "precondition message should mention the param and the S3 frame, got:\n{}",
        result
    );
}

/// BUG2 regression: trait methods had no `match_arg`/`choices` attribute
/// support at all before this refactor (`TraitMethod` carried no per-param
/// map). This exercises the shared `TraitMethodContext::match_arg_prelude` /
/// `build_match_arg_prelude` primitive directly via `per_param` (bypassing
/// attribute parsing) — `#[miniextendr(match_arg(...))]` itself is not yet
/// exposed as a trait-method attribute because, unlike `choices(...)`, it
/// needs an enum's derived `MatchArg::CHOICES` resolved through a write-time
/// registration the inherent-impl path has
/// (`generate_method_match_arg_entries` in `miniextendr_impl.rs`) and the
/// trait path doesn't yet; see the tracked follow-up issue. `choices(...)`
/// (no derivation needed) *is* exposed and covered by
/// `test_bug2_choices_prelude_emitted_for_trait_method` below.
#[test]
fn test_bug2_match_arg_prelude_emitted_for_trait_method() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let mut method = make_test_method("set_mode", true);
    method.sig = syn::parse_quote!(fn set_mode(&mut self, mode: String));
    method
        .per_param
        .entry("mode".to_string())
        .or_default()
        .match_arg = true;

    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &[method],
        &[],
        opts(ClassSystem::S3, false, false, false),
    )
    .unwrap();

    assert!(
        result.contains("mode <- .miniextendr_match_arg(mode, "),
        "match_arg param should get a .miniextendr_match_arg() prelude line, got:\n{}",
        result
    );
}

/// BUG2 regression, exercised via the actual macro-exposed surface:
/// `#[miniextendr(choices(mode = "fast, slow"))]` on a trait method now
/// produces both the `c("fast", "slow")` formal default (via the shared
/// `effective_r_defaults`; documentation, since the prelude passes the list
/// to the helper) and the `match.arg()` prelude line. Verified
/// end-to-end (not just codegen strings) by
/// `rpkg/tests/testthat/test-trait-method-emitter.R`.
#[test]
fn test_bug2_choices_prelude_emitted_for_trait_method() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let mut method = make_test_method("set_mode", true);
    method.sig = syn::parse_quote!(fn set_mode(&mut self, mode: String));
    method
        .per_param
        .entry("mode".to_string())
        .or_default()
        .choices = Some(vec!["fast".to_string(), "slow".to_string()]);

    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &[method],
        &[],
        opts(ClassSystem::S3, false, false, false),
    )
    .unwrap();

    assert!(
        result.contains("mode = c(\"fast\", \"slow\")"),
        "choices param should get the choice vector as its formal default, got:\n{}",
        result
    );
    assert!(
        result.contains(
            "mode <- .miniextendr_match_arg(mode, c(\"fast\", \"slow\"), \"mode\", environment())"
        ),
        "choices param should get a .miniextendr_match_arg() prelude line, got:\n{}",
        result
    );
}

/// A pattern parameter takes the declaration's name for its binding, so its R
/// formal and conversion errors match the trait's shims (#2029); a name the
/// impl already uses gets a suffix, and with no declaration it is `arg<i>`.
#[test]
fn pattern_parameters_take_the_declarations_names() {
    let impl_item: syn::ItemImpl = syn::parse_quote! {
        impl Bar for Foo {
            fn pick(&self, _: i32, other: i32, (a, b): (i32, i32)) -> i32 {
                unimplemented!()
            }
        }
    };
    let declaration: Vec<syn::TraitItemFn> = vec![syn::parse_quote!(
        fn pick(value: (), pair: (), other: ());
    )];
    let names = |declaration: &[syn::TraitItemFn]| -> Vec<String> {
        let methods = super::vtable::extract_methods(
            &impl_item,
            crate::roxygen::RdPage::Rendered,
            declaration,
        )
        .unwrap();
        methods[0]
            .sig
            .inputs
            .iter()
            .filter_map(|arg| match arg {
                syn::FnArg::Typed(arg) => Some(arg.pat.to_token_stream().to_string()),
                syn::FnArg::Receiver(_) => None,
            })
            .collect()
    };
    assert_eq!(names(&declaration), ["value", "pair", "other"]);
    assert_eq!(names(&[]), ["arg0", "other", "arg2"]);
}

/// A `Scale` impl's expansion under the impl options `attrs`, with the
/// declaration naming `scaled`'s parameter `factor`.
fn declared_scale_expansion(
    attrs: proc_macro2::TokenStream,
    impl_item: syn::ItemImpl,
) -> syn::Result<String> {
    let impl_attrs: ImplAttrs = syn::parse2(attrs).unwrap();
    let declaration: Vec<syn::TraitItemFn> = vec![syn::parse_quote!(
        fn scaled(factor: ());
    )];
    super::vtable::extract_methods(&impl_item, crate::roxygen::RdPage::Rendered, &declaration)?;
    Ok(super::vtable::generate_vtable_static(
        &impl_item,
        &syn::parse_quote!(Scale),
        &syn::parse_quote!(Meter),
        &impl_attrs,
        &syn::parse_quote!(abi Scale false "test-only-wrapper-tag" {}),
        &declaration,
        &[],
    )
    .to_string())
}

/// A trait impl whose wrappers bind `Class$Trait` registers its type for the
/// wrapper writer, which keeps the S3 or vctrs class environment for it
/// (#2264, #2289): an
/// S3 or vctrs impl with a static method or a const, any Env or R6 impl. An
/// S3 impl whose methods all dispatch on the object, and S4 / S7 impls, whose
/// namespaces live elsewhere, leave the namespace flag clear.
#[test]
fn trait_impls_binding_a_namespace_register_their_type() {
    let registers = |system: proc_macro2::TokenStream, item: &syn::ItemImpl| {
        let out = declared_scale_expansion(system, item.clone()).unwrap();
        assert!(out.contains("MX_TRAIT_IMPLS"), "{out}");
        assert!(
            out.contains("type_path : || :: core :: any :: type_name :: < Meter > ()"),
            "{out}"
        );
        out.contains("binds_namespace : true")
    };
    let instance: syn::ItemImpl = syn::parse_quote! {
        impl Scale for Meter {
            fn scaled(&self, factor: f64) -> f64 { unimplemented!() }
        }
    };
    let static_method: syn::ItemImpl = syn::parse_quote! {
        impl Scale for Meter {
            fn scaled(factor: f64) -> f64 { unimplemented!() }
        }
    };
    let with_const: syn::ItemImpl = syn::parse_quote! {
        impl Scale for Meter {
            const UNIT: i32 = 1;
            fn scaled(&self, factor: f64) -> f64 { unimplemented!() }
        }
    };
    assert!(!registers(quote::quote!(s3), &instance));
    assert!(registers(quote::quote!(s3), &static_method));
    assert!(registers(quote::quote!(s3), &with_const));
    assert!(registers(quote::quote!(vctrs), &static_method));
    assert!(registers(quote::quote!(env), &instance));
    assert!(registers(quote::quote!(r6), &instance));
    assert!(!registers(quote::quote!(s4), &static_method));
    assert!(!registers(quote::quote!(s7), &static_method));
}

/// Every impl's wrappers name a parameter as the trait declares it: the R
/// formal, its default and checks, the argument errors and the `@param`
/// docs, whatever the impl calls it.
#[test]
fn impl_parameters_take_the_declarations_names() {
    let impl_item: syn::ItemImpl = syn::parse_quote! {
        impl Scale for Meter {
            /// @param k The factor.
            #[miniextendr(defaults(k = "2"), no_na(k))]
            fn scaled(&self, k: f64) -> f64 { unimplemented!() }
        }
    };
    let out = declared_scale_expansion(quote::quote!(s3), impl_item).unwrap();
    assert!(out.contains("#' @param factor The factor."), "{out}");
    assert!(!out.contains("#' @param k"), "{out}");
    assert!(
        out.contains("scaled..__MX_CLASS_REF_OR_BARE_Meter__ <- function(x, factor = 2, ...)"),
        "{out}"
    );
    assert!(out.contains("if (!isTRUE(!anyNA(factor)))"), "{out}");
    assert!(out.contains("x, factor)"), "{out}");
    assert!(!out.contains("(\"k\""), "{out}");

    // The options may name the parameter as the declaration does.
    let impl_item: syn::ItemImpl = syn::parse_quote! {
        impl Scale for Meter {
            #[miniextendr(defaults(factor = "3"))]
            fn scaled(&self, _: f64) -> f64 { unimplemented!() }
        }
    };
    let out = declared_scale_expansion(quote::quote!(s3), impl_item).unwrap();
    assert!(
        out.contains("scaled..__MX_CLASS_REF_OR_BARE_Meter__ <- function(x, factor = 3, ...)"),
        "{out}"
    );
}

/// Naming a parameter both ways, or using the impl's name in R code the
/// wrapper runs, where only the declaration's name is bound, is an error.
#[test]
fn impl_parameter_names_in_options_and_r_code_are_checked() {
    let error = |attr: proc_macro2::TokenStream| -> String {
        let impl_item: syn::ItemImpl = syn::parse_quote! {
            impl Scale for Meter {
                #attr
                fn scaled(&self, _k: f64) -> f64 { unimplemented!() }
            }
        };
        declared_scale_expansion(quote::quote!(env), impl_item)
            .unwrap_err()
            .to_string()
    };
    let twice = error(quote::quote!(#[miniextendr(defaults(_k = "2", factor = "3"))]));
    assert_eq!(
        twice,
        "defaults(...) name the trait's parameter `factor` twice, as `_k` and `factor`"
    );
    let twice = error(quote::quote!(#[miniextendr(no_na(_k), no_na(factor))]));
    assert!(twice.contains("parameter `factor` twice"), "{twice}");
    for (attr, what) in [
        (
            quote::quote!(#[miniextendr(r_entry = "stopifnot(k > 0)")]),
            "r_entry",
        ),
        (
            quote::quote!(#[miniextendr(r_post_checks = "k <- k * 2")]),
            "r_post_checks",
        ),
        (
            quote::quote!(#[miniextendr(r_on_exit = "message(k)")]),
            "r_on_exit",
        ),
    ] {
        assert_eq!(
            error(attr),
            format!(
                "{what} uses `k`, this impl's name for the trait's parameter `factor`; R \
                 wrappers take the trait's parameter names, so write `factor`"
            )
        );
    }
    let docs = error(quote::quote!(
        /// @param k Old name.
        /// @param factor New name.
    ));
    assert!(
        docs.contains("`@param k` and another `@param` both document the R argument `factor`"),
        "{docs}"
    );
}

/// A trait method's `choices(...)` checks come out in signature order, not in
/// the order of the per-parameter `HashMap`, which differs between maps and
/// between compiler runs (see `method_choice_params_emit_in_signature_order`
/// for inherent impls). Each parse builds a new map; twenty parses of these
/// four parameters coming out in signature order by chance would be about one
/// in 24^20.
#[test]
fn test_trait_method_choices_prelude_in_signature_order() {
    for _ in 0..20 {
        let impl_item: syn::ItemImpl = syn::parse_quote! {
            impl Bar for Foo {
                #[miniextendr(choices(zeta = "a, b", alpha = "c, d", mid = "e, f", omega = "g, h"))]
                fn pick(&self, zeta: String, alpha: String, mid: String, omega: String) -> String {
                    unimplemented!()
                }
            }
        };
        let methods =
            super::vtable::extract_methods(&impl_item, crate::roxygen::RdPage::Rendered, &[])
                .unwrap();
        let result = render_trait_r_wrapper(
            &format_ident!("Foo"),
            &format_ident!("Bar"),
            &methods,
            &[],
            opts(ClassSystem::S3, false, false, false),
        )
        .unwrap();
        let positions: Vec<usize> = ["zeta", "alpha", "mid", "omega"]
            .iter()
            .map(|name| {
                let line = format!("{name} <- .miniextendr_match_arg");
                result
                    .find(&line)
                    .unwrap_or_else(|| panic!("missing `{line}` in:\n{result}"))
            })
            .collect();
        assert!(
            positions.is_sorted(),
            "prelude out of signature order:\n{result}"
        );
    }
}

/// Trait methods take the method-level `no_default(p)` beside `choices(...)` /
/// `choices_several_ok(...)` (#1828): the formal is the bare name, the prelude
/// still matches against the list, and a `defaults(p = ...)` or a parameter
/// that is no choice is refused.
#[test]
fn test_trait_method_choices_no_default() {
    let impl_item: syn::ItemImpl = syn::parse_quote! {
        impl Bar for Foo {
            #[miniextendr(
                choices(mode = "fast, slow"),
                choices_several_ok(tags = "a, b"),
                no_default(mode, tags)
            )]
            fn pick(&self, mode: Missing<String>, tags: Vec<String>) -> String {
                unimplemented!()
            }
        }
    };
    let methods =
        super::vtable::extract_methods(&impl_item, crate::roxygen::RdPage::Rendered, &[]).unwrap();
    let result = render_trait_r_wrapper(
        &format_ident!("Foo"),
        &format_ident!("Bar"),
        &methods,
        &[],
        opts(ClassSystem::S3, false, false, false),
    )
    .unwrap();
    for line in [
        "function(x, mode, tags, ...)",
        "if (!missing(mode)) mode <- .miniextendr_match_arg(mode, c(\"fast\", \"slow\"), \"mode\", environment())",
        "tags <- .miniextendr_match_arg_several(tags, c(\"a\", \"b\"), \"tags\", environment())",
    ] {
        assert!(result.contains(line), "missing `{line}` in:\n{result}");
    }
    assert!(!result.contains("mode = c("), "{result}");

    let extract_err = |impl_item: syn::ItemImpl| {
        let Err(err) =
            super::vtable::extract_methods(&impl_item, crate::roxygen::RdPage::Rendered, &[])
        else {
            panic!("must be rejected");
        };
        err.to_string()
    };
    let err = extract_err(syn::parse_quote! {
        impl Bar for Foo {
            #[miniextendr(choices(mode = "fast, slow"), no_default(mode), defaults(mode = "\"fast\""))]
            fn pick(&self, mode: String) -> String { unimplemented!() }
        }
    });
    assert!(
        err.contains("cannot combine `no_default(mode)` and `defaults(mode = ...)`"),
        "{err}"
    );
    let err = extract_err(syn::parse_quote! {
        impl Bar for Foo {
            #[miniextendr(no_default(n))]
            fn pick(&self, n: i32) -> String { unimplemented!() }
        }
    });
    assert!(
        err.contains(
            "`no_default(n)` on parameter `n`, which is neither `match_arg` nor `choices`"
        ),
        "{err}"
    );
}

/// Trait methods parse the method-level `inherits(p(class = ..., message = ...))`
/// / `no_na(p(message = ...))` forms with the inherent-impl parser's helpers,
/// from the attribute through to the guard.
#[test]
fn test_trait_method_checks_take_custom_messages() {
    let impl_item: syn::ItemImpl = syn::parse_quote! {
        impl Bar for Foo {
            #[miniextendr(
                no_na(x_factor(message = "`x_factor` must be a number, not NA")),
                inherits(model(class = "pkg_model", message = "`model` must be a `pkg_model`"))
            )]
            fn scale(&mut self, x_factor: f64, model: List) -> f64 { unimplemented!() }
        }
    };
    let methods =
        super::vtable::extract_methods(&impl_item, crate::roxygen::RdPage::Rendered, &[]).unwrap();
    let result = render_trait_r_wrapper(
        &format_ident!("Foo"),
        &format_ident!("Bar"),
        &methods,
        &[],
        opts(ClassSystem::S3, false, false, false),
    )
    .unwrap();
    for guard in [
        "if (!isTRUE(!anyNA(x_factor))) .miniextendr_arg_error(\"x_factor\", message = \"`x_factor` must be a number, not NA\", call = environment())",
        "if (!isTRUE(inherits(model, \"pkg_model\"))) .miniextendr_arg_error(\"model\", message = \"`model` must be a `pkg_model`\", call = environment())",
    ] {
        assert!(result.contains(guard), "missing `{guard}` in:\n{result}");
    }

    let impl_item: syn::ItemImpl = syn::parse_quote! {
        impl Bar for Foo {
            #[miniextendr(inherits(model(message = "m")))]
            fn scale(&mut self, model: List) -> f64 { unimplemented!() }
        }
    };
    let Err(err) =
        super::vtable::extract_methods(&impl_item, crate::roxygen::RdPage::Rendered, &[])
    else {
        panic!("a class check without a class must be rejected");
    };
    assert!(
        err.to_string()
            .contains("`inherits(model(...))` needs `class = \"...\"`"),
        "{err}"
    );
}

/// Trait methods take `not_inherits(...)` at method level too (#1815), with
/// the same guard and the same conflict check as inherent methods.
#[test]
fn test_trait_method_not_inherits() {
    let impl_item: syn::ItemImpl = syn::parse_quote! {
        impl Bar for Foo {
            #[miniextendr(
                not_inherits(tau(class = "difftime, Date", message = "`tau` is a time")),
                not_inherits(model = "pkg_old")
            )]
            fn scale(&mut self, tau: f64, model: List) -> f64 { unimplemented!() }
        }
    };
    let methods =
        super::vtable::extract_methods(&impl_item, crate::roxygen::RdPage::Rendered, &[]).unwrap();
    let result = render_trait_r_wrapper(
        &format_ident!("Foo"),
        &format_ident!("Bar"),
        &methods,
        &[],
        opts(ClassSystem::S3, false, false, false),
    )
    .unwrap();
    for guard in [
        "if (!isTRUE(!inherits(tau, c(\"difftime\", \"Date\")))) .miniextendr_arg_error(\"tau\", message = \"`tau` is a time\", call = environment())",
        "if (!isTRUE(!inherits(model, \"pkg_old\"))) .miniextendr_arg_error(\"model\", \"must not inherit from 'pkg_old'\", environment())",
    ] {
        assert!(result.contains(guard), "missing `{guard}` in:\n{result}");
    }

    let impl_item: syn::ItemImpl = syn::parse_quote! {
        impl Bar for Foo {
            #[miniextendr(inherits(model = "pkg_model"), not_inherits(model = "pkg_model"))]
            fn scale(&mut self, model: List) -> f64 { unimplemented!() }
        }
    };
    let Err(err) =
        super::vtable::extract_methods(&impl_item, crate::roxygen::RdPage::Rendered, &[])
    else {
        panic!("a class in both lists must be rejected");
    };
    assert!(
        err.to_string()
            .contains("class `pkg_model` is in both `inherits` and `not_inherits`"),
        "{err}"
    );
}

/// A method-level check or choice list naming no parameter of the trait
/// method is rejected, as on inherent methods: the typo would otherwise drop
/// the check without a word. `defaults(...)` gets the inherent wording too.
#[test]
fn test_trait_method_rejects_unknown_parameter_names() {
    let cases: [(syn::ItemImpl, &str); 5] = [
        (
            syn::parse_quote! {
                impl Bar for Foo {
                    #[miniextendr(no_na(x_factr))]
                    fn scale(&mut self, x_factor: f64) -> f64 { unimplemented!() }
                }
            },
            "non-existent parameter `x_factr`",
        ),
        (
            syn::parse_quote! {
                impl Bar for Foo {
                    #[miniextendr(inherits(modl = "pkg_model"))]
                    fn scale(&mut self, model: List) -> f64 { unimplemented!() }
                }
            },
            "non-existent parameter `modl`",
        ),
        (
            syn::parse_quote! {
                impl Bar for Foo {
                    #[miniextendr(choices(mod = "fast, slow"))]
                    fn run(&self, mode: &str) -> i32 { unimplemented!() }
                }
            },
            "non-existent parameter `mod`",
        ),
        (
            syn::parse_quote! {
                impl Bar for Foo {
                    #[miniextendr(choices_several_ok(mods = "fast, slow"))]
                    fn run(&self, modes: Vec<String>) -> i32 { unimplemented!() }
                }
            },
            "non-existent parameter `mods`",
        ),
        (
            syn::parse_quote! {
                impl Bar for Foo {
                    #[miniextendr(defaults(n = "1L", m = "2L"))]
                    fn run(&self, n: i32) -> i32 { unimplemented!() }
                }
            },
            "defaults(...) references non-existent parameter(s): m",
        ),
    ];
    for (impl_item, expected) in cases {
        let Err(err) =
            super::vtable::extract_methods(&impl_item, crate::roxygen::RdPage::Rendered, &[])
        else {
            panic!("`{expected}` must be rejected");
        };
        assert!(err.to_string().contains(expected), "{err}");
    }

    // A raw identifier is named by its plain spelling, as in the signature.
    let impl_item: syn::ItemImpl = syn::parse_quote! {
        impl Bar for Foo {
            #[miniextendr(no_na(r#type), defaults(r#type = "1"))]
            fn run(&self, r#type: f64) -> f64 { unimplemented!() }
        }
    };
    let methods =
        super::vtable::extract_methods(&impl_item, crate::roxygen::RdPage::Rendered, &[]).unwrap();
    assert!(methods[0].per_param["type"].checks.no_na);
}

/// A trait method's `no_na(..)` parameter has its converted value checked in
/// the method's C wrapper too, with the method-level message when given.
#[test]
fn trait_method_no_na_checks_the_converted_value() {
    let impl_item: syn::ItemImpl = syn::parse_quote! {
        impl Dosing for Foo {
            #[miniextendr(no_na(d, doses(message = "need doses")))]
            fn dose(&self, d: AsNumeric, doses: AsNumericVec) -> f64 { unimplemented!() }
        }
    };
    let methods =
        super::vtable::extract_methods(&impl_item, crate::roxygen::RdPage::Rendered, &[]).unwrap();
    let out = super::vtable::generate_trait_method_c_wrapper(
        &methods[0],
        &format_ident!("Foo"),
        &format_ident!("Dosing"),
        &syn::parse_quote!(Dosing),
    )
    .0
    .to_string();
    for (binding, message) in [("d", "'d' must not be NA"), ("doses", "need doses")] {
        assert!(
            out.contains(&format!(
                ":: miniextendr_api :: TryFromSexp :: __mx_has_na (& {binding})"
            )),
            "{out}"
        );
        assert!(
            out.contains(&format!(
                "arg_check_condition_value (\"{message}\" , \"{binding}\""
            )),
            "{out}"
        );
    }
}

/// Related fix bundled into the same prelude parity: trait methods used to
/// build `.Call()` args via `collect_param_idents`, which had no `Missing<T>`
/// handling. A truly-missing R argument forwarded as a bare binding errors on
/// lookup (see PR #1129) — `TraitMethodContext` now builds args via
/// `build_r_call_args_from_sig`, which forwards `Missing<T>` as
/// `if (missing(p)) quote(expr=) else p` inline in the call.
#[test]
fn test_missing_type_forwarded_inline_in_trait_method_call() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let mut method = make_test_method("configure", true);
    method.sig = syn::parse_quote!(fn configure(&mut self, opt: Missing<i32>));

    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &[method],
        &[],
        opts(ClassSystem::Env, false, false, false),
    )
    .unwrap();

    assert!(
        result.contains("if (missing(opt)) quote(expr=) else opt"),
        "Missing<T> param should forward the R_MissingArg sentinel inline, got:\n{}",
        result
    );
}

/// A trait method with an omittable `choices(...)` parameter and a plain one.
fn choice_trait_method() -> TraitMethod {
    let mut method = make_test_method("pick", true);
    method.sig = syn::parse_quote!(
        fn pick(&self, level: Missing<Option<String>>, n: i32) -> String
    );
    let mut attrs = crate::miniextendr_fn::ParamAttrs {
        choices: Some(vec!["low".to_string(), "high".to_string()]),
        ..Default::default()
    };
    let ty: syn::Type = syn::parse_quote!(Missing<Option<String>>);
    crate::miniextendr_fn::classify_choice_param(&mut attrs, "level", &ty, false).unwrap();
    method.per_param.insert("level".to_string(), attrs);
    method
}

/// `defaults(p = ...)` on a trait method's `Missing<T>` parameter (#2161):
/// the formal shows the default, the `.Call()` argument tests `missing()`
/// only, and the undocumented parameter gets the omission note, in every
/// class system. A choice parameter under `Missing<..>` refuses a default,
/// which the trait path accepted before #2161 for `choices(...)` (its
/// default then replaced the formal that #2152 compares with).
#[test]
fn trait_method_missing_default() {
    let impl_item: syn::ItemImpl = syn::parse_quote! {
        impl Bar for Foo {
            #[miniextendr(defaults(tol = "1e-8"))]
            fn fit(&self, tol: Missing<f64>) -> f64 {
                unimplemented!()
            }
        }
    };
    let methods =
        super::vtable::extract_methods(&impl_item, crate::roxygen::RdPage::Rendered, &[]).unwrap();
    for class_system in [
        ClassSystem::Env,
        ClassSystem::R6,
        ClassSystem::S3,
        ClassSystem::S4,
        ClassSystem::S7,
        ClassSystem::Vctrs,
    ] {
        let result = render_trait_r_wrapper(
            &format_ident!("Foo"),
            &format_ident!("Bar"),
            &methods,
            &[],
            opts(class_system, false, false, false),
        )
        .unwrap();
        assert!(result.contains("tol = 1e-8"), "{class_system:?}:\n{result}");
        assert!(
            result.contains("if (missing(tol)) quote(expr=) else tol"),
            "{class_system:?}:\n{result}"
        );
        assert!(
            !result.contains("identical("),
            "{class_system:?}:\n{result}"
        );
        // S4 trait methods forward only explicit parameter text.
        if class_system != ClassSystem::S4 {
            assert!(
                result.contains(crate::miniextendr_fn::MISSING_DEFAULT_PARAM_DOC),
                "{class_system:?}:\n{result}"
            );
        }
    }

    let Err(err) = super::vtable::extract_methods(
        &syn::parse_quote! {
            impl Bar for Foo {
                #[miniextendr(choices(level = "low, high"), defaults(level = "\"low\""))]
                fn pick(&self, level: Missing<String>) -> String {
                    unimplemented!()
                }
            }
        },
        crate::roxygen::RdPage::Rendered,
        &[],
    ) else {
        panic!("must be rejected");
    };
    let err = err.to_string();
    assert!(
        err.starts_with(
            "`Missing<..>` parameter `level` with match_arg/choices cannot have a default"
        ),
        "{err}"
    );
}

/// The choice vector of an omittable `choices(...)` parameter reads as
/// omitted in every class system (#2152): the prelude compares the argument
/// with it once, into `.mx_absent_level` (#2182), skips the check for it, and
/// the `.Call()` argument forwards the sentinel for it.
#[test]
fn trait_method_choice_formal_reads_as_omitted() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    for class_system in [
        ClassSystem::Env,
        ClassSystem::R6,
        ClassSystem::S3,
        ClassSystem::S4,
        ClassSystem::S7,
        ClassSystem::Vctrs,
    ] {
        let result = render_trait_r_wrapper(
            &type_ident,
            &trait_name,
            &[choice_trait_method()],
            &[],
            opts(class_system, false, false, false),
        )
        .unwrap();
        for line in [
            ".mx_absent_level <- missing(level) || identical(level, c(\"low\", \"high\"))",
            "if (!.mx_absent_level && !is.null(level) && \
             !(is.logical(level) && length(level) == 1L && is.na(level))) \
             level <- .miniextendr_match_arg(level, c(\"low\", \"high\"), \"level\"",
            "if (.mx_absent_level) quote(expr=) else level",
        ] {
            assert!(
                result.contains(line),
                "{class_system:?}: missing `{line}` in:\n{result}"
            );
        }
        crate::tests::assert_absent_flag_bound(&result, ".mx_absent_level");
    }
}

const LEVEL_DOC: &str = "#' @param level One of \"low\", \"high\", or NULL; omitting the argument or passing the whole list means no choice.";

/// The S3 method block of a trait method documents every formal of its
/// `\usage` the doc comment leaves out, a `choices(...)` param with the same
/// text a standalone function gets, and the generic is exported by name
/// (roxygen2 cannot see it inside the `exists()` guard, so a bare `@export`
/// would export the method `pick.Foo` as a plain function instead).
#[test]
fn s3_trait_method_documents_params_and_exports_generic_by_name() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &[choice_trait_method()],
        &[],
        opts(ClassSystem::S3, false, false, false),
    )
    .unwrap();
    assert!(result.contains(LEVEL_DOC), "got:\n{result}");
    assert!(
        result.contains("#' @param n (undocumented)"),
        "got:\n{result}"
    );
    assert!(result.contains("#' @export pick\n"), "got:\n{result}");

    // A method-level `@rdname` naming another topic leaves the arguments to
    // that topic's block (#1590).
    let mut split = choice_trait_method();
    split.doc_tags.push("@rdname pick_family".to_string());
    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &[split],
        &[],
        opts(ClassSystem::S3, false, false, false),
    )
    .unwrap();
    assert!(!result.contains("@param level"), "got:\n{result}");
    assert!(!result.contains("@param n "), "got:\n{result}");
}

/// The S7 fast-path shortcut documents a `choices(...)` param with its choice
/// text instead of `(undocumented)`.
#[test]
fn s7_trait_shortcut_documents_choice_params() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &[choice_trait_method()],
        &[],
        opts(ClassSystem::S7, false, false, false),
    )
    .unwrap();
    assert!(result.contains(LEVEL_DOC), "got:\n{result}");
    assert!(
        result.contains("#' @param n (undocumented)"),
        "got:\n{result}"
    );
}

/// The `\describe{}` item of the `level` choice parameter.
const LEVEL_ITEM: &str = "#'   \\item{\\code{level}}{One of \"low\", \"high\", or NULL; omitting the argument or passing the whole list means no choice.}";

/// [`choice_trait_method`] with `doc_tags`.
fn choice_trait_method_with(tags: &[&str]) -> TraitMethod {
    let mut method = choice_trait_method();
    method.doc_tags = tags.iter().map(|t| t.to_string()).collect();
    method
}

/// A static [`choice_trait_method`]: `pick(level, n)`.
fn static_choice_trait_method(tags: &[&str]) -> TraitMethod {
    let mut method = choice_trait_method_with(tags);
    method.has_self = false;
    method.sig = syn::parse_quote!(
        fn pick(level: Missing<Option<String>>, n: i32) -> String
    );
    method
}

#[test]
fn r6_trait_method_describes_the_namespace_call_without_top_level_params() {
    let method = choice_trait_method_with(&[
        "@description Pick a level.",
        "@param n How many.",
        "@return The level.",
        "@examples\nFoo$Bar$pick(obj, 'low', 1L)",
    ]);
    let r = page_tag_wrapper(ClassSystem::R6, &[method]).unwrap();
    for text in [
        r"\code{Foo$Bar$pick(.mx_self, level, n)}",
        "Pick a level.",
        r"\item{\code{n}}{How many.}",
        LEVEL_ITEM,
        r"@return \code{Foo$Bar$pick()}: The level.",
        "#' Foo$Bar$pick(obj, 'low', 1L)",
    ] {
        assert_eq!(r.matches(text).count(), 1, "{text}: {r}");
    }
    assert!(!r.contains("#' @param") && !r.contains("@R6method"), "{r}");
}

/// An env trait method has no `\usage`, so it is documented like an env
/// inherent method: its prose, then one `\describe{}` list with the author's
/// `@param` items and the choice items, then the page lines. No `@param`
/// line, no `(undocumented)` item.
#[test]
fn env_trait_method_documents_prose_params_and_choices() {
    let method = choice_trait_method_with(&["@description Pick a level.", "@param n How many."]);
    let r = page_tag_wrapper(ClassSystem::Env, &[method]).unwrap();
    assert_eq!(
        block_above(&r, "Foo$Bar$pick <- "),
        [
            "#' @description \\code{Foo$Bar$pick()}: Pick a level.",
            "#'",
            "#' \\describe{",
            "#'   \\item{\\code{n}}{How many.}",
            LEVEL_ITEM,
            "#' }",
            "#' @name Foo$Bar$pick",
            "#' @rdname Foo",
        ],
        "got:\n{r}"
    );
    assert!(!r.contains("#' @param"), "got:\n{r}");
    assert!(!r.contains("(undocumented)"), "got:\n{r}");

    // An author `@param` on the choice parameter replaces its choice item.
    let method = choice_trait_method_with(&["@param level Mine."]);
    let r = page_tag_wrapper(ClassSystem::Env, &[method]).unwrap();
    assert_eq!(r.matches("\\item{\\code{level}}").count(), 1, "got:\n{r}");
    assert!(r.contains("#'   \\item{\\code{level}}{Mine.}"), "got:\n{r}");
    assert!(!r.contains("One of"), "got:\n{r}");
}

/// Without a doc comment, the labelled lead-in opens the list of the choice
/// items; a plain parameter gets no item.
#[test]
fn env_trait_method_choice_lead_in() {
    let r = page_tag_wrapper(ClassSystem::Env, &[choice_trait_method()]).unwrap();
    assert_eq!(
        block_above(&r, "Foo$Bar$pick <- "),
        [
            "#' @description Arguments of \\code{Foo$Bar$pick()}:",
            "#'",
            "#' \\describe{",
            LEVEL_ITEM,
            "#' }",
            "#' @name Foo$Bar$pick",
            "#' @rdname Foo",
        ],
        "got:\n{r}"
    );
}

/// A method with no doc comment and no choice parameter keeps its page lines
/// only.
#[test]
fn env_trait_method_without_docs_is_unchanged() {
    let r = page_tag_wrapper(ClassSystem::Env, &[make_test_method("value", true)]).unwrap();
    assert_eq!(
        block_above(&r, "Foo$Bar$value <- "),
        ["#' @name Foo$Bar$value", "#' @rdname Foo"],
        "got:\n{r}"
    );
}

/// On an author topic (`@rdname`, `@inheritParams`) the block keeps the
/// author's items and gets no generated one; the page tags are forwarded
/// once, and the lead-in opens the list (no forwarded tag precedes it).
#[test]
fn env_trait_method_on_author_topic_keeps_author_items_only() {
    for page_tag in ["@rdname pick_family", "@inheritParams family"] {
        let method = choice_trait_method_with(&[page_tag, "@param n How many."]);
        let r = page_tag_wrapper(ClassSystem::Env, &[method]).unwrap();
        let block = block_above(&r, "Foo$Bar$pick <- ");
        assert_eq!(
            block[..4],
            [
                "#' @description Arguments of \\code{Foo$Bar$pick()}:",
                "#'",
                "#' \\describe{",
                "#'   \\item{\\code{n}}{How many.}",
            ],
            "`{page_tag}`: got:\n{r}"
        );
        assert!(
            !r.contains("\\item{\\code{level}}"),
            "`{page_tag}`: got:\n{r}"
        );
        assert_eq!(
            r.matches(&format!("#' {page_tag}\n")).count(),
            1,
            "got:\n{r}"
        );
    }
    let method = choice_trait_method_with(&["@rdname pick_family", "@param n How many."]);
    let r = page_tag_wrapper(ClassSystem::Env, &[method]).unwrap();
    assert_eq!(
        r.matches("#' @title Foo$Bar$pick\n").count(),
        1,
        "got:\n{r}"
    );
}

/// Every author tag but the page tags, `@title` and a bare `@export` reaches
/// the body; a list after `@examples` opens a `@details` section. A bare
/// `@export` would make roxygen2 export `Foo$Bar$pick`, which R refuses to
/// load; an `@export <symbol>` names its own target and is kept.
#[test]
fn env_trait_method_forwards_other_tags_but_title() {
    let method = choice_trait_method_with(&[
        "@description D.",
        "@export",
        "@export pick_helper",
        "@return R.",
        "@examples x <- 1",
        "@title Mine",
        "@param n N.",
    ]);
    let r = page_tag_wrapper(ClassSystem::Env, &[method]).unwrap();
    for tag in [
        "#' @description \\code{Foo$Bar$pick()}: D.\n",
        "#' @export pick_helper\n",
        "#' @return R.\n",
        "#' @examples x <- 1\n",
    ] {
        assert_eq!(r.matches(tag).count(), 1, "`{tag}`: got:\n{r}");
    }
    assert!(
        !r.lines().any(|l| l.trim_end() == "#' @export"),
        "got:\n{r}"
    );
    assert!(r.contains("#' @details\n#' \\describe{\n"), "got:\n{r}");
    assert!(!r.contains("Mine"), "got:\n{r}");
}

/// `@noRd` and `noexport` strip the whole body (no list line is left behind
/// as R code); `internal` puts `@keywords internal` first.
#[test]
fn env_trait_method_body_follows_suppression() {
    let method = choice_trait_method_with(&["@description Pick a level.", "@param n How many."]);
    for (class_has_no_rd, noexport) in [(true, false), (false, true)] {
        let r = render_trait_r_wrapper(
            &format_ident!("Foo"),
            &format_ident!("Bar"),
            std::slice::from_ref(&method),
            &[],
            opts(ClassSystem::Env, class_has_no_rd, false, noexport),
        )
        .unwrap();
        for text in ["@description", "\\item", "\\describe", "}}{", "#'"] {
            assert!(!r.contains(text), "`{text}`: got:\n{r}");
        }
    }
    let r = render_trait_r_wrapper(
        &format_ident!("Foo"),
        &format_ident!("Bar"),
        &[method],
        &[],
        opts(ClassSystem::Env, false, true, false),
    )
    .unwrap();
    assert_eq!(
        r.lines().find(|l| l.starts_with("#'")),
        Some("#' @keywords internal"),
        "got:\n{r}"
    );
}

/// S3 and vctrs statics are namespace members without `\usage`. S4 and S7
/// statics are plain functions. Their blocks get `@param` lines for all
/// formals unless the topic they join documents the parameters.
#[test]
fn static_trait_methods_document_their_arguments() {
    let namespace_block = |intro: &str, name: &str| {
        vec![
            intro.to_string(),
            format!("#' @description Arguments of \\code{{{name}()}}:"),
            "#'".to_string(),
            "#' \\describe{".to_string(),
            LEVEL_ITEM.to_string(),
            "#' }".to_string(),
            format!("#' @name {name}"),
            "#' @rdname Foo".to_string(),
        ]
    };
    for (class_system, def, name) in [
        (ClassSystem::S3, "Foo$Bar$pick <- ", "Foo$Bar$pick"),
        (ClassSystem::Vctrs, "Foo$Bar$pick <- ", "Foo$Bar$pick"),
    ] {
        let r = page_tag_wrapper(class_system, &[static_choice_trait_method(&[])]).unwrap();
        assert_eq!(
            block_above(&r, def),
            namespace_block("#' Static trait method Bar::pick()", name),
            "{class_system:?}: got:\n{r}"
        );
        assert!(!r.contains("#' @param"), "{class_system:?}: got:\n{r}");
    }

    for system in [ClassSystem::S4, ClassSystem::S7] {
        let r = page_tag_wrapper(system, &[static_choice_trait_method(&[])]).unwrap();
        assert_eq!(
            block_above(&r, "Foo_Bar_pick <- "),
            [
                "#' Static trait method Bar::pick() for Foo",
                "#' @name Foo_Bar_pick",
                "#' @rdname Foo",
                LEVEL_DOC,
                "#' @param n (undocumented)",
                "#' @export",
            ],
            "got:\n{r}"
        );
        assert!(!r.contains("\\describe"), "got:\n{r}");
        // roxygen2 reads the block after `@importFrom` as one with it (a blank
        // line does not end a block): the import would swallow the static's
        // intro line, so a static-only impl emits none.
        assert!(!r.contains("@importFrom"), "got:\n{r}");
    }
    let with_instance = page_tag_wrapper(
        ClassSystem::S4,
        &[choice_trait_method(), static_choice_trait_method(&[])],
    )
    .unwrap();
    assert!(
        with_instance.contains("#' @importFrom methods setGeneric setMethod\n"),
        "got:\n{with_instance}"
    );
    let r = page_tag_wrapper(
        ClassSystem::S4,
        &[static_choice_trait_method(&["@param level Mine."])],
    )
    .unwrap();
    assert_eq!(r.matches("#' @param level").count(), 1, "got:\n{r}");
    assert!(r.contains("#' @param level Mine.\n"), "got:\n{r}");

    let bare = make_test_method("make", false);
    for (class_system, def, expected) in [
        (
            ClassSystem::S3,
            "Foo$Bar$make <- ",
            &[
                "#' Static trait method Bar::make()",
                "#' @name Foo$Bar$make",
                "#' @rdname Foo",
            ][..],
        ),
        (
            ClassSystem::Vctrs,
            "Foo$Bar$make <- ",
            &[
                "#' Static trait method Bar::make()",
                "#' @name Foo$Bar$make",
                "#' @rdname Foo",
            ][..],
        ),
        (
            ClassSystem::S7,
            "Foo_Bar_make <- ",
            &[
                "#' Static trait method Bar::make() for Foo",
                "#' @name Foo_Bar_make",
                "#' @rdname Foo",
                "#' @export",
            ][..],
        ),
        (
            ClassSystem::S4,
            "Foo_Bar_make <- ",
            &[
                "#' Static trait method Bar::make() for Foo",
                "#' @name Foo_Bar_make",
                "#' @rdname Foo",
                "#' @export",
            ][..],
        ),
    ] {
        let r = page_tag_wrapper(class_system, std::slice::from_ref(&bare)).unwrap();
        assert_eq!(
            block_above(&r, def),
            expected,
            "{class_system:?}: got:\n{r}"
        );
    }

    let r = page_tag_wrapper(
        ClassSystem::S4,
        &[static_choice_trait_method(&["@describeIn family A pick."])],
    )
    .unwrap();
    let block = block_above(&r, "Foo_Bar_pick <- ");
    assert!(
        !block
            .iter()
            .any(|l| l.starts_with("#' Static trait method") || l.starts_with("#' @param")),
        "got:\n{r}"
    );
}
// endregion

#[test]
fn test_internal_adds_keywords_internal_env() {
    // Even though Env has no @export, internal should add @keywords internal
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let methods = vec![make_test_method("value", true)];

    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &methods,
        &[],
        opts(ClassSystem::Env, false, true, false),
    )
    .unwrap();

    assert!(
        result.contains("@keywords internal"),
        "internal should add @keywords internal even for Env, got:\n{}",
        result
    );
}

// region: #1141 / #1115 — namespace-shape unification + Self-return re-wrapping

/// #1141 / #1115: R6 instance trait methods now live in the class-scoped
/// `Type$Trait$method` namespace (env-style) instead of a standalone,
/// unqualified `r6_trait_<Trait>_<method>(x)` function.
#[test]
fn test_r6_instance_method_uses_class_qualified_namespace() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let method = make_test_method("value", true);

    let result = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &[method],
        &[],
        opts(ClassSystem::R6, false, false, false),
    )
    .unwrap();

    assert!(
        result.contains("Foo$Bar$value <- function(.mx_self)"),
        "R6 instance method should use the class-scoped Foo$Bar$value shape, got:\n{}",
        result
    );
    assert!(
        result.contains("  .ptr <- .mx_self$.__enclos_env__$private$.ptr"),
        "R6 instance method should still extract the receiver ptr from the R6 object, got:\n{}",
        result
    );
    assert!(
        !result.contains("r6_trait_"),
        "the unqualified r6_trait_* standalone name must be gone (#1115), got:\n{}",
        result
    );
}

/// #1115 regression at the codegen level: two R6 impls of one trait on
/// different types produce distinct, class-qualified wrapper targets rather
/// than a shared `r6_trait_<Trait>_<method>` name that aborted wrapper-gen via
/// the duplicate-definition guard. (The end-to-end install-cleanly regression
/// is `rpkg/tests/testthat/test-trait-r6-collision.R`.)
#[test]
fn test_two_r6_impls_of_one_trait_are_distinct() {
    let trait_name = format_ident!("Bar");
    let a = render_trait_r_wrapper(
        &format_ident!("Foo"),
        &trait_name,
        &[make_test_method("value", true)],
        &[],
        opts(ClassSystem::R6, false, false, false),
    )
    .unwrap();
    let b = render_trait_r_wrapper(
        &format_ident!("Baz"),
        &trait_name,
        &[make_test_method("value", true)],
        &[],
        opts(ClassSystem::R6, false, false, false),
    )
    .unwrap();

    assert!(a.contains("Foo$Bar$value <- function"), "got:\n{}", a);
    assert!(b.contains("Baz$Bar$value <- function"), "got:\n{}", b);
    assert!(
        !a.contains("r6_trait_") && !b.contains("r6_trait_"),
        "pre-fix both emitted the colliding r6_trait_Bar_value; must be class-qualified now"
    );
}

/// #1141 resp-4: a `-> Self` instance trait method re-wraps the bare
/// `ExternalPtr` `.val` into a classed object, using each class system's
/// constructor idiom — the same shared `MethodReturnBuilder` the inherent-impl
/// generators use. Before this, trait Self-returns leaked a bare, unclassed
/// pointer to the caller.
#[test]
fn test_self_return_rewrapped_per_class_system() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let mut method = make_test_method("dup", true);
    method.sig = syn::parse_quote!(fn dup(&self) -> Self);

    let emit = |cs| {
        render_trait_r_wrapper(
            &type_ident,
            &trait_name,
            &[method.clone()],
            &[],
            opts(cs, false, false, false),
        )
        .unwrap()
    };

    let env = emit(ClassSystem::Env);
    assert!(
        env.contains("class(.val) <- \"Foo\""),
        "env -> Self should stamp the class attribute, got:\n{env}"
    );

    let s3 = emit(ClassSystem::S3);
    assert!(
        s3.contains("structure(.val, class = \"Foo\")"),
        "s3 -> Self should wrap via structure(), got:\n{s3}"
    );

    let s4 = emit(ClassSystem::S4);
    assert!(
        s4.contains("methods::new(\"Foo\", ptr = .val)"),
        "s4 -> Self should wrap via methods::new(), got:\n{s4}"
    );

    let s7 = emit(ClassSystem::S7);
    assert!(
        s7.contains("Foo(.ptr = .val)"),
        "s7 -> Self should wrap via the S7 constructor, got:\n{s7}"
    );

    let r6 = emit(ClassSystem::R6);
    assert!(
        r6.contains("Foo$new(.ptr = .val)"),
        "r6 -> Self should wrap via ClassName$new(.ptr = ), got:\n{r6}"
    );
}

/// A `-> Self` *static* trait factory method (e.g. `default()`) re-wraps too,
/// not just instance methods.
#[test]
fn test_static_self_return_rewrapped() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let mut method = make_test_method("make", false);
    method.sig = syn::parse_quote!(fn make() -> Self);

    let s4 = render_trait_r_wrapper(
        &type_ident,
        &trait_name,
        &[method],
        &[],
        opts(ClassSystem::S4, false, false, false),
    )
    .unwrap();

    assert!(
        s4.contains("methods::new(\"Foo\", ptr = .val)"),
        "static -> Self should re-wrap via methods::new(), got:\n{s4}"
    );
}

/// An empty trait impl (expanded from the trait's metadata, TPIE) re-wraps
/// its `-> Self` / `Option<Self>` returns like an impl with bodies does. The
/// `Self` → concrete-type rewrite covers the parameters only: rewriting the
/// return too hid the `Self` the re-wrap looks for, so R got the bare pointer.
#[test]
fn test_tpie_self_return_rewrapped() {
    let input: TpieInput = syn::parse_quote! {
        concrete_type = Foo;
        trait_path = my_crate::Bar;
        class_system = env;
        no_rd = false;
        internal = false;
        noexport = false;
        no_preconditions = false;
        no_call = false;
        abi Bar false "test-only-tpie-tag" {}
        method { r_name = "dup"; fn dup(&self) -> Self; }
        method { r_name = "parse"; fn parse(s: &str) -> Option<Self>; }
        method { r_name = "merge"; fn merge(&self, other: Self) -> i32; }
    };
    let methods: Vec<TraitMethod> = input
        .methods
        .iter()
        .map(|tm| {
            let mut method = make_test_method(&tm.r_name, false);
            method.sig = tm.sig.clone();
            rewrite_self_in_params(&mut method.sig, &input.concrete_type);
            method.has_self = matches!(method.sig.inputs.first(), Some(syn::FnArg::Receiver(_)));
            method
        })
        .collect();

    // The C wrapper hands both back as an `ExternalPtr`, as for bodies.
    assert!(matches!(
        crate::c_wrapper_builder::detect_return_handling(&methods[0].sig.output, None),
        crate::c_wrapper_builder::ReturnHandling::ExternalPtr
    ));
    assert!(matches!(
        crate::c_wrapper_builder::detect_return_handling(&methods[1].sig.output, None),
        crate::c_wrapper_builder::ReturnHandling::OptionExternalPtr
    ));
    // A by-value `Self` parameter still names the concrete type.
    let syn::FnArg::Typed(other) = &methods[2].sig.inputs[1] else {
        panic!("merge takes `other`");
    };
    assert_eq!(quote::quote!(#other).to_string(), "other : Foo");

    let emit = |cs| {
        render_trait_r_wrapper(
            &format_ident!("Foo"),
            &format_ident!("Bar"),
            &methods,
            &[],
            opts(cs, false, false, false),
        )
        .unwrap()
    };
    let env = emit(ClassSystem::Env);
    assert_eq!(
        env.matches("class(.val) <- \"Foo\"").count(),
        2,
        "env: both Self returns stamp the class, got:\n{env}"
    );
    let r6 = emit(ClassSystem::R6);
    assert_eq!(
        r6.matches("Foo$new(.ptr = .val)").count(),
        2,
        "r6: both Self returns wrap via Foo$new(.ptr = ), got:\n{r6}"
    );
}
// endregion

// region: the class a trait impl names (#2266)

/// A trait impl names its class through the write-time class registry, so a
/// `class = "..."` rename on the type's impl block applies: the S3 methods
/// and their registration, the `Class$Trait` namespace, the S4 signature, the
/// S7 class object and a `Self` return carry the class placeholder. It is the
/// quiet one where any string is a class (S3, Env, vctrs), the loud one where
/// the class object must exist (R6, S7, S4). The names built from the class
/// (S4 and S7 flat statics) carry the quiet one (#2285, see
/// `trait_wrappers_build_names_from_the_class_name`). The C symbols, the
/// `@rdname` page and the header keep the Rust name.
#[test]
fn trait_wrappers_name_the_class_through_the_registry() {
    let mut dup = make_test_method("dup", true);
    dup.sig = syn::parse_quote!(fn dup(&self) -> Self);
    let make = make_test_method("make", false);
    let emit = |cs| {
        generate_trait_r_wrapper(
            &format_ident!("Foo"),
            &format_ident!("Bar"),
            &[dup.clone(), make.clone()],
            &[],
            opts(cs, false, false, false),
        )
        .unwrap()
    };
    let has = |r: &str, expected: &[&str]| {
        for line in expected {
            assert!(r.contains(line), "missing {line:?} in:\n{r}");
        }
    };
    const QUIET: &str = ".__MX_CLASS_REF_OR_BARE_Foo__";
    const LOUD: &str = ".__MX_CLASS_REF_Foo__";
    const CTOR: &str = ".__MX_CLASS_REF_CTOR.Foo__";

    for cs in [ClassSystem::S3, ClassSystem::Vctrs] {
        has(
            &emit(cs),
            &[
                "# S3 trait methods for Foo implementing Bar",
                &format!("#' @name dup.{QUIET}"),
                "#' @rdname Foo",
                &format!("#' @method dup {QUIET}"),
                &format!("dup.{QUIET} <- function(x, ...) {{"),
                &format!("structure(.val, class = \"{QUIET}\")"),
                &format!("S7::new_S3_class(\"{QUIET}\"), value = dup.{QUIET})"),
                &format!("{QUIET}$Bar <- new.env(parent = emptyenv())"),
                &format!("{QUIET}$Bar$make <- function() {{"),
                "C_",
            ],
        );
    }
    has(
        &emit(ClassSystem::Env),
        &[
            &format!("{QUIET}$Bar <- new.env(parent = emptyenv())"),
            &format!("{QUIET}$Bar$dup <- function(.mx_self) {{"),
            &format!("class(.val) <- \"{QUIET}\""),
        ],
    );
    has(
        &emit(ClassSystem::R6),
        &[
            &format!("{LOUD}$Bar <- new.env(parent = emptyenv())"),
            &format!("{LOUD}$Bar$dup <- function(.mx_self) {{"),
            &format!("{CTOR}$new(.ptr = .val)"),
        ],
    );
    let s4 = emit(ClassSystem::S4);
    has(
        &s4,
        &[
            &format!("methods::setMethod(\"s4_trait_Bar_dup\", \"{LOUD}\", function(x, ...) {{"),
            &format!("methods::new(\"{LOUD}\", ptr = .val)"),
            &format!("{QUIET}_Bar_make <- function() {{"),
        ],
    );
    has(
        &emit(ClassSystem::S7),
        &[
            &format!(".s7_class_{QUIET} <- {LOUD}"),
            &format!("{CTOR}(.ptr = .val)"),
            &format!("{QUIET}_Bar_make <- function() {{"),
            &format!("#' @name {QUIET}_Bar_make"),
        ],
    );
}

#[test]
fn trait_constants_check_the_native_result_in_every_class_system() {
    let constant = TraitConst {
        ident: format_ident!("LIMIT"),
        ty: syn::parse_quote!(i32),
    };
    for system in [
        ClassSystem::Env,
        ClassSystem::R6,
        ClassSystem::S3,
        ClassSystem::Vctrs,
        ClassSystem::S4,
        ClassSystem::S7,
    ] {
        let wrapper = generate_trait_r_wrapper(
            &format_ident!("Foo"),
            &format_ident!("Bar"),
            &[],
            ::std::slice::from_ref(&constant),
            opts(system, false, false, false),
        )
        .unwrap();
        assert_eq!(wrapper.matches(".val <- .Call(").count(), 1, "{wrapper}");
        assert!(
            wrapper.contains(".miniextendr_value(.val, sys.call()) else .val"),
            "{wrapper}"
        );
    }
}

/// The R names a trait impl builds from its class take the class's R name
/// through the quiet placeholder, which the wrapper writer resolves through
/// `MX_CLASS_BLOCKS` (the Rust name on a miss), so a `class = "..."` rename
/// gives `Point_Bar_make()` and `Point_dup()` (#2285): the S4 and S7 flat statics
/// and consts (definition, `@name`, the intro line), the S7 shortcuts
/// (definition, `@name`, the advisory and `.mx_self` prose) and the S7 class variable
/// (`.s7_class_Class`) at its definition and every use. The `@rdname` page and
/// the header keep the Rust name (#2144).
#[test]
fn trait_wrappers_build_names_from_the_class_name() {
    const QUIET: &str = ".__MX_CLASS_REF_OR_BARE_Foo__";
    let dup = make_test_method("dup", true);
    let make = make_test_method("make", false);
    let mut index = make_test_method("index", false);
    index.r_name = Some("[[".to_string());
    let consts = [TraitConst {
        ident: format_ident!("MAX"),
        ty: syn::parse_quote!(i32),
    }];
    let emit = |cs| {
        generate_trait_r_wrapper(
            &format_ident!("Foo"),
            &format_ident!("Bar"),
            &[dup.clone(), make.clone(), index.clone()],
            &consts,
            opts(cs, false, false, false),
        )
        .unwrap()
    };
    let has = |r: &str, expected: &[String]| {
        for line in expected {
            assert!(r.contains(line.as_str()), "missing {line:?} in:\n{r}");
        }
    };
    // Outside the class placeholders, the Rust name is left only in the
    // header comments, the C symbols and the `@rdname` page.
    let rust_named = |r: &str| {
        let rest = r
            .replace(crate::miniextendr_impl::CLASS_MEMBER_DEFAULT_PREFIX, "")
            .replace(QUIET, "<class>")
            .replace(".__MX_CLASS_REF_Foo__", "<class>");
        for line in rest.lines() {
            if line.starts_with("# ") || line.contains(".Call(") || line == "#' @rdname Foo" {
                continue;
            }
            // `Foo` as a name, not inside a word (`Footgun`).
            let named = line
                .match_indices("Foo")
                .any(|(at, _)| !line[at + 3..].starts_with(char::is_alphanumeric));
            assert!(!named, "Rust name in {line:?} of:\n{r}");
        }
    };

    let s4 = emit(ClassSystem::S4);
    has(
        &s4,
        &[
            format!("#' Static trait method Bar::make() for {QUIET}"),
            format!("#' @name {QUIET}_Bar_make"),
            "#' @rdname Foo".to_string(),
            format!("{QUIET}_Bar_make <- function() {{"),
            // An operator member is quoted as one symbol, placeholder and all.
            format!("`{QUIET}_Bar_[[` <- function() {{"),
            format!("#' @name {QUIET}_Bar_MAX"),
            format!("{QUIET}_Bar_MAX <- function() {{"),
            "# S4 trait methods for Foo implementing Bar".to_string(),
        ],
    );
    assert!(!s4.contains("Foo_Bar_"), "got:\n{s4}");
    rust_named(&s4);

    let s7 = emit(ClassSystem::S7);
    has(
        &s7,
        &[
            format!(".s7_class_{QUIET} <- .__MX_CLASS_REF_Foo__"),
            format!(
                "S7::`method<-`(s7_trait_Bar_dup, .s7_class_{QUIET}, value = function(x, ...) {{"
            ),
            format!("#' Fast-path shortcut for the `dup` S7 method on `{QUIET}`."),
            format!("#' @param .mx_self A `{QUIET}` object."),
            format!("#' @name {QUIET}_dup"),
            format!("{QUIET}_dup <- function(.mx_self, ...) {{"),
            format!("#' @name {QUIET}_Bar_make"),
            format!("{QUIET}_Bar_make <- function() {{"),
            format!("`{QUIET}_Bar_[[` <- function() {{"),
            format!("#' @name {QUIET}_Bar_MAX"),
            format!("{QUIET}_Bar_MAX <- function() {{"),
            "# S7 trait methods for Foo implementing Bar".to_string(),
        ],
    );
    rust_named(&s7);
}

/// An explicit `WrapAs*<Self>` in a trait method names the class through the
/// marker's system, not the impl's: an R6 trait method returning
/// `WrapAsS3<Self>` gets the quiet S3 form (#2265).
#[test]
fn trait_self_wrap_uses_the_markers_class_system() {
    let mut method = make_test_method("as_s3", true);
    method.sig = syn::parse_quote!(fn as_s3(&self) -> Self);
    method.return_wrap = Some(
        crate::return_wrap::resolve(&syn::parse_quote!(-> WrapAsS3<Self>), None)
            .unwrap()
            .0
            .unwrap(),
    );
    let r6 = generate_trait_r_wrapper(
        &format_ident!("Foo"),
        &format_ident!("Bar"),
        &[method],
        &[],
        opts(ClassSystem::R6, false, false, false),
    )
    .unwrap();
    assert!(
        r6.contains("structure(.val, class = \".__MX_CLASS_REF_OR_BARE_Foo__\")"),
        "got:\n{r6}"
    );
}
// endregion

/// Static-only S7 impls have no class mutation or instance dispatch setup.
/// Constants and statics obey the same visibility settings.
#[test]
fn s7_trait_static_visibility() {
    let consts = [TraitConst {
        ident: format_ident!("MAX"),
        ty: syn::parse_quote!(i32),
    }];
    for (internal, noexport) in [(false, false), (true, false), (false, true)] {
        let r = render_trait_r_wrapper(
            &format_ident!("Foo"),
            &format_ident!("Bar"),
            &[make_test_method("make", false)],
            &consts,
            opts(ClassSystem::S7, false, internal, noexport),
        )
        .unwrap();
        for name in ["make", "MAX"] {
            assert!(
                r.contains(&format!("Foo_Bar_{name} <- function() {{")),
                "{r}"
            );
            assert!(r.contains(&format!("# Bar::{name}\n")), "{r}");
            assert_eq!(
                r.contains(&format!("#' @name Foo_Bar_{name}\n")),
                !noexport,
                "{r}"
            );
        }
        let exports = if internal || noexport { 0 } else { 2 };
        assert_eq!(r.matches("#' @export").count(), exports, "{r}");
        assert_eq!(r.contains("#' @keywords internal"), internal, "{r}");
        for absent in ["attr(Foo", ".Foo__Bar", "new.env(", ".s7_class_"] {
            assert!(!r.contains(absent), "{r}");
        }
    }
}

/// A method-level `/// @rdname other` on a trait-impl method moves that
/// method's wrapper block onto the requested page on every class system, while
/// the S4/S7 generics and the type's shared page stay put (#1438). The S3
/// generic guard is documented under the method's own `value.Foo` name, so it
/// moves with the method (otherwise that alias lands on two pages).
#[test]
fn test_trait_method_rdname_override_all_systems() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let mut inst = make_test_method("value", true);
    inst.doc_tags = vec!["@rdname foo_value".to_string()];
    let mut stat = make_test_method("make", false);
    stat.doc_tags = vec!["@rdname foo_make".to_string()];
    let methods = vec![inst, stat];

    for class_system in [
        ClassSystem::Env,
        ClassSystem::R6,
        ClassSystem::S3,
        ClassSystem::S4,
        ClassSystem::S7,
    ] {
        let result = render_trait_r_wrapper(
            &type_ident,
            &trait_name,
            &methods,
            &[],
            opts(class_system, false, false, false),
        )
        .unwrap();

        // S7 registers the instance method by assignment with no roxygen of
        // its own (the generic block documents it on the type page); the
        // override lands on the per-class shortcut instead. S3 emits two
        // blocks (generic guard named `value.Foo` + method) and both move.
        // Every other system documents the method block directly.
        let expected_value = if matches!(class_system, ClassSystem::S3) {
            2
        } else {
            1
        };
        assert_eq!(
            result.matches("#' @rdname foo_value").count(),
            expected_value,
            "{class_system:?}: instance method page, got:\n{result}"
        );
        assert_eq!(
            result.matches("#' @rdname foo_make").count(),
            1,
            "{class_system:?}: static method page, got:\n{result}"
        );
        // Prose-less blocks that were split off need a structural @title;
        // static blocks already open with a prose line (implicit title).
        if !matches!(class_system, ClassSystem::S7) {
            assert!(
                result.contains("#' @title "),
                "{class_system:?}: split instance-method block needs a @title, got:\n{result}"
            );
        }
        if matches!(class_system, ClassSystem::S4 | ClassSystem::S7) {
            assert!(
                result.contains("#' @rdname Foo"),
                "{class_system:?}: the generic stays on the type page, got:\n{result}"
            );
        }
        if matches!(class_system, ClassSystem::S3) {
            // The guard block's alias is `value.Foo` — the method's own — so it
            // must not stay behind on the type page (duplicated alias across
            // two Rd files), and it drops its filler title on the split page.
            let guard = result
                .find("#' @name value.Foo")
                .unwrap_or_else(|| panic!("missing S3 guard block in:\n{result}"));
            let guard_rdname = result[guard..]
                .lines()
                .find_map(|l| l.strip_prefix("#' @rdname "))
                .unwrap_or_else(|| panic!("no @rdname after the guard in:\n{result}"));
            assert_eq!(
                guard_rdname, "foo_value",
                "S3 generic guard must follow the split method, got:\n{result}"
            );
            assert!(
                !result.contains("#' @title S3 generic for `value`"),
                "split S3 guard must not carry the filler title, got:\n{result}"
            );
            // The author's topic describes the method and documents `x` and
            // `...` itself (#1590).
            assert!(
                !result.contains("#' @param x ") && !result.contains("#' @param ... "),
                "split S3 blocks must leave `x` / `...` to the topic, got:\n{result}"
            );
            assert!(
                !result.contains("#' @description S3 generic for `value`"),
                "split S3 guard must not add a structural description, got:\n{result}"
            );
        }
        // Every block on an author topic sorts after the topic's own block
        // (#1590), and only those: one per `@rdname foo_*` line.
        assert_eq!(
            result
                .matches(&format!("#' {}", crate::roxygen::ORDER_AFTER_TOPIC_BLOCKS))
                .count(),
            expected_value + 1,
            "{class_system:?}: got:\n{result}"
        );
    }
}

/// The S7 trait shortcut documents each formal. On the type page an
/// undocumented one gets the `(undocumented)` filler; a method-level
/// `@rdname` sends the shortcut to a topic that documents its arguments, so
/// the filler is left out there (#1590). The method's own `@param` is kept.
#[test]
fn test_s7_trait_shortcut_param_filler_follows_method_page() {
    let type_ident = format_ident!("Foo");
    let trait_name = format_ident!("Bar");
    let mut method = make_test_method("step", true);
    method.sig = syn::parse_quote!(fn step(&self, by: i32, times: i32) -> i32);
    let by_doc = "@param by Step size.".to_string();
    method.doc_tags = vec![by_doc.clone()];
    let generate = |method: &TraitMethod| {
        render_trait_r_wrapper(
            &type_ident,
            &trait_name,
            std::slice::from_ref(method),
            &[],
            opts(ClassSystem::S7, false, false, false),
        )
        .unwrap()
    };

    // No method-level `@rdname`, or a redundant one naming the type page.
    for rdname in [None, Some("Foo")] {
        method.doc_tags = std::iter::once(by_doc.clone())
            .chain(rdname.map(|topic| format!("@rdname {topic}")))
            .collect();
        let type_page = generate(&method);
        assert!(
            type_page.contains("#' @param times (undocumented)"),
            "{rdname:?}: got:\n{type_page}"
        );
    }

    method.doc_tags = vec![by_doc.clone(), "@rdname foo_steps".to_string()];
    let split = generate(&method);
    assert!(!split.contains("#' @param times "), "got:\n{split}");
    // The structural `.mx_self` / `...` lines are left to the topic too (#1590).
    assert!(!split.contains("#' @param .mx_self "), "got:\n{split}");
    assert!(!split.contains("#' @param ... "), "got:\n{split}");
    assert_eq!(
        split.matches("#' @param by Step size.").count(),
        1,
        "got:\n{split}"
    );
}

#[test]
fn explicit_cross_class_returns_work_in_every_trait_wrapper_generator() {
    for system in [
        ClassSystem::Env,
        ClassSystem::R6,
        ClassSystem::S3,
        ClassSystem::S4,
        ClassSystem::S7,
        ClassSystem::Vctrs,
    ] {
        let mut instance = make_test_method("build", true);
        instance.return_wrap =
            crate::return_wrap::resolve(&syn::parse_quote!(-> WrapAsR6<Board>), None)
                .unwrap()
                .0;
        let mut factory = make_test_method("create", false);
        factory.return_wrap = instance.return_wrap.clone();
        let wrapper = render_trait_r_wrapper(
            &format_ident!("Factory"),
            &format_ident!("Builder"),
            &[instance, factory],
            &[],
            opts(system, false, false, false),
        )
        .unwrap();
        assert!(
            wrapper.matches("Board$new(.ptr = .val)").count() >= 2,
            "{system:?}: {wrapper}"
        );
    }
}

#[test]
fn s3_operator_names_are_quoted_in_trait_wrappers() {
    for (generic, receiver) in [
        ("[", "x"),
        ("[[", "x"),
        ("$", "x"),
        ("==", "e1"),
        ("+", "e1"),
        ("%custom%", "x"),
    ] {
        let mut method = make_test_method("operator", true);
        method.r_name = Some(generic.to_string());
        let wrapper = render_trait_r_wrapper(
            &format_ident!("Foo"),
            &format_ident!("Operators"),
            &[method],
            &[],
            opts(ClassSystem::S3, false, false, false),
        )
        .unwrap();
        assert!(
            wrapper.contains(&format!("`{generic}.Foo` <- function({receiver}, ...)")),
            "{wrapper}"
        );
        assert!(
            wrapper.contains(&format!(
                "`{generic}` <- function({receiver}, ...) UseMethod(\"{generic}\")"
            )),
            "{wrapper}"
        );
        assert!(
            wrapper.contains(&format!(
                "S7::`method<-`(`{generic}`, S7::new_S3_class(\"Foo\"), value = `{generic}.Foo`)"
            )),
            "{wrapper}"
        );
    }
}

// region: author page tags on trait-impl methods (#1590)

/// Generate one class system's trait wrapper for `methods` on `Foo: Bar`.
fn page_tag_wrapper(class_system: ClassSystem, methods: &[TraitMethod]) -> syn::Result<String> {
    render_trait_r_wrapper(
        &format_ident!("Foo"),
        &format_ident!("Bar"),
        methods,
        &[],
        opts(class_system, false, false, false),
    )
}

/// The roxygen block (the `#'` lines) directly above the first line of `r`
/// that starts with `anchor`.
fn block_above<'a>(r: &'a str, anchor: &str) -> Vec<&'a str> {
    let lines: Vec<&str> = r.lines().collect();
    let at = lines
        .iter()
        .position(|l| l.starts_with(anchor))
        .unwrap_or_else(|| panic!("no line starting with {anchor:?} in:\n{r}"));
    let start = lines[..at]
        .iter()
        .rposition(|l| !l.starts_with("#'"))
        .map_or(0, |i| i + 1);
    lines[start..at].to_vec()
}

/// A method-level `@describeIn` lists the method's own block in the
/// destination's "Functions" section wherever that block documents an R
/// function or method: S3 / vctrs instance methods (`generic.Foo`), S4
/// instance methods (`setMethod()`), S4 and S7 statics (`Foo_Bar_make`) and the S7
/// shortcut (`Foo_value`). The block then carries the author's (wrapped) tag
/// but no generated `@name` / `@rdname` / structural title, which roxygen2
/// rejects next to it, sorts after the topic's block, and leaves `x` / `...`
/// / `self` to the topic.
#[test]
fn test_trait_method_describe_in_routes_own_block() {
    let describe_in = "@describeIn family Value of a\nfoo.".to_string();
    let mut inst = make_test_method("value", true);
    inst.doc_tags = vec![describe_in.clone()];
    let mut stat = make_test_method("make", false);
    stat.doc_tags = vec![describe_in.clone()];
    let order = format!("#' {}", crate::roxygen::ORDER_AFTER_TOPIC_BLOCKS);

    // (class system, methods, anchor line of each method's own block)
    let cases: Vec<(ClassSystem, Vec<TraitMethod>, Vec<&str>)> = vec![
        (ClassSystem::S3, vec![inst.clone()], vec!["value.Foo <- "]),
        (
            ClassSystem::Vctrs,
            vec![inst.clone()],
            vec!["value.Foo <- "],
        ),
        (
            ClassSystem::S4,
            vec![inst.clone(), stat.clone()],
            vec![
                "methods::setMethod(\"s4_trait_Bar_value\"",
                "Foo_Bar_make <- ",
            ],
        ),
        (
            ClassSystem::S7,
            vec![inst, stat],
            vec!["Foo_value <- ", "Foo_Bar_make <- "],
        ),
    ];
    for (class_system, methods, anchors) in cases {
        let r = page_tag_wrapper(class_system, &methods).unwrap();
        for anchor in anchors {
            let block = block_above(&r, anchor);
            let at = block
                .iter()
                .position(|l| *l == "#' @describeIn family Value of a")
                .unwrap_or_else(|| panic!("{class_system:?} {anchor}: no @describeIn in:\n{r}"));
            assert_eq!(
                block[at + 1],
                "#' foo.",
                "{class_system:?}: wrapped tag, got:\n{r}"
            );
            for tag in ["#' @name ", "#' @rdname ", "#' @title ", "#' @param "] {
                assert!(
                    !block.iter().any(|l| l.starts_with(tag)),
                    "{class_system:?} {anchor}: `{tag}` next to @describeIn, got:\n{r}"
                );
            }
            assert!(
                block.contains(&order.as_str()),
                "{class_system:?}: got:\n{r}"
            );
            // No prose of the block's own (an intro line or the S7 advisory's
            // description) that would join the destination's description or
            // title it.
            let prose = block
                .iter()
                .filter(|l| !l.starts_with("#' @") && **l != "#' foo.")
                .count();
            // S7 keeps the advisory's first line: the block's title, inert on
            // the destination (the topic's block comes first).
            let expected_prose = usize::from(anchor == "Foo_value <- ");
            assert_eq!(prose, expected_prose, "{class_system:?}: got:\n{r}");
        }
        if matches!(class_system, ClassSystem::S3 | ClassSystem::Vctrs) {
            // The generic block is named after the S3 method (`value.Foo`, its
            // alias), so it follows the method onto the destination page.
            let generic = block_above(&r, "if (!base::exists(\"value\"");
            assert!(generic.contains(&"#' @rdname family"), "got:\n{r}");
            assert!(generic.contains(&order.as_str()), "got:\n{r}");
            assert!(
                !generic
                    .iter()
                    .any(|l| l.starts_with("#' @title ") || l.starts_with("#' @param ")),
                "got:\n{r}"
            );
            assert!(!r.contains("S3 generic for `value`"), "got:\n{r}");
        }
        if matches!(class_system, ClassSystem::S4 | ClassSystem::S7) {
            // The S4 / S7 generic stays on the type page.
            assert!(r.contains("#' @rdname Foo"), "{class_system:?}: got:\n{r}");
        }
    }
}

/// Where the method's own block is a `Type$Trait$method` namespace member
/// (Env, R6, S3 and vctrs statics, and Env / R6 instance methods), or an S7
/// instance method has no shortcut, roxygen2 has no object to list, so
/// `@describeIn` is a compile error naming `@rdname`.
#[test]
fn test_trait_method_describe_in_rejected_without_listable_object() {
    let with_describe_in = |mut method: TraitMethod| {
        method.doc_tags = vec!["@describeIn family A method.".to_string()];
        method
    };
    let inst = with_describe_in(make_test_method("value", true));
    let stat = with_describe_in(make_test_method("make", false));
    let mut no_shortcut = inst.clone();
    no_shortcut.no_shortcut = true;
    let cases = [
        (
            ClassSystem::Env,
            &inst,
            "Env trait instance method `value`:",
        ),
        (ClassSystem::Env, &stat, "Env trait static method `make`:"),
        (ClassSystem::R6, &inst, "R6 trait instance method `value`:"),
        (ClassSystem::R6, &stat, "R6 trait static method `make`:"),
        (ClassSystem::S3, &stat, "S3 trait static method `make`:"),
        (
            ClassSystem::Vctrs,
            &stat,
            "vctrs trait static method `make`:",
        ),
        (
            ClassSystem::S7,
            &no_shortcut,
            "S7 trait instance method `value` without a fast-path shortcut:",
        ),
    ];
    for (class_system, method, kind) in cases {
        let err = page_tag_wrapper(class_system, std::slice::from_ref(method))
            .expect_err(&format!("{class_system:?}: {kind} must be rejected"))
            .to_string();
        assert!(
            err.contains(&format!("`@describeIn` is not supported on the {kind}")),
            "{class_system:?}: got {err}"
        );
        assert!(err.contains("Use `@rdname <topic>`"), "got {err}");
    }
    // Every rejected method is reported at once.
    let err = page_tag_wrapper(ClassSystem::Env, &[inst.clone(), stat.clone()]).unwrap_err();
    assert_eq!(err.into_iter().count(), 2);
    // `@rdname` stays available everywhere.
    let mut rdname = make_test_method("make", false);
    rdname.doc_tags = vec!["@rdname family".to_string()];
    for class_system in [
        ClassSystem::Env,
        ClassSystem::R6,
        ClassSystem::S3,
        ClassSystem::S4,
        ClassSystem::S7,
        ClassSystem::Vctrs,
    ] {
        page_tag_wrapper(class_system, std::slice::from_ref(&rdname)).unwrap();
    }
}

/// The author's `@name`, `@order` and parameter-inheritance tags reach the
/// method's own block: `@name` replaces the generated topic name, an author
/// `@order` replaces `@order NaN`, and `@inheritParams` / `@inherit` /
/// `@inheritDotParams` are forwarded verbatim (roxygen2 fills the arguments
/// the page leaves undocumented). The prose reaches the blocks without
/// `\usage` (the Env and S3 namespace statics) and no other block.
#[test]
fn test_trait_method_forwards_author_page_tags() {
    let mut method = make_test_method("make", false);
    method.doc_tags = vec![
        "@description Kept on namespace members.".to_string(),
        "@name foo_make".to_string(),
        "@rdname family".to_string(),
        "@order 2".to_string(),
        "@inheritParams family".to_string(),
        "@inherit other return".to_string(),
        "@inheritDotParams base::paste".to_string(),
    ];
    for (class_system, generated_name) in [
        (ClassSystem::Env, "Foo$Bar$make"),
        (ClassSystem::R6, "Foo$Bar$make"),
        (ClassSystem::S3, "Foo$Bar$make"),
        (ClassSystem::S4, "Foo_Bar_make"),
        (ClassSystem::S7, "Foo_Bar_make"),
    ] {
        let r = page_tag_wrapper(class_system, std::slice::from_ref(&method)).unwrap();
        for tag in &method.doc_tags[1..] {
            assert_eq!(
                r.matches(&format!("#' {tag}\n")).count(),
                1,
                "{class_system:?}: `{tag}` once, got:\n{r}"
            );
        }
        assert!(
            !r.contains(&format!("#' @name {generated_name}\n")),
            "got:\n{r}"
        );
        let prose = usize::from(matches!(class_system, ClassSystem::Env | ClassSystem::S3));
        assert_eq!(
            r.matches("#' @description Kept on namespace members.\n")
                .count(),
            prose,
            "{class_system:?}: got:\n{r}"
        );
        assert!(
            !r.contains(crate::roxygen::ORDER_AFTER_TOPIC_BLOCKS),
            "{class_system:?}: the author's @order wins, got:\n{r}"
        );
    }
}

/// On the type page an S7 shortcut documents each formal with a filler; a
/// method that inherits its arguments gets no `(undocumented)` filler (it
/// would block the inheritance) but keeps the structural `self` / `...`
/// lines, since it stays on the type page (#1590).
#[test]
fn test_s7_trait_shortcut_inherit_params_drops_fillers_only() {
    let mut method = make_test_method("step", true);
    method.sig = syn::parse_quote!(fn step(&self, by: i32) -> i32);
    method.doc_tags = vec!["@inheritParams family".to_string()];
    let r = page_tag_wrapper(ClassSystem::S7, &[method]).unwrap();
    let block = block_above(&r, "Foo_step <- ");
    assert!(!r.contains("#' @param by "), "got:\n{r}");
    assert!(
        block.contains(&"#' @param .mx_self A `Foo` object."),
        "got:\n{r}"
    );
    assert!(
        block.iter().any(|l| l.starts_with("#' @param ... ")),
        "got:\n{r}"
    );
    assert!(block.contains(&"#' @inheritParams family"), "got:\n{r}");
    assert!(block.contains(&"#' @rdname Foo"), "got:\n{r}");
    assert!(
        !r.contains(crate::roxygen::ORDER_AFTER_TOPIC_BLOCKS),
        "the type page is no author topic, got:\n{r}"
    );
}

/// A wrapped `@param` keeps its continuation line inside the roxygen block on
/// every block that carries the method's parameters (a bare continuation
/// line would be R code).
#[test]
fn test_trait_method_wrapped_param_stays_in_roxygen() {
    let mut method = make_test_method("add", true);
    method.sig = syn::parse_quote!(fn add(&mut self, n: i32) -> i32);
    method.doc_tags = vec!["@param n Amount\nto add.".to_string()];
    for (class_system, blocks) in [
        (ClassSystem::S3, 1),
        (ClassSystem::Vctrs, 1),
        (ClassSystem::S4, 2),
        (ClassSystem::S7, 1),
    ] {
        let r = page_tag_wrapper(class_system, std::slice::from_ref(&method)).unwrap();
        assert_eq!(
            r.matches("#' @param n Amount\n#' to add.\n").count(),
            blocks,
            "{class_system:?}: got:\n{r}"
        );
        assert!(
            !r.lines().any(|l| l == "to add."),
            "{class_system:?}: got:\n{r}"
        );
    }
    // Env: the wrapped `@param` is a `\describe{}` item.
    let r = page_tag_wrapper(ClassSystem::Env, &[method]).unwrap();
    assert_eq!(
        r.matches("#'   \\item{\\code{n}}{Amount\n#' to add.}\n")
            .count(),
        1,
        "got:\n{r}"
    );
    assert!(!r.lines().any(|l| l == "to add.}"), "got:\n{r}");
}

// endregion

// region: R formal names

/// Dispatching class systems name a trait instance method's receiver `x`, and the
/// S7 fast-path shortcut uses `.mx_self`, leaving user `self` free. A parameter
/// named `x` still conflicts with the generic receiver. R6
/// trait methods live outside the class, so `self` / `private` stay free.
#[test]
fn trait_method_formals_reject_the_receiver() {
    let wrapper = |class_system: ClassSystem, method: TraitMethod| {
        render_trait_r_wrapper(
            &format_ident!("Foo"),
            &format_ident!("Bar"),
            &[method],
            &[],
            opts(class_system, false, false, false),
        )
    };
    let with_sig = |has_self: bool, sig: syn::Signature| {
        let mut method = make_test_method("m", has_self);
        method.sig = sig;
        method
    };
    for (class_system, system) in [
        (ClassSystem::S3, "S3"),
        (ClassSystem::S4, "S4"),
        (ClassSystem::S7, "S7"),
        (ClassSystem::Vctrs, "vctrs"),
    ] {
        let msg = wrapper(
            class_system,
            with_sig(true, syn::parse_quote!(fn m(&self, _x: i32) -> i32)),
        )
        .expect_err("receiver")
        .to_string();
        assert!(
            msg.contains(&format!(
                "parameter `_x` becomes the R argument `x`, which is the receiver of the \
                 generated {system} trait method"
            )),
            "{class_system:?}: {msg}"
        );
        // Static methods are plain functions.
        wrapper(
            class_system,
            with_sig(false, syn::parse_quote!(fn m(x: i32, _self: i32) -> i32)),
        )
        .unwrap_or_else(|e| panic!("{class_system:?}: {e}"));
        let msg = wrapper(
            class_system,
            with_sig(false, syn::parse_quote!(fn m(_while: i32) -> i32)),
        )
        .expect_err("reserved word")
        .to_string();
        assert!(msg.contains("which is an R reserved word"), "{msg}");
    }
    for system in [ClassSystem::Env, ClassSystem::R6] {
        let code = wrapper(
            system,
            with_sig(
                true,
                syn::parse_quote!(fn m(&self, x: i32, _self: i32, _private: i32) -> i32),
            ),
        )
        .expect("dotted receiver cannot collide with Rust arguments");
        assert!(
            code.contains("function(.mx_self, x, self, private)"),
            "{code}"
        );
        assert!(code.contains(", x, self, private)"), "{code}");
    }

    let shortcut = with_sig(true, syn::parse_quote!(fn m(&self, _self: i32) -> i32));
    let code = wrapper(ClassSystem::S7, shortcut.clone()).expect("shortcut receiver is dotted");
    assert!(
        code.contains("Foo_m <- function(.mx_self, self, ...)"),
        "{code}"
    );
    assert!(code.contains(".mx_self@.ptr, self)"), "{code}");
    wrapper(
        ClassSystem::S7,
        TraitMethod {
            no_shortcut: true,
            ..shortcut.clone()
        },
    )
    .expect("no shortcut, no `self` receiver");
    wrapper(ClassSystem::S3, shortcut).expect("`self` is free outside S7");
}

// endregion

// region: impl-level `no_preconditions` / `preconditions` on trait impls

/// A trait impl with one type-guarded parameter (`k`) and one `no_na`
/// parameter (`d`), expanded under the impl options `attrs`; returns the
/// expansion's token text, which carries the R wrapper. The method spells
/// `no_coerce`, so its type guard reads `K_TYPE_GUARD` under the
/// `coerce-default` feature too.
fn scale_impl_expansion(attrs: proc_macro2::TokenStream) -> String {
    let impl_attrs: ImplAttrs = syn::parse2(attrs).unwrap();
    let impl_item: syn::ItemImpl = syn::parse_quote! {
        impl Scale for Meter {
            #[miniextendr(no_na(d), no_coerce)]
            fn scaled(&self, k: f64, d: f64) -> f64 { unimplemented!() }
        }
    };
    super::vtable::generate_vtable_static(
        &impl_item,
        &syn::parse_quote!(Scale),
        &syn::parse_quote!(Meter),
        &impl_attrs,
        &syn::parse_quote!(abi Scale false "test-only-wrapper-tag" {}),
        &[],
        &[],
    )
    .to_string()
}

const K_TYPE_GUARD: &str = "if (!is.double(k))";
const D_NO_NA_GUARD: &str = "if (!isTRUE(!anyNA(d)))";

#[test]
fn trait_impl_call_none_reaches_all_class_systems() {
    for system in ["env", "s3", "s4", "s7", "r6", "vctrs"] {
        let system = format_ident!("{system}");
        let out = scale_impl_expansion(quote::quote!(#system, call = none));
        for expected in [
            ".call = FALSE",
            ".miniextendr_value(.val, NULL)",
            r#"must not be NA", NULL)"#,
        ] {
            assert!(out.contains(expected), "{system}: {expected}: {out}");
        }
        assert!(!out.contains(".call = sys.call()"), "{out}");
    }
}

#[test]
fn trait_method_rejects_standalone_call_values() {
    let methods: syn::ItemImpl = syn::parse_quote! {
        impl Scale for Meter {
            #[miniextendr(call = wrapper)]
            fn scaled(&self, k: f64) -> f64 { k }
        }
    };
    let out = trait_impl_expansion(quote::quote!(s3), methods);
    assert!(
        out.contains("compile_error") && out.contains("call = none"),
        "{out}"
    );
}

#[test]
fn trait_method_call_none_applies_to_its_own_dots_checks_and_statics() {
    let methods: syn::ItemImpl = syn::parse_quote! {
        impl Scale for Meter {
            #[miniextendr(call = none, dots = empty)]
            fn scaled(&self, k: f64) -> f64 { unimplemented!() }
            #[miniextendr(call = none)]
            fn zero() -> f64 { 0.0 }
            fn read(&self) -> f64 { unimplemented!() }
        }
    };
    let out = trait_impl_expansion(quote::quote!(s3), methods);
    assert!(out.contains("call = NULL)"), "{out}");
    assert_eq!(out.matches(".call = FALSE").count(), 2, "{out}");
    assert!(out.contains(".call = environment()"), "{out}");
}

/// `no_preconditions` on a trait impl drops the type guards in every class
/// system, as on an inherent impl, and keeps the `no_na` check. The bare
/// `preconditions` keeps both.
#[test]
fn trait_impl_no_preconditions_drops_type_guards() {
    for cs in ["env", "s3", "s4", "s7", "r6", "vctrs"] {
        let cs = format_ident!("{cs}");
        let unchecked = scale_impl_expansion(quote::quote!(#cs, no_preconditions));
        assert!(!unchecked.contains(K_TYPE_GUARD), "{cs}: {unchecked}");
        assert!(unchecked.contains(D_NO_NA_GUARD), "{cs}: {unchecked}");
        let checked = scale_impl_expansion(quote::quote!(#cs, preconditions));
        assert!(checked.contains(K_TYPE_GUARD), "{cs}: {checked}");
        assert!(checked.contains(D_NO_NA_GUARD), "{cs}: {checked}");
    }
}

/// Under the `no-preconditions-default` feature a bare trait impl drops the
/// type guards and the bare `preconditions` restores them, as on an
/// inherent impl.
///
/// Run with: `cargo test -p miniextendr-macros --features no-preconditions-default`
#[cfg(feature = "no-preconditions-default")]
#[test]
fn no_preconditions_default_trait_impl_follows_the_feature() {
    let unchecked = scale_impl_expansion(quote::quote!(r6));
    assert!(!unchecked.contains(K_TYPE_GUARD), "{unchecked}");
    assert!(unchecked.contains(D_NO_NA_GUARD), "{unchecked}");
    let checked = scale_impl_expansion(quote::quote!(r6, preconditions));
    assert!(checked.contains(K_TYPE_GUARD), "{checked}");
}

/// A trait impl's methods under the impl options `attrs`, with the given
/// method bodies; returns the expansion's token text.
fn trait_impl_expansion(attrs: proc_macro2::TokenStream, impl_item: syn::ItemImpl) -> String {
    let impl_attrs: ImplAttrs = syn::parse2(attrs).unwrap();
    super::vtable::generate_vtable_static(
        &impl_item,
        &syn::parse_quote!(Scale),
        &syn::parse_quote!(Meter),
        &impl_attrs,
        &syn::parse_quote!(abi Scale false "test-only-wrapper-tag" {}),
        &[],
        &[],
    )
    .to_string()
}

/// A method with an `r_name` (the adapter traits' `r_clone`, `r_from_str`,
/// #2020) is called by its Rust name, and the messages R sees name it by its
/// R name: the `None` error (an `Option<()>` step's) and the receiver type
/// check. An `Option<Self>` lookup's `None` is `NULL`, not an error.
#[test]
fn trait_method_messages_use_the_r_name() {
    let impl_item: syn::ItemImpl = syn::parse_quote! {
        impl Scale for Meter {
            #[miniextendr(r_name = "parse")]
            fn r_parse(s: &str) -> Option<Self> { unimplemented!() }
            #[miniextendr(r_name = "clone")]
            fn r_clone(&self) -> Option<Self> { unimplemented!() }
            #[miniextendr(r_name = "check")]
            fn r_check(&self) -> Option<()> { unimplemented!() }
        }
    };
    let out = trait_impl_expansion(quote::quote!(env), impl_item);
    assert!(out.contains("< Meter as Scale > :: r_parse ("), "{out}");
    assert!(out.contains("< Meter as Scale > :: r_clone ("), "{out}");
    assert!(out.contains("< Meter as Scale > :: r_check ("), "{out}");
    assert!(out.contains("\"`check()` returned no value\""), "{out}");
    assert!(!out.contains("`parse()` returned no value"), "{out}");
    assert!(!out.contains("`clone()` returned no value"), "{out}");
    assert!(out.contains("\"Scale::clone()\""), "{out}");
    assert!(!out.contains("r_parse()"), "{out}");
    assert!(!out.contains("r_clone()"), "{out}");
    assert!(!out.contains("r_check()"), "{out}");
}

/// A trait method's bare `preconditions` / `no_preconditions` and its
/// `preconditions(p)` / `no_preconditions(p)` lists come before the impl
/// block's (#1017, #1566). The methods spell `no_coerce`, so a kept check is
/// `is.double(..)` under the `coerce-default` feature too.
#[test]
fn trait_method_preconditions_override_the_impl() {
    let methods: syn::ItemImpl = syn::parse_quote! {
        impl Scale for Meter {
            #[miniextendr(preconditions(k), no_coerce)]
            fn scaled(&self, k: f64, d: f64) -> f64 { unimplemented!() }
            #[miniextendr(preconditions, no_coerce)]
            fn kept(&self, a: f64) -> f64 { unimplemented!() }
        }
    };
    let out = trait_impl_expansion(quote::quote!(r6, no_preconditions), methods);
    assert!(out.contains("is.double(k)"), "{out}");
    assert!(!out.contains("is.double(d)"), "{out}");
    assert!(out.contains("is.double(a)"), "{out}");

    let methods: syn::ItemImpl = syn::parse_quote! {
        impl Scale for Meter {
            #[miniextendr(no_preconditions(k), no_coerce)]
            fn scaled(&self, k: f64, d: f64) -> f64 { unimplemented!() }
            #[miniextendr(no_preconditions, no_coerce)]
            fn dropped(&self, a: f64) -> f64 { unimplemented!() }
        }
    };
    let out = trait_impl_expansion(quote::quote!(s3, preconditions), methods);
    assert!(!out.contains("is.double(k)"), "{out}");
    assert!(out.contains("is.double(d)"), "{out}");
    assert!(!out.contains("is.double(a)"), "{out}");
}

/// A trait method's R formals are the trait declaration's parameter names:
/// `r_name(...)` on a trait impl method is refused (#1842).
#[test]
fn trait_impl_method_refuses_formal() {
    let impl_item: syn::ItemImpl = syn::parse_quote! {
        impl Scale for Meter {
            #[miniextendr(r_name(k = "k.factor"))]
            fn scaled(&self, k: f64) -> f64 { unimplemented!() }
        }
    };
    let err = super::vtable::extract_methods(&impl_item, crate::roxygen::RdPage::Rendered, &[])
        .expect_err("rejected")
        .to_string();
    assert_eq!(err, crate::miniextendr_fn::TRAIT_FORMAL_UNSUPPORTED);
}

/// A `no_preconditions(p)` entry naming no parameter is the ordinary
/// unknown-parameter error.
#[test]
fn trait_method_preconditions_list_names_a_parameter() {
    let impl_item: syn::ItemImpl = syn::parse_quote! {
        impl Scale for Meter {
            #[miniextendr(no_preconditions(kk))]
            fn scaled(&self, k: f64) -> f64 { unimplemented!() }
        }
    };
    let err = super::vtable::extract_methods(&impl_item, crate::roxygen::RdPage::Rendered, &[])
        .expect_err("rejected")
        .to_string();
    assert!(
        err.contains("(no_)preconditions references non-existent parameter `kk`"),
        "{err}"
    );
}

/// An empty-body impl passes the same call and argument policies through
/// the trait's metadata macro as a populated impl.
#[test]
fn tpie_carries_method_policies() {
    let invocation = generate_tpie_invocation(
        &syn::parse_quote!(miniextendr_api::adapter_traits::RFromStr),
        &syn::parse_quote!(Meter),
        &syn::parse_quote!(r6, no_preconditions, call = none),
        false,
    )
    .to_string();
    assert!(
        invocation.contains("r6 , false , false , false , true , true)"),
        "{invocation}"
    );

    let input: TpieInput = syn::parse_quote! {
        concrete_type = Meter;
        trait_path = miniextendr_api::adapter_traits::RFromStr;
        class_system = r6;
        no_rd = false;
        internal = false;
        noexport = false;
        no_preconditions = true;
        no_call = true;
        abi RFromStr false "test-only-tpie-tag" {}
        method { r_name = "from_str"; fn r_from_str(s: &str) -> Option<Self>; }
    };
    assert!(input.no_preconditions);
    assert!(input.no_call);
}

// endregion

// region: a trait impl without a page keeps no links (#1818)

/// An S3 trait impl whose method `@param` links the private Rust helper
/// `takes_scope`, plus `extra` doc lines on the impl block; returns the
/// expansion's token text. S3 keeps the `@param` lines of an impl without a
/// page (`@noRd`, or a plain `noexport`) next to its `@method` registration.
fn linked_trait_impl_expansion(attrs: proc_macro2::TokenStream, extra: &[&str]) -> String {
    let mut impl_item: syn::ItemImpl = syn::parse_quote! {
        impl Scale for Meter {
            /// @param k The factor, see [`takes_scope`].
            fn scaled(&self, k: f64) -> f64 { unimplemented!() }
        }
    };
    impl_item
        .attrs
        .extend(extra.iter().map(|line| syn::parse_quote!(#[doc = #line])));
    trait_impl_expansion(attrs, impl_item)
}

#[test]
fn trait_impl_without_a_page_keeps_no_links() {
    for (attrs, extra) in [
        (quote::quote!(s3, noexport), &[][..]),
        (quote::quote!(s3), &[" @noRd"][..]),
    ] {
        // The re-emitted Rust impl keeps its doc attribute as written; only
        // the `#'` line of the R wrapper changes.
        let out = linked_trait_impl_expansion(attrs.clone(), extra);
        assert!(
            out.contains("#' @param k The factor, see `takes_scope`."),
            "{attrs}: {out}"
        );
        assert!(
            !out.contains("#' @param k The factor, see [`takes_scope`]."),
            "{attrs}: {out}"
        );
    }
    let out = linked_trait_impl_expansion(quote::quote!(s3), &[]);
    assert!(
        out.contains("#' @param k The factor, see [`takes_scope`]."),
        "{out}"
    );
}

#[test]
fn suppressed_trait_methods_keep_no_links() {
    let impl_item: syn::ItemImpl = syn::parse_quote! {
        impl Scale for Meter {
            /// Scaled, see [`takes_scope`].
            ///
            /// @return The value, see [other_fn()].
            fn scaled(&self, k: f64) -> f64 { unimplemented!() }
        }
    };
    let methods =
        super::vtable::extract_methods(&impl_item, crate::roxygen::RdPage::Suppressed, &[])
            .unwrap();
    assert_eq!(
        methods[0].doc_tags,
        [
            "@description Scaled, see `takes_scope`.",
            "@return The value, see other_fn().",
        ]
    );
}

// endregion

#[test]
fn trait_s3_method_on_package_qualified_generic() {
    // #2154: `pkg::generic` names the method after the bare generic and
    // registers it lazily; no S7 registration, since `pkg` may be absent.
    let source: syn::ItemImpl = syn::parse_quote! {
        impl Reconstruct for Foo {
            #[miniextendr(s3(generic = "dplyr::dplyr_reconstruct"))]
            fn reconstruct(&self, template: SEXP) -> SEXP { unimplemented!() }
        }
    };
    let methods =
        super::vtable::extract_methods(&source, crate::roxygen::RdPage::Rendered, &[]).unwrap();
    let s3 = render_trait_r_wrapper(
        &format_ident!("Foo"),
        &format_ident!("Reconstruct"),
        &methods,
        &[],
        opts(ClassSystem::S3, false, false, false),
    )
    .unwrap();
    assert!(
        s3.contains("dplyr_reconstruct.Foo <- function(x, template, ...)"),
        "{s3}"
    );
    assert!(s3.contains("#' @method dplyr_reconstruct Foo"), "{s3}");
    assert!(
        s3.contains("#' @exportS3Method dplyr::dplyr_reconstruct Foo"),
        "{s3}"
    );
    assert!(!s3.contains("#' @export\n"), "{s3}");
    assert!(!s3.contains("UseMethod("), "{s3}");
    assert!(!s3.contains("S7_generic"), "{s3}");
}

#[test]
fn trait_s3_s4_methods_match_existing_generic_formals() {
    let source: syn::ItemImpl = syn::parse_quote! {
        impl Operations for Foo {
            #[miniextendr(s3(generic = "predict", receiver = "object"))]
            fn predict_value(&self, x: i32) -> i32 { x }
            #[miniextendr(s4(generic = "show", receiver = "object", no_dots))]
            fn show_value(&self) {}
        }
    };
    let methods =
        super::vtable::extract_methods(&source, crate::roxygen::RdPage::Rendered, &[]).unwrap();
    let generate = |method: TraitMethod, system| {
        render_trait_r_wrapper(
            &format_ident!("Foo"),
            &format_ident!("Operations"),
            &[method],
            &[],
            opts(system, false, false, false),
        )
        .unwrap()
    };
    let s3 = generate(methods[0].clone(), ClassSystem::S3);
    assert!(
        s3.contains("predict.Foo <- function(object, x, ...)"),
        "{s3}"
    );
    assert!(s3.contains(", object, x)"), "{s3}");
    assert!(s3.contains("#' @method predict Foo"), "{s3}");
    assert!(s3.contains("#' @param object An object"), "{s3}");
    assert!(!s3.contains("UseMethod("), "{s3}");
    assert!(!s3.contains("#' @export predict\n"), "{s3}");

    let s4 = generate(methods[1].clone(), ClassSystem::S4);
    assert!(
        s4.contains("methods::setMethod(\"show\", c(object = \"Foo\"), function(object)"),
        "{s4}"
    );
    assert!(s4.contains(".ptr <- object@ptr"), "{s4}");
    assert!(s4.contains("\n  object\n})"), "{s4}");
    assert!(
        s4.contains(
            "if (!exists(\"show\", mode = \"function\") && !(methods::isGeneric(\"show\") && \
             methods::getGeneric(\"show\")@package != environmentName(topenv(environment())))) \
             methods::setGeneric(\"show\", function(object, ...) standardGeneric(\"show\"))"
        ),
        "{s4}"
    );
    assert!(!s4.contains("#' @export\n"), "{s4}");
    assert!(!s4.contains("#' @param ..."), "{s4}");

    let mut explicit_dots = methods[0].clone();
    explicit_dots.sig = syn::parse_quote!(fn predict_value(&self, _dots: &Dots) -> i32);
    let with_dots = generate(explicit_dots.clone(), ClassSystem::S3);
    assert!(with_dots.contains("function(object, ...)"), "{with_dots}");
    assert!(!with_dots.contains("..., ..."), "{with_dots}");
    explicit_dots.no_dispatch_dots = true;
    let no_added_dots = generate(explicit_dots, ClassSystem::S3);
    assert!(
        no_added_dots.contains("function(object, ...)"),
        "{no_added_dots}"
    );
}

/// A trait method on one of R's own generics takes that generic's first formal
/// as its receiver, as an inherent method does (#1677).
#[test]
fn trait_methods_on_r_generics_take_their_receiver() {
    let source: syn::ItemImpl = syn::parse_quote! {
        impl Operations for Foo {
            fn summary(&self) -> i32 { 1 }
            #[miniextendr(s4(generic = "show", no_dots))]
            fn show_value(&self) {}
            fn update(&self, object: i32) -> i32 { object }
        }
    };
    let methods =
        super::vtable::extract_methods(&source, crate::roxygen::RdPage::Rendered, &[]).unwrap();
    let generate = |method: &TraitMethod, system| {
        render_trait_r_wrapper(
            &format_ident!("Foo"),
            &format_ident!("Operations"),
            std::slice::from_ref(method),
            &[],
            opts(system, false, false, false),
        )
    };
    let s3 = generate(&methods[0], ClassSystem::S3).unwrap();
    for text in [
        "  summary <- function(object, ...) UseMethod(\"summary\")\n",
        "#' @param object An object\n",
        "summary.Foo <- function(object, ...) {",
        ".call = environment(), object)",
    ] {
        assert!(s3.contains(text), "no `{text}` in:\n{s3}");
    }
    let s4 = generate(&methods[1], ClassSystem::S4).unwrap();
    for text in [
        "methods::setMethod(\"show\", \"Foo\", function(object) {",
        ".ptr <- object@ptr",
    ] {
        assert!(s4.contains(text), "no `{text}` in:\n{s4}");
    }
    // S4 and S7 trait generics are the package's own.
    for system in [ClassSystem::S4, ClassSystem::S7] {
        generate(&methods[2], system).unwrap();
    }
    let error = generate(&methods[2], ClassSystem::S3)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("R argument `object`, which is the receiver"),
        "{error}"
    );
}

#[test]
fn trait_dots_check_uses_the_wrapper_formals_and_call() {
    let source: syn::ItemImpl = syn::parse_quote! {
        impl Operations for Foo {
            #[miniextendr(
                s3(generic = "predict", receiver = "object"),
                dots = empty(allow = ["verbose"], class = "pkg_unused"),
                no_na(values)
            )]
            fn predict_value(&self, values: i32) -> i32 { values }
        }
    };
    let methods =
        super::vtable::extract_methods(&source, crate::roxygen::RdPage::Rendered, &[]).unwrap();
    let r = render_trait_r_wrapper(
        &format_ident!("Foo"),
        &format_ident!("Operations"),
        &methods,
        &[],
        opts(ClassSystem::S3, false, false, false),
    )
    .unwrap();
    let check = r#"if (...length()) .miniextendr_check_dots(...names(), ...length(), c("object", "values"), allow = "verbose", class = "pkg_unused", call = environment())"#;
    assert!(r.contains(check), "{r}");
    assert!(
        r.find(check).unwrap() < r.find("anyNA(values)").unwrap(),
        "{r}"
    );
}

#[test]
fn trait_dots_check_requires_a_dots_formal() {
    let source: syn::ItemImpl = syn::parse_quote! {
        impl Operations for Foo {
            #[miniextendr(dots = empty)]
            fn report(&self) {}
            #[miniextendr(dots = empty)]
            fn make() {}
            #[miniextendr(s3(generic = "show", no_dots), dots = empty)]
            fn show_value(&self) {}
        }
    };
    let methods =
        super::vtable::extract_methods(&source, crate::roxygen::RdPage::Rendered, &[]).unwrap();
    let generate = |method: &TraitMethod, system| {
        render_trait_r_wrapper(
            &format_ident!("Foo"),
            &format_ident!("Operations"),
            std::slice::from_ref(method),
            &[],
            opts(system, false, false, false),
        )
    };
    for (method, system) in [
        (&methods[0], ClassSystem::Env),
        (&methods[0], ClassSystem::R6),
        (&methods[1], ClassSystem::S3),
        (&methods[2], ClassSystem::S3),
    ] {
        let error = generate(method, system).unwrap_err().to_string();
        assert!(error.contains("this one has none"), "{error}");
    }

    // Only the dispatch dots can be suppressed. Explicit dots stay in
    // place and reach Rust after the check, even on an S7 shortcut.
    let mut method = methods[2].clone();
    method.sig = syn::parse_quote!(fn show_value(&self, rest: &Dots, flag: bool));
    for system in [ClassSystem::S3, ClassSystem::S4] {
        let r = generate(&method, system).unwrap();
        assert!(r.contains("function(object, ..., flag)"), "{r}");
        assert!(r.contains(".miniextendr_check_dots("), "{r}");
        assert!(r.contains("list(...), flag"), "{r}");
    }
    method.generic = None;
    method.no_dispatch_dots = false;
    let r = generate(&method, ClassSystem::S7).unwrap();
    assert!(r.contains("function(x, ..., flag)"), "{r}");
    assert!(r.contains("function(.mx_self, ..., flag)"), "{r}");
    assert_eq!(r.matches(".miniextendr_check_dots(").count(), 2, "{r}");
    assert!(r.contains("@param ... Additional arguments checked"), "{r}");
    method.dots_policy = None;
    let r = generate(&method, ClassSystem::S7).unwrap();
    assert!(r.contains("@param ... Additional arguments passed"), "{r}");
    assert!(!r.contains(".miniextendr_check_dots("), "{r}");
}

#[test]
fn trait_dots_refuses_other_roles_and_typed_lists() {
    for value in [
        quote::quote!(forward(allow = ["width"])),
        quote::quote!(data),
        quote::quote!(typed_list!(width: i32)),
    ] {
        let source: syn::ItemImpl = syn::parse_quote! {
            impl Operations for Foo {
                #[miniextendr(dots = #value)]
                fn report(&self, rest: &Dots) {}
            }
        };
        let error = super::vtable::extract_methods(&source, crate::roxygen::RdPage::Rendered, &[])
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("trait impl methods accept only `dots = empty`"),
            "{error}"
        );
    }
}

#[test]
fn trait_generic_receiver_options_reject_conflicts_and_wrong_context() {
    let generate = |method: TraitMethod, system| {
        render_trait_r_wrapper(
            &format_ident!("Foo"),
            &format_ident!("Operations"),
            &[method],
            &[],
            opts(system, false, false, false),
        )
    };
    let mut method = make_test_method("show", true);
    method.generic = Some("show".into());
    method.receiver = Some("object".into());
    method.no_dispatch_dots = true;
    for system in [
        ClassSystem::Env,
        ClassSystem::R6,
        ClassSystem::S7,
        ClassSystem::Vctrs,
    ] {
        assert!(generate(method.clone(), system).is_err());
    }
    let mut no_generic = method.clone();
    no_generic.generic = None;
    assert!(generate(no_generic, ClassSystem::S4).is_err());
    let mut static_method = method.clone();
    static_method.has_self = false;
    assert!(generate(static_method, ClassSystem::S4).is_err());
    method.sig = syn::parse_quote!(fn show(&self, object: i32));
    let error = generate(method, ClassSystem::S4).unwrap_err().to_string();
    assert!(
        error.contains("receiver of the generated S4 trait method"),
        "{error}"
    );
}

/// The worker options are gone: each is an unknown trait method option, flat
/// and nested.
#[test]
fn worker_options_are_unknown_trait_method_options() {
    for item in [
        quote::quote!(#[miniextendr(worker)]),
        quote::quote!(#[miniextendr(main_thread)]),
        quote::quote!(#[miniextendr(env(worker))]),
        quote::quote!(#[miniextendr(r6(main_thread))]),
    ] {
        let impl_item: syn::ItemImpl = syn::parse_quote! {
            impl Source for Foo {
                #item
                fn plain(x: i32) -> i32 { unimplemented!() }
            }
        };
        let err = super::vtable::extract_methods(&impl_item, crate::roxygen::RdPage::Rendered, &[])
            .expect_err("a worker option must error");
        assert!(err.to_string().starts_with("unknown"), "{item}: {err}");
    }
}

// region: declaration metadata for populated impls (#2062)

#[test]
fn body_impl_inherits_names_and_skip_without_replacing_implementation_options() {
    let input: ImplWithMetadata = syn::parse_quote! {
        @impl { env, noexport } {
            impl api::Collection<i32> for Bag {
                type Item = i32;
                #[miniextendr(check_interrupt, defaults(n = "1L"))]
                fn r_take(&self, n: i32) -> Vec<i32> { vec![n] }
                #[miniextendr(r_name = "custom_len")]
                fn r_len(&self) -> i32 { 1 }
                fn hidden(&self, value: RustOnly) { drop(value); }
            }
        }
        {
            #[miniextendr(r_name = "take")]
            fn r_take(n: ());
            #[miniextendr(r_name = "len")]
            fn r_len();
            #[miniextendr(skip)]
            fn hidden();
        }
        { <T> }
        abi Collection true "test-only-metadata-tag" {
            pub r_take: ::miniextendr_api::abi::mx_meth,
            pub r_len: ::miniextendr_api::abi::mx_meth,
        }
    };
    let methods = vtable::extract_methods(
        &input.implementation,
        crate::roxygen::RdPage::Rendered,
        &input.methods,
    )
    .unwrap();
    assert_eq!(methods[0].r_method_name(), "take");
    assert!(methods[0].check_interrupt);
    assert!(methods[0].param_defaults.contains_key("n"));
    assert_eq!(methods[1].r_method_name(), "custom_len");
    assert!(methods[2].skip);
    let output = input.expand().unwrap().to_string();
    assert!(output.contains("custom_len"));
    assert_eq!(output.matches("MX_TRAIT_IMPLS").count(), 1);
    assert_eq!(output.matches("sys :: R_CallMethodDef {").count(), 2);
    assert!(!output.contains("Collection__hidden"));
}

#[test]
fn inherited_skip_never_becomes_a_wrapper_even_with_an_impl_rename() {
    let input: ImplWithMetadata = syn::parse_quote! {
        @impl { env } {
            impl api::Hidden for Bag {
                #[miniextendr(r_name = "visible")]
                fn rust_only(&self, value: RustOnly) { drop(value); }
            }
        }
        { #[miniextendr(skip)] fn rust_only(); }
        {}
        abi Hidden false "test-only-metadata-tag" {}
    };
    let output = input.expand().unwrap();
    let file: syn::File = syn::parse2(output).unwrap();
    assert!(
        file.items
            .iter()
            .any(|item| matches!(item, syn::Item::Impl(_)))
    );
    assert!(
        !file
            .items
            .iter()
            .any(|item| matches!(item, syn::Item::Fn(_)))
    );
}

// endregion

#[test]
fn impl_vtable_uses_declaration_layout_and_associated_callbacks_through_aliases() {
    let abi: TraitAbiMetadata = syn::parse_quote! {
        abi Original false "miniextendr::trait-abi/v2;test" {
            pub last: ::miniextendr_api::abi::mx_meth,
            pub owner: ::miniextendr_api::abi::mx_owner_meth,
            pub first: ::miniextendr_api::abi::mx_meth,
        }
    };
    let output = vtable::generate_impl_vtable(
        &abi,
        &syn::parse_quote!(Host),
        &syn::parse_quote!(facade::Renamed),
        &[],
        &[],
    )
    .unwrap();
    let file: syn::File = syn::parse2(output.clone()).unwrap();
    let layout = file
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Struct(layout) => Some(layout),
            _ => None,
        })
        .unwrap();
    assert_eq!(layout.fields, syn::Fields::Named(abi.fields));
    assert!(layout.attrs.iter().any(|attr| attr.path().is_ident("repr")));
    let output = output.to_string();
    for name in ["last", "owner", "first"] {
        assert!(
            output.contains(&format!(
                "< Host as facade :: Renamed > :: __Original_{name}_shim"
            )),
            "{output}"
        );
    }
    for guessed in ["RenamedVTable", "TAG_Renamed", "__Renamed_build_vtable"] {
        assert!(!output.contains(guessed));
    }
}

#[test]
fn generic_impl_vtable_keeps_declared_slots_when_an_impl_hides_an_r_wrapper() {
    let abi = syn::parse_quote! {
        abi Generic true "test-only-tag" { pub read: ::miniextendr_api::abi::mx_meth }
    };
    let mut method = make_test_method("read", true);
    method.skip = true; // Local wrapper policy must not alter the declaration's ABI.
    let output = vtable::generate_impl_vtable(
        &abi,
        &syn::parse_quote!(Host),
        &syn::parse_quote!(Imported<i32>),
        &[method],
        &[syn::parse_quote!(
            fn read();
        )],
    )
    .unwrap()
    .to_string();
    assert!(output.contains("as Imported < i32 > > :: read"), "{output}");
    assert!(output.contains("read : __vtshim_"), "{output}");
}

/// A generic trait's shims are written at the impl, and read the implementing
/// package's classes at run time as a declaration's shims do.
#[test]
fn generic_impl_shims_take_the_implementers_class_at_run_time() {
    let abi = syn::parse_quote! {
        abi Generic true "test-only-tag" { pub add: ::miniextendr_api::abi::mx_meth }
    };
    let mut method = make_test_method("add", true);
    method.sig = syn::parse_quote!(fn add(&mut self, k: i32));
    method.is_mut = true;
    let output = vtable::generate_impl_vtable(
        &abi,
        &syn::parse_quote!(Host),
        &syn::parse_quote!(Imported<i32>),
        &[method],
        &[syn::parse_quote!(
            fn add(n: ());
        )],
    )
    .unwrap()
    .to_string();
    let read = ":: miniextendr_api :: registry :: conversion_error_class ()";
    assert_eq!(output.matches(read).count(), 1, "{output}");
}

/// The declaration's docs document a method an empty impl registers: the
/// trait's metadata carries them in each `method { ... }` entry.
#[test]
fn tpie_methods_carry_the_declarations_docs() {
    let input: TpieInput = syn::parse_quote! {
        concrete_type = Point;
        trait_path = RDebug;
        class_system = env;
        no_rd = false;
        internal = false;
        noexport = false;
        no_preconditions = false;
        no_call = false;
        abi RDebug false "test-only-tag" {
            pub debug_str: ::miniextendr_api::abi::mx_meth,
        }
        method { r_name = "debug_str"; #[doc = " Get a compact debug string."] fn debug_str(&self) -> String; }
        method { r_name = "bare"; fn bare(&self) -> i32; }
    };
    let docs = |method: &TpieMethod| {
        crate::roxygen::roxygen_tags_from_attrs(&method.docs, crate::roxygen::RdPage::Rendered)
    };
    assert_eq!(
        docs(&input.methods[0]),
        ["@description Get a compact debug string."]
    );
    assert_eq!(input.methods[0].sig.ident, "debug_str");
    assert!(docs(&input.methods[1]).is_empty());
}

/// A method the impl writes keeps its own docs; one written without docs has
/// the declaration's, as an inherited default does.
#[test]
fn undocumented_impl_methods_take_the_declarations_docs() {
    let impl_item: syn::ItemImpl = syn::parse_quote! {
        impl Scale for Meter {
            fn scaled(&self, k: f64) -> f64 { unimplemented!() }
            /// Own docs.
            fn unit(&self) -> String { unimplemented!() }
        }
    };
    let declaration: Vec<syn::TraitItemFn> = vec![
        syn::parse_quote!(
            /// Scale the value.
            ///
            /// @param factor The factor.
            fn scaled(factor: ());
        ),
        syn::parse_quote!(
            /// Declared docs.
            fn unit();
        ),
    ];
    let methods =
        super::vtable::extract_methods(&impl_item, crate::roxygen::RdPage::Rendered, &declaration)
            .unwrap();
    assert_eq!(
        methods[0].doc_tags,
        ["@description Scale the value.", "@param factor The factor."]
    );
    assert_eq!(methods[1].doc_tags, ["@description Own docs."]);
}

/// The declaration's docs already name its parameters: an undocumented impl
/// method that swaps the names gets them as written, not renamed back.
#[test]
fn declaration_docs_are_not_renamed_for_an_impl() {
    let impl_item: syn::ItemImpl = syn::parse_quote! {
        impl Pick for Pair {
            fn pick(&self, a: i32, b: i32) -> i32 { unimplemented!() }
        }
    };
    let declaration: Vec<syn::TraitItemFn> = vec![syn::parse_quote!(
        /// Pick one.
        ///
        /// @param b First.
        /// @param a Second.
        fn pick(b: (), a: ());
    )];
    let methods =
        super::vtable::extract_methods(&impl_item, crate::roxygen::RdPage::Rendered, &declaration)
            .unwrap();
    assert_eq!(
        methods[0].doc_tags,
        [
            "@description Pick one.",
            "@param b First.",
            "@param a Second."
        ]
    );
    // The impl's own `@param a` is the declaration's `b`.
    let impl_item: syn::ItemImpl = syn::parse_quote! {
        impl Pick for Pair {
            /// @param a The first.
            fn pick(&self, a: i32, b: i32) -> i32 { unimplemented!() }
        }
    };
    let methods =
        super::vtable::extract_methods(&impl_item, crate::roxygen::RdPage::Rendered, &declaration)
            .unwrap();
    assert_eq!(methods[0].doc_tags, ["@param b The first."]);
}
