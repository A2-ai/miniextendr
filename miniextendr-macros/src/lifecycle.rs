//! Lifecycle support for R package deprecation management.
//!
//! This module provides integration with R's `lifecycle` package for managing
//! experimental, deprecated, and superseded functions.
//!
//! # Usage
//!
//! Name a function's stage in its return type or an attribute:
//!
//! ```rust,ignore
//! // Using Rust's deprecated attribute
//! #[deprecated(since = "0.4.0", note = "Use new_fn() instead")]
//! #[miniextendr]
//! pub fn old_fn(x: i32) -> i32 { x }
//!
//! // Using a marker around the return type (`miniextendr_api::lifecycle`)
//! #[miniextendr]
//! pub fn new_fn(x: i32) -> Experimental<i32> { Experimental(x * 2) }
//!
//! // Using miniextendr's lifecycle attribute
//! #[miniextendr(lifecycle = "experimental")]
//! pub fn new_fn(x: i32) -> i32 { x * 2 }
//! ```
//!
//! # Lifecycle Stages
//!
//! - `experimental`: Function is experimental and may change without notice
//! - `stable`: Function is stable (default, no badge/warning needed)
//! - `superseded`: Function has a better alternative but will be maintained
//! - `deprecated`: Function should no longer be used and may be removed
//! - `defunct`: Function no longer works and throws an error

use std::fmt;

/// Lifecycle stage for a function, method, or argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleStage {
    /// Function is experimental and may change.
    Experimental,
    /// Function is stable (no badge/warning needed).
    Stable,
    /// Function has a better alternative but will be maintained.
    Superseded,
    /// Function should no longer be used (soft warning first).
    SoftDeprecated,
    /// Function should no longer be used (warning).
    Deprecated,
    /// Function no longer works (error).
    Defunct,
}

impl LifecycleStage {
    /// Parse a lifecycle stage from a string.
    ///
    /// Accepts lowercase stage names. Both `"soft-deprecated"` and `"soft_deprecated"`
    /// are recognized.
    fn parse(value: &syn::LitStr) -> syn::Result<Self> {
        match value.value().to_lowercase().as_str() {
            "experimental" => Ok(Self::Experimental),
            "stable" => Ok(Self::Stable),
            "superseded" => Ok(Self::Superseded),
            "soft-deprecated" | "soft_deprecated" => Ok(Self::SoftDeprecated),
            "deprecated" => Ok(Self::Deprecated),
            "defunct" => Ok(Self::Defunct),
            _ => Err(syn::Error::new_spanned(
                value,
                "invalid lifecycle stage; expected one of: experimental, stable, superseded, \
                 soft-deprecated, deprecated, defunct",
            )),
        }
    }

    /// The stage a return marker of that name stands for
    /// (`miniextendr_api::lifecycle`). Rust's `#[deprecated]` is the form of
    /// [`Self::Deprecated`], and no marker says [`Self::Stable`].
    pub fn from_marker(name: &str) -> Option<Self> {
        match name {
            "Experimental" => Some(Self::Experimental),
            "Superseded" => Some(Self::Superseded),
            "SoftDeprecated" => Some(Self::SoftDeprecated),
            "Defunct" => Some(Self::Defunct),
            _ => None,
        }
    }

