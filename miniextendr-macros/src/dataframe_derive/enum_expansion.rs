//! Enum-specific DataFrame derive expansion.
//!
//! Generates a companion struct where every column is `Vec<Option<T>>`, with
//! `None` fill for fields absent in a given variant.

use proc_macro2::TokenStream;
use quote::{ToTokens, format_ident, quote, quote_spanned};
use syn::spanned::Spanned;
use syn::{DeriveInput, Fields};

use crate::naming::ident_name;

use super::{
    ColumnKind, ColumnRegistry, DataFrameAttrs, EnumAutoExpandVecData, EnumExpandedFixedData,
    EnumExpandedVecData, EnumMapFieldData, EnumResolvedField, EnumSingleFieldData,
    EnumStructFieldData, FieldTypeKind, ResolvedColumn, VariantInfo, VariantShape,
    borrowed_string_column, classify_field_type, column_local, column_str, companion_debug_clone,
    companion_lifetime_marker, conditional_where, datetime_column_ty, datetime_feature_assertions,
    expanded_elem_idents, field_is_borrowed_ref, fixed_array_elems, from_rows_par_override,
    is_bare_reader_scalar_ty, is_raw_scalar_ty, is_reader_scalar_ty, list_column_fn,
    option_payload, owned_elems_iter, parallel_columns_impl, parse_field_attrs,
    raw_na_column_error, same_column_type, width_elems,
};
use crate::naming;
use crate::type_inspect::type_display;
use std::collections::HashMap;

