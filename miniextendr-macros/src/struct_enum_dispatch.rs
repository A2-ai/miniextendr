//! Dispatch `#[miniextendr]` on structs and enums to the appropriate derive helpers.
//!
//! This module handles `#[miniextendr]` when applied to structs or enums (not functions,
//! impl blocks, or traits). It dispatches to the correct derive helper based on:
//!
//! - Item shape (structs → ExternalPtr, fieldless enums → RFactor by default)
//! - Explicit mode attributes (`list`, `dataframe`, `externalptr`, `match_arg`, `factor`)
//! - Preference markers (`prefer = "..."`)
//!
//! # Disambiguation table
//!
//! | Syntax | Result |
//! |---|---|
//! | `#[miniextendr]` / `#[miniextendr(externalptr)]` on struct | ExternalPtr |
//! | `#[miniextendr(list)]` on struct | IntoList + TryFromList + PreferList + TryFromSexp |
//! | `#[miniextendr(dataframe)]` on struct | DataFrameRow (companion has IntoR) |
//! | `#[miniextendr(dataframe(columns))]` on struct | Rooted RVector columns, direct frame input and output |
//! | `#[miniextendr(prefer = "list" / "dataframe" / "externalptr")]` on struct | Same as the explicit mode |
//! | `#[miniextendr(prefer = "native")]` on struct | ExternalPtr without its IntoR + PreferRNativeType |
//! | `#[miniextendr(class = "...", base = "...")]` on struct | Error: use an ALTREP derive |
//! | `#[miniextendr]` on fieldless enum | RFactor |
//! | `#[miniextendr(match_arg)]` on fieldless enum | MatchArg |

enum FrameMode {
    Rows,
    Columns { exact: bool },
}

/// Parsed attributes for `#[miniextendr]` on structs/enums.
///
/// These attributes control which derive path is taken when `#[miniextendr]`
/// is applied to a struct or enum.
#[derive(Default)]
struct StructEnumAttrs {
    /// Removed ALTREP class option; parsed only to reject it with migration guidance.
    class: Option<String>,
    /// Removed ALTREP base option; parsed only to reject it with migration guidance.
    base: Option<String>,
    /// Derive `IntoList` + `TryFromList` + `PreferList` for struct-to-list round-tripping.
    list: bool,
    /// One row (the default for `dataframe`) or a whole frame of rooted columns.
    dataframe: Option<FrameMode>,
    /// Explicitly select the `ExternalPtr` derive.
    externalptr: bool,
    /// Derive `MatchArg` for enum (single-selection from R character scalar).
    match_arg: bool,
    /// Derive `RFactor` for enum (R factor representation).
    factor: bool,
    /// Preference marker string: `"externalptr"`, `"list"`, `"dataframe"`, or `"native"`.
    /// Acts as a soft mode selector when no explicit mode attribute is set.
    prefer: Option<String>,
}

