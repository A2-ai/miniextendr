//! Shared per-method context for trait-impl R wrapper generation.
//!
//! Parallels `r_class_formatter::MethodContext` (used by the 6 inherent-impl
//! class generators) so the 5 trait generators (env/s3/s4/s7/r6) build
//! `.Call()` invocations and method preludes the same way instead of each
//! hand-rolling its own version. See
//! `audit/2026-07-03-dogfooding-macros-codegen.md` finding #1: the trait path
//! previously shared nothing above `DotCallBuilder`, which caused a
//! substring-corruption bug in the receiver-ptr extraction (S4/S7/R6) and a
//! silent 3-of-6-step prelude omission (missing `precondition_checks` /
//! `match_arg_prelude`) relative to inherent methods.

use super::TraitMethod;
use crate::miniextendr_impl::ClassSystem;

/// How the trait wrappers of `class_system` name the class of `type_ident`:
/// its R name, which a `class = "..."` rename on the type's impl block sets,
/// resolved when the wrappers are written (#2266,
/// [`class_ref_for`](crate::r_class_formatter::class_ref_for)). Used for every
/// R object the trait impl attaches to or wraps in (S3 method suffixes and
/// registrations, the `Class$Trait` namespace, the S4 method signature, the S7
/// class object, a `Self` return). The R names the trait impl builds from the
/// class take [`class_name`]. The C symbols and the `@rdname` page keep the
/// Rust identifier (#2144).
pub(super) fn class_ref(class_system: ClassSystem, type_ident: &syn::Ident) -> String {
    crate::r_class_formatter::class_ref_for(class_system, &type_ident.to_string())
}

/// The class part of an R name a trait impl builds from the class of
/// `type_ident`: the S4 flat statics and consts (`Class_Trait_member`), the
/// S7 shortcuts (`Class_method`), the S7 local variables (`.Class__Trait`,
/// `.s7_class_Class`), and the prose of their blocks. The class's R name,
/// resolved when the wrappers are written, else the Rust name, quietly
/// ([`quiet_class_ref`](crate::r_class_formatter::quiet_class_ref), #2265,
/// #2285), so a `class = "..."` rename gives `Point_Trait_member()` and
/// `Point_method()` as on the type's own impl block. The wrapper writer
/// refuses a resolved name that another generated function also binds, such
/// as the class's own static or shortcut of that name.
pub(super) fn class_name(type_ident: &syn::Ident) -> String {
    crate::r_class_formatter::quiet_class_ref(&type_ident.to_string())
}

/// The trait namespace environment, `Class$Trait`, of Env, S3, R6 and vctrs
/// classes; its members are [`trait_namespace_target`]s.
pub(super) fn trait_namespace_env(
    class_system: ClassSystem,
    type_ident: &syn::Ident,
    trait_name: &syn::Ident,
) -> String {
    format!("{}${trait_name}", class_ref(class_system, type_ident))
}

/// R-visible assignment target for a trait member (method or const) placed in
/// the per-class trait namespace — the single owner of the namespace-shape
/// policy the 5 generators previously hand-rolled independently (audit
/// `2026-07-03-dogfooding-macros-codegen.md` finding #1; #1141). `member` is
/// the R-facing method/const name.
///
/// Policy:
/// - **Env / S3 / R6 / Vctrs**: `Type$Trait$member` — class-scoped, so it is
///   collision-free by construction. This is what fixes #1115: two R6 impls of
///   one trait on *different* types now emit `TypeA$Trait$m` / `TypeB$Trait$m`
///   rather than a shared, unqualified `r6_trait_Trait_m` that aborted
///   wrapper-gen via the duplicate-definition guard. `Type` is the class's R
///   name ([`trait_namespace_env`]).
/// - **S4**: flat `Type_Trait_member` standalone name. S4 objects intercept
///   `$<-`, so `Type$Trait$member` cannot be assigned onto them; the class
///   component in the flat name keeps it collision-free. `Type` is the
///   class's R name ([`class_name`], #2285).
/// - **S7**: `env_var$member`, where `env_var` = [`trait_namespace_env_var`]
///   (`.Type__Trait`) is a local env attached to `Type` via `attr()` at the end
///   of the generator. S7 objects also intercept `$<-`, and `$` too, so users
///   reach the member as [`s7_trait_member_access`]'s
///   `attr(Type, "Trait")$member`.
pub(super) fn trait_namespace_target(
    class_system: ClassSystem,
    type_ident: &syn::Ident,
    trait_name: &syn::Ident,
    member: &str,
) -> String {
    match class_system {
        ClassSystem::Env | ClassSystem::S3 | ClassSystem::R6 | ClassSystem::Vctrs => {
            format!(
                "{}${member}",
                trait_namespace_env(class_system, type_ident, trait_name)
            )
        }
        ClassSystem::S4 => format!("{}_{trait_name}_{member}", class_name(type_ident)),
        ClassSystem::S7 => {
            format!(
                "{}${member}",
                trait_namespace_env_var(type_ident, trait_name)
            )
        }
    }
}

