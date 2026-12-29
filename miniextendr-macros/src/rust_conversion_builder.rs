//! Shared utilities for converting R SEXP parameters to Rust types.
//!
//! This module provides a builder for generating Rust conversion code from R SEXP arguments,
//! ensuring consistent behavior across standalone functions and impl methods.

use crate::conversion_policy::Conversion;
use crate::miniextendr_fn::CoercionMapping;
use proc_macro2::TokenStream;
use quote::{quote, quote_spanned};
use syn::spanned::Spanned;

/// Builder for generating Rust conversion statements from R SEXP parameters.
///
/// Handles:
/// - Unit types `()` → identity binding
/// - `&Dots` → special wrapper with storage
/// - Slices `&[T]` → TryFromSexp
/// - `&str` → a borrow of R's CHARSXP (`TryFromRoot`)
/// - Scalar references → DATAPTR_RO_unchecked
/// - Coercion → multi-source numeric conversion (incl. widened native `i32`/`f64`) or logical/integer bool conversion
/// - Default → TryFromSexp
pub struct RustConversionBuilder {
    /// Infer copied trait signature types from a concrete method item.
    inferred_types: bool,
    /// Enable coercion for all parameters
    coerce_all: bool,
    /// Per-parameter settings shared with R-side checks.
    conversions: Vec<(String, Conversion)>,
    convert_params: Vec<String>,
    /// Enable strict input conversion for lossy types
    strict: bool,
    /// Parameter names with `match_arg + several_ok` — use `match_arg_vec_from_sexp` instead of `TryFromSexp`.
    match_arg_several_ok_params: Vec<String>,
    /// Choice parameters whose type wraps the choice in `Missing` / `Option`
    /// layers (#1473, #1551), with the kind of their innermost value. Decoded
    /// by [`layered_choice_expr`] instead of `TryFromSexp`.
    layered_choice_params: Vec<(String, ChoiceLeaf)>,
    /// `no_na` parameters (Rust name) with the author's `no_na(message = ..)`,
    /// if any: their converted value is checked right after the conversion
    /// (see [`Self::with_no_na`]).
    no_na_params: Vec<(String, Option<String>)>,
    /// `range` and `finite` parameters (Rust name), see [`Self::limits_check`].
    limits: Vec<(String, crate::miniextendr_fn::Limits)>,
    /// Parameters (Rust name) declared with parameter markers
    /// (`Checked<T>` / `Unchecked<T>`, #1566), outermost first: the inner
    /// type converts, then the value is wrapped (see
    /// [`Self::with_param_markers`]).
    param_markers: Vec<(String, Vec<crate::type_inspect::ParamMarker>)>,
    /// The impl's type, for `Self` in a method's borrowed external argument
    /// (`other: &Self`): the wrapper is a free function.
    self_type: Option<syn::Type>,
    /// The R formal of each parameter (#1842): what a conversion condition
    /// names the argument (see [`Self::with_formals`]).
    formals: crate::r_wrapper_builder::Formals,
    /// Parameters (Rust name) whose alias check declared a prepared state
    /// (#1504, see [`Self::preparation`]): their conversion reads it.
    prepared_params: Vec<String>,
}

impl RustConversionBuilder {
    /// Create a conversion builder with the default argument settings.
    pub fn new() -> Self {
        Self {
            inferred_types: false,
            coerce_all: false,
            conversions: Vec::new(),
            convert_params: Vec::new(),
            strict: false,
            match_arg_several_ok_params: Vec::new(),
            layered_choice_params: Vec::new(),
            no_na_params: Vec::new(),
            limits: Vec::new(),
            param_markers: Vec::new(),
            formals: crate::r_wrapper_builder::Formals::default(),
            self_type: None,
            prepared_params: Vec::new(),
        }
    }

    /// Convert `param_name` (its Rust name) from the prepared state its
    /// alias check left (#1504): the check declared the binding
    /// [`prepared_binding`] names, from [`Self::preparation`].
    pub(crate) fn with_prepared_param(mut self, param_name: String) -> Self {
        self.prepared_params.push(param_name);
        self
    }

    /// Whether `pat_type` converts through the plain `TryFromSexp` arm (or a
    /// copied trait signature's witness): the arm [`Self::conversion_stmts`]
    /// falls back to, after every special conversion. Only that conversion
    /// uses `TryFromSexp` preparation directly. Rooted lists and layered
    /// choices have dedicated preparation paths.
    fn converts_plainly(&self, pat_type: &syn::PatType) -> bool {
        let syn::Pat::Ident(pat_ident) = pat_type.pat.as_ref() else {
            return false;
        };
        let ty = pat_type.ty.as_ref();
        let name = crate::naming::ident_name(&pat_ident.ident);
        let special = matches!(ty, syn::Type::Reference(_) | syn::Type::ImplTrait(_))
            || matches!(ty, syn::Type::Tuple(t) if t.elems.is_empty())
            || crate::type_inspect::call_marker(ty).is_some()
            || crate::type_inspect::unevaluated_param(ty).is_some()
            || crate::type_inspect::is_lazy_dots_marker(ty)
            || self.external_arg(pat_type).is_some()
            || self.explicit_conversion(pat_type)
            || crate::type_inspect::is_rooted_view(ty)
            || crate::type_inspect::is_rooted_reference(ty, false)
            || self
                .conversion(&name)
                .strict_input(self.strict, ty, &pat_ident.ident)
                .is_some()
            || self.layered_choice_params.iter().any(|(n, _)| *n == name)
            || (self.match_arg_several_ok_params.contains(&name)
                && crate::classify_several_ok_container(ty).is_some())
            || (self.should_coerce(&name) && CoercionMapping::from_type(ty).is_some());
        !special
    }

