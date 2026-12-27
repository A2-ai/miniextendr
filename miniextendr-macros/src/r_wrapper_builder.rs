//! Shared utilities for building R wrapper code.
//!
//! This module provides builders for constructing R function signatures and call arguments
//! consistently across both standalone functions and impl methods.
//!
//! ## Key Components
//!
//! - [`RArgumentBuilder`]: Builds R formals and `.Call()` arguments from Rust signatures
//! - [`DotCallBuilder`]: Formats `.Call()` invocations with proper argument handling
//! - [`RoxygenBuilder`]: Generates roxygen2 documentation tags
//!
//! ## Usage
//!
//! ```ignore
//! // Build R function signature
//! let formals = build_r_formals_from_sig(&method.sig, &r_formals, &defaults);
//! let call_args = build_r_call_args_from_sig(&method.sig, &r_formals, absent_formals);
//!
//! // Build .Call() invocation
//! let call = DotCallBuilder::new("C_MyType__method")
//!     .with_self("self")
//!     .with_args(&["x", "y"])
//!     .build();
//!
//! // Build roxygen tags
//! let tags = RoxygenBuilder::new("MyType")
//!     .name("method")
//!     .rdname("MyType")
//!     .export()
//!     .build();
//! ```

/// Normalizes a Rust argument name (its [`crate::naming::ident_name`], no
/// `r#`) for R.
///
/// - Leading `_` → stripped (Rust convention for unused params)
/// - Leading `__` → stripped
/// - Otherwise → unchanged
///
/// # Examples
/// - `_x` → `x`
/// - `_to` → `to`
/// - `__field` → `field`
/// - `value` → `value`
///
/// Note: We strip underscores rather than prefixing "unused" because R callers
/// (like vctrs) may use named arguments that must match the original name.
///
/// This is the R formal of a parameter without a declared `r_name = ".."`
/// only: R-facing names come from [`Formals::of`], which applies it.
pub fn normalize_r_arg_string(name: &str) -> String {
    let normalized = name.trim_start_matches('_');
    if normalized.is_empty() {
        "arg".to_string()
    } else {
        normalized.to_string()
    }
}

/// The R formal of each parameter of one signature (#1842).
///
/// A parameter declared with `r_name = "conf.int"` (a standalone function's
/// per-parameter option, a method's `r_name(conf_int = "conf.int")`) has that
/// formal; every other one has [`normalize_r_arg_string`] of its Rust name.
/// [`Formals::of`] is the one place that rule lives: every site that writes a
/// parameter's name into R text (the formals, the `.Call()` arguments, the
/// argument checks and their errors, `e$param` of a conversion error, the
/// `@param` lines) asks it. Maps keyed by Rust name (the per-parameter
/// options) stay keyed by Rust name, and so do the `match_arg` placeholders,
/// which the wrapper writer replaces before R reads them.
///
/// A declared formal may hold a `.`, which no Rust identifier can, so it is
/// only ever a string: never an identifier, and never part of one.
#[derive(Clone, Debug, Default)]
pub(crate) struct Formals {
    /// The declared formals, keyed by Rust parameter name
    /// ([`crate::naming::ident_name`]), each with the literal that declared
    /// it (where its errors point).
    declared: std::collections::HashMap<String, syn::LitStr>,
}

impl Formals {
    /// The formals the per-parameter options of one signature declare.
    pub(crate) fn from_param_attrs(
        per_param: &std::collections::HashMap<String, crate::miniextendr_fn::ParamAttrs>,
    ) -> Self {
        Self {
            declared: per_param
                .iter()
                .filter_map(|(name, attrs)| Some((name.clone(), attrs.formal.clone()?)))
                .collect(),
        }
    }

    /// The R formal of the parameter whose Rust name is `rust_name`: its
    /// declared formal, else the name without leading underscores.
    pub(crate) fn of(&self, rust_name: &str) -> String {
        match self.declared.get(rust_name) {
            Some(formal) => formal.value(),
            None => normalize_r_arg_string(rust_name),
        }
    }

    /// [`Self::of`] the parameter `ident` (`r#` dropped).
    pub(crate) fn of_ident(&self, ident: &syn::Ident) -> String {
        self.of(&crate::naming::ident_name(ident))
    }

    /// The literal that declared the formal of `rust_name`, if one did.
    pub(crate) fn declared(&self, rust_name: &str) -> Option<&syn::LitStr> {
        self.declared.get(rust_name)
    }

    /// `map` with each key, a Rust parameter name, replaced by that
    /// parameter's R formal: for maps keyed by Rust name (a function's
    /// `default = ".."`, a method's `defaults(p = "..")`) that feed a builder
    /// keyed by R formal.
    pub(crate) fn rekey<V>(
        &self,
        map: impl IntoIterator<Item = (String, V)>,
    ) -> std::collections::HashMap<String, V> {
        map.into_iter()
            .map(|(rust_name, value)| (self.of(&rust_name), value))
            .collect()
    }
}

/// The R names a declared formal must not take, beyond R's own syntax rules:
/// the names the generated wrapper binds or reads in the function's frame
/// (#1842). Another dotted name is the framework's only when it starts with
/// one of [`FRAMEWORK_FORMAL_PREFIXES`].
const FRAMEWORK_FORMALS: &[(&str, &str)] = &[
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
    (
        ".Generic",
        "is bound by R's S3 dispatch in a method's frame",
    ),
    (".Class", "is bound by R's S3 dispatch in a method's frame"),
    (".Method", "is bound by R's S3 dispatch in a method's frame"),
    (".Group", "is bound by R's S3 dispatch in a method's frame"),
    (
        ".GenericCallEnv",
        "is bound by R's S3 dispatch in a method's frame",
    ),
    (
        ".GenericDefEnv",
        "is bound by R's S3 dispatch in a method's frame",
    ),
];

/// Prefixes of the R names the framework generates (locals such as
/// `.mx_call` and `.mx_self`, the wrappers preamble's `.miniextendr_*`
/// helpers, the `.rdata_*` helpers `#[derive(ExternalPtr)]` writes for a
/// sidecar, the write-time `.__MX_*` placeholders): a declared formal starting
/// with one is refused.
const FRAMEWORK_FORMAL_PREFIXES: &[&str] = &[".mx_", ".miniextendr_", ".rdata_", ".__MX_"];

/// Why `formal` can't be a declared formal, or `None` when it can: it must be
/// a syntactic R name ([`crate::naming::is_syntactic_r_name`]: letters,
/// digits, `.` and `_`, not starting with a digit, `_` or `.` and a digit, and
/// not a reserved word), not `...` or `..1` (R's dots), and none of the names
/// the generated wrapper binds itself ([`FRAMEWORK_FORMALS`],
/// [`FRAMEWORK_FORMAL_PREFIXES`]).
pub(crate) fn declared_formal_problem(formal: &str) -> Option<String> {
    if formal.is_empty() {
        return Some("is empty".to_string());
    }
    if formal.starts_with("..") {
        return Some(
            "is R's `...` or one of its elements (`..1`, `..2`, ...), not an argument name"
                .to_string(),
        );
    }
    if crate::naming::is_r_reserved_word(formal) {
        return Some("is an R reserved word".to_string());
    }
    if !crate::naming::is_syntactic_r_name(formal) {
        return Some(
            "is not a syntactic R name: it must start with a letter, or with a `.` that is not \
             followed by a digit, and hold only ASCII letters, digits, `.` and `_`"
                .to_string(),
        );
    }
    if let Some((_, role)) = FRAMEWORK_FORMALS.iter().find(|(name, _)| *name == formal) {
        return Some(format!("{role}, so the generated wrapper can't take it"));
    }
    FRAMEWORK_FORMAL_PREFIXES
        .iter()
        .find(|prefix| formal.starts_with(*prefix))
        .map(|prefix| {
            format!(
                "starts with `{prefix}`, a prefix of the names the framework generates, so \
                 the generated wrapper can't take it"
            )
        })
}

