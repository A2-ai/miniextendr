//! Write-time placeholder & symbol-name formatting for the match_arg pipeline.
//!
//! Tradeoff signpost: this module is the **wiring** between the
//! `#[derive(MatchArg)]` proc macro (see `match_arg_derive`) and the
//! wrapper writer's substitution pass. The `match.arg` codegen path
//! deliberately splits responsibilities — the proc macro emits placeholders
//! into the R wrapper, and the wrapper writer resolves them to a concrete `c("a",
//! "b", ...)` literal (and the check's `aliases =` argument, if any) at
//! write time using `MX_MATCH_ARG_CHOICES`. That
//! split lets the variant list change without re-running `cargo expand` on
//! every consumer. Compared to hand-rolling `match.arg` in a wrapper body,
//! the user gets partial matching, R-visible defaults, and `@param` doc
//! lines for free, without ever stringifying the variant list in source.
//!
//! All three placeholders (`choices_placeholder`, `aliases_placeholder`,
//! `param_doc_placeholder`) are keyed by the parameter's C wrapper and its
//! Rust name, `<prefix><c_ident>.<rust_name>.`. The writer replaces each
//! occurrence of the text, so no two parameters may share a placeholder, and
//! none may start another one. A Rust identifier can't hold a `.`, so
//! `plot(type_kind)` and `plot_type(kind)`, or the parameters `a` and `a__b`
//! of one function, stay apart (#1677). The Rust name is used also for a
//! parameter that declares an R formal (#1842).

/// Start of every [`choices_placeholder`]. The shadowing pass
/// (`r_shadowing`) reads a name with this prefix as a call to `c`, which is
/// what the placeholder becomes.
pub(crate) const CHOICES_PLACEHOLDER_PREFIX: &str = ".__MX_MATCH_ARG_CHOICES_";

/// R-side placeholder that the wrapper writer resolves to a `c("a", "b", ...)` literal
/// at write time. Substituted by `MX_MATCH_ARG_CHOICES` entries.
pub(crate) fn choices_placeholder(c_ident: &str, rust_name: &str) -> String {
    format!("{CHOICES_PLACEHOLDER_PREFIX}{c_ident}.{rust_name}.")
}

/// Start of every [`aliases_placeholder`].
pub(crate) const ALIASES_PLACEHOLDER_PREFIX: &str = ".__MX_MATCH_ARG_ALIASES_";

/// R-side placeholder for the trailing `aliases =` argument of a `match_arg`
/// parameter's check (#1843), written as `, <placeholder>` after the other
/// arguments. The wrapper writer replaces `, <placeholder>` with
/// `, aliases = base::c("grey" = "gray")`, or with nothing when the type has
/// no aliases (`registry::match_arg_aliases_arg`), from the same
/// `MX_MATCH_ARG_CHOICES` entry as [`choices_placeholder`]. The macro can't
/// tell which: `MatchArg::ALIASES` resolves at link time, as `CHOICES` does.
pub(crate) fn aliases_placeholder(c_ident: &str, rust_name: &str) -> String {
    format!("{ALIASES_PLACEHOLDER_PREFIX}{c_ident}.{rust_name}.")
}

/// R-side placeholder for the `@param` doc line, substituted by
/// `MX_MATCH_ARG_PARAM_DOCS` entries at write time. See #210.
pub(crate) fn param_doc_placeholder(c_ident: &str, rust_name: &str) -> String {
    format!(".__MX_MATCH_ARG_PARAM_DOC_{c_ident}.{rust_name}.")
}

/// Extract the unquoted form of a user-supplied `default = "..."` literal
/// for a `match_arg` parameter.
///
/// The user writes the value as it appears in R source, so a string default
/// is `default = "\"zstd\""` — the `String` we receive is `"zstd"` (with the
/// quote chars). Strip the outer quotes if present; otherwise pass the raw
/// value through unchanged. The write-time pass validates the result against
/// the enum's `CHOICES` and panics on miss, so a malformed literal (e.g.
/// `default = "1L"`) still surfaces as a clear error at wrapper generation.
pub(crate) fn extract_match_arg_default(raw: &str) -> String {
    raw.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(raw)
        .to_string()
}

/// The `@param` line a `match_arg` parameter's [`param_doc_placeholder`]
/// becomes.
pub(crate) struct ChoiceDoc {
    /// Several choices may be given: "One or more of ...".
    pub(crate) several_ok: bool,
    /// The text after the rendered choice list, from
    /// `ParamAttrs::choice_doc_suffix` (", or NULL for no choice" for an
    /// `Option<T>` param, #1473; the omission note for `Missing<T>`, #1551).
    pub(crate) suffix: String,
}

/// Register one `match_arg` parameter's choices (`MX_MATCH_ARG_CHOICES`) and,
/// with a `doc`, its `@param` line (`MX_MATCH_ARG_PARAM_DOCS`), for the
/// placeholders above. Shared by free functions (`lib.rs`) and impl methods
/// (`miniextendr_impl.rs`).
///
/// `preferred_default` is the unquoted form of the user's `default = "..."`
/// (e.g. `"zstd"`). Pass `""` when the user supplied no default — the write
/// pass then keeps the natural enum order.
///
/// The statics sit in an anonymous `const _`: nothing in Rust names them, and
/// a name built from the function and the parameter would repeat for
/// `plot(type_kind)` and `plot_type(kind)` (#1677).
pub(crate) fn choice_entries(
    cfg_attrs: &[syn::Attribute],
    c_ident: &str,
    rust_name: &str,
    choices_ty: &syn::Type,
    preferred_default: &str,
    doc: Option<ChoiceDoc>,
) -> proc_macro2::TokenStream {
    let placeholder = choices_placeholder(c_ident, rust_name);
    let aliases_placeholder = aliases_placeholder(c_ident, rust_name);
    let doc = doc.map(|ChoiceDoc { several_ok, suffix }| {
        let placeholder = param_doc_placeholder(c_ident, rust_name);
        quote::quote! {
            #[cfg_attr(not(target_arch = "wasm32"), ::miniextendr_api::linkme::distributed_slice(::miniextendr_api::registry::MX_MATCH_ARG_PARAM_DOCS), linkme(crate = ::miniextendr_api::linkme))]
            static PARAM_DOC: ::miniextendr_api::registry::MatchArgParamDocEntry =
                ::miniextendr_api::registry::MatchArgParamDocEntry {
                    placeholder: #placeholder,
                    several_ok: #several_ok,
                    suffix: #suffix,
                    choices_entry: &CHOICES,
                };
        }
    });
    quote::quote! {
        #(#cfg_attrs)*
        const _: () = {
            #[cfg_attr(not(target_arch = "wasm32"), ::miniextendr_api::linkme::distributed_slice(::miniextendr_api::registry::MX_MATCH_ARG_CHOICES), linkme(crate = ::miniextendr_api::linkme))]
            static CHOICES: ::miniextendr_api::registry::MatchArgChoicesEntry =
                ::miniextendr_api::registry::MatchArgChoicesEntry {
                    placeholder: #placeholder,
                    choices: <#choices_ty as ::miniextendr_api::match_arg::MatchArg>::CHOICES,
                    choice_docs: <#choices_ty as ::miniextendr_api::match_arg::MatchArg>::CHOICE_DOCS,
                    preferred_default: #preferred_default,
                    aliases_placeholder: #aliases_placeholder,
                    aliases: <#choices_ty as ::miniextendr_api::match_arg::MatchArg>::ALIASES,
                };
            #doc
        };
    }
}
