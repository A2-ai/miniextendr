//! One parameter's conversion, shared by the R precondition and Rust reader.
//!
//! A boolean per-parameter conversion policy is spelled as a bare ident
//! on the parameter for bare fns (`#[miniextendr(strict)] x: i64`) and as
//! a `key(param1, param2, ...)` list at method level for impl methods
//! (`#[miniextendr(strict(x, y))]`). Valued policies use `key = "..."`
//! and `key(param = "...")` respectively (#1338). Markers have the same
//! precedence as the per-parameter keys, above the function / method /
//! impl flags and their feature defaults.

use crate::miniextendr_fn::{ParamAttrs, get_missing_inner_type, method_check_param};
use crate::return_type_analysis::{
    LOSSY_SCALARS, first_type_arg_from_type, last_segment_ident, strict_input_conversion_for_type,
};
use crate::type_inspect::ParamMarker;
use proc_macro2::TokenStream;
use quote::quote;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Conversion {
    strict: Option<bool>,
    coerce: Option<bool>,
}

impl Conversion {
    pub fn from_path(path: &syn::Path) -> Option<Self> {
        let mut policy = Self::default();
        match path.get_ident()?.to_string().as_str() {
            "strict" => policy.strict = Some(true),
            "no_strict" => policy.strict = Some(false),
            "coerce" => policy.coerce = Some(true),
            "no_coerce" => policy.coerce = Some(false),
            _ => return None,
        }
        Some(policy)
    }

    pub fn is_set(self) -> bool {
        self.strict.is_some() || self.coerce.is_some()
    }

    pub fn explicit_strict(self) -> bool {
        self.strict == Some(true)
    }

    pub fn explicit_coerce(self) -> bool {
        self.coerce == Some(true)
    }

    pub fn merge(&mut self, other: Self) -> Result<(), String> {
        for (key, previous, next) in [
            ("strict", &mut self.strict, other.strict),
            ("coerce", &mut self.coerce, other.coerce),
        ] {
            if let Some(value) = next {
                if previous.is_some_and(|old| old != value) {
                    return Err(format!(
                        "cannot combine `{key}` and `no_{key}` on one parameter"
                    ));
                }
                *previous = Some(value);
            }
        }
        if self.explicit_coerce() && self.explicit_strict() {
            return Err("cannot combine `strict` and `coerce` on one parameter".into());
        }
        Ok(())
    }

    pub fn merge_markers(&mut self, markers: &[ParamMarker], ty: &syn::Type) -> syn::Result<()> {
        for marker in markers {
            let mut selected = Self::default();
            match marker {
                ParamMarker::Strict { .. } => selected.strict = Some(true),
                ParamMarker::Lax { .. } => selected.coerce = Some(true),
                _ => continue,
            }
            self.merge(selected).map_err(|err| {
                syn::Error::new_spanned(
                    ty,
                    format!(
                        "`{}` conflicts with the parameter attribute: {err}",
                        marker.name()
                    ),
                )
            })?;
        }
        Ok(())
    }

    /// A positive selection displaces the other pipeline. A negative flag
    /// disables just its own setting, leaving the other inherited.
    pub fn coerce(self, default: bool) -> bool {
        !self.explicit_strict() && self.coerce.unwrap_or(default)
    }

    pub fn validate_strict(self, ty: &syn::Type, choice: bool) -> syn::Result<()> {
        if self.explicit_strict() {
            if choice {
                return Err(syn::Error::new_spanned(
                    ty,
                    "cannot combine `strict` with `match_arg` or `choices` on one parameter",
                ));
            }
            strict_domain(get_missing_inner_type(ty).unwrap_or(ty))?;
        }
        Ok(())
    }

    /// The preflight and the conversion consult this same selector. The
    /// additional Missing/Option cases belong only to an explicit policy,
    /// so a crate-wide default keeps the conversions it had before #1214.
    pub fn strict_input(
        self,
        default: bool,
        ty: &syn::Type,
        sexp: &syn::Ident,
    ) -> Option<TokenStream> {
        if self.explicit_coerce() || !self.strict.unwrap_or(default) {
            return None;
        }
        if !self.explicit_strict() {
            return strict_input_conversion_for_type(ty, sexp);
        }
        let present = get_missing_inner_type(ty);
        let ty = present.unwrap_or(ty);
        let read = if let Some(inner) = layer(ty, "Option") {
            let helper =
                quote::format_ident!("checked_try_from_sexp_{}", last_segment_ident(inner)?);
            quote!(::miniextendr_api::strict::__mx_strict_option(#sexp, ::miniextendr_api::strict::#helper))
        } else {
            strict_input_conversion_for_type(ty, sexp)?
        };
        Some(if present.is_some() {
            quote!(::miniextendr_api::missing::__mx_missing_or(#sexp, |#sexp| #read))
        } else {
            read
        })
    }

    pub fn parse_method(
        self,
        meta: &syn::meta::ParseNestedMeta,
        params: &mut std::collections::HashMap<String, ParamAttrs>,
    ) -> syn::Result<()> {
        meta.parse_nested_meta(|entry| {
            let name = method_check_param(&entry)?;
            params
                .entry(name)
                .or_default()
                .conversion
                .merge(self)
                .map_err(|msg| entry.error(msg))
        })
    }
}

fn layer<'a>(ty: &'a syn::Type, name: &str) -> Option<&'a syn::Type> {
    (last_segment_ident(ty)? == name)
        .then(|| first_type_arg_from_type(ty))
        .flatten()
}

fn strict_domain(ty: &syn::Type) -> syn::Result<()> {
    let elem = layer(ty, "Vec").unwrap_or(ty);
    let scalar = layer(elem, "Option").unwrap_or(elem);
    if last_segment_ident(scalar).is_some_and(|id| LOSSY_SCALARS.iter().any(|name| id == name)) {
        return Ok(());
    }
    Err(syn::Error::new_spanned(
        ty,
        "`strict` requires i64, u64, isize or usize as T, Option<T>, Vec<T> or Vec<Option<T>>",
    ))
}

/// Peel an explicit strict return only at the return boundary. The original
/// function and its input policies stay independent.
pub(crate) fn strict_return(
    output: &syn::ReturnType,
    serialize: bool,
    trait_method: bool,
) -> syn::Result<()> {
    let syn::ReturnType::Type(_, ty) = output else {
        return Ok(());
    };
    let Some(inner) = layer(ty, "Strict") else {
        return Ok(());
    };
    if trait_method {
        return Err(syn::Error::new_spanned(
            ty,
            "a trait's View passes R values; put `#[miniextendr(strict)]` on the impl method instead of a `Strict<T>` return",
        ));
    }
    if serialize {
        return Err(syn::Error::new_spanned(
            ty,
            "a `Strict<T>` return cannot use `serialize`",
        ));
    }
    strict_domain(inner)
}

pub(crate) fn return_conversion(
    output: &syn::ReturnType,
    result: &syn::Ident,
) -> Option<TokenStream> {
    let syn::ReturnType::Type(_, ty) = output else {
        return None;
    };
    let inner = layer(ty, "Strict")?;
    let checked = crate::return_type_analysis::strict_conversion_for_type(inner, result)?;
    Some(quote!({ let #result = ::miniextendr_api::Strict::into_inner(#result); #checked }))
}
