//! R wrapper generation for trait methods across all class systems.
//!
//! Each class system (Env, S3, S4, S7, R6, Vctrs) has its own generator that
//! produces R code strings for instance methods, static methods, and associated
//! constants. The top-level [`generate_trait_r_wrapper`] dispatches to the
//! appropriate generator and applies post-processing for export/documentation control.

use super::method_context::{
    TraitMethodContext, class_name, class_ref, trait_namespace_env, trait_namespace_target,
};
use super::{TraitConst, TraitMethod};
use crate::miniextendr_impl::{CLASS_MEMBER_DEFAULT_PREFIX, ClassSystem, member_default};
use crate::r_class_formatter::emit_s3_generic_guard;

/// Options controlling export visibility and documentation for trait R wrapper generation.
pub(super) struct TraitWrapperOpts {
    /// Which R class system to generate wrappers for (env, r6, s3, s4, s7, vctrs).
    pub(super) class_system: ClassSystem,
    /// Whether the impl block has `@noRd`, suppressing roxygen documentation output.
    /// For S3/vctrs, method registration tags are preserved even when this is true.
    pub(super) class_has_no_rd: bool,
    /// Whether `#[miniextendr(internal)]` is set, adding `@keywords internal` and
    /// suppressing `@export`/`@exportMethod`.
    pub(super) internal: bool,
    /// Whether `#[miniextendr(noexport)]` is set, suppressing `@export`/`@exportMethod`
    /// without adding `@keywords internal`.
    pub(super) noexport: bool,
    /// The impl block's `preconditions` / `no_preconditions`
    /// (`ImplAttrs::preconditions`), as on an inherent impl.
    pub(super) impl_preconditions: Option<bool>,
}

impl TraitWrapperOpts {
    fn suppress_all_rd(&self) -> bool {
        self.class_has_no_rd || (self.noexport && !self.internal)
    }

    /// Separate members even when they share an Rd page. A plain comment
    /// survives removal of all roxygen lines, without registering anything.
    fn member_origin(
        &self,
        type_ident: &syn::Ident,
        trait_name: &syn::Ident,
        member: &syn::Ident,
    ) -> String {
        let visibility = if self.suppress_all_rd() {
            " [noRd]"
        } else {
            ""
        };
        // An inherited default can point into a dependency. Never write
        // the build machine's path or match its lib.rs to the package's.
        let span = member.span();
        let position = if std::path::Path::new(&span.file()).is_absolute() {
            "(external declaration)".to_owned()
        } else {
            crate::source_position(span)
        };
        format!("# <{type_ident} as {trait_name}>::{member}{visibility} {position}")
    }
}

/// Whether the trait wrappers of `class_system` for `methods` and `consts`
/// bind the `Class$Trait` namespace in the class's own object
/// ([`trait_namespace_env`]): Env always, R6 for any member, S3 and vctrs for
/// a static method or a const; S4 and S7 keep theirs elsewhere. The trait
/// impl records this flag in its `TraitImplEntry`, so the wrapper writer keeps
/// the S3 or vctrs class environment it writes into (#2264, #2289).
pub(super) fn binds_trait_namespace(
    class_system: ClassSystem,
    methods: &[TraitMethod],
    consts: &[TraitConst],
) -> bool {
    match class_system {
        ClassSystem::Env => true,
        ClassSystem::R6 => !methods.is_empty() || !consts.is_empty(),
        ClassSystem::S3 | ClassSystem::Vctrs => {
            methods.iter().any(|m| !m.has_self) || !consts.is_empty()
        }
        ClassSystem::S4 | ClassSystem::S7 => false,
    }
}

/// Generate R wrapper code for trait methods and consts, dispatching by class system.
///
/// Calls the appropriate class-system-specific generator (env, s3, s4, s7, r6),
/// then applies post-processing for `@noRd`, `internal`, and `noexport` options:
///
/// - `class_has_no_rd`: Strips roxygen blocks (for S3/vctrs, keeps `@method`/`@export` tags)
/// - `internal`: Replaces `@export`/`@exportMethod` with `@keywords internal`
/// - `noexport`: Removes `@export`/`@exportMethod` entirely
///
/// Returns the complete R wrapper code as a string ready for embedding in a `const`.
pub(super) fn generate_trait_r_wrapper(
    type_ident: &syn::Ident,
    trait_name: &syn::Ident,
    methods: &[TraitMethod],
    consts: &[TraitConst],
    opts: TraitWrapperOpts,
) -> syn::Result<String> {
    let TraitWrapperOpts {
        class_system,
        class_has_no_rd,
        internal,
        ..
    } = opts;
    reject_unsupported_describe_in(methods, class_system)?;
    check_trait_method_formals(methods, class_system)?;
    let generate = match class_system {
        ClassSystem::Env => generate_trait_env_r_wrapper,
        // vctrs uses S3 under the hood, so use the S3 trait wrapper
        ClassSystem::S3 | ClassSystem::Vctrs => generate_trait_s3_r_wrapper,
        ClassSystem::S4 => generate_trait_s4_r_wrapper,
        ClassSystem::S7 => generate_trait_s7_r_wrapper,
        ClassSystem::R6 => generate_trait_r6_r_wrapper,
    };
    let result = generate(type_ident, trait_name, methods, consts, &opts);

    // When the impl block has @noRd, suppress documentation generation. A plain
    // `noexport` (without `internal`) is folded into the same gate — it must
    // produce no Rd contribution at all (no alias, no usage entry, nothing on a
    // shared page), same as `@noRd`. `internal` wins if both flags are set on
    // the same impl block (mirrors the standalone-fn precedent, where `internal`
    // + `noexport` together is a compile error). See #431 for the inherent-impl
    // S3 generator's analogous `should_register_s3method = !noexport` rule.
    let is_roxygen =
        |line: &str| line.starts_with("#'") || line.starts_with(CLASS_MEMBER_DEFAULT_PREFIX);
    if opts.suppress_all_rd() {
        if matches!(class_system, ClassSystem::S3 | ClassSystem::Vctrs) {
            // A user-written `@noRd` still preserves S3 dispatch registration
            // (`@method`/`@export`) so `S3method()` lands in NAMESPACE — the
            // class stays undocumented but dispatchable. A `noexport`-driven
            // suppression (no explicit `@noRd`) additionally drops `@export`:
            // `noexport` means zero observable trace, not "documented nowhere
            // but still dispatchable". `@exportS3Method NULL` says so to
            // roxygen2, which reports an unregistered S3 method as forgotten.
            let keep_export = class_has_no_rd;
            let mut filtered = Vec::new();
            let mut roxygen_block: Vec<&str> = Vec::new();

            let flush_block = |block: &mut Vec<&str>, out: &mut Vec<String>| {
                if block.iter().any(|line| line.contains("@method ")) {
                    out.push("#' @noRd".to_string());
                    for &line in block.iter() {
                        if line.contains("@method ")
                            || line.contains("@param ")
                            || (keep_export && line.contains("@export"))
                        {
                            out.push(line.to_string());
                        }
                    }
                    if !keep_export {
                        out.push("#' @exportS3Method NULL".to_string());
                    }
                }
                block.clear();
            };

            for line in result.lines().map(|line| {
                line.strip_prefix(CLASS_MEMBER_DEFAULT_PREFIX)
                    .unwrap_or(line)
            }) {
                if line.starts_with("#'") {
                    roxygen_block.push(line);
                    continue;
                }

                if !roxygen_block.is_empty() {
                    flush_block(&mut roxygen_block, &mut filtered);
                }
                filtered.push(line.to_string());
            }

            if !roxygen_block.is_empty() {
                flush_block(&mut roxygen_block, &mut filtered);
            }

            Ok(filtered.join("\n"))
        } else {
            Ok(result
                .lines()
                .filter(|line| !is_roxygen(line))
                .collect::<Vec<_>>()
                .join("\n"))
        }
    } else if internal {
        // internal → documented, but @export/@exportMethod becomes @keywords
        // internal. The bare `@export` or `@exportS3Method pkg::generic` of an
        // S3 method block (one with `@method`) stays: it is the `S3method()`
        // registration, which an inherent `internal` S3 impl keeps too, and
        // without it a method on another package's generic (`summary`,
        // `generics::tidy`) dispatches only from inside the namespace.
        let has_export = result.lines().any(|line| line.contains("@export"));
        let lines: Vec<&str> = result.lines().collect();
        let mut processed: Vec<String> = Vec::with_capacity(lines.len());
        let mut start = 0;
        while start < lines.len() {
            let roxygen = is_roxygen(lines[start]);
            let end = lines[start..]
                .iter()
                .position(|line| is_roxygen(line) != roxygen)
                .map_or(lines.len(), |len| start + len);
            let block = &lines[start..end];
            let registers_s3 = roxygen && block.iter().any(|line| line.contains("@method "));
            for &line in block {
                let registration =
                    line.trim_end() == "#' @export" || line.starts_with("#' @exportS3Method ");
                if line.contains("@export") && !(registers_s3 && registration) {
                    processed.push("#' @keywords internal".to_string());
                } else {
                    processed.push(line.to_string());
                }
            }
            start = end;
        }
        // For class systems without @export (e.g., Env), insert @keywords internal
        // before the first roxygen tag if no @export line was found to replace.
        if !has_export && let Some(pos) = processed.iter().position(|line| is_roxygen(line)) {
            processed.insert(pos, "#' @keywords internal".to_string());
        }
        Ok(processed.join("\n"))
    } else {
        Ok(result)
    }
}

