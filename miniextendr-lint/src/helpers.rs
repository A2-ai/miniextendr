//! Shared utility functions for lint rule implementations.

use std::path::Path;

use syn::Attribute;

/// Returns true when the attribute list contains `#[miniextendr]`.
pub fn has_miniextendr_attr(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path()
            .segments
            .last()
            .is_some_and(|seg| seg.ident == "miniextendr")
    })
}

/// Extracts a displayable type name from an impl self type.
pub fn impl_type_name(ty: &syn::Type) -> Option<String> {
    match ty {
        syn::Type::Path(type_path) => type_path
            .path
            .segments
            .last()
            .map(|seg| seg.ident.to_string()),
        syn::Type::Reference(type_ref) => impl_type_name(&type_ref.elem),
        _ => None,
    }
}

/// Returns true if the attribute list contains `#[derive(name)]`
/// or `#[derive(miniextendr_api::name)]` for the given derive `name`
/// (e.g. `"ExternalPtr"`, `"Altrep"`, `"Vctrs"`).
pub fn has_derive(attrs: &[Attribute], name: &str) -> bool {
    attrs.iter().any(|attr| {
        if !attr.path().is_ident("derive") {
            return false;
        }
        let syn::Meta::List(meta_list) = &attr.meta else {
            return false;
        };
        let Ok(paths) = meta_list.parse_args_with(
            syn::punctuated::Punctuated::<syn::Path, syn::Token![,]>::parse_terminated,
        ) else {
            return false;
        };
        paths
            .iter()
            .any(|p| p.segments.last().is_some_and(|seg| seg.ident == name))
    })
}

/// Returns whether a directory should be skipped during lint tree traversal.
pub fn should_skip_dir(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    matches!(name, "target" | "ra_target" | ".cargo" | ".git" | "vendor")
}

/// Parsed miniextendr attribute information for an impl block.
#[derive(Debug, Default)]
pub struct MiniextendrImplAttrs {
    /// Class system (e.g., "r6", "s3", "s4", "s7", or empty for env)
    pub class_system: Option<String>,
    /// Has `internal` flag
    pub internal: bool,
    /// Has `noexport` flag
    pub noexport: bool,
    /// Has `strict` flag
    pub strict: bool,
    /// The wrapper omits this method or supplies `doc = ...` in place of its docs.
    pub omit_doc_comment: bool,
}

/// The class-system identifiers an impl-level `#[miniextendr(...)]` names.
const CLASS_SYSTEMS: [&str; 6] = ["env", "r6", "s3", "s4", "s7", "vctrs"];

/// Parse the #[miniextendr(...)] attribute to extract class system and flags.
pub fn parse_miniextendr_impl_attrs(attrs: &[Attribute]) -> MiniextendrImplAttrs {
    let mut result = MiniextendrImplAttrs::default();

    for attr in attrs {
        if attr
            .path()
            .segments
            .last()
            .is_none_or(|seg| seg.ident != "miniextendr")
        {
            continue;
        }

        if let syn::Meta::List(meta_list) = &attr.meta {
            let tokens = meta_list.tokens.to_string();
            let tokens = tokens.trim();
            if tokens.is_empty() {
                continue;
            }

            // Parse the flat top-level comma-separated list, skipping nested parens.
            // This handles `vctrs(kind = "vctr", base = "double", ...)` as a single
            // top-level item without being tripped up by the inner commas.
            for part in split_top_level_commas(tokens) {
                let part = part.trim();
                if part.is_empty() {
                    continue;
                }

                if part == "internal" {
                    result.internal = true;
                } else if part == "noexport" {
                    result.noexport = true;
                } else if part == "skip"
                    || part
                        .split_once('=')
                        .is_some_and(|(key, _)| key.trim() == "doc")
                {
                    result.omit_doc_comment = true;
                } else if part == "strict" {
                    result.strict = true;
                } else if !part.contains('=') || part.contains('(') {
                    // Class system identifier: env, r6, s3, s4, s7, vctrs.
                    // `vctrs` may appear as `vctrs(kind = "vctr", ...)` — keep
                    // only the leading identifier before any `(`. Any other
                    // bare flag (`no_preconditions`, `blanket`, `no_strict`,
                    // ...) is not a class system.
                    let base = part
                        .find(|c: char| !c.is_alphanumeric() && c != '_')
                        .map(|i| &part[..i])
                        .unwrap_or(part);
                    if CLASS_SYSTEMS.contains(&base) {
                        result.class_system = Some(base.to_string());
                        if let Some((_, opts)) =
                            part.strip_suffix(')').and_then(|s| s.split_once('('))
                            && split_top_level_commas(opts).any(|opt| opt.trim() == "ignore")
                        {
                            result.omit_doc_comment = true;
                        }
                    }
                }
            }
        }
    }

    result
}

