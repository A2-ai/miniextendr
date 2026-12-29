//! Naming helpers for the static symbols the `#[miniextendr]` attribute emits.
//!
//! These formatters live in one place so the attribute macro and any later
//! consumer (e.g. a registration-chasing linter) can compute the exact same
//! identifiers from a source `syn::Ident`.

use syn::ext::IdentExt;

// region: raw identifiers
//
// Rust keywords are ordinary R names (`type`, `where`, `match`, `mod`, ...),
// so users spell them as raw identifiers: `fn r#match(r#where: &str)`. The
// `r#` prefix is Rust surface syntax only — `Display` for `syn::Ident` keeps it
// (`"r#where"`), which is neither a valid R name, nor a valid C symbol
// fragment, nor accepted by `syn::Ident::new` / `format_ident!`. Every place
// that turns a user identifier into a *name* (R formals, R function/method
// names, list/data-frame column names, C symbols, HashMap keys, synthesized
// Rust bindings) must go through `ident_name` / `unraw` instead of
// `to_string()` / direct interpolation. Token positions (`quote! { #ident }`)
// keep the raw ident — `r#where` is what the Rust side needs.

/// The user's identifier as a plain name: `r#where` → `"where"`, `x` → `"x"`.
pub(crate) fn ident_name(ident: &syn::Ident) -> String {
    ident.unraw().to_string()
}

/// The user's identifier without its `r#` prefix, for `format_ident!` /
/// `quote!` interpolation into *synthesized* identifiers (`__storage_where`).
/// Not for emitting the identifier itself — `where` is not a valid binding.
pub(crate) fn unraw(ident: &syn::Ident) -> syn::Ident {
    ident.unraw()
}

// syn accepts `gen` as a plain identifier, but generated tokens use Rust 2024.
fn parse_ident(name: &str) -> syn::Result<syn::Ident> {
    if name == "gen" {
        return Ok(syn::Ident::new_raw(name, proc_macro2::Span::call_site()));
    }
    syn::parse_str(name)
}

/// A user-supplied label only becomes a Rust field if it round-trips exactly.
/// Never let the Rust lexer trim spaces, interpret comments or strip a
/// literal `r#` from an R column label.
pub(crate) fn try_name_ident(name: &str) -> Option<syn::Ident> {
    if name.is_empty()
        || name
            .bytes()
            .any(|b| b.is_ascii() && !b.is_ascii_alphanumeric() && b != b'_')
    {
        return None;
    }
    let ident = parse_ident(name)
        .or_else(|_| syn::parse_str(&format!("r#{name}")))
        .ok()?;
    (ident_name(&ident) == name).then_some(ident)
}

/// Recreate an identifier from a Rust name, escaping keywords. For arbitrary
/// R labels use `try_name_ident` instead.
pub(crate) fn name_ident(name: &str) -> syn::Ident {
    parse_ident(name).unwrap_or_else(|_| syn::Ident::new_raw(name, proc_macro2::Span::call_site()))
}
// endregion

/// Local repr(C) type for a concrete trait vtable. Only the static beside it
/// is exported to C; this type reproduces the declaration's supplied layout.
pub(crate) fn vtable_layout_ident(trait_name: &syn::Ident, type_name: &str) -> syn::Ident {
    let table = vtable_static_ident(trait_name, type_name);
    quote::format_ident!("{table}_Layout")
}

/// Identifier for the registration entry holding the R wrapper source.
///
/// Returns `R_WRAPPER_{rust_ident}`, preserving case.
pub(crate) fn r_wrapper_const_ident_for(rust_ident: &syn::Ident) -> syn::Ident {
    let name = unraw(rust_ident);
    quote::format_ident!("R_WRAPPER_{name}")
}

/// The binder of a conditional bound, `for<'__mx_cond> FieldTy: Trait`.
///
/// A where clause on a concrete type that does not hold is an error where the
/// impl is written (E0277). Behind a higher-ranked binder the same bound is
/// checked where the impl is used, so the impl just does not apply to that
/// type. Derives use it for impls that exist only when the user's field types
/// allow them, such as a companion's `Debug`. The name stays clear of user
/// lifetimes, which a binder must not shadow (E0496).
pub(crate) fn conditional_bound_lifetime() -> syn::Lifetime {
    syn::Lifetime::new("'__mx_cond", proc_macro2::Span::call_site())
}