/// Derive `DataFrameRow` for an enum with `#[dataframe(align)]`.
///
/// Generates a companion struct where every column is `Vec<Option<T>>`, with
/// `None` fill for fields absent in a given variant. This is the enum counterpart
/// of [`super::derive_struct_dataframe`].
///
/// # Generated items
///
/// - Companion struct `{Name}DataFrame` with `Vec<Option<T>>` columns (field-name union)
/// - Optional `_tag: Vec<&'static str>` column for variant discrimination
/// - `impl IntoDataFrame` (companion → R data.frame) and `impl ColumnarFrame`
///   (rows ↔ the pure-Rust companion: `from_rows` / `from_rows_par`)
/// - `impl From<Vec<Enum>>` (sequential row->column transposition)
/// - `impl DataFrameRowSplit` on the enum — the split
///   (one-`data.frame`-per-variant) representation, surfaced as
///   `rows.into_dataframe_split()` via `IntoDataFrameSplit`'s blanket impl
///
/// The write/read verbs are the trait surface — `rows.into_dataframe()?`
/// (`IntoDataFrame` / `AsDataFrameExt`), `rows.into_dataframe_split()`
/// (`IntoDataFrameSplit`), `Vec::<Row>::from_dataframe(df)?`
/// (`FromDataFrame`) or the one-call `Row::try_from_dataframe(sexp)` reader, and the
/// pure-Rust `ColumnarFrame` companion verbs. The row type keeps two `#[doc(hidden)]`
/// helpers: `to_dataframe(rows) -> companion` for the nested-companion write path
/// (`Inner::to_dataframe(..)` without naming the inner companion type) and
/// `to_dataframe_split(rows)`, the body holder behind the `DataFrameRowSplit` bridge.
///
/// # Variant support
///
/// - Named variants (`{ field: T }`): fields contribute by name to the unified schema
/// - Tuple variants (`(T, U)`): fields are named `_0`, `_1`, etc.
/// - Unit variants: contribute no columns (only tag if present)
///
/// # Auto-expand fields
///
/// Fields with `#[dataframe(expand)]` on `Vec<T>` types get dynamic column counts
/// determined at runtime from the maximum row length across all rows. These are
/// tracked separately from the static [`ColumnRegistry`].
///
/// Returns `Err` if the enum has no variants or if type conflicts arise without
/// `#[dataframe(conflicts = "string")]`.
pub(super) fn derive_enum_dataframe(
    row_name: &syn::Ident,
    input: &DeriveInput,
    data: &syn::DataEnum,
    df_name: &syn::Ident,
    attrs: &DataFrameAttrs,
) -> syn::Result<TokenStream> {
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();

    // region: Validate variants
    if data.variants.is_empty() {
        return Err(syn::Error::new_spanned(
            row_name,
            "DataFrameRow requires at least one variant",
        ));
    }

    let mut nan_columns = super::NanColumns::new(attrs);
    let mut variant_infos: Vec<VariantInfo> = Vec::new();

    for variant in &data.variants {
        match &variant.fields {
            Fields::Named(fields) => {
                let mut resolved = Vec::new();
                let mut skipped = Vec::new();
                for f in &fields.named {
                    let fa = parse_field_attrs(f)?;
                    let rust_name = f.ident.as_ref().unwrap().clone();
                    if fa.skip {
                        skipped.push(rust_name);
                        continue;
                    }
                    let col_name_str = fa.rename.clone().unwrap_or_else(|| ident_name(&rust_name));
                    nan_columns.register(f, &fa, &col_name_str)?;
                    let binding = format_ident!("__v_{}", crate::naming::unraw(&rust_name));

                    if fa.as_list {
                        // Struct-typed fields with `as_list` must be converted via `into_list()`
                        // at `into_data_frame` time. We keep the original Rust type in the
                        // companion struct (so no R API is called during row accumulation) and
                        // flag `needs_into_list = true` to trigger per-element conversion in the
                        // dynamic `into_data_frame` path.
                        //
                        // Use `.as_ref().ok()` to suppress classification errors: `as_list` is
                        // an explicit opt-in, so wrapper types (Option<T>, Arc<T>, …) are
                        // allowed — they become opaque list-columns.
                        let needs_into_list = matches!(
                            classify_field_type(&f.ty).as_ref().ok(),
                            Some(FieldTypeKind::Struct { .. })
                        );
                        resolved.push(EnumResolvedField::Single(Box::new(EnumSingleFieldData {
                            col_name: crate::naming::name_ident(&col_name_str),
                            binding: binding.clone(),
                            rust_name: rust_name.clone(),
                            ty: f.ty.clone(),
                            needs_into_list,
                            is_factor: false,
                            datetime: false,
                        })));
                    } else if fa.as_factor || fa.datetime {
                        if fa.as_factor {
                            super::validate_factor_field_type(&f.ty)?;
                        } else if super::option_payload(&f.ty).is_some() {
                            return Err(option_scalar_in_variant_error(&f.ty));
                        }
                        resolved.push(EnumResolvedField::Single(Box::new(EnumSingleFieldData {
                            col_name: crate::naming::name_ident(&col_name_str),
                            binding: binding.clone(),
                            rust_name: rust_name.clone(),
                            ty: f.ty.clone(),
                            needs_into_list: false,
                            is_factor: fa.as_factor,
                            datetime: fa.datetime,
                        })));
                    } else {
                        if let Some(error) =
                            raw_variant_column_error(&f.ty, fa.width.is_some() || fa.expand)
                        {
                            return Err(error);
                        }
                        match classify_field_type(&f.ty)? {
                            FieldTypeKind::FixedArray(elem_ty, len) => {
                                resolved.push(EnumResolvedField::ExpandedFixed(Box::new(
                                    EnumExpandedFixedData {
                                        base_name: col_name_str,
                                        binding: binding.clone(),
                                        rust_name: rust_name.clone(),
                                        elem_ty: elem_ty.clone(),
                                        len,
                                        borrowed: field_is_borrowed_ref(&f.ty),
                                    },
                                )));
                            }
                            FieldTypeKind::VariableVec(elem_ty)
                            | FieldTypeKind::BoxedSlice(elem_ty)
                            | FieldTypeKind::BorrowedSlice(elem_ty) => {
                                if let Some(width) = fa.width {
                                    resolved.push(EnumResolvedField::ExpandedVec(Box::new(
                                        EnumExpandedVecData {
                                            base_name: col_name_str,
                                            binding: binding.clone(),
                                            rust_name: rust_name.clone(),
                                            elem_ty: elem_ty.clone(),
                                            width,
                                            borrowed: field_is_borrowed_ref(&f.ty),
                                        },
                                    )));
                                } else if fa.expand {
                                    resolved.push(EnumResolvedField::AutoExpandVec(Box::new(
                                        EnumAutoExpandVecData {
                                            base_name: col_name_str,
                                            binding: binding.clone(),
                                            rust_name: rust_name.clone(),
                                            elem_ty: elem_ty.clone(),
                                            container_ty: f.ty.clone(),
                                            borrowed: field_is_borrowed_ref(&f.ty),
                                        },
                                    )));
                                } else {
                                    resolved.push(EnumResolvedField::Single(Box::new(
                                        EnumSingleFieldData {
                                            col_name: crate::naming::name_ident(&col_name_str),
                                            binding: binding.clone(),
                                            rust_name: rust_name.clone(),
                                            ty: f.ty.clone(),
                                            needs_into_list: false,
                                            is_factor: false,
                                            datetime: false,
                                        },
                                    )));
                                }
                            }
                            FieldTypeKind::Map { key_ty, val_ty } => {
                                if fa.width.is_some() {
                                    return Err(syn::Error::new_spanned(
                                        &f.ty,
                                        "`width` is not valid on HashMap/BTreeMap fields",
                                    ));
                                }
                                if fa.expand {
                                    return Err(syn::Error::new_spanned(
                                        &f.ty,
                                        "`expand`/`unnest` is not valid on HashMap/BTreeMap fields",
                                    ));
                                }
                                resolved.push(EnumResolvedField::Map(Box::new(EnumMapFieldData {
                                    base_name: col_name_str,
                                    binding: binding.clone(),
                                    rust_name: rust_name.clone(),
                                    key_ty: key_ty.clone(),
                                    val_ty: val_ty.clone(),
                                    map_ty: f.ty.clone(),
                                })));
                            }
                            FieldTypeKind::Struct { inner_ty } => {
                                if fa.width.is_some() {
                                    return Err(syn::Error::new_spanned(
                                        &f.ty,
                                        "`width` is not valid on struct fields; use \
                                         `#[dataframe(as_list)]` to keep as an opaque list-column",
                                    ));
                                }
                                if fa.expand {
                                    return Err(syn::Error::new_spanned(
                                        &f.ty,
                                        "`expand`/`unnest` is not valid on struct fields; struct \
                                         fields flatten by default via their `DataFrameRow` impl",
                                    ));
                                }
                                resolved.push(EnumResolvedField::Struct(Box::new(
                                    EnumStructFieldData {
                                        bare: fa.flatten,
                                        base_name: col_name_str,
                                        binding: binding.clone(),
                                        rust_name: rust_name.clone(),
                                        inner_ty: inner_ty.clone(),
                                    },
                                )));
                            }
                            FieldTypeKind::Scalar => {
                                resolved.push(EnumResolvedField::Single(Box::new(
                                    EnumSingleFieldData {
                                        col_name: crate::naming::name_ident(&col_name_str),
                                        binding: binding.clone(),
                                        rust_name: rust_name.clone(),
                                        ty: f.ty.clone(),
                                        needs_into_list: false,
                                        is_factor: false,
                                        datetime: false,
                                    },
                                )));
                            }
                            FieldTypeKind::OptionScalar => {
                                return Err(option_scalar_in_variant_error(&f.ty));
                            }
                        }
                    }
                }
                // B1: Check for `<base>_<inner_tag>` discriminant column collision.
                //
                // When a Struct field `kind: Inner` is flattened, the inner enum's
                // discriminant column (tag) is emitted under `<base>_<inner_tag>`.
                // The inner tag is retrieved at runtime from
                // `<Inner as DataFramePayloadFields>::TAG`; the B1 check here uses the
                // hardcoded default `"variant"` for compile-time sibling detection because
                // we cannot inspect inner enum attributes from the outer macro parse phase.
                // The per-inner-field payload collision is caught separately via the
                // `const _:` assertions emitted below (using `DataFramePayloadFields`).
                //
                // We detect the following cases at compile time (both using "variant"):
                //   1. Struct field `kind: Inner` + Single/Scalar sibling named `kind_variant`
                //   2. Struct field `kind: Inner` + another Struct sibling field renamed to
                //      produce `kind_variant`
                //
                // Inner-enum-internal collision (Inner has both `tag = "X"` AND payload
                // field `X`) is caught by the `assert_no_payload_field_collision` const
                // assertion emitted below — no carve-out needed.
                {
                    // Collect every flat column name produced by non-Struct resolved fields.
                    let flat_col_names: Vec<String> = resolved
                        .iter()
                        .filter_map(|r| match r {
                            EnumResolvedField::Single(d) => Some(ident_name(&d.col_name)),
                            EnumResolvedField::Map(d) => {
                                // Map fields produce <base>_keys and <base>_values.
                                // Neither collides with <struct>_variant unless someone
                                // explicitly renamed to match — covered by the Struct check
                                // via base_name.
                                let _ = d;
                                None
                            }
                            _ => None,
                        })
                        .collect();

                    for r in &resolved {
                        if let EnumResolvedField::Struct(struct_data) = r
                            && !struct_data.bare
                        {
                            // Use hardcoded "variant" for the sibling check — this is the
                            // default inner tag. The inner-payload collision for non-default
                            // tags is caught by assert_no_payload_field_collision below.
                            let discriminant_col = format!("{}_variant", struct_data.base_name);
                            if flat_col_names.contains(&discriminant_col) {
                                // Find the colliding field for a better span.
                                let colliding_span = resolved
                                    .iter()
                                    .find_map(|r2| match r2 {
                                        EnumResolvedField::Single(d)
                                            if ident_name(&d.col_name) == discriminant_col =>
                                        {
                                            Some(d.rust_name.span())
                                        }
                                        _ => None,
                                    })
                                    .unwrap_or_else(proc_macro2::Span::call_site);
                                return Err(syn::Error::new(
                                    colliding_span,
                                    format!(
                                        "column name collision: the flatten field `{base}` \
                                         (a nested `DataFrameRow` enum) will emit a \
                                         discriminant column named `{disc}`, but a sibling \
                                         field already produces a column with the same name. \
                                         Rename the sibling field or use \
                                         `#[dataframe(tag = \"...\")]` on the inner enum to \
                                         choose a different discriminant column name \
                                         (e.g. `#[dataframe(tag = \"type\")]` → `{base}_type`)",
                                        base = struct_data.base_name,
                                        disc = discriminant_col,
                                    ),
                                ));
                            }
                        }
                    }
                }
                variant_infos.push(VariantInfo {
                    name: variant.ident.clone(),
                    shape: VariantShape::Named,
                    fields: resolved,
                    skipped_fields: skipped,
                });
            }
            Fields::Unnamed(fields) => {
                let mut resolved = Vec::new();
                for (i, f) in fields.unnamed.iter().enumerate() {
                    let fa = parse_field_attrs(f)?;
                    let rust_name = format_ident!("_{}", i);
                    if fa.skip {
                        continue;
                    }
                    let col_name_str = fa.rename.clone().unwrap_or_else(|| ident_name(&rust_name));
                    nan_columns.register(f, &fa, &col_name_str)?;
                    let binding = format_ident!("__v_{}", crate::naming::unraw(&rust_name));

                    // Tuple enum fields: same expansion logic
                    if fa.as_list {
                        // Use `.as_ref().ok()` to suppress classification errors: `as_list` is
                        // an explicit opt-in, so wrapper types (Option<T>, Arc<T>, …) are
                        // allowed — they become opaque list-columns.
                        let needs_into_list = matches!(
                            classify_field_type(&f.ty).as_ref().ok(),
                            Some(FieldTypeKind::Struct { .. })
                        );
                        resolved.push(EnumResolvedField::Single(Box::new(EnumSingleFieldData {
                            col_name: crate::naming::name_ident(&col_name_str),
                            binding,
                            rust_name,
                            ty: f.ty.clone(),
                            needs_into_list,
                            is_factor: false,
                            datetime: false,
                        })));
                    } else if fa.as_factor || fa.datetime {
                        if fa.as_factor {
                            super::validate_factor_field_type(&f.ty)?;
                        } else if super::option_payload(&f.ty).is_some() {
                            return Err(option_scalar_in_variant_error(&f.ty));
                        }
                        resolved.push(EnumResolvedField::Single(Box::new(EnumSingleFieldData {
                            col_name: crate::naming::name_ident(&col_name_str),
                            binding,
                            rust_name,
                            ty: f.ty.clone(),
                            needs_into_list: false,
                            is_factor: fa.as_factor,
                            datetime: fa.datetime,
                        })));
                    } else {
                        if let Some(error) =
                            raw_variant_column_error(&f.ty, fa.width.is_some() || fa.expand)
                        {
                            return Err(error);
                        }
                        match classify_field_type(&f.ty)? {
                            FieldTypeKind::FixedArray(elem_ty, len) => {
                                resolved.push(EnumResolvedField::ExpandedFixed(Box::new(
                                    EnumExpandedFixedData {
                                        base_name: col_name_str,
                                        binding,
                                        rust_name,
                                        elem_ty: elem_ty.clone(),
                                        len,
                                        borrowed: field_is_borrowed_ref(&f.ty),
                                    },
                                )));
                            }
                            FieldTypeKind::VariableVec(elem_ty)
                            | FieldTypeKind::BoxedSlice(elem_ty)
                            | FieldTypeKind::BorrowedSlice(elem_ty) => {
                                if let Some(width) = fa.width {
                                    resolved.push(EnumResolvedField::ExpandedVec(Box::new(
                                        EnumExpandedVecData {
                                            base_name: col_name_str,
                                            binding,
                                            rust_name,
                                            elem_ty: elem_ty.clone(),
                                            width,
                                            borrowed: field_is_borrowed_ref(&f.ty),
                                        },
                                    )));
                                } else if fa.expand {
                                    resolved.push(EnumResolvedField::AutoExpandVec(Box::new(
                                        EnumAutoExpandVecData {
                                            base_name: col_name_str,
                                            binding,
                                            rust_name,
                                            elem_ty: elem_ty.clone(),
                                            container_ty: f.ty.clone(),
                                            borrowed: field_is_borrowed_ref(&f.ty),
                                        },
                                    )));
                                } else {
                                    resolved.push(EnumResolvedField::Single(Box::new(
                                        EnumSingleFieldData {
                                            col_name: crate::naming::name_ident(&col_name_str),
                                            binding,
                                            rust_name,
                                            ty: f.ty.clone(),
                                            needs_into_list: false,
                                            is_factor: false,
                                            datetime: false,
                                        },
                                    )));
                                }
                            }
                            FieldTypeKind::Map { key_ty, val_ty } => {
                                if fa.width.is_some() {
                                    return Err(syn::Error::new_spanned(
                                        &f.ty,
                                        "`width` is not valid on HashMap/BTreeMap fields",
                                    ));
                                }
                                if fa.expand {
                                    return Err(syn::Error::new_spanned(
                                        &f.ty,
                                        "`expand`/`unnest` is not valid on HashMap/BTreeMap fields",
                                    ));
                                }
                                resolved.push(EnumResolvedField::Map(Box::new(EnumMapFieldData {
                                    base_name: col_name_str,
                                    binding,
                                    rust_name,
                                    key_ty: key_ty.clone(),
                                    val_ty: val_ty.clone(),
                                    map_ty: f.ty.clone(),
                                })));
                            }
                            FieldTypeKind::Struct { inner_ty } => {
                                if fa.width.is_some() {
                                    return Err(syn::Error::new_spanned(
                                        &f.ty,
                                        "`width` is not valid on struct fields; use `#[dataframe(as_list)]` \
                                         to keep as an opaque list-column",
                                    ));
                                }
                                if fa.expand {
                                    return Err(syn::Error::new_spanned(
                                        &f.ty,
                                        "`expand`/`unnest` is not valid on struct fields; struct fields \
                                         flatten by default via their DataFrameRow impl",
                                    ));
                                }
                                resolved.push(EnumResolvedField::Struct(Box::new(
                                    EnumStructFieldData {
                                        bare: fa.flatten,
                                        base_name: col_name_str,
                                        binding,
                                        rust_name,
                                        inner_ty: inner_ty.clone(),
                                    },
                                )));
                            }
                            FieldTypeKind::Scalar => {
                                resolved.push(EnumResolvedField::Single(Box::new(
                                    EnumSingleFieldData {
                                        col_name: crate::naming::name_ident(&col_name_str),
                                        binding,
                                        rust_name,
                                        ty: f.ty.clone(),
                                        needs_into_list: false,
                                        is_factor: false,
                                        datetime: false,
                                    },
                                )));
                            }
                            FieldTypeKind::OptionScalar => {
                                return Err(option_scalar_in_variant_error(&f.ty));
                            }
                        }
                    }
                }
                variant_infos.push(VariantInfo {
                    name: variant.ident.clone(),
                    shape: VariantShape::Tuple,
                    fields: resolved,
                    skipped_fields: vec![],
                });
            }
            Fields::Unit => {
                variant_infos.push(VariantInfo {
                    name: variant.ident.clone(),
                    shape: VariantShape::Unit,
                    fields: vec![],
                    skipped_fields: vec![],
                });
            }
        }
    }
    // endregion

    // region: Resolve unified schema
    // Collect all unique column names, check type consistency.
    // Expanded fields contribute multiple columns to the schema.
    let coerce_to_string = attrs.conflicts.as_deref() == Some("string");
    let string_ty: syn::Type = syn::parse_quote!(::std::string::String);
    let mut registry = ColumnRegistry::new(coerce_to_string, &string_ty);

    for (variant_idx, vi) in variant_infos.iter().enumerate() {
        for erf in &vi.fields {
            let (variant, span) = (&vi.name, erf.rust_name().span());
            match erf {
                EnumResolvedField::Single(data) => {
                    let kind = if data.is_factor {
                        ColumnKind::Factor
                    } else {
                        ColumnKind::Value
                    };
                    let col_name = ident_name(&data.col_name);
                    registry.register(&col_name, &data.ty, kind, variant_idx, variant, span)?;
                }
                EnumResolvedField::ExpandedFixed(data) => {
                    for i in 1..=data.len {
                        let name = format!("{}_{}", data.base_name, i);
                        let kind = ColumnKind::Value;
                        registry.register(
                            &name,
                            &data.elem_ty,
                            kind,
                            variant_idx,
                            variant,
                            span,
                        )?;
                    }
                }
                EnumResolvedField::ExpandedVec(data) => {
                    for i in 1..=data.width {
                        let name = format!("{}_{}", data.base_name, i);
                        let kind = ColumnKind::Value;
                        registry.register(
                            &name,
                            &data.elem_ty,
                            kind,
                            variant_idx,
                            variant,
                            span,
                        )?;
                    }
                }
                // AutoExpandVec: not registered in ColumnRegistry (width is dynamic).
                // Collected separately below.
                EnumResolvedField::AutoExpandVec(..) => {}
                EnumResolvedField::Map(data) => {
                    let key_ty = &data.key_ty;
                    let val_ty = &data.val_ty;
                    let keys_name = format!("{}_keys", data.base_name);
                    let vals_name = format!("{}_values", data.base_name);
                    // Column types are Vec<K> and Vec<V> respectively (used as Vec<Option<Vec<K>>>
                    // / Vec<Option<Vec<V>>> in companion struct via ColumnRegistry wrapping).
                    let key_vec_ty: syn::Type = syn::parse_quote!(::std::vec::Vec<#key_ty>);
                    let val_vec_ty: syn::Type = syn::parse_quote!(::std::vec::Vec<#val_ty>);
                    let kind = ColumnKind::MapList;
                    registry.register(&keys_name, &key_vec_ty, kind, variant_idx, variant, span)?;
                    registry.register(&vals_name, &val_vec_ty, kind, variant_idx, variant, span)?;
                }
                // Struct: registers one Vec<Option<Inner>> column under base_name.
                // Flattening into prefixed columns happens at into_data_frame() time, not here.
                EnumResolvedField::Struct(data) => {
                    let kind = ColumnKind::Struct;
                    registry.register(
                        &data.base_name,
                        &data.inner_ty,
                        kind,
                        variant_idx,
                        variant,
                        span,
                    )?;
                }
            }
        }
    }
    let columns = registry.columns;
    // endregion

    // region: Collect auto-expand fields (per-variant, for split method)
    struct EnumAutoExpandCol {
        df_field: syn::Ident,
        base_name: String,
        elem_ty: syn::Type,
        container_ty: syn::Type,
        string_coerced: bool,
        first_variant: syn::Ident,
    }

    let mut auto_expand_cols: Vec<EnumAutoExpandCol> = Vec::new();
    let mut auto_expand_index: HashMap<String, usize> = HashMap::new();

    for vi in &variant_infos {
        for erf in &vi.fields {
            if let EnumResolvedField::AutoExpandVec(auto_data) = erf {
                if let Some(&idx) = auto_expand_index.get(&auto_data.base_name) {
                    let first = &mut auto_expand_cols[idx];
                    // The container is what the column stores, so it must be
                    // one kind in every variant; its element joins the column
                    // as a scalar field does (#2141): rustc checks it.
                    let container_kind = |ty: &syn::Type| match super::field_type(ty) {
                        syn::Type::Reference(_) => "&[T]".to_string(),
                        syn::Type::Path(tp) => tp
                            .path
                            .segments
                            .last()
                            .map(|segment| segment.ident.to_string())
                            .unwrap_or_default(),
                        _ => String::new(),
                    };
                    if container_kind(&first.container_ty)
                        != container_kind(&auto_data.container_ty)
                    {
                        return Err(syn::Error::new(
                            auto_data.rust_name.span(),
                            format!(
                                "container type mismatch for auto-expand field `{}`: \
                                 variant `{}` has `{}`, variant `{}` has `{}`; \
                                 all variants must use the same container type \
                                 (`Vec<T>`, `Box<[T]>`, or `&[T]`)",
                                auto_data.base_name,
                                vi.name,
                                type_display(&auto_data.container_ty),
                                first.first_variant,
                                type_display(&first.container_ty),
                            ),
                        ));
                    }
                    first.string_coerced |=
                        coerce_to_string && !same_column_type(&first.elem_ty, &auto_data.elem_ty);
                } else {
                    let idx = auto_expand_cols.len();
                    auto_expand_cols.push(EnumAutoExpandCol {
                        df_field: crate::naming::name_ident(&auto_data.base_name),
                        base_name: auto_data.base_name.clone(),
                        elem_ty: auto_data.elem_ty.clone(),
                        container_ty: auto_data.container_ty.clone(),
                        string_coerced: false,
                        first_variant: vi.name.clone(),
                    });
                    auto_expand_index.insert(auto_data.base_name.clone(), idx);
                }
            }
        }
    }
    // Check every variant against the original container before choosing storage.
    for column in &mut auto_expand_cols {
        if column.string_coerced {
            column.elem_ty = syn::parse_quote!(::std::string::String);
            column.container_ty = syn::parse_quote!(::std::vec::Vec<::std::string::String>);
        }
    }
    let has_enum_auto_expand = !auto_expand_cols.is_empty();
    // endregion

    // region: Collect struct fields (for bespoke into_data_frame flatten)
    struct EnumStructCol {
        bare: bool,
        /// Companion struct field name (matches base_name in registry).
        df_field: syn::Ident,
        /// Column prefix (same as df_field, used to prefix inner col names).
        base_name: String,
        /// Inner type.
        inner_ty: syn::Type,
    }

    let mut struct_cols: Vec<EnumStructCol> = Vec::new();
    let mut struct_col_index: HashMap<String, bool> = HashMap::new();

    for vi in &variant_infos {
        for erf in &vi.fields {
            if let EnumResolvedField::Struct(data) = erf {
                if let Some(bare) = struct_col_index.insert(data.base_name.clone(), data.bare) {
                    if bare != data.bare {
                        return Err(syn::Error::new_spanned(
                            &data.rust_name,
                            "shared nested fields must agree on `#[dataframe(flatten)]` across variants",
                        ));
                    }
                    continue;
                }
                struct_cols.push(EnumStructCol {
                    bare: data.bare,
                    df_field: crate::naming::name_ident(&data.base_name),
                    base_name: data.base_name.clone(),
                    inner_ty: data.inner_ty.clone(),
                });
            }
        }
    }
    let has_struct_cols = !struct_cols.is_empty();
    // endregion

    // region: Collect as_list struct fields (Single fields that need per-element into_list())
    //
    // These are Single fields with `needs_into_list = true`: struct-typed fields that carry
    // `#[dataframe(as_list)]`. The companion struct stores `Vec<Option<T>>` (raw Rust struct),
    // but `into_data_frame` must convert each element via `.into_list()` before building the SEXP.
    // We collect them so we can:
    //   a) Force the dynamic `into_data_frame` path (they need per-element conversion, not IntoR).
    //   b) Emit the per-element conversion in the dynamic path.
    let mut as_list_struct_col_names: std::collections::HashSet<String> =
        std::collections::HashSet::new();
    for vi in &variant_infos {
        for erf in &vi.fields {
            if let EnumResolvedField::Single(data) = erf
                && data.needs_into_list
            {
                as_list_struct_col_names.insert(ident_name(&data.col_name));
            }
        }
    }
    let has_as_list_struct_cols = !as_list_struct_col_names.is_empty();

    // Collect factor column names (Single fields with `is_factor = true`).
    // These are emitted via `FactorOptionVec<T>` wrapping in `into_data_frame`.
    let mut factor_col_names: std::collections::HashSet<String> = std::collections::HashSet::new();
    for vi in &variant_infos {
        for erf in &vi.fields {
            if let EnumResolvedField::Single(data) = erf
                && data.is_factor
            {
                factor_col_names.insert(ident_name(&data.col_name));
            }
        }
    }
    let has_factor_cols = !factor_col_names.is_empty();
    // endregion

    // region: Generate companion struct
    let has_tag = attrs.tag.is_some();

    let tag_field = if has_tag {
        quote! { pub _tag: ::std::vec::Vec<&'static ::core::primitive::str>, }
    } else {
        TokenStream::new()
    };

    // The column fields with their types: declared below, and bounding the
    // companion's conditional `Debug` / `Clone`.
    let mut column_fields: Vec<(syn::Ident, TokenStream)> = columns
        .iter()
        .map(|col| {
            let ty = &col.ty;
            (
                col.col_name.clone(),
                quote! { ::std::vec::Vec<::core::option::Option<#ty>> },
            )
        })
        .collect();
    // Auto-expand fields: Vec<Option<ContainerType>>
    for ac in &auto_expand_cols {
        let cty = &ac.container_ty;
        column_fields.push((
            ac.df_field.clone(),
            quote! { ::std::vec::Vec<::core::option::Option<#cty>> },
        ));
    }
    let df_fields: Vec<TokenStream> = column_fields
        .iter()
        .map(|(name, ty)| quote! { pub #name: #ty })
        .collect();

    let mut companion_fields: Vec<(syn::Ident, TokenStream)> = Vec::new();
    if has_tag {
        companion_fields.push((
            format_ident!("_tag"),
            quote! { ::std::vec::Vec<&'static ::core::primitive::str> },
        ));
    }

    companion_fields.extend(column_fields);
    let (phantom_field, phantom_init) =
        companion_lifetime_marker(&input.generics, &mut companion_fields);
    let companion_debug_clone = companion_debug_clone(df_name, &input.generics, &companion_fields);

    let dataframe_struct = quote! {
        pub struct #df_name #impl_generics #where_clause {
            #tag_field
            #phantom_field
            #(#df_fields),*
        }

        #companion_debug_clone
    };
    // endregion

    // region: Generate IntoDataFrame
    //
    // One generator assembles the column list for both column sources: the
    // companion (`ColumnSource::into_column_list`, which reads `self.<col>`)
    // and the borrowed fill (`DataFrameRowBorrow`, which reads its locals), so
    // the two build the same frame: names, order, column types.
    //
    // The first "real" column for length reference. If tag exists, use _tag.
    let length_ref = if has_tag {
        quote! { self._tag.len() }
    } else if let Some(first_col) = columns.first() {
        let first = &first_col.col_name;
        quote! { self.#first.len() }
    } else if let Some(first_ac) = auto_expand_cols.first() {
        let first = &first_ac.df_field;
        quote! { self.#first.len() }
    } else {
        // No columns and no tag — degenerate case, length is 0
        quote! { 0usize }
    };

    // Build the set of column names that are struct-col placeholders (to skip in normal push).
    let struct_col_names: std::collections::HashSet<String> =
        struct_cols.iter().map(|sc| sc.base_name.clone()).collect();

    // `col` reads column `name`. With `borrowed_rows`, an auto-expand column
    // holds slices of the rows' containers, whose elements are cloned out,
    // instead of the containers themselves.
    let column_list_body = |col: &dyn Fn(&syn::Ident) -> TokenStream,
                            length_ref: TokenStream,
                            borrowed_rows: bool|
     -> TokenStream {
        let tag_col = col(&format_ident!("_tag"));

        // Each pair protects its SEXP via `__scope.protect_raw` so previously-built
        // column SEXPs survive subsequent column allocations. Pre-fix the raw
        // `vec![(name, into_sexp(...)), ...]` left every SEXP unrooted across the
        // next column's allocations — UAF under gctorture
        // (reviews/2026-05-07-gctorture-audit.md).
        let tag_pair = if let Some(ref tag_name) = attrs.tag {
            quote! { (#tag_name, __scope.protect_raw(::miniextendr_api::IntoR::into_sexp(#tag_col))), }
        } else {
            TokenStream::new()
        };

        let col_pairs: Vec<TokenStream> = columns
            .iter()
            .map(|c| {
                let column = col(&c.col_name);
                let name_str = ident_name(&c.col_name);
                let column = nan_columns.column(&name_str, &c.ty, true, column);
                quote! { (#name_str, __scope.protect_raw(::miniextendr_api::IntoR::into_sexp(#column))) }
            })
            .collect();

        // Length checks for all columns
        let length_checks: Vec<TokenStream> = columns
            .iter()
            .map(|c| {
                let column = col(&c.col_name);
                let name_str = ident_name(&c.col_name);
                quote! {
                    ::core::assert!(
                        #column.len() == _n_rows,
                        "column length mismatch in {}: column `{}` has length {} but expected {}",
                        ::core::stringify!(#df_name),
                        #name_str,
                        #column.len(),
                        _n_rows,
                    );
                }
            })
            .collect();

        if has_enum_auto_expand || has_struct_cols || has_as_list_struct_cols || has_factor_cols {
            // Dynamic pair building for auto-expand, struct fields, as_list struct fields,
            // and/or as_factor fields.
            let tag_push_pair = if let Some(ref tag_name) = attrs.tag {
                quote! {
                    ::std::vec::Vec::push(&mut __df_pairs, (
                        ::std::string::String::from(#tag_name),
                        __scope.protect_raw(::miniextendr_api::IntoR::into_sexp(#tag_col)),
                    ));
                }
            } else {
                TokenStream::new()
            };

            // Static columns — skip struct-col placeholders (handled in flatten block below),
            // as-list struct fields (handled in the per-element conversion block below),
            // and factor columns (handled in the FactorOptionVec wrapping block below).
            let static_pair_pushes: Vec<TokenStream> = columns
                .iter()
                .filter(|c| {
                    let name_str = ident_name(&c.col_name);
                    !struct_col_names.contains(&name_str)
                        && !as_list_struct_col_names.contains(&name_str)
                        && !factor_col_names.contains(&name_str)
                })
                .map(|c| {
                    let column = col(&c.col_name);
                    let name_str = ident_name(&c.col_name);
                    let column = nan_columns.column(&name_str, &c.ty, true, column);
                    quote! {
                        ::std::vec::Vec::push(&mut __df_pairs, (
                            ::std::string::String::from(#name_str),
                            __scope.protect_raw(::miniextendr_api::IntoR::into_sexp(#column)),
                        ));
                    }
                })
                .collect();

            // as_list struct fields: convert each element via into_list() at conversion time
            // (not during row accumulation), producing a VECSXP list-column with NULL for absent rows.
            // `into_option_list_column` stores each list in the rooted column as it is built,
            // so earlier cells are never unrooted while later ones allocate (#1748).
            let as_list_struct_pushes: Vec<TokenStream> = columns
                .iter()
                .filter(|c| as_list_struct_col_names.contains(&ident_name(&c.col_name)))
                .map(|c| {
                    let column = col(&c.col_name);
                    let name_str = ident_name(&c.col_name);
                    let into_option_list_column = list_column_fn(&c.ty, true);
                    quote! {
                        ::std::vec::Vec::push(&mut __df_pairs, (
                            ::std::string::String::from(#name_str),
                            __scope.protect_raw(#into_option_list_column(#column)),
                        ));
                    }
                })
                .collect();

            // as_factor columns: wrap Vec<Option<T>> in FactorOptionVec<T> before calling into_sexp.
            // Uses the UnitEnumFactor blanket impl: impl<T: UnitEnumFactor> IntoR for FactorOptionVec<T>.
            let factor_pair_pushes: Vec<TokenStream> = columns
                .iter()
                .filter(|c| factor_col_names.contains(&ident_name(&c.col_name)))
                .map(|c| {
                    let column = col(&c.col_name);
                    let name_str = ident_name(&c.col_name);
                    let ty = &c.ty;
                    let converted = quote_spanned! {ty.span()=>
                        ::miniextendr_api::IntoR::into_sexp(
                            ::miniextendr_api::factor::FactorOptionVec::<#ty>::from(#column)
                        )
                    };
                    quote! {
                        ::std::vec::Vec::push(&mut __df_pairs, (
                            ::std::string::String::from(#name_str),
                            __scope.protect_raw(#converted),
                        ));
                    }
                })
                .collect();

            let auto_expand_pair_pushes: Vec<TokenStream> = auto_expand_cols
                .iter()
                .map(|ac| {
                    let column = col(&ac.df_field);
                    let base_name_str = &ac.base_name;
                    let elem_ty = &ac.elem_ty;
                    let cell = nan_columns.column(base_name_str, elem_ty, true, quote!{ __col });
                    let elems_iter = owned_elems_iter(
                        &quote! { __row_vec },
                        field_is_borrowed_ref(&ac.container_ty) || (borrowed_rows && !ac.string_coerced),
                        elem_ty,
                    );
                    quote! {
                        {
                            let __auto = #column;
                            let __mx_widths = ::core::iter::Iterator::filter_map(<[_]>::iter(&__auto), |v| {
                                v.as_ref().map(|v| <[_]>::len(v))
                            });
                            let __max = ::core::iter::Iterator::max(__mx_widths).unwrap_or(0);
                            let mut __cols: ::std::vec::Vec<::std::vec::Vec<::core::option::Option<#elem_ty>>> = ::core::iter::Iterator::collect(::core::iter::Iterator::map(0..__max, |_| ::std::vec::Vec::with_capacity(_n_rows)));
                            for __opt_vec in __auto {
                                let mut __elems = ::core::option::Option::map(
                                    __opt_vec,
                                    |__row_vec| #elems_iter,
                                );
                                for __col in &mut __cols {
                                    ::std::vec::Vec::push(__col, ::core::option::Option::and_then(
                                        ::core::option::Option::as_mut(&mut __elems),
                                        ::core::iter::Iterator::next,
                                    ));
                                }
                            }
                            for (__i, __col) in ::core::iter::Iterator::enumerate(::core::iter::IntoIterator::into_iter(__cols)) {
                                ::std::vec::Vec::push(&mut __df_pairs, (
                                    ::std::format!("{}_{}", #base_name_str, __i + 1),
                                    __scope.protect_raw(::miniextendr_api::IntoR::into_sexp(#cell)),
                                ));
                            }
                        }
                    }
                })
                .collect();

            // Struct field flatten blocks: for each Vec<Option<Inner>> column, collect present
            // rows into a dense Vec<Inner>, track presence indices, call Inner::to_dataframe,
            // extract named columns via into_named_columns(), scatter them to full row count
            // with None-fill, and push with prefixed names.
            let struct_flatten_pushes: Vec<TokenStream> = struct_cols
                .iter()
                .map(|sc| {
                    let column = col(&sc.df_field);
                    let name = super::nested_column_name(&sc.base_name, sc.bare);
                    let inner_ty = &sc.inner_ty;
                    quote! {
                        {
                            // Separate the Some/None rows — collect present rows densely
                            // (no Clone needed: we consume the Vec<Option<Inner>>).
                            let mut __present_idx: ::std::vec::Vec<usize> = ::std::vec::Vec::new();
                            let mut __inner_rows: ::std::vec::Vec<#inner_ty> = ::std::vec::Vec::new();
                            for (__row_i, __opt) in ::core::iter::Iterator::enumerate(::core::iter::IntoIterator::into_iter(#column)) {
                                if let ::core::option::Option::Some(__inner) = __opt {
                                    ::std::vec::Vec::push(&mut __present_idx, __row_i);
                                    ::std::vec::Vec::push(&mut __inner_rows, __inner);
                                }
                            }
                            // Call Inner::to_dataframe and extract named column SEXPs.
                            let __inner_df = <#inner_ty>::to_dataframe(__inner_rows);
                            // into_named_columns roots the inner column list in __scope, so
                            // every source column outlives the scatter allocations below.
                            let __inner_cols = ::miniextendr_api::convert::ColumnSource::into_named_columns(
                                __inner_df,
                                &__scope,
                            );
                            // Scatter each column back to full _n_rows with NA/NULL-fill,
                            // preserving the source column's SEXPTYPE and attributes (a factor
                            // stays a factor).
                            for (__inner_col_name, __inner_col_sexp) in __inner_cols {
                                let __prefixed = #name;
                                let __scattered = __scope.protect_raw(
                                    ::miniextendr_api::convert::scatter_column(
                                        __inner_col_sexp,
                                        &__present_idx,
                                        _n_rows,
                                    ),
                                );
                                ::std::vec::Vec::push(&mut __df_pairs, (__prefixed, __scattered));
                            }
                        }
                    }
                })
                .collect();

            quote! {
                let _n_rows = #length_ref;
                #(#length_checks)*
                // SAFETY: the column list is only assembled on the R main thread.
                // ProtectScope keeps each column SEXP rooted across the
                // next column's allocations; from_raw_pairs writes them
                // into the parent VECSXP before we drop the scope.
                unsafe {
                    let __scope = ::miniextendr_api::gc_protect::ProtectScope::new();
                    let mut __df_pairs: ::std::vec::Vec<(
                        ::std::string::String,
                        ::miniextendr_api::SEXP,
                    )> = ::std::vec::Vec::new();
                    #tag_push_pair
                    #(#static_pair_pushes)*
                    #(#factor_pair_pushes)*
                    #(#auto_expand_pair_pushes)*
                    #(#struct_flatten_pushes)*
                    #(#as_list_struct_pushes)*
                    ::miniextendr_api::list::List::from_raw_pairs(__df_pairs)
                        .set_class_str(&["data.frame"])
                        .set_row_names_int(_n_rows)
                }
            }
        } else {
            quote! {
                let _n_rows = #length_ref;
                #(#length_checks)*
                // SAFETY: see the auto-expand branch.
                unsafe {
                    let __scope = ::miniextendr_api::gc_protect::ProtectScope::new();
                    // Explicit type annotation so the vec![] case (unit-only enum
                    // with no columns and no tag) doesn't hit E0282 inference failure.
                    let __pairs: ::std::vec::Vec<(&str, ::miniextendr_api::SEXP)> = ::std::vec![
                        #tag_pair
                        #(#col_pairs),*
                    ];
                    ::miniextendr_api::list::List::from_raw_pairs(__pairs)
                    .set_class_str(&["data.frame"])
                    .set_row_names_int(_n_rows)
                }
            }
        }
    };

    let companion_column_list = column_list_body(&|name| quote! { self.#name }, length_ref, false);
    let into_dataframe_impl = quote! {
        impl #impl_generics ::miniextendr_api::convert::ColumnSource for #df_name #ty_generics #where_clause {
            fn into_column_list(self) -> ::miniextendr_api::List {
                #companion_column_list
            }
        }
    };

    // Compile-time assertions: one per struct field, asserting the inner type
    // implements DataFrameRow.
    let struct_assertions: Vec<TokenStream> = struct_cols
        .iter()
        .map(|sc| {
            let inner_ty = &sc.inner_ty;
            quote! {
                const _: () = {
                    fn _assert_inner_is_dataframe_row<T: ::miniextendr_api::markers::DataFrameRow>() {}
                    fn _do_assert #impl_generics () #where_clause {
                        _assert_inner_is_dataframe_row::<#inner_ty>();
                    }
                };
            }
        })
        .collect();
    // A datetime column without its miniextendr-api feature names the feature.
    let datetime_assertions = datetime_feature_assertions(variant_infos.iter().flat_map(|vi| {
        vi.fields.iter().filter_map(|erf| match erf {
            EnumResolvedField::Single(d) if d.datetime => Some(&d.ty),
            EnumResolvedField::Single(d) => datetime_column_ty(&d.ty),
            EnumResolvedField::ExpandedFixed(d) => datetime_column_ty(&d.elem_ty),
            EnumResolvedField::ExpandedVec(d) => datetime_column_ty(&d.elem_ty),
            EnumResolvedField::AutoExpandVec(d) => datetime_column_ty(&d.elem_ty),
            EnumResolvedField::Map(d) => datetime_column_ty(&d.val_ty),
            EnumResolvedField::Struct(_) => None,
        })
    }));

    // Payload collision assertions (#486): one per nested-enum struct field.
    // For each `kind: Inner` field, emit:
    //   const _: () = ::miniextendr_api::markers::assert_no_payload_field_collision(
    //       <Inner as DataFramePayloadFields>::FIELDS,
    //       <Inner as DataFramePayloadFields>::TAG,
    //   );
    // This fires a compile-time panic if any inner payload field name equals the
    // inner enum's own tag suffix, which would (after outer prefix expansion) produce
    // a column name identical to the outer discriminant column.
    let payload_collision_assertions: Vec<TokenStream> = struct_cols
        .iter()
        .map(|sc| {
            let inner_ty = &sc.inner_ty;
            quote_spanned! {inner_ty.span()=>
                const _: () = ::miniextendr_api::markers::assert_no_payload_field_collision(
                    <#inner_ty as ::miniextendr_api::markers::DataFramePayloadFields>::FIELDS,
                    <#inner_ty as ::miniextendr_api::markers::DataFramePayloadFields>::TAG,
                );
            }
        })
        .collect();

    // Sibling collision assertions (#544): one per nested-enum struct field.
    //
    // The B1 parse-time check (earlier in this function) hardcodes `"variant"` as the
    // inner tag when building the discriminant column name to compare against sibling
    // Single fields. That check covers the common case with better spans/messages.
    //
    // This const assertion covers the non-default-tag case: when `Inner` uses
    // `#[dataframe(tag = "foo")]`, the discriminant column is `<base>_foo`, not
    // `<base>_variant`. The const assertion uses `<Inner as DataFramePayloadFields>::TAG`
    // so it resolves to the actual tag at compile time regardless of the value.
    //
    // We collect all Single col names across ALL variants (not just the variant that
    // introduced the struct field) — a collision in any one variant is a bug.
    let all_single_col_names: Vec<String> = {
        let mut seen = std::collections::HashSet::new();
        let mut names = Vec::new();
        for vi in &variant_infos {
            for erf in &vi.fields {
                if let EnumResolvedField::Single(d) = erf {
                    let col = ident_name(&d.col_name);
                    if seen.insert(col.clone()) {
                        names.push(col);
                    }
                }
            }
        }
        names
    };
    let sibling_collision_assertions: Vec<TokenStream> = struct_cols
        .iter()
        .filter(|sc| !sc.bare)
        .map(|sc| {
            let inner_ty = &sc.inner_ty;
            let base_str = &sc.base_name;
            let sibling_lits = all_single_col_names
                .iter()
                .map(|s| quote! { #s })
                .collect::<Vec<_>>();
            quote_spanned! {inner_ty.span()=>
                const _: () = ::miniextendr_api::markers::assert_no_sibling_field_collision(
                    &[#(#sibling_lits),*],
                    #base_str,
                    <#inner_ty as ::miniextendr_api::markers::DataFramePayloadFields>::TAG,
                );
            }
        })
        .collect();
    // endregion

    // region: Generate From<Vec<Enum>>
    //
    // Both fills keep each column in a prefixed local (`column_local`), so no
    // column name can shadow the fill's own bindings (`rows`, `__mx_len`).
    let local_column = |name: &syn::Ident| -> TokenStream {
        let local = column_local(name);
        quote! { #local }
    };
    let mut col_vec_inits: Vec<TokenStream> = columns
        .iter()
        .map(|col| {
            let local = column_local(&col.col_name);
            let ty = &col.ty;
            quote! { let mut #local: ::std::vec::Vec<::core::option::Option<#ty>> = ::std::vec::Vec::with_capacity(__mx_len); }
        })
        .collect();
    for ac in &auto_expand_cols {
        let local = column_local(&ac.df_field);
        let cty = &ac.container_ty;
        col_vec_inits.push(
            quote! { let mut #local: ::std::vec::Vec<::core::option::Option<#cty>> = ::std::vec::Vec::with_capacity(__mx_len); },
        );
    }

    let tag_init = if has_tag {
        let local = column_local(&format_ident!("_tag"));
        quote! { let mut #local: ::std::vec::Vec<&'static ::core::primitive::str> = ::std::vec::Vec::with_capacity(__mx_len); }
    } else {
        TokenStream::new()
    };

    // The `String` columns the borrowed fill (`DataFrameRowBorrow`) writes from
    // the rows' `&str` (`Vec<Option<&str>>`): every plain `String` column that
    // only plain fields feed. Not the `conflicts = "string"` ones, whose values
    // are formatted anyway, nor a column an expanded field feeds in some
    // variant (`pair: [String; 2]` feeds `pair_1`), whose values are cloned.
    let expanded_col_names: std::collections::HashSet<String> = variant_infos
        .iter()
        .flat_map(|vi| &vi.fields)
        .flat_map(|erf| match erf {
            EnumResolvedField::ExpandedFixed(data) => (1..=data.len)
                .map(|i| format!("{}_{}", data.base_name, i))
                .collect::<Vec<_>>(),
            EnumResolvedField::ExpandedVec(data) => (1..=data.width)
                .map(|i| format!("{}_{}", data.base_name, i))
                .collect(),
            _ => Vec::new(),
        })
        .collect();
    let borrowed_string_cols: std::collections::HashSet<String> = columns
        .iter()
        .filter(|col| {
            let name_str = ident_name(&col.col_name);
            !col.string_coerced
                && col.kind != ColumnKind::Factor
                && !struct_col_names.contains(&name_str)
                && !as_list_struct_col_names.contains(&name_str)
                && !expanded_col_names.contains(&name_str)
                && option_payload(&col.ty).is_none()
                && borrowed_string_column(&col.ty).is_some()
        })
        .map(|col| ident_name(&col.col_name))
        .collect();

    // Both fill paths write one optional container per row. Only a text
    // conflict needs new owned cells when the input row is borrowed.
    let auto_cell = |column: &EnumAutoExpandCol, variant: &VariantInfo, borrowed: bool| {
        let field = variant.fields.iter().find_map(|field| match field {
            EnumResolvedField::AutoExpandVec(data) if data.base_name == column.base_name => {
                Some(data)
            }
            _ => None,
        });
        let Some(field) = field else {
            return quote! { ::core::option::Option::None };
        };
        let (binding, field_ty, col_ty) =
            (&field.binding, &field.container_ty, &column.container_ty);
        let value = if column.string_coerced {
            quote_spanned! {field_ty.span()=>
                ::core::iter::Iterator::collect::<::std::vec::Vec<_>>(
                    ::core::iter::Iterator::map(<[_]>::iter(&#binding), ::std::string::ToString::to_string),
                )
            }
        } else if borrowed {
            quote_spanned! {field_ty.span()=>
                &(<#field_ty as ::miniextendr_api::dataframe::SameColumn<#col_ty>>::column_ref(#binding))[..]
            }
        } else {
            quote_spanned! {field_ty.span()=>
                <#field_ty as ::miniextendr_api::dataframe::SameColumn<#col_ty>>::into_column(#binding)
            }
        };
        quote! { ::core::option::Option::Some(#value) }
    };

    // The match arms that push one row's values into the columns. `col` names
    // the column vector to push into. The owned fill (`From<Vec<Enum>>`) moves
    // each value out of its row; the borrowed fill (`borrowed`, matching on
    // `&Enum`, so every binding is a reference) clones it, or borrows the
    // `&str` of a `String` column, and keeps an auto-expand field as a slice.
    let fill_arms = |borrowed: bool,
                     col: &dyn Fn(&syn::Ident) -> TokenStream|
     -> Vec<TokenStream> {
        let tag_col = col(&format_ident!("_tag"));
        variant_infos
            .iter()
            .enumerate()
            .map(|(variant_idx, vi)| {
                let variant_name = &vi.name;
                let variant_name_str = variant_name.to_string();

                let tag_push = has_tag.then(|| quote! { ::std::vec::Vec::push(&mut #tag_col, #variant_name_str); });

                // Build push statements for each schema column.
                // For present columns: push Some(value), for absent: push None.
                // Expanded fields contribute multiple columns from one binding.
                let col_pushes: Vec<TokenStream> = columns
                    .iter()
                    .map(|c| {
                        let col_name = &c.col_name;
                        let target = col(col_name);
                        if c.present_in.contains(&variant_idx) {
                            let col_name_str = ident_name(col_name);

                            for (pos, erf) in vi.fields.iter().enumerate() {
                                match erf {
                                    EnumResolvedField::Single(data)
                                        if data.col_name == *col_name =>
                                    {
                                        let binding = &data.binding;
                                        // Every field joins its column (typed as the
                                        // first variant spells it) through `SameColumn`,
                                        // which rustc checks at the field (#2141).
                                        let (field_ty, col_ty) = (&data.ty, &c.ty);
                                        let field = if c.string_coerced {
                                            quote! { #binding }
                                        } else if borrowed {
                                            quote_spanned! {field_ty.span()=>
                                                <#field_ty as ::miniextendr_api::dataframe::SameColumn<#col_ty>>::column_ref(#binding)
                                            }
                                        } else {
                                            quote_spanned! {field_ty.span()=>
                                                <#field_ty as ::miniextendr_api::dataframe::SameColumn<#col_ty>>::into_column(#binding)
                                            }
                                        };
                                        let value = if c.string_coerced {
                                            quote! { ::std::string::ToString::to_string(&#binding) }
                                        } else if !borrowed {
                                            field
                                        } else if borrowed_string_cols.contains(&col_name_str) {
                                            column_str(field)
                                        } else {
                                            quote! { ::core::clone::Clone::clone(#field) }
                                        };
                                        return quote! { ::std::vec::Vec::push(&mut #target, ::core::option::Option::Some(#value)); };
                                    }
                                    EnumResolvedField::ExpandedFixed(data) => {
                                        let elems = enum_elem_idents(pos, data.len);
                                        for (i, elem) in elems.iter().enumerate() {
                                            let expanded_name = format!("{}_{}", data.base_name, i + 1);
                                            if expanded_name == col_name_str {
                                                let (field_ty, col_ty) = (&data.elem_ty, &c.ty);
                                                let value = if c.string_coerced {
                                                    quote_spanned! {field_ty.span()=> ::std::string::ToString::to_string(&#elem) }
                                                } else {
                                                    quote_spanned! {field_ty.span()=>
                                                        <#field_ty as ::miniextendr_api::dataframe::SameColumn<#col_ty>>::into_column(#elem)
                                                    }
                                                };
                                                return quote! { ::std::vec::Vec::push(&mut #target, ::core::option::Option::Some(#value)); };
                                            }
                                        }
                                    }
                                    EnumResolvedField::ExpandedVec(data) => {
                                        let elems = enum_elem_idents(pos, data.width);
                                        for (i, elem) in elems.iter().enumerate() {
                                            let expanded_name = format!("{}_{}", data.base_name, i + 1);
                                            if expanded_name == col_name_str {
                                                let (field_ty, col_ty) = (&data.elem_ty, &c.ty);
                                                let value = if c.string_coerced {
                                                    quote_spanned! {field_ty.span()=>
                                                        ::core::option::Option::map(#elem, |value| ::std::string::ToString::to_string(&value))
                                                    }
                                                } else {
                                                    quote_spanned! {field_ty.span()=>
                                                        ::core::option::Option::map(#elem, <#field_ty as ::miniextendr_api::dataframe::SameColumn<#col_ty>>::into_column)
                                                    }
                                                };
                                                return quote! { ::std::vec::Vec::push(&mut #target, #value); };
                                            }
                                        }
                                    }
                                    EnumResolvedField::Map(data) => {
                                        let keys_name = format!("{}_keys", data.base_name);
                                        let vals_name = format!("{}_values", data.base_name);
                                        let binding = &data.binding;
                                        // Use unzip() to guarantee pairwise alignment of keys and values.
                                        // Both columns are emitted together when the _keys column is
                                        // processed; the _values column is skipped (already handled).
                                        if col_name_str == keys_name {
                                            let vals_col = col(&format_ident!("{}", vals_name));
                                            let pairs = map_pairs(binding, borrowed);
                                            let (key_ty, val_ty) = (&data.key_ty, &data.val_ty);
                                            let keys_col_ty = &c.ty;
                                            let vals_col_ty = &columns.iter().find(|c| c.col_name == vals_name)
                                                .expect("map registration includes its values column").ty;
                                            let keys = quote_spanned! {key_ty.span()=>
                                                <::std::vec::Vec<#key_ty> as ::miniextendr_api::dataframe::SameColumn<#keys_col_ty>>::into_column(__mx_keys)
                                            };
                                            let vals = quote_spanned! {val_ty.span()=>
                                                <::std::vec::Vec<#val_ty> as ::miniextendr_api::dataframe::SameColumn<#vals_col_ty>>::into_column(__mx_vals)
                                            };
                                            return quote! {
                                                let (__mx_keys, __mx_vals) = ::core::iter::Iterator::unzip::<_, _, ::std::vec::Vec<_>, ::std::vec::Vec<_>>(#pairs);
                                                ::std::vec::Vec::push(&mut #target, ::core::option::Option::Some(#keys));
                                                ::std::vec::Vec::push(&mut #vals_col, ::core::option::Option::Some(#vals));
                                            };
                                        }
                                        if col_name_str == vals_name {
                                            // Already handled when keys col was processed; emit no-op.
                                            return quote! {};
                                        }
                                    }
                                    // Struct field: push Some(binding) to the Vec<Option<Inner>> column.
                                    EnumResolvedField::Struct(data)
                                        if data.base_name == col_name_str =>
                                    {
                                        let binding = &data.binding;
                                        let (field_ty, col_ty) = (&data.inner_ty, &c.ty);
                                        let value = if borrowed {
                                            quote_spanned! {field_ty.span()=>
                                                ::core::clone::Clone::clone(<#field_ty as ::miniextendr_api::dataframe::SameColumn<#col_ty>>::column_ref(#binding))
                                            }
                                        } else {
                                            quote_spanned! {field_ty.span()=>
                                                <#field_ty as ::miniextendr_api::dataframe::SameColumn<#col_ty>>::into_column(#binding)
                                            }
                                        };
                                        return quote! { ::std::vec::Vec::push(&mut #target, ::core::option::Option::Some(#value)); };
                                    }
                                    // AutoExpandVec doesn't contribute to static columns
                                    _ => {}
                                }
                            }
                            quote! { ::std::vec::Vec::push(&mut #target, ::core::option::Option::None); }
                        } else {
                            quote! { ::std::vec::Vec::push(&mut #target, ::core::option::Option::None); }
                        }
                    })
                    .collect();

                let elem_prelude = expanded_elem_prelude(vi, borrowed);

                // Auto-expand push statements
                let auto_expand_pushes: Vec<TokenStream> = auto_expand_cols
                    .iter()
                    .map(|ac| {
                        let target = col(&ac.df_field);
                        let cell = auto_cell(ac, vi, borrowed);
                        quote! { ::std::vec::Vec::push(&mut #target, #cell); }
                    })
                    .collect();

                // Generate destructure pattern based on variant shape
                match vi.shape {
                    VariantShape::Named => {
                        let mut field_bindings: Vec<TokenStream> = vi.fields.iter().map(|erf| {
                            let rust_name = erf.rust_name();
                            let binding = erf.binding();
                            quote! { #rust_name: #binding }
                        }).collect();
                        // Add skipped fields as wildcard bindings
                        for skipped in &vi.skipped_fields {
                            field_bindings.push(quote! { #skipped: _ });
                        }
                        quote! {
                            #row_name::#variant_name { #(#field_bindings),* } => {
                                #tag_push
                                #elem_prelude
                                #(#col_pushes)*
                                #(#auto_expand_pushes)*
                            }
                        }
                    }
                    VariantShape::Tuple => {
                        let field_bindings: Vec<TokenStream> = vi.fields.iter().map(|erf| {
                            let binding = erf.binding();
                            quote! { #binding }
                        }).collect();
                        quote! {
                            #row_name::#variant_name(#(#field_bindings),*) => {
                                #tag_push
                                #elem_prelude
                                #(#col_pushes)*
                                #(#auto_expand_pushes)*
                            }
                        }
                    }
                    VariantShape::Unit => {
                        quote! {
                            #row_name::#variant_name => {
                                #tag_push
                                #(#col_pushes)*
                                #(#auto_expand_pushes)*
                            }
                        }
                    }
                }
            })
            .collect()
    };
    let match_arms = fill_arms(false, &local_column);

    let tag_struct_field = if has_tag {
        let local = column_local(&format_ident!("_tag"));
        quote! { _tag: #local, }
    } else {
        TokenStream::new()
    };

    let mut col_struct_fields: Vec<TokenStream> = columns
        .iter()
        .map(|col| {
            let name = &col.col_name;
            let local = column_local(name);
            quote! { #name: #local }
        })
        .collect();
    for ac in &auto_expand_cols {
        let name = &ac.df_field;
        let local = column_local(name);
        col_struct_fields.push(quote! { #name: #local });
    }

    let from_vec_impl = quote! {
        impl #impl_generics ::core::convert::From<::std::vec::Vec<#row_name #ty_generics>> for #df_name #ty_generics #where_clause {
            fn from(rows: ::std::vec::Vec<#row_name #ty_generics>) -> Self {
                let __mx_len = rows.len();
                #tag_init
                #(#col_vec_inits)*
                for __mx_row in rows {
                    match __mx_row {
                        #(#match_arms)*
                    }
                }
                #df_name {
                    #tag_struct_field
                    #phantom_init
                    #(#col_struct_fields),*
                }
            }
        }
    };
    // endregion

    // region: DataFrameRowBorrow — the borrowed fill (#2307)
    //
    // The owned fill's match arms over `&Enum` into locals with the companion's
    // column types, then the column assembly above. Plain `String` columns hold
    // the rows' `&str`; every other value is cloned into its column. What the
    // fill needs of a field type (`Clone`, `StringColumn`) is the impl's
    // conditional `where` clause, so a row with a non-`Clone` field still
    // derives: the borrowed conversion just does not apply to it.
    let mut borrow_inits = vec![tag_init];
    for col in &columns {
        let local = column_local(&col.col_name);
        let elem_ty = if borrowed_string_cols.contains(&ident_name(&col.col_name)) {
            quote! { &::core::primitive::str }
        } else {
            let ty = &col.ty;
            quote! { #ty }
        };
        borrow_inits.push(quote! {
            let mut #local: ::std::vec::Vec<::core::option::Option<#elem_ty>> = ::std::vec::Vec::with_capacity(__mx_len);
        });
    }
    for ac in &auto_expand_cols {
        let local = column_local(&ac.df_field);
        let elem_ty = &ac.elem_ty;
        let row_ty = if ac.string_coerced {
            quote! { ::std::vec::Vec<#elem_ty> }
        } else {
            quote! { &[#elem_ty] }
        };
        borrow_inits.push(quote! {
            let mut #local: ::std::vec::Vec<::core::option::Option<#row_ty>> = ::std::vec::Vec::with_capacity(__mx_len);
        });
    }
    let borrow_bounds = enum_borrow_bounds(&variant_infos, |data| {
        let column = columns.iter().find(|c| c.col_name == data.col_name);
        if column.is_some_and(|c| c.string_coerced) {
            None
        } else if borrowed_string_cols.contains(&ident_name(&data.col_name)) {
            Some(quote! { ::miniextendr_api::dataframe::StringColumn })
        } else {
            Some(quote! { ::core::clone::Clone })
        }
    });
    let borrow_arms = fill_arms(true, &local_column);
    let borrowed_column_list = column_list_body(&local_column, quote! { __mx_len }, true);
    let borrow_where = conditional_where(where_clause, &borrow_bounds);
    let borrow_impl = quote! {
        #[automatically_derived]
        #[allow(unused_lifetimes)]
        impl #impl_generics ::miniextendr_api::dataframe::DataFrameRowBorrow
            for #row_name #ty_generics #borrow_where
        {
            fn rows_ref_into_column_list(rows: &[Self]) -> ::miniextendr_api::List {
                let __mx_len = <[Self]>::len(rows);
                #(#borrow_inits)*
                for __mx_row in rows {
                    match __mx_row {
                        #(#borrow_arms)*
                    }
                }
                #borrowed_column_list
            }
        }
    };
    // endregion

    // region: Generate from_rows_par (parallel scatter-write via ColumnWriter)
    //
    // The companion's `ParallelColumns` impl moves each row to a rayon worker,
    // which writes the row's values into `None`-filled columns. It needs the
    // rows and the column values to be `Send`; that is its conditional `where`
    // clause, so a row shape without it is not an error: `from_rows_par` falls
    // back to `from_rows` (`from_rows_par_override`).
    let has_par_impl = !columns.is_empty() || !auto_expand_cols.is_empty() || has_tag;
    let (parallel_columns_item, from_rows_par_method) = if has_par_impl {
        let mut par_bounds: Vec<(TokenStream, TokenStream)> = vec![(
            quote! { #row_name #ty_generics },
            quote! { ::core::marker::Send },
        )];
        // A payload writer scatters Option<T>. Bound that exact element type.
        // A bound on T itself can make Rust use a borrowed field's `&'a str:
        // Send` to prove the tag writer's independent `&'static str: Send`.
        for ty in columns
            .iter()
            .map(|col| &col.ty)
            .chain(auto_expand_cols.iter().map(|col| &col.container_ty))
        {
            par_bounds.push((
                quote! { ::core::option::Option<#ty> },
                quote! { ::core::marker::Send },
            ));
        }

        // Column declarations
        let mut par_col_decls = Vec::new();
        if has_tag {
            par_col_decls.push(quote! {
                let mut __mx_col__tag: ::std::vec::Vec<&'static ::core::primitive::str> = ::std::vec![""; __mx_len];
            });
        }
        let nones = |name: &syn::Ident, ty: &syn::Type| {
            let local = column_local(name);
            quote! {
                let mut #local: ::std::vec::Vec<::core::option::Option<#ty>> =
                    ::core::iter::Iterator::collect(::core::iter::Iterator::take(
                        ::core::iter::repeat_with(|| ::core::option::Option::None),
                        __mx_len,
                    ));
            }
        };
        for col in &columns {
            par_col_decls.push(nones(&col.col_name, &col.ty));
        }
        for ac in &auto_expand_cols {
            par_col_decls.push(nones(&ac.df_field, &ac.container_ty));
        }

        // Writer declarations
        let mut writer_decls = Vec::new();
        if has_tag {
            writer_decls.push(quote! {
                let __w_tag = unsafe {
                    ::miniextendr_api::rayon_bridge::ColumnWriter::new(&mut __mx_col__tag)
                };
            });
        }
        for col in &columns {
            let name = &col.col_name;
            let local = column_local(name);
            let w_name = format_ident!("__w_{}", crate::naming::unraw(name));
            writer_decls.push(quote! {
                let #w_name = unsafe {
                    ::miniextendr_api::rayon_bridge::ColumnWriter::new(&mut #local)
                };
            });
        }
        for ac in &auto_expand_cols {
            let name = &ac.df_field;
            let local = column_local(name);
            let w_name = format_ident!("__w_{}", crate::naming::unraw(name));
            writer_decls.push(quote! {
                let #w_name = unsafe {
                    ::miniextendr_api::rayon_bridge::ColumnWriter::new(&mut #local)
                };
            });
        }

        // Match arms for parallel path
        let par_match_arms: Vec<TokenStream> = variant_infos
            .iter()
            .enumerate()
            .map(|(variant_idx, vi)| {
                let variant_name = &vi.name;
                let variant_name_str = variant_name.to_string();

                let tag_write = if has_tag {
                    quote! { __w_tag.write(__i, #variant_name_str); }
                } else {
                    TokenStream::new()
                };

                // Write calls for schema columns
                let col_writes: Vec<TokenStream> = columns
                    .iter()
                    .map(|col| {
                        let col_name = &col.col_name;
                        let w_name = format_ident!("__w_{}", crate::naming::unraw(col_name));
                        if col.present_in.contains(&variant_idx) {
                            let col_name_str = ident_name(col_name);
                            for (pos, erf) in vi.fields.iter().enumerate() {
                                match erf {
                                    EnumResolvedField::Single(data)
                                        if data.col_name == *col_name =>
                                    {
                                        let binding = &data.binding;
                                        let (field_ty, col_ty) = (&data.ty, &col.ty);
                                        let value = if col.string_coerced {
                                            quote! { ::std::string::ToString::to_string(&#binding) }
                                        } else {
                                            quote_spanned! {field_ty.span()=>
                                                <#field_ty as ::miniextendr_api::dataframe::SameColumn<#col_ty>>::into_column(#binding)
                                            }
                                        };
                                        return quote! { #w_name.write(__i, ::core::option::Option::Some(#value)); };
                                    }
                                    EnumResolvedField::ExpandedFixed(data) => {
                                        let elems = enum_elem_idents(pos, data.len);
                                        for (i, elem) in elems.iter().enumerate() {
                                            let expanded_name = format!("{}_{}", data.base_name, i + 1);
                                            if expanded_name == col_name_str {
                                                let (field_ty, col_ty) = (&data.elem_ty, &col.ty);
                                                let value = if col.string_coerced {
                                                    quote_spanned! {field_ty.span()=> ::std::string::ToString::to_string(&#elem) }
                                                } else {
                                                    quote_spanned! {field_ty.span()=>
                                                        <#field_ty as ::miniextendr_api::dataframe::SameColumn<#col_ty>>::into_column(#elem)
                                                    }
                                                };
                                                return quote! { #w_name.write(__i, ::core::option::Option::Some(#value)); };
                                            }
                                        }
                                    }
                                    EnumResolvedField::ExpandedVec(data) => {
                                        let elems = enum_elem_idents(pos, data.width);
                                        for (i, elem) in elems.iter().enumerate() {
                                            let expanded_name = format!("{}_{}", data.base_name, i + 1);
                                            if expanded_name == col_name_str {
                                                let (field_ty, col_ty) = (&data.elem_ty, &col.ty);
                                                let value = if col.string_coerced {
                                                    quote_spanned! {field_ty.span()=>
                                                        ::core::option::Option::map(#elem, |value| ::std::string::ToString::to_string(&value))
                                                    }
                                                } else {
                                                    quote_spanned! {field_ty.span()=>
                                                        ::core::option::Option::map(#elem, <#field_ty as ::miniextendr_api::dataframe::SameColumn<#col_ty>>::into_column)
                                                    }
                                                };
                                                return quote! { #w_name.write(__i, #value); };
                                            }
                                        }
                                    }
                                    EnumResolvedField::Map(data) => {
                                        let keys_name = format!("{}_keys", data.base_name);
                                        let vals_name = format!("{}_values", data.base_name);
                                        let binding = &data.binding;
                                        // Combined unzip: emit both key and value writes when the
                                        // keys column is processed; skip the values column (handled here).
                                        if col_name_str == keys_name {
                                            let vals_col = format_ident!("{}", vals_name);
                                            let w_vals = format_ident!("__w_{}", vals_col);
                                            let (key_ty, val_ty) = (&data.key_ty, &data.val_ty);
                                            let keys_col_ty = &col.ty;
                                            let vals_col_ty = &columns.iter().find(|c| c.col_name == vals_name)
                                                .expect("map registration includes its values column").ty;
                                            let keys = quote_spanned! {key_ty.span()=>
                                                <::std::vec::Vec<#key_ty> as ::miniextendr_api::dataframe::SameColumn<#keys_col_ty>>::into_column(__mx_keys)
                                            };
                                            let vals = quote_spanned! {val_ty.span()=>
                                                <::std::vec::Vec<#val_ty> as ::miniextendr_api::dataframe::SameColumn<#vals_col_ty>>::into_column(__mx_vals)
                                            };
                                            return quote! {
                                                let (__mx_keys, __mx_vals) = ::core::iter::Iterator::unzip::<_, _, ::std::vec::Vec<_>, ::std::vec::Vec<_>>(::core::iter::IntoIterator::into_iter(#binding));
                                                #w_name.write(__i, ::core::option::Option::Some(#keys));
                                                #w_vals.write(__i, ::core::option::Option::Some(#vals));
                                            };
                                        }
                                        if col_name_str == vals_name {
                                            // Already handled when keys col was processed.
                                            return quote! {};
                                        }
                                    }
                                    // Struct field: write Some(binding) to Vec<Option<Inner>>.
                                    EnumResolvedField::Struct(data)
                                        if data.base_name == col_name_str =>
                                    {
                                        let binding = &data.binding;
                                        let (field_ty, col_ty) = (&data.inner_ty, &col.ty);
                                        let value = {
                                            quote_spanned! {field_ty.span()=>
                                                <#field_ty as ::miniextendr_api::dataframe::SameColumn<#col_ty>>::into_column(#binding)
                                            }
                                        };
                                        return quote! { #w_name.write(__i, ::core::option::Option::Some(#value)); };
                                    }
                                    _ => {}
                                }
                            }
                            quote! { #w_name.write(__i, ::core::option::Option::None); }
                        } else {
                            quote! { #w_name.write(__i, ::core::option::Option::None); }
                        }
                    })
                    .collect();

                let elem_prelude = expanded_elem_prelude(vi, false);

                // Auto-expand write calls
                let auto_expand_writes: Vec<TokenStream> = auto_expand_cols
                    .iter()
                    .map(|ac| {
                        let w_name = format_ident!("__w_{}", crate::naming::unraw(&ac.df_field));
                        let cell = auto_cell(ac, vi, false);
                        quote! { #w_name.write(__i, #cell); }
                    })
                    .collect();

                // Generate destructure pattern based on variant shape
                match vi.shape {
                    VariantShape::Named => {
                        let mut field_bindings: Vec<TokenStream> = vi.fields.iter().map(|erf| {
                            let rust_name = erf.rust_name();
                            let binding = erf.binding();
                            quote! { #rust_name: #binding }
                        }).collect();
                        for skipped in &vi.skipped_fields {
                            field_bindings.push(quote! { #skipped: _ });
                        }
                        quote! {
                            #row_name::#variant_name { #(#field_bindings),* } => {
                                #tag_write
                                #elem_prelude
                                #(#col_writes)*
                                #(#auto_expand_writes)*
                            }
                        }
                    }
                    VariantShape::Tuple => {
                        let field_bindings: Vec<TokenStream> = vi.fields.iter().map(|erf| {
                            let binding = erf.binding();
                            quote! { #binding }
                        }).collect();
                        quote! {
                            #row_name::#variant_name(#(#field_bindings),*) => {
                                #tag_write
                                #elem_prelude
                                #(#col_writes)*
                                #(#auto_expand_writes)*
                            }
                        }
                    }
                    VariantShape::Unit => {
                        quote! {
                            #row_name::#variant_name => {
                                #tag_write
                                #(#col_writes)*
                                #(#auto_expand_writes)*
                            }
                        }
                    }
                }
            })
            .collect();

        // Return struct fields
        let par_tag_field = if has_tag {
            quote! { _tag: __mx_col__tag, }
        } else {
            TokenStream::new()
        };
        let mut par_struct_fields: Vec<TokenStream> = columns
            .iter()
            .map(|col| {
                let name = &col.col_name;
                let local = column_local(name);
                quote! { #name: #local }
            })
            .collect();
        for ac in &auto_expand_cols {
            let name = &ac.df_field;
            let local = column_local(name);
            par_struct_fields.push(quote! { #name: #local });
        }

        let parallel_columns_item = parallel_columns_impl(
            df_name,
            row_name,
            &input.generics,
            &par_bounds,
            quote! {
                use ::miniextendr_api::rayon_bridge::rayon::iter as __mx_rayon;
                ::miniextendr_api::optionals::parallel::ensure_pool();
                let __mx_len = rows.len();
                #(#par_col_decls)*
                {
                    #(#writer_decls)*
                    let __mx_rows = __mx_rayon::IntoParallelIterator::into_par_iter(rows);
                    let __mx_rows = __mx_rayon::IndexedParallelIterator::enumerate(__mx_rows);
                    __mx_rayon::ParallelIterator::for_each(__mx_rows, |(__i, __row)| unsafe {
                        match __row {
                            #(#par_match_arms)*
                        }
                    });
                }
                #df_name { #par_tag_field #phantom_init #(#par_struct_fields),* }
            },
        );
        (
            parallel_columns_item,
            from_rows_par_override(quote! { #row_name #ty_generics }),
        )
    } else {
        (TokenStream::new(), TokenStream::new())
    };
    // endregion

    // region: ColumnarFrame impl on the enum companion (from_rows / from_rows_par)
    //
    // The pure-Rust columnar verbs live on the `ColumnarFrame` trait. `into_rows` (the
    // provided, `IntoIterator`-bounded default) is not callable on enum companions — they
    // have no `IntoIterator` and are read back across the R boundary via `FromDataFrame` /
    // the one-call `try_from_dataframe`.
    let df_methods = quote! {
        impl #impl_generics ::miniextendr_api::dataframe::ColumnarFrame<#row_name #ty_generics>
            for #df_name #ty_generics #where_clause
        {
            fn from_rows(rows: ::std::vec::Vec<#row_name #ty_generics>) -> Self {
                ::core::convert::Into::into(rows)
            }

            #from_rows_par_method
        }
    };
    // endregion

    // region: enum reader (#807) — computed here so `row_methods` can embed the methods
    //
    // Build the enum reader methods (if this enum is reader-capable). Must happen before
    // `row_methods` since `row_methods` embeds the reader methods inline.
    let enum_reader_early = build_enum_reader(
        row_name,
        &variant_infos,
        &columns,
        attrs,
        &impl_generics,
        &ty_generics,
        where_clause,
    );
    // endregion

    // region: Generate associated methods
    let enum_reader_methods = enum_reader_early.clone().unwrap_or_default();
    // The documented rows→companion verb is `ColumnarFrame::from_rows` / `Vec<Row>: Into`.
    // `to_dataframe` is retained `#[doc(hidden)]` because the struct-flatten / nested-enum
    // write paths build a nested companion via `Inner::to_dataframe(..)` without naming the
    // inner companion type. The enum readers ride here too (when reader-capable).
    let row_methods = quote! {
        impl #impl_generics #row_name #ty_generics #where_clause {
            #[doc(hidden)]
            pub fn to_dataframe(rows: ::std::vec::Vec<Self>) -> #df_name #ty_generics {
                ::core::convert::Into::into(rows)
            }

            #enum_reader_methods
        }
    };

    // region: Generate the split representation (hidden to_dataframe_split + DataFrameRowSplit)
    let split_method = generate_split_method(
        row_name,
        &nan_columns,
        &variant_infos,
        &impl_generics,
        &ty_generics,
        where_clause,
    );
    // endregion

    // Marker trait impl: row type implements DataFrameRow via IntoDataFrame chain.
    // This is the impl the compile-time assertion checks for struct-typed variant fields.
    let marker_impl = quote! {
        impl #impl_generics ::miniextendr_api::markers::DataFrameRow
            for #row_name #ty_generics #where_clause {}
    };

    // DataFramePayloadFields impl (#486): exposes FIELDS (all resolved column names,
    // deduplicated) and TAG for compile-time collision detection by outer enums.
    // FIELDS lists every single-column payload field name across all variants.
    // TAG is the inner enum's #[dataframe(tag = "...")] value (or "" if absent).
    let payload_fields_impl = {
        // Collect unique field names from all variant payload fields (single columns only).
        // We skip expanded (fixed/vec) and struct fields — only direct column contributions.
        let mut field_names: Vec<String> = Vec::new();
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        for vi in &variant_infos {
            for erf in &vi.fields {
                if let EnumResolvedField::Single(data) = erf {
                    let name = ident_name(&data.col_name);
                    if seen.insert(name.clone()) {
                        field_names.push(name);
                    }
                }
            }
        }
        let (columns, assertion) = super::frame_columns(
            attrs.tag.as_deref(),
            columns
                .iter()
                .filter(|c| c.kind != ColumnKind::Struct)
                .map(|c| ident_name(&c.col_name)),
            auto_expand_cols.iter().map(|ac| ac.base_name.clone()),
            struct_cols
                .iter()
                .map(|sc| (sc.base_name.as_str(), &sc.inner_ty, sc.bare)),
        );
        let tag_str = attrs.tag.as_deref().unwrap_or("");
        quote! {
            impl #impl_generics ::miniextendr_api::markers::DataFramePayloadFields
                for #row_name #ty_generics #where_clause
            {
                const FIELDS: &'static [&'static str] = &[#(#field_names),*];
                const TAG: &'static str = #tag_str;
                const COLUMNS: &'static [::miniextendr_api::markers::FrameColumn<'static>] = #columns;
            }
            #assertion
        }
    };

    // region: unit-only enum factor impls
    // For a unit-only enum (all variants are unit), auto-emit:
    //   1. `impl UnitEnumFactor for Self`  — provides FACTOR_LEVELS and to_factor_index()
    //   2. `impl IntoR for Self`  — produces a single-element factor SEXP (cached levels)
    //   3. `impl IntoList for Self`  — delegates to vec![self].into_list()
    //
    // The `UnitEnumFactor` impl is consumed by the blanket
    // `impl<T: UnitEnumFactor> IntoR for FactorOptionVec<T>` in miniextendr-api,
    // which is what `into_data_frame` calls for `as_factor` companion struct columns.
    //
    // NOTE: `impl IntoR for Vec<Option<Self>>` violates orphan rules (Vec is foreign),
    // so we use the `FactorOptionVec<T>` wrapper type (local to miniextendr-api) instead.
    //
    // These impls allow `as_factor` and `as_list` to work on the inner type when it
    // appears as a field of an outer enum or struct DataFrameRow.
    let unit_only_factor_impls = {
        let all_unit = variant_infos
            .iter()
            .all(|vi| vi.shape == VariantShape::Unit);
        // For unit-only enums, auto-emit three impls:
        //   1. `impl UnitEnumFactor for Self`  — provides FACTOR_LEVELS and to_factor_index()
        //   2. `impl IntoR for Self`  — produces a single-element factor SEXP
        //   3. `impl IntoList for Self`  — delegates to vec![self].into_list()
        //
        // Non-generic enums: `IntoR` caches the levels SEXP via `OnceLock<SEXP>` (one-time
        // `R_PreserveObject`).
        //
        // Generic enums: Rust does not allow generic statics, so `IntoR` builds the levels
        // SEXP on each call through `build_factor_with_levels`, which keeps the levels
        // rooted while it builds the factor. `impl<T: UnitEnumFactor> IntoR for
        // FactorOptionVec<T>` in `miniextendr-api/src/factor.rs` makes the same call.
        if all_unit {
            // Collect variant names and assign 1-based R factor indices (used by both branches).
            let variant_idents: Vec<&syn::Ident> =
                variant_infos.iter().map(|vi| &vi.name).collect();
            let variant_strs: Vec<String> =
                variant_infos.iter().map(|vi| vi.name.to_string()).collect();
            let variant_strs_lit: Vec<&str> = variant_strs.iter().map(|s| s.as_str()).collect();
            let indices: Vec<i32> = (1i32..=(variant_idents.len() as i32)).collect();

            if impl_generics.to_token_stream().is_empty() {
                // Non-generic: cache levels SEXP permanently via OnceLock (one R_PreserveObject).
                quote! {
                    // impl UnitEnumFactor for Self: provides FACTOR_LEVELS + to_factor_index().
                    // Used by `impl<T: UnitEnumFactor> IntoR for FactorOptionVec<T>` in miniextendr-api
                    // to build factor SEXPs from `Vec<Option<Self>>` companion columns.
                    impl ::miniextendr_api::factor::UnitEnumFactor for #row_name {
                        const FACTOR_LEVELS: &'static [&'static str] = &[#(#variant_strs_lit),*];
                        fn to_factor_index(self) -> i32 {
                            match self {
                                #(#row_name::#variant_idents => #indices,)*
                            }
                        }
                        fn from_factor_index(idx: i32) -> ::core::option::Option<Self> {
                            match idx {
                                #(#indices => ::core::option::Option::Some(#row_name::#variant_idents),)*
                                _ => ::core::option::Option::None,
                            }
                        }
                    }

                    // impl IntoR for Self: single-element factor SEXP (cached levels via OnceLock).
                    // Used when a unit-only enum value is returned directly from a #[miniextendr] fn.
                    impl ::miniextendr_api::IntoR for #row_name {
                        type Error = ::std::convert::Infallible;
                        fn try_into_sexp(self) -> ::std::result::Result<::miniextendr_api::SEXP, ::std::convert::Infallible> {
                            use ::std::sync::OnceLock;
                            const LEVELS: &[&str] = &[#(#variant_strs_lit),*];
                            static LEVELS_CACHE: OnceLock<::miniextendr_api::SEXP> =
                                OnceLock::new();
                            let levels = *LEVELS_CACHE.get_or_init(|| {
                                ::miniextendr_api::factor::build_levels_sexp_cached(LEVELS)
                            });
                            let idx: i32 = match self {
                                #(#row_name::#variant_idents => #indices,)*
                            };
                            ::std::result::Result::Ok(
                                ::miniextendr_api::factor::build_factor(&[idx], levels)
                            )
                        }
                    }

                    // impl IntoList for Self: for as_list path in outer DataFrameRow.
                    // Delegates to Vec<Self>: IntoList (blanket impl via IntoR for Self).
                    impl ::miniextendr_api::list::IntoList for #row_name {
                        fn into_list(self) -> ::miniextendr_api::list::List {
                            ::miniextendr_api::list::IntoList::into_list(::std::vec![self])
                        }
                    }
                }
            } else {
                // Generic: cannot use generic statics (Rust restriction).
                // Build the levels SEXP on each call and protect it across the build_factor
                // allocation — same pattern as `FactorOptionVec<T>: IntoR` in
                // `miniextendr-api/src/factor.rs`.
                quote! {
                    // impl UnitEnumFactor: associated const is allowed in generic impls.
                    impl #impl_generics ::miniextendr_api::factor::UnitEnumFactor
                        for #row_name #ty_generics #where_clause
                    {
                        const FACTOR_LEVELS: &'static [&'static str] = &[#(#variant_strs_lit),*];
                        fn to_factor_index(self) -> i32 {
                            match self {
                                #(#row_name::#variant_idents => #indices,)*
                            }
                        }
                        fn from_factor_index(idx: i32) -> ::core::option::Option<Self> {
                            match idx {
                                #(#indices => ::core::option::Option::Some(#row_name::#variant_idents),)*
                                _ => ::core::option::Option::None,
                            }
                        }
                    }

                    // impl IntoR: build levels SEXP on each call (no generic static allowed).
                    // build_factor_with_levels handles the PROTECT discipline internally —
                    // see CLAUDE.md "PROTECT discipline against R-devel GC".
                    impl #impl_generics ::miniextendr_api::IntoR
                        for #row_name #ty_generics #where_clause
                    {
                        type Error = ::std::convert::Infallible;
                        fn try_into_sexp(self) -> ::std::result::Result<::miniextendr_api::SEXP, ::std::convert::Infallible> {
                            const LEVELS: &[&str] = &[#(#variant_strs_lit),*];
                            let idx: i32 = match self {
                                #(#row_name::#variant_idents => #indices,)*
                            };
                            ::std::result::Result::Ok(
                                ::miniextendr_api::factor::build_factor_with_levels(&[idx], LEVELS)
                            )
                        }
                    }

                    // impl IntoList: for as_list path in outer DataFrameRow.
                    impl #impl_generics ::miniextendr_api::list::IntoList
                        for #row_name #ty_generics #where_clause
                    {
                        fn into_list(self) -> ::miniextendr_api::list::List {
                            ::miniextendr_api::list::IntoList::into_list(::std::vec![self])
                        }
                    }
                }
            }
        } else {
            TokenStream::new()
        }
    };
    // endregion

    // The enum reader was already computed above as `enum_reader_early`; alias it here
    // for the DataFrameRowConvert override logic.
    let enum_reader = enum_reader_early;

    // region: DataFrameRowConvert on Row — orphan-rule bridge
    //
    // Same rationale as the struct path: `impl IntoDataFrame for Vec<Row>` is an orphan-rule
    // violation in the user crate, so the derive implements the local `DataFrameRowConvert`
    // marker on the local enum `Row`, and miniextendr_api's blanket provides the public
    // `Vec<Row>: IntoDataFrame`. Tagged enum shapes with reader-capable fields get a
    // `rows_from_dataframe` override; other shapes keep the trait default (`None`).
    // The build delegates to the companion engine via `ColumnSource::into_dataframe`;
    // the parallel path uses the #777 scatter-write builder when one was generated
    // for this shape, else the sequential transposition.
    let has_par_builder = !from_rows_par_method.is_empty();
    let rows_into_dataframe_par_body = if has_par_builder {
        quote! {
            ::miniextendr_api::convert::ColumnSource::into_dataframe(
                <#df_name #ty_generics as ::miniextendr_api::dataframe::ColumnarFrame<
                    #row_name #ty_generics,
                >>::from_rows_par(rows),
            )
        }
    } else {
        quote! { Self::rows_into_dataframe(rows) }
    };

    // rows_from_dataframe / rows_from_dataframe_par overrides (only when reader-capable).
    let reader_override = if let Some(ref reader_ts) = enum_reader {
        // Check whether the reader uses any Struct fields that would need Clone in par path.
        let has_struct_field_any = variant_infos.iter().any(|vi| {
            vi.fields
                .iter()
                .any(|f| matches!(f, EnumResolvedField::Struct(_)))
        });
        let par_reader_body = if has_struct_field_any {
            quote! { Self::try_from_dataframe(__df.as_sexp()) }
        } else {
            quote! { Self::try_from_dataframe_par(__df.as_sexp()) }
        };
        let _ = reader_ts; // used below in row_methods
        quote! {
            fn rows_from_dataframe(
                __df: ::miniextendr_api::dataframe::DataFrame,
            ) -> ::core::option::Option<::core::result::Result<::std::vec::Vec<Self>, ::miniextendr_api::dataframe::DataFrameError>> {
                ::core::option::Option::Some(
                    <#row_name #ty_generics>::try_from_dataframe(__df.as_sexp())
                        .map_err(::miniextendr_api::dataframe::DataFrameError::Conversion)
                )
            }

            ::miniextendr_api::__dataframe_row_when_rayon! {
                fn rows_from_dataframe_par(
                    __df: ::miniextendr_api::dataframe::DataFrame,
                ) -> ::core::option::Option<::core::result::Result<::std::vec::Vec<Self>, ::miniextendr_api::dataframe::DataFrameError>> {
                    ::core::option::Option::Some(
                        #par_reader_body
                            .map_err(::miniextendr_api::dataframe::DataFrameError::Conversion)
                    )
                }
            }
        }
    } else {
        TokenStream::new()
    };

    let datarow_convert_impl = quote! {
        impl #impl_generics ::miniextendr_api::dataframe::DataFrameRowConvert
            for #row_name #ty_generics #where_clause
        {
            fn rows_into_dataframe(
                rows: ::std::vec::Vec<Self>,
            ) -> ::core::result::Result<
                ::miniextendr_api::dataframe::DataFrame,
                ::miniextendr_api::dataframe::DataFrameError,
            > {
                ::miniextendr_api::convert::ColumnSource::into_dataframe(
                    <#row_name #ty_generics>::to_dataframe(rows),
                )
            }

            ::miniextendr_api::__dataframe_row_when_rayon! {
                fn rows_into_dataframe_par(
                    rows: ::std::vec::Vec<Self>,
                ) -> ::core::result::Result<
                    ::miniextendr_api::dataframe::DataFrame,
                    ::miniextendr_api::dataframe::DataFrameError,
                > {
                    #rows_into_dataframe_par_body
                }
            }

            #reader_override
        }
    };
    // endregion

    Ok(quote! {
        #dataframe_struct
        #into_dataframe_impl
        #from_vec_impl
        #df_methods
        #parallel_columns_item
        #row_methods
        #split_method
        #marker_impl
        #datarow_convert_impl
        #borrow_impl
        #(#struct_assertions)*
        #payload_fields_impl
        #(#datetime_assertions)*
        #(#payload_collision_assertions)*
        #(#sibling_collision_assertions)*
        #unit_only_factor_impls
    })
    // endregion
}

// region: expanded field elements

/// The variables an expanded field's elements are bound to, for the field at
/// `pos` in its variant: by position, since all of a variant's fields are bound
/// before any column is filled.
fn enum_elem_idents(pos: usize, n: usize) -> Vec<syn::Ident> {
    expanded_elem_idents(&format!("f{pos}"), n)
}

/// Bind the elements of variant `vi`'s `[T; N]` / `width = N` fields to the
/// variables [`enum_elem_idents`] names, for a match arm whose pattern binds
/// each field to its `binding`. With `borrowed_rows` the arm matches a
/// borrowed row, so each binding is a reference and every element is cloned.
fn expanded_elem_prelude(vi: &VariantInfo, borrowed_rows: bool) -> TokenStream {
    let lets: Vec<TokenStream> = vi
        .fields
        .iter()
        .enumerate()
        .filter_map(|(pos, erf)| match erf {
            EnumResolvedField::ExpandedFixed(data) => {
                let binding = &data.binding;
                let elems = enum_elem_idents(pos, data.len);
                Some(fixed_array_elems(
                    &quote! { #binding },
                    data.borrowed || borrowed_rows,
                    &data.elem_ty,
                    &elems,
                ))
            }
            EnumResolvedField::ExpandedVec(data) => {
                let binding = &data.binding;
                let elems = enum_elem_idents(pos, data.width);
                let iter = format_ident!("__mxv_f{}", pos);
                // A borrowed row's binding may be a `&&[T]`, which is not
                // `IntoIterator`; its slice is, whatever the container.
                let access = if borrowed_rows {
                    quote! { &(#binding)[..] }
                } else {
                    quote! { #binding }
                };
                Some(width_elems(
                    &access,
                    data.borrowed || borrowed_rows,
                    &data.elem_ty,
                    &iter,
                    &elems,
                ))
            }
            _ => None,
        })
        .collect();
    quote! { #(#lets)* }
}
// endregion

// region: generate_split_method

/// Error for an `Option<scalar>` field inside an enum variant (#1437).
///
/// Enum variant fields are stored as `Vec<Option<T>>` (absent for the other
/// variants), so `Option<T>` here would need `Vec<Option<Option<T>>>`. Point
/// at the bare scalar rather than letting the missing conversion surface later.
fn option_scalar_in_variant_error(ty: &syn::Type) -> syn::Error {
    syn::Error::new_spanned(
        ty,
        "DataFrameRow enum variant fields already become `Option<T>` columns \
         (absent for the other variants), so `Option<scalar>` is not supported here. \
         Use the bare scalar (`f64`, `String`, …) and express absence by omitting the \
         field from the variant, or `#[dataframe(as_list)]` for an opaque list-column.",
    )
}

/// Reject `u8` in every variant-field shape that reaches a column: a scalar or
/// `Option<u8>`, a fixed array, or a `width` / `expand` (`padded`) slice. Variant columns
/// are NA in rows of the other variants, and R raw vectors have no NA. A plain
/// `Vec<u8>` stays an opaque list-column and is accepted.
fn raw_variant_column_error(ty: &syn::Type, padded: bool) -> Option<syn::Error> {
    let raw = if option_payload(ty).is_some_and(is_raw_scalar_ty) {
        ty
    } else {
        match classify_field_type(ty).ok()? {
            FieldTypeKind::Scalar if is_raw_scalar_ty(ty) => ty,
            FieldTypeKind::FixedArray(elem, _) if is_raw_scalar_ty(elem) => elem,
            FieldTypeKind::VariableVec(elem)
            | FieldTypeKind::BoxedSlice(elem)
            | FieldTypeKind::BorrowedSlice(elem)
                if padded && is_raw_scalar_ty(elem) =>
            {
                elem
            }
            _ => return None,
        }
    };
    Some(raw_na_column_error(
        raw,
        "enum variant columns are NA in rows of the other variants",
        "Use `u16` or `i32` for an integer column; a plain `Vec<u8>` field stays a \
         list-column of raw vectors.",
    ))
}

/// Generate the split representation for an enum `DataFrameRow`: the hidden
/// The aligned and split fills both clone expanded elements, map entries
/// and nested rows. Only the aligned fill coerces conflicting scalar fields.
fn enum_borrow_bounds(
    variant_infos: &[VariantInfo],
    single_bound: impl Fn(&EnumSingleFieldData) -> Option<TokenStream>,
) -> Vec<(TokenStream, TokenStream)> {
    let clone_bound = quote! { ::core::clone::Clone };
    let mut borrow_bounds: Vec<(TokenStream, TokenStream)> = Vec::new();
    for vi in variant_infos {
        for erf in &vi.fields {
            match erf {
                EnumResolvedField::Single(data) => {
                    if let Some(bound) = single_bound(data) {
                        let ty = &data.ty;
                        borrow_bounds.push((quote! { #ty }, bound));
                    }
                }
                EnumResolvedField::ExpandedFixed(data) => {
                    let ty = &data.elem_ty;
                    borrow_bounds.push((quote! { #ty }, clone_bound.clone()));
                }
                EnumResolvedField::ExpandedVec(data) => {
                    let ty = &data.elem_ty;
                    borrow_bounds.push((quote! { #ty }, clone_bound.clone()));
                }
                EnumResolvedField::AutoExpandVec(data) => {
                    let ty = &data.elem_ty;
                    borrow_bounds.push((quote! { #ty }, clone_bound.clone()));
                }
                EnumResolvedField::Map(data) => {
                    let key_ty = &data.key_ty;
                    let val_ty = &data.val_ty;
                    borrow_bounds.push((quote! { #key_ty }, clone_bound.clone()));
                    borrow_bounds.push((quote! { #val_ty }, clone_bound.clone()));
                }
                EnumResolvedField::Struct(data) => {
                    let ty = &data.inner_ty;
                    borrow_bounds.push((quote! { #ty }, clone_bound.clone()));
                }
            }
        }
    }
    borrow_bounds
}

/// Unzip one traversal so a key and its value keep the same position.
fn map_pairs(binding: &syn::Ident, borrowed: bool) -> TokenStream {
    if borrowed {
        quote! {
            ::core::iter::Iterator::map(
                ::core::iter::IntoIterator::into_iter(#binding),
                |(__mx_key, __mx_val)| (
                    ::core::clone::Clone::clone(__mx_key),
                    ::core::clone::Clone::clone(__mx_val),
                ),
            )
        }
    } else {
        quote! { ::core::iter::IntoIterator::into_iter(#binding) }
    }
}

fn split_string(data: &EnumSingleFieldData) -> bool {
    !data.needs_into_list && !data.is_factor && super::is_string_ty(&data.ty)
}

/// `to_dataframe_split` associated method (body holder) plus the
/// `DataFrameRowSplit` bridge impl that surfaces the public
/// `rows.into_dataframe_split()` verb (`IntoDataFrameSplit`).
///
/// Returns a `DataFrameShape` whose partitions are rooted `BuiltDataFrame`s
/// (#1750): `Bare` for a single-variant enum, `PerVariantList` (one entry per
/// variant, named with the snake_case variant name) otherwise. Each partition
/// data.frame has only that variant's columns (non-optional types — no NA fill
/// from other variants).
fn generate_split_method(
    row_name: &syn::Ident,
    nan_columns: &super::NanColumns,
    variant_infos: &[VariantInfo],
    impl_generics: &syn::ImplGenerics<'_>,
    ty_generics: &syn::TypeGenerics<'_>,
    where_clause: Option<&syn::WhereClause>,
) -> TokenStream {
    let body = split_body(row_name, nan_columns, variant_infos, false);
    let borrowed_body = split_body(row_name, nan_columns, variant_infos, true);
    let bounds = enum_borrow_bounds(variant_infos, |data| {
        Some(if split_string(data) {
            quote! { ::miniextendr_api::dataframe::StringColumn }
        } else {
            quote! { ::core::clone::Clone }
        })
    });
    let borrow_where = conditional_where(where_clause, &bounds);

    quote! {
        impl #impl_generics #row_name #ty_generics #where_clause {
            // The documented split verb is `IntoDataFrameSplit::into_dataframe_split`
            // (via the `DataFrameRowSplit` bridge below); this inherent holds the
            // body and stays `pub` off the documented surface, mirroring the hidden
            // `to_dataframe(rows)` companion helper.
            #[doc(hidden)]
            pub fn to_dataframe_split(
                rows: ::std::vec::Vec<Self>,
            ) -> ::miniextendr_api::dataframe::DataFrameShape {
                #body
            }
        }

        // Orphan-rule bridge: `impl IntoDataFrameSplit for Vec<Row>` is illegal here
        // (`Row` is covered by `Vec<_>`), so implement the local-type bridge trait and
        // let `miniextendr_api`'s blanket impl surface `rows.into_dataframe_split()`.
        impl #impl_generics ::miniextendr_api::dataframe::DataFrameRowSplit
            for #row_name #ty_generics #where_clause
        {
            fn rows_into_dataframe_split(
                rows: ::std::vec::Vec<Self>,
            ) -> ::miniextendr_api::dataframe::DataFrameShape {
                Self::to_dataframe_split(rows)
            }
        }

        #[automatically_derived]
        #[allow(unused_lifetimes)]
        impl #impl_generics ::miniextendr_api::dataframe::DataFrameRowSplitBorrow
            for #row_name #ty_generics #borrow_where
        {
            fn rows_ref_into_dataframe_split(
                rows: &[Self],
            ) -> ::miniextendr_api::dataframe::DataFrameShape {
                #borrowed_body
            }
        }
    }
}

/// Push the cells bound by `expanded_elem_prelude` into their variant's columns.
fn split_element_pushes(snake: &str, base: &str, pos: usize, n: usize) -> Vec<TokenStream> {
    enum_elem_idents(pos, n)
        .iter()
        .enumerate()
        .map(|(i, elem)| {
            let buf = format_ident!("__s_{}_{}_{}", snake, base, i + 1);
            quote! { ::std::vec::Vec::push(&mut #buf, #elem); }
        })
        .collect()
}

/// Both fills use the same partition order, field assembly and GC roots.
fn split_body(
    row_name: &syn::Ident,
    nan_columns: &super::NanColumns,
    variant_infos: &[VariantInfo],
    borrowed: bool,
) -> TokenStream {
    // Per-variant buffer declarations
    let mut buf_decls: Vec<TokenStream> = Vec::new();
    // Per-variant match arms (push to buffers)
    let mut match_arms: Vec<TokenStream> = Vec::new();
    // Per-variant data.frame construction
    let mut df_constructions: Vec<TokenStream> = Vec::new();
    // Names of the constructed data.frame variables (for the outer list)
    let mut df_var_names: Vec<syn::Ident> = Vec::new();
    // Snake-case string names (for the outer list pairs)
    let mut snake_names: Vec<String> = Vec::new();

    for vi in variant_infos {
        let variant_name = &vi.name;
        let snake = naming::to_snake_case(&variant_name.to_string());
        snake_names.push(snake.clone());

        let df_var = format_ident!("__{}_df", snake);
        df_var_names.push(df_var.clone());

        // Determine if any field is AutoExpandVec or Struct (both require the dynamic pairs path
        // because column names are only known at runtime).
        let has_auto = vi.fields.iter().any(|f| {
            matches!(
                f,
                EnumResolvedField::AutoExpandVec(_) | EnumResolvedField::Struct(_)
            )
        });

        match vi.shape {
            // region: Unit variant
            VariantShape::Unit => {
                let count_var = format_ident!("__s_{}_count", snake);
                buf_decls.push(quote! {
                    let mut #count_var: usize = 0usize;
                });

                match_arms.push(quote! {
                    #row_name::#variant_name => {
                        #count_var += 1;
                    }
                });

                df_constructions.push(quote! {
                    let #df_var = ::miniextendr_api::list::List::from_raw_pairs_empty()
                    .set_class_str(&["data.frame"])
                    .set_row_names_int(#count_var);
                });
            }
            // endregion

            // region: Named or Tuple variants
            VariantShape::Named | VariantShape::Tuple => {
                // Declare per-field buffers
                for erf in &vi.fields {
                    match erf {
                        EnumResolvedField::Single(data) => {
                            let buf = format_ident!(
                                "__s_{}_{}",
                                snake,
                                crate::naming::unraw(&data.col_name)
                            );
                            let ty = if borrowed && split_string(data) {
                                quote! { &::core::primitive::str }
                            } else {
                                data.ty.to_token_stream()
                            };
                            // For needs_into_list fields this is the raw struct type; the
                            // list-column is built from it when the partition is assembled.
                            buf_decls.push(quote! {
                                let mut #buf: ::std::vec::Vec<#ty> = ::std::vec::Vec::new();
                            });
                        }
                        EnumResolvedField::ExpandedFixed(data) => {
                            for i in 1..=data.len {
                                let buf = format_ident!("__s_{}_{}_{}", snake, data.base_name, i);
                                let elem_ty = &data.elem_ty;
                                buf_decls.push(quote! {
                                    let mut #buf: ::std::vec::Vec<#elem_ty> = ::std::vec::Vec::new();
                                });
                            }
                        }
                        EnumResolvedField::ExpandedVec(data) => {
                            for i in 1..=data.width {
                                let buf = format_ident!("__s_{}_{}_{}", snake, data.base_name, i);
                                let elem_ty = &data.elem_ty;
                                buf_decls.push(quote! {
                                    let mut #buf: ::std::vec::Vec<::core::option::Option<#elem_ty>> = ::std::vec::Vec::new();
                                });
                            }
                        }
                        EnumResolvedField::AutoExpandVec(data) => {
                            let buf = format_ident!("__s_{}_{}", snake, data.base_name);
                            let container_ty = if borrowed {
                                let elem_ty = &data.elem_ty;
                                quote! { &[#elem_ty] }
                            } else {
                                data.container_ty.to_token_stream()
                            };
                            buf_decls.push(quote! {
                                let mut #buf: ::std::vec::Vec<#container_ty> = ::std::vec::Vec::new();
                            });
                        }
                        EnumResolvedField::Map(data) => {
                            let keys_buf = format_ident!("__s_{}_{}_keys", snake, data.base_name);
                            let vals_buf = format_ident!("__s_{}_{}_values", snake, data.base_name);
                            let key_ty = &data.key_ty;
                            let val_ty = &data.val_ty;
                            buf_decls.push(quote! {
                                let mut #keys_buf: ::std::vec::Vec<::std::vec::Vec<#key_ty>> = ::std::vec::Vec::new();
                                let mut #vals_buf: ::std::vec::Vec<::std::vec::Vec<#val_ty>> = ::std::vec::Vec::new();
                            });
                        }
                        // Struct field: buffer holds Vec<Inner> (no Option — split only sees
                        // rows of this variant, so every row has the field present).
                        EnumResolvedField::Struct(data) => {
                            let buf = format_ident!("__s_{}_{}", snake, data.base_name);
                            let inner_ty = &data.inner_ty;
                            buf_decls.push(quote! {
                                let mut #buf: ::std::vec::Vec<#inner_ty> = ::std::vec::Vec::new();
                            });
                        }
                    }
                }

                // Build destructure pattern and push statements
                let elem_prelude = expanded_elem_prelude(vi, borrowed);
                let push_stmts: Vec<TokenStream> = vi
                    .fields
                    .iter()
                    .enumerate()
                    .flat_map(|(pos, erf)| {
                        let binding = erf.binding();
                        match erf {
                            EnumResolvedField::Single(data) => {
                                let buf = format_ident!("__s_{}_{}", snake, crate::naming::unraw(&data.col_name));
                                let value = if !borrowed {
                                    quote! { #binding }
                                } else if split_string(data) {
                                    column_str(quote! { #binding })
                                } else {
                                    quote! { ::core::clone::Clone::clone(#binding) }
                                };
                                vec![quote! { ::std::vec::Vec::push(&mut #buf, #value); }]
                            }
                            EnumResolvedField::ExpandedFixed(data) => {
                                split_element_pushes(&snake, &data.base_name, pos, data.len)
                            }
                            EnumResolvedField::ExpandedVec(data) => {
                                split_element_pushes(&snake, &data.base_name, pos, data.width)
                            }
                            EnumResolvedField::AutoExpandVec(data) => {
                                let buf = format_ident!("__s_{}_{}", snake, data.base_name);
                                if borrowed {
                                    vec![quote! { ::std::vec::Vec::push(&mut #buf, &(#binding)[..]); }]
                                } else {
                                    vec![quote! { ::std::vec::Vec::push(&mut #buf, #binding); }]
                                }
                            }
                            EnumResolvedField::Map(data) => {
                                let keys_buf =
                                    format_ident!("__s_{}_{}_keys", snake, data.base_name);
                                let vals_buf =
                                    format_ident!("__s_{}_{}_values", snake, data.base_name);
                                let pairs = map_pairs(binding, borrowed);
                                vec![quote! {
                                    let (__mx_keys, __mx_vals) = ::core::iter::Iterator::unzip::<_, _, ::std::vec::Vec<_>, ::std::vec::Vec<_>>(#pairs);
                                    ::std::vec::Vec::push(&mut #keys_buf, __mx_keys);
                                    ::std::vec::Vec::push(&mut #vals_buf, __mx_vals);
                                }]
                            }
                            // Struct field: push binding directly (split only sees this variant's rows,
                            // so every row has the field — no Option needed).
                            EnumResolvedField::Struct(data) => {
                                let buf = format_ident!("__s_{}_{}", snake, data.base_name);
                                if borrowed {
                                    vec![quote! { ::std::vec::Vec::push(&mut #buf, ::core::clone::Clone::clone(#binding)); }]
                                } else {
                                    vec![quote! { ::std::vec::Vec::push(&mut #buf, #binding); }]
                                }
                            }
                        }
                    })
                    .collect();

                let arm = match vi.shape {
                    VariantShape::Named => {
                        let mut field_bindings: Vec<TokenStream> = vi
                            .fields
                            .iter()
                            .map(|erf| {
                                let rust_name = erf.rust_name();
                                let binding = erf.binding();
                                quote! { #rust_name: #binding }
                            })
                            .collect();
                        for skipped in &vi.skipped_fields {
                            field_bindings.push(quote! { #skipped: _ });
                        }
                        quote! {
                            #row_name::#variant_name { #(#field_bindings),* } => {
                                #elem_prelude
                                    #(#push_stmts)*
                            }
                        }
                    }
                    VariantShape::Tuple => {
                        let bindings: Vec<TokenStream> = vi
                            .fields
                            .iter()
                            .map(|erf| {
                                let binding = erf.binding();
                                quote! { #binding }
                            })
                            .collect();
                        quote! {
                            #row_name::#variant_name(#(#bindings),*) => {
                                #elem_prelude
                                    #(#push_stmts)*
                            }
                        }
                    }
                    VariantShape::Unit => unreachable!("handled above"),
                };
                match_arms.push(arm);

                // Construct the data.frame for this variant
                if has_auto {
                    // Dynamic path: build Vec<(String, SEXP)>
                    let pairs_var = format_ident!("__pairs_{}", snake);
                    let n_var = format_ident!("__n_{}", snake);

                    // Find the first non-dynamic field for the length expression, or first dynamic.
                    // "Dynamic" = AutoExpandVec or Struct (both use dynamic pairs path).
                    let len_expr: TokenStream = {
                        let first_non_dynamic = vi.fields.iter().find(|f| {
                            !matches!(
                                f,
                                EnumResolvedField::AutoExpandVec(_) | EnumResolvedField::Struct(_)
                            )
                        });
                        if let Some(f) = first_non_dynamic {
                            match f {
                                EnumResolvedField::Single(data) => {
                                    let buf = format_ident!(
                                        "__s_{}_{}",
                                        snake,
                                        crate::naming::unraw(&data.col_name)
                                    );
                                    quote! { #buf.len() }
                                }
                                EnumResolvedField::ExpandedFixed(data) => {
                                    let buf = format_ident!(
                                        "__s_{}_{}_{}",
                                        snake,
                                        data.base_name,
                                        1usize
                                    );
                                    quote! { #buf.len() }
                                }
                                EnumResolvedField::ExpandedVec(data) => {
                                    let buf = format_ident!(
                                        "__s_{}_{}_{}",
                                        snake,
                                        data.base_name,
                                        1usize
                                    );
                                    quote! { #buf.len() }
                                }
                                EnumResolvedField::AutoExpandVec(_)
                                | EnumResolvedField::Struct(_) => unreachable!(),
                                EnumResolvedField::Map(data) => {
                                    let keys_buf =
                                        format_ident!("__s_{}_{}_keys", snake, data.base_name);
                                    quote! { #keys_buf.len() }
                                }
                            }
                        } else {
                            // All fields are dynamic — use the first dynamic buf length
                            if let Some(first) = vi.fields.first() {
                                match first {
                                    EnumResolvedField::AutoExpandVec(data) => {
                                        let buf = format_ident!("__s_{}_{}", snake, data.base_name);
                                        quote! { #buf.len() }
                                    }
                                    EnumResolvedField::Struct(data) => {
                                        let buf = format_ident!("__s_{}_{}", snake, data.base_name);
                                        quote! { #buf.len() }
                                    }
                                    _ => quote! { 0usize },
                                }
                            } else {
                                quote! { 0usize }
                            }
                        }
                    };

                    // Static pair pushes — wrap each `into_sexp()` in
                    // `__scope.protect_raw` to keep prior column SEXPs rooted
                    // across subsequent allocations
                    // (reviews/2026-05-07-gctorture-audit.md).
                    let static_pushes: Vec<TokenStream> = vi
                        .fields
                        .iter()
                        .flat_map(|erf| match erf {
                            EnumResolvedField::Single(data) => {
                                let buf = format_ident!("__s_{}_{}", snake, crate::naming::unraw(&data.col_name));
                                let col_str = ident_name(&data.col_name);
                                let ty = &data.ty;
                                let buf = nan_columns.column(&col_str, ty, false, quote!{ #buf });
                                if data.needs_into_list {
                                    // Each cell's list goes straight into the rooted column.
                                    let into_list_column = list_column_fn(ty, false);
                                    vec![quote! {
                                        ::std::vec::Vec::push(&mut #pairs_var, (
                                            ::std::string::String::from(#col_str),
                                            __scope.protect_raw(#into_list_column(#buf)),
                                        ));
                                    }]
                                } else if data.is_factor {
                                    vec![quote_spanned! {ty.span()=>
                                        ::std::vec::Vec::push(&mut #pairs_var, (
                                            ::std::string::String::from(#col_str),
                                            __scope.protect_raw(::miniextendr_api::IntoR::into_sexp(
                                                ::miniextendr_api::factor::FactorVec::<#ty>::from(#buf)
                                            )),
                                        ));
                                    }]
                                } else {
                                    vec![quote! {
                                        ::std::vec::Vec::push(&mut #pairs_var, (
                                            ::std::string::String::from(#col_str),
                                            __scope.protect_raw(::miniextendr_api::IntoR::into_sexp(#buf)),
                                        ));
                                    }]
                                }
                            }
                            EnumResolvedField::ExpandedFixed(data) => (1..=data.len)
                                .map(|i| {
                                    let buf = format_ident!(
                                        "__s_{}_{}_{}", snake, data.base_name, i
                                    );
                                    let col_str = format!("{}_{}", data.base_name, i);
                                    let buf = nan_columns.column(&col_str, &data.elem_ty, false, quote!{ #buf });
                                    quote! {
                                        ::std::vec::Vec::push(&mut #pairs_var, (
                                            ::std::string::String::from(#col_str),
                                            __scope.protect_raw(::miniextendr_api::IntoR::into_sexp(#buf)),
                                        ));
                                    }
                                })
                                .collect(),
                            EnumResolvedField::ExpandedVec(data) => (1..=data.width)
                                .map(|i| {
                                    let buf = format_ident!(
                                        "__s_{}_{}_{}", snake, data.base_name, i
                                    );
                                    let col_str = format!("{}_{}", data.base_name, i);
                                    let buf = nan_columns.column(&col_str, &data.elem_ty, true, quote!{ #buf });
                                    quote! {
                                        ::std::vec::Vec::push(&mut #pairs_var, (
                                            ::std::string::String::from(#col_str),
                                            __scope.protect_raw(::miniextendr_api::IntoR::into_sexp(#buf)),
                                        ));
                                    }
                                })
                                .collect(),
                            EnumResolvedField::AutoExpandVec(data) => {
                                let buf = format_ident!("__s_{}_{}", snake, data.base_name);
                                let base_str = &data.base_name;
                                let elem_ty = &data.elem_ty;
                                let cell = nan_columns.column(base_str, elem_ty, true, quote!{ __acol });
                                let elems_iter =
                                    owned_elems_iter(&quote! { __row_vec }, borrowed || data.borrowed, elem_ty);
                                vec![quote! {
                                    {
                                        let __auto = #buf;
                                        let __mx_widths = ::core::iter::Iterator::map(<[_]>::iter(&__auto), |v| <[_]>::len(v));
                                        let __max = ::core::iter::Iterator::max(__mx_widths).unwrap_or(0);
                                        let mut __auto_cols: ::std::vec::Vec<::std::vec::Vec<::core::option::Option<#elem_ty>>> = ::core::iter::Iterator::collect(::core::iter::Iterator::map(0..__max, |_| ::std::vec::Vec::with_capacity(#n_var)));
                                        for __row_vec in __auto {
                                            let mut __elems = #elems_iter;
                                            for __acol in &mut __auto_cols {
                                                ::std::vec::Vec::push(__acol, ::core::iter::Iterator::next(&mut __elems));
                                            }
                                        }
                                        for (__ai, __acol) in ::core::iter::Iterator::enumerate(::core::iter::IntoIterator::into_iter(__auto_cols)) {
                                            ::std::vec::Vec::push(&mut #pairs_var, (
                                                ::std::format!("{}_{}", #base_str, __ai + 1),
                                                __scope.protect_raw(::miniextendr_api::IntoR::into_sexp(#cell)),
                                            ));
                                        }
                                    }
                                }]
                            }
                            EnumResolvedField::Map(data) => {
                                let keys_buf =
                                    format_ident!("__s_{}_{}_keys", snake, data.base_name);
                                let vals_buf =
                                    format_ident!("__s_{}_{}_values", snake, data.base_name);
                                let keys_str = format!("{}_keys", data.base_name);
                                let vals_str = format!("{}_values", data.base_name);
                                vec![
                                    quote! {
                                        ::std::vec::Vec::push(&mut #pairs_var, (
                                            ::std::string::String::from(#keys_str),
                                            __scope.protect_raw(::miniextendr_api::IntoR::into_sexp(#keys_buf)),
                                        ));
                                    },
                                    quote! {
                                        ::std::vec::Vec::push(&mut #pairs_var, (
                                            ::std::string::String::from(#vals_str),
                                            __scope.protect_raw(::miniextendr_api::IntoR::into_sexp(#vals_buf)),
                                        ));
                                    },
                                ]
                            }
                            // Struct field: call Inner::to_dataframe(buf), extract columns,
                            // push with prefixed names. In the split path, all rows belong to
                            // this variant so no scatter is needed.
                            EnumResolvedField::Struct(data) => {
                                let buf = format_ident!("__s_{}_{}", snake, data.base_name);
                                let name = super::nested_column_name(&data.base_name, data.bare);
                                let inner_ty = &data.inner_ty;
                                vec![quote! {
                                    {
                                        let __inner_df = <#inner_ty>::to_dataframe(#buf);
                                        // The inner column list is rooted in __scope, which keeps
                                        // its columns alive until this partition owns them.
                                        let __inner_cols = ::miniextendr_api::convert::ColumnSource::into_named_columns(
                                            __inner_df,
                                            &__scope,
                                        );
                                        for (__inner_col_name, __inner_col_sexp) in __inner_cols {
                                            let __prefixed = #name;
                                            ::std::vec::Vec::push(&mut #pairs_var, (__prefixed, __inner_col_sexp));
                                        }
                                    }
                                }]
                            }
                        })
                        .collect();

                    df_constructions.push(quote! {
                        let #n_var = #len_expr;
                        // SAFETY: split-method runs on the R main thread. The scope
                        // roots this partition's columns until `from_raw_pairs` owns
                        // them; the multi-variant body roots the finished partition.
                        let #df_var = unsafe {
                            let __scope = ::miniextendr_api::gc_protect::ProtectScope::new();
                            let mut #pairs_var: ::std::vec::Vec<(::std::string::String, ::miniextendr_api::SEXP)> = ::std::vec::Vec::new();
                            #(#static_pushes)*
                            ::miniextendr_api::list::List::from_raw_pairs(#pairs_var)
                                .set_class_str(&["data.frame"])
                                .set_row_names_int(#n_var)
                        };
                    });
                } else {
                    // Static path: vec![...] of (&str, SEXP) pairs
                    let n_var = format_ident!("__n_{}", snake);

                    // Length expression: first field's buffer length
                    let len_expr: TokenStream = if let Some(erf) = vi.fields.first() {
                        match erf {
                            EnumResolvedField::Single(data) => {
                                let buf = format_ident!(
                                    "__s_{}_{}",
                                    snake,
                                    crate::naming::unraw(&data.col_name)
                                );
                                quote! { #buf.len() }
                            }
                            EnumResolvedField::ExpandedFixed(data) => {
                                let buf =
                                    format_ident!("__s_{}_{}_{}", snake, data.base_name, 1usize);
                                quote! { #buf.len() }
                            }
                            EnumResolvedField::ExpandedVec(data) => {
                                let buf =
                                    format_ident!("__s_{}_{}_{}", snake, data.base_name, 1usize);
                                quote! { #buf.len() }
                            }
                            // AutoExpandVec and Struct both trigger has_auto = true, so these
                            // branches are unreachable in the non-auto static path.
                            EnumResolvedField::AutoExpandVec(_) | EnumResolvedField::Struct(_) => {
                                unreachable!()
                            }
                            EnumResolvedField::Map(data) => {
                                let keys_buf =
                                    format_ident!("__s_{}_{}_keys", snake, data.base_name);
                                quote! { #keys_buf.len() }
                            }
                        }
                    } else {
                        // No fields (unexpected for Named/Tuple, but handle it)
                        quote! { 0usize }
                    };

                    // Collect pairs — each `into_sexp()` is rooted via
                    // `__scope.protect_raw` so prior columns survive the
                    // next column's allocation
                    // (reviews/2026-05-07-gctorture-audit.md).
                    let pairs: Vec<TokenStream> = vi
                        .fields
                        .iter()
                        .flat_map(|erf| match erf {
                            EnumResolvedField::Single(data) => {
                                let buf = format_ident!("__s_{}_{}", snake, crate::naming::unraw(&data.col_name));
                                let col_str = ident_name(&data.col_name);
                                let ty = &data.ty;
                                let buf = nan_columns.column(&col_str, ty, false, quote!{ #buf });
                                if data.needs_into_list {
                                    // Convert Vec<T> → list-column at split time; each cell's
                                    // list goes straight into the rooted column.
                                    let into_list_column = list_column_fn(ty, false);
                                    vec![quote! {
                                        (#col_str, __scope.protect_raw(#into_list_column(#buf)))
                                    }]
                                } else if data.is_factor {
                                    vec![quote_spanned! {ty.span()=>
                                        (#col_str, __scope.protect_raw(::miniextendr_api::IntoR::into_sexp(
                                            ::miniextendr_api::factor::FactorVec::<#ty>::from(#buf)
                                        )))
                                    }]
                                } else {
                                    vec![quote! {
                                        (#col_str, __scope.protect_raw(::miniextendr_api::IntoR::into_sexp(#buf)))
                                    }]
                                }
                            }
                            EnumResolvedField::ExpandedFixed(data) => (1..=data.len)
                                .map(|i| {
                                    let buf =
                                        format_ident!("__s_{}_{}_{}", snake, data.base_name, i);
                                    let col_str = format!("{}_{}", data.base_name, i);
                                    let buf = nan_columns.column(&col_str, &data.elem_ty, false, quote!{ #buf });
                                    quote! {
                                        (#col_str, __scope.protect_raw(::miniextendr_api::IntoR::into_sexp(#buf)))
                                    }
                                })
                                .collect(),
                            EnumResolvedField::ExpandedVec(data) => (1..=data.width)
                                .map(|i| {
                                    let buf =
                                        format_ident!("__s_{}_{}_{}", snake, data.base_name, i);
                                    let col_str = format!("{}_{}", data.base_name, i);
                                    let buf = nan_columns.column(&col_str, &data.elem_ty, true, quote!{ #buf });
                                    quote! {
                                        (#col_str, __scope.protect_raw(::miniextendr_api::IntoR::into_sexp(#buf)))
                                    }
                                })
                                .collect(),
                            // AutoExpandVec and Struct both trigger has_auto = true.
                            EnumResolvedField::AutoExpandVec(_) | EnumResolvedField::Struct(_) => unreachable!(),
                            EnumResolvedField::Map(data) => {
                                let keys_buf =
                                    format_ident!("__s_{}_{}_keys", snake, data.base_name);
                                let vals_buf =
                                    format_ident!("__s_{}_{}_values", snake, data.base_name);
                                let keys_str = format!("{}_keys", data.base_name);
                                let vals_str = format!("{}_values", data.base_name);
                                vec![
                                    quote! {
                                        (#keys_str, __scope.protect_raw(::miniextendr_api::IntoR::into_sexp(#keys_buf)))
                                    },
                                    quote! {
                                        (#vals_str, __scope.protect_raw(::miniextendr_api::IntoR::into_sexp(#vals_buf)))
                                    },
                                ]
                            }
                        })
                        .collect();

                    df_constructions.push(quote! {
                        let #n_var = #len_expr;
                        // SAFETY: see has_auto branch.
                        let #df_var = unsafe {
                            let __scope = ::miniextendr_api::gc_protect::ProtectScope::new();
                            ::miniextendr_api::list::List::from_raw_pairs(::std::vec![
                                #(#pairs),*
                            ])
                            .set_class_str(&["data.frame"])
                            .set_row_names_int(#n_var)
                        };
                    });
                }
            } // endregion
        }
    }

    // Root every partition as an owned `BuiltDataFrame` the moment it is built:
    // later partitions allocate, and an unrooted earlier one would be reaped
    // before the result owns it (#1748). The handles also keep the partitions
    // rooted after `to_dataframe_split` returns, so the caller may hold the
    // result across allocations before converting it (#1750). Nothing allocates
    // between a partition's construction (its own `ProtectScope` has closed)
    // and `adopt_sexp`'s `R_PreserveObject`.
    let rooted_constructions: Vec<TokenStream> = df_constructions
        .iter()
        .zip(df_var_names.iter())
        .map(|(construction, var)| {
            quote! {
                #construction
                // SAFETY: R main thread; `#var` is a freshly built data.frame
                // and nothing allocates before it is rooted.
                let #var = unsafe {
                    ::miniextendr_api::dataframe::BuiltDataFrame::adopt_sexp(
                        ::miniextendr_api::IntoR::into_sexp(#var),
                    )
                };
            }
        })
        .collect();

    let shape = if variant_infos.len() == 1 {
        // Single variant: the data.frame itself.
        let df_var = &df_var_names[0];
        quote! {
            ::miniextendr_api::dataframe::DataFrameShape::Bare(#df_var)
        }
    } else {
        // Multiple variants: one named partition per declared variant.
        let outer_pairs: Vec<TokenStream> = snake_names
            .iter()
            .zip(df_var_names.iter())
            .map(|(name, var)| quote! { (::std::string::String::from(#name), #var) })
            .collect();
        quote! {
            ::miniextendr_api::dataframe::DataFrameShape::PerVariantList(::std::vec![
                #(#outer_pairs),*
            ])
        }
    };

    quote! {
        #(#buf_decls)*
        for __row in rows {
            match __row {
                #(#match_arms)*
            }
        }
        #(#rooted_constructions)*
        #shape
    }
}
// endregion

// region: enum reader (#807)

/// Check whether an enum field is reader-capable.
///
/// Mirrors `field_reader_capable` from `dataframe_derive.rs` but for `EnumResolvedField`.
/// Key differences vs the struct path:
/// - `Single` enum fields are always `Vec<Option<ty>>` (even non-factor) because the
///   writer wraps every cell in `Option`; so we only need `is_reader_scalar_ty`
///   (which accepts both bare scalars and `Option<scalar>`).
/// - `is_factor` Single fields are reader-capable iff the inner type satisfies
///   `UnitEnumFactor` — guaranteed by the derive for unit-only enums.
/// - `Map` fields are reader-capable iff both `K` and `V` are bare scalar element
///   types: the reader regroups the `<base>_keys` / `<base>_values` list-columns
///   (each row a `Vec<K>` / `Vec<V>`) back into the map via `Vec<elem>: TryFromSexp`.
///   `Option`-wrapped key/value element types are excluded (the writer emits them,
///   but the reader path is restricted to the round-trippable bare-scalar set).
fn enum_field_reader_capable(erf: &EnumResolvedField) -> bool {
    match erf {
        EnumResolvedField::Single(data) => {
            !data.needs_into_list
                && (data.datetime
                    || data.is_factor
                    || is_reader_scalar_ty(&data.ty)
                    || datetime_column_ty(&data.ty).is_some())
        }
        EnumResolvedField::ExpandedFixed(data) => {
            !data.borrowed && is_reader_scalar_ty(&data.elem_ty)
        }
        EnumResolvedField::ExpandedVec(data) => {
            !data.borrowed && is_bare_reader_scalar_ty(&data.elem_ty)
        }
        EnumResolvedField::AutoExpandVec(data) => {
            !data.borrowed && is_bare_reader_scalar_ty(&data.elem_ty)
        }
        EnumResolvedField::Map(data) => {
            is_bare_reader_scalar_ty(&data.key_ty) && is_bare_reader_scalar_ty(&data.val_ty)
        }
        EnumResolvedField::Struct(_) => true, // routes through inner DataFrameRowConvert
    }
}

/// The value of field `erf` in row `__i` of variant `variant_name_str`, read
/// from the reader's extracted columns. With `take`, each cell is moved out of
/// its column: the sequential reader owns the columns and visits each row once.
/// Without it, the cell is cloned: the parallel reader shares the columns
/// across threads, and reads only scalar columns, which are all `Clone`.
fn enum_reader_field_value(
    erf: &EnumResolvedField,
    variant_name_str: &str,
    take: bool,
    col_types: &HashMap<String, syn::Type>,
) -> TokenStream {
    let cell = |col_var: &syn::Ident| {
        if take {
            quote! { ::core::option::Option::take(&mut #col_var[__i]) }
        } else {
            quote! { ::core::clone::Clone::clone(&#col_var[__i]) }
        }
    };
    let required = |col_var: &syn::Ident, what: &str, col_name_str: &str| {
        let cell = cell(col_var);
        let msg = format!("variant `{{}}` row {{}}: {what} `{{}}` is NA but field is required");
        quote! {
            #cell.ok_or_else(|| ::std::format!(#msg, #variant_name_str, __i, #col_name_str))?
        }
    };
    match erf {
        EnumResolvedField::Single(data) => {
            let col_var = format_ident!("__col_{}", crate::naming::unraw(&data.col_name));
            let what = if data.is_factor {
                "factor column"
            } else {
                "column"
            };
            let col_name = ident_name(&data.col_name);
            let value = required(&col_var, what, &col_name);
            let (field_ty, col_ty) = (&data.ty, &col_types[&col_name]);
            quote_spanned! {field_ty.span()=>
                <#field_ty as ::miniextendr_api::dataframe::SameColumn<#col_ty>>::from_column(#value)
            }
        }
        EnumResolvedField::ExpandedFixed(data) => {
            let elem_ty = &data.elem_ty;
            let len = data.len;
            let slots: Vec<TokenStream> = (1..=data.len)
                .map(|k| {
                    let col_var = format_ident!("__col_{}_{}", data.base_name, k);
                    let col_name = format!("{}_{}", data.base_name, k);
                    let value = required(&col_var, "column", &col_name);
                    let col_ty = &col_types[&col_name];
                    quote_spanned! {elem_ty.span()=>
                        <#elem_ty as ::miniextendr_api::dataframe::SameColumn<#col_ty>>::from_column(#value)
                    }
                })
                .collect();
            quote! { { let __arr: [#elem_ty; #len] = [ #(#slots),* ]; __arr } }
        }
        EnumResolvedField::ExpandedVec(data) => {
            let elem_ty = &data.elem_ty;
            let slots: Vec<TokenStream> = (1..=data.width)
                .map(|k| {
                    let value = cell(&format_ident!("__col_{}_{}", data.base_name, k));
                    let col_ty = &col_types[&format!("{}_{}", data.base_name, k)];
                    quote_spanned! {elem_ty.span()=>
                        ::core::option::Option::map(#value, <#elem_ty as ::miniextendr_api::dataframe::SameColumn<#col_ty>>::from_column)
                    }
                })
                .collect();
            quote! {{
                let __mx_cells = ::core::iter::Iterator::flatten(::core::iter::IntoIterator::into_iter([ #(#slots),* ]));
                let __mx_values: ::std::vec::Vec<#elem_ty> = ::core::iter::Iterator::collect(__mx_cells);
                ::core::convert::Into::into(__mx_values)
            }}
        }
        EnumResolvedField::AutoExpandVec(data) => {
            let elem_ty = &data.elem_ty;
            let cols_var = format_ident!("__aev_{}", data.base_name.replace('-', "_"));
            let cells = if take {
                quote! {
                    ::core::iter::Iterator::filter_map(<[_]>::iter_mut(&mut #cols_var), |__c| {
                        ::core::option::Option::take(&mut __c[__i])
                    })
                }
            } else {
                quote! {
                    ::core::iter::Iterator::filter_map(<[_]>::iter(&#cols_var), |__c| {
                        ::core::clone::Clone::clone(&__c[__i])
                    })
                }
            };
            let col_ty = &col_types[&data.base_name];
            // Only the `SameColumn` step takes the element's span: the
            // `.into()` to the field's container stays the derive's, so Clippy
            // doesn't read it as the user's (`useless_conversion` on a `Vec`).
            let elems = quote_spanned! {elem_ty.span()=>
                ::core::iter::Iterator::map(#cells, <#elem_ty as ::miniextendr_api::dataframe::SameColumn<#col_ty>>::from_column)
            };
            quote! { ::core::convert::Into::into(::core::iter::Iterator::collect::<::std::vec::Vec<#elem_ty>>(#elems)) }
        }
        EnumResolvedField::Map(data) => {
            let keys_var = format_ident!("__mapcol_{}_keys", data.base_name.replace('-', "_"));
            let vals_var = format_ident!("__mapcol_{}_values", data.base_name.replace('-', "_"));
            let base = &data.base_name;
            let map_ty = &data.map_ty;
            let (key_ty, val_ty) = (&data.key_ty, &data.val_ty);
            let keys = required(&keys_var, "map column", base);
            let vals = required(&vals_var, "map column", base);
            let keys_col = &col_types[&format!("{base}_keys")];
            let vals_col = &col_types[&format!("{base}_values")];
            let keys = quote_spanned! {key_ty.span()=>
                <::std::vec::Vec<#key_ty> as ::miniextendr_api::dataframe::SameColumn<#keys_col>>::from_column(#keys)
            };
            let vals = quote_spanned! {val_ty.span()=>
                <::std::vec::Vec<#val_ty> as ::miniextendr_api::dataframe::SameColumn<#vals_col>>::from_column(#vals)
            };
            quote! {
                {
                    let __keys = #keys;
                    let __vals = #vals;
                    if __keys.len() != __vals.len() {
                        return ::core::result::Result::Err(::std::format!(
                            "variant `{}` row {}: map column `{}` has {} keys but {} values",
                            #variant_name_str, __i, #base, __keys.len(), __vals.len()
                        ));
                    }
                    ::core::iter::Iterator::collect::<#map_ty>(::core::iter::zip(__keys, __vals))
                }
            }
        }
        EnumResolvedField::Struct(data) => {
            let vec_var = format_ident!("__sf_{}", data.base_name.replace('-', "_"));
            let base = &data.base_name;
            let cell = cell(&vec_var);
            let (field_ty, col_ty) = (&data.inner_ty, &col_types[base]);
            quote_spanned! {field_ty.span()=>
                <#field_ty as ::miniextendr_api::dataframe::SameColumn<#col_ty>>::from_column(#cell.ok_or_else(|| ::std::format!(
                    "variant `{}` row {}: struct field `{}` is absent for this variant",
                    #variant_name_str, __i, #base
                ))?)
            }
        }
    }
}

/// Build the `try_from_dataframe` / `try_from_dataframe_par` methods for a tagged enum.
///
/// Returns `None` if the enum is not reader-capable (tagless, has skipped fields,
/// has `conflicts = "string"`, or has a field type that can't be read back from R).
/// When `None`, the enum keeps the `DataFrameRowConvert` trait default (`rows_from_dataframe
/// → None`), which surfaces as a clear `DataFrameError::Conversion` at runtime.
#[allow(clippy::too_many_arguments)]
fn build_enum_reader(
    row_name: &syn::Ident,
    variant_infos: &[VariantInfo],
    columns: &[ResolvedColumn],
    attrs: &DataFrameAttrs,
    _impl_generics: &syn::ImplGenerics<'_>,
    _ty_generics: &syn::TypeGenerics<'_>,
    _where_clause: Option<&syn::WhereClause>,
) -> Option<TokenStream> {
    // Gate 1: must have a tag column.
    let tag_col_name = attrs.tag.as_deref()?;

    // Gate 2: no skipped fields.
    if variant_infos.iter().any(|vi| !vi.skipped_fields.is_empty()) {
        return None;
    }

    // Gate 3: no string coercion.
    if attrs.conflicts.is_some() {
        return None;
    }

    // Gate 4: every field across all variants must be reader-capable.
    if !variant_infos
        .iter()
        .all(|vi| vi.fields.iter().all(enum_field_reader_capable))
    {
        return None;
    }

    // Struct-flatten and factor columns hold user types, which need not be
    // `Clone`: the parallel reader, which clones cells, delegates to the
    // sequential one, which moves them, for these shapes.
    let par_delegates = variant_infos.iter().any(|vi| {
        vi.fields.iter().any(|f| {
            matches!(f, EnumResolvedField::Struct(_))
                || matches!(f, EnumResolvedField::Single(d) if d.is_factor)
        })
    });

    // Auto-expand columns are discovered at runtime in the generated code — no prelude needed.

    // region: column extraction prelude (R-thread, all SEXP access up front)
    // Pull each schema column as Vec<Option<elem>> (every enum column is Option-wrapped
    // because absent variants push None).
    let mut extracts: Vec<TokenStream> = Vec::new();

    // Tag column: pull as Vec<String>.
    let tag_var = format_ident!("__tag");
    extracts.push(quote! {
        let #tag_var: ::std::vec::Vec<::std::string::String> = {
            let __tag_sexp = __view.column_raw(#tag_col_name).ok_or_else(|| {
                ::std::format!("tag column `{}` is missing from the data.frame", #tag_col_name)
            })?;
            <::std::vec::Vec<::std::string::String> as ::miniextendr_api::from_r::TryFromSexp>::try_from_sexp(__tag_sexp)
                .map_err(|e| ::std::format!(
                    "tag column `{}` could not be read as strings: {}",
                    #tag_col_name, e
                ))?
        };
        if #tag_var.len() != __nrow {
            return ::core::result::Result::Err(::std::format!(
                "tag column `{}` has length {} but data.frame has {} rows",
                #tag_col_name, #tag_var.len(), __nrow
            ));
        }
    });

    // For each static schema column, pull as Vec<Option<ty>>.
    // Collect which column names are Struct fields to handle densify separately.
    let mut struct_col_names: std::collections::HashSet<String> = std::collections::HashSet::new();
    for vi in variant_infos {
        for erf in &vi.fields {
            if let EnumResolvedField::Struct(data) = erf {
                struct_col_names.insert(data.base_name.clone());
            }
        }
    }

    // Collect Map column names (`<base>_keys` / `<base>_values`). These are registered
    // in `columns` as `Vec<K>` / `Vec<V>` but have no `Vec<Option<Vec<_>>>: TryFromSexp`
    // impl, so the generic loop below skips them; bespoke list-column extraction follows.
    let mut map_col_names: std::collections::HashSet<String> = std::collections::HashSet::new();
    for vi in variant_infos {
        for erf in &vi.fields {
            if let EnumResolvedField::Map(data) = erf {
                map_col_names.insert(format!("{}_keys", data.base_name));
                map_col_names.insert(format!("{}_values", data.base_name));
            }
        }
    }

    for col in columns {
        let col_name_str = ident_name(&col.col_name);
        let col_var = format_ident!("__col_{}", crate::naming::unraw(&col.col_name));
        let ty = &col.ty;

        // Skip Struct columns — they are handled separately via sub-frame densify.
        if struct_col_names.contains(&col_name_str) {
            continue;
        }
        // Skip Map columns — handled separately via the list-column regroup below.
        if map_col_names.contains(&col_name_str) {
            continue;
        }

        if col.kind == ColumnKind::Factor {
            // as_factor column: use unit_factor_option_vec_from_sexp.
            extracts.push(quote! {
                let mut #col_var: ::std::vec::Vec<::core::option::Option<#ty>> = {
                    let __col_sexp = __view.column_raw(#col_name_str).ok_or_else(|| {
                        ::std::format!("column `{}` is missing from the data.frame", #col_name_str)
                    })?;
                    ::miniextendr_api::factor::unit_factor_option_vec_from_sexp::<#ty>(__col_sexp)
                        .map_err(|e| ::std::format!(
                            "factor column `{}` could not be read: {}",
                            #col_name_str, e
                        ))?
                };
                if #col_var.len() != __nrow {
                    return ::core::result::Result::Err(::std::format!(
                        "column `{}` has length {} but data.frame has {} rows",
                        #col_name_str, #col_var.len(), __nrow
                    ));
                }
            });
        } else {
            // Regular column: pull as Vec<Option<ty>> via TryFromSexp.
            let opt_ty: syn::Type = syn::parse_quote!(::core::option::Option<#ty>);
            extracts.push(quote! {
                let mut #col_var: ::std::vec::Vec<#opt_ty> = {
                    let __col_sexp = __view.column_raw(#col_name_str).ok_or_else(|| {
                        ::std::format!("column `{}` is missing from the data.frame", #col_name_str)
                    })?;
                    <::std::vec::Vec<#opt_ty> as ::miniextendr_api::from_r::TryFromSexp>::try_from_sexp(__col_sexp)
                        .map_err(|e| ::std::format!(
                            "column `{}` could not be converted to the expected type: {}",
                            #col_name_str, e
                        ))?
                };
                if #col_var.len() != __nrow {
                    return ::core::result::Result::Err(::std::format!(
                        "column `{}` has length {} but data.frame has {} rows",
                        #col_name_str, #col_var.len(), __nrow
                    ));
                }
            });
        }
    }

    // For each auto-expand field, discover columns at runtime.
    // We collect the set of unique auto-expand base names across all variants.
    let mut auto_expand_base_names: Vec<(String, syn::Type)> = Vec::new();
    let mut seen_auto: std::collections::HashSet<String> = std::collections::HashSet::new();
    for vi in variant_infos {
        for erf in &vi.fields {
            if let EnumResolvedField::AutoExpandVec(data) = erf
                && seen_auto.insert(data.base_name.clone())
            {
                auto_expand_base_names.push((data.base_name.clone(), data.elem_ty.clone()));
            }
        }
    }

    // The type each column holds, as its first variant spells it; every field
    // reads its value through `SameColumn`, the bound the fills check (#2141).
    // An auto-expand field's entry is its element type.
    let mut col_types: HashMap<String, syn::Type> = columns
        .iter()
        .map(|c| (ident_name(&c.col_name), c.ty.clone()))
        .collect();
    for (base_name, elem_ty) in &auto_expand_base_names {
        col_types
            .entry(base_name.clone())
            .or_insert_with(|| elem_ty.clone());
    }

    for (base_name, elem_ty) in &auto_expand_base_names {
        let cols_var = format_ident!("__aev_{}", base_name.replace('-', "_"));
        let opt_elem_ty: syn::Type = syn::parse_quote!(::core::option::Option<#elem_ty>);
        extracts.push(quote! {
            let mut #cols_var: ::std::vec::Vec<::std::vec::Vec<#opt_elem_ty>> = {
                let mut __cols: ::std::vec::Vec<::std::vec::Vec<#opt_elem_ty>> = ::std::vec::Vec::new();
                let mut __k: usize = 1;
                loop {
                    let __cn = ::std::format!("{}_{}", #base_name, __k);
                    match __view.column_raw(&__cn) {
                        ::core::option::Option::Some(__s) => {
                            let __c: ::std::vec::Vec<#opt_elem_ty> =
                                <::std::vec::Vec<#opt_elem_ty> as ::miniextendr_api::from_r::TryFromSexp>::try_from_sexp(__s)
                                    .map_err(|e| ::std::format!(
                                        "column `{}` could not be converted: {}",
                                        __cn, e
                                    ))?;
                            if __c.len() != __nrow {
                                return ::core::result::Result::Err(::std::format!(
                                    "column `{}` has length {} but data.frame has {} rows",
                                    __cn, __c.len(), __nrow
                                ));
                            }
                            ::std::vec::Vec::push(&mut __cols, __c);
                            __k += 1;
                        }
                        ::core::option::Option::None => break,
                    }
                }
                __cols
            };
        });
    }

    // For each Struct field, build a densified sub-Vec<Option<Inner>>.
    // Approach: for each struct field base_name, collect the present_in indices from
    // the variant_infos, build a presence mask, select+strip_prefix the sub-frame,
    // densify it via select_rows, recurse via DataFrameRowConvert, scatter to
    // Vec<Option<Inner>> of length __nrow.
    let mut seen_struct: std::collections::HashSet<String> = std::collections::HashSet::new();
    for vi in variant_infos {
        for erf in &vi.fields {
            if let EnumResolvedField::Struct(data) = erf
                && seen_struct.insert(data.base_name.clone())
            {
                let inner_ty = &data.inner_ty;
                let base = &data.base_name;
                let (prefix_lit, belongs, strip) = super::nested_reader(base, inner_ty, data.bare);
                let vec_var = format_ident!("__sf_{}", data.base_name.replace('-', "_"));

                // Collect the variant names that contribute this field (for the mask).
                let contributing_variant_names: Vec<String> = variant_infos
                    .iter()
                    .filter(|vi2| {
                        vi2.fields.iter().any(
                            |f| matches!(f, EnumResolvedField::Struct(d) if d.base_name == *base),
                        )
                    })
                    .map(|vi2| vi2.name.to_string())
                    .collect();

                extracts.push(quote! {
                    let mut #vec_var: ::std::vec::Vec<::core::option::Option<#inner_ty>> = {
                        // Build presence mask: row i is present iff its tag is one of the
                        // variants that contribute this Struct field.
                        let __contributing: &[&str] = &[#(#contributing_variant_names),*];
                        let __present_indices: ::std::vec::Vec<usize> = ::core::iter::Iterator::collect(::core::iter::Iterator::filter(
                            0..__nrow, |&__i| __contributing.contains(&__tag[__i].as_str()),
                        ));

                        let __inner_result: ::std::vec::Vec<#inner_ty> = if __present_indices.is_empty() {
                            ::std::vec::Vec::new()
                        } else {
                            // Select the prefixed columns into a sub-frame, strip prefix,
                            // densify to present rows only, then recurse via inner reader.
                            let __prefix: &str = #prefix_lit;
                            let __names = match __view.names() {
                                ::core::result::Result::Ok(__n) => __n,
                                ::core::result::Result::Err(__e) => {
                                    return ::core::result::Result::Err(::std::format!(
                                        "struct column `{}`: the data.frame's column names: {}",
                                        #base, __e
                                    ));
                                }
                            };
                            let __sel: ::std::vec::Vec<&str> = ::core::iter::Iterator::collect(::core::iter::Iterator::filter_map(
                                <[_]>::iter(&__names), |__n| (#belongs).then_some(__n.as_str()),
                            ));
                            if __sel.is_empty() && !__prefix.is_empty() {
                                return ::core::result::Result::Err(::std::format!(
                                    "struct column `{}`: no columns with prefix `{}` found",
                                    #base, __prefix
                                ));
                            }
                            // Each edit returns an owned, GC-rooted `BuiltDataFrame`
                            // (#1247): `select` roots the sub-frame, `strip_prefix`
                            // (inherent forward) carries the handle through its
                            // CHARSXP allocations, and `select_rows` roots the
                            // densified frame before the borrowed handle's root
                            // releases — every intermediate frame is rooted across
                            // the next step's allocations and the recursive read.
                            let __sub_dense = __view
                                .select(&__sel)
                                #strip
                                .select_rows(&__present_indices);
                            let __out = match <#inner_ty as ::miniextendr_api::dataframe::DataFrameRowConvert>::rows_from_dataframe(*__sub_dense) {
                                ::core::option::Option::Some(::core::result::Result::Ok(__v)) => __v,
                                ::core::option::Option::Some(::core::result::Result::Err(__e)) => {
                                    return ::core::result::Result::Err(::std::format!(
                                        "struct column `{}`: {}", #base, __e
                                    ));
                                }
                                ::core::option::Option::None => {
                                    return ::core::result::Result::Err(::std::format!(
                                        "struct column `{}`: nested type has no data.frame reader", #base
                                    ));
                                }
                            };
                            __out
                        };

                        // Scatter dense Vec<Inner> back to Vec<Option<Inner>> of length __nrow.
                        let mut __result: ::std::vec::Vec<::core::option::Option<#inner_ty>> =
                            ::core::iter::Iterator::collect(::core::iter::Iterator::map(0..__nrow, |_| ::core::option::Option::None));
                        let mut __dense_iter = ::core::iter::IntoIterator::into_iter(__inner_result);
                        for &__i in &__present_indices {
                            __result[__i] = ::core::option::Option::Some(
                                ::core::iter::Iterator::next(&mut __dense_iter).expect("dense iter must match present count")
                            );
                        }
                        __result
                    };
                });
            }
        }
    }

    // For each Map field, read the parallel `<base>_keys` / `<base>_values`
    // list-columns back into `Vec<Option<Vec<K>>>` / `Vec<Option<Vec<V>>>`. The
    // writer emits these via `Vec<Option<Vec<_>>>: IntoR` (a VECSXP where absent-
    // variant rows are NULL and present rows are typed vectors), so the reader
    // walks the VECSXP: NULL → `None`, typed vector → `Some(Vec<elem>)`. The
    // per-row dispatch zips `keys[i]` and `values[i]` back into the map type.
    let emit_map_col_extract = |col_var: &syn::Ident, col_name: &str, elem_ty: &syn::Type| {
        quote! {
            let mut #col_var: ::std::vec::Vec<::core::option::Option<::std::vec::Vec<#elem_ty>>> = {
                let __col_sexp = __view.column_raw(#col_name).ok_or_else(|| {
                    ::std::format!("column `{}` is missing from the data.frame", #col_name)
                })?;
                // VECSXP list-column: NULL → None, typed vector → Some(Vec<elem>).
                // `SexpExt::is_list` via UFCS (avoids the `List::is_list` pair-list bug).
                if <::miniextendr_api::SEXP as ::miniextendr_api::SexpExt>::is_list(&__col_sexp) {
                    let __list = unsafe {
                        ::miniextendr_api::list::List::from_raw(__col_sexp)
                    };
                    let __len = __list.len();
                    let mut __v: ::std::vec::Vec<::core::option::Option<::std::vec::Vec<#elem_ty>>> =
                        ::std::vec::Vec::with_capacity(__len as usize);
                    for __j in 0..__len {
                        // in-bounds by construction (0..len)
                        let __elt = __list.get(__j).unwrap();
                        if __elt == ::miniextendr_api::SEXP::nil() {
                            ::std::vec::Vec::push(&mut __v, ::core::option::Option::None);
                        } else {
                            let __inner: ::std::vec::Vec<#elem_ty> =
                                <::std::vec::Vec<#elem_ty> as ::miniextendr_api::from_r::TryFromSexp>::try_from_sexp(__elt)
                                    .map_err(|e| ::std::format!(
                                        "column `{}` element {} could not be converted to the expected type: {}",
                                        #col_name, __j, e
                                    ))?;
                            ::std::vec::Vec::push(&mut __v, ::core::option::Option::Some(__inner));
                        }
                    }
                    __v
                } else {
                    // Non-list column → no map present in any row.
                    ::core::iter::Iterator::collect(::core::iter::Iterator::map(0..__nrow, |_| ::core::option::Option::None))
                }
            };
            if #col_var.len() != __nrow {
                return ::core::result::Result::Err(::std::format!(
                    "column `{}` has length {} but data.frame has {} rows",
                    #col_name, #col_var.len(), __nrow
                ));
            }
        }
    };
    let mut seen_map: std::collections::HashSet<String> = std::collections::HashSet::new();
    for vi in variant_infos {
        for erf in &vi.fields {
            if let EnumResolvedField::Map(data) = erf
                && seen_map.insert(data.base_name.clone())
            {
                let keys_name = format!("{}_keys", data.base_name);
                let vals_name = format!("{}_values", data.base_name);
                let keys_var = format_ident!("__mapcol_{}_keys", data.base_name.replace('-', "_"));
                let vals_var =
                    format_ident!("__mapcol_{}_values", data.base_name.replace('-', "_"));
                extracts.push(emit_map_col_extract(&keys_var, &keys_name, &data.key_ty));
                extracts.push(emit_map_col_extract(&vals_var, &vals_name, &data.val_ty));
            }
        }
    }
    // endregion

    // region: per-row dispatch match arms
    let mut match_arms: Vec<TokenStream> = Vec::new();
    // Parallel variant: arms return Ok(row) instead of pushing to a Vec.
    let mut par_match_arms: Vec<TokenStream> = Vec::new();

    for vi in variant_infos {
        let variant_name_str = vi.name.to_string();
        let variant_ident = &vi.name;

        let arm_body = |take: bool| -> TokenStream {
            let values = vi
                .fields
                .iter()
                .map(|erf| enum_reader_field_value(erf, &variant_name_str, take, &col_types));
            match vi.shape {
                VariantShape::Named => {
                    let names = vi.fields.iter().map(|erf| erf.rust_name());
                    quote! { #row_name::#variant_ident { #(#names: #values),* } }
                }
                VariantShape::Tuple => quote! { #row_name::#variant_ident( #(#values),* ) },
                VariantShape::Unit => quote! { #row_name::#variant_ident },
            }
        };

        // Sequential arm: push onto __rows.
        let seq_body = arm_body(true);
        match_arms.push(quote! {
            #variant_name_str => {
                ::std::vec::Vec::push(&mut __rows, #seq_body);
            }
        });
        // Parallel arm: return Ok(row_value).
        let par_body = arm_body(false);
        par_match_arms.push(quote! {
            #variant_name_str => ::core::result::Result::Ok(#par_body),
        });
    }
    // endregion

    // region: sequential body
    let seq_body = quote! {
        let __view = ::miniextendr_api::dataframe::DataFrame::from_sexp(sexp)
            .map_err(|e| ::std::string::ToString::to_string(&e))?;
        let __nrow = __view.nrow();
        #(#extracts)*
        let mut __rows: ::std::vec::Vec<Self> = ::std::vec::Vec::with_capacity(__nrow);
        for __i in 0..__nrow {
            match #tag_var[__i].as_str() {
                #(#match_arms)*
                __unknown => {
                    return ::core::result::Result::Err(::std::format!(
                        "unknown variant tag {:?} at row {}",
                        __unknown, __i
                    ));
                }
            }
        }
        ::core::result::Result::Ok(__rows)
    };
    // endregion

    // region: parallel body
    // For shapes with Struct or factor fields, delegate to sequential (see
    // `par_delegates`). For pure-scalar/expansion shapes, extract all columns on
    // the R thread then parallelize per-row dispatch over pre-extracted owned Vecs.
    let par_body = if par_delegates {
        quote! { Self::try_from_dataframe(sexp) }
    } else {
        // Extract all columns on the R thread, then parallelize per-row dispatch.
        quote! {
            use ::miniextendr_api::rayon_bridge::rayon::iter as __mx_rayon;
            ::miniextendr_api::optionals::parallel::ensure_pool();
            let __view = ::miniextendr_api::dataframe::DataFrame::from_sexp(sexp)
                .map_err(|e| ::std::string::ToString::to_string(&e))?;
            let __nrow = __view.nrow();
            #(#extracts)*
            let __mx_indices = __mx_rayon::IntoParallelIterator::into_par_iter(0..__nrow);
            let __mx_rows = __mx_rayon::ParallelIterator::map(__mx_indices, |__i| -> ::core::result::Result<Self, ::std::string::String> {
                match #tag_var[__i].as_str() {
                    #(#par_match_arms)*
                    __unknown => {
                        ::core::result::Result::Err(::std::format!(
                            "unknown variant tag {:?} at row {}",
                            __unknown, __i
                        ))
                    }
                }
            });
            __mx_rayon::ParallelIterator::collect(__mx_rows)
        }
    };
    // endregion

    Some(quote! {
        /// Read an R `data.frame` directly into a `Vec<Self>` (sequential).
        ///
        /// Reads the tag column first, then per-row dispatches to the active variant's
        /// field assemblers. Each schema column is pre-extracted (NA-aware, ALTREP-
        /// materialising). Returns `Err` with a descriptive message if a column is
        /// missing, mis-typed, or if an unknown tag value is encountered.
        ///
        /// This is the one-call `SEXP → Vec<Self>` reader; the same conversion is also
        /// reachable via the boundary-crossing [`FromDataFrame`] trait as
        /// `Vec::<Self>::from_dataframe(df)`.
        ///
        /// [`FromDataFrame`]: ::miniextendr_api::dataframe::FromDataFrame
        pub fn try_from_dataframe(
            sexp: ::miniextendr_api::SEXP,
        ) -> ::core::result::Result<::std::vec::Vec<Self>, ::std::string::String> {
            #seq_body
        }

        // api-side rayon gate (#1117).
        ::miniextendr_api::__dataframe_row_when_rayon! {
            /// Read an R `data.frame` directly into a `Vec<Self>` (parallel).
            ///
            /// Mirrors [`Self::try_from_dataframe`] but assembles rows off the R thread via
            /// rayon. All SEXP access happens up front on the R main thread; the
            /// `into_par_iter()` region touches only pre-extracted owned data. Shapes with
            /// struct-flatten/nested-enum or factor fields delegate to the sequential
            /// reader instead.
            // The extracted columns are `mut` for the sequential reader, which
            // moves cells out of them; this one only reads them.
            #[allow(unused_mut)]
            pub fn try_from_dataframe_par(
                sexp: ::miniextendr_api::SEXP,
            ) -> ::core::result::Result<::std::vec::Vec<Self>, ::std::string::String> {
                #par_body
            }
        }
    })
}
// endregion