// region: author page tags (#1438, #1590)

/// The author tags of a trait-impl method that its own wrapper block
/// forwards besides the `@param` lines: the tags that decide the method's
/// page and where its arguments are documented. `@describeIn` / `@rdname`
/// route the block, `@name` names its topic, `@order` sorts it, and
/// `@inheritParams` / `@inherit` / `@inheritDotParams` fill its arguments.
/// Env trait methods and the namespace statics of S3 and vctrs forward
/// every other tag but `@title` and a bare `@export` too
/// ([`forwarded_body_tag`]). S4 and S7 statics get `@param` lines
/// ([`push_method_param_docs`]).
const PAGE_TAGS: &[&str] = &[
    "describeIn",
    "rdname",
    "name",
    "order",
    "inheritParams",
    "inherit",
    "inheritDotParams",
];

/// Whether the body of a block without `\usage` (an env trait method, a
/// `Type$Trait$method` static of S3 and vctrs, or an R6 trait instance
/// method) forwards the author tag
/// `tag`: every tag but the [`PAGE_TAGS`], which [`own_block_page_lines`]
/// forwards, `@title`, which the structural split-page title owns, and a bare
/// `@export`, which would export the member itself
/// ([`forwarded_member_tag`](crate::roxygen::forwarded_member_tag)). The
/// `@param` lines become items of the block's `\describe{}` list.
fn forwarded_body_tag(tag: &str) -> bool {
    crate::roxygen::forwarded_member_tag(tag)
        && crate::roxygen::roxygen_tag_name(tag)
            .is_none_or(|name| name != "title" && !PAGE_TAGS.contains(&name))
}

/// The documentation body of a block without `\usage` (see
/// [`forwarded_body_tag`]), documented like an env inherent method: the
/// forwarded author tags, then one `\describe{}` list with the author's
/// `@param` items and the choice text of the parameters they leave
/// undocumented ([`describe_params_lines`](crate::r_class_formatter::describe_params_lines)).
/// `label` is the block's topic name, used in the list's lead-in. Empty for a
/// method with no doc comment and no choice parameter.
fn namespace_member_body_lines(
    ctx: &TraitMethodContext<'_>,
    type_str: &str,
    label: &str,
) -> Vec<String> {
    let choice_docs = ctx.choice_param_docs();
    crate::r_class_formatter::describe_params_lines(
        &ctx.method.doc_tags,
        forwarded_body_tag,
        &ctx.params,
        type_str,
        Some(&choice_docs),
        label,
    )
}

/// R6 trait methods belong to the generator's namespace, not to its
/// `public_methods`. Show the call with its explicit receiver and keep its
/// parameters out of the class page's top-level Arguments.
fn r6_instance_body_lines(
    ctx: &TraitMethodContext<'_>,
    type_str: &str,
    target: &str,
    formals: &str,
) -> Vec<String> {
    let choices = ctx.choice_param_docs();
    let tags = &ctx.method.doc_tags;
    if choices.is_empty() && !tags.iter().any(|tag| forwarded_body_tag(tag)) {
        return Vec::new();
    }
    let names = crate::roxygen::split_r_formals(formals)
        .into_iter()
        .map(crate::roxygen::formal_name)
        .collect::<Vec<_>>()
        .join(", ");
    let escape = |s: &str| s.replace('\\', "\\\\").replace('%', "\\%");
    let target_rd = escape(target);
    let mut details = format!("@details \\code{{{target_rd}({})}}", escape(&names));
    let mut body = Vec::new();
    for tag in tags {
        match crate::roxygen::roxygen_tag_name(tag) {
            Some("description") => {
                details.push_str(": ");
                details.push_str(
                    tag.trim_start()
                        .trim_start_matches("@description")
                        .trim_start(),
                );
            }
            // Value is shared by the class and all its trait namespaces.
            Some(name @ ("return" | "returns")) => {
                let text = &tag.trim_start()[name.len() + 1..];
                body.push(format!("@{name} \\code{{{target_rd}()}}:{text}"));
            }
            _ => body.push(tag.clone()),
        }
    }
    body.push(details);
    crate::r_class_formatter::describe_params_lines(
        &body,
        forwarded_body_tag,
        &ctx.params,
        type_str,
        Some(&choices),
        target,
    )
}

/// The `@param` tags of a block that documents the method's arguments in a
/// `\usage` (an S3 / vctrs instance method, an S4 or S7 static): the author's
/// `@param` lines, then one per formal of `ctx.params` they leave
/// undocumented, with its choice text for a choice parameter and
/// `(undocumented)` otherwise. A method whose arguments another block
/// documents (an author topic, `@inheritParams`) gets no generated tag
/// (#1590).
fn push_method_param_docs(lines: &mut Vec<String>, ctx: &TraitMethodContext<'_>, type_str: &str) {
    let method = ctx.method;
    push_param_tags(lines, method);
    if params_documented_elsewhere(method, type_str) {
        return;
    }
    let choice_docs = ctx.choice_param_docs();
    for formal in crate::roxygen::split_r_formals(&ctx.params) {
        let pname = crate::roxygen::formal_name(formal);
        if pname == "..." || crate::roxygen::param_documented(&method.doc_tags, pname) {
            continue;
        }
        let body = choice_docs
            .get(pname)
            .map_or("(undocumented)", String::as_str);
        lines.push(member_default(format!("#' @param {pname} {body}")));
    }
}

/// The `@param` lines of the method's doc comment.
fn param_tags(method: &TraitMethod) -> impl Iterator<Item = &String> {
    method
        .doc_tags
        .iter()
        .filter(|tag| crate::roxygen::roxygen_tag_name(tag) == Some("param"))
}

/// The page a trait method's own block lands on, and with it the companion
/// block that must share it (the S3 generic block, named after the method):
/// the `@describeIn` destination, the method-level `@rdname`, else the type's
/// shared page. Generics of S4 / S7 and consts always use the type page.
fn method_page<'a>(method: &'a TraitMethod, type_str: &'a str) -> &'a str {
    crate::roxygen::method_page(&method.doc_tags, type_str)
}

/// Whether the method's page is an author topic other than the type page
/// (`@describeIn`, or an `@rdname` naming another page). The topic's own
/// block documents that page, so the method's blocks sort after it
/// (`@order NaN`) and leave the structural `@param` lines (`x`, `...`,
/// `self`) and generated prose to it.
fn joins_author_topic(method: &TraitMethod, type_str: &str) -> bool {
    crate::roxygen::joins_author_topic(&method.doc_tags, Some(type_str))
}

/// Whether the method's arguments are documented by another block: it joins
/// an author topic, or inherits them (`@inheritParams`, `@inherit`). The
/// generated `(undocumented)` fillers are left out then.
fn params_documented_elsewhere(method: &TraitMethod, type_str: &str) -> bool {
    crate::roxygen::params_documented_elsewhere(&method.doc_tags, Some(type_str))
}

/// Whether the method-level `@describeIn` lists the method's own block in
/// its destination's "Functions" section.
fn describes_in(method: &TraitMethod) -> bool {
    crate::roxygen::describe_in_topic(&method.doc_tags).is_some()
}