/// The C wrapper's receiver slot, shared with method extraction and return
/// handling. Its prefix keeps every user parameter from replacing the original
/// R handle after conversion ([`check_parameter_name`]).
pub(crate) fn self_sexp_ident() -> syn::Ident {
    syn::Ident::new("__mx_self_sexp", proc_macro2::Span::mixed_site())
}

/// The C wrapper's call slot. Use the same mixed-site span for the parameter
/// and every reference, including those in `quote_spanned!` conversions:
/// the slot must survive a `macro_rules!` expansion (#1489).
pub(crate) fn call_slot_ident() -> syn::Ident {
    syn::Ident::new("__miniextendr_call", proc_macro2::Span::mixed_site())
}

/// Refuse a Rust parameter whose name starts like the names generated code
/// binds: `__mx_` and `__miniextendr_` are the framework's. The wrapper, the
/// trait shims and the View method convert each argument into a binding of
/// the parameter's own name, next to bindings such as `__mx_roots`, and a
/// clash is a type error inside the macro output (#1677). R names need no such
/// rule: the framework's start with a `.`, which no Rust identifier can hold.
pub(crate) fn check_parameter_name(ident: &syn::Ident) -> syn::Result<()> {
    let name = ident_name(ident);
    match ["__mx_", "__miniextendr_"]
        .into_iter()
        .find(|prefix| name.starts_with(prefix))
    {
        Some(prefix) => Err(syn::Error::new(
            ident.span(),
            format!(
                "parameter `{name}` starts with `{prefix}`, a prefix of the names the generated \
                 Rust code uses itself. Rename the parameter."
            ),
        )),
        None => Ok(()),
    }
}

/// The error a failed argument conversion binds, for the same reason as
/// [`call_slot_ident`]: the binding and the expressions that read it are
/// built in different templates.
pub(crate) fn conversion_error_ident() -> syn::Ident {
    syn::Ident::new("__mx_err", proc_macro2::Span::call_site())
}

/// A private export name for a trait's metadata macro. The public macro is
/// re-exported beside the trait under the trait's own name, in Rust's separate
/// macro namespace, so imports carry both. An expansion-local suffix prevents
/// same-named traits in different modules from colliding at the crate root.
/// This name never enters the trait tag or any C/wasm registration symbol.
pub(crate) fn trait_metadata_macro_ident(trait_name: &syn::Ident) -> syn::Ident {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let suffix = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = unraw(trait_name);
    quote::format_ident!("__mx_trait_metadata_{name}_{suffix}")
}

// region: crate-prefixed C symbol naming (#1273)
//
// Every `#[miniextendr]`-emitted `#[no_mangle]` C symbol is prefixed with the
// consuming crate's name so that two packages loaded into the same webR
// session (which share one GOT under Emscripten's SIDE_MODULE model) can't
// have the first-loaded package's definition of a name silently win for a
// later package's identically-named export. Native `dyn.load` with
// `RTLD_LOCAL` was never affected — this is purely a wasm cross-package
// hygiene fix — but the prefix is applied unconditionally on every target so
// there's a single code path and no target-dependent symbol shape.
//
// Registration name and linker symbol name are kept identical everywhere
// (the invariant the wasm snapshot writer,
// `miniextendr-api/src/wasm_registry_writer.rs`, depends on to reconstruct
// `extern "C" { fn <name>(...); }` blocks from `R_CallMethodDef.name`) — so
// every formatter below produces the *one* string used for both the
// `#[no_mangle]` fn/static definition and its registration entry.

/// The consuming crate's name, used as the prefix for every macro-emitted
/// `#[no_mangle]` C symbol.
///
/// Reads `CARGO_CRATE_NAME`, which cargo sets (with hyphens already
/// normalized to underscores) for the rustc invocation that expands this
/// proc macro — the same precedent `miniextendr_init!()` relies on
/// (`lib.rs`, `miniextendr_init` fn). Real macro expansion (i.e. compiling a
/// downstream crate through cargo) always has this set.
///
/// Falls back to `CARGO_PKG_NAME` (normalized the same way, since it is
/// *not* auto-normalized) for the one context where `CARGO_CRATE_NAME` is
/// absent: this crate's own unit/insta tests call codegen functions directly
/// at test *runtime* rather than through real macro expansion, and cargo
/// does not forward `CARGO_CRATE_NAME` to a test binary's process
/// environment (verified empirically — only `CARGO_PKG_*` vars are). Falls
/// back further to the literal `"crate"` if even that is absent (e.g. a
/// direct `rustc` invocation bypassing cargo entirely).
pub(crate) fn crate_prefix() -> String {
    std::env::var("CARGO_CRATE_NAME").unwrap_or_else(|_| {
        std::env::var("CARGO_PKG_NAME")
            .map(|n| n.replace('-', "_"))
            .unwrap_or_else(|_| "crate".to_string())
    })
}