/// Check the names a signature gives the generated code, before any wrapper is
/// generated: each parameter's Rust name
/// ([`check_parameter_name`](crate::naming::check_parameter_name)) and the R
/// formals.
///
/// Each parameter becomes its formal ([`Formals::of`]: the declared
/// `r_name = ".."`, else [`normalize_r_arg_string`] of its name); the `&Dots`
/// parameter becomes `...`, wherever it sits, and is skipped. A formal must be
/// an R name (not a reserved word such as `if` or `in`, not starting with a
/// digit; a declared one must pass [`declared_formal_problem`]), distinct
/// from the others (`x` and `_x` both become `x`), and not one of the
/// `reserved` names the generated wrapper binds itself (a method's receiver,
/// R6's `self` and `private`), each paired with what it is. Any of these would
/// break the wrapper: a parse error in the wrappers file, or a parameter that
/// hides the object the method works on.
///
/// Every case is a compile error rather than a rename: callers pass arguments
/// by name, so the R formal has to stay the parameter's own name unless the
/// author declares another. An error points at the declaring literal for a
/// declared formal, else at the parameter. Every problem of the signature is
/// reported, in one combined error.
pub(crate) fn check_r_formals(
    inputs: &syn::punctuated::Punctuated<syn::FnArg, syn::token::Comma>,
    formals: &Formals,
    reserved: &[(String, String)],
) -> syn::Result<()> {
    let mut errors: Option<syn::Error> = None;
    let mut push = |error: syn::Error| match errors.as_mut() {
        Some(all) => all.combine(error),
        None => errors = Some(error),
    };
    let dots_index = crate::miniextendr_fn::dots_index(inputs);
    for (index, input) in inputs.iter().enumerate() {
        if let syn::FnArg::Typed(pat_type) = input
            && let syn::Pat::Ident(pat_ident) = pat_type.pat.as_ref()
            // The macro's own name for unnamed dots (`_: ...`).
            && !(dots_index == Some(index) && pat_ident.ident == "__miniextendr_dots")
            && let Err(error) = crate::naming::check_parameter_name(&pat_ident.ident)
        {
            push(error);
        }
    }
    let mut seen: std::collections::HashMap<String, &syn::Ident> = std::collections::HashMap::new();
    for (formal, ident) in r_formal_names(inputs, formals) {
        let declared = formals.declared(&crate::naming::ident_name(ident));
        let problem = if let Some(lit) = declared {
            declared_formal_problem(&formal).map(|problem| (lit.span(), problem))
        } else if crate::naming::is_r_reserved_word(&formal) {
            Some((
                ident.span(),
                format!(
                    "is an R reserved word, so the generated R wrapper would not parse. \
                     Rename the parameter (for example `{formal}_`)"
                ),
            ))
        } else if formal.starts_with(|c: char| c.is_ascii_digit()) {
            Some((
                ident.span(),
                "starts with a digit, so the generated R wrapper would not parse. \
                 Rename the parameter so that, without its leading underscores, it \
                 starts with a letter"
                    .to_string(),
            ))
        } else {
            None
        };
        let problem = problem.or_else(|| {
            reserved
                .iter()
                .find(|(name, _)| *name == formal)
                .map(|(_, role)| {
                    let fix = if declared.is_some() {
                        "Declare another formal"
                    } else {
                        "Rename the parameter"
                    };
                    (
                        declared.map_or(ident.span(), syn::LitStr::span),
                        format!("{role}. {fix}"),
                    )
                })
        });
        if let Some((span, problem)) = problem {
            let becomes = if declared.is_some() {
                "is declared as"
            } else {
                "becomes"
            };
            push(syn::Error::new(
                span,
                format!(
                    "parameter `{ident}` {becomes} the R argument `{formal}`, which {problem}."
                ),
            ));
            continue;
        }
        if let Some(first) = seen.insert(formal.clone(), ident) {
            let span = declared.map_or(ident.span(), syn::LitStr::span);
            let how = if declared.is_some()
                || formals
                    .declared(&crate::naming::ident_name(first))
                    .is_some()
            {
                "a declared `r_name` names the R argument"
            } else {
                "the R name drops leading underscores"
            };
            push(syn::Error::new(
                span,
                format!(
                    "parameters `{first}` and `{ident}` both become the R argument `{formal}` \
                     ({how}), and R rejects a repeated argument name. Rename one of them."
                ),
            ));
        }
    }
    errors.map_or(Ok(()), Err)
}

/// The R formal each parameter of a signature becomes, with the parameter's
/// ident: [`Formals::of`] its name. The `&Dots` / `LazyDots` parameter becomes
/// `...` wherever it sits and is skipped, as are receivers, non-ident patterns
/// and an `NArgs` parameter, which is no formal (#1860).
///
/// [`check_r_formals`] checks these names, and the shadowing pass
/// ([`formal_names`](crate::r_shadowing::formal_names)) qualifies the calls
/// they would shadow, so the two agree on what each formal is named.
pub(crate) fn r_formal_names<'a>(
    inputs: &'a syn::punctuated::Punctuated<syn::FnArg, syn::token::Comma>,
    formals: &'a Formals,
) -> impl Iterator<Item = (String, &'a syn::Ident)> {
    let dots_index = crate::miniextendr_fn::dots_index(inputs);
    inputs.iter().enumerate().filter_map(move |(idx, input)| {
        let syn::FnArg::Typed(pat_type) = input else {
            return None;
        };
        if Some(idx) == dots_index || crate::type_inspect::is_nargs_marker(&pat_type.ty) {
            return None;
        }
        let syn::Pat::Ident(pat_ident) = pat_type.pat.as_ref() else {
            return None;
        };
        let ident = &pat_ident.ident;
        Some((formals.of_ident(ident), ident))
    })
}

/// Split a comma-separated choices list (as given to `choices(param = "a, b, c")`)
/// into individual trimmed entries. Surrounding double-quotes are tolerated so
/// users can spell the list either way: `"a, b"` or `"\"a\", \"b\""`.
///
/// Shared by the inherent-impl (`miniextendr_impl.rs`) and trait-impl
/// (`miniextendr_impl_trait/vtable.rs`) `choices(...)` attribute parsers so the
/// two independently-maintained parsers can't drift on quoting/whitespace rules.
pub(crate) fn split_choice_list(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .map(|s| {
            s.strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .unwrap_or(s)
        })
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Builder for R function formal parameters and call arguments.
///
/// Handles:
/// - R formals: the declared `r_name = ".."` (#1842), else the Rust name
///   without leading underscores (`_x` → `x`)
/// - Unit type defaults (`()` → `= NULL`)
/// - Dots: the `&Dots` parameter is `...` in the formals and `list(...)` in
///   the call arguments, at its own position in the signature; a `LazyDots`
///   parameter is `...` too, and `environment()` in the call arguments, which
///   passes the dots unforced (#1892)
/// - The argument count: an `NArgs` parameter is no formal and `nargs()` in
///   the call arguments, at its own position (#1860)
/// - Consistent formatting across function and method wrappers
pub struct RArgumentBuilder<'a> {
    /// The function's input parameters from the parsed Rust signature.
    inputs: &'a syn::punctuated::Punctuated<syn::FnArg, syn::token::Comma>,
    /// Position of the `&Dots` / `LazyDots` parameter in `inputs` (receiver
    /// included, the way both build loops count). Its Rust name never reaches
    /// R: the formal is always plain `...`.
    dots_index: Option<usize>,
    /// Which `...` type it is: what the call arguments pass at its position.
    dots_kind: Option<crate::miniextendr_fn::DotsKind>,
    /// If true, skip the first parameter (used for `self`/`&self` in method wrappers,
    /// since the self argument is handled separately by [`DotCallBuilder::with_self`]).
    skip_first: bool,
    /// Account for an intervening S4 / S7 dispatch frame for `Quoted`.
    method: bool,
    /// Parameter default values from `#[miniextendr(default = "...")]` attributes.
    /// Keys are R formals ([`Formals::of`]), values are R expressions emitted
    /// verbatim (e.g., `"1L"`, `"c(1, 2, 3)"`, `"NULL"`).
    defaults: std::collections::HashMap<String, String>,
    /// The R formals of the single-choice `Missing<..>` parameters that read
    /// a value `identical()` to their formal as omitted (#2152), whose
    /// prelude binds [`absent_flag`] (see
    /// [`crate::miniextendr_fn::ParamAttrs::reads_formal_as_absent`]).
    absent_formals: std::collections::HashSet<String>,
    /// The R formal of each parameter (#1842).
    formals: Formals,
}

