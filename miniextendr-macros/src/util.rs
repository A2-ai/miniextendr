//! Small cross-cutting helpers used by multiple macro modules.

/// Extract `#[cfg(...)]` attributes from a list of attributes.
///
/// These should be propagated to generated items so they are conditionally
/// compiled along with the original function.
pub(crate) fn extract_cfg_attrs(attrs: &[syn::Attribute]) -> Vec<syn::Attribute> {
    attrs
        .iter()
        .filter(|attr| attr.path().is_ident("cfg"))
        .cloned()
        .collect()
}

/// The `struct` / `enum` / `union` keyword of a derive input: where a derive
/// that refuses the item's kind points its error. `DeriveInput`'s own span is
/// its first token (`pub`, or the first `///` line), and `new_spanned` on the
/// input underlines the whole item.
pub(crate) fn data_keyword_span(data: &syn::Data) -> proc_macro2::Span {
    match data {
        syn::Data::Struct(data) => data.struct_token.span,
        syn::Data::Enum(data) => data.enum_token.span,
        syn::Data::Union(data) => data.union_token.span,
    }
}

/// A refusal of a struct's field count, at its fields (`{ .. }` / `( .. )`),
/// or at its name for a unit struct, which has no field tokens to point at.
pub(crate) fn field_count_error(
    ident: &syn::Ident,
    fields: &syn::Fields,
    message: &str,
) -> syn::Error {
    match fields {
        syn::Fields::Unit => syn::Error::new_spanned(ident, message),
        fields => syn::Error::new_spanned(fields, message),
    }
}

/// Rewrites a leading `Self` in `path` to `type_ident`: a path an attribute
/// names (`#[r_data(get = "Self::f")]`, `fallback = "Self::f"`) is called
/// from a free function the macro emits outside any impl, where `Self` means
/// nothing.
pub(crate) fn resolve_self(path: &mut syn::Path, type_ident: &syn::Ident) {
    if let Some(first) = path.segments.first_mut()
        && first.ident == "Self"
    {
        first.ident = syn::Ident::new(&type_ident.to_string(), first.ident.span());
    }
}

/// Format a human-readable source location note from a syntax span.
///
/// Column is reported as 1-based for consistency with editor displays.
pub(crate) fn source_location_doc(span: proc_macro2::Span) -> String {
    let start = span.start();
    format!(
        "Generated from source location line {}, column {}.",
        start.line,
        start.column + 1
    )
}

/// The `(file:line:col)` a wrapper comment gives for a syntax span, e.g.
/// `(lib.rs:114:12)`.
///
/// The file is the one `file!()` names, as in the `# Generated from Rust …`
/// headers, and the column is 1-based. The wrapper writer compares wrappers
/// with every `(<file>.rs:LINE:COL)` position normalized, so a comment in this
/// form doesn't rewrite the wrappers file when only lines above it moved.
pub(crate) fn source_position(span: proc_macro2::Span) -> String {
    let start = span.start();
    format!("({}:{}:{})", span.file(), start.line, start.column + 1)
}

/// Build a `TokenStream` containing a raw string literal from an R wrapper string.
///
/// Every generated wrapper is finalized here, so this is also where calls a
/// formal would shadow are qualified: `formals` holds every R formal of the
/// wrappers in `s`, and each call to a base function that shares a name with
/// one of them is written `base::name(...)`
/// ([`qualify_shadowed_calls`](crate::r_shadowing::qualify_shadowed_calls)).
///
/// The delimiter has one more `#` than the longest run of `#` after a `"` in
/// the wrapper, so a doc comment quoting `"# a footer"` or a default of `"#"`
/// can't end the literal early (#2111). Wrappers beyond the raw delimiter
/// limit or containing carriage returns use an escaped literal.
pub(crate) fn r_wrapper_raw_literal(
    s: &str,
    formals: &std::collections::BTreeSet<String>,
) -> proc_macro2::TokenStream {
    use std::str::FromStr;
    let s = crate::r_shadowing::qualify_shadowed_calls(s, formals);
    let longest = s
        .split('"')
        .skip(1)
        .map(|after_quote| after_quote.bytes().take_while(|&b| b == b'#').count())
        .max()
        .unwrap_or(0);
    // Rust limits raw delimiters to 255 hashes and normalizes line endings.
    if longest >= 255 || s.contains('\r') {
        let framed = format!("\n{s}\n");
        return quote::quote!(#framed);
    }
    let hashes = "#".repeat(longest + 1);
    let raw = format!("r{hashes}\"\n{s}\n\"{hashes}");
    proc_macro2::TokenStream::from_str(&raw).expect("valid raw string literal")
}

#[cfg(test)]
mod tests;