/// Escape an ambiguous join (#1677). A Rust identifier cannot start with a
/// digit, so `0` after the fixed prefix is disjoint from every ordinary name.
/// Each component then has its byte length, even when it contains underscores
/// or digits itself. Both host and wasm expansion use the same spelling.
fn encoded_parts(parts: &[&str]) -> String {
    let mut encoded = String::from("0");
    for part in parts {
        encoded.push_str(&format!("_{}_{part}", part.len()));
    }
    encoded
}

/// A Rust type's name inside a write-time placeholder that `__` closes, such
/// as `.__MX_CLASS_REF_<name>__`. The writer reads the name up to the first
/// `__`, so one that contains `__` or ends in `_` (`Grid_`) carries its length
/// in front, `5.Grid_`: no Rust name starts with a digit (#1677). Read by
/// `registry::placeholder_name` in `miniextendr-api`.
pub(crate) fn placeholder_name(name: &str) -> std::borrow::Cow<'_, str> {
    if name.contains("__") || name.ends_with('_') {
        format!("{}.{name}", name.len()).into()
    } else {
        name.into()
    }
}

/// Free functions, inherent methods and trait members share `C_<crate>_`.
/// Keep the usual spelling only if splitting recovers the *same* components:
/// `A___b` splits as `A::_b`, so `A_::b` and the free function `A___b` need
/// escapes. The `_mx_` family belongs to derived helpers such as field readers.
fn wrapper_suffix(parts: &[&str]) -> String {
    let joined = parts.join("__");
    if joined.starts_with("_mx_") || !joined.split("__").eq(parts.iter().copied()) {
        encoded_parts(parts)
    } else {
        joined
    }
}

/// A fixed pair needs only the first separator to round-trip, so ordinary
/// field and method names such as `total_count` keep their spelling.
fn symbol_pair(first: &str, separator: &str, second: &str) -> String {
    let joined = format!("{first}{separator}{second}");
    if joined.split_once(separator) == Some((first, second)) {
        joined
    } else {
        encoded_parts(&[first, second])
    }
}

/// `C_<crate>_<fn>` — bare-fn C wrapper identifier (internal-wrapper arm
/// only; `extern`/`#[export_name]` fns pass through untouched and own their
/// own cross-package uniqueness).
pub(crate) fn bare_fn_c_wrapper_ident(rust_ident: &syn::Ident) -> syn::Ident {
    let prefix = crate_prefix();
    let suffix = wrapper_suffix(&[&ident_name(rust_ident)]);
    quote::format_ident!("C_{prefix}_{suffix}")
}

/// `C_<crate>__mx_frame_<fn>` — the frame entry of a bare fn whose R wrapper
/// passes its frame (`miniextendr_api::frame`): a second routine next to
/// [`bare_fn_c_wrapper_ident`]'s. `wrapper_suffix` keeps the `_mx_` family
/// from every function's own C wrapper, so the two names never meet.
pub(crate) fn bare_fn_frame_entry_ident(rust_ident: &syn::Ident) -> syn::Ident {
    let prefix = crate_prefix();
    let suffix = wrapper_suffix(&[&ident_name(rust_ident)]);
    quote::format_ident!("C_{prefix}__mx_frame_{suffix}")
}

/// `C_<crate>_<Type>__<method>` — impl-method C wrapper identifier.
pub(crate) fn impl_method_c_wrapper_ident(
    type_ident: &syn::Ident,
    method_ident: &syn::Ident,
) -> syn::Ident {
    let prefix = crate_prefix();
    let suffix = wrapper_suffix(&[&ident_name(type_ident), &ident_name(method_ident)]);
    quote::format_ident!("C_{prefix}_{suffix}")
}

fn trait_member_suffix(
    type_ident: &syn::Ident,
    trait_name: &syn::Ident,
    member_ident: &syn::Ident,
) -> String {
    wrapper_suffix(&[
        &ident_name(type_ident),
        &ident_name(trait_name),
        &ident_name(member_ident),
    ])
}

/// `C_<crate>_<Type>__<Trait>__<member>` as a `String` — shared by
/// `TraitMethod` and `TraitConst`, and by both the ident and string forms
/// each needs, so the format string can't drift across the four call sites
/// that used to duplicate it.
pub(crate) fn trait_member_c_wrapper_string(
    type_ident: &syn::Ident,
    trait_name: &syn::Ident,
    member_ident: &syn::Ident,
) -> String {
    let prefix = crate_prefix();
    let suffix = trait_member_suffix(type_ident, trait_name, member_ident);
    format!("C_{prefix}_{suffix}")
}