    /// Get the inline R roxygen expression for the lifecycle badge.
    ///
    /// Returns an R inline code expression like `` `r lifecycle::badge("experimental")` ``
    /// that roxygen2 evaluates to render a colored badge. Returns `None` for `Stable`
    /// (no badge needed).
    pub fn badge(self) -> Option<&'static str> {
        match self {
            Self::Experimental => Some(r#"`r lifecycle::badge("experimental")`"#),
            Self::Stable => None, // No badge for stable
            Self::Superseded => Some(r#"`r lifecycle::badge("superseded")`"#),
            Self::SoftDeprecated | Self::Deprecated => {
                Some(r#"`r lifecycle::badge("deprecated")`"#)
            }
            Self::Defunct => Some(r#"`r lifecycle::badge("deprecated")`"#),
        }
    }

    /// Get the fully-qualified lifecycle signal function name.
    ///
    /// Returns the R function to call at the start of the wrapper body to emit
    /// the lifecycle signal (e.g., `"lifecycle::deprecate_warn"`). Returns `None`
    /// for `Stable` (no signal needed).
    pub fn signal_fn(self) -> Option<&'static str> {
        match self {
            Self::Experimental => Some("lifecycle::signal_stage"),
            Self::Stable => None,
            Self::Superseded => Some("lifecycle::signal_stage"),
            Self::SoftDeprecated => Some("lifecycle::deprecate_soft"),
            Self::Deprecated => Some("lifecycle::deprecate_warn"),
            Self::Defunct => Some("lifecycle::deprecate_stop"),
        }
    }

    /// Get the bare R function name for `@importFrom lifecycle` roxygen tag.
    ///
    /// Returns the function name without the `lifecycle::` prefix.
    pub fn import_from_fn(self) -> Option<&'static str> {
        match self {
            Self::Experimental | Self::Superseded => Some("signal_stage"),
            Self::Stable => None,
            Self::SoftDeprecated => Some("deprecate_soft"),
            Self::Deprecated => Some("deprecate_warn"),
            Self::Defunct => Some("deprecate_stop"),
        }
    }

    /// Get the roxygen `@keywords` value, if this stage needs one.
    ///
    /// Only `Experimental` adds `@keywords internal` to keep the function
    /// off the main package index. Returns `None` for all other stages.
    pub fn keywords(self) -> Option<&'static str> {
        match self {
            Self::Experimental => Some("internal"),
            Self::Stable => None,
            Self::Superseded => None,
            Self::SoftDeprecated | Self::Deprecated | Self::Defunct => None,
        }
    }
}

impl fmt::Display for LifecycleStage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Experimental => write!(f, "experimental"),
            Self::Stable => write!(f, "stable"),
            Self::Superseded => write!(f, "superseded"),
            Self::SoftDeprecated => write!(f, "soft-deprecated"),
            Self::Deprecated => write!(f, "deprecated"),
            Self::Defunct => write!(f, "defunct"),
        }
    }
}

/// Full lifecycle specification for a function or method.
#[derive(Debug, Clone, Default)]
pub struct LifecycleSpec {
    /// The lifecycle stage. `None` only between parsing `lifecycle(...)`
    /// without a `stage` and [`Self::resolve`], which finds it elsewhere.
    pub stage: Option<LifecycleStage>,
    /// The `lifecycle` option, for the errors of [`Self::resolve`].
    span: Option<proc_macro2::Span>,
    /// Version when the lifecycle change occurred (e.g., "0.4.0").
    pub when: Option<String>,
    /// What is being deprecated: `"old_fn"`, `"old_fn()"`, `"old_fn(arg)"` or
    /// `"Type$method()"`. The item's own name if not provided.
    pub what: Option<String>,
    /// Replacement to suggest: `"new_fn"` or `"new_fn()"`.
    pub with: Option<String>,
    /// Additional details message.
    pub details: Option<String>,
    /// Unique ID for lifecycle deprecation tracking.
    pub id: Option<String>,
}

impl LifecycleSpec {
    /// Create a new lifecycle spec with the given stage and no additional metadata.
    pub fn new(stage: LifecycleStage) -> Self {
        Self {
            stage: Some(stage),
            ..Default::default()
        }
    }

    /// Create a lifecycle spec from a Rust `#[deprecated]` attribute.
    ///
    /// `since` is `when`, and the note is `details`. A note that starts "Use
    /// new_fn() instead" or "Use new_fn()" also gives the replacement, `with`:
    /// lifecycle reads that as R code, so any other text ("use the new API")
    /// stays in the note only.
    fn from_deprecated(since: Option<&str>, note: Option<&str>) -> Self {
        let with = note
            .and_then(|note| {
                let (verb, rest) = note.split_once(' ')?;
                verb.eq_ignore_ascii_case("use").then_some(rest)
            })
            .and_then(|rest| rest.split(" instead").next())
            .map(|name| name.trim().trim_end_matches('.').trim_matches('`'))
            .filter(|call| {
                use crate::naming::is_syntactic_r_name;
                call.strip_suffix(')')
                    .and_then(|call| call.split_once('('))
                    .is_some_and(|(path, arg)| {
                        (arg.is_empty() || is_syntactic_r_name(arg))
                            && path
                                .split("::")
                                .flat_map(|part| part.split('$'))
                                .all(is_syntactic_r_name)
                    })
            });
        Self {
            when: since.map(String::from),
            with: with.map(String::from),
            details: note.map(String::from),
            ..Self::new(LifecycleStage::Deprecated)
        }
    }