/// Parses the attribute arguments of `#[miniextendr(...)]` when applied to a struct or enum.
///
/// Supports path-style flags (`list`, `dataframe`, `externalptr`, `match_arg`, `factor`)
/// and key-value pairs (`class = "..."`, `base = "..."`, `prefer = "..."`).
///
/// Returns a [`StructEnumAttrs`] on success, or a compile error if an unknown attribute is found.
fn parse_attrs(attr: proc_macro::TokenStream) -> syn::Result<StructEnumAttrs> {
    use syn::parse::Parser;

    let mut attrs = StructEnumAttrs::default();

    // Parse as comma-separated meta items
    let parser = syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated;
    let metas = parser.parse(attr)?;

    for meta in &metas {
        if meta.path().is_ident("dataframe") && attrs.dataframe.is_some() {
            return Err(syn::Error::new_spanned(meta, "choose one `dataframe` mode"));
        }
        match meta {
            syn::Meta::Path(path) => {
                let ident = path
                    .get_ident()
                    .ok_or_else(|| syn::Error::new_spanned(path, "expected identifier"))?;
                match ident.to_string().as_str() {
                    "list" => attrs.list = true,
                    "dataframe" => attrs.dataframe = Some(FrameMode::Rows),
                    "externalptr" => attrs.externalptr = true,
                    "match_arg" => attrs.match_arg = true,
                    "factor" => attrs.factor = true,
                    _ => {
                        return Err(syn::Error::new_spanned(
                            ident,
                            format!(
                                "unknown #[miniextendr] attribute `{}`; expected one of: \
                                 list, dataframe, externalptr, match_arg, factor, prefer, class, base",
                                ident
                            ),
                        ));
                    }
                }
            }
            syn::Meta::NameValue(nv) => {
                let key = nv
                    .path
                    .get_ident()
                    .map(|i| i.to_string())
                    .unwrap_or_default();
                if let syn::Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(s),
                    ..
                }) = &nv.value
                {
                    match key.as_str() {
                        "class" => attrs.class = Some(s.value()),
                        "base" => attrs.base = Some(s.value()),
                        "prefer" => attrs.prefer = Some(s.value()),
                        _ => {
                            return Err(syn::Error::new_spanned(
                                &nv.path,
                                format!(
                                    "unknown #[miniextendr] attribute `{}`; expected one of: \
                                     class, base, prefer",
                                    key
                                ),
                            ));
                        }
                    }
                }
            }
            syn::Meta::List(list) if list.path.is_ident("dataframe") => {
                let (mut columns, mut exact) = (false, false);
                list.parse_nested_meta(|meta| {
                    if meta.path.is_ident("columns") && !columns {
                        columns = true;
                    } else if meta.path.is_ident("exact") && !exact {
                        exact = true;
                    } else {
                        return Err(
                            meta.error("expected `columns` and optionally `exact`, each once")
                        );
                    }
                    Ok(())
                })?;
                if !columns {
                    return Err(syn::Error::new_spanned(
                        list,
                        "use `dataframe(columns, exact)` to reject extra columns",
                    ));
                }
                attrs.dataframe = Some(FrameMode::Columns { exact });
            }
            syn::Meta::List(list) => {
                return Err(syn::Error::new_spanned(
                    list,
                    "unexpected list-style attribute; use path (`list`) or key-value (`class = \"...\"`) syntax",
                ));
            }
        }
    }

    Ok(attrs)
}

/// Returns `true` if every variant of the enum is a unit variant (no fields).
fn is_fieldless_enum(item: &syn::ItemEnum) -> bool {
    item.variants
        .iter()
        .all(|v| matches!(v.fields, syn::Fields::Unit))
}

/// Main dispatch entry point for `#[miniextendr]` on a struct or enum.
///
/// Attempts to parse the item as a struct first, then as an enum.
/// Dispatches to the appropriate derive path based on the parsed attributes
/// and item shape (field count, variant structure).
///
/// Returns the original item plus any generated trait implementations as a combined token stream.
pub fn expand_struct_or_enum(
    attr: proc_macro::TokenStream,
    item: proc_macro::TokenStream,
) -> proc_macro::TokenStream {
    // Try parsing as struct first, then enum
    if let Ok(item_struct) = syn::parse::<syn::ItemStruct>(item.clone()) {
        return expand_struct(attr, item_struct);
    }

    if let Ok(item_enum) = syn::parse::<syn::ItemEnum>(item.clone()) {
        return expand_enum(attr, item, &item_enum);
    }

    // A function (or a method in an impl or trait) whose Rust `...` is not the
    // last parameter doesn't parse as one, so it lands here: name the cause (#1737).
    if let Some(found) = crate::misplaced_dots::find(item.into()) {
        return syn::Error::new_spanned(
            found.dots,
            crate::misplaced_dots::message(found.name.as_deref()),
        )
        .into_compile_error()
        .into();
    }

    // If neither, give a helpful error
    syn::Error::new(
        proc_macro2::Span::call_site(),
        "#[miniextendr] on non-function items requires a struct or enum",
    )
    .into_compile_error()
    .into()
}