/// Same as [`trait_member_c_wrapper_string`], as a `syn::Ident` for Rust
/// token generation.
pub(crate) fn trait_member_c_wrapper_ident(
    type_ident: &syn::Ident,
    trait_name: &syn::Ident,
    member_ident: &syn::Ident,
) -> syn::Ident {
    quote::format_ident!(
        "{}",
        trait_member_c_wrapper_string(type_ident, trait_name, member_ident)
    )
}

/// Shared by the getter, setter and their registration and S7 property statics.
pub(crate) fn sidecar_field_suffix(type_name: &str, field_name: &str) -> String {
    symbol_pair(type_name, "_", field_name)
}

/// `C_<crate>__mx_rdata_get_<Type>_<field>` — sidecar field getter C symbol.
pub(crate) fn sidecar_getter_c_name(type_name: &str, field_name: &str) -> String {
    let prefix = crate_prefix();
    let suffix = sidecar_field_suffix(type_name, field_name);
    format!("C_{prefix}__mx_rdata_get_{suffix}")
}

/// One S3 list projection entry for a type with public fields.
pub(crate) fn sidecar_list_c_name(type_name: &str) -> String {
    let prefix = crate_prefix();
    format!("C_{prefix}__mx_rdata_list_{type_name}")
}

/// One native entry for `[<-` on writable list-like S3 pointers.
pub(crate) fn sidecar_assign_c_name(type_name: &str) -> String {
    format!("C_{}__mx_rdata_assign_{type_name}", crate_prefix())
}

/// `C_<crate>__mx_rdata_set_<Type>_<field>` — sidecar field setter C symbol.
pub(crate) fn sidecar_setter_c_name(type_name: &str, field_name: &str) -> String {
    let prefix = crate_prefix();
    let suffix = sidecar_field_suffix(type_name, field_name);
    format!("C_{prefix}__mx_rdata_set_{suffix}")
}

/// `C_<crate>__mx_all_equal_<Type>` — the field reader of the `all.equal()`
/// method of `#[derive(AllEqual)]` (#2149).
pub(crate) fn all_equal_c_name(type_name: &str) -> String {
    let prefix = crate_prefix();
    format!("C_{prefix}__mx_all_equal_{type_name}")
}

/// `C_<crate>__mx_rdata_live_<Type>` — the liveness check of a type with
/// `#[externalptr(restored(refuse = "every_read"))]` (#1901).
pub(crate) fn sidecar_live_c_name(type_name: &str) -> String {
    let prefix = crate_prefix();
    format!("C_{prefix}__mx_rdata_live_{type_name}")
}

/// The one S3 reader of a type's public fields, for both `$` and `[[`.
pub(crate) fn sidecar_read_c_name(type_name: &str) -> String {
    let prefix = crate_prefix();
    format!("C_{prefix}__mx_rdata_read_{type_name}")
}

/// `C_<crate>__mx_rdata_fallback_<Type>` — the field fallback of an S4
/// or env class with `r_data_accessors` (`fallback = "Self::f"`, #2150),
/// which the impl block that has it emits.
pub(crate) fn sidecar_fallback_c_name(type_name: &str) -> String {
    let prefix = crate_prefix();
    format!("C_{prefix}__mx_rdata_fallback_{type_name}")
}

/// `C_<crate>__mx_rdata_names_<Type>` — the names the field fallback
/// answers, for `.DollarNames()` (`fallback_names = "Self::g"`, #2150).
pub(crate) fn sidecar_fallback_names_c_name(type_name: &str) -> String {
    let prefix = crate_prefix();
    format!("C_{prefix}__mx_rdata_names_{type_name}")
}