impl<'a> RArgumentBuilder<'a> {
    /// Create a new builder for the given function inputs.
    pub fn new(inputs: &'a syn::punctuated::Punctuated<syn::FnArg, syn::token::Comma>) -> Self {
        let dots_index = crate::miniextendr_fn::dots_index(inputs);
        let dots_kind = dots_index.and_then(|idx| match &inputs[idx] {
            syn::FnArg::Typed(pt) => crate::miniextendr_fn::dots_kind(pt.ty.as_ref()),
            syn::FnArg::Receiver(_) => None,
        });
        Self {
            inputs,
            dots_index,
            dots_kind,
            skip_first: false,
            method: false,
            defaults: std::collections::HashMap::new(),
            absent_formals: std::collections::HashSet::new(),
            formals: Formals::default(),
        }
    }

    /// An inherent method's signature has already lost its receiver.
    pub fn for_method(mut self) -> Self {
        self.method = true;
        self
    }

    /// Name each parameter by its R formal (#1842): the declared
    /// `r_name = ".."`, else the normalized Rust name (the default). The
    /// keys of [`Self::with_defaults`] and [`Self::with_absent_formals`] are
    /// these formals.
    pub fn with_formals(mut self, formals: Formals) -> Self {
        self.formals = formals;
        self
    }

    /// Add the `Missing<..>` choice parameters that read a value `identical()`
    /// to their formal as omitted (#2152), by R formal (see
    /// [`crate::miniextendr_fn::absent_formals_by_r_name`]). Their call
    /// arguments read the [`absent_flag`] that the wrapper's prelude binds
    /// ([`CallAttribution::match_arg_lines`]), so pass them only for a body
    /// that runs the prelude.
    pub fn with_absent_formals(
        mut self,
        absent_formals: std::collections::HashSet<String>,
    ) -> Self {
        self.absent_formals = absent_formals;
        self
    }

    /// Add parameter defaults from `#[miniextendr(default = "...")]` attributes.
    ///
    /// Keys are R formals (see [`Self::with_formals`]; without a declared
    /// formal, the Rust name without leading underscores), values are R
    /// expression strings emitted verbatim into formals.
    pub fn with_defaults(mut self, defaults: std::collections::HashMap<String, String>) -> Self {
        self.defaults = defaults;
        self
    }

    /// Skip the first parameter (for instance methods with `self`).
    pub fn skip_first(mut self) -> Self {
        self.skip_first = true;
        self
    }

    /// Build R formal parameters string (for function signature).
    ///
    /// # Returns
    /// Comma-separated parameter list, e.g., `"x, y = NULL, ..."`
    ///
    /// This method handles R-style defaults (like `1L`, `c(1,2,3)`) that aren't
    /// valid Rust syntax by outputting them directly as strings.
    pub fn build_formals(&self) -> String {
        let mut formals = Vec::new();

        for (idx, input) in self.inputs.iter().enumerate() {
            // Skip first if requested (for self in methods)
            if self.skip_first && idx == 0 {
                continue;
            }

            let pat_type = match input {
                syn::FnArg::Typed(pt) => pt,
                syn::FnArg::Receiver(_) => continue, // Skip self receivers
            };

            // The dots, at their own position. In R, `...` takes no name or
            // default, so the Rust binding never shows: the formal is `...`.
            if Some(idx) == self.dots_index {
                formals.push("...".to_string());
                continue;
            }

            // The argument count (#1860) is no formal: the call arguments pass
            // `nargs()` in its place.
            if crate::type_inspect::is_nargs_marker(&pat_type.ty) {
                continue;
            }

            // The parameter's R formal (#1842)
            let formal = match pat_type.pat.as_ref() {
                syn::Pat::Ident(pat_ident) => self.formals.of_ident(&pat_ident.ident),
                _ => continue,
            };

            // Check for user-specified default value
            if let Some(default_val) = self.defaults.get(&formal) {
                // User provided default via #[miniextendr(default = "...")]
                // Output directly as string - supports R-style defaults like "1L", "c(1,2,3)"
                formals.push(format!("{} = {}", formal, default_val));
                continue;
            }

            // Add default for unit types
            match pat_type.ty.as_ref() {
                syn::Type::Tuple(t) if t.elems.is_empty() => {
                    formals.push(format!("{} = NULL", formal));
                }
                _ => {
                    formals.push(formal);
                }
            }
        }

        formals.join(", ")
    }

    /// Build R call arguments string (for `.Call()` invocation).
    ///
    /// # Returns
    /// Comma-separated argument list, e.g., `"x, y, list(...)"` (or
    /// `"x, y, environment()"` for a `LazyDots` parameter)
    pub fn build_call_args(&self) -> String {
        self.build_call_args_vec().join(", ")
    }

    /// Build R call arguments as a `Vec<String>`.
    ///
    /// Each element is a single argument expression. A `&Dots` parameter
    /// becomes `"list(...)"`, which captures the variadic args as an R list for
    /// the `.Call()` interface; a `LazyDots` parameter becomes
    /// `"environment()"`, the wrapper's own frame, whose `...` binding holds
    /// the dots unforced (#1892).
    pub fn build_call_args_vec(&self) -> Vec<String> {
        let mut call_args = Vec::new();

        for (idx, input) in self.inputs.iter().enumerate() {
            // Skip first if requested (for self in methods)
            if self.skip_first && idx == 0 {
                continue;
            }

            let syn::FnArg::Typed(pat_type) = input else {
                continue;
            };

            // The dots, at their own position: the formal is plain `...`, so
            // the argument is `list(...)` for `&Dots` and `environment()` for
            // `LazyDots` (#1892). `.Call()` evaluates its arguments in the
            // wrapper's frame, so `environment()` is that frame, and nothing in
            // `...` is forced on the way in.
            if Some(idx) == self.dots_index {
                let kind = self
                    .dots_kind
                    .unwrap_or(crate::miniextendr_fn::DotsKind::Forced);
                call_args.push(kind.r_call_arg().to_string());
                continue;
            }

            // The argument count (#1860): the wrapper's own `nargs()`, which
            // the C wrapper converts like any argument. `.Call()` evaluates
            // its arguments in the wrapper's frame, so `nargs()` counts the
            // wrapper's call as typed.
            if crate::type_inspect::is_nargs_marker(&pat_type.ty) {
                call_args.push("nargs()".to_string());
                continue;
            }

            // The parameter's R formal (#1842)
            let formal = match pat_type.pat.as_ref() {
                syn::Pat::Ident(pat_ident) => self.formals.of_ident(&pat_ident.ident),
                _ => continue,
            };

            // `Quoted` / `Quosure` (also under `Missing<..>`, #1835): the
            // argument unevaluated, behind the same missing-argument sentinel
            // as `Missing<T>`. Neither branch forces it. A `default` on
            // `Missing<..>` only writes the formal: `missing()` is `TRUE` for
            // an omitted argument with a default, so the default is never
            // evaluated.
            if let Some(param) = crate::type_inspect::unevaluated_param(pat_type.ty.as_ref()) {
                call_args.push(param.kind.r_call_arg(&formal, self.method));
                continue;
            }

            // `Missing<T>`: forward true missingness as the `R_MissingArg`
            // sentinel, produced *at the argument position*. A binding holding
            // the sentinel errors on symbol lookup ("argument is missing, with
            // no default"), so the former `if (missing(x)) x <- quote(expr=)`
            // prelude broke every truly-missing call. A `default` on it
            // (#2161) only writes the formal: `missing()` is `TRUE` for an
            // omitted argument with a default, so the default is never
            // evaluated, and a supplied value, the default's own included, is
            // `Present`. A single-choice parameter also forwards the
            // sentinel for a value `identical()` to its formal (#2152): the
            // default shown in the usage line means the same as leaving it
            // out. Its prelude compared the argument once, before matching it,
            // and kept the answer in `absent_flag(p)`; comparing here, after
            // the match, would read every match of a one-choice list as the
            // formal (#2182).
            if is_missing_type(pat_type.ty.as_ref()) {
                let p = formal;
                call_args.push(if self.absent_formals.contains(&p) {
                    format!("if ({}) quote(expr=) else {p}", absent_flag(&p))
                } else {
                    format!("if (missing({p})) quote(expr=) else {p}")
                });
                continue;
            }

            call_args.push(formal);
        }

        call_args
    }
}