/// Only generated documentation passes through this function. Registration,
/// aliases and source tags belong to the member on every page.
fn trait_doc_default(line: String) -> String {
    if [
        "#' @rdname ",
        "#' @title ",
        "#' @description ",
        "#' @param ",
    ]
    .iter()
    .any(|tag| line.starts_with(tag))
    {
        member_default(line)
    } else {
        line
    }
}

/// A method requesting its own topic still needs its generated title.
fn method_intro(method: &TraitMethod, line: String) -> String {
    if crate::roxygen::rdname_value(&method.doc_tags).is_some() || describes_in(method) {
        line
    } else {
        member_default(line)
    }
}

/// The page lines of a trait method's own wrapper block, as `MethodDocBuilder`
/// writes an inherent method's (#1590):
///
/// - the author's [`PAGE_TAGS`], verbatim;
/// - without an author `@describeIn`: `@name default_name` unless the author
///   named the topic (blocks roxygen2 cannot name from their object need
///   one), `@rdname <Type>` unless the author picked the page, and, on a page
///   the author's `@rdname` splits off, `@title split_title` (roxygen2 skips
///   a page without a title). With `@describeIn` roxygen2 takes the page from
///   the destination and rejects `@name` / `@rdname` next to it, so neither
///   is generated;
/// - `@order NaN` on an author topic the author did not order
///   (`roxygen::orders_after_topic_blocks`).
fn own_block_page_lines(
    method: &TraitMethod,
    type_str: &str,
    default_name: Option<&str>,
    split_title: Option<&str>,
) -> Vec<String> {
    let tags = &method.doc_tags;
    let mut lines = Vec::new();
    if !describes_in(method) {
        let has = |tag: &str| crate::roxygen::has_roxygen_tag(tags, tag);
        if has("rdname")
            && let Some(title) = split_title
        {
            lines.push(format!("#' @title {title}"));
        }
        if !has("name")
            && let Some(name) = default_name
        {
            lines.push(format!("#' @name {name}"));
        }
        if !has("rdname") {
            lines.push(member_default(format!("#' @rdname {type_str}")));
        }
    }
    let page_tags: Vec<String> = tags
        .iter()
        .filter(|tag| {
            crate::roxygen::roxygen_tag_name(tag).is_some_and(|name| PAGE_TAGS.contains(&name))
        })
        .cloned()
        .collect();
    crate::roxygen::push_roxygen_tags(&mut lines, &page_tags);
    crate::roxygen::push_order_after_topic_blocks(&mut lines, tags, type_str);
    lines
}

/// Push the method's `@param` lines, each continuation line with its own
/// `#' ` lead.
fn push_param_tags(lines: &mut Vec<String>, method: &TraitMethod) {
    let params: Vec<String> = param_tags(method).cloned().collect();
    crate::roxygen::push_roxygen_tags(lines, &params);
}

/// Check the R formals of every trait method
/// ([`check_r_formals`](crate::r_wrapper_builder::check_r_formals)). An S3 or
/// S4 instance method's receiver is [`TraitMethod::receiver`], an S7 one's `x`. S7
/// shortcuts and Env/R6 trait methods use the injected receiver
/// `.mx_self`, which cannot be spelled by a Rust parameter.
fn check_trait_method_formals(
    methods: &[TraitMethod],
    class_system: ClassSystem,
) -> syn::Result<()> {
    let system = match class_system {
        ClassSystem::Env => "Env-class",
        ClassSystem::R6 => "R6",
        ClassSystem::S3 => "S3",
        ClassSystem::S4 => "S4",
        ClassSystem::S7 => "S7",
        ClassSystem::Vctrs => "vctrs",
    };
    for method in methods {
        if method.owns_s4_generic {
            crate::miniextendr_impl::s4_class::check_owned_generic(
                class_system,
                method.has_self,
                method.generic.as_deref(),
                &method.ident,
            )?;
        }
        if (method.generic.is_some() || method.receiver.is_some() || method.no_dispatch_dots)
            && (!method.has_self || !matches!(class_system, ClassSystem::S3 | ClassSystem::S4))
        {
            return Err(syn::Error::new_spanned(
                &method.sig,
                "`generic`, `receiver` and `no_dots` apply only to S3/S4 instance methods",
            ));
        }
        if (method.receiver.is_some() || method.no_dispatch_dots) && method.generic.is_none() {
            return Err(syn::Error::new_spanned(
                &method.sig,
                "`receiver` and `no_dots` require an explicit S3/S4 `generic = \"...\"`",
            ));
        }
        let dispatches =
            method.has_self && !matches!(class_system, ClassSystem::Env | ClassSystem::R6);
        if let Some(policy) = &method.dots_policy {
            // `no_dots` omits only the dispatch dots. An explicit `&Dots`
            // still has a formal at the position of that parameter.
            let rust_dots = crate::miniextendr_fn::dots_index(&method.sig.inputs).is_some();
            policy.check_signature(
                rust_dots,
                rust_dots || (dispatches && !method.no_dispatch_dots),
            )?;
        }
        let mut reserved = Vec::new();
        if dispatches {
            reserved.push((
                method.receiver(class_system).into_owned(),
                format!("is the receiver of the generated {system} trait method"),
            ));
        }
        crate::r_wrapper_builder::check_r_formals(
            &method.sig.inputs,
            &Default::default(),
            &reserved,
        )?;
    }
    Ok(())
}

/// Reject a method-level `@describeIn` that roxygen2 cannot honour on the
/// trait wrapper (#1590), the rule `ParsedImpl::reject_unsupported_describe_in`
/// applies to inherent methods.
///
/// roxygen2 lists a `@describeIn` block in its destination's "Functions"
/// section through the R object the block documents. The trait wrappers give
/// the method's own block such an object for S3 and vctrs instance methods
/// (the S3 method `generic.Type`), S4 instance methods (the block sits on
/// `methods::setMethod()`, an S4 method object), S4 and S7 static methods (the
/// plain function `Type_Trait_method`) and S7 instance methods (the
/// fast-path shortcut `Type_method`). Every other method is a
/// `Type$Trait$method` namespace member, whose
/// block roxygen2 drops ("Block must have a @name"), and an S7 instance
/// method with `s7(no_shortcut)` has no block of its own. There the tag is a
/// compile error pointing at `@rdname`, reported for every such method at
/// once.
///
/// The set is wider than the inherent one on S4 instance methods: an
/// inherent S4 method's block sits on the `if (!exists(...))` generic guard,
/// a trait method's on its own `setMethod()` call.
fn reject_unsupported_describe_in(
    methods: &[TraitMethod],
    class_system: ClassSystem,
) -> syn::Result<()> {
    let system = match class_system {
        ClassSystem::S3 => "S3",
        ClassSystem::Vctrs => "vctrs",
        ClassSystem::S4 => "S4",
        ClassSystem::S7 => "S7",
        ClassSystem::Env => "Env",
        ClassSystem::R6 => "R6",
    };
    let mut errors: Option<syn::Error> = None;
    for method in methods.iter().filter(|m| describes_in(m)) {
        let supported = match class_system {
            ClassSystem::S3 | ClassSystem::Vctrs => method.has_self,
            ClassSystem::S4 => true,
            ClassSystem::S7 => !method.has_self || !method.no_shortcut,
            ClassSystem::Env | ClassSystem::R6 => false,
        };
        if supported {
            continue;
        }
        let (kind, qualifier) = if !method.has_self {
            ("static method", "")
        } else if matches!(class_system, ClassSystem::S7) {
            ("instance method", " without a fast-path shortcut")
        } else {
            ("instance method", "")
        };
        let error = syn::Error::new_spanned(
            &method.ident,
            format!(
                "`@describeIn` is not supported on the {system} trait {kind} `{}`{qualifier}: \
                 its R wrapper is not an R function roxygen2 can list in the destination's \
                 \"Functions\" section, so roxygen2 would drop the block. Use `@rdname <topic>` \
                 to document it on that page instead. On trait impls `@describeIn` works on \
                 S3, vctrs and S4 instance methods, on S4 and S7 static methods, and on S7 instance \
                 methods with a fast-path shortcut.",
                method.ident,
            ),
        );
        match errors.as_mut() {
            Some(all) => all.combine(error),
            None => errors = Some(error),
        }
    }
    errors.map_or(Ok(()), Err)
}