/// [`trait_namespace_target`] in R code position (the left of `<-`, the
/// argument of `attr()`). A non-syntactic member (an operator `r_name`, #1475)
/// is backtick-quoted: `Type$Trait$`[[``, or `` `Type_Trait_[[` `` for S4.
/// Roxygen `@name` keeps the bare [`trait_namespace_target`] spelling.
pub(super) fn trait_namespace_symbol(
    class_system: ClassSystem,
    type_ident: &syn::Ident,
    trait_name: &syn::Ident,
    member: &str,
) -> String {
    match class_system {
        ClassSystem::S4 => crate::naming::r_def_name(&trait_namespace_target(
            class_system,
            type_ident,
            trait_name,
            member,
        )),
        _ => trait_namespace_target(
            class_system,
            type_ident,
            trait_name,
            &crate::naming::r_def_name(member),
        ),
    }
}

/// The local environment variable S7 trait wrappers assign members into before
/// attaching it to the class object via `attr()`, `.Type__Trait` with the
/// class's R name ([`class_name`], #2285). One owner so
/// [`trait_namespace_target`]'s S7 arm and the generator's `new.env` / `attr()`
/// lines can't drift apart.
pub(super) fn trait_namespace_env_var(type_ident: &syn::Ident, trait_name: &syn::Ident) -> String {
    format!(".{}__{trait_name}", class_name(type_ident))
}

/// How R code reaches an S7 trait static or const: `attr(Type, "Trait")$member`,
/// also the topic alias of its documentation block. The trait namespace is an
/// attribute of the class object, and `Type$Trait$member` does not reach it:
/// an S7 class object is a function, and S7's `$` method stops on any S7
/// object that is not a list or an environment ("Can't get S7 properties with
/// `$`").
pub(super) fn s7_trait_member_access(
    type_ident: &syn::Ident,
    trait_name: &syn::Ident,
    member: &str,
) -> String {
    format!(
        "attr({}, \"{trait_name}\")${member}",
        class_ref(ClassSystem::S7, type_ident)
    )
}