/// Build R formal parameters from a Rust function signature, with optional defaults.
///
/// Automatically skips `self`/`&self` receivers. `Missing<T>` parameters without
/// user-provided defaults appear as bare formals (no default value); the
/// `R_MissingArg` sentinel forwarding is emitted inline in the `.Call()` args
/// (see [`RArgumentBuilder::build_call_args_vec`]).
///
/// Returns a comma-separated string of R formals, e.g., `"x, y = NULL, ..."`.
/// `formals` names each parameter (see [`RArgumentBuilder::with_formals`]),
/// and `defaults` is keyed by those formals.
pub(crate) fn build_r_formals_from_sig(
    sig: &syn::Signature,
    formals: &Formals,
    defaults: &std::collections::HashMap<String, String>,
) -> String {
    let mut builder = RArgumentBuilder::new(&sig.inputs).with_formals(formals.clone());
    if matches!(sig.inputs.first(), Some(syn::FnArg::Receiver(_))) {
        builder = builder.skip_first();
    }
    builder = builder.with_defaults(defaults.clone());
    builder.build_formals()
}

/// Build R `.Call()` arguments from a Rust function signature.
///
/// Automatically skips `self`/`&self` receivers (those are passed separately
/// via [`DotCallBuilder::with_self`]). `&Dots` becomes `list(...)`, `LazyDots`
/// `environment()`. `absent_formals` are the choice parameters that read a
/// value `identical()` to their formal as omitted (see
/// [`RArgumentBuilder::with_absent_formals`]).
///
/// Returns a comma-separated string of R call arguments, e.g., `"x, y, list(...)"`.
/// `formals` names each parameter, as in [`build_r_formals_from_sig`].
pub(crate) fn build_r_call_args_from_sig(
    sig: &syn::Signature,
    formals: &Formals,
    absent_formals: std::collections::HashSet<String>,
) -> String {
    let mut builder = RArgumentBuilder::new(&sig.inputs)
        .for_method()
        .with_formals(formals.clone())
        .with_absent_formals(absent_formals);
    if matches!(sig.inputs.first(), Some(syn::FnArg::Receiver(_))) {
        builder = builder.skip_first();
    }
    builder.build_call_args()
}

/// The local that holds whether the single-choice `Missing<..>` parameter
/// with R formal `formal` reads as omitted (#2182): `.mx_absent_<formal>`.
/// The prelude binds it right before the parameter's check
/// ([`CallAttribution::match_arg_lines`]), the check is skipped when it is
/// `TRUE`, and the `.Call()` argument forwards the missing-argument sentinel
/// for it ([`RArgumentBuilder::with_absent_formals`]). A declared formal can't
/// start with `.mx_` ([`declared_formal_problem`]) and a Rust name can't start
/// with `.`, so no formal takes its name.
pub(crate) fn absent_flag(formal: &str) -> String {
    format!(".mx_absent_{formal}")
}

/// The two prelude lines that read the R option `key` for the choice
/// parameter with R formal `formal` when its argument is omitted or `NULL`
/// (#2254). A set option replaces the argument and binds
/// `.mx_option_<formal>` to its label, `` `options(<key>)` ``, which the
/// parameter's guards and choice check name in place of the argument. An
/// unset one binds `NULL` and leaves the formal alone: `missing()` still
/// matters to `Missing<T>`, and an explicit `NULL` can differ from omission.
///
/// `is.null(<formal>)` evaluates a supplied argument, so the lines sit where
/// the parameter is evaluated anyway: in front of its first explicit guard
/// ([`crate::r_preconditions::PreconditionOutput::guards_with_options`]), or
/// of its choice check when it has no guard
/// ([`CallAttribution::match_arg_lines`]). An earlier parameter is then
/// refused before a later argument is evaluated.
pub(crate) fn option_read_lines(formal: &str, key: &str) -> [String; 2] {
    let option = crate::naming::r_string_escape(key);
    let name = crate::naming::r_string_escape(&crate::naming::r_namespace_name(key));
    [
        format!(
            ".mx_option <- if (missing({formal}) || is.null({formal})) base::getOption(\"{option}\")"
        ),
        format!(
            ".mx_option_{formal} <- if (!is.null(.mx_option)) {{ {formal} <- .mx_option; \"`options({name})`\" }}"
        ),
    ]
}

// region: Missing<T> detection for automatic defaults

/// Check if a type is `Missing<T>` by examining the last path segment.
///
/// `Missing<T>` is the miniextendr wrapper for R's "missing argument" concept,
/// allowing Rust functions to accept optional arguments that R callers can omit.
pub(crate) fn is_missing_type(ty: &syn::Type) -> bool {
    match ty {
        syn::Type::Path(tp) => tp
            .path
            .segments
            .last()
            .map(|s| s.ident == "Missing")
            .unwrap_or(false),
        _ => false,
    }
}

// endregion

// region: DotCallBuilder - .Call() invocation formatting