/// Split a token string on top-level commas (ignoring commas inside `(...)` groups).
fn split_top_level_commas(s: &str) -> impl Iterator<Item = &str> {
    SplitTopLevelCommas { remaining: s }
}

struct SplitTopLevelCommas<'a> {
    remaining: &'a str,
}

impl<'a> Iterator for SplitTopLevelCommas<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        if self.remaining.is_empty() {
            return None;
        }
        let mut depth: usize = 0;
        let mut in_str = false;
        let bytes = self.remaining.as_bytes();
        for (i, &b) in bytes.iter().enumerate() {
            match b {
                b'"' if !in_str => in_str = true,
                b'"' if in_str => in_str = false,
                b'(' | b'[' | b'{' if !in_str => depth += 1,
                b')' | b']' | b'}' if !in_str && depth > 0 => depth -= 1,
                b',' if !in_str && depth == 0 => {
                    let item = &self.remaining[..i];
                    self.remaining = &self.remaining[i + 1..];
                    return Some(item);
                }
                _ => {}
            }
        }
        // Last item (no trailing comma)
        let item = self.remaining;
        self.remaining = "";
        Some(item)
    }
}

/// Extract `#[path = "..."]` attribute value from a module declaration.
pub fn extract_path_attr(attrs: &[Attribute]) -> Option<String> {
    attrs.iter().find_map(|attr| {
        if !attr.path().is_ident("path") {
            return None;
        }
        if let syn::Meta::NameValue(nv) = &attr.meta
            && let syn::Expr::Lit(expr_lit) = &nv.value
            && let syn::Lit::Str(lit_str) = &expr_lit.lit
        {
            return Some(lit_str.value());
        }
        None
    })
}

/// Extract `#[cfg(...)]` attributes as normalized token strings.
pub fn extract_cfg_attrs(attrs: &[Attribute]) -> Vec<String> {
    attrs
        .iter()
        .filter(|attr| attr.path().is_ident("cfg"))
        .map(|attr| attr.meta.to_token_stream_string())
        .collect()
}

/// Extract roxygen tags from doc-comment attributes.
///
/// Looks through `/// ...` comments for patterns like `@export`, `@noRd`,
/// `@keywords internal`, etc. Returns the tag names found.
pub fn extract_roxygen_tags(attrs: &[Attribute]) -> Vec<String> {
    let mut tags = Vec::new();
    for attr in attrs {
        if !attr.path().is_ident("doc") {
            continue;
        }
        if let syn::Meta::NameValue(nv) = &attr.meta
            && let syn::Expr::Lit(expr_lit) = &nv.value
            && let syn::Lit::Str(lit_str) = &expr_lit.lit
        {
            let text = lit_str.value();
            for word in text.split_whitespace() {
                if let Some(tag) = word.strip_prefix('@')
                    && !tag.is_empty()
                {
                    tags.push(tag.to_string());
                }
            }
        }
    }
    tags
}

/// Check if a struct with `#[miniextendr]` should be treated as ALTREP (needing `struct Name;` in module).
///
/// Returns true only for 1-field structs without explicit mode attrs (list, dataframe, externalptr).
/// Multi-field structs, structs with explicit mode attrs, and enums don't need module entries.
pub fn is_altrep_struct(item: &syn::ItemStruct) -> bool {
    let field_count = match &item.fields {
        syn::Fields::Named(f) => f.named.len(),
        syn::Fields::Unnamed(f) => f.unnamed.len(),
        syn::Fields::Unit => 0,
    };

    // Only 1-field structs are ALTREP candidates
    if field_count != 1 {
        return false;
    }

    // Check if #[miniextendr(...)] has mode attrs that override ALTREP
    for attr in &item.attrs {
        if attr
            .path()
            .segments
            .last()
            .is_none_or(|seg| seg.ident != "miniextendr")
        {
            continue;
        }

        if let syn::Meta::List(meta_list) = &attr.meta {
            let tokens = meta_list.tokens.to_string();
            for part in split_top_level_commas(&tokens) {
                let part = part.trim();
                // These mode attrs mean "not ALTREP"
                if matches!(part, "list" | "dataframe" | "externalptr") {
                    return false;
                }
            }
        }
    }

    true
}

/// Helper trait for converting Meta to a normalized string.
trait MetaToString {
    fn to_token_stream_string(&self) -> String;
}

impl MetaToString for syn::Meta {
    fn to_token_stream_string(&self) -> String {
        use quote::ToTokens;
        self.to_token_stream().to_string()
    }
}