// endregion

/// Generate Env-style R wrapper code for trait methods.
///
/// Env-class trait methods use a namespace hierarchy: `Type$Trait$method(.mx_self, ...)`.
/// Instance methods take `.mx_self` as the first parameter (the self object) and are
/// stamped with `.__mx_instance__` attribute for `$` dispatch detection.
/// Void instance methods return the receiver for pipe-friendly chaining
/// (invisibly only when marked `Invisible<..>`, #1213).
///
/// Static methods and constants also live under `Type$Trait$name`. A method
/// has no `\usage`, so its block is documented like an env inherent method's
/// ([`namespace_member_body_lines`]).
fn generate_trait_env_r_wrapper(
    type_ident: &syn::Ident,
    trait_name: &syn::Ident,
    methods: &[TraitMethod],
    consts: &[TraitConst],
    opts: &TraitWrapperOpts,
) -> String {
    use crate::r_wrapper_builder::{DotCallBuilder, RoxygenBuilder};

    let mut lines = Vec::new();
    let type_str = type_ident.to_string();

    // Header comment
    lines.push(format!(
        "# Trait methods and consts for {} implementing {}",
        type_ident, trait_name
    ));
    lines.push(format!(
        "# Generated by #[miniextendr] impl {} for {}",
        trait_name, type_ident
    ));
    lines.push(String::new());

    // Create trait namespace environment
    lines.push(format!(
        "{} <- new.env(parent = emptyenv())",
        trait_namespace_env(ClassSystem::Env, type_ident, trait_name)
    ));
    lines.push(String::new());

    for method in methods {
        let r_name = method.r_method_name();
        lines.push(opts.member_origin(type_ident, trait_name, &method.ident));
        let ctx = TraitMethodContext::new(method, type_ident, trait_name)
            .with_impl_preconditions(opts.impl_preconditions);

        // Trait-namespace assignment target (`Type$Trait$method`), owned by
        // `trait_namespace_target` — see #1141. `symbol` is its R-code form.
        let target = ctx.namespace_target(ClassSystem::Env);
        let symbol = ctx.namespace_symbol(ClassSystem::Env);

        // Roxygen: the body (prose, the `\describe{}` argument list), then
        // the page lines, the order `MethodDocBuilder` gives an env inherent
        // method.
        lines.extend(namespace_member_body_lines(&ctx, &type_str, &target));
        lines.extend(own_block_page_lines(
            method,
            &type_str,
            Some(&target),
            Some(&target),
        ));

        // Build .Call() invocation — C name uses Rust ident, R name uses r_name
        let (full_params, call) = if method.has_self {
            let fp = if ctx.params.is_empty() {
                ".mx_self".to_string()
            } else {
                format!(".mx_self, {}", ctx.params)
            };
            (fp, ctx.instance_call(".mx_self"))
        } else {
            (ctx.params.clone(), ctx.static_call())
        };

        // Generate method wrapper (R-facing name)
        lines.push(format!("{symbol} <- function({full_params}) {{"));
        ctx.emit_method_prelude(&mut lines, "  ", &r_name, &full_params);
        lines.extend(ctx.method_body_lines(&call, ClassSystem::Env));
        if method.has_self {
            finish_instance_body(&mut lines, method, ".mx_self");
        }
        lines.push("}".to_string());

        // Stamp instance methods with attribute for $ dispatch detection
        if method.has_self {
            lines.push(format!("attr({symbol}, \".__mx_instance__\") <- TRUE"));
        }

        lines.push(String::new());
    }

    // Generate const wrappers
    for trait_const in consts {
        lines.push(opts.member_origin(type_ident, trait_name, &trait_const.ident));
        let const_name = &trait_const.ident;
        let const_str = const_name.to_string();
        let target = trait_namespace_target(ClassSystem::Env, type_ident, trait_name, &const_str);

        // Build roxygen tags
        let roxygen = RoxygenBuilder::new()
            .name(target.clone())
            .rdname(&type_str)
            .build();
        lines.extend(roxygen.into_iter().map(trait_doc_default));

        // Build .Call() invocation
        let c_ident = trait_const.c_wrapper_ident_string(type_ident, trait_name);
        let call = DotCallBuilder::new(&c_ident).build();

        // Generate const wrapper
        lines.push(format!("{target} <- function() {{"));
        let body = crate::method_return_builder::standalone_body(&call, ".val", "  ");
        lines.push(format!("  {body}"));
        lines.push("}".to_string());
        lines.push(String::new());
    }

    lines.join("\n")
}