/// Which frame a generated wrapper hands to `.Call(.., .call = ..)` and uses as
/// the raise fallback (`.miniextendr_raise_condition(.val, <default>)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CallAttribution {
    /// `.call = sys.call()`: the wrapper's own call, as written (default).
    #[default]
    Wrapper,
    /// `.call = .mx_call`, where the wrapper body first binds
    /// `.mx_call <- .miniextendr_caller_call()`: the caller's call as written,
    /// resolved by the preamble helper in `miniextendr-api/src/registry.rs`
    /// (one line per wrapper since #1552, four before). The helper looks two
    /// frames up the calling chain for the wrapper's caller. It falls back to
    /// the wrapper's own call when there is no parent frame (top level) or the
    /// parent frame is not a closure: `eval()`'d code such as a testthat block
    /// or `source()` has the `eval` primitive as its frame function, whose call
    /// names `eval`. For a `noexport` entry point behind a hand-written R
    /// function (`#[miniextendr(noexport, call = caller)]`).
    ///
    /// A standalone wrapper with this attribution also takes a trailing
    /// `.call = NULL` formal ([`CallAttribution::formal`], #1613), which the
    /// prelude hands to the helper: a hand-written helper sitting between the
    /// public function and the entry point passes its own caller's frame
    /// (`call = parent.frame()` in the helper's formals, `.call = call` in its
    /// body), and the condition names the public function. `.call` also takes a
    /// call object, used as is. S3 methods keep the zero-argument prelude: a
    /// trailing formal would break generic/method consistency.
    Caller,
    /// `.call = .mx_call`, where the wrapper body first binds
    /// `.mx_call <- if (is.null(.call)) sys.call() else
    /// .miniextendr_caller_call(.call, own = TRUE)`: the wrapper's own call,
    /// as for [`CallAttribution::Wrapper`], unless the caller passes another
    /// as the trailing `.call = NULL` formal (#1834). Selected by
    /// `#[miniextendr(call_arg)]` on a standalone function, exported or not:
    /// an R function composing exported functions (applying them through
    /// `do.call()`, say) passes `.call = environment()` and every condition
    /// names its own call. The helper resolves a frame or a call as under
    /// [`CallAttribution::Caller`]; a frame no closure owns gives the
    /// wrapper's own call. The success path without `.call` costs one
    /// `is.null()`. Never parsed from `call = ...`: it is `wrapper`
    /// attribution plus the formal, so a `Call` marker reads the resolved
    /// call.
    Argument,
    /// `.call = FALSE`: no call at all (#1851). Selected by
    /// `#[miniextendr(call = none)]` on a standalone function, an impl block
    /// or one of its methods. The crate default `call_attribution = "none"`
    /// applies only to standalone functions. Every condition the wrapper
    /// raises then has a `NULL` `conditionCall()`, like R's `call. = FALSE`:
    /// the R-side checks and the `match_arg` helpers are passed `NULL`, the
    /// slot carries `FALSE`, the marker the raise helper already reads as "no
    /// call" (what `call = none` on a condition macro writes, see
    /// `ConditionCall::None`), and the raise fallback is `NULL`. There is no
    /// marker spelling: a `Call` / `CallerCall` parameter receives the call,
    /// and this attribution has none, so either one is a compile error with
    /// it, as is `call_arg` (whose `.call` would have nothing to replace).
    NoCall,
    /// `.call = environment()`: the wrapper's own frame, turned into a call
    /// only when a condition is raised (#1851). The attribution of every
    /// generated S3 method that would otherwise be `wrapper`: a standalone
    /// `s3(...)` function, an impl-block or trait `s3` / `vctrs` method
    /// ([`CallAttribution::for_s3_method`]). The raise helper and
    /// `.miniextendr_arg_error` resolve the frame with
    /// `.miniextendr_frame_call` (`miniextendr-api/src/registry.rs`), which
    /// names the generic the user called when R dispatched the method
    /// (`.Generic` is bound in the frame: `summary(x, a = 1)` for
    /// `summary.cls(x, a = 1)`, `x[i]` for `` `[.cls`(x, i) ``) and writes a
    /// replacement generic's call as the assignment, `x$name <- value`,
    /// without the value R passed. A direct call of the method keeps the
    /// method's name. The success path evaluates `environment()` instead of
    /// `sys.call()`, the same cost; the rewrite runs only on a raise.
    Generic,
    /// `.call = .mx_call`, where the wrapper body first binds
    /// `.mx_call <- .miniextendr_frame_call(environment())`: the
    /// [`CallAttribution::Generic`] call resolved before the `.Call()`, for an
    /// S3 method with a `Call` parameter, whose C wrapper binds it from the
    /// slot and so needs a call object there (#1851). Costs the frame scan on
    /// every call, so only the marker selects it.
    GenericEager,
}

impl CallAttribution {
    /// The spelling shared by the attribute (`call = wrapper | caller | none`)
    /// and the crate default (`call_attribution = "wrapper" | "caller" |
    /// "none"`).
    pub fn parse_name(name: &str) -> Option<Self> {
        match name {
            "wrapper" => Some(CallAttribution::Wrapper),
            "caller" => Some(CallAttribution::Caller),
            "none" => Some(CallAttribution::NoCall),
            _ => None,
        }
    }