/// Pre-computed context for a trait method, mirroring `MethodContext`
/// (`r_class_formatter.rs`) for inherent-impl methods. Holds the C wrapper
/// name, R formals (with defaults), and `.Call()` argument string so all 5
/// trait generators build calls identically.
pub(super) struct TraitMethodContext<'a> {
    /// Reference to the parsed trait method metadata.
    pub(super) method: &'a TraitMethod,
    /// The implementing type ident (e.g. `Foo`) — used to build the per-class
    /// trait-namespace assignment target and the Self-return wrapper class.
    pub(super) type_ident: &'a syn::Ident,
    /// The trait ident (e.g. `Bar`) — used to build the per-class trait
    /// namespace assignment target.
    pub(super) trait_name: &'a syn::Ident,
    /// The C wrapper identifier string (e.g., `"C_Foo__Bar__value"`), used in `.Call()`.
    pub(super) c_ident: String,
    /// R formals string with defaults, used in `function(...)` signatures.
    pub(super) params: String,
    /// R call arguments string (without defaults), used inside `.Call()`
    /// expressions. `Missing<T>` parameters are forwarded as
    /// `if (missing(p)) quote(expr=) else p` (a single-choice one also
    /// forwards the sentinel for a value `identical()` to its formal, #2152)
    /// — see `r_wrapper_builder::RArgumentBuilder::build_call_args_vec`. Before this
    /// context existed, trait methods built call args via
    /// `collect_param_idents` instead, which skipped that forwarding entirely.
    pub(super) args: String,
    /// The impl block's `preconditions` / `no_preconditions`
    /// (`ImplAttrs::preconditions`; for an empty-body impl, its decision with
    /// the crate default and the feature folded in), below the method's own
    /// and each parameter's.
    pub(super) impl_preconditions: Option<bool>,
    /// The call the method's conditions report, as on
    /// `MethodContext::call_attribution`: the method's own `sys.call()` by
    /// default, `CallAttribution::Generic` for the S3 generator (#1851).
    pub(super) call_attribution: crate::r_wrapper_builder::CallAttribution,
}

impl<'a> TraitMethodContext<'a> {
    /// Build a context for `method`, which implements `trait_name` for `type_ident`.
    pub(super) fn new(
        method: &'a TraitMethod,
        type_ident: &'a syn::Ident,
        trait_name: &'a syn::Ident,
    ) -> Self {
        let c_ident = method.c_wrapper_ident_string(type_ident, trait_name);
        // The choice formals (the choice vector, `NULL` for `Option<T>`, none
        // under `no_default(p)`), as on inherent methods; see
        // `effective_r_defaults`.
        let effective_defaults = crate::r_class_formatter::effective_r_defaults(
            &method.param_defaults,
            &method.per_param,
            &c_ident,
        );
        // Trait methods declare no formals (#1842): each is the parameter's
        // Rust name without leading underscores.
        let formals = crate::r_wrapper_builder::Formals::default();
        let params = crate::r_wrapper_builder::build_r_formals_from_sig(
            &method.sig,
            &formals,
            &effective_defaults,
        );
        let args = crate::r_wrapper_builder::build_r_call_args_from_sig(
            &method.sig,
            &formals,
            crate::miniextendr_fn::absent_formals_by_r_name(&method.per_param),
        );
        Self {
            method,
            type_ident,
            trait_name,
            c_ident,
            params,
            args,
            impl_preconditions: None,
            call_attribution: crate::r_wrapper_builder::CallAttribution::Wrapper,
        }
    }

    /// Set the `preconditions` decision inherited from the impl block; the
    /// twin of `MethodContext::with_impl_preconditions`.
    pub(super) fn with_impl_preconditions(mut self, impl_preconditions: Option<bool>) -> Self {
        self.impl_preconditions = impl_preconditions;
        self
    }

    /// Set the call the method's conditions report; the twin of
    /// `MethodContext::with_call_attribution`.
    pub(super) fn with_call_attribution(
        mut self,
        call_attribution: crate::r_wrapper_builder::CallAttribution,
    ) -> Self {
        self.call_attribution = call_attribution;
        self
    }

    /// The R-visible assignment target for this method within `class_system`'s
    /// per-class trait namespace — a thin wrapper over [`trait_namespace_target`]
    /// using this method's R-facing name. See that function for the policy.
    pub(super) fn namespace_target(&self, class_system: ClassSystem) -> String {
        trait_namespace_target(
            class_system,
            self.type_ident,
            self.trait_name,
            &self.method.r_method_name(),
        )
    }

    /// [`Self::namespace_target`] in R code position, via
    /// [`trait_namespace_symbol`].
    pub(super) fn namespace_symbol(&self, class_system: ClassSystem) -> String {
        trait_namespace_symbol(
            class_system,
            self.type_ident,
            self.trait_name,
            &self.method.r_method_name(),
        )
    }