/// Dispatches `#[miniextendr]` on a struct to the correct derive path.
///
/// Decision logic:
/// - ALTREP attrs (`class`/`base`): compile error with migration guidance
///   (ALTREP via `#[miniextendr]` is removed — use the `#[derive(Altrep*)]`
///   family)
/// - `list` mode: `#[derive(IntoList, TryFromList, PreferList)]` plus direct list input
/// - `dataframe` mode: `#[derive(DataFrameRow)]` (the companion gets `IntoR`)
/// - Default or explicit `externalptr`: `ExternalPtr`
/// - `prefer = "native"`: `ExternalPtr` (without the `IntoExternalPtr` marker,
///   #1283) + `PreferRNativeType` marker
fn expand_struct(
    attr: proc_macro::TokenStream,
    item_struct: syn::ItemStruct,
) -> proc_macro::TokenStream {
    let attrs = match parse_attrs(attr) {
        Ok(a) => a,
        Err(e) => return e.into_compile_error().into(),
    };

    let has_altrep_attrs = attrs.class.is_some() || attrs.base.is_some();
    let has_mode_attr = attrs.list || attrs.dataframe.is_some() || attrs.externalptr;

    // Resolve prefer into a mode if no explicit mode attr is set
    let effective_list = attrs.list || (!has_mode_attr && attrs.prefer.as_deref() == Some("list"));
    let effective_dataframe = attrs.dataframe.is_some()
        || (!has_mode_attr && attrs.prefer.as_deref() == Some("dataframe"));
    let effective_externalptr =
        attrs.externalptr || (!has_mode_attr && attrs.prefer.as_deref() == Some("externalptr"));
    let effective_mode = effective_list || effective_dataframe || effective_externalptr;

    // ALTREP attrs without a mode: error with migration guidance.
    // ALTREP via #[miniextendr] is removed — use #[derive(Altrep)] instead.
    if has_altrep_attrs && !effective_mode {
        return syn::Error::new(
            item_struct.ident.span(),
            "#[miniextendr] no longer supports ALTREP (class/base attributes). \
             Use #[derive(miniextendr_api::Altrep)] with #[altrep(class = \"...\")] instead.",
        )
        .into_compile_error()
        .into();
    }

    // A list's class belongs on the derive's own attribute.
    if effective_list && attrs.class.is_some() {
        return syn::Error::new(
            item_struct.ident.span(),
            "in list mode, set the list's class with #[into_list(class = \"...\")] \
             on the struct",
        )
        .into_compile_error()
        .into();
    }

    // Reject ALTREP attrs on non-ALTREP paths
    if has_altrep_attrs && effective_mode {
        return syn::Error::new(
            item_struct.ident.span(),
            "cannot combine ALTREP attributes (class, base) with mode attributes (list, dataframe, externalptr)",
        )
        .into_compile_error()
        .into();
    }

    // Check for conflicting mode attrs
    let mode_count = [effective_list, effective_dataframe, effective_externalptr]
        .iter()
        .filter(|&&b| b)
        .count();
    if mode_count > 1 {
        return syn::Error::new(
            item_struct.ident.span(),
            "only one of `list`, `dataframe`, `externalptr` can be specified",
        )
        .into_compile_error()
        .into();
    }

    // Validate prefer value
    if let Some(ref prefer) = attrs.prefer
        && !matches!(
            prefer.as_str(),
            "externalptr" | "list" | "dataframe" | "native"
        )
    {
        return syn::Error::new(
            item_struct.ident.span(),
            format!(
                "unknown prefer value `{}`; expected one of: externalptr, list, dataframe, native",
                prefer
            ),
        )
        .into_compile_error()
        .into();
    }

    // Emit actual derives so rustc registers their helper attributes (#2024).
    // Calling their implementations directly would leave unclaimed helpers on
    // the struct; stripping them would hide options from other derives.
    if effective_list {
        // Only list mode chooses lists for input. A standalone TryFromList can
        // coexist with a different TryFromSexp implementation on the same type.
        let name = &item_struct.ident;
        let mut generics = item_struct.generics.clone();
        generics.make_where_clause().predicates.push(syn::parse_quote!(
            Self: ::core::convert::TryFrom<::miniextendr_api::List, Error = ::miniextendr_api::from_r::SexpError>
        ));
        let (impl_generics, ty_generics, where_clause) = generics.split_for_impl();
        return quote::quote! {
            #[derive(
                ::miniextendr_api::IntoList,
                ::miniextendr_api::TryFromList,
                ::miniextendr_api::PreferList,
            )]
            #item_struct

            impl #impl_generics ::miniextendr_api::TryFromSexp for #name #ty_generics #where_clause {
                ::miniextendr_api::owned_sexp!();
                type Error = ::miniextendr_api::from_r::SexpError;

                fn try_from_sexp(sexp: ::miniextendr_api::SEXP) -> ::core::result::Result<Self, Self::Error> {
                    let list = <::miniextendr_api::List as ::miniextendr_api::TryFromSexp>::try_from_sexp(sexp)?;
                    <Self as ::core::convert::TryFrom<::miniextendr_api::List>>::try_from(list)
                }
            }
        }
        .into();
    }

    if let Some(FrameMode::Columns { exact }) = attrs.dataframe {
        return crate::dataframe_derive::columns::expand(item_struct, exact)
            .unwrap_or_else(syn::Error::into_compile_error)
            .into();
    }

    if effective_dataframe {
        // Row columns do not need an IntoList implementation on the row.
        return quote::quote! {
            #[derive(::miniextendr_api::DataFrameRow)]
            #item_struct
        }
        .into();
    }

    if attrs.prefer.as_deref() == Some("native") {
        // Keep the sidecar and typed handle. PreferRNativeType owns IntoR
        // (#1283). The helper attribute follows the derive that declares it.
        quote::quote! {
            #[derive(::miniextendr_api::ExternalPtr, ::miniextendr_api::PreferRNativeType)]
            #[externalptr(no_into_r)]
            #item_struct
        }
    } else {
        quote::quote! {
            #[derive(::miniextendr_api::ExternalPtr)]
            #item_struct
        }
    }
    .into()
}