/// Generate S3-style R wrapper code (generic + method.Type).
///
/// For `impl Counter for SimpleCounter`, generates:
/// - S3 generic `value(x, ...)` (if not already defined)
/// - S3 method `value.SimpleCounter <- function(x, ...) { .Call(...) }`
/// - S7 method registration if the generic is an S7 generic
///
/// Static methods and constants use `Type$Trait$name` namespace (env-style).
/// Void instance methods return the receiver `x` for pipe-friendly chaining
/// (invisibly only when marked `Invisible<..>`, #1213).
///
/// Also used for `ClassSystem::Vctrs` since vctrs uses S3 under the hood.
fn generate_trait_s3_r_wrapper(
    type_ident: &syn::Ident,
    trait_name: &syn::Ident,
    methods: &[TraitMethod],
    consts: &[TraitConst],
    opts: &TraitWrapperOpts,
) -> String {
    use crate::r_wrapper_builder::{DotCallBuilder, RoxygenBuilder};

    let mut lines = Vec::new();
    let type_str = type_ident.to_string();
    // The S3 class the methods dispatch on: the class's R name (#2266). The
    // page (`type_str`) keeps the Rust name.
    let class_str = class_ref(ClassSystem::S3, type_ident);

    // Header comment
    lines.push(format!(
        "# S3 trait methods for {} implementing {}",
        type_ident, trait_name
    ));
    lines.push(format!(
        "# Generated by #[miniextendr(s3)] impl {} for {}",
        trait_name, type_ident
    ));
    lines.push(String::new());

    // Separate instance methods (S3 dispatch) from static methods (namespace access)
    let instance_methods: Vec<_> = methods.iter().filter(|m| m.has_self).collect();
    let static_methods: Vec<_> = methods.iter().filter(|m| !m.has_self).collect();

    // Generate S3 generics + methods for instance methods. Their conditions
    // report the generic's call, resolved from the method frame on a raise
    // (#1851).
    for method in &instance_methods {
        let qualified_generic = method
            .generic
            .clone()
            .unwrap_or_else(|| method.r_method_name());
        let (generic_package, generic_name) = crate::naming::split_generic(&qualified_generic);
        let receiver = method.receiver(ClassSystem::S3);
        let s3_method_name = format!("{generic_name}.{class_str}");
        lines.push(opts.member_origin(type_ident, trait_name, &method.ident));
        let ctx = TraitMethodContext::new(method, type_ident, trait_name)
            .with_impl_preconditions(opts.impl_preconditions)
            .with_s3_dispatch();

        if method.generic.is_none() {
            if !opts.internal && !opts.noexport && !opts.class_has_no_rd {
                lines.push(format!(
                    r#".__MX_GENERIC_DOC__(kind="S3", generic="{generic_name}", class="{class_str}", export=true, dispatch="{receiver}")"#
                ));
            }
            // S3 generic roxygen (only create if doesn't exist). The type-qualified
            // @name avoids duplicate aliases across types, but it is also the S3
            // method's own name, so the generic block must follow a method-level
            // `@rdname` / `@describeIn` onto the method's page or R CMD check
            // reports the alias as duplicated across two pages. The `@title` is
            // inert on the type page (the type block's title comes first) and
            // would beat the method's structural title on a split page, so it is
            // only emitted when the block stays on the type page. The prose is a
            // `@description`: a bare line here continues the tag before it
            // (`@rdname` is single-line and roxygen2 skips the page; #1552
            // surfaced this once `@source` stopped absorbing it).
            let tags = &method.doc_tags;
            let generic_roxygen = RoxygenBuilder::new();
            let generic_roxygen =
                if crate::roxygen::has_roxygen_tag(tags, "rdname") || describes_in(method) {
                    generic_roxygen
                } else {
                    generic_roxygen.title(format!("S3 generic for `{}`", generic_name))
                };
            let generic_roxygen = generic_roxygen
                .name(&s3_method_name)
                .rdname(method_page(method, &type_str));
            // On an author topic its own block describes the method and documents
            // the receiver and `...` (#1590); the structural lines would only
            // compete.
            let generic_roxygen = if joins_author_topic(method, &type_str) {
                generic_roxygen
            } else {
                generic_roxygen
                    .description(format!("S3 generic for `{}`", generic_name))
                    .custom(format!("@param {receiver} An object"))
                    .custom("@param ... Additional arguments passed to methods")
            };
            let generic_roxygen = if crate::roxygen::orders_after_topic_blocks(tags, &type_str) {
                generic_roxygen.custom(crate::roxygen::ORDER_AFTER_TOPIC_BLOCKS)
            } else {
                generic_roxygen
            };
            let generic_roxygen = generic_roxygen
                .source(format!(
                    "Generated by miniextendr from `impl {} for {}`",
                    trait_name, type_ident
                ))
                // Explicit target: roxygen2 can't see the generic inside the
                // `if (!exists(...))` guard and would attach a bare `@export` to
                // the next function, exporting the method `generic.Type` as a plain
                // function and leaving the generic unexported (see s3_class.rs).
                .custom(format!("@export {}", generic_name))
                .build();
            if crate::roxygen::rdname_value(tags).is_some() || describes_in(method) {
                lines.extend(generic_roxygen);
            } else {
                lines.extend(generic_roxygen.into_iter().map(trait_doc_default));
            }

            // S3 generic definition
            lines.push(emit_s3_generic_guard(generic_name, &receiver));
            lines.push(String::new());
        }

        // S3 method: generic.class
        let receiver_code = crate::naming::r_def_name(&receiver);
        let full_params = crate::r_class_formatter::instance_formals(
            &ctx.params,
            &receiver_code,
            !method.no_dispatch_dots,
        );

        // S3 method roxygen: the method's own @param tags, then a filler for
        // every other formal in its `\usage` (`x` and `...` are documented by
        // the generic block above), like an inherent S3 method's
        // `MethodDocBuilder`: choice text for a `choices(...)` param,
        // `(undocumented)` otherwise. A method whose arguments another block
        // documents (an author topic, `@inheritParams`) gets no filler
        // (#1590). roxygen2 names the block from the S3 method object, so it
        // needs no generated `@name`.
        lines.extend(own_block_page_lines(
            method,
            &type_str,
            None,
            Some(&s3_method_name),
        ));
        // A method on `pkg::generic` registers through `@exportS3Method`, so
        // `pkg` may stay in Suggests (#2154).
        let mut method_roxygen = match generic_package {
            Some(package) => RoxygenBuilder::new().custom(format!(
                "@exportS3Method {package}::{generic_name} {class_str}"
            )),
            None => RoxygenBuilder::new().export(),
        }
        .method(generic_name, &class_str);
        if method.generic.is_some() && !joins_author_topic(method, &type_str) {
            method_roxygen = method_roxygen.custom(format!("@param {receiver} An object"));
            if !method.no_dispatch_dots {
                method_roxygen =
                    method_roxygen.custom("@param ... Additional arguments passed to methods");
            }
        }
        lines.extend(method_roxygen.build().into_iter().map(trait_doc_default));
        push_method_param_docs(&mut lines, &ctx, &type_str);

        // Build .Call() invocation
        let call = ctx.instance_call(&receiver_code);

        // Always define the S3 method (roxygen expects it for NAMESPACE export)
        lines.push(format!(
            "{} <- function({}) {{",
            crate::naming::r_def_name(&s3_method_name),
            full_params
        ));
        ctx.emit_method_prelude(&mut lines, "  ", generic_name, &full_params);
        lines.extend(ctx.method_body_lines(&call, ClassSystem::S3));
        finish_instance_body(&mut lines, method, &receiver_code);
        lines.push("}".to_string());

        // Additionally register as S7 method if the generic is S7
        // This ensures S7 dispatch works when the generic was defined by an S7 class.
        // A `pkg::generic` belongs to another package, which may not be
        // installed at build time, so it is registered as an S3 method only.
        if generic_package.is_none() {
            lines.push(format!(
                "if (inherits(get0(\"{generic_name}\", mode = \"function\"), \"S7_generic\")) {{"
            ));
            // Both sides of the registration are R symbols: quote operator names
            // such as `[` so the emitted line parses (#1475).
            let generic_symbol = crate::naming::r_def_name(generic_name);
            let method_symbol = crate::naming::r_def_name(&s3_method_name);
            lines.push(format!(
                "  S7::`method<-`({generic_symbol}, S7::new_S3_class(\"{class_str}\"), value = {method_symbol})"
            ));
            lines.push("}".to_string());
        }
        lines.push(String::new());
    }

    // Create trait namespace for static methods and consts BEFORE assigning to it
    if binds_trait_namespace(ClassSystem::S3, methods, consts) {
        lines.push(format!(
            "{} <- new.env(parent = emptyenv())",
            trait_namespace_env(ClassSystem::S3, type_ident, trait_name)
        ));
        lines.push(String::new());
    }

    // Generate static methods in Type$Trait$ namespace
    for method in &static_methods {
        let r_name = method.r_method_name();
        lines.push(opts.member_origin(type_ident, trait_name, &method.ident));
        let ctx = TraitMethodContext::new(method, type_ident, trait_name)
            .with_impl_preconditions(opts.impl_preconditions);
        let target = ctx.namespace_target(ClassSystem::S3);

        // Static method roxygen: the intro line (the block's title), the
        // body of a block without `\usage`, the page lines.
        lines.push(method_intro(
            method,
            format!("#' Static trait method {}::{}()", trait_name, r_name),
        ));
        lines.extend(namespace_member_body_lines(&ctx, &type_str, &target));
        lines.extend(own_block_page_lines(method, &type_str, Some(&target), None));

        let call = ctx.static_call();

        lines.push(format!(
            "{} <- function({}) {{",
            ctx.namespace_symbol(ClassSystem::S3),
            ctx.params
        ));
        ctx.emit_method_prelude(&mut lines, "  ", &r_name, &ctx.params);
        lines.extend(ctx.method_body_lines(&call, ClassSystem::S3));
        lines.push("}".to_string());
        lines.push(String::new());
    }

    // Generate const wrappers in Type$Trait$ namespace
    for trait_const in consts {
        lines.push(opts.member_origin(type_ident, trait_name, &trait_const.ident));
        let const_name = &trait_const.ident;
        let const_str = const_name.to_string();
        let target = trait_namespace_target(ClassSystem::S3, type_ident, trait_name, &const_str);

        let roxygen = RoxygenBuilder::new()
            .name(target.clone())
            .rdname(&type_str)
            .build();
        lines.extend(roxygen.into_iter().map(trait_doc_default));

        let c_ident = trait_const.c_wrapper_ident_string(type_ident, trait_name);
        let call = DotCallBuilder::new(&c_ident).build();

        lines.push(format!("{target} <- function() {{"));
        let body = crate::method_return_builder::standalone_body(&call, ".val", "  ");
        lines.push(format!("  {body}"));
        lines.push("}".to_string());
        lines.push(String::new());
    }

    lines.join("\n")
}