    /// Whether this method re-wraps its return into a classed object — i.e. it
    /// returns `Self` / `Result<Self, E>` / `Option<Self>`. Mirrors the
    /// `ReturnStrategy::ReturnSelf` arm of `ReturnStrategy::for_method` on the
    /// inherent-impl path.
    pub(super) fn returns_self(&self) -> bool {
        self.method.returns_self()
            || self.method.returns_result_self()
            || self.method.returns_option_self()
    }

    /// Emit the R body lines for a trait method (2-space indent): capture
    /// `.Call()` into `.val`, run the tagged-condition guard, then return
    /// `.val` — or, for `-> Self` factory methods, re-wrap `.val` into a
    /// classed object via the shared [`crate::MethodReturnBuilder`], exactly
    /// as the inherent-impl generators do (audit finding #4 / #1141). The
    /// wrapper class is the implementing type; the wrapping idiom is selected
    /// per class system (`class(.val) <-` / `structure()` / `methods::new()` /
    /// `Class(.ptr=)` / `Class$new(.ptr=)`).
    pub(super) fn method_body_lines(&self, call: &str, class_system: ClassSystem) -> Vec<String> {
        let raise_default = self.call_attribution.raise_default();
        if let Some(wrap) = &self.method.return_wrap {
            return crate::MethodReturnBuilder::new(call.to_owned())
                .with_raise_default(raise_default)
                .with_class_name(class_ref(wrap.system(), self.type_ident))
                .with_explicit_wrap(wrap.clone())
                .build();
        }
        if !self.returns_self() {
            let mut lines = vec![format!("  .val <- {call}")];
            if self.method.has_self && self.method.returns_unit() {
                // finish_instance_body appends the receiver for chaining.
                lines.extend(
                    crate::method_return_builder::condition_check_lines_with_default(
                        "  ",
                        raise_default,
                    ),
                );
            } else {
                lines.push(crate::method_return_builder::plain_return(
                    "  ",
                    raise_default,
                ));
            }
            return lines;
        }
        let builder = crate::MethodReturnBuilder::new(call.to_string())
            .with_raise_default(raise_default)
            .with_strategy(crate::ReturnStrategy::ReturnSelf)
            .with_class_name(class_ref(class_system, self.type_ident))
            .with_nullable(self.method.returns_option_self())
            .with_indent(2);
        match class_system {
            ClassSystem::Env => builder.build(),
            ClassSystem::S3 | ClassSystem::Vctrs => builder.build_s3_body(),
            ClassSystem::S4 => builder.build_s4_body(),
            ClassSystem::S7 => builder.build_s7_body(),
            ClassSystem::R6 => builder.build_r6_body(),
        }
    }

    /// Build the `.Call()` expression for a static (non-receiver) trait method.
    pub(super) fn static_call(&self) -> String {
        crate::r_wrapper_builder::DotCallBuilder::new(&self.c_ident)
            .with_args_str(&self.args)
            .build()
    }

    /// Build the `.Call()` expression for an instance trait method, with
    /// `self_expr` passed directly as the receiver argument (e.g. `".ptr"`,
    /// `"x"`, `"self@.ptr"`).
    ///
    /// This is the structured equivalent of `MethodContext::instance_call` —
    /// no string surgery. It fixes the substring-corruption bug where S4/S7/R6
    /// built the call with `self = "x"` and then ran
    /// `call.replace(", x", ", .ptr")`: `str::replace` rewrites *every* match
    /// of the substring `", x"`, so a parameter whose R name started with `x`
    /// (e.g. `x_factor`) was corrupted into `.ptr_factor`, producing a runtime
    /// "object '.ptr_factor' not found" error. Passing the receiver expression
    /// directly to `with_self` never touches the other arguments.
    pub(super) fn instance_call(&self, self_expr: &str) -> String {
        crate::r_wrapper_builder::DotCallBuilder::new(&self.c_ident)
            .with_call_attribution(self.call_attribution)
            .with_self(self_expr)
            .with_args_str(&self.args)
            .build()
    }