    /// Parse a function's `lifecycle = "stage"` or
    /// `lifecycle(stage = "deprecated", when = "0.4.0", ...)`.
    pub fn parse_meta(meta: &syn::Meta) -> syn::Result<Self> {
        let mut spec = Self {
            span: Some(syn::spanned::Spanned::span(meta)),
            ..Self::default()
        };
        match meta {
            syn::Meta::NameValue(syn::MetaNameValue {
                value:
                    syn::Expr::Lit(syn::ExprLit {
                        lit: syn::Lit::Str(stage),
                        ..
                    }),
                ..
            }) => spec.stage = Some(LifecycleStage::parse(stage)?),
            syn::Meta::List(list) => list.parse_nested_meta(|entry| spec.set(&entry))?,
            _ => {
                return Err(syn::Error::new_spanned(
                    meta,
                    "lifecycle expects `lifecycle = \"stage\"` or `lifecycle(stage = \"stage\", ...)`",
                ));
            }
        }
        Ok(spec)
    }

    /// The same two spellings on a method, whose options are read one by one.
    pub fn parse_nested(meta: &syn::meta::ParseNestedMeta) -> syn::Result<Self> {
        let mut spec = Self {
            span: Some(syn::spanned::Spanned::span(&meta.path)),
            ..Self::default()
        };
        if meta.input.peek(syn::Token![=]) {
            spec.stage = Some(LifecycleStage::parse(&meta.value()?.parse()?)?);
        } else {
            meta.parse_nested_meta(|entry| spec.set(&entry))?;
        }
        Ok(spec)
    }

    /// One `key = "value"` entry of `lifecycle(...)`.
    fn set(&mut self, entry: &syn::meta::ParseNestedMeta) -> syn::Result<()> {
        let slot = match entry.path.get_ident().map(ToString::to_string).as_deref() {
            Some("stage") => {
                self.stage = Some(LifecycleStage::parse(&entry.value()?.parse()?)?);
                return Ok(());
            }
            Some("when") => &mut self.when,
            Some("what") => &mut self.what,
            Some("with") => &mut self.with,
            Some("details") => &mut self.details,
            Some("id") => &mut self.id,
            _ => {
                return Err(entry.error(
                    "unknown lifecycle option; expected: stage, when, what, with, details, id",
                ));
            }
        };
        let value: syn::LitStr = entry.value()?.parse()?;
        *slot = Some(value.value());
        Ok(())
    }

    /// The lifecycle of an item from the stage marker of its return type, its
    /// `lifecycle` option and its attributes (`#[deprecated]`), or `None` for
    /// an item with none of them.
    ///
    /// The marker's stage comes first, and an option that names another one is
    /// an error. The option's comes before `#[deprecated]`'s; without a
    /// `stage` its details describe the stage the item names elsewhere, and
    /// are an error on an item that names none. A deprecation takes the details the
    /// option leaves out from `#[deprecated]`. An experimental or superseded
    /// item is not deprecated, so `#[deprecated]` on one is an error; next to
    /// `lifecycle = "stable"` it warns Rust callers only.
    pub fn resolve(
        marker: Option<(LifecycleStage, proc_macro2::Span)>,
        option: Option<Self>,
        attrs: &[syn::Attribute],
    ) -> syn::Result<Option<Self>> {
        let deprecated = attrs
            .iter()
            .find_map(|attr| Some((attr, parse_rust_deprecated(attr)?)));
        let mut spec = match (option, marker) {
            (Some(spec), _) => spec,
            (None, Some((stage, _))) => Self::new(stage),
            (None, None) => return Ok(deprecated.map(|(_, spec)| spec)),
        };
        if let Some((marked, span)) = marker {
            if let Some(named) = spec.stage
                && named != marked
            {
                return Err(syn::Error::new(
                    span,
                    format!(
                        "the return type says this function is {marked}, and its `lifecycle` \
                         option that it is {named}; keep one of them (or make them agree)"
                    ),
                ));
            }
            spec.stage = Some(marked);
        }
        if spec.stage.is_none() {
            spec.stage = deprecated.as_ref().and_then(|(_, spec)| spec.stage);
        }
        let Some(stage) = spec.stage else {
            return Err(syn::Error::new(
                spec.span.unwrap_or_else(proc_macro2::Span::call_site),
                "`lifecycle(...)` names no stage, so its details have nothing to describe: add \
                 `stage = \"...\"`, return a stage marker such as `SoftDeprecated<T>`, or put \
                 `#[deprecated]` on the item",
            ));
        };
        if let Some((attr, deprecated)) = deprecated {
            match stage {
                LifecycleStage::Experimental | LifecycleStage::Superseded => {
                    return Err(syn::Error::new_spanned(
                        attr,
                        format!(
                            "`#[deprecated]` says this item is deprecated, and its {} that it is \
                             {stage}; keep one of them",
                            if marker.is_some() {
                                "return type"
                            } else {
                                "`lifecycle` option"
                            }
                        ),
                    ));
                }
                LifecycleStage::Stable => {}
                LifecycleStage::SoftDeprecated
                | LifecycleStage::Deprecated
                | LifecycleStage::Defunct => {
                    spec.when = spec.when.or(deprecated.when);
                    spec.with = spec.with.or(deprecated.with);
                    spec.details = spec.details.or(deprecated.details);
                }
            }
        }
        Ok(Some(spec))
    }