/// The R helpers `#[derive(ExternalPtr)]` emits for a type's sidecar fields
/// and the `$` / `[[` field methods of `r_data_accessors` call (#1848).
#[derive(Debug, Clone, Copy)]
pub(crate) enum RDataHelper {
    /// `.rdata_fields_<Type>`: the field names, a character vector.
    Fields,
    /// `.rdata_positions_<Type>`: the named subscript map, built once.
    Positions,
    /// `.rdata_get_<Type>(x, name)`: the field's getter `.Call()`.
    Get,
    /// `.rdata_list_<Type>`: the bulk getter, or NULL for mixed fields.
    List,
    /// `.rdata_set_<Type>(x, name, value)`: the field's setter `.Call()`.
    Set,
    /// `.rdata_no_field_<Type>(name, env, cls)`: the `miniextendr_no_field`
    /// error, naming the R class `cls` the method serves.
    NoField,
    /// `.rdata_read_only_<Type>(name, x, env, why)`: the
    /// `miniextendr_read_only_field` error of a write to a field R can't
    /// write, a `Computed` or `#[r_data(read_only)]` one or any under
    /// `r_data_accessors = "read_only"` (#2268), naming the R class of `x`
    /// and with `field_error(read_only_hint = ...)` after it.
    ReadOnly,
    /// `.rdata_error_class_<Type>`: the classes the field methods put in
    /// front of their own errors, `#[externalptr(field_error(class = ...))]`
    /// (#1899); `NULL` without them.
    ErrorClass,
    /// Liveness check emitted only for `restored(refuse = "every_read")`.
    Live,
}

/// `.rdata_<helper>_<Type>`: the R name of a sidecar field helper, named by
/// the Rust type (not an impl's `class = "..."`), since the derive only knows
/// the type.
pub(crate) fn rdata_helper_name(helper: RDataHelper, type_name: &str) -> String {
    let helper = match helper {
        RDataHelper::Fields => "fields",
        RDataHelper::Positions => "positions",
        RDataHelper::Get => "get",
        RDataHelper::List => "list",
        RDataHelper::Set => "set",
        RDataHelper::NoField => "no_field",
        RDataHelper::ReadOnly => "read_only",
        RDataHelper::ErrorClass => "error_class",
        RDataHelper::Live => "live",
    };
    format!(".rdata_{helper}_{type_name}")
}

/// `__mx_altrep_reg_<crate>_<Ident>` — ALTREP class registration fn.
pub(crate) fn altrep_reg_fn_ident(ident: &syn::Ident) -> syn::Ident {
    let prefix = crate_prefix();
    quote::format_ident!("__mx_altrep_reg_{prefix}_{ident}")
}

/// `__mx_snapshot_reg_<crate>_<Ident>_<hash>` — the registration fn of an
/// `ExternalPtr` type's carrier class (#2186).
///
/// Hash the site, excluding the build directory (host and webR differ
/// there). A macro can emit several monomorphizations at one span.
pub(crate) fn snapshot_reg_fn_ident(ty: &syn::Type) -> syn::Ident {
    use syn::spanned::Spanned;
    let span = ty.span();
    let file = span.file();
    let file = file.rsplit(['/', '\\']).next().unwrap_or(&file);
    let start = span.start();
    snapshot_reg_fn_at(ty, file, start.line, start.column)
}

fn snapshot_reg_fn_at(ty: &syn::Type, file: &str, line: usize, column: usize) -> syn::Ident {
    let prefix = crate_prefix();
    let mut site = format!("{file}:{line}:{column}");
    // Keep existing derive symbols in webR registries byte-for-byte.
    // Qualified and generic types also need their full spelling.
    if !matches!(ty, syn::Type::Path(path) if path.path.get_ident().is_some()) {
        site.push(':');
        site.push_str(&crate::type_inspect::type_display(ty));
    }
    let hash = site.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    let ident = match ty {
        syn::Type::Path(path) => path.path.segments.last().map(|seg| ident_name(&seg.ident)),
        _ => None,
    }
    .unwrap_or_else(|| "type".to_owned());
    quote::format_ident!("__mx_snapshot_reg_{prefix}_{ident}_{hash:016x}")
}

/// `__VTABLE_<crate>_<Trait>_FOR_<Type>` — trait-impl vtable static.
/// Preserve spelling: Rust distinguishes `Counter` from `counter`, as must
/// both the Rust identifier and the exported linker symbol. `type_name` may
/// carry the existing generic-argument hash suffix.
pub(crate) fn vtable_static_ident(trait_name: &syn::Ident, type_name: &str) -> syn::Ident {
    let prefix = crate_prefix();
    let suffix = symbol_pair(&ident_name(trait_name), "_FOR_", type_name);
    quote::format_ident!("__VTABLE_{prefix}_{suffix}")
}

/// Trait tag, shared by the declaration and both impl expansion paths.
pub(crate) fn trait_tag_ident(trait_name: &syn::Ident) -> syn::Ident {
    let trait_name = unraw(trait_name);
    quote::format_ident!("TAG_{trait_name}")
}