    /// The attribute spelling of this attribution. [`CallAttribution::Argument`]
    /// is `wrapper` attribution with the `call_arg` option, and the two S3
    /// forms are `wrapper` attribution on a dispatched method, so all three
    /// share `wrapper`'s spelling.
    pub fn name(self) -> &'static str {
        match self {
            CallAttribution::Wrapper
            | CallAttribution::Argument
            | CallAttribution::Generic
            | CallAttribution::GenericEager => "wrapper",
            CallAttribution::Caller => "caller",
            CallAttribution::NoCall => "none",
        }
    }

    /// The parameter marker type that selects this attribution (#1566): `Call`
    /// for `wrapper`, `CallerCall` for `caller`. `none` has no marker: a
    /// marker receives the call, and `none` passes none.
    pub fn marker_name(self) -> Option<&'static str> {
        match self {
            CallAttribution::Wrapper
            | CallAttribution::Argument
            | CallAttribution::Generic
            | CallAttribution::GenericEager => Some("Call"),
            CallAttribution::Caller => Some("CallerCall"),
            CallAttribution::NoCall => None,
        }
    }

    /// Class and trait methods opt out individually or through their impl
    /// block. A standalone function's crate default does not apply here.
    pub fn for_method(no_call: bool) -> Self {
        if no_call { Self::NoCall } else { Self::Wrapper }
    }

    /// The attribution of a generated S3 method (#1851): `wrapper` becomes
    /// [`CallAttribution::Generic`], or [`CallAttribution::GenericEager`] when
    /// the method takes a `Call` parameter (`has_call_marker`), which needs
    /// the call resolved before the `.Call()`. `caller` and `none` are
    /// explicit choices and stay; `Argument` never reaches an S3 method
    /// (`call_arg` is refused on them).
    pub fn for_s3_method(self, has_call_marker: bool) -> Self {
        match self {
            CallAttribution::Wrapper if has_call_marker => CallAttribution::GenericEager,
            CallAttribution::Wrapper => CallAttribution::Generic,
            other => other,
        }
    }

    /// Resolve a standalone function's attribution from its three spellings
    /// (#1566), most specific first: the `Call` / `CallerCall` parameter
    /// marker, the `call = wrapper | caller | none` attribute, the crate's
    /// `[package.metadata.miniextendr] call_attribution` default and finally
    /// the framework default, `wrapper`. A crate default of `caller` applies
    /// to internal entry points (`noexport` / `internal`) only; an exported
    /// function's caller is arbitrary user code, so it keeps `wrapper`. A
    /// crate default of `none` applies to every standalone function, like
    /// `wrapper` (#1851). The explicit spellings are validated before this
    /// runs (a `caller` marker or attribute on an exported function is a
    /// compile error, not a fallback). Class and trait methods instead use
    /// [`CallAttribution::for_method`].
    pub fn resolve(
        marker: Option<Self>,
        attribute: Option<Self>,
        crate_default: Option<Self>,
        internal_entry: bool,
    ) -> Self {
        marker.or(attribute).unwrap_or(match crate_default {
            Some(CallAttribution::Caller) if !internal_entry => CallAttribution::Wrapper,
            Some(default) => default,
            None => CallAttribution::Wrapper,
        })
    }

    /// Apply the `call_arg` option (#1834) to a resolved attribution:
    /// `wrapper` becomes [`CallAttribution::Argument`]. The option is
    /// validated before this runs: it is a compile error with `call = caller`
    /// or a `CallerCall` parameter (whose wrapper already takes `.call`), on
    /// an S3 method and on an `extern "C-unwind"` function, and the caller
    /// leaves the crate default out of [`CallAttribution::resolve`] when it
    /// is set, so `caller` never reaches here with it.
    pub fn with_call_arg(self, call_arg: bool) -> Self {
        match self {
            CallAttribution::Wrapper if call_arg => CallAttribution::Argument,
            other => other,
        }
    }

    /// The expression the `.Call()` line passes as `.call`: the call as
    /// written, the frame it is read from on a raise, or `FALSE` for none.
    pub fn dot_call_expr(self) -> &'static str {
        match self {
            CallAttribution::Wrapper => "sys.call()",
            CallAttribution::Caller | CallAttribution::Argument | CallAttribution::GenericEager => {
                ".mx_call"
            }
            CallAttribution::NoCall => "FALSE",
            CallAttribution::Generic => "environment()",
        }
    }

    /// The `.call = ...` argument for the `.Call()` line.
    pub fn dot_call_arg(self) -> &'static str {
        match self {
            CallAttribution::Wrapper => ".call = sys.call()",
            CallAttribution::Caller | CallAttribution::Argument | CallAttribution::GenericEager => {
                ".call = .mx_call"
            }
            CallAttribution::NoCall => ".call = FALSE",
            CallAttribution::Generic => ".call = environment()",
        }
    }

    /// The fallback call handed to `.miniextendr_raise_condition`: the same
    /// value as the slot, except that `none` passes `NULL` (the helper reads
    /// `FALSE` in the slot as "no call" and would read it here too; `NULL` is
    /// the plainer spelling).
    pub fn raise_default(self) -> &'static str {
        match self {
            CallAttribution::Caller | CallAttribution::Argument | CallAttribution::GenericEager => {
                ".mx_call"
            }
            CallAttribution::Wrapper => "sys.call()",
            CallAttribution::NoCall => "NULL",
            CallAttribution::Generic => "environment()",
        }
    }

    /// The statement the wrapper body needs before anything else: empty for
    /// [`CallAttribution::Wrapper`], [`CallAttribution::NoCall`] and
    /// [`CallAttribution::Generic`]; the others bind `.mx_call`. It is the
    /// first part of the wrapper prelude, ahead of the R-side checks
    /// (preconditions, `match.arg`), so that those checks can attribute their
    /// failures to the caller too (#1548). `call_formal` says whether the
    /// wrapper has the `.call` formal ([`CallAttribution::formal`]); the
    /// helper then resolves whatever the caller passed there (#1613). Under
    /// [`CallAttribution::Argument`] a `NULL` `.call` is the wrapper's own
    /// call, read inline so that a call without `.call` costs one `is.null()`
    /// (#1834); the wrapper always has the formal there, since the option is
    /// refused on S3 methods. [`CallAttribution::GenericEager`] resolves the
    /// method frame's call up front (#1851).
    pub fn prelude(self, call_formal: bool) -> String {
        match self {
            CallAttribution::Caller if call_formal => {
                ".mx_call <- .miniextendr_caller_call(.call)".to_string()
            }
            CallAttribution::Caller => ".mx_call <- .miniextendr_caller_call()".to_string(),
            CallAttribution::Argument => ".mx_call <- if (is.null(.call)) sys.call() else \
                 .miniextendr_caller_call(.call, own = TRUE)"
                .to_string(),
            CallAttribution::GenericEager => {
                ".mx_call <- .miniextendr_frame_call(environment())".to_string()
            }
            CallAttribution::Wrapper | CallAttribution::NoCall | CallAttribution::Generic => {
                String::new()
            }
        }
    }

    /// The trailing formal a standalone wrapper with this attribution takes:
    /// `.call = NULL` for [`CallAttribution::Caller`] (#1613), so a
    /// hand-written helper between the public function and the entry point
    /// can pass on the call to report, and for [`CallAttribution::Argument`]
    /// (#1834), so an R function composing exported functions can. `NULL`
    /// keeps the wrapper's default (the caller's call, or its own); an
    /// environment names the closure owning that frame (`parent.frame()` from
    /// a helper, `environment()` from the composing function); a call object
    /// is used as is. Rust identifiers cannot start with `.`, so the name
    /// never collides with a parameter. The caller leaves S3 methods out.
    pub fn formal(self) -> Option<&'static str> {
        match self {
            CallAttribution::Caller | CallAttribution::Argument => Some(".call = NULL"),
            CallAttribution::Wrapper
            | CallAttribution::NoCall
            | CallAttribution::Generic
            | CallAttribution::GenericEager => None,
        }
    }

    /// The generated `@param` text for the [`CallAttribution::formal`]. It is
    /// written as the author's own line would be, not as a filler, so a block
    /// on a page or an inheritance source no author block documents `.call`
    /// for still documents it (see `crate::roxygen::push_fn_param_tags`).
    pub fn param_doc(self) -> Option<&'static str> {
        match self {
            CallAttribution::Caller => Some(
                "The call conditions from this function report: \\code{NULL} (the default) for \
                 the calling function's call, a frame such as \\code{parent.frame()} for the call \
                 of the function owning that frame, or a call object. Pass it by name.",
            ),
            CallAttribution::Argument => Some(
                "The call conditions from this function report: \\code{NULL} (the default) for \
                 this call, a frame such as \\code{environment()} for the call of the function \
                 owning that frame, or a call object. Pass it by name.",
            ),
            CallAttribution::Wrapper
            | CallAttribution::NoCall
            | CallAttribution::Generic
            | CallAttribution::GenericEager => None,
        }
    }

    /// The call an R-side check raised in the wrapper body should carry:
    /// `.mx_call` when the prelude binds it, `NULL` for `none`, the frame
    /// (`environment()`, which `.miniextendr_arg_error` resolves) for an S3
    /// method, otherwise `None` (the check keeps its own attribution, which
    /// is the wrapper's frame).
    pub fn r_check_call(self) -> Option<&'static str> {
        match self {
            CallAttribution::Caller | CallAttribution::Argument | CallAttribution::GenericEager => {
                Some(".mx_call")
            }
            CallAttribution::NoCall => Some("NULL"),
            CallAttribution::Generic => Some("environment()"),
            CallAttribution::Wrapper => None,
        }
    }

    /// The R statement validating a choice parameter (`match_arg` / `choices`).
    /// `choices` is the R expression for the choice list: a literal
    /// `c("a", "b")`, or the write-time placeholder for an enum. `attrs` are
    /// the parameter's own attributes, which carry `several_ok` and the
    /// type's layers.
    ///
    /// Every form is one call to a preamble helper (`.miniextendr_match_arg`
    /// for a scalar, `.miniextendr_match_arg_several` for `several_ok`,
    /// #1472), guarded by the layers of the parameter type: `!missing(..)`
    /// for `Missing<..>` (#1551), or `!.mx_absent_<p>` ([`absent_flag`]) for
    /// a single choice, whose formal reads as omitted too (#2152): the flag
    /// [`Self::match_arg_lines`] binds in front of this statement, which the
    /// `.Call()` argument reads as well (see
    /// [`RArgumentBuilder::with_absent_formals`]); then `!is.null(..)` for `Option<..>`
    /// (#1473), with `!(is.logical(..) && length(..) == 1L && is.na(..))`
    /// after it, since the Rust decoder reads a plain `NA` as `None` too
    /// (#2305, [`crate::r_preconditions::plain_na_check`]), or
    /// `is.character(..) || is.factor(..)` for `Either<T, R>` and
    /// `Either<Vec<T>, R>` (#1612), which leaves `NULL` out too: Rust reads it
    /// as `None` under `Option`, and otherwise converts it to the `R` arm, even
    /// for `several_ok`, whose plain form reads `NULL` as every choice. The
    /// helpers name the argument in their messages, read a factor as its
    /// labels, and attribute the error to the wrapper's own call by default;
    /// under [`CallAttribution::Caller`] the statement passes `.mx_call` so the
    /// caller is named instead (#1548), and under
    /// [`CallAttribution::Argument`] so that the call passed as `.call` is.
    /// The list is spelled out because the helpers, unlike
    /// `base::match.arg(param)`, do not read it off the formal.
    ///
    /// `aliases` is the `match_arg` parameter's write-time
    /// `match_arg_keys::aliases_placeholder`, written last as `, <placeholder>`:
    /// the wrapper writer turns it into the type's `aliases =` argument, or
    /// removes it for a type without aliases (#1843). `None` for a literal
    /// `choices(...)` list, whose aliases are already known here.
    pub fn match_arg_statement(
        self,
        param: &str,
        choices: &str,
        aliases: Option<&str>,
        attrs: &crate::miniextendr_fn::ParamAttrs,
    ) -> String {
        let helper = if attrs.several_ok {
            ".miniextendr_match_arg_several"
        } else {
            ".miniextendr_match_arg"
        };
        let call = match self.r_check_call() {
            Some(call) => format!(", {call}"),
            None => String::new(),
        };
        let aliases = match aliases {
            Some(placeholder) => format!(", {placeholder}"),
            None => crate::choice_aliases::r_args(&attrs.aliases),
        };
        let label = if attrs.option.is_some() {
            format!(", label = .mx_option_{param}")
        } else {
            String::new()
        };
        let statement =
            format!("{param} <- {helper}({param}, {choices}, \"{param}\"{call}{label}{aliases})");
        let mut guards = Vec::new();
        if attrs.omittable {
            // The formal itself reads as omitted too (#2152), as the flag
            // bound in front of this statement says (`match_arg_lines`).
            guards.push(if attrs.reads_formal_as_absent() {
                format!("!{}", absent_flag(param))
            } else {
                format!("!missing({param})")
            });
        }
        if attrs.either_noun.is_some() {
            // Only the forms `match.arg()` reads are choices; everything else
            // (NULL included) goes to the `Either`'s `R` arm unchanged.
            let reads = format!("is.character({param}) || is.factor({param})");
            guards.push(if guards.is_empty() {
                reads
            } else {
                format!("({reads})")
            });
        } else if attrs.optional {
            // A choice under `Option` is a scalar one (`classify_choice_param`
            // refuses a bare `Option<Vec<T>>`), so it reads a plain `NA` as
            // `None` too (#2305).
            guards.push(format!("!is.null({param})"));
            guards.push(format!(
                "!{}",
                crate::r_preconditions::plain_na_check(param)
            ));
        }
        if guards.is_empty() {
            statement
        } else {
            let mut guard = guards.join(" && ");
            // An option supplies a choice, even for Either or Option.
            // Their other arm and plain-NA shortcut are for direct input.
            if attrs.option.is_some() && (attrs.either_noun.is_some() || attrs.optional) {
                guard = format!("!is.null(.mx_option_{param}) || ({guard})");
            }
            format!("if ({guard}) {statement}")
        }
    }

    /// The prelude lines of a choice parameter, one element per line: its
    /// [`Self::match_arg_statement`], and in front of it, for a single-choice
    /// `Missing<..>` parameter
    /// ([`crate::miniextendr_fn::ParamAttrs::reads_formal_as_absent`]), the
    /// binding of its [`absent_flag`]:
    /// `.mx_absent_<p> <- missing(<p>) || identical(<p>, <choices>)`, where
    /// `choices` is also the parameter's formal. A parameter with an `option`
    /// and no explicit check starts with its [`option_read_lines`]: this is
    /// where the argument is first evaluated.
    ///
    /// The argument is compared with its formal once, before the match
    /// (#2182). The check skips a flagged value, and the `.Call()` argument
    /// forwards the missing-argument sentinel for it
    /// ([`RArgumentBuilder::with_absent_formals`]). Comparing again at the
    /// `.Call()` would see the matched value, which for a one-choice list is
    /// `"Only"`, `identical()` to the formal `c("Only")`, so every match would
    /// read as omitted. The binding sits right before the check, after
    /// `r_entry` and the other checks, so the argument is forced where the
    /// check forces it.
    pub fn match_arg_lines(
        self,
        param: &str,
        choices: &str,
        aliases: Option<&str>,
        attrs: &crate::miniextendr_fn::ParamAttrs,
    ) -> Vec<String> {
        let mut lines = Vec::new();
        // A parameter with an explicit check read its option in front of
        // its first guard (`PreconditionOutput::guards_with_options`).
        if let Some(key) = &attrs.option
            && attrs.checks.is_empty()
        {
            lines.extend(option_read_lines(param, key));
        }
        if attrs.reads_formal_as_absent() {
            let mut absent = format!("missing({param}) || identical({param}, {choices})");
            if attrs.option.is_some() {
                // A supplied option is a selection, even if it equals the
                // entire formal (notably a single-choice list).
                absent = format!("is.null(.mx_option_{param}) && ({absent})");
            }
            lines.push(format!("{} <- {absent}", absent_flag(param)));
        }
        lines.push(self.match_arg_statement(param, choices, aliases, attrs));
        lines
    }
}