    /// Prepare a plain argument, a rooted list or a layered choice's right
    /// arm when its conversion must select an arm or retain list children.
    pub(crate) fn preparation(
        &self,
        pat_type: &syn::PatType,
        sexp_ident: &syn::Ident,
    ) -> Option<Preparation> {
        let syn::Pat::Ident(pat_ident) = pat_type.pat.as_ref() else {
            return None;
        };
        let ty = pat_type.ty.as_ref();
        let span = ty.span();
        let roots = preparation_roots();
        let input = quote_spanned! {span=> #roots.rooted(#sexp_ident) };
        let name = crate::naming::ident_name(&pat_ident.ident);
        let prepare = if self.layered_choice_params.iter().any(|(n, _)| *n == name) {
            let right = crate::type_inspect::choice_layers(ty).either_right?;
            let right = crate::type_inspect::erase_lifetimes(right);
            quote_spanned! {span=> {
                #[allow(unused_imports)]
                use ::miniextendr_api::match_arg::EitherArmProbeFallback as _;
                unsafe { ::miniextendr_api::match_arg::EitherArmProbe::<#right>::prepare(#input) }
            }}
        } else if crate::type_inspect::is_rooted_list(ty) {
            rooted_preparation(
                ty,
                self.inferred_types
                    .then(|| crate::trait_signature::argument_ident(&pat_ident.ident))
                    .as_ref(),
                &input,
            )
        } else if !self.converts_plainly(pat_type) {
            return None;
        } else if self.inferred_types {
            let target = crate::trait_signature::argument_ident(&pat_ident.ident);
            quote_spanned! {span=> unsafe { #target.prepare(#input) } }
        } else {
            let ty = crate::type_inspect::erase_lifetimes(ty);
            quote_spanned! {span=>
                unsafe { <#ty as ::miniextendr_api::TryFromSexp>::__mx_prepare(#input) }
            }
        };
        Some(Preparation {
            binding: prepared_binding(&pat_ident.ident),
            prepare,
        })
    }

    pub(crate) fn with_inferred_types(mut self) -> Self {
        self.inferred_types = true;
        self
    }

    /// Name the impl's type for `Self` in borrowed external arguments.
    pub fn with_self_type(mut self, self_type: syn::Type) -> Self {
        self.self_type = Some(self_type);
        self
    }

    /// The borrowed external argument (`&T` / `&mut T` / a view, #2106)
    /// `pat_type` declares. A parameter marker's parameter is none: the
    /// marker rebinds the converted value, which a borrowed argument only
    /// gets after every conversion.
    fn external_arg(
        &self,
        pat_type: &syn::PatType,
    ) -> Option<crate::externalptr_args::ExternalArg> {
        let syn::Pat::Ident(pat_ident) = pat_type.pat.as_ref() else {
            return None;
        };
        let name = crate::naming::ident_name(&pat_ident.ident);
        if self.convert_params.contains(&name) || self.param_markers.iter().any(|(n, _)| *n == name)
        {
            return None;
        }
        crate::externalptr_args::external_arg(&pat_type.ty)
    }

    /// Enable coercion for all parameters.
    pub fn with_coerce_all(mut self) -> Self {
        self.coerce_all = true;
        self
    }

    /// Set the conversion of one named parameter.
    pub fn with_conversion(mut self, name: String, policy: Conversion) -> Self {
        self.conversions.push((name, policy));
        self
    }

    /// Enable strict input conversion for lossy types (i64/u64/isize/usize + Vec variants).
    pub fn with_strict(mut self) -> Self {
        self.strict = true;
        self
    }

    /// Mark a parameter as `match_arg + several_ok` — uses `match_arg_vec_from_sexp`
    /// instead of `TryFromSexp` for converting STRSXP → `Vec<EnumType>`.
    pub fn with_match_arg_several_ok(mut self, param_name: String) -> Self {
        self.match_arg_several_ok_params.push(param_name);
        self
    }

    /// Mark a choice parameter whose type wraps the choice in `Missing` /
    /// `Option` layers (#1473, #1551): it is decoded layer by layer with the
    /// `miniextendr_api::match_arg_*` helpers (see [`layered_choice_expr`])
    /// instead of `TryFromSexp`. There is no `TryFromSexp for Option<T>` a
    /// downstream crate could provide for its own enum (orphan rule), and a
    /// `T: MatchArg` blanket would collide with the newtype blanket in
    /// `miniextendr_api::newtype`, so the wrapper calls the helpers directly.
    pub fn with_layered_choice(mut self, param_name: String, leaf: ChoiceLeaf) -> Self {
        self.layered_choice_params.push((param_name, leaf));
        self
    }

    /// Mark a `#[miniextendr(no_na)]` parameter (`param_name` is its Rust
    /// name), with the author's `no_na(message = "...")` if given.
    ///
    /// The R guard `!anyNA(x)` runs first; a type can still read an input as
    /// missing that `anyNA()` does not see (the reading markers `AsNumeric*` /
    /// `AsInteger*` / `AsCharacter*` read the text `"NA"` or a blank string as
    /// `NA`). So when
    /// the parameter converts through plain `TryFromSexp`, the converted value
    /// is asked `TryFromSexp::__mx_has_na` right after its binding, and a
    /// refusal returns the R guard's own condition (see
    /// [`no_na_value_stmt`]). No type is named: Rust resolves the call on the
    /// value's real type, so aliases and derived newtypes of a marker are
    /// checked too, and for any other type the default `false` optimises out.
    /// The reference arms (`&T`, `&[T]`, `&str`) emit no check and keep only
    /// the R guard: they convert through the reference type's own impl, and
    /// no reading marker converts by reference. A parameter that `coerce`
    /// converts through its mapping is checked on its argument SEXP before
    /// the conversion instead (see `non_na_check`).
    ///
    /// An `Either` parameter (also under `Missing`) has no R guard
    /// (`r_preconditions::no_na_checked_after_conversion`). Its value is asked
    /// `TryFromSexp::__mx_input_has_na` with the input SEXP instead: the arm
    /// the value converted to makes the guard's `anyNA()` check on the input
    /// in Rust, then its own `__mx_has_na`, and a `DataFrame` arm refuses
    /// nothing (also behind a derived newtype or `Result<_, ()>`, which
    /// forward the call).
    pub fn with_no_na(mut self, param_name: String, message: Option<String>) -> Self {
        self.no_na_params.push((param_name, message));
        self
    }

    /// Check the converted value of a parameter (its Rust name) against its
    /// `range` and `finite`.
    pub fn with_limits(
        mut self,
        param_name: String,
        limits: crate::miniextendr_fn::Limits,
    ) -> Self {
        self.limits.push((param_name, limits));
        self
    }

    /// The check of a parameter's `range` and `finite`, after its conversion.
    fn limits_check(&self, pat_type: &syn::PatType) -> Option<TokenStream> {
        let syn::Pat::Ident(pat_ident) = pat_type.pat.as_ref() else {
            return None;
        };
        let ident = &pat_ident.ident;
        let name = crate::naming::ident_name(ident);
        let (_, limits) = self.limits.iter().find(|(n, _)| *n == name)?;
        let finite = limits.finite;
        let expected = self.limited_expectation(pat_type, ident);
        let range = match &limits.range {
            Some(range) => quote!(#range),
            None => quote!(..),
        };
        // An error about the range's type points at the range.
        let span = limits
            .range
            .as_ref()
            .map_or_else(|| pat_type.ty.span(), Spanned::span);
        // The author's message, on the failure path only. With both limits, the
        // range is asked again to tell which one refused.
        let text = |message: &Option<String>| match message {
            Some(message) => quote! {
                ::core::option::Option::Some(::std::string::String::from(#message))
            },
            None => quote!(::core::option::Option::None),
        };
        let (of_range, of_finite) = (text(&limits.range_message), text(&limits.finite_message));
        let message = match (&limits.range_message, &limits.finite_message) {
            (None, None) => None,
            _ if !finite => Some(of_range),
            _ if limits.range.is_none() => Some(of_finite),
            _ => Some(quote_spanned! {span=>
                if ::miniextendr_api::limits::__mx_outside(&#ident, &__mx_range, false).is_some() {
                    #of_range
                } else {
                    #of_finite
                }
            }),
        };
        let refusal = self.limits_refusal(
            pat_type,
            &quote_spanned! {span=>
                ::miniextendr_api::limits::__mx_outside(&#ident, &__mx_range, #finite)
            },
            &quote_spanned! {span=>
                ::miniextendr_api::limits::__mx_expected(&#ident, #expected, &__mx_range, #finite)
            },
            message.as_ref(),
        );
        Some(quote_spanned! {span=> {
            let __mx_range = #range;
            #refusal
        } })
    }

    /// What the parameter's type takes, which its limits narrow; empty when
    /// the macro has no wording for the type.
    fn limited_expectation(&self, pat_type: &syn::PatType, ident: &syn::Ident) -> String {
        let name = crate::naming::ident_name(ident);
        let ty = pat_type.ty.as_ref();
        if self
            .conversion(&name)
            .strict_input(self.strict, ty, ident)
            .is_some()
        {
            crate::r_preconditions::strict_conversion_expectation(ty)
        } else {
            crate::r_preconditions::conversion_expectation(ty, self.should_coerce(&name))
        }
        .unwrap_or_default()
    }

    /// `if let Some(e) = <outside> { return <the conversion condition>; }`,
    /// worded `'<p>' must be <expected>: <what was got>`, or as `message` (an
    /// `Option<String>` expression) says.
    fn limits_refusal(
        &self,
        pat_type: &syn::PatType,
        outside: &TokenStream,
        expected: &TokenStream,
        message: Option<&TokenStream>,
    ) -> TokenStream {
        let syn::Pat::Ident(pat_ident) = pat_type.pat.as_ref() else {
            return TokenStream::new();
        };
        let span = pat_type.ty.span();
        let r_name = self.formals.of_ident(&pat_ident.ident);
        let rust_type = crate::type_inspect::type_display(&pat_type.ty);
        let call = crate::naming::call_slot_ident();
        let value = conversion_value_tokens(
            &ConversionSubject {
                expected: Expected::RunTime(expected),
                message,
                quoted: &r_name,
                param: &r_name,
                nullable: false,
                rust_type: &rust_type,
            },
            &quote! { ::core::option::Option::Some(#call) },
            span,
        );
        let err = crate::naming::conversion_error_ident();
        // SAFETY (of the emitted `unsafe`): as for a conversion's `Err` arm, the
        // check runs inside the wrapper's with_r_unwind_protect closure, on the
        // R main thread.
        quote_spanned! {span=>
            if let ::core::option::Option::Some(#err) = #outside {
                return unsafe { #value };
            }
        }
    }

    /// Name each argument by its R formal (#1842) in its conversion
    /// condition: the message's `'<p>'` and `e$param`. Without a declared
    /// formal, the Rust name without leading underscores.
    pub fn with_formals(mut self, formals: crate::r_wrapper_builder::Formals) -> Self {
        self.formals = formals;
        self
    }

    /// Mark a parameter (`param_name` is its Rust name) whose declared type
    /// wraps the one it converts as in parameter markers (`Checked<T>` /
    /// `Unchecked<T>`, #1566), outermost first. The `pat_type` this builder
    /// sees holds the inner type, so the conversion and its failure context
    /// (`e$rust_type`) are the inner type's; after the parameter's last
    /// statement (the conversion or its `no_na` check) the value is rebound
    /// through each marker's constructor, innermost first, so the call
    /// receives the declared type.
    pub fn with_param_markers(
        mut self,
        param_name: String,
        markers: Vec<crate::type_inspect::ParamMarker>,
    ) -> Self {
        self.param_markers.push((param_name, markers));
        self
    }

    /// The rebinding of a marked parameter's converted value (see
    /// [`Self::with_param_markers`]), or `None` for an unmarked parameter.
    fn marker_rebind(&self, pat_type: &syn::PatType) -> Option<TokenStream> {
        let syn::Pat::Ident(pat_ident) = pat_type.pat.as_ref() else {
            return None;
        };
        let ident = &pat_ident.ident;
        let name = crate::naming::ident_name(ident);
        let (_, markers) = self.param_markers.iter().find(|(n, _)| *n == name)?;
        let span = pat_type.ty.span();
        let rebinds = markers.iter().rev().map(|marker| {
            let wrapped = marker.wrap(ident);
            let check =
                (marker.family() == crate::type_inspect::ParamMarkerFamily::Limits).then(|| {
                    let expected = self.limited_expectation(pat_type, ident);
                    self.limits_refusal(
                        pat_type,
                        &quote_spanned! {span=> #ident.__mx_outside() },
                        &quote_spanned! {span=> #ident.__mx_expected(#expected) },
                        None,
                    )
                });
            quote_spanned! {span=> let #ident = #wrapped; #check }
        });
        Some(quote! { #(#rebinds)* })
    }

    /// The check of the argument SEXP `sexp_ident` before its conversion: the
    /// `no_na` R guard's `anyNA()` again, in Rust (`from_r::__mx_any_na`). It
    /// raises the guard's condition, as the post-conversion `no_na` check
    /// does ([`no_na_value_stmt`]), and covers a `.Call()` that skips the R
    /// wrapper. Emitted for
    ///
    /// - a `NonNa<T>` parameter, so the marker's value holds no `NA` on every
    ///   conversion arm (borrowed included);
    /// - a `no_na` parameter that `coerce` converts through its mapping
    ///   (#2274): that arm has no post-conversion check, and its `Option` /
    ///   `Vec<Option<_>>` forms read an `NA` as `None` without an error.
    ///
    /// `None` for any other parameter.
    fn non_na_check(
        &self,
        pat_type: &syn::PatType,
        sexp_ident: &syn::Ident,
    ) -> Option<TokenStream> {
        let syn::Pat::Ident(pat_ident) = pat_type.pat.as_ref() else {
            return None;
        };
        let name = crate::naming::ident_name(&pat_ident.ident);
        let no_na = self.no_na_params.iter().find(|(n, _)| *n == name);
        let marked = self.param_markers.iter().any(|(n, markers)| {
            *n == name && markers.contains(&crate::type_inspect::ParamMarker::NonNa)
        });
        let checked = no_na.is_some()
            && (self.conversion(&name).explicit_strict()
                || (self.should_coerce(&name)
                    && CoercionMapping::from_type(&pat_type.ty).is_some()));
        if !marked && !checked {
            return None;
        }
        let custom = no_na.and_then(|(_, message)| message.as_deref());
        let r_name = self.formals.of_ident(&pat_ident.ident);
        let message = crate::r_preconditions::no_na_message(&r_name, &pat_type.ty, custom);
        let span = pat_type.ty.span();
        let has_na = quote_spanned! {span=> ::miniextendr_api::from_r::__mx_any_na(#sexp_ident) };
        Some(na_refusal_stmt(has_na, &r_name, &message, span))
    }

    /// Select the reference's conversion, including its native-borrow metadata.
    pub fn with_convert_param(mut self, param_name: String) -> Self {
        self.convert_params.push(param_name);
        self
    }

    fn explicit_conversion(&self, pat_type: &syn::PatType) -> bool {
        matches!(pat_type.pat.as_ref(), syn::Pat::Ident(p)
            if self.convert_params.contains(&crate::naming::ident_name(&p.ident)))
    }

    fn conversion(&self, name: &str) -> Conversion {
        self.conversions
            .iter()
            .find(|(param, _)| param == name)
            .map(|(_, policy)| *policy)
            .unwrap_or_default()
    }

    fn should_coerce(&self, param_name: &str) -> bool {
        !self.convert_params.iter().any(|name| name == param_name)
            && self.conversion(param_name).coerce(self.coerce_all)
    }

    /// Describe only the conversion actually used for this argument.
    ///
    /// Special paths can have no TryFromSexp impl for the declared type. Omit
    /// their metadata queries at codegen time; a runtime branch still typechecks.
    pub(crate) fn native_borrow_metadata(
        &self,
        pat_type: &syn::PatType,
        sexp_ident: &syn::Ident,
    ) -> Option<TokenStream> {
        let syn::Pat::Ident(pat_ident) = pat_type.pat.as_ref() else {
            return None;
        };
        let ty = pat_type.ty.as_ref();
        if self.explicit_conversion(pat_type) {
            let reference = crate::externalptr_args::conversion_reference(ty)
                .expect("validated convert parameter");
            return Some(self.borrow_metadata_for(
                ty,
                &pat_ident.ident,
                reference.mutability.is_none(),
            ));
        }
        if crate::type_inspect::call_marker(ty).is_some()
            || crate::type_inspect::unevaluated_param(ty).is_some()
            || crate::type_inspect::is_lazy_dots_marker(ty)
            || self.external_arg(pat_type).is_some()
        {
            return None;
        }
        // Character borrows never alias native numeric storage. In particular,
        // do not instantiate Vec<&'a str>'s raw, static-only TryFromSexp impl
        // merely to ask for its empty metadata.
        if owned_string_storage(ty, sexp_ident).is_some() {
            return None;
        }
        if crate::type_inspect::is_rooted_view(ty) {
            return Some(self.borrow_metadata_for(ty, &pat_ident.ident, true));
        }
        let param_name = crate::naming::ident_name(&pat_ident.ident);
        match ty {
            syn::Type::ImplTrait(_) => return None,
            syn::Type::Tuple(t) if t.elems.is_empty() => return None,
            syn::Type::Reference(r) => {
                if let syn::Type::Path(tp) = r.elem.as_ref()
                    && (tp.path.is_ident("str")
                        || tp
                            .path
                            .segments
                            .last()
                            .is_some_and(|seg| seg.ident == "Dots"))
                {
                    return None;
                }
                if self.match_arg_several_ok_params.contains(&param_name)
                    && crate::classify_several_ok_container(ty).is_some()
                {
                    return None;
                }
            }
            _ => {
                if self
                    .conversion(&param_name)
                    .strict_input(self.strict, ty, sexp_ident)
                    .is_some()
                {
                    return None;
                }
                if self
                    .layered_choice_params
                    .iter()
                    .any(|(name, _)| *name == param_name)
                {
                    return choice_native_borrow(ty);
                }
                if self.match_arg_several_ok_params.contains(&param_name)
                    && crate::classify_several_ok_container(ty).is_some()
                {
                    return None;
                }
                // Only eager native conversions detach from the argument. Lazy
                // coercions keep reading its storage, including through Missing.
                use crate::miniextendr_fn::CoercionShape;
                if self.should_coerce(&param_name)
                    && let Some(CoercionMapping::Native {
                        shape: CoercionShape::Scalar | CoercionShape::Vec,
                        ..
                    }) = CoercionMapping::from_type(ty)
                {
                    return None;
                }
            }
        }
        Some(self.borrow_metadata_for(
            ty,
            &pat_ident.ident,
            crate::type_inspect::is_rooted_reference(ty, false),
        ))
    }

    fn borrow_metadata_for(&self, ty: &syn::Type, name: &syn::Ident, rooted: bool) -> TokenStream {
        if self.inferred_types {
            let target = crate::trait_signature::argument_ident(name);
            if rooted {
                quote! { #target.rooted_native_borrow() }
            } else {
                quote! { #target.native_borrow() }
            }
        } else {
            let ty = crate::type_inspect::erase_lifetimes(ty);
            if rooted {
                quote! { <#ty as ::miniextendr_api::TryFromRoot<'_>>::NATIVE_BORROW }
            } else {
                quote! { <#ty as ::miniextendr_api::TryFromSexp>::NATIVE_BORROW }
            }
        }
    }

    /// The binding of a `Quoted` / `Quosure` parameter (#1835) from the
    /// argument its R wrapper passed: the capture, or the missing-argument
    /// sentinel. `Missing<..>` reads the sentinel as `Missing::Absent`; a bare
    /// marker returns R's own error for a missing argument as a conversion
    /// condition naming the parameter (`e$param`). The marker borrows the
    /// argument SEXP (rooted by `.Call()` or by the trait View for the
    /// vtable call), so it cannot outlive the call.
    pub(crate) fn unevaluated_binding(
        ident: &syn::Ident,
        sexp_ident: &syn::Ident,
        r_name: &str,
        span: proc_macro2::Span,
        param: crate::type_inspect::UnevaluatedParam,
        call: TokenStream,
    ) -> TokenStream {
        let marker = param.kind.api_path();
        if param.optional {
            // SAFETY (of the emitted `unsafe`): on R's main thread with
            // the argument slot rooted by the caller for the entire call.
            return quote_spanned! {span=>
                let #ident = unsafe { #marker::__mx_missing_from_wrapper_arg(&#sexp_ident) };
            };
        }
        let message = format!("argument \"{r_name}\" is missing, with no default");
        // SAFETY (of the emitted `unsafe`): as above; the `None` arm returns
        // the tagged condition from inside the wrapper's closure, like a
        // conversion `Err` arm.
        quote_spanned! {span=>
            let #ident = match unsafe { #marker::__mx_from_wrapper_arg(&#sexp_ident) } {
                ::core::option::Option::Some(__mx_some) => __mx_some,
                ::core::option::Option::None => {
                    return unsafe {
                        ::miniextendr_api::error_value::arg_check_condition_value(
                            #message,
                            #r_name,
                            ::miniextendr_api::registry::conversion_error_class(),
                            #call,
                        )
                    };
                }
            };
        }
    }

    /// Generate a conversion expression that returns a tagged condition SEXP on failure.
    ///
    /// The R wrapper inspects `.val` and raises a structured `rust_*` condition; the
    /// `return` happens from inside the C wrapper body before any further conversion.
    ///
    /// - `try_expr`: The `Result<T, E>`-producing expression
    /// - `ctx`: The argument's R-facing failure context ([`ArgContext`]): the
    ///   message prefix, `e$param` and `e$rust_type`
    /// - `ident`: The binding name for the converted value
    /// - `ty`: The target Rust type (for the `let` binding). The annotation is
    ///   load-bearing: the `Err` arm probes the error type by method call
    ///   ([`conversion_err_arm`]), which needs that type known at that point.
    /// - `span`: Source span for error reporting
    fn conversion_stmt(
        try_expr: TokenStream,
        ctx: &ArgContext,
        ident: &syn::Ident,
        ty: &syn::Type,
        span: proc_macro2::Span,
    ) -> TokenStream {
        let err_arm = conversion_err_arm(ctx, span);
        quote_spanned! {span=>
            let #ident: #ty = match #try_expr {
                ::core::result::Result::Ok(__mx_ok) => __mx_ok,
                #err_arm
            };
        }
    }

    /// Generate conversion statements for a single parameter.
    ///
    /// - `pat_type`: the typed pattern from the function signature (e.g., `x: i32`).
    /// - `sexp_ident`: the identifier of the raw SEXP variable holding the R argument.
    ///
    /// Returns a flat list of `let` binding statements that convert `sexp_ident` into
    /// the Rust type declared in `pat_type`. Every statement runs inside the
    /// wrapper's `with_r_unwind_protect` closure, where the argument SEXPs are
    /// live for the whole call, so `&str` and the shared native references
    /// borrow R's storage directly (`TryFromRoot`).
    pub fn build_conversion(
        &self,
        pat_type: &syn::PatType,
        sexp_ident: &syn::Ident,
    ) -> Vec<TokenStream> {
        let mut bind = None;
        if let syn::Pat::Ident(pat) = pat_type.pat.as_ref() {
            let mutable = crate::type_inspect::is_mutable_reference(
                &pat_type.ty,
                self.explicit_conversion(pat_type),
            );
            if mutable
                && let Some(stmt) =
                    crate::type_inspect::static_rooted_view_binding(&pat.ident, &pat_type.ty)
            {
                return vec![stmt];
            }
            if mutable || self.converts_plainly(pat_type) {
                bind = Some(bind_call(&pat.ident));
            }
        }
        self.non_na_check(pat_type, sexp_ident)
            .into_iter()
            .chain(self.conversion_stmts(pat_type, sexp_ident))
            .chain(bind)
            .chain(self.limits_check(pat_type))
            .chain(self.marker_rebind(pat_type))
            .collect()
    }

    /// The conversion of one parameter, without the `NonNa` check before it
    /// or the marker rebinding after it (see [`Self::build_conversion`]).
    fn conversion_stmts(
        &self,
        pat_type: &syn::PatType,
        sexp_ident: &syn::Ident,
    ) -> Vec<TokenStream> {
        let syn::Pat::Ident(pat_ident) = pat_type.pat.as_ref() else {
            return vec![];
        };
        let ident = &pat_ident.ident;
        // `r#`-free spelling for synthesized bindings (`__storage_where`).
        let plain = crate::naming::unraw(ident);
        // These temporaries survive other argument conversions. Source
        // parameters may use the same spelling, so keep every temporary
        // hygienic.
        let binding_span = proc_macro2::Span::mixed_site();
        let ty = pat_type.ty.as_ref();
        // The R formal's name (`_x` → `x`, `r#type` → `type`, a declared
        // `r_name`, #1842): what a conversion condition names in its message
        // and in `e$param`.
        let r_name = self.formals.of_ident(ident);
        // What a conversion failure of this argument says (#1591): the R-facing
        // expectation (coerce-widened like the R-side check), `e$param` and
        // `e$rust_type`.
        let ctx = ArgContext::new(
            &r_name,
            ty,
            self.should_coerce(&crate::naming::ident_name(ident)),
        );

        // A `Call` / `CallerCall` marker (#1566) never reaches this builder from
        // a standalone fn: `lib.rs` removes it from the inputs and binds it from
        // the call slot at the call site. Seeing one here means a class or trait
        // method took it, where the wrapper's own call is the only attribution.
        if crate::type_inspect::call_marker(ty).is_some() {
            let span = ty.span();
            let call = crate::naming::call_slot_ident();
            // The binding keeps the method's own use of the parameter from adding
            // a follow-on "cannot find value" to the diagnostic; the wrapper's call
            // slot is in scope in every C wrapper, so it also type-checks.
            let stmt = quote_spanned! {span=>
                ::core::compile_error!(
                    "`Call` / `CallerCall` parameters are supported on standalone `#[miniextendr]` \
                     functions only. Use `call = none` to omit the call on a class or trait method"
                );
                let #ident: #ty = <#ty>::__mx_from_sexp(#call);
            };
            return vec![stmt];
        }

        // A copied trait signature (#2123) may name a type that resolves only
        // in the declaration's module: its conversions take their type from
        // the witness inferred from the concrete method instead.
        let target = self
            .inferred_types
            .then(|| crate::trait_signature::argument_ident(ident));

        // A borrowed external argument (#2106) converts to its handle here;
        // the C wrapper borrows it after every conversion
        // (`externalptr_args::arg_borrows`).
        if let Some(external) = self.external_arg(pat_type) {
            let err_arm = conversion_err_arm(&ctx, ty.span());
            let stmt = crate::externalptr_args::handle_conversion(
                ident,
                sexp_ident,
                ty,
                &external,
                self.self_type.as_ref(),
                target.as_ref(),
                err_arm,
            );
            return vec![stmt];
        }

        let param_name = crate::naming::ident_name(ident);
        let layered_choice = self
            .layered_choice_params
            .iter()
            .find(|(name, _)| *name == param_name)
            .map(|(_, leaf)| leaf);
        let explicit_conversion = self.explicit_conversion(pat_type);
        let rooted_reference = crate::type_inspect::is_rooted_reference(ty, explicit_conversion)
            && !self.match_arg_several_ok_params.contains(&param_name)
            && layered_choice.is_none();
        if crate::type_inspect::is_rooted_view(ty) || rooted_reference {
            if let Some(stmt) = crate::type_inspect::static_rooted_view_binding(ident, ty) {
                return vec![stmt];
            }
            let span = ty.span();
            let roots = quote::format_ident!("__mx_roots_{}", plain, span = binding_span);
            // The call roots its argument. The scope also retains any transient
            // children returned by an ALTREP accessor during conversion.
            let root = quote_spanned! {span=> unsafe { #roots.rooted(#sexp_ident) } };
            let (try_expr, bound_ty): (_, syn::Type) = if self.prepared_params.contains(&param_name)
            {
                rooted_conversion(
                    ty,
                    target.as_ref(),
                    &prepared_binding(ident),
                    &quote! { #roots.rooted(#sexp_ident) },
                )
            } else {
                match &target {
                    Some(target) => (
                        quote_spanned! {span=> #target.rooted(#root) },
                        syn::parse_quote!(_),
                    ),
                    None => {
                        let bound_ty = crate::type_inspect::erase_lifetimes(ty);
                        (
                            quote_spanned! {span=>
                                <#bound_ty as ::miniextendr_api::TryFromRoot<'_>>::try_from_root(#root)
                            },
                            bound_ty,
                        )
                    }
                }
            };
            let stmt = Self::conversion_stmt(try_expr, &ctx, ident, &bound_ty, span);
            return vec![quote! {
                let #roots = unsafe { ::miniextendr_api::gc_protect::ProtectScope::new() };
                #stmt
            }];
        }

        if explicit_conversion {
            // Mutable references still use the raw conversion: a
            // copyable Root proves liveness, not exclusive access. The wrapper
            // preflights this converter's metadata before any reference exists.
            let span = ty.span();
            let mutable = crate::externalptr_args::conversion_reference(ty)
                .is_some_and(|r| r.mutability.is_some());
            // `NATIVE_BORROW` defaults to `None`, which the preflight skips: a
            // `&mut` converter that doesn't declare it could alias another
            // argument unchecked, so its absence is a compile error. A copied
            // trait signature asks the witness, which checks it when the
            // wrapper is instantiated (#2134).
            let (declared, try_expr, binding_ty): (_, _, syn::Type) = match &target {
                Some(target) => (
                    mutable.then(|| quote_spanned! {span=> #target.require_native_borrow(); }),
                    quote_spanned! {span=> unsafe { #target.convert(#sexp_ident) } },
                    syn::parse_quote!(_),
                ),
                None => {
                    let binding_ty = crate::type_inspect::erase_lifetimes(ty);
                    (
                        mutable.then(|| {
                            quote_spanned! {span=>
                                const _: () = ::core::assert!(
                                    <#binding_ty as ::miniextendr_api::TryFromSexp>::NATIVE_BORROW
                                        .is_some(),
                                    "`coerce` on a `&mut` parameter needs its `TryFromSexp` impl to \
                                     declare `NATIVE_BORROW`: the wrapper's alias check reads it \
                                     before any reference exists"
                                );
                            }
                        }),
                        quote_spanned! {span=>
                            unsafe { <#binding_ty as ::miniextendr_api::TryFromSexp>::__mx_read(#sexp_ident) }
                        },
                        binding_ty,
                    )
                }
            };
            let stmt = Self::conversion_stmt(try_expr, &ctx, ident, &binding_ty, span);
            return vec![quote! { #declared #stmt }];
        }

        // `&str` normally returned above, borrowed in place. A `&str` with
        // choices decodes into owned storage and borrows that.
        let owned_ident = quote::format_ident!("__owned_{}", plain, span = binding_span);
        if (matches!(ty, syn::Type::Reference(_)) || layered_choice.is_some())
            && !self.match_arg_several_ok_params.contains(&param_name)
            && let Some((owned_ty, borrow_expr)) = owned_string_storage(ty, &owned_ident)
        {
            // The borrow is of a local copy, so it can't be `'static` either.
            if let Some(stmt) = crate::type_inspect::static_rooted_view_binding(ident, ty) {
                return vec![stmt];
            }
            let span = ty.span();
            // Preserve the existing decoder for a string with choices, but
            // decode into owned storage. Diagnostics keep the author's type.
            let try_expr = if let Some(leaf) = layered_choice {
                layered_choice_expr(&owned_ty, leaf.clone(), sexp_ident, span, None)
            } else {
                quote_spanned! {span=>
                    unsafe { ::miniextendr_api::TryFromSexp::__mx_read(#sexp_ident) }
                }
            };
            let owned_stmt = Self::conversion_stmt(try_expr, &ctx, &owned_ident, &owned_ty, span);
            let bound_ty = crate::type_inspect::erase_lifetimes(ty);
            let borrow_stmt = quote_spanned! {span=>
                let #ident: #bound_ty = #borrow_expr;
            };
            return vec![owned_stmt, borrow_stmt];
        }

        // `LazyDots` (#1892): the R wrapper passes its own frame,
        // `environment()`, at the position of `...`; the marker reads the
        // dots from it and never goes through `TryFromSexp`. Bound in every
        // context: each promise carries its own environment, so the frame of
        // a class method's wrapper serves as well as a standalone function's.
        if crate::type_inspect::is_lazy_dots_marker(ty) {
            let span = ty.span();
            let bound_ty = crate::type_inspect::erase_lifetimes(ty);
            // SAFETY (of the emitted `unsafe`): on the R main thread inside the
            // wrapper's with_r_unwind_protect closure; `.Call()` roots the
            // frame for the call, and the marker borrows the argument.
            let stmt = quote_spanned! {span=>
                let #ident: #bound_ty =
                    unsafe { ::miniextendr_api::LazyDots::__mx_from_wrapper_arg(&#sexp_ident) };
            };
            return vec![stmt];
        }

        // `Quoted` / `Quosure` (#1835): the R wrapper passes the argument
        // unevaluated, behind the missing-argument sentinel; it never goes
        // through `TryFromSexp`.
        if let Some(param) = crate::type_inspect::unevaluated_param(ty) {
            let call = crate::naming::call_slot_ident();
            return vec![Self::unevaluated_binding(
                ident,
                sexp_ident,
                &r_name,
                ty.span(),
                param,
                quote!(::core::option::Option::Some(#call)),
            )];
        }

        match ty {
            // Unit type: ()
            // Note: We never generate `mut` on conversion bindings - the user's function
            // has its own parameter binding that will be `mut` if they specified it.
            syn::Type::Tuple(t) if t.elems.is_empty() => {
                let stmt = quote! { let #ident = (); };
                vec![stmt]
            }

            // Reference types: &T, &mut T
            syn::Type::Reference(r) => {
                let param_name = crate::naming::ident_name(ident);
                let is_dots = matches!(
                    r.elem.as_ref(),
                    syn::Type::Path(tp)
                        if tp.path.segments.last()
                            .map(|s| s.ident == "Dots")
                            .unwrap_or(false)
                );
                let is_slice = matches!(r.elem.as_ref(), syn::Type::Slice(_));

                // &[T] / &mut [T] with match_arg + several_ok:
                // two-phase: pre-call Vec<T>, in-call borrow
                if is_slice
                    && self
                        .match_arg_several_ok_params
                        .contains(&param_name.to_string())
                    && let Some((crate::SeveralOkContainer::BorrowedSlice, inner_ty)) =
                        crate::classify_several_ok_container(ty)
                {
                    let is_mut = r.mutability.is_some();
                    let storage_ident =
                        quote::format_ident!("__storage_{}", plain, span = binding_span);
                    let vec_ty: syn::Type = syn::parse_quote!(::std::vec::Vec<#inner_ty>);
                    let span = ty.span();
                    let try_expr = quote_spanned! {span=>
                        ::miniextendr_api::match_arg_vec_from_sexp::<#inner_ty>(#sexp_ident)
                    };
                    // Emit owned Vec<T> binding.
                    // For &mut [T] the storage binding needs `mut`.
                    let owned_stmt = if is_mut {
                        // Need `let mut storage_ident: vec_ty = ...`; inline the mut variant.
                        let err_arm = conversion_err_arm(&ctx, span);
                        quote_spanned! {span=>
                            let mut #storage_ident: #vec_ty = match #try_expr {
                                ::core::result::Result::Ok(__mx_ok) => __mx_ok,
                                #err_arm
                            };
                        }
                    } else {
                        Self::conversion_stmt(try_expr, &ctx, &storage_ident, &vec_ty, span)
                    };
                    let borrow_stmt = if is_mut {
                        quote_spanned! {span=>
                            let #ident: #ty = &mut #storage_ident;
                        }
                    } else {
                        quote_spanned! {span=>
                            let #ident: #ty = &#storage_ident;
                        }
                    };
                    return vec![owned_stmt, borrow_stmt];
                }

                if is_dots {
                    // &Dots: create wrapper with storage (main thread only - requires SEXP)
                    let storage_ident =
                        quote::format_ident!("{}_storage", plain, span = binding_span);
                    let stmt = quote! {
                        let #storage_ident = ::miniextendr_api::dots::Dots { inner: #sexp_ident };
                        let #ident = &#storage_ident;
                    };
                    vec![stmt]
                } else if is_slice {
                    // Mutable slices (and shared ones with choices) use TryFromSexp.
                    // Annotate the binding with the lifetime-erased type
                    // (`&'a [T]` → `&'_ [T]`):
                    // the user's lifetime need not be in scope, and the `Err` arm's
                    // probe needs the error type named.
                    let span = ty.span();
                    let (try_expr, binding_ty) = try_from_sexp(
                        target.as_ref(),
                        sexp_ident,
                        crate::type_inspect::erase_lifetimes(ty),
                        span,
                    );
                    let stmt = Self::conversion_stmt(try_expr, &ctx, ident, &binding_ty, span);
                    vec![stmt]
                } else {
                    // &T for other types: use TryFromSexp for the reference type.
                    let span = ty.span();
                    let (try_expr, binding_ty) =
                        try_from_sexp(target.as_ref(), sexp_ident, ty.clone(), span);
                    let stmt = Self::conversion_stmt(try_expr, &ctx, ident, &binding_ty, span);
                    vec![stmt]
                }
            }

            // All other types
            _ => {
                let param_name = crate::naming::ident_name(ident);

                // Strict mode: use checked input helpers for lossy types. A
                // rejected input is the same argument error as any other
                // conversion failure (#1594), worded against what strict
                // accepts (`a single whole number`).
                if let Some(strict_expr) =
                    self.conversion(&param_name)
                        .strict_input(self.strict, ty, sexp_ident)
                {
                    let span = ty.span();
                    let strict_ctx = ArgContext::strict(&r_name, ty);
                    let stmt = Self::conversion_stmt(strict_expr, &strict_ctx, ident, ty, span);
                    return vec![stmt];
                }

                // A choice under `Missing` / `Option` / `Either` layers (#1473,
                // #1551): decoded layer by layer, outermost first. Under an
                // `Either<.., R>` layer, a value `R` refuses is reported against
                // the whole parameter, in the words of its `@param` line, and an
                // `R` that reads only character input is a compile error.
                if let Some((_, leaf)) = self
                    .layered_choice_params
                    .iter()
                    .find(|(name, _)| *name == param_name)
                {
                    let span = ty.span();
                    let prepared = self
                        .prepared_params
                        .contains(&param_name)
                        .then(|| prepared_binding(ident));
                    let try_expr =
                        layered_choice_expr(ty, leaf.clone(), sexp_ident, span, prepared);
                    let choice_ctx = ArgContext::either_choice(&r_name, ty, leaf);
                    let stmt = Self::conversion_stmt(
                        try_expr,
                        choice_ctx.as_ref().unwrap_or(&ctx),
                        ident,
                        ty,
                        span,
                    );
                    let mut stmts = either_arm_guards(&param_name, ty);
                    if crate::type_inspect::choice_layers(ty)
                        .either_right
                        .is_some()
                    {
                        let scope = choice_scope();
                        stmts.push(quote! { let #scope = (); });
                    }
                    stmts.push(stmt);
                    return stmts;
                }

                // match_arg + several_ok: use match_arg_vec_from_sexp for container types
                if self
                    .match_arg_several_ok_params
                    .contains(&param_name.to_string())
                    && let Some((container, inner_ty)) = crate::classify_several_ok_container(ty)
                {
                    let span = ty.span();
                    match container {
                        crate::SeveralOkContainer::Vec => {
                            let try_expr = quote_spanned! {span=>
                                ::miniextendr_api::match_arg_vec_from_sexp::<#inner_ty>(#sexp_ident)
                            };
                            let stmt = Self::conversion_stmt(try_expr, &ctx, ident, ty, span);
                            return vec![stmt];
                        }
                        crate::SeveralOkContainer::BoxedSlice => {
                            let try_expr = quote_spanned! {span=>
                                ::miniextendr_api::match_arg_vec_from_sexp::<#inner_ty>(#sexp_ident)
                                    .map(|v| v.into_boxed_slice())
                            };
                            let stmt = Self::conversion_stmt(try_expr, &ctx, ident, ty, span);
                            return vec![stmt];
                        }
                        crate::SeveralOkContainer::Array(n) => {
                            let span = ty.span();
                            // First extract the Vec via match_arg_vec_from_sexp (handles
                            // match_arg validation + error reporting), then the array
                            // conversion, whose only failure is the selection length:
                            // an argument error like any other (#1591).
                            let vec_ty: syn::Type = syn::parse_quote!(::std::vec::Vec<#inner_ty>);
                            let vec_ident =
                                quote::format_ident!("__vec_{}", plain, span = binding_span);
                            let try_expr = quote_spanned! {span=>
                                ::miniextendr_api::match_arg_vec_from_sexp::<#inner_ty>(#sexp_ident)
                            };
                            let vec_stmt =
                                Self::conversion_stmt(try_expr, &ctx, &vec_ident, &vec_ty, span);
                            let len_ctx = ArgContext {
                                prefix: format!("'{r_name}' must be of length {n}"),
                                expected_known: true,
                                ..ctx.clone()
                            };
                            let len_arm = conversion_err_arm(&len_ctx, span);
                            let arr_stmt = quote_spanned! {span=>
                                let #ident: #ty = match <[#inner_ty; #n]>::try_from(#vec_ident)
                                    .map_err(|__mx_vec| ::std::format!("got length {}", __mx_vec.len()))
                                {
                                    ::core::result::Result::Ok(__mx_ok) => __mx_ok,
                                    #len_arm
                                };
                            };
                            return vec![vec_stmt, arr_stmt];
                        }
                        crate::SeveralOkContainer::BorrowedSlice => {
                            let storage_ident =
                                quote::format_ident!("__storage_{}", plain, span = binding_span);
                            let vec_ty: syn::Type = syn::parse_quote!(::std::vec::Vec<#inner_ty>);
                            let try_expr = quote_spanned! {span=>
                                ::miniextendr_api::match_arg_vec_from_sexp::<#inner_ty>(#sexp_ident)
                            };
                            let owned_stmt = Self::conversion_stmt(
                                try_expr,
                                &ctx,
                                &storage_ident,
                                &vec_ty,
                                span,
                            );
                            let borrow_stmt = quote_spanned! {span=>
                                let #ident: #ty = &#storage_ident;
                            };
                            return vec![owned_stmt, borrow_stmt];
                        }
                    }
                }

                let should_coerce = self.should_coerce(&param_name);
                let coercion_mapping = if should_coerce {
                    CoercionMapping::from_type(ty)
                } else {
                    None
                };

                let span = ty.span();
                let stmt = match coercion_mapping {
                    Some(mapping) => {
                        let try_expr = match mapping.coerced_type() {
                            // Numeric coercion uses the regular converter, including
                            // for Missing<T>. A numeric name may resolve to an alias.
                            None => {
                                let read = quote_spanned! {span=>
                                    unsafe { ::miniextendr_api::TryFromSexp::__mx_read(#sexp_ident) }
                                };
                                return vec![
                                    Self::conversion_stmt(read, &ctx, ident, ty, span),
                                    bind_call(ident),
                                ];
                            }
                            Some(coerced) => {
                                let read = quote_spanned! {span=>
                                    <#coerced as ::miniextendr_api::from_r::TryFromSexpCoerced>::try_from_sexp_coerced
                                };
                                let present = crate::miniextendr_fn::get_missing_inner_type(ty);
                                // A `Nullable<T>` reads through the `Option<T>`
                                // helper, then wraps its value (#2294).
                                let nullable =
                                    crate::type_inspect::nullable_inner_type(present.unwrap_or(ty))
                                        .is_some();
                                let call = |sexp: &dyn quote::ToTokens| {
                                    let call = quote_spanned! {span=> #read(#sexp) };
                                    if nullable {
                                        crate::type_inspect::OptionalSpelling::Nullable
                                            .wrap_ok(call)
                                    } else {
                                        call
                                    }
                                };
                                if present.is_none() {
                                    call(sexp_ident)
                                } else {
                                    let read = if nullable {
                                        let arg = syn::Ident::new(
                                            "__mx_sexp",
                                            proc_macro2::Span::mixed_site(),
                                        );
                                        let value = call(&arg);
                                        quote_spanned! {span=> |#arg| #value }
                                    } else {
                                        read
                                    };
                                    quote_spanned! {span=>
                                        ::miniextendr_api::missing::__mx_missing_or(
                                            #sexp_ident,
                                            #read,
                                        )
                                    }
                                }
                            }
                        };
                        Self::conversion_stmt(try_expr, &ctx, ident, ty, span)
                    }
                    None => {
                        let (try_expr, binding_ty) = if self.prepared_params.contains(&param_name) {
                            debug_assert!(self.converts_plainly(pat_type));
                            prepared_conversion(
                                target.as_ref(),
                                ident,
                                sexp_ident,
                                ty.clone(),
                                span,
                            )
                        } else {
                            try_from_sexp(target.as_ref(), sexp_ident, ty.clone(), span)
                        };
                        // `ty: TryFromSexp` here, so a failure can ask the
                        // type what it declares.
                        let declared = match &target {
                            Some(target) => ctx.with_inferred(target),
                            None => ctx.with_declared(ty),
                        };
                        // A dense numeric reader cannot hand the body a
                        // missing value. Translate its NA failure to the
                        // ordinary `no_na` condition, keeping custom text
                        // and the formal and call of this entry.
                        let no_na = self
                            .no_na_params
                            .iter()
                            .find(|(name, _)| *name == param_name);
                        let try_expr = if crate::r_preconditions::is_dense_numeric(ty) {
                            let message = crate::r_preconditions::no_na_message(
                                &r_name,
                                ty,
                                no_na.and_then(|(_, message)| message.as_deref()),
                            );
                            let missing = quote_spanned! {span=>
                                ::core::matches!(&__mx_dense_result, ::core::result::Result::Err(
                                    ::miniextendr_api::from_r::SexpError::Na(_)
                                ))
                            };
                            let check = na_refusal_stmt(missing, &r_name, &message, span);
                            quote_spanned! {span=> {
                                let __mx_dense_result = #try_expr;
                                #check
                                __mx_dense_result
                            }}
                        } else {
                            try_expr
                        };
                        let stmt =
                            Self::conversion_stmt(try_expr, &declared, ident, &binding_ty, span);
                        // `ty: TryFromSexp` is proven here, so a `no_na`
                        // parameter's value can be asked after the binding.
                        if let Some((_, message)) = no_na {
                            let message = crate::r_preconditions::no_na_message(
                                &r_name,
                                ty,
                                message.as_deref(),
                            );
                            // An `Either` has no R guard: the arm it converted
                            // to reads the input instead. The input is bound
                            // first, since the conversion binding may shadow
                            // it (a C wrapper can keep the parameter's name).
                            if crate::r_preconditions::no_na_checked_after_conversion(ty) {
                                let input = quote::format_ident!(
                                    "__no_na_input_{}",
                                    plain,
                                    span = binding_span
                                );
                                let bind = quote_spanned! {span=>
                                    let #input = #sexp_ident;
                                };
                                let check =
                                    no_na_value_stmt(ident, Some(&input), &r_name, &message, span);
                                return vec![bind, stmt, check];
                            }
                            let check = no_na_value_stmt(ident, None, &r_name, &message, span);
                            return vec![stmt, check];
                        }
                        stmt
                    }
                };
                vec![stmt]
            }
        }
    }

    /// Generate conversion statements for all parameters in a function signature.
    ///
    /// Iterates over `inputs` (the function's parameter list) paired with `sexp_idents`
    /// (the corresponding SEXP variable names), calling [`build_conversion`](Self::build_conversion)
    /// for each typed parameter. Receiver parameters (`self`) are silently skipped.
    ///
    /// Returns a flat list of all conversion statements, in parameter order.
    pub fn build_conversions(
        &self,
        inputs: &syn::punctuated::Punctuated<syn::FnArg, syn::token::Comma>,
        sexp_idents: &[syn::Ident],
    ) -> Vec<TokenStream> {
        let mut all_statements = Vec::new();

        for (arg, sexp_ident) in inputs.iter().zip(sexp_idents.iter()) {
            if let syn::FnArg::Typed(pat_type) = arg {
                let statements = self.build_conversion(pat_type, sexp_ident);
                all_statements.extend(statements);
            }
        }

        all_statements
    }
}

impl Default for RustConversionBuilder {
    fn default() -> Self {
        Self::new()
    }
}

/// `TryFromSexp` on `sexp_ident`, and the type its binding names: `ty`, or
/// for a copied trait signature (#2123) `_`, with the conversion through the
/// witness `target` inferred from the concrete method, so a declaration-local
/// type is never spelled in the impl's module.
fn try_from_sexp(
    target: Option<&syn::Ident>,
    sexp_ident: &syn::Ident,
    ty: syn::Type,
    span: proc_macro2::Span,
) -> (TokenStream, syn::Type) {
    match target {
        Some(target) => (
            quote_spanned! {span=> unsafe { #target.convert(#sexp_ident) } },
            syn::parse_quote!(_),
        ),
        None => (
            quote_spanned! {span=> unsafe { ::miniextendr_api::TryFromSexp::__mx_read(#sexp_ident) } },
            ty,
        ),
    }
}

/// The binding of a parameter's prepared state between its alias check and
/// its conversion (#1504). Mixed-site, like every conversion temporary.
pub(crate) fn prepared_binding(ident: &syn::Ident) -> syn::Ident {
    quote::format_ident!(
        "__mx_prepared_{}",
        crate::naming::unraw(ident),
        span = proc_macro2::Span::mixed_site()
    )
}

/// Shared across prepared inputs. Only arguments that select an arm or
/// retain transient children initialize it. It lives through the call.
pub(crate) fn preparation_roots() -> syn::Ident {
    syn::Ident::new("__mx_preparation_roots", proc_macro2::Span::mixed_site())
}

/// How the alias check prepares one argument (#1504).
pub(crate) struct Preparation {
    /// The binding of its prepared state ([`prepared_binding`]), which its
    /// conversion reads.
    pub(crate) binding: syn::Ident,
    /// The expression that prepares it.
    pub(crate) prepare: TokenStream,
}

/// The alias check of a wrapper or trait shim with preparable arguments
/// (#1504), in two passes:
///
/// 1. `assert_or_select` checks `metadata` (every `Either` taken with both
///    arms). It marks an `Either` involved in a conflict, and any argument
///    that borrows children from an ALTREP list, with or without a conflict.
/// 2. Each marked argument is prepared (its `(index, preparation)` in
///    `preparations`): the conversion runs up to the point where it would
///    build a native reference, which tells its arm. Its metadata becomes
///    what that arm borrows, and `assert_prepared` checks the selected inputs.
///
/// The bindings are declared before the check, `Unprepared`, for the
/// arguments' conversions to read. `NativeBorrow::may_prepare` on each
/// argument's metadata, a constant except for a copied trait signature,
/// gates its preparation. Without a mark, the second pass doesn't run.
pub(crate) fn two_pass_alias_guard(
    metadata: &[TokenStream],
    args: &[TokenStream],
    preparations: &[(usize, Preparation)],
) -> TokenStream {
    let span = proc_macro2::Span::mixed_site();
    let borrows = syn::Ident::new("__miniextendr_native_borrows", span);
    let native_args = syn::Ident::new("__miniextendr_native_args", span);
    let select = syn::Ident::new("__miniextendr_select", span);
    let inputs = syn::Ident::new("__mx_selected_inputs", span);
    let roots = preparation_roots();
    let count = metadata.len();
    // `Prepared` has no `TryFromSexp` bound: a type without one is reported
    // once, at the type, by its preparation, metadata and conversion.
    let declarations = preparations.iter().map(|(_, Preparation { binding, .. })| {
        quote! {
            let mut #binding = ::miniextendr_api::from_r::prepared::Prepared::Unprepared;
        }
    });
    // One slot, not just one preparable argument: a second, non-preparable
    // slot may still conflict. Keep the metadata gate in the wrapper so an
    // owned input needs neither a scope nor its cleanup, even on unwind.
    if let ([declared], [arg], [(0, prep)]) = (metadata, args, preparations) {
        let Preparation { binding, prepare } = prep;
        return quote! {
            let #roots;
            #(#declarations)*
            {
                let #borrows = [#declared];
                if ::miniextendr_api::from_r::borrow::needs_guard(&#borrows) {
                    let #native_args = #arg;
                    // SAFETY: the wrapper or shim roots the input inside its
                    // unwind boundary. The scope outlives the conversion and call.
                    if unsafe { ::miniextendr_api::from_r::borrow::select_one(#native_args, #borrows[0]) } {
                        #roots = unsafe { ::miniextendr_api::gc_protect::ProtectScope::new() };
                        #binding = #prepare;
                        unsafe { #binding.assert_one(#native_args, #borrows[0]) };
                    }
                }
            }
        };
    }
    let selects = preparations.iter().map(|(index, _)| {
        let declared = &metadata[*index];
        quote! { ::miniextendr_api::from_r::NativeBorrow::may_prepare(#declared) }
    });
    let prepares = preparations
        .iter()
        .map(|(index, Preparation { binding, prepare })| {
            let declared = &metadata[*index];
            quote! {
                if ::miniextendr_api::from_r::NativeBorrow::may_prepare(#declared) && #select[#index] {
                    #binding = #prepare;
                    #borrows[#index] = ::miniextendr_api::from_r::prepared::Prepared::borrow(
                        &#binding,
                        #borrows[#index],
                    );
                    #inputs[#index] = ::miniextendr_api::from_r::prepared::Prepared::selected(&#binding);
                }
            }
        });
    quote! {
        let #roots;
        #(#declarations)*
        {
            let mut #borrows = [#(#metadata),*];
            if ::miniextendr_api::from_r::borrow::needs_guard(&#borrows) {
                let #native_args = [#(#args),*];
                if #(#selects)||* {
                    // SAFETY: the arguments are rooted on R's main thread for
                    // the call, and every allocating traversal (and each
                    // preparation) runs inside R unwind protection.
                    let #select = unsafe {
                        ::miniextendr_api::from_r::borrow::assert_or_select(#native_args, #borrows)
                    };
                    if <[bool]>::contains(&#select, &true) {
                        #roots = unsafe { ::miniextendr_api::gc_protect::ProtectScope::new() };
                        let mut #inputs = [::core::option::Option::None; #count];
                        #(#prepares)*
                        // SAFETY: as above. The selected children stay rooted
                        // in the wrapper throughout conversion and the call.
                        unsafe {
                            ::miniextendr_api::from_r::borrow::assert_prepared(
                                #native_args,
                                #borrows,
                                #inputs,
                            );
                        }
                    }
                } else {
                    // SAFETY: as above.
                    unsafe {
                        ::miniextendr_api::from_r::borrow::assert_no_aliases(#native_args, #borrows);
                    }
                }
            }
        }
    }
}

/// Retain the checked children of a rooted list for the call.
pub(crate) fn rooted_preparation(
    ty: &syn::Type,
    target: Option<&syn::Ident>,
    input: &TokenStream,
) -> TokenStream {
    let span = ty.span();
    if let Some(target) = target {
        quote_spanned! {span=> unsafe { #target.retain(#input) } }
    } else {
        let ty = crate::type_inspect::erase_lifetimes(ty);
        quote_spanned! {span=> unsafe { ::miniextendr_api::from_r::prepared::retain::<#ty>(#input) } }
    }
}

/// Read the retained list, or the original root if no preparation was needed.
pub(crate) fn rooted_conversion(
    ty: &syn::Type,
    target: Option<&syn::Ident>,
    prepared: &syn::Ident,
    root: &TokenStream,
) -> (TokenStream, syn::Type) {
    let span = ty.span();
    if let Some(target) = target {
        (
            quote_spanned! {span=> unsafe { #target.convert_rooted(#prepared, #root) } },
            syn::parse_quote!(_),
        )
    } else {
        let ty = crate::type_inspect::erase_lifetimes(ty);
        (
            quote_spanned! {span=> unsafe { ::miniextendr_api::from_r::prepared::convert_rooted::<#ty>(#prepared, #root) } },
            ty,
        )
    }
}

/// Limit an inferred or aliased borrow to this wrapper. In particular a generic
/// parameter with a `'static` bound must fail even without a literal `'static`
/// in its argument type. A named local avoids promotion of `&()` to static.
pub(crate) fn bind_call(ident: &syn::Ident) -> TokenStream {
    let scope = quote::format_ident!(
        "__mx_scope_{}",
        crate::naming::unraw(ident),
        span = proc_macro2::Span::mixed_site()
    );
    let expr = bind_call_expr(
        ident,
        &scope,
        quote!(::miniextendr_api::trait_abi::signature::Argument),
    );
    quote! {
        let #scope = ();
        let #ident = #expr;
    }
}

/// Bind a value and check its conversion proof together, so no unconstrained
/// copy of the value reaches the user function.
fn bind_call_expr(ident: &syn::Ident, scope: &syn::Ident, argument: TokenStream) -> TokenStream {
    quote! {{
        #[allow(unused_imports)]
        use ::miniextendr_api::from_r::__MxBindCall as _;
        ::miniextendr_api::from_r::__mx_require_call(
            #argument::of(&#ident)
                .__mx_bind_call(&#scope, #ident)
        )
    }}
}

fn choice_scope() -> syn::Ident {
    quote::format_ident!("__mx_choice_scope", span = proc_macro2::Span::mixed_site())
}

/// [`try_from_sexp`] of an argument whose alias check may have prepared it
/// (#1504): the conversion reads the [`prepared_binding`] the check left.
fn prepared_conversion(
    target: Option<&syn::Ident>,
    ident: &syn::Ident,
    sexp_ident: &syn::Ident,
    ty: syn::Type,
    span: proc_macro2::Span,
) -> (TokenStream, syn::Type) {
    let prepared = prepared_binding(ident);
    match target {
        Some(target) => (
            quote_spanned! {span=> unsafe { #target.convert_prepared(#prepared, #sexp_ident) } },
            syn::parse_quote!(_),
        ),
        None => {
            // The type is spelled, so a type without `TryFromSexp` is
            // reported at it, once, not again at the prepared binding.
            let erased = crate::type_inspect::erase_lifetimes(&ty);
            (
                quote_spanned! {span=>
                    unsafe { ::miniextendr_api::from_r::prepared::convert::<#erased>(#prepared, #sexp_ident) }
                },
                ty,
            )
        }
    }
}

/// The native borrow of a choice parameter (#1504): an `Either<T, R>` choice
/// (under `Missing` / `Option` layers too) borrows what `R` borrows, for
/// input other than character or factor. Read through `EitherArmProbe`, so
/// an `R` without `TryFromSexp` adds no error of its own. `None` without an
/// `Either` layer: a choice is owned.
fn choice_native_borrow(ty: &syn::Type) -> Option<TokenStream> {
    let right = crate::type_inspect::choice_layers(ty).either_right?;
    let right = crate::type_inspect::erase_lifetimes(right);
    Some(quote! {{
        #[allow(unused_imports)]
        use ::miniextendr_api::match_arg::EitherArmProbeFallback as _;
        ::miniextendr_api::match_arg::EitherArmProbe::<#right>::CHOICE_NATIVE_BORROW
    }})
}

// region: layered choice parameters

/// Where the innermost value of a layered choice parameter comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChoiceLeaf {
    /// A scalar `match_arg` type (`T: MatchArg`), decoded with
    /// `match_arg_from_sexp::<T>`.
    MatchArg,
    /// A `match_arg` + `several_ok` container (`Vec<T>` / `Box<[T]>`),
    /// decoded with `match_arg_vec_from_sexp::<T>`: under `Missing<..>`, or
    /// on the left of an `Either<.., R>` (#1612).
    MatchArgSeveral,
    /// The string type of a `choices(...)` parameter, decoded with its own
    /// `TryFromSexp` (the R prelude already matched it against the list).
    Literal {
        /// The choice list, which the argument error of an `Either<.., R>`
        /// parameter names.
        choices: Vec<String>,
        /// The spellings to list after the choices on a conversion error.
        aliases: Vec<crate::choice_aliases::Alias>,
        /// `several_ok`: one or more of the choices.
        several: bool,
    },
}

/// A layer around a choice parameter's value, outermost first.
enum ChoiceLayer<'a> {
    /// `Missing<..>`: the missing-argument sentinel is `Missing::Absent`.
    Missing,
    /// `Option<..>` (or `Nullable<..>`, spelled as this says, #2294): `NULL`
    /// is `None`.
    Null(crate::type_inspect::OptionalSpelling),
    /// `Either<.., R>`: character or factor input is the choice (`Left`),
    /// anything else converts to `R` (`Right`).
    Either(&'a syn::Type, Option<syn::Ident>),
}

/// The decoding expression for a choice parameter of type `ty` whose value
/// sits under `Missing` / `Option` / `Either` layers (#1473, #1551), applied
/// to the `SEXP` binding `sexp`. Each layer is one `miniextendr_api::match_arg_*`
/// helper that takes the decoder of the layers below it, so
/// `Missing<Option<Mode>>` becomes
///
/// ```ignore
/// ::miniextendr_api::match_arg_missing_or(sexp, ::miniextendr_api::match_arg_option_from_sexp::<Mode>)
/// ```
///
/// `Either<Route, DataFrame>` becomes
///
/// ```ignore
/// ::miniextendr_api::match_arg_either_or::<_, DataFrame, _>(sexp, ::miniextendr_api::match_arg_from_sexp::<Route>)
/// ```
///
/// and a `several_ok` list with another kind of value (#1612),
/// `Either<Vec<Fill>, DataFrame>`, becomes
///
/// ```ignore
/// ::miniextendr_api::match_arg_either_or::<_, DataFrame, _>(sexp, ::miniextendr_api::match_arg_vec_from_sexp::<Fill>)
/// ```
fn layered_choice_expr(
    ty: &syn::Type,
    leaf: ChoiceLeaf,
    sexp: &syn::Ident,
    span: proc_macro2::Span,
    prepared: Option<syn::Ident>,
) -> TokenStream {
    let layers = crate::type_inspect::choice_layers(ty);
    let mut wraps = Vec::new();
    if layers.missing {
        wraps.push(ChoiceLayer::Missing);
    }
    if let Some(spelling) = layers.nullable {
        wraps.push(ChoiceLayer::Null(spelling));
    }
    if let Some(right) = layers.either_right {
        wraps.push(ChoiceLayer::Either(right, prepared));
    }
    let value = LayeredValue::new(layers.value, leaf);
    let expr = value.apply(&wraps, &quote! { #sexp });
    quote_spanned! {span=> #expr }
}

/// The four borrowed character shapes supported by the raw converters, with
/// the owned type each decodes into and the borrow of that storage. Do not
/// generalize this to arbitrary list nesting, which has different conversion
/// and rooting requirements (#1427).
fn owned_string_storage(ty: &syn::Type, storage: &syn::Ident) -> Option<(syn::Type, TokenStream)> {
    let vector_element = match ty {
        syn::Type::Path(path) if path.qself.is_none() => path
            .path
            .segments
            .last()
            .filter(|seg| seg.ident == "Vec")
            .and_then(crate::type_inspect::first_type_argument),
        _ => None,
    };
    let element = vector_element.unwrap_or(ty);
    let nullable_scalar =
        vector_element.is_none() && crate::type_inspect::nullable_inner_type(element).is_some();
    let optional_element = if vector_element.is_none() {
        crate::type_inspect::optional_inner_type(element)
    } else {
        crate::type_inspect::option_inner_type(element)
    };
    let syn::Type::Reference(reference) = optional_element.unwrap_or(element) else {
        return None;
    };
    if reference.mutability.is_some()
        || !matches!(reference.elem.as_ref(), syn::Type::Path(path) if path.path.is_ident("str"))
    {
        return None;
    }
    Some(
        match (vector_element.is_some(), optional_element.is_some()) {
            (false, false) => (
                syn::parse_quote!(::std::string::String),
                quote!(::std::string::String::as_str(&#storage)),
            ),
            (false, true) => (
                syn::parse_quote!(::core::option::Option<::std::string::String>),
                if nullable_scalar {
                    quote!(::miniextendr_api::Nullable(::core::option::Option::as_deref(&#storage)))
                } else {
                    quote!(::core::option::Option::as_deref(&#storage))
                },
            ),
            (true, false) => (
                syn::parse_quote!(::std::vec::Vec<::std::string::String>),
                quote!(::core::iter::Iterator::collect(::core::iter::Iterator::map(
                    ::core::iter::IntoIterator::into_iter(&#storage),
                    ::std::string::String::as_str,
                ))),
            ),
            (true, true) => (
                syn::parse_quote!(::std::vec::Vec<::core::option::Option<::std::string::String>>),
                quote!(::core::iter::Iterator::collect(::core::iter::Iterator::map(
                    ::core::iter::IntoIterator::into_iter(&#storage),
                    ::core::option::Option::as_deref,
                ))),
            ),
        },
    )
}

/// Use precisely the same leaves for the assertions and the borrow binder.
/// The whole nested `Either` reads only character input if both sides do,
/// but the guard rejects even a single character-only leaf.
fn either_arm_leaves(ty: &syn::Type) -> Vec<&syn::Type> {
    fn leaves<'a>(ty: &'a syn::Type, out: &mut Vec<&'a syn::Type>) {
        match crate::type_inspect::either_arms(ty) {
            Some((left, right)) => {
                leaves(left, out);
                leaves(right, out);
            }
            None => out.push(ty),
        }
    }

    let mut arms = Vec::new();
    leaves(ty, &mut arms);
    arms
}

fn choice_argument(right: &syn::Type) -> TokenStream {
    let arms = either_arm_leaves(right);
    quote! {
        ::miniextendr_api::match_arg::ChoiceArgument::<{
            #[allow(unused_imports)]
            use ::miniextendr_api::match_arg::EitherArmProbeFallback as _;
            #(::miniextendr_api::match_arg::EitherArmProbe::<#arms>::CHARACTER_ONLY)||*
        }>
    }
}

/// One compile-time assertion per leaf of the `R` arm of an `Either` choice
/// parameter `param` of type `ty` (nested `Either`s on the `R` side peeled):
/// compilation fails when the leaf's `TryFromSexp` is `CHARACTER_ONLY`, since
/// the choice check never sends character or factor input there. Read
/// through `EitherArmProbe`, so a leaf without `TryFromSexp` adds no error of
/// its own. Empty without an `Either` layer.
///
/// Each guard is a block holding only items (the fallback trait import and a
/// `const _` assertion), spanned on the leaf: the assertion is evaluated by
/// `cargo check` too, and the error points at the arm.
fn either_arm_guards(param: &str, ty: &syn::Type) -> Vec<TokenStream> {
    let Some(right) = crate::type_inspect::choice_layers(ty).either_right else {
        return Vec::new();
    };
    let nested = crate::type_inspect::either_arms(right).is_some();
    either_arm_leaves(right)
        .into_iter()
        .map(|leaf| {
            let shown = crate::type_inspect::type_display(leaf);
            let arm = if nested {
                format!(
                    "the other arm's `{shown}` (in `{}`)",
                    crate::type_inspect::type_display(right)
                )
            } else {
                format!("the other arm `{shown}`")
            };
            let message = format!(
                "`Either` choice parameter `{param}`: {arm} reads only character or factor \
                 input, and the choice check sends every character or factor argument to the \
                 choice arm, so at most NULL can reach `{shown}`. Give that arm a type that \
                 reads other input (a data frame, a number, a list); for a NULL alternative, \
                 declare the parameter as `Option<Either<..>>`."
            );
            // `assert!` reads a lone literal as a format string.
            let message = message.replace('{', "{{").replace('}', "}}");
            let probe = crate::type_inspect::erase_lifetimes(leaf);
            quote_spanned! {leaf.span()=>
                {
                    #[allow(unused_imports)]
                    use ::miniextendr_api::match_arg::EitherArmProbeFallback as _;
                    #[allow(clippy::assertions_on_constants)]
                    const _: () = ::core::assert!(
                        !::miniextendr_api::match_arg::EitherArmProbe::<#probe>::CHARACTER_ONLY,
                        #message
                    );
                }
            }
        })
        .collect()
}

/// The innermost value of a layered choice parameter.
struct LayeredValue {
    leaf: ChoiceLeaf,
    /// The decoded type: the `MatchArg` type of a scalar, the element type
    /// of a `several_ok` container, the string type of a `choices` value
    /// (lifetimes erased).
    choice_ty: syn::Type,
    /// A `Box<[T]>` container, converted from the decoded `Vec<T>`.
    boxed: bool,
}

impl LayeredValue {
    fn new(value: &syn::Type, leaf: ChoiceLeaf) -> Self {
        let (choice_ty, boxed) = match (&leaf, crate::classify_several_ok_container(value)) {
            (ChoiceLeaf::MatchArgSeveral, Some((container, inner))) => (
                inner.clone(),
                matches!(container, crate::SeveralOkContainer::BoxedSlice),
            ),
            _ => (crate::type_inspect::erase_lifetimes(value), false),
        };
        Self {
            leaf,
            choice_ty,
            boxed,
        }
    }

    /// `layers` over this value, decoding the argument `sexp`: the outermost
    /// layer's helper called on `sexp` with the decoder of the rest.
    fn apply(&self, layers: &[ChoiceLayer], sexp: &TokenStream) -> TokenStream {
        let t = &self.choice_ty;
        match layers {
            [] if self.boxed => quote! {
                ::miniextendr_api::match_arg_vec_from_sexp::<#t>(#sexp)
                    .map(::std::vec::Vec::into_boxed_slice)
            },
            [] => {
                let decoder = self.decoder(&[]);
                quote! { #decoder(#sexp) }
            }
            // `Option<T>` over a scalar choice (#1473) keeps its dedicated helper.
            [ChoiceLayer::Null(spelling)] if self.leaf == ChoiceLeaf::MatchArg => spelling
                .wrap_ok(quote! { ::miniextendr_api::match_arg_option_from_sexp::<#t>(#sexp) }),
            [first, rest @ ..] => {
                let inner = self.decoder(rest);
                match first {
                    ChoiceLayer::Missing => {
                        quote! { ::miniextendr_api::match_arg_missing_or(#sexp, #inner) }
                    }
                    ChoiceLayer::Null(spelling) => spelling
                        .wrap_ok(quote! { ::miniextendr_api::match_arg_null_or(#sexp, #inner) }),
                    ChoiceLayer::Either(right, prepared) => {
                        let right = crate::type_inspect::erase_lifetimes(right);
                        let decode = quote! {
                            unsafe { ::miniextendr_api::match_arg_either_or::<_, #right, _>(#sexp, #inner) }
                        };
                        let result = if let Some(prepared) = prepared {
                            quote! {{
                                #[allow(unused_imports)]
                                use ::miniextendr_api::match_arg::EitherArmProbeFallback as _;
                                unsafe { ::miniextendr_api::match_arg::EitherArmProbe::<#right>::convert(
                                    #prepared, #sexp, || #decode
                                ) }
                            }}
                        } else {
                            decode
                        };
                        // Only the right arm uses TryFromSexp. The chosen
                        // left side may not even implement that trait.
                        let value = quote::format_ident!(
                            "__mx_right",
                            span = proc_macro2::Span::mixed_site()
                        );
                        let bind = bind_call_expr(&value, &choice_scope(), choice_argument(&right));
                        quote! {
                            #result.map(|either| either.map_right(|#value| #bind))
                        }
                    }
                }
            }
        }
    }

    /// `layers` over this value as a decoder (`FnOnce(SEXP) -> Result<_, _>`):
    /// a function path where one exists, a closure otherwise.
    fn decoder(&self, layers: &[ChoiceLayer]) -> TokenStream {
        let t = &self.choice_ty;
        match (layers, &self.leaf) {
            ([], ChoiceLeaf::MatchArg) => {
                quote! { ::miniextendr_api::match_arg_from_sexp::<#t> }
            }
            ([], ChoiceLeaf::MatchArgSeveral) if !self.boxed => {
                quote! { ::miniextendr_api::match_arg_vec_from_sexp::<#t> }
            }
            ([], ChoiceLeaf::Literal { .. }) => {
                quote! { <#t as ::miniextendr_api::TryFromSexp>::try_from_sexp }
            }
            (
                [ChoiceLayer::Null(crate::type_inspect::OptionalSpelling::Option)],
                ChoiceLeaf::MatchArg,
            ) => {
                quote! { ::miniextendr_api::match_arg_option_from_sexp::<#t> }
            }
            _ => {
                let arg = quote! { __mx_sexp };
                let body = self.apply(layers, &arg);
                quote! { |#arg| #body }
            }
        }
    }
}

// endregion

// region: conversion-failure conditions

/// The R-facing context of one argument's conversion failure (#1591).
#[derive(Clone)]
struct ArgContext {
    /// The message prefix: `'<p>' must be <expected>` when the type has an
    /// R-facing expectation ([`crate::r_preconditions::conversion_expectation`]),
    /// `invalid '<p>' argument` otherwise. The error's reason follows it.
    prefix: String,
    /// Whether `prefix` states the expectation. Passed to the probe
    /// (`__mx_conversion_err_parts!(e, expected_known)`), so a built-in error's
    /// reason does not repeat it (`got character` rather than
    /// `expected integer, got character`).
    expected_known: bool,
    /// An expression yielding the expectation (a `String`) on the failure
    /// path, when the macro knows it but not its text: the choices of a
    /// `match_arg` type under an `Either<.., R>` layer come from
    /// `MatchArg::CHOICES`. Takes the place of `prefix`.
    expected_at_run_time: Option<TokenStream>,
    /// An expression yielding what the argument's type declares (an
    /// `Option<String>`) on the failure path, when the macro has no wording
    /// for it: set by [`ArgContext::with_declared`] where the binding
    /// converts with `TryFromSexp`, and tried before the error's own
    /// expectation ([`declared_expectation`]).
    declared: Option<TokenStream>,
    /// The R formal's name, `e$param`.
    r_name: String,
    /// The Rust type as written in the signature, `e$rust_type`: kept for the
    /// package author, out of the user-facing message.
    rust_type: String,
    /// Whether the value may be `NULL` (an `Option<_>`, under any `Missing`):
    /// an expectation the error supplies at run time then reads
    /// `NULL or <expected>`. Only used when `expected_known` is `false`.
    nullable: bool,
}

impl ArgContext {
    /// The context of parameter `r_name` of type `ty`; `coerced` when the
    /// `coerce` knob applies to it (the expectation widens with the gate).
    fn new(r_name: &str, ty: &syn::Type, coerced: bool) -> Self {
        Self::with_expectation(
            r_name,
            ty,
            crate::r_preconditions::conversion_expectation(ty, coerced),
        )
    }

    /// The context of a `strict` lossy-integer parameter (#1594): the
    /// expectation names what strict accepts, a whole number, since a
    /// logical, raw or fractional input is refused.
    fn strict(r_name: &str, ty: &syn::Type) -> Self {
        Self::with_expectation(
            r_name,
            ty,
            crate::r_preconditions::strict_conversion_expectation(ty),
        )
    }

    fn with_expectation(r_name: &str, ty: &syn::Type, expected: Option<String>) -> Self {
        let prefix = match &expected {
            Some(expected) => format!("'{r_name}' must be {expected}"),
            None => format!("invalid '{r_name}' argument"),
        };
        let value_ty = crate::miniextendr_fn::get_missing_inner_type(ty).unwrap_or(ty);
        Self {
            prefix,
            expected_known: expected.is_some(),
            expected_at_run_time: None,
            declared: None,
            r_name: r_name.to_string(),
            rust_type: crate::type_inspect::type_display(ty),
            nullable: crate::type_inspect::is_optional_type(value_ty),
        }
    }

    /// This context for a binding that converts `ty` with `TryFromSexp`: when
    /// the macro has no wording for the type, the failure path asks the type
    /// what it declares ([`declared_expectation`]). Only there is
    /// `ty: TryFromSexp` known; the other conversion paths (a `several_ok`
    /// `Vec<Mode>`, a coercion helper) may name a type that has no impl. An
    /// `impl Trait` type gets no lookup: it cannot name a path, and its
    /// binding is already the compile error.
    fn with_declared(&self, ty: &syn::Type) -> Self {
        let mut ctx = self.clone();
        if !ctx.expected_known && ctx.expected_at_run_time.is_none() && !names_impl_trait(ty) {
            ctx.declared = Some(declared_expectation(ty));
        }
        ctx
    }

    /// [`ArgContext::with_declared`] for a copied trait signature (#2123):
    /// the witness `target` names the type the method takes.
    fn with_inferred(&self, target: &syn::Ident) -> Self {
        let mut ctx = self.clone();
        if !ctx.expected_known && ctx.expected_at_run_time.is_none() {
            ctx.declared =
                Some(quote! { #target.expectation().map(::std::string::ToString::to_string) });
        }
        ctx
    }

    /// The context of a choice parameter of type `ty` decoded as `leaf`, when
    /// the type has an `Either<.., R>` layer; `None` otherwise. A value `R`
    /// refuses is reported against the whole parameter, in the words of its
    /// `@param` line: `'route' must be one of "oral", "bolus", or a data
    /// frame` (`one or more of` for `several_ok`, `, a data frame, or NULL`
    /// under `Option`). The choices are `MatchArg::CHOICES` for a `match_arg`
    /// type, followed by its listed `MatchArg::ALIASES` (`(or "po" for
    /// "oral")`, #2148), or the literal choices and their listed aliases.
    /// The `R` arm can declare its expectation when the macro
    /// doesn't recognize its type. Otherwise use its `@param` noun.
    fn either_choice(r_name: &str, ty: &syn::Type, leaf: &ChoiceLeaf) -> Option<Self> {
        let layers = crate::type_inspect::choice_layers(ty);
        let right = layers.either_right?;
        let noun = crate::type_inspect::r_value_noun(right);
        let alternatives = |text| {
            crate::miniextendr_fn::choice_alternatives_suffix(
                Some(text),
                layers.nullable.is_some(),
                "NULL",
            )
        };
        let suffix = if crate::r_preconditions::conversion_expectation(right, false).is_some() {
            let suffix = alternatives(&noun);
            quote! { #suffix }
        } else {
            // This branch runs only on a conversion error. The decoder
            // requires TryFromSexp for the right arm, including newtypes.
            let right = crate::type_inspect::erase_lifetimes(right);
            let template = alternatives("{}");
            quote! {
                &::std::format!(#template,
                    <#right as ::miniextendr_api::TryFromSexp>::R_EXPECTATION.unwrap_or(#noun))
            }
        };
        let (choices, aliases, several) = match leaf {
            ChoiceLeaf::Literal {
                choices,
                aliases,
                several,
            } => (
                quote! { &[#(#choices),*] },
                quote! { &[#(#aliases),*] },
                *several,
            ),
            ChoiceLeaf::MatchArg | ChoiceLeaf::MatchArgSeveral => {
                let choice_ty = LayeredValue::new(layers.value, leaf.clone()).choice_ty;
                (
                    quote! { <#choice_ty as ::miniextendr_api::MatchArg>::CHOICES },
                    quote! { <#choice_ty as ::miniextendr_api::MatchArg>::ALIASES },
                    *leaf == ChoiceLeaf::MatchArgSeveral,
                )
            }
        };
        Some(Self {
            expected_at_run_time: Some(quote! {
                ::miniextendr_api::match_arg::choice_expectation(#choices, #aliases, #several, #suffix)
            }),
            ..Self::with_expectation(r_name, ty, None)
        })
    }
}

/// The `Err` arm of a conversion binding: return the tagged
/// `kind = "conversion"` value. `__mx_conversion_err_parts!` takes the class
/// vector, message and data from an `RConditionData` error type, the
/// R-worded reason from a built-in conversion error and the `Display` text
/// otherwise; `conversion_condition_value` puts the context's prefix before
/// it, appends the crate's `conversion_error_class` and adds `e$param` and
/// `e$rust_type`.
fn conversion_err_arm(ctx: &ArgContext, span: proc_macro2::Span) -> TokenStream {
    let call = crate::naming::call_slot_ident();
    conversion_err_arm_with_call(ctx, &quote! { ::core::option::Option::Some(#call) }, span)
}

/// Trait shims have no R call slot. They return the same structured argument
/// error as C wrappers; a View re-panic attributes it to the consumer's call.
/// `read_ty` supplies TryFromSexp expectations when the conversion uses that
/// trait; rooted views instead derive their expectation from the error.
///
/// The class is the implementing package's, read when the conversion fails
/// (`registry::conversion_error_class`): a declaration's shims expand in the
/// declaring crate, but run in the package that implements the trait, and
/// raise what that package's own wrapper for the method raises.
pub(crate) fn shim_conversion_err_arm(
    name: &str,
    ty: &syn::Type,
    read_ty: Option<&syn::Type>,
    target: Option<&syn::Ident>,
) -> TokenStream {
    let mut ctx = ArgContext::new(name, ty, false);
    if let Some(target) = target {
        ctx = ctx.with_inferred(target);
    } else if let Some(read_ty) = read_ty {
        ctx = ctx.with_declared(read_ty);
    }
    conversion_err_arm_with_call(&ctx, &quote! { ::core::option::Option::None }, ty.span())
}

fn conversion_err_arm_with_call(
    ctx: &ArgContext,
    call: &TokenStream,
    span: proc_macro2::Span,
) -> TokenStream {
    let ArgContext {
        prefix,
        expected_known,
        expected_at_run_time,
        declared,
        r_name,
        rust_type,
        nullable,
    } = ctx;
    let expected = match expected_at_run_time {
        Some(expr) => Expected::RunTime(expr),
        None if *expected_known => Expected::Literal(prefix),
        None => Expected::FromError(declared.as_ref()),
    };
    let value = conversion_value_tokens(
        &ConversionSubject {
            expected,
            message: None,
            quoted: r_name,
            param: r_name,
            nullable: *nullable,
            rust_type,
        },
        call,
        span,
    );
    let err = crate::naming::conversion_error_ident();
    // SAFETY (of the emitted `unsafe`): the arm runs inside the wrapper's
    // with_r_unwind_protect closure, on the R main thread.
    quote_spanned! {span=>
        ::core::result::Result::Err(#err) => return unsafe { #value },
    }
}

/// The post-conversion `no_na` check of the binding `ident` (R name
/// `r_name`): when the value holds what its type reads as `NA`
/// (`TryFromSexp::__mx_has_na`), return the tagged `kind = "conversion"`
/// value `no_na`'s R guard would raise, with `message` verbatim, the crate's
/// `conversion_error_class` and `e$param` (`arg_check_condition_value`). The
/// call is the wrapper's call slot, as for a conversion failure.
///
/// `input` is the argument's SEXP when no R guard ran (an `Either`, see
/// `r_preconditions::no_na_checked_after_conversion`): the value is then
/// asked `TryFromSexp::__mx_input_has_na`, which also makes the guard's
/// `anyNA()` check on the input, by the arm the value converted to.
fn no_na_value_stmt(
    ident: &syn::Ident,
    input: Option<&syn::Ident>,
    r_name: &str,
    message: &str,
    span: proc_macro2::Span,
) -> TokenStream {
    let has_na = match input {
        Some(sexp) => quote_spanned! {span=>
            ::miniextendr_api::TryFromSexp::__mx_input_has_na(&#ident, #sexp)
        },
        None => quote_spanned! {span=>
            ::miniextendr_api::TryFromSexp::__mx_has_na(&#ident)
        },
    };
    na_refusal_stmt(has_na, r_name, message, span)
}

/// `if <has_na> { return <the no_na argument error>; }`: the tagged
/// `kind = "conversion"` value `no_na`'s R guard would raise (see
/// [`no_na_value_stmt`]), for the post-conversion `no_na` check and the
/// `NonNa<T>` check before the conversion alike.
fn na_refusal_stmt(
    has_na: TokenStream,
    r_name: &str,
    message: &str,
    span: proc_macro2::Span,
) -> TokenStream {
    let call = crate::naming::call_slot_ident();
    // SAFETY (of the emitted `unsafe`): the check runs with the argument's
    // conversion, where the conversion `Err` arm runs: on the R main thread,
    // inside the wrapper's with_r_unwind_protect closure.
    quote_spanned! {span=>
        if #has_na {
            return unsafe {
                ::miniextendr_api::error_value::arg_check_condition_value(
                    #message,
                    #r_name,
                    ::miniextendr_api::registry::conversion_error_class(),
                    ::core::option::Option::Some(#call),
                )
            };
        }
    }
}

/// Where the `<expected>` of a conversion failure's `'<p>' must be <expected>`
/// comes from.
pub(crate) enum Expected<'a> {
    /// The macro knows it: the whole prefix, `'<p>' must be <expected>`.
    Literal(&'a str),
    /// An expression the macro wrote yields it on the failure path (the
    /// choices of a `match_arg` type): the prefix is `'<p>' must be <it>`.
    RunTime(&'a TokenStream),
    /// What the type declares, when an expression for it is given
    /// ([`declared_expectation`]), else what the error may know
    /// (`__mx_conversion_expectation!`), else the prefix is
    /// `invalid '<p>' argument`.
    FromError(Option<&'a TokenStream>),
}

/// What a conversion failure is about: the value it names and how.
pub(crate) struct ConversionSubject<'a> {
    /// Where the expectation in the message prefix comes from.
    pub(crate) expected: Expected<'a>,
    /// An `Option<String>` expression for the whole message, evaluated on the
    /// failure path in place of asking the error (`range` and `finite` with a
    /// `message`; not read with [`Expected::Literal`]).
    pub(crate) message: Option<&'a TokenStream>,
    /// The name quoted in the message: the parameter, or a sidecar's field.
    pub(crate) quoted: &'a str,
    /// `e$param`: the R formal that failed.
    pub(crate) param: &'a str,
    /// The value may be `NULL` (`Option<_>`): an expectation the error
    /// supplies reads `NULL or <expected>` ([`Expected::FromError`] only).
    pub(crate) nullable: bool,
    /// `e$rust_type`: the Rust type as written.
    pub(crate) rust_type: &'a str,
}

/// The `conversion_condition_value(...)` expression for the error bound as
/// [`conversion_error_ident`](crate::naming::conversion_error_ident) on
/// `subject`, with `call` and the package's registered classes.
/// The registry is read only in the error arm.
///
/// With [`Expected::Literal`] (the macro knows the R-facing expectation,
/// `'<p>' must be <expected>`) the prefix is that literal; with
/// [`Expected::RunTime`] it is `'<p>' must be ` and the expression's value.
/// With [`Expected::FromError`] the prefix is built on the failure path by
/// `condition::conversion_prefix` (`NULL or ...` when `nullable`) from what
/// the type declares (a `#[derive(TryFromSexp)]` newtype, the sides of an
/// `Either`), else what the error may know (`__mx_conversion_expectation!(e)`,
/// #1594), falling back to `invalid '<p>' argument`.
///
/// With [`Expected::RunTime`] and [`Expected::FromError`] the error may also
/// word the whole message (`__mx_conversion_arg_message!(e, quoted)`): a
/// `match_arg` choice error reads as the R-side `match_arg` check
/// (`'mode' should be one of "fast", "slow"`, #1767), whatever the prefix.
/// Shared by the argument conversions and the sidecar setters.
pub(crate) fn conversion_value_tokens(
    subject: &ConversionSubject,
    call: &TokenStream,
    span: proc_macro2::Span,
) -> TokenStream {
    let ConversionSubject {
        expected,
        message,
        quoted,
        param,
        nullable,
        rust_type,
    } = subject;
    let rust_type = quote! { ::core::option::Option::Some(#rust_type) };
    let e = crate::naming::conversion_error_ident();
    // A `match_arg` choice error words the whole message as the R-side
    // `match_arg` check does (#1767). A type with a literal expectation is
    // never a `match_arg` type, so only the other two arms ask.
    let arg_message = match message {
        Some(message) => quote! { #message },
        None => quote! { ::miniextendr_api::__mx_conversion_arg_message!(#e, #quoted) },
    };
    match expected {
        Expected::Literal(prefix) => quote_spanned! {span=>
            ::miniextendr_api::error_value::conversion_condition_value(
                #prefix,
                #param,
                #rust_type,
                ::miniextendr_api::registry::conversion_error_class(),
                ::miniextendr_api::__mx_conversion_err_parts!(#e, true),
                ::core::option::Option::None,
                #call,
            )
        },
        Expected::RunTime(expr) => quote_spanned! {span=>
            ::miniextendr_api::error_value::conversion_condition_value(
                &::std::format!("'{}' must be {}", #quoted, #expr),
                #param,
                #rust_type,
                ::miniextendr_api::registry::conversion_error_class(),
                ::miniextendr_api::__mx_conversion_err_parts!(#e, true),
                #arg_message,
                #call,
            )
        },
        Expected::FromError(declared) => {
            let from_error = quote! { ::miniextendr_api::__mx_conversion_expectation!(#e) };
            let expected = match declared {
                Some(declared) => quote! { (#declared).or_else(|| #from_error) },
                None => from_error,
            };
            quote_spanned! {span=> {
                let __mx_expected: ::core::option::Option<::std::string::String> = #expected;
                ::miniextendr_api::error_value::conversion_condition_value(
                    &::miniextendr_api::condition::conversion_prefix(
                        #quoted,
                        #nullable,
                        __mx_expected.as_deref(),
                    ),
                    #param,
                    #rust_type,
                    ::miniextendr_api::registry::conversion_error_class(),
                    ::miniextendr_api::__mx_conversion_err_parts!(#e, __mx_expected.is_some()),
                    #arg_message,
                    #call,
                )
            } }
        }
    }
}

/// The expression, on a conversion failure's path, for what a parameter of
/// type `ty` declares when the macro has no wording for it: an
/// `Option<String>`, with the error bound as
/// [`conversion_error_ident`](crate::naming::conversion_error_ident). Only for a type the binding
/// converts with `TryFromSexp`, whose `R_EXPECTATION` it reads.
///
/// An `Either` (also under `Missing`) is worded side by side
/// (`from_r::either_expectation`, [`expected_arm`]), so one side the macro
/// does not know no longer leaves the whole parameter without an
/// expectation; any other type is asked for its `R_EXPECTATION` (a
/// `#[derive(TryFromSexp)]` newtype says what its inner type does). The
/// `NULL or` of an `Option<_>` (or `Nullable<_>`) parameter is the prefix's
/// (`nullable`).
pub(crate) fn declared_expectation(ty: &syn::Type) -> TokenStream {
    let value = crate::miniextendr_fn::get_missing_inner_type(ty).unwrap_or(ty);
    let value = crate::type_inspect::optional_inner_type(value).unwrap_or(value);
    if crate::type_inspect::either_arms(value).is_some() {
        let arms = expected_arm(value);
        let e = crate::naming::conversion_error_ident();
        quote! { ::miniextendr_api::from_r::either_expectation(&#e, &#arms) }
    } else {
        let value = crate::type_inspect::erase_lifetimes(value);
        quote! {
            <#value as ::miniextendr_api::TryFromSexp>::R_EXPECTATION
                .map(::std::string::ToString::to_string)
        }
    }
}

/// The `from_r::ExpectedArm` of one side of an `Either`, of type `ty`: the
/// macro's wording when it has one
/// ([`crate::r_preconditions::conversion_expectation`]), a nested `Either`
/// side by side, `NULL or <T>` for an `Option<T>` (or `Nullable<T>`) or
/// `Result<T, ()>` side, else the type's `R_EXPECTATION`, with its
/// `@param` noun ([`crate::type_inspect::r_value_noun`]) for when neither the
/// type nor its error names it. Every side is a `TryFromSexp` type, as
/// `Either`'s own impl requires (and the `Option` / `Nullable` / `Result`
/// impls of their `T`).
fn expected_arm(ty: &syn::Type) -> TokenStream {
    let arm = quote! { ::miniextendr_api::from_r::ExpectedArm };
    if let Some(text) = crate::r_preconditions::conversion_expectation(ty, false) {
        return quote! { #arm::Known(#text) };
    }
    if let Some((left, right)) = crate::type_inspect::either_arms(ty) {
        let (left, right) = (expected_arm(left), expected_arm(right));
        return quote! { #arm::Either(&#left, &#right) };
    }
    if let Some(inner) =
        crate::type_inspect::optional_inner_type(ty).or_else(|| unit_result_ok_type(ty))
    {
        let inner = expected_arm(inner);
        return quote! { #arm::Nullable(&#inner) };
    }
    let noun = crate::type_inspect::r_value_noun(ty);
    let ty = crate::type_inspect::erase_lifetimes(ty);
    quote! {
        #arm::Opaque {
            declared: <#ty as ::miniextendr_api::TryFromSexp>::R_EXPECTATION,
            noun: #noun,
        }
    }
}

/// Whether `ty` spells an `impl Trait` anywhere (`impl AsRef<str>`,
/// `Vec<impl Display>`).
fn names_impl_trait(ty: &syn::Type) -> bool {
    fn scan(tokens: TokenStream) -> bool {
        tokens.into_iter().any(|tt| match tt {
            proc_macro2::TokenTree::Ident(ident) => ident == "impl",
            proc_macro2::TokenTree::Group(group) => scan(group.stream()),
            _ => false,
        })
    }
    scan(quote! { #ty })
}

/// `T` for a `Result<T, ()>` type, which reads `NULL` as `Err(())`.
fn unit_result_ok_type(ty: &syn::Type) -> Option<&syn::Type> {
    let syn::Type::Path(tp) = ty else {
        return None;
    };
    let seg = tp.path.segments.last()?;
    if seg.ident != "Result" {
        return None;
    }
    let ok = crate::type_inspect::first_type_argument(seg)?;
    match crate::type_inspect::second_type_argument(seg)? {
        syn::Type::Tuple(unit) if unit.elems.is_empty() => Some(ok),
        _ => None,
    }
}

// endregion

#[cfg(test)]
mod tests;