/// Trait vtable builder, defined beside the trait and called from its impls.
pub(crate) fn trait_vtable_builder_ident(trait_name: &syn::Ident) -> syn::Ident {
    let trait_name = unraw(trait_name);
    quote::format_ident!("__{trait_name}_build_vtable")
}

/// Generic shim defined beside a non-generic trait.
pub(crate) fn trait_method_shim_ident(
    trait_name: &syn::Ident,
    method_name: &syn::Ident,
) -> syn::Ident {
    let suffix = symbol_pair(&ident_name(trait_name), "_", &ident_name(method_name));
    quote::format_ident!("__{suffix}_shim")
}

/// Wrapper fragment registered by either trait impl expansion path.
pub(crate) fn trait_impl_wrappers_ident(type_name: &str, trait_name: &syn::Ident) -> syn::Ident {
    let trait_name = ident_name(trait_name);
    // R_WRAPPERS_RDATA_* and R_WRAPPERS_VCTRS_* belong to derives.
    let suffix = match type_name {
        "RDATA" | "VCTRS" => encoded_parts(&[type_name, &trait_name]),
        _ => symbol_pair(type_name, "_", &trait_name),
    };
    quote::format_ident!("R_WRAPPERS_{suffix}_IMPL")
}

/// Trait dispatch registration; uses the same type suffix as its vtable.
pub(crate) fn trait_dispatch_ident(trait_name: &syn::Ident, type_name: &str) -> syn::Ident {
    let suffix = symbol_pair(&ident_name(trait_name), "_FOR_", type_name);
    quote::format_ident!("__MX_DISPATCH_{suffix}")
}

/// `__vtshim_<crate>_<Type>__<Trait>__<method>` — trait-impl vtable shim fn.
pub(crate) fn vtshim_ident(
    type_ident: &syn::Ident,
    trait_name: &syn::Ident,
    method_ident: &syn::Ident,
) -> syn::Ident {
    let prefix = crate_prefix();
    let suffix = trait_member_suffix(type_ident, trait_name, method_ident);
    quote::format_ident!("__vtshim_{prefix}_{suffix}")
}
// endregion

/// Convert a PascalCase string to snake_case.
///
/// Inserts an underscore before each uppercase letter (except the first),
/// then lowercases the entire result. For example, `"InProgress"` becomes
/// `"in_progress"`.
pub(crate) fn to_snake_case(s: &str) -> String {
    let mut out = String::new();
    for (i, c) in s.char_indices() {
        if c.is_uppercase() && i > 0 {
            out.push('_');
        }
        out.extend(c.to_lowercase());
    }
    out
}

/// Convert a PascalCase string to kebab-case (`InProgress` → `in-progress`).
pub(crate) fn to_kebab_case(s: &str) -> String {
    to_snake_case(s).replace('_', "-")
}

/// Apply a `rename_all` transformation to a variant name.
///
/// Supports `"snake_case"`, `"kebab-case"`, `"lower"`, `"upper"`. Returns the
/// name unchanged if `rename_all` is `None` or unrecognised.
pub(crate) fn apply_rename_all(name: &str, rename_all: Option<&str>) -> String {
    match rename_all {
        Some("snake_case") => to_snake_case(name),
        Some("kebab-case") => to_kebab_case(name),
        Some("lower") => name.to_lowercase(),
        Some("upper") => name.to_uppercase(),
        _ => name.to_string(),
    }
}

// region: R definition names

/// R's reserved words: never usable as a bare name on the left of `<-`.
const R_RESERVED_WORDS: &[&str] = &[
    "if",
    "else",
    "repeat",
    "while",
    "function",
    "for",
    "next",
    "break",
    "TRUE",
    "FALSE",
    "NULL",
    "Inf",
    "NaN",
    "NA",
    "NA_integer_",
    "NA_real_",
    "NA_character_",
    "NA_complex_",
    "in",
];

/// Whether `name` is one of R's reserved words (`if`, `in`, `TRUE`, `NA`, ...).
pub(crate) fn is_r_reserved_word(name: &str) -> bool {
    R_RESERVED_WORDS.contains(&name)
}

/// Whether `name` is a syntactic R name: ASCII letters, digits, `.` and `_`
/// only; starts with a letter, or with a `.` that is not followed by a digit;
/// and is not a reserved word. Anything else (`[.foo`, `$.foo`, `==.foo`,
/// `%in%.foo`) has to be backtick-quoted in source.
pub(crate) fn is_syntactic_r_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() => {}
        Some('.') => {
            if chars.next().is_some_and(|c| c.is_ascii_digit()) {
                return false;
            }
        }
        _ => return false,
    }
    name.chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
        && !is_r_reserved_word(name)
}