/// Generate S4-style R wrapper code.
///
/// For `impl Counter for SimpleCounter`, generates:
/// - `setOldClass("SimpleCounter")` to register the S3 class for S4 dispatch
/// - S4 generic `s4_trait_Counter_value(x, ...)` via `setGeneric()`
/// - S4 method via `setMethod("s4_trait_Counter_value", "SimpleCounter", ...)`
///
/// Generic names are prefixed with `s4_trait_{Trait}_` to avoid collisions
/// with user-defined S4 generics. Static methods and constants are generated
/// as standalone exported functions: `{Class}_{Trait}_{method}()`, with the
/// class's R name ([`class_name`]).
fn generate_trait_s4_r_wrapper(
    type_ident: &syn::Ident,
    trait_name: &syn::Ident,
    methods: &[TraitMethod],
    consts: &[TraitConst],
    opts: &TraitWrapperOpts,
) -> String {
    use crate::r_wrapper_builder::RoxygenBuilder;

    let mut lines = Vec::new();
    // The documentation page keeps the Rust name (#2144); the prose names the
    // class by its R name.
    let type_str = type_ident.to_string();
    let r_class = class_name(type_ident);

    // Header comment
    lines.push(format!(
        "# S4 trait methods for {} implementing {}",
        type_ident, trait_name
    ));
    lines.push(format!(
        "# Generated by #[miniextendr(s4)] impl {} for {}",
        trait_name, type_ident
    ));
    lines.push(String::new());

    // Separate instance methods from static methods
    let instance_methods: Vec<_> = methods.iter().filter(|m| m.has_self).collect();

    // NOTE: We do NOT call setOldClass here. The inherent impl's class registration
    // (setClass for S4, or setOldClass for S3/env) takes care of that. Calling
    // setOldClass here would clobber a proper S4 setClass with slots.
    //
    // The import joins the next roxygen block (a blank line does not end
    // one), the first generic's, which opens with a tag. Only the instance
    // methods need it: before a static's untagged intro line it would read
    // that line as a continuation of `@importFrom`.
    if !instance_methods.is_empty() {
        lines.push("#' @importFrom methods setGeneric setMethod".to_string());
        lines.push(String::new());
    }

    // Generate S4 generics + methods for instance methods
    for method in &instance_methods {
        let generic_name = method
            .generic
            .clone()
            .unwrap_or_else(|| format!("s4_trait_{}_{}", trait_name, method.r_method_name()));
        let receiver = &*method.receiver(ClassSystem::S4);
        lines.push(opts.member_origin(type_ident, trait_name, &method.ident));
        let ctx = TraitMethodContext::new(method, type_ident, trait_name)
            .with_impl_preconditions(opts.impl_preconditions);

        // Build full parameter list (x first, then others, then ...)
        let full_params = crate::r_class_formatter::instance_formals(
            &ctx.params,
            receiver,
            !method.no_dispatch_dots,
        );

        if method.owns_s4_generic && !opts.class_has_no_rd && (opts.internal || !opts.noexport) {
            let export = !opts.internal && !opts.noexport;
            lines.push(format!(
                r#".__MX_GENERIC_DOC__(kind="S4", generic="{generic_name}", class="{r_class}", export={export}, dispatch="{receiver}")"#
            ));
        }
        if method.generic.is_none() {
            // S4 generic roxygen (include @param tags from method doc comments)
            // S4 generic names are already type-qualified (s4_trait_TypeName_method)
            // so @name won't create duplicate aliases across types. The prose is a
            // `@description`, not a bare line (see the S3 generic above).
            let generic_roxygen = RoxygenBuilder::new()
                .description(format!(
                    "S4 generic for trait method `{}::{}`",
                    trait_name,
                    method.r_method_name()
                ))
                .name(&generic_name)
                .rdname(&type_str)
                .source(format!(
                    "Generated by miniextendr from `impl {} for {}`",
                    trait_name, type_ident
                ))
                .custom(format!("@param x A `{r_class}` object"))
                .custom("@param ... Additional arguments passed to methods");
            lines.extend(
                generic_roxygen
                    .export()
                    .build()
                    .into_iter()
                    .map(trait_doc_default),
            );
            push_param_tags(&mut lines, method);
        }
        // Define the generic unless it exists; an explicit `generic` may be
        // another package's. Also ends the `@importFrom` block above.
        lines.push(crate::miniextendr_impl::s4_class::s4_generic_guard(
            &generic_name,
            method.generic.is_some() && !method.owns_s4_generic,
            receiver,
        ));
        lines.push(String::new());

        // S4 method roxygen + definition (include @param tags from method doc
        // comments). The block sits on `methods::setMethod()`: roxygen2 names
        // it from the S4 method object, and a split page (#1438) still needs
        // a structural title or roxygen2 skips it.
        lines.extend(own_block_page_lines(
            method,
            &type_str,
            None,
            Some(&generic_name),
        ));
        if method.generic.is_some() && !joins_author_topic(method, &type_str) {
            lines.push(member_default(format!(
                "#' @param {receiver} A `{r_class}` object"
            )));
            if !method.no_dispatch_dots {
                lines.push(member_default(
                    "#' @param ... Additional arguments passed to methods",
                ));
            }
        }
        push_param_tags(&mut lines, method);
        lines.push(format!("#' @exportMethod {}", generic_name));

        let class_str = class_ref(ClassSystem::S4, type_ident);
        let signature = if method.receiver.is_some() {
            format!("c({receiver} = \"{class_str}\")")
        } else {
            format!("\"{class_str}\"")
        };
        lines.push(format!(
            "methods::setMethod(\"{generic_name}\", {signature}, function({full_params}) {{"
        ));
        // S4 objects store the ExternalPtr in x@ptr — extract it for .Call()
        lines.push(format!("  .ptr <- {receiver}@ptr"));
        let s4_call = ctx.instance_call(".ptr");
        ctx.emit_method_prelude(&mut lines, "  ", &method.r_method_name(), &full_params);
        lines.extend(ctx.method_body_lines(&s4_call, ClassSystem::S4));
        finish_instance_body(&mut lines, method, receiver);
        lines.push("})".to_string());
        lines.push(String::new());
    }

    push_flat_trait_members(&mut lines, type_ident, trait_name, methods, consts, opts);
    lines.join("\n")
}

/// S4 and S7 expose the same standalone trait functions. A constant
/// uses a zero-argument function so its native call runs only on demand.
fn push_flat_trait_members(
    lines: &mut Vec<String>,
    type_ident: &syn::Ident,
    trait_name: &syn::Ident,
    methods: &[TraitMethod],
    consts: &[TraitConst],
    opts: &TraitWrapperOpts,
) {
    use crate::r_wrapper_builder::{DotCallBuilder, RoxygenBuilder};

    let type_str = type_ident.to_string();
    let r_class = class_name(type_ident);
    let system = opts.class_system;
    for method in methods.iter().filter(|m| !m.has_self) {
        let r_name = method.r_method_name();
        lines.push(opts.member_origin(type_ident, trait_name, &method.ident));
        let ctx = TraitMethodContext::new(method, type_ident, trait_name)
            .with_impl_preconditions(opts.impl_preconditions);
        let fn_name = ctx.namespace_target(system);
        // The wrapper writer names the member when its name collides.
        lines.push(member_line(trait_name, &method.ident));

        // Static method roxygen. A `@describeIn` block is listed in its
        // destination's "Functions" section, whose own block titles the page,
        // so it carries no intro line that could title it instead.
        if !describes_in(method) {
            lines.push(method_intro(
                method,
                format!("#' Static trait method {trait_name}::{r_name}() for {r_class}"),
            ));
        }
        lines.extend(own_block_page_lines(
            method,
            &type_str,
            Some(&fn_name),
            None,
        ));
        // The block documents the plain function `Type_Trait_method`, whose
        // `\usage` lists every formal: `R CMD check` codoc needs each one
        // documented.
        push_method_param_docs(lines, &ctx, &type_str);
        lines.push("#' @export".to_string());

        let call = ctx.static_call();

        lines.push(format!(
            "{} <- function({}) {{",
            ctx.namespace_symbol(system),
            ctx.params
        ));
        ctx.emit_method_prelude(lines, "  ", &r_name, &ctx.params);
        lines.extend(ctx.method_body_lines(&call, system));
        lines.push("}".to_string());
        lines.push(String::new());
    }

    // Generate const wrappers as standalone functions (flat name, as above)
    for trait_const in consts {
        lines.push(opts.member_origin(type_ident, trait_name, &trait_const.ident));
        let const_name = &trait_const.ident;
        let const_str = const_name.to_string();
        let fn_name = trait_namespace_target(system, type_ident, trait_name, &const_str);
        lines.push(member_line(trait_name, const_name));

        let roxygen = RoxygenBuilder::new()
            .name(&fn_name)
            .rdname(&type_str)
            .export()
            .build();
        lines.extend(roxygen.into_iter().map(trait_doc_default));

        let c_ident = trait_const.c_wrapper_ident_string(type_ident, trait_name);
        let call = DotCallBuilder::new(&c_ident).build();

        lines.push(format!("{} <- function() {{", fn_name));
        let body = crate::method_return_builder::standalone_body(&call, ".val", "  ");
        lines.push(format!("  {body}"));
        lines.push("}".to_string());
        lines.push(String::new());
    }
}