    /// R-param-name → auto-generated `@param` text of this method's choice
    /// params (`One of "a", "b".` for `choices(...)`) and of its `Missing<..>`
    /// params with a default (#2161). See
    /// `r_class_formatter::choice_param_doc_map` and
    /// `miniextendr_fn::missing_default_param_docs`.
    pub(super) fn choice_param_docs(&self) -> std::collections::HashMap<String, String> {
        let mut docs =
            crate::r_class_formatter::choice_param_doc_map(&self.c_ident, &self.method.per_param);
        docs.extend(crate::miniextendr_fn::missing_default_param_docs(
            &self.method.sig.inputs,
            &self.method.per_param,
            &self.method.param_defaults,
            &crate::r_wrapper_builder::Formals::default(),
        ));
        docs
    }

    /// Build R prelude lines validating `match_arg`/`choices` params. See
    /// `r_class_formatter::build_match_arg_prelude`.
    pub(super) fn match_arg_prelude(&self) -> Vec<String> {
        crate::r_class_formatter::build_match_arg_prelude(
            &self.method.sig.inputs,
            &self.method.per_param,
            &self.c_ident,
            self.call_attribution,
        )
    }

    /// R-side precondition guards for this method's parameters.
    /// See `MethodContext::precondition_checks` for the inherent-impl twin.
    /// Each parameter keeps or drops its type-derived checks as its own
    /// `preconditions(p)` / `no_preconditions(p)`, the method's, the impl
    /// block's, the crate default and the feature decide; the per-parameter
    /// `inherits(...)` / `not_inherits(...)` / `no_na(...)` checks stay.
    pub(super) fn precondition_checks(&self) -> Vec<String> {
        crate::r_class_formatter::build_method_precondition_checks(
            &self.method.sig.inputs,
            &self.method.per_param,
            self.method.coerce,
            self.method.preconditions,
            self.impl_preconditions,
            self.call_attribution.r_check_call(),
        )
    }

    /// Emit the shared method prelude into `lines`, each line prefixed with
    /// `indent` — the trait-impl twin of `MethodContext::emit_method_prelude`.
    /// In order: `r_entry`, `r_on_exit`, `lifecycle_prelude`,
    /// the `dots = empty` check on the wrapper's `formals`,
    /// `precondition_checks`, `match_arg_prelude`, `r_post_checks`.
    ///
    /// `Missing<T>` forwarding is not a prelude step here either — it's inline
    /// in `self.args` (built in `new`), matching the inherent path.
    ///
    /// `what` is the human-readable label passed to the lifecycle prelude.
    /// This mirrors the pre-refactor `trait_method_preamble_lines`, which
    /// always used the R-facing method name as `what` regardless of class
    /// system (inherent methods instead use a class-qualified label like
    /// `"Type.method"` — trait methods keep the simpler unqualified label to
    /// avoid changing existing lifecycle-warning wording).
    pub(super) fn emit_method_prelude(
        &self,
        lines: &mut Vec<String>,
        indent: &str,
        what: &str,
        formals: &str,
    ) {
        let m = self.method;
        if let Some(ref entry) = m.r_entry {
            for line in entry.lines() {
                lines.push(format!("{indent}{line}"));
            }
        }
        if let Some(ref on_exit) = m.r_on_exit {
            lines.push(format!("{indent}{}", on_exit.to_r_code()));
        }
        if let Some(ref spec) = m.lifecycle
            && let Some(prelude) = spec.r_prelude(what)
        {
            for line in prelude.lines() {
                lines.push(format!("{indent}{line}"));
            }
        }
        if let Some(check) = m
            .dots_policy
            .as_ref()
            .and_then(|policy| policy.r_check(formals, self.call_attribution.r_check_call()))
        {
            lines.push(format!("{indent}{check}"));
        }
        for check in self.precondition_checks() {
            lines.push(format!("{indent}{check}"));
        }
        for line in self.match_arg_prelude() {
            lines.push(format!("{indent}{line}"));
        }
        if let Some(ref post) = m.r_post_checks {
            for line in post.lines() {
                lines.push(format!("{indent}{line}"));
            }
        }
    }
}