/// R's rule for a package name (Writing R Extensions, "The DESCRIPTION
/// file"): ASCII letters, digits and `.`, at least two characters, starting
/// with a letter and not ending in `.`.
pub(crate) fn is_r_package_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() >= 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[bytes.len() - 1] != b'.'
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'.')
}

/// The left-hand side of a generated `<name> <- function(...)` definition.
///
/// Syntactic names pass through unchanged so the common output stays readable;
/// a non-syntactic one (an S3 method on `[`, `$`, `==`, ...) is wrapped in
/// backticks, which R accepts for any name. Without this the wrapper file did
/// not parse (#1475).
///
/// R processes backslash escapes inside backticks as it does in strings, so a
/// `\` is doubled (first, so the escapes added for backticks stay single) and a
/// backtick becomes `` \` ``: the name `a\b` is written `` `a\\b` ``.
/// `miniextendr-api`'s duplicate-definition scan
/// (`registry::parse_top_level_fn_def_name`) reads this escaped spelling.
pub(crate) fn r_def_name(name: &str) -> String {
    if is_syntactic_r_name(name) {
        name.to_string()
    } else {
        format!("`{}`", name.replace('\\', "\\\\").replace('`', "\\`"))
    }
}

/// The argument of a raw NAMESPACE directive such as `export(<name>)`.
///
/// `@rawNamespace` lines reach NAMESPACE verbatim, so roxygen2 does not quote
/// them the way it quotes `@export <name>`. Syntactic names stay bare; a
/// non-syntactic one (an S7 generic on `[[` or `%op%`) becomes a double-quoted
/// string, the form roxygen2 itself writes, because `export([[)` does not parse.
pub(crate) fn r_namespace_name(name: &str) -> String {
    if is_syntactic_r_name(name) {
        name.to_string()
    } else {
        format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

/// Escape `s` for the inside of an R double-quoted string literal. Every
/// generated R string literal built from user text goes through this (the
/// precondition requirement text and the author's messages, the class names
/// in `inherits()`, lifecycle arguments).
///
/// Besides `\` and `"`, a newline, carriage return or tab becomes its escape
/// (a guard stays on one line of the wrappers file), any other control
/// character and every non-ASCII character a `\u{..}` / `\U{..}` escape: R
/// code in a package must be ASCII, and R reads these escapes back to the
/// same UTF-8 text. A NUL cannot be written (R strings cannot hold one);
/// the attribute parser rejects it in a message.
pub(crate) fn r_string_escape(s: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            c if u32::from(c) <= 0xFFFF => {
                let _ = write!(out, "\\u{{{:x}}}", u32::from(c));
            }
            c => {
                let _ = write!(out, "\\U{{{:x}}}", u32::from(c));
            }
        }
    }
    out
}

// endregion

// region: package-qualified generics (#2154)

/// A `generic = "..."` value split into its package and the generic's own
/// name: `"dplyr::dplyr_reconstruct"` is `(Some("dplyr"), "dplyr_reconstruct")`,
/// `"print"` is `(None, "print")`. The value must have passed
/// [`parse_generic`].
pub(crate) fn split_generic(generic: &str) -> (Option<&str>, &str) {
    match generic.split_once("::") {
        Some((package, name)) => (Some(package), name),
        None => (None, generic),
    }
}

/// Parse a `generic = "..."` value. A generic may name its package,
/// `pkg::generic`, with a valid R package name (ASCII letters, digits and
/// `.`; at least two characters; starts with a letter; doesn't end in `.`)
/// and one `::`.
pub(crate) fn parse_generic(value: &syn::LitStr) -> syn::Result<String> {
    let generic = value.value();
    let error = |message: String| Err(syn::Error::new(value.span(), message));
    if generic.contains(":::") {
        return error(format!(
            "`{generic}`: a method registers on an exported generic; name it `pkg::generic`, \
             not `pkg:::generic`"
        ));
    }
    let Some((package, name)) = generic.split_once("::") else {
        return Ok(generic);
    };
    if name.contains("::") {
        return error(format!(
            "`{generic}`: a generic takes one `pkg::` qualifier"
        ));
    }
    if name.is_empty() {
        return error(format!("`{generic}`: no generic name after `{package}::`"));
    }
    if !is_r_package_name(package) {
        return error(format!(
            "`{generic}`: `{package}` is not an R package name; a package name has only ASCII \
             letters, digits and `.`, at least two characters, starts with a letter and \
             doesn't end in `.`"
        ));
    }
    Ok(generic)
}