/// Generate S7-style R wrapper code.
///
/// For `impl Counter for SimpleCounter`, generates:
/// - the class object in a local variable: `.s7_class_SimpleCounter <- SimpleCounter`
/// - S7 generic: `s7_trait_Counter_value <- S7::new_generic(...)` (if not exists)
/// - S7 method registration: `S7::method(s7_trait_Counter_value, .s7_class_SimpleCounter) <- ...`
/// - the fast-path shortcut `SimpleCounter_value(.mx_self, ...)`
///
/// Generic names are prefixed with `s7_trait_{Trait}_` to avoid collisions.
/// Static methods and constants are standalone functions named after
/// the class's R name and the trait, as on S4.
fn generate_trait_s7_r_wrapper(
    type_ident: &syn::Ident,
    trait_name: &syn::Ident,
    methods: &[TraitMethod],
    consts: &[TraitConst],
    opts: &TraitWrapperOpts,
) -> String {
    use crate::r_wrapper_builder::RoxygenBuilder;

    let mut lines = Vec::new();
    // The documentation page keeps the Rust name (#2144).
    let type_str = type_ident.to_string();
    let r_class = class_name(type_ident);
    let s7_class_var = format!(".s7_class_{r_class}");

    // Header comment
    lines.push(format!(
        "# S7 trait methods for {} implementing {}",
        type_ident, trait_name
    ));
    lines.push(format!(
        "# Generated by #[miniextendr(s7)] impl {} for {}",
        trait_name, type_ident
    ));
    lines.push(String::new());

    let instance_methods: Vec<_> = methods.iter().filter(|m| m.has_self).collect();
    if !instance_methods.is_empty() {
        // Use the S7 class itself for dispatch. A new_S3_class descriptor
        // would miss the package-qualified name of an S7 instance.
        lines.push("#' @importFrom S7 new_generic method S7_dispatch".to_string());
        lines.push(format!(
            "{s7_class_var} <- {}",
            class_ref(ClassSystem::S7, type_ident)
        ));
        lines.push(String::new());
    }

    // Generate S7 generics + methods for instance methods
    for method in &instance_methods {
        let generic_name = format!("s7_trait_{}_{}", trait_name, method.r_method_name());
        lines.push(opts.member_origin(type_ident, trait_name, &method.ident));
        let ctx = TraitMethodContext::new(method, type_ident, trait_name)
            .with_impl_preconditions(opts.impl_preconditions);
        // The wrapper writer names the member when its shortcut collides.
        lines.push(member_line(trait_name, &method.ident));

        // Build full parameter list (x first, then others, then ...)
        let full_params = crate::r_class_formatter::instance_formals(&ctx.params, "x", true);

        let shortcut_name = if method.no_shortcut {
            None
        } else {
            crate::miniextendr_impl::s7_class::s7_shortcut_name(&r_class, &method.r_method_name())
        };

        // S7 generic roxygen
        // Note: Don't include method-specific @param tags here since S7 methods
        // are assignments and won't appear in \usage, which would cause warnings
        // S7 generic names are already type-qualified so @name won't duplicate.
        // The prose is a `@description`, not a bare line (see the S3 generic).
        let generic_roxygen = RoxygenBuilder::new()
            .description(format!(
                "S7 generic for trait method `{}::{}`",
                trait_name,
                method.r_method_name()
            ))
            .name(&generic_name)
            .rdname(&type_str)
            .source(format!(
                "Generated by miniextendr from `impl {} for {}`",
                trait_name, type_ident
            ))
            .export()
            .build();
        lines.extend(generic_roxygen.into_iter().map(trait_doc_default));

        if shortcut_name.is_none() {
            crate::r_class_formatter::push_method_param_details(
                &mut lines,
                &generic_name,
                &full_params,
                &method.doc_tags,
            );
        }

        // S7 generic definition. An operator `r_name` makes the prefixed
        // generic non-syntactic (`s7_trait_Ops_[[`), so symbol positions are
        // backtick-quoted (#1475); string literals keep the bare name.
        let generic_symbol = crate::naming::r_def_name(&generic_name);
        lines.push(format!(
            "if (!exists(\"{generic_name}\", mode = \"function\")) {{"
        ));
        lines.push(format!(
            "  {generic_symbol} <- S7::new_generic(\"{generic_name}\", \"x\", function(x, ...) S7::S7_dispatch())"
        ));
        lines.push("}".to_string());
        lines.push(String::new());

        // S7 method definition
        lines.push(format!(
            "S7::`method<-`({}, {}, value = function({}) {{",
            generic_symbol, s7_class_var, full_params
        ));
        // S7 objects store the ExternalPtr in x@.ptr — extract it for .Call()
        lines.push("  .ptr <- x@.ptr".to_string());
        let s7_call = ctx.instance_call(".ptr");
        ctx.emit_method_prelude(&mut lines, "  ", &method.r_method_name(), &full_params);
        lines.extend(ctx.method_body_lines(&s7_call, ClassSystem::S7));
        finish_instance_body(&mut lines, method, "x");
        lines.push("})".to_string());
        lines.push(String::new());

        // Per-class fast-path dispatch shortcut (#987).
        //
        // Mirror the inherent-impl S7 shortcut (#982, see
        // `miniextendr_impl::s7_class`): alongside the trait generic, emit a
        // plain `<ClassName>_<method>(self, ...)` function that calls `.Call`
        // directly, bypassing `S7::S7_dispatch()`. The receiver is `.mx_self`
        // here (the generic names it `x`) and wired through `self@.ptr`.
        // `s7(no_shortcut)` opts a method out, and an operator `r_name` gets no
        // shortcut (see `s7_class::s7_shortcut_name`). `<ClassName>` is the
        // class's R name, as on the inherent shortcuts (#2285).
        if let Some(shortcut_name) = shortcut_name {
            let shortcut_formals =
                crate::r_class_formatter::instance_formals(&ctx.params, ".mx_self", true);
            let shortcut_call = ctx.instance_call(".mx_self@.ptr");

            // Roxygen: shared advisory prose + scaffolding. The shared @rdname
            // page (type_str) already carries the method's prose via the generic
            // block above, so only document `.mx_self` + each formal here to keep the
            // shortcut's \usage fully covered (no "undocumented argument" warning).
            //
            // A method-level `@rdname` naming another page or a `@describeIn`
            // sends the shortcut to a topic whose own block documents its
            // arguments (#1590): only the type page needs the structural `.mx_self` /
            // `...` lines, and the advisory's description would be a paragraph of
            // the topic's description that names no function. Its first line
            // stays as the block's title, which a page of the shortcut's own
            // (`@rdname` naming a new page) needs.
            let joined = joins_author_topic(method, &type_str);
            let advisory = crate::miniextendr_impl::s7_class::shortcut_advisory_lines(
                &method.r_method_name(),
                &r_class,
            );
            let advisory_len = if joined { 1 } else { advisory.len() };
            lines.extend(
                advisory
                    .into_iter()
                    .take(advisory_len)
                    .map(|line| method_intro(method, line)),
            );
            if !joined {
                lines.push(member_default(format!(
                    "#' @param .mx_self A `{r_class}` object."
                )));
            }
            push_param_tags(&mut lines, method);
            // Auto-document any formal lacking an explicit @param tag. `...` is
            // included so roxygen2 covers it (otherwise R CMD check warns about
            // an undocumented argument). Split on top-level commas only — a
            // naive `split(", ")` breaks a `mode = c("fast", "slow")` default
            // into a bogus `"slow")` formal (undocumented-argument warning). A
            // method that inherits its arguments (`@inheritParams`) gets no
            // filler, which would block the inheritance. A `choices(...)`
            // param's filler is its choice text.
            let fillers = !params_documented_elsewhere(method, &type_str);
            let choice_docs = ctx.choice_param_docs();
            for formal in crate::roxygen::split_r_formals(&shortcut_formals) {
                let pname = crate::roxygen::formal_name(formal);
                if joined || pname == ".mx_self" {
                    continue;
                }
                let documented = crate::roxygen::param_documented(&method.doc_tags, pname);
                if documented {
                    continue;
                }
                if pname == "..." {
                    let doc = if method.dots_policy.is_some() {
                        "#' @param ... Additional arguments checked by the method."
                    } else if crate::miniextendr_fn::dots_index(&method.sig.inputs).is_some() {
                        "#' @param ... Additional arguments passed to the method."
                    } else {
                        "#' @param ... Additional arguments; ignored by the fast-path shortcut."
                    };
                    lines.push(member_default(doc));
                } else if fillers {
                    let body = choice_docs
                        .get(pname)
                        .map_or("(undocumented)", String::as_str);
                    lines.push(member_default(format!("#' @param {pname} {body}")));
                }
            }
            lines.extend(own_block_page_lines(
                method,
                &type_str,
                Some(&shortcut_name),
                None,
            ));
            lines.extend(crate::roxygen::source_tag(format!(
                "Generated by miniextendr from `impl {} for {}` (`{}` shortcut)",
                trait_name,
                type_ident,
                method.r_method_name()
            )));
            lines.push("#' @export".to_string());

            lines.push(format!(
                "{} <- function({}) {{",
                shortcut_name, shortcut_formals
            ));
            ctx.emit_method_prelude(&mut lines, "  ", &method.r_method_name(), &shortcut_formals);
            lines.extend(ctx.method_body_lines(&shortcut_call, ClassSystem::S7));
            finish_instance_body(&mut lines, method, ".mx_self");
            lines.push("}".to_string());
            lines.push(String::new());
        }
    }

    push_flat_trait_members(&mut lines, type_ident, trait_name, methods, consts, opts);
    lines.join("\n")
}