/// Append a standalone wrapper's [`CallAttribution::formal`] to its joined
/// `formals` (#1613). The formal goes last: after `...` and after any formal
/// that follows the dots, so positional extras land in the dots and `.call`
/// is matched by name only; a wrapper without other formals takes it alone.
pub(crate) fn with_call_formal(formals: &str, call_formal: Option<&str>) -> String {
    match call_formal {
        Some(formal) if formals.is_empty() => formal.to_string(),
        Some(formal) => format!("{formals}, {formal}"),
        None => formals.to_string(),
    }
}

/// Builder for formatting `.Call()` invocations in R wrapper code.
///
/// Handles the common pattern of `.Call(C_ident, .call = sys.call(), args...)`.
///
/// # Example
///
/// ```ignore
/// let call = DotCallBuilder::new("C_Counter__increment")
///     .with_self("self")
///     .build();
/// // => ".Call(C_Counter__increment, .call = sys.call(), self)"
///
/// let call = DotCallBuilder::new("C_Counter__add")
///     .with_self("x")
///     .with_args(&["n"])
///     .build();
/// // => ".Call(C_Counter__add, .call = sys.call(), x, n)"
/// ```
pub struct DotCallBuilder {
    /// The C entry point symbol name (e.g., `"C_Counter__increment"`).
    /// This is the first argument to `.Call()`.
    c_ident: String,
    /// Optional self/receiver variable name (e.g., `"self"`, `"x"`).
    /// When present, prepended before other arguments in the `.Call()` invocation.
    self_var: Option<String>,
    /// Additional argument names passed after self (if any) in the `.Call()` invocation.
    args: Vec<String>,
    /// Expression for the `.call` named argument. `None` means `sys.call()` (the default).
    /// Set via [`DotCallBuilder::with_lambda_call_attribution`] to emit `.call = NULL` instead.
    call_expr: Option<String>,
}

impl DotCallBuilder {
    /// Create a new builder with the C function identifier.
    pub fn new(c_ident: impl Into<String>) -> Self {
        Self {
            c_ident: c_ident.into(),
            self_var: None,
            args: Vec::new(),
            call_expr: None,
        }
    }

    /// Add a self/x parameter (prepended to args).
    pub fn with_self(mut self, var: impl Into<String>) -> Self {
        self.self_var = Some(var.into());
        self
    }

    /// Add arguments after self (if any).
    pub fn with_args(mut self, args: &[impl AsRef<str>]) -> Self {
        self.args = args.iter().map(|s| s.as_ref().to_string()).collect();
        self
    }

    /// Add a pre-joined argument string (e.g., `"x, y"`) as a single emit unit.
    ///
    /// Empty strings are ignored, so callers can pass the result of
    /// `build_r_call_args_from_sig` directly without a length check.
    pub fn with_args_str(mut self, args: &str) -> Self {
        if !args.is_empty() {
            self.args.push(args.to_string());
        }
        self
    }

    /// R6 finalizers and `deep_clone`, and S7 property lambdas, normally
    /// pass `NULL` to avoid naming an internal dispatch frame. Preserve
    /// `call = none`'s explicit `FALSE` marker even inside those lambdas.
    pub fn with_lambda_call_attribution(mut self, attribution: CallAttribution) -> Self {
        if attribution == CallAttribution::NoCall {
            return self.with_call_attribution(attribution);
        }
        self.call_expr = Some("NULL".to_string());
        self
    }

    /// Pass the `.call` of `attribution` ([`CallAttribution::dot_call_expr`]):
    /// `environment()` for a generated S3 method
    /// ([`CallAttribution::Generic`], #1851), which the raise helper turns into
    /// the generic's call when a condition is raised.
    pub fn with_call_attribution(mut self, attribution: CallAttribution) -> Self {
        self.call_expr = Some(attribution.dot_call_expr().to_string());
        self
    }

    /// Build the `.Call()` string.
    pub fn build(&self) -> String {
        let call_arg = self.call_expr.as_deref().unwrap_or("sys.call()");

        let mut all_args = Vec::new();

        if let Some(ref self_var) = self.self_var {
            all_args.push(self_var.clone());
        }
        all_args.extend(self.args.clone());

        if all_args.is_empty() {
            format!(".Call({}, .call = {})", self.c_ident, call_arg)
        } else {
            format!(
                ".Call({}, .call = {}, {})",
                self.c_ident,
                call_arg,
                all_args.join(", ")
            )
        }
    }
}
// endregion

// region: RoxygenBuilder - roxygen2 documentation tag generation