// endregion

/// The S3 and S4 generics of the packages every R session has whose first
/// formal is not `x`: package, first formal, generics. Taken from R 4.4 to
/// 4.7; generics that start with `...` are left out, and so are the ones only
/// R itself extends.
const GENERIC_RECEIVERS: &[(&str, &str, &[&str])] = &[
    ("base", "_data", &["transform"]),
    ("base", "a", &["aperm", "solve"]),
    ("base", "c", &["conditionCall", "conditionMessage"]),
    (
        "base",
        "con",
        &["close", "flush", "open", "seek", "truncate"],
    ),
    ("base", "data", &["by", "with", "within"]),
    ("base", "e1", &["Ops", "+", "-", "*", "/", "^", "%%", "%/%"]),
    ("base", "e1", &["==", "!=", "<", "<=", ">", ">=", "&", "|"]),
    ("base", "object", &["isSymmetric", "labels", "summary"]),
    ("base", "target", &["all.equal"]),
    ("base", "z", &["Arg", "Conj", "Im", "Mod", "Re", "kappa"]),
    ("graphics", "height", &["barplot"]),
    ("methods", "X", &["kronecker"]),
    ("methods", "e1", &["Arith", "Compare", "Logic"]),
    ("methods", "object", &["show"]),
    ("methods", "z", &["Complex"]),
    ("stats", "Fn", &["knots"]),
    ("stats", "expr", &["deriv", "deriv3"]),
    ("stats", "fit", &["extractAIC"]),
    ("stats", "fitted", &["profile"]),
    ("stats", "formula", &["model.frame"]),
    ("stats", "m", &["as.dist"]),
    (
        "stats",
        "model",
        &[
            "cooks.distance",
            "dfbeta",
            "dfbetas",
            "hatvalues",
            "influence",
            "rstandard",
            "rstudent",
        ],
    ),
    (
        "stats",
        "object",
        &[
            "AIC",
            "BIC",
            "SSD",
            "add1",
            "alias",
            "anova",
            "as.dendrogram",
            "case.names",
            "coef",
            "coefficients",
            "confint",
            "deviance",
            "df.residual",
            "drop1",
            "dummy.coef",
            "effects",
            "estVar",
            "family",
            "fitted",
            "fitted.values",
            "getInitial",
            "logLik",
            "mauchly.test",
            "model.matrix",
            "na.action",
            "na.contiguous",
            "na.exclude",
            "na.fail",
            "na.omit",
            "nobs",
            "predict",
            "preplot",
            "proj",
            "resid",
            "residuals",
            "se.contrast",
            "sigma",
            "simulate",
            "tsSmooth",
            "tsdiag",
            "update",
            "variable.names",
            "vcov",
            "weights",
        ],
    ),
    ("stats", "y", &["friedman.test", "qqnorm", "quade.test"]),
    ("utils", "name", &["edit"]),
    (
        "utils",
        "object",
        &["prompt", "str", "toBibtex", "toLatex", "upgrade"],
    ),
];

/// The first formal of the generic a method attaches to (`"summary"` or
/// `"stats::predict"`), as an R name: R's own for the generics of
/// [`GENERIC_RECEIVERS`], else `x`.
///
/// A method takes its generic's formals (`R CMD check`: "S3 generic/method
/// consistency"). With another receiver `summary(object = obj)` fails on an S3
/// or S7 method with `argument "x" is missing`, and S4 refuses the method when
/// the package is installed (#1677). An author whose own or imported generic
/// has the name of one listed here writes `receiver = "x"`.
pub(crate) fn generic_receiver(generic: &str) -> &'static str {
    let (package, name) = split_generic(generic);
    GENERIC_RECEIVERS
        .iter()
        .find(|(owner, _, generics)| {
            package.is_none_or(|package| package == *owner) && generics.contains(&name)
        })
        .map_or("x", |(_, receiver, _)| receiver)
}

/// Parse a dispatch receiver that is safe to emit as a bare R symbol.
pub(crate) fn parse_r_receiver(value: &syn::LitStr) -> syn::Result<String> {
    let name = value.value();
    if !is_syntactic_r_name(&name) || !crate::r_class_formatter::is_bare_identifier(&name) {
        return Err(syn::Error::new(
            value.span(),
            "receiver must start with a letter and contain only letters, digits and underscores",
        ));
    }
    Ok(name)
}

#[cfg(test)]
mod tests;