    /// Generate the R prelude code for lifecycle signaling.
    ///
    /// Returns a single line of R code to insert at the start of the function body,
    /// or `None` for `Stable` stage. The `fn_name` is used as the `what` argument
    /// if no explicit `what` was provided.
    ///
    /// For experimental/superseded: `lifecycle::signal_stage("stage", "fn_name()")`.
    /// For deprecated variants: `lifecycle::deprecate_*(when, what, with, details, id)`.
    pub fn r_prelude(&self, fn_name: &str) -> Option<String> {
        let stage = self.stage?;
        let signal_fn = stage.signal_fn()?;

        // Every argument is an R string literal built from user text.
        let esc = crate::naming::r_string_escape;
        // lifecycle reads both names as R code and refuses anything but a
        // call, so the author may leave the `()` out. A generated name is
        // quoted where R can't read it bare (`[[.Type`).
        let call = |name: &str| {
            let parens = if name.ends_with(')') { "" } else { "()" };
            format!("{name}{parens}")
        };
        let what = esc(&call(&match &self.what {
            Some(what) => what.clone(),
            None => match fn_name.rsplit_once('$') {
                Some((object, method)) if !object.is_empty() => {
                    format!("{object}${}", crate::naming::r_def_name(method))
                }
                _ => crate::naming::r_def_name(fn_name),
            },
        }));

        match stage {
            LifecycleStage::Experimental | LifecycleStage::Superseded => {
                // lifecycle::signal_stage("experimental", "fn_name()")
                Some(format!("{}(\"{}\", \"{}\")", signal_fn, stage, what))
            }
            LifecycleStage::SoftDeprecated
            | LifecycleStage::Deprecated
            | LifecycleStage::Defunct => {
                // lifecycle::deprecate_*(when, what, with, details, id)
                let when = esc(self.when.as_deref().unwrap_or("0.0.0"));
                let what_arg = format!("\"{what}\"");
                let with_arg = self
                    .with
                    .as_ref()
                    .map(|w| format!(", \"{}\"", esc(&call(w))))
                    .unwrap_or_default();
                let details_arg = self
                    .details
                    .as_ref()
                    .map(|d| format!(", details = \"{}\"", esc(d)))
                    .unwrap_or_default();
                let id_arg = self
                    .id
                    .as_ref()
                    .map(|id| format!(", id = \"{}\"", esc(id)))
                    .unwrap_or_default();

                Some(format!(
                    "{}(\"{}\", {}{}{}{})",
                    signal_fn, when, what_arg, with_arg, details_arg, id_arg
                ))
            }
            LifecycleStage::Stable => None,
        }
    }
}

/// Collect the `@importFrom lifecycle ...` roxygen tag needed for a set of lifecycle specs.
///
/// This is used by class generators (R6, env, S3, S4, S7) to aggregate lifecycle
/// imports from all methods and include them in the class-level roxygen block.
/// Returns `None` if no lifecycle imports are needed.
pub fn collect_lifecycle_imports<'a>(
    specs: impl Iterator<Item = &'a LifecycleSpec>,
) -> Option<String> {
    let mut fns = std::collections::BTreeSet::new();
    for stage in specs.filter_map(|spec| spec.stage) {
        if stage.badge().is_some() {
            fns.insert("badge");
        }
        if let Some(fn_name) = stage.import_from_fn() {
            fns.insert(fn_name);
        }
    }
    if fns.is_empty() {
        None
    } else {
        let mut import = String::from("@importFrom lifecycle");
        for f in fns {
            import.push(' ');
            import.push_str(f);
        }
        Some(import)
    }
}

