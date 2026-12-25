//! Lifecycle support for R package deprecation management.
//!
//! This module provides integration with R's `lifecycle` package for managing
//! experimental, deprecated, and superseded functions.
//!
//! # Usage
//!
//! Mark functions with lifecycle attributes:
//!
//! ```rust,ignore
//! // Using Rust's deprecated attribute
//! #[deprecated(since = "0.4.0", note = "Use new_fn() instead")]
//! #[miniextendr]
//! pub fn old_fn(x: i32) -> i32 { x }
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LifecycleStage {
    /// Function is experimental and may change.
    Experimental,
    /// Function is stable (no badge/warning needed).
    #[default]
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
    /// are recognized. Returns `None` for unrecognized strings.
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "experimental" => Some(Self::Experimental),
            "stable" => Some(Self::Stable),
            "superseded" => Some(Self::Superseded),
            "soft-deprecated" | "soft_deprecated" => Some(Self::SoftDeprecated),
            "deprecated" => Some(Self::Deprecated),
            "defunct" => Some(Self::Defunct),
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
    /// The lifecycle stage.
    pub stage: LifecycleStage,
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
            stage,
            ..Default::default()
        }
    }

    /// Create a lifecycle spec from a Rust `#[deprecated]` attribute.
    ///
    /// Maps the `since` field to `when` and attempts to parse the `note` field
    /// for a "use X instead" pattern to populate `with`. The full note is also
    /// stored in `details`.
    pub fn from_deprecated(since: Option<&str>, note: Option<&str>) -> Self {
        let mut spec = Self::new(LifecycleStage::Deprecated);
        spec.when = since.map(String::from);

        // Try to parse "with" from note if it contains "use X instead" pattern
        if let Some(note) = note {
            if let Some(rest) = note.to_lowercase().strip_prefix("use ") {
                if let Some(end) = rest.find(" instead") {
                    spec.with = Some(rest[..end].to_string());
                } else {
                    spec.with = Some(rest.to_string());
                }
            }
            spec.details = Some(note.to_string());
        }

        spec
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
        let signal_fn = self.stage.signal_fn()?;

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

        match self.stage {
            LifecycleStage::Experimental | LifecycleStage::Superseded => {
                // lifecycle::signal_stage("experimental", "fn_name()")
                Some(format!("{}(\"{}\", \"{}\")", signal_fn, self.stage, what))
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
    for spec in specs {
        if spec.stage.badge().is_some() {
            fns.insert("badge");
        }
        if let Some(fn_name) = spec.stage.import_from_fn() {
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

/// Parse lifecycle spec from miniextendr attribute arguments.
///
/// Supports:
/// - `lifecycle = "deprecated"` (simple stage)
/// - `lifecycle(stage = "deprecated", when = "0.4.0", with = "new_fn()")` (full spec)
pub fn parse_lifecycle_attr(meta: &syn::Meta) -> syn::Result<Option<LifecycleSpec>> {
    use syn::spanned::Spanned;

    match meta {
        syn::Meta::NameValue(nv) if nv.path.is_ident("lifecycle") => {
            // lifecycle = "stage"
            if let syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(lit),
                ..
            }) = &nv.value
            {
                let stage = LifecycleStage::from_str(&lit.value()).ok_or_else(|| {
                    syn::Error::new_spanned(
                        lit,
                        "invalid lifecycle stage; expected one of: experimental, stable, superseded, soft-deprecated, deprecated, defunct",
                    )
                })?;
                return Ok(Some(LifecycleSpec::new(stage)));
            }
            Err(syn::Error::new_spanned(
                &nv.value,
                "lifecycle expects a string literal",
            ))
        }
        syn::Meta::List(list) if list.path.is_ident("lifecycle") => {
            // lifecycle(stage = "deprecated", when = "0.4.0", ...)
            let mut spec = LifecycleSpec::default();

            let nested: syn::punctuated::Punctuated<syn::Meta, syn::Token![,]> =
                list.parse_args_with(syn::punctuated::Punctuated::parse_terminated)?;

            for meta in nested {
                if let syn::Meta::NameValue(nv) = meta {
                    let key = nv.path.get_ident().map(|i| i.to_string());
                    let value = match &nv.value {
                        syn::Expr::Lit(expr_lit) => {
                            if let syn::Lit::Str(lit) = &expr_lit.lit {
                                lit.value()
                            } else {
                                return Err(syn::Error::new_spanned(
                                    &nv.value,
                                    "expected string literal",
                                ));
                            }
                        }
                        _ => {
                            return Err(syn::Error::new_spanned(
                                &nv.value,
                                "expected string literal",
                            ));
                        }
                    };

                    match key.as_deref() {
                        Some("stage") => {
                            spec.stage = LifecycleStage::from_str(&value).ok_or_else(|| {
                                syn::Error::new(nv.value.span(), "invalid lifecycle stage")
                            })?;
                        }
                        Some("when") => spec.when = Some(value),
                        Some("what") => spec.what = Some(value),
                        Some("with") => spec.with = Some(value),
                        Some("details") => spec.details = Some(value),
                        Some("id") => spec.id = Some(value),
                        _ => {
                            return Err(syn::Error::new_spanned(
                                &nv.path,
                                "unknown lifecycle option; expected: stage, when, what, with, details, id",
                            ));
                        }
                    }
                }
            }

            Ok(Some(spec))
        }
        _ => Ok(None),
    }
}

/// Extract lifecycle info from a `#[deprecated]` attribute.
///
/// Handles all three forms: `#[deprecated]`, `#[deprecated = "msg"]`,
/// and `#[deprecated(since = "...", note = "...")]`. Returns `None` if the
/// attribute is not `#[deprecated]`.
pub fn parse_rust_deprecated(attr: &syn::Attribute) -> Option<LifecycleSpec> {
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
    let Some(badge) = spec.stage.badge() else {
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
    if let Some(keywords) = spec.stage.keywords()
        && !tags.iter().any(|t| t.starts_with("@keywords"))
    {
        tags.push(format!("@keywords {}", keywords));
    }

    // Add @importFrom for the lifecycle signal function and badge
    inject_lifecycle_imports(tags, spec);
}

/// Inject `@importFrom lifecycle` roxygen tags for the signal function and badge.
///
/// Adds the necessary `@importFrom` tag so roxygen2 registers the lifecycle
/// dependency in NAMESPACE. This is only added if not already present.
pub fn inject_lifecycle_imports(tags: &mut Vec<String>, spec: &LifecycleSpec) {
    // Collect the lifecycle functions we need to import
    let mut fns_to_import = Vec::new();

    // The badge inline R code uses lifecycle::badge()
    if spec.stage.badge().is_some() {
        fns_to_import.push("badge");
    }

    // The runtime signal function
    if let Some(fn_name) = spec.stage.import_from_fn() {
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