/// Generate R6-style R wrapper code.
///
/// R6 classes are defined monolithically (all methods in `R6Class()`), so trait
/// methods cannot be injected into the class definition. Instead, both instance
/// and static trait methods live in the class-scoped `Type$Trait$name`
/// namespace (env-style) — the R6 generator object is an environment, so
/// `Type$Trait <- new.env()` attaches cleanly and `Type$Trait$method(x)`
/// resolves at the call site.
///
/// For `impl Counter for SimpleCounter`, generates:
/// - `SimpleCounter$Counter$value(x)`      -- instance method (takes the object)
/// - `SimpleCounter$Counter$increment(x)`  -- instance method
///
/// This class-qualified shape is collision-free by construction: two R6 impls
/// of one trait on different types no longer share an unqualified
/// `r6_trait_<Trait>_<method>` name (#1115). It also unifies R6 with the Env/S3
/// namespace shape (#1141) — R6 instance and static methods previously
/// disagreed on shape for no functional reason.
fn generate_trait_r6_r_wrapper(
    type_ident: &syn::Ident,
    trait_name: &syn::Ident,
    methods: &[TraitMethod],
    consts: &[TraitConst],
    opts: &TraitWrapperOpts,
) -> String {
    use crate::r_wrapper_builder::{DotCallBuilder, RoxygenBuilder};

    let mut lines = Vec::new();
    let type_str = type_ident.to_string();

    // Header comment
    lines.push(format!(
        "# R6 trait methods for {} implementing {}",
        type_ident, trait_name
    ));
    lines.push(format!(
        "# Generated by #[miniextendr(r6)] impl {} for {}",
        trait_name, type_ident
    ));
    lines.push("# Note: R6 trait methods live in the Type$Trait$method namespace".to_string());
    lines.push(String::new());

    // Separate instance methods from static methods
    let instance_methods: Vec<_> = methods.iter().filter(|m| m.has_self).collect();
    let static_methods: Vec<_> = methods.iter().filter(|m| !m.has_self).collect();

    // Create the trait namespace env up front — instance methods now live in it
    // too (not just static methods / consts).
    if binds_trait_namespace(ClassSystem::R6, methods, consts) {
        lines.push(format!(
            "{} <- new.env(parent = emptyenv())",
            trait_namespace_env(ClassSystem::R6, type_ident, trait_name)
        ));
        lines.push(String::new());
    }

    // Generate instance methods in the Type$Trait$ namespace
    for method in &instance_methods {
        lines.push(opts.member_origin(type_ident, trait_name, &method.ident));
        let ctx = TraitMethodContext::new(method, type_ident, trait_name)
            .with_impl_preconditions(opts.impl_preconditions);
        let target = ctx.namespace_target(ClassSystem::R6);

        // The injected receiver cannot collide with a Rust parameter.
        let full_params = if ctx.params.is_empty() {
            ".mx_self".to_string()
        } else {
            format!(".mx_self, {}", ctx.params)
        };

        lines.extend(r6_instance_body_lines(
            &ctx,
            &type_str,
            &target,
            &full_params,
        ));
        lines.extend(own_block_page_lines(
            method,
            &type_str,
            Some(&target),
            Some(&target),
        ));

        let call = ctx.instance_call(".ptr");

        lines.push(format!(
            "{} <- function({full_params}) {{",
            ctx.namespace_symbol(ClassSystem::R6)
        ));
        // R6 objects store the ExternalPtr in private$.ptr — extract it for .Call()
        lines.push("  .ptr <- .mx_self$.__enclos_env__$private$.ptr".to_string());
        ctx.emit_method_prelude(&mut lines, "  ", &method.r_method_name(), &full_params);
        lines.extend(ctx.method_body_lines(&call, ClassSystem::R6));
        finish_instance_body(&mut lines, method, ".mx_self");
        lines.push("}".to_string());
        lines.push(String::new());
    }

    // Generate static methods in Type$Trait$ namespace
    for method in &static_methods {
        let r_name = method.r_method_name();
        lines.push(opts.member_origin(type_ident, trait_name, &method.ident));
        let ctx = TraitMethodContext::new(method, type_ident, trait_name)
            .with_impl_preconditions(opts.impl_preconditions);
        let target = ctx.namespace_target(ClassSystem::R6);

        lines.push(method_intro(
            method,
            format!("#' Static trait method {}::{}()", trait_name, r_name),
        ));
        lines.extend(own_block_page_lines(method, &type_str, Some(&target), None));

        let call = ctx.static_call();

        lines.push(format!(
            "{} <- function({}) {{",
            ctx.namespace_symbol(ClassSystem::R6),
            ctx.params
        ));
        ctx.emit_method_prelude(&mut lines, "  ", &r_name, &ctx.params);
        lines.extend(ctx.method_body_lines(&call, ClassSystem::R6));
        lines.push("}".to_string());
        lines.push(String::new());
    }

    // Generate const wrappers in Type$Trait$ namespace
    for trait_const in consts {
        lines.push(opts.member_origin(type_ident, trait_name, &trait_const.ident));
        let const_name = &trait_const.ident;
        let const_str = const_name.to_string();
        let target = trait_namespace_target(ClassSystem::R6, type_ident, trait_name, &const_str);

        let roxygen = RoxygenBuilder::new()
            .name(target.clone())
            .rdname(&type_str)
            .build();
        lines.extend(roxygen.into_iter().map(trait_doc_default));

        let c_ident = trait_const.c_wrapper_ident_string(type_ident, trait_name);
        let call = DotCallBuilder::new(&c_ident).build();

        lines.push(format!("{target} <- function() {{"));
        let body = crate::method_return_builder::standalone_body(&call, ".val", "  ");
        lines.push(format!("  {body}"));
        lines.push("}".to_string());
        lines.push(String::new());
    }

    lines.join("\n")
}

/// The comment line before a trait member whose top-level R name the wrappers
/// build from the class (an S7 shortcut, an S4 or S7 static or constant):
/// `# Trait::member`. That name can collide with one the class's own impl
/// block binds once the class name is resolved, and the wrapper writer names
/// the member from this line then (`registry::member_line`, #2285), as it
/// does an inherent method from its `# Type::method (file:line:col)` line.
fn member_line(trait_name: &syn::Ident, member: &syn::Ident) -> String {
    format!("# {trait_name}::{member}")
}

/// Close an instance-method body (#1213).
///
/// A void method hands back its receiver (`x` / `self`) so calls chain under
/// the pipe; the receiver is returned visibly, like every other return. A
/// method whose declared return is `Invisible<..>` wraps its final expression
/// (the receiver, or the converted `.val` / classed value) in `invisible()`.
fn finish_instance_body(lines: &mut Vec<String>, method: &super::TraitMethod, receiver: &str) {
    if method.returns_unit() {
        lines.push(format!("  {receiver}"));
    }
    if method.is_invisible()
        && let Some(last) = lines.last_mut()
    {
        let expr = last.trim_start();
        let indent = &last[..last.len() - expr.len()];
        *last = format!("{indent}invisible({expr})");
    }
}