/// Extract lifecycle info from a `#[deprecated]` attribute.
///
/// Handles all three forms: `#[deprecated]`, `#[deprecated = "msg"]`,
/// and `#[deprecated(since = "...", note = "...")]`. Returns `None` if the
/// attribute is not `#[deprecated]`.
fn parse_rust_deprecated(attr: &syn::Attribute) -> Option<LifecycleSpec> {
    if !attr.path().is_ident("deprecated") {
        return None;
    }

    let mut since = None;
    let mut note = None;

    match &attr.meta {
        syn::Meta::Path(_) => {
            // Just #[deprecated]
        }
        syn::Meta::NameValue(nv) => {
            // #[deprecated = "message"]
            if let syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(lit),
                ..
            }) = &nv.value
            {
                note = Some(lit.value());
            }
        }
        syn::Meta::List(list) => {
            // #[deprecated(since = "...", note = "...")]
            if let Ok(nested) = list.parse_args_with(
                syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
            ) {
                for meta in nested {
                    if let syn::Meta::NameValue(nv) = meta
                        && let syn::Expr::Lit(syn::ExprLit {
                            lit: syn::Lit::Str(lit),
                            ..
                        }) = &nv.value
                    {
                        if nv.path.is_ident("since") {
                            since = Some(lit.value());
                        } else if nv.path.is_ident("note") {
                            note = Some(lit.value());
                        }
                    }
                }
            }
        }
    }

    Some(LifecycleSpec::from_deprecated(
        since.as_deref(),
        note.as_deref(),
    ))
}

/// Inject lifecycle badge into roxygen tags if not already present.
///
/// Modifies the tags in place, prepending the badge to @description if present,
/// or adding a new @description tag with just the badge.
pub fn inject_lifecycle_badge(tags: &mut Vec<String>, spec: &LifecycleSpec) {
    let Some((stage, badge)) = spec.stage.and_then(|stage| Some((stage, stage.badge()?))) else {
        return;
    };

    // Check if there's already a description tag
    let desc_idx = tags.iter().position(|t| t.starts_with("@description"));

    if let Some(idx) = desc_idx {
        // Prepend badge to existing description
        let existing = &tags[idx];
        let desc_content = existing
            .strip_prefix("@description")
            .unwrap_or("")
            .trim_start();
        tags[idx] = format!("@description {} {}", badge, desc_content);
    } else {
        // Insert new description with just the badge at the start
        tags.insert(0, format!("@description {}", badge));
    }

    // Add keywords if needed and not present
    if let Some(keywords) = stage.keywords()
        && !tags.iter().any(|t| t.starts_with("@keywords"))
    {
        tags.push(format!("@keywords {}", keywords));
    }

    // Add @importFrom for the lifecycle signal function and badge
    inject_lifecycle_imports(tags, stage);
}

/// Inject `@importFrom lifecycle` roxygen tags for the signal function and badge.
///
/// Adds the necessary `@importFrom` tag so roxygen2 registers the lifecycle
/// dependency in NAMESPACE. This is only added if not already present.
fn inject_lifecycle_imports(tags: &mut Vec<String>, stage: LifecycleStage) {
    // Collect the lifecycle functions we need to import
    let mut fns_to_import = Vec::new();

    // The badge inline R code uses lifecycle::badge()
    if stage.badge().is_some() {
        fns_to_import.push("badge");
    }

    // The runtime signal function
    if let Some(fn_name) = stage.import_from_fn() {
        fns_to_import.push(fn_name);
    }

    if fns_to_import.is_empty() {
        return;
    }

    // Deduplicate against already-present @importFrom lifecycle tags
    let already_imported: Vec<&str> = tags
        .iter()
        .filter_map(|t| t.strip_prefix("@importFrom lifecycle "))
        .flat_map(|s| s.split_whitespace())
        .collect();

    fns_to_import.retain(|f| !already_imported.contains(f));

    if !fns_to_import.is_empty() {
        tags.push(format!("@importFrom lifecycle {}", fns_to_import.join(" ")));
    }
}

#[cfg(test)]
mod tests;