/// Builder for generating roxygen2 documentation tags.
///
/// Provides a fluent API for building common roxygen tag patterns used
/// across all class systems.
///
/// # Example
///
/// ```ignore
/// let tags = RoxygenBuilder::new()
///     .name("Counter$increment")
///     .rdname("Counter")
///     .export()
///     .build();
/// // => vec!["#' @name Counter$increment", "#' @rdname Counter", "#' @export"]
/// ```
pub struct RoxygenBuilder {
    /// Value for `@name` tag. Identifies the documented topic (e.g., `"Counter$increment"`).
    name: Option<String>,
    /// Value for `@rdname` tag. Groups multiple entries onto a single help page
    /// (e.g., all methods of `"Counter"` share one Rd file).
    rdname: Option<String>,
    /// Value for `@title` tag. The one-line title shown in help page headers.
    title: Option<String>,
    /// Value for `@description` tag. Longer description text below the title.
    description: Option<String>,
    /// Value for `@source` tag. Typically `"Generated by miniextendr"` provenance info.
    source: Option<String>,
    /// Whether to emit `@export`. When true, the item is exported from the package NAMESPACE.
    export: bool,
    /// Value for `@exportMethod` tag. Used for S4 method exports (e.g., `"show"`).
    export_method: Option<String>,
    /// Values for `@method` tag as `(generic, class)`. Used for S3 method dispatch
    /// (e.g., `("print", "Counter")` emits `@method print Counter`).
    method: Option<(String, String)>,
    /// Additional custom tag lines emitted verbatim (without the `#' ` prefix,
    /// which is added during [`build`](Self::build)). Used for tags like
    /// `@keywords internal` or `@param` entries.
    custom_tags: Vec<String>,
}

impl RoxygenBuilder {
    /// Create a new empty builder.
    pub fn new() -> Self {
        Self {
            name: None,
            rdname: None,
            title: None,
            description: None,
            source: None,
            export: false,
            export_method: None,
            method: None,
            custom_tags: Vec::new(),
        }
    }

    /// Set the `@name` tag.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Set the `@rdname` tag (groups docs into one page).
    pub fn rdname(mut self, rdname: impl Into<String>) -> Self {
        self.rdname = Some(rdname.into());
        self
    }

    /// Set the `@title` tag.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Set the `@description` tag.
    #[allow(dead_code)] // Exercised by tests
    pub fn description(mut self, desc: impl Into<String>) -> Self {
        self.description = Some(desc.into());
        self
    }

    /// Set the `@source` tag (typically "Generated by miniextendr...").
    pub fn source(mut self, source: impl Into<String>) -> Self {
        self.source = Some(source.into());
        self
    }

    /// Add `@export` tag.
    pub fn export(mut self) -> Self {
        self.export = true;
        self
    }

    /// Add `@exportMethod` tag (for S4).
    #[allow(dead_code)] // Exercised by tests
    pub fn export_method(mut self, method: impl Into<String>) -> Self {
        self.export_method = Some(method.into());
        self
    }

    /// Add `@method` tag (for S3).
    pub fn method(mut self, generic: impl Into<String>, class: impl Into<String>) -> Self {
        self.method = Some((generic.into(), class.into()));
        self
    }

    /// Add a custom tag line (without the `#' ` prefix).
    pub fn custom(mut self, tag: impl Into<String>) -> Self {
        self.custom_tags.push(tag.into());
        self
    }

    /// Build the roxygen tag lines (each prefixed with `#' `).
    pub fn build(&self) -> Vec<String> {
        let mut lines = Vec::new();

        if let Some(ref title) = self.title {
            lines.push(format!("#' @title {}", title));
        }
        if let Some(ref desc) = self.description {
            lines.push(format!("#' @description {}", desc));
        }
        if let Some(ref name) = self.name {
            lines.push(format!("#' @name {}", name));
        }
        if let Some(ref rdname) = self.rdname {
            lines.push(format!("#' @rdname {}", rdname));
        }
        if let Some(ref source) = self.source {
            lines.extend(crate::roxygen::source_tag(source));
        }
        if let Some((ref generic, ref class)) = self.method {
            lines.push(format!("#' @method {} {}", generic, class));
        }
        // A tag the author wrapped (`@param`, `@describeIn`, ...) keeps its
        // continuation lines, each with its own `#' ` lead.
        crate::roxygen::push_roxygen_tags(&mut lines, &self.custom_tags);
        if self.export {
            lines.push("#' @export".to_string());
        }
        if let Some(ref method) = self.export_method {
            lines.push(format!("#' @exportMethod {}", method));
        }

        lines
    }
}

/// Creates an empty builder with no tags set.
impl Default for RoxygenBuilder {
    fn default() -> Self {
        Self::new()
    }
}
// endregion

// region: RngSeedContract - the stats::simulate() seed contract

/// The seed contract of `stats::simulate()`, which
/// `#[miniextendr(rng(seed = <param>))]` writes into a standalone wrapper in
/// the order `stats:::simulate.lm` uses (#2198).
///
/// The [`prelude`](Self::prelude) comes after the argument checks, so a
/// refused argument changes no RNG state. It creates `.Random.seed` when it is
/// missing. With a `NULL` seed it then remembers the state; otherwise it
/// registers the restore of the session's state with `on.exit()` and calls
/// `set.seed()` with the value as passed, which validates it. The C wrapper's
/// `GetRNGstate()` then loads the seeded state, and its `PutRNGstate()` saves
/// the state inside `.Call()`, before `on.exit()` puts the session's state
/// back, also when the body returns an error or panics.
/// [`ATTRIBUTE`](Self::ATTRIBUTE) records the seed in the result, after the
/// result's condition check.
pub(crate) struct RngSeedContract<'a> {
    /// The seed's R formal.
    pub formal: &'a str,
}

impl RngSeedContract<'_> {
    /// The statements before `.Call()`, each line after the first prefixed by
    /// `indent`.
    pub(crate) fn prelude(&self, indent: &str) -> String {
        let seed = self.formal;
        let lines = [
            "if (!exists(\".Random.seed\", envir = globalenv(), inherits = FALSE)) stats::runif(1)"
                .to_owned(),
            format!("if (is.null({seed})) {{"),
            "  .mx_rng_state <- get(\".Random.seed\", envir = globalenv())".to_owned(),
            "} else {".to_owned(),
            "  .mx_r_seed <- get(\".Random.seed\", envir = globalenv())".to_owned(),
            "  on.exit(assign(\".Random.seed\", .mx_r_seed, envir = globalenv()), add = TRUE)"
                .to_owned(),
            format!("  set.seed({seed})"),
            format!("  .mx_rng_state <- structure({seed}, kind = as.list(RNGkind()))"),
            "}".to_owned(),
        ];
        lines.join(&format!("\n{indent}"))
    }

    /// The statement that gives the result `.val` its `seed` attribute. A
    /// value that can't carry attributes (`NULL`, an environment, an external
    /// pointer, a function) is left as it is; `NULL` is tested on its own,
    /// since `is.atomic(NULL)` is `TRUE` before R 4.4.
    pub(crate) const ATTRIBUTE: &'static str = "if (!is.null(.val) && (is.atomic(.val) || \
         is.list(.val))) attr(.val, \"seed\") <- .mx_rng_state";
}
// endregion

// region: the print method of a class with a format method

/// Where `s3(print)` can stand.
pub(crate) const PRINT_NEEDS_FORMAT: &str = "`print` writes a `print` method that shows what the class's `format` method returns: use it \
     as `s3(generic = \"format\", print)`";

/// The `print` method of `class`, which shows the lines of its `format` method
/// (`s3(generic = "format", print)`). Its help page goes in front.
pub(crate) fn print_method(class: &str, registered: bool) -> String {
    // roxygen2 reports an unregistered S3 method as forgotten.
    let export = if registered {
        "@export"
    } else {
        "@exportS3Method NULL"
    };
    let name = crate::naming::r_def_name(&format!("print.{class}"));
    format!(
        "#' @method print {class}\n#' {export}\n\
         {name} <- function(x, ...) {{\n  writeLines(format(x, ...))\n  invisible(x)\n}}"
    )
}

// endregion

// region: Tests

#[cfg(test)]
mod tests;
// endregion