/// Dispatches `#[miniextendr]` on a fieldless enum to the correct derive path.
///
/// Only C-style (fieldless) enums are supported. Dispatches to:
/// - `match_arg` mode: `MatchArg` derive (single-selection from R character scalar)
/// - `factor` mode or default: `RFactor` derive (R factor representation)
fn expand_enum(
    attr: proc_macro::TokenStream,
    item: proc_macro::TokenStream,
    item_enum: &syn::ItemEnum,
) -> proc_macro::TokenStream {
    let attrs = match parse_attrs(attr) {
        Ok(a) => a,
        Err(e) => return e.into_compile_error().into(),
    };

    if matches!(attrs.dataframe, Some(FrameMode::Columns { .. })) {
        return syn::Error::new_spanned(
            &item_enum.ident,
            "dataframe(columns) requires a named-field struct",
        )
        .into_compile_error()
        .into();
    }
    if !is_fieldless_enum(item_enum) {
        return syn::Error::new(
            item_enum.ident.span(),
            "#[miniextendr] on enums requires all variants to be fieldless (C-style)",
        )
        .into_compile_error()
        .into();
    }

    let derive_input: syn::DeriveInput = match syn::parse(item.clone()) {
        Ok(d) => d,
        Err(e) => return e.into_compile_error().into(),
    };
    let derive_input = strip_miniextendr_attrs(derive_input);

    let item_ts: proc_macro2::TokenStream = item.into();

    if attrs.match_arg {
        // MatchArg mode
        let result = crate::match_arg_derive::derive_match_arg(derive_input);
        return match result {
            Ok(ts) => quote::quote! { #item_ts #ts }.into(),
            Err(e) => e.into_compile_error().into(),
        };
    }

    if attrs.factor {
        // Explicit factor mode
        let result = crate::factor_derive::derive_r_factor(derive_input);
        return match result {
            Ok(ts) => quote::quote! { #item_ts #ts }.into(),
            Err(e) => e.into_compile_error().into(),
        };
    }

    // Default: RFactor
    let result = crate::factor_derive::derive_r_factor(derive_input);
    match result {
        Ok(ts) => quote::quote! { #item_ts #ts }.into(),
        Err(e) => e.into_compile_error().into(),
    }
}

/// Strip `#[miniextendr(...)]` attributes from a DeriveInput.
///
/// Derive helpers don't expect `#[miniextendr]` attributes and may fail or
/// misinterpret them. We strip them before forwarding.
fn strip_miniextendr_attrs(mut input: syn::DeriveInput) -> syn::DeriveInput {
    input
        .attrs
        .retain(|attr| !attr.path().is_ident("miniextendr"));
    input
}
