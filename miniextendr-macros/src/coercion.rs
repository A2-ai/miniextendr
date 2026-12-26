//! The two forms of an `as.<class>()` method: the attribute
//! `#[miniextendr(as = "character")]` on a method of the class, and the trait
//! impl `#[miniextendr] impl RCoerceCharacter for Person { ... }` (#3016).
//!
//! [`TARGETS`] is the one table of targets. The attribute's R text comes from
//! [`generate_as_coercion_methods`](crate::miniextendr_impl::generate_as_coercion_methods).
//! [`expand`] turns a trait impl into the same
//! [`ParsedMethod`](crate::miniextendr_impl::ParsedMethod) and calls it too,
//! so both forms write one text.
//!
//! `#[miniextendr]` on `impl X for T` always expands to `X! { @impl ... }`, a
//! hidden macro exported under the trait's name. The macro of an `RCoerce*`
//! trait (`miniextendr_api::r_coerce`) calls [`expand`], so Rust's own name
//! resolution finds the trait: an alias and a re-export work, and a user's
//! trait of the same name is not taken for it.
//!
//! The impl does not see the class of its type, which another impl block, file
//! or module defines. It registers three renderings of its method with
//! [`CLASS`] where the class name goes, and the wrapper writer
//! (`registry::merge_class_blocks`) picks one and fills in the rest.

use proc_macro2::{Span, TokenStream};

use crate::miniextendr_impl::{ImplAttrs, ParsedImpl, ReceiverKind};

/// Stands for the R class name in the method of a trait impl. Spelled the
/// same as `miniextendr_api::registry::COERCION_CLASS_PLACEHOLDER`.
pub(crate) const CLASS: &str = ".__MX_COERCION_CLASS__";

/// Opens a line of a trait impl's method that only an S7 class gets. Spelled
/// the same as `miniextendr_api::registry::S7_CLASS_LINE_PREFIX`.
pub(crate) const S7_LINE_PREFIX: &str = ".__MX_S7_CLASS_LINE__";

/// One `as = "<target>"`.
#[derive(Debug)]
pub(crate) struct CoercionTarget {
    /// The attribute's value.
    pub(crate) name: &'static str,
    /// The R generic the method is registered on.
    ///
    /// `as.numeric()` never looks for an `as.numeric.<Class>` method: it is
    /// `as.double()` under another name, for which `numeric` and `double` both
    /// write the method.
    pub(crate) generic: &'static str,
    /// The package of a generic that is not in base. R registers the method
    /// when that package loads (`S3method(tibble::as_tibble, Person)`), since
    /// a bare entry stops this package from loading without it.
    pub(crate) package: Option<&'static str>,
    /// The trait in `miniextendr_api::r_coerce`.
    pub(crate) trait_name: &'static str,
    /// The trait's one method.
    pub(crate) method: &'static str,
}

/// A target whose generic is in base R.
const fn base(
    name: &'static str,
    generic: &'static str,
    trait_name: &'static str,
    method: &'static str,
) -> CoercionTarget {
    CoercionTarget {
        name,
        generic,
        package: None,
        trait_name,
        method,
    }
}

/// Every target, in the order the "unsupported `as` type" error lists them.
#[rustfmt::skip]
pub(crate) const TARGETS: &[CoercionTarget] = &[
    base("data.frame", "as.data.frame", "RCoerceDataFrame", "as_data_frame"),
    base("list", "as.list", "RCoerceList", "as_list"),
    base("character", "as.character", "RCoerceCharacter", "as_character"),
    base("numeric", "as.double", "RCoerceNumeric", "as_numeric"),
    base("double", "as.double", "RCoerceNumeric", "as_numeric"),
    base("integer", "as.integer", "RCoerceInteger", "as_integer"),
    base("logical", "as.logical", "RCoerceLogical", "as_logical"),
    base("matrix", "as.matrix", "RCoerceMatrix", "as_matrix"),
    base("vector", "as.vector", "RCoerceVector", "as_vector"),
    base("Date", "as.Date", "RCoerceDate", "as_date"),
    base("POSIXct", "as.POSIXct", "RCoercePOSIXct", "as_posixct"),
    base("complex", "as.complex", "RCoerceComplex", "as_complex"),
    base("raw", "as.raw", "RCoerceRaw", "as_raw"),
    base("environment", "as.environment", "RCoerceEnvironment", "as_environment"),
    base("function", "as.function", "RCoerceFunction", "as_function"),
    CoercionTarget {
        name: "tibble",
        generic: "as_tibble",
        package: Some("tibble"),
        trait_name: "RCoerceTibble",
        method: "as_tibble",
    },
    CoercionTarget {
        name: "data.table",
        generic: "as.data.table",
        package: Some("data.table"),
        trait_name: "RCoerceDataTable",
        method: "as_data_table",
    },
    base("array", "as.array", "RCoerceArray", "as_array"),
    CoercionTarget {
        name: "ts",
        generic: "as.ts",
        package: Some("stats"),
        trait_name: "RCoerceTs",
        method: "as_ts",
    },
];

/// The value of an `as = "..."` option.
pub(crate) fn parse_target(value: &syn::LitStr) -> syn::Result<&'static CoercionTarget> {
    let name = value.value();
    TARGETS.iter().find(|t| t.name == name).ok_or_else(|| {
        let names: Vec<&str> = TARGETS.iter().map(|t| t.name).collect();
        syn::Error::new(
            value.span(),
            format!(
                "unsupported `as` type: \"{name}\". Supported types: {}",
                names.join(", ")
            ),
        )
    })
}

/// The input of `__mx_coercion_impl_expand!`, which the hidden macro of each
/// `RCoerce*` trait calls: `RCoerceCharacter { <options> } { <impl> }`.
pub(crate) struct CoercionImpl {
    trait_name: syn::Ident,
    options: TokenStream,
    implementation: syn::ItemImpl,
}

impl syn::parse::Parse for CoercionImpl {
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        let trait_name = input.parse()?;
        let options;
        syn::braced!(options in input);
        let implementation;
        syn::braced!(implementation in input);
        Ok(Self {
            trait_name,
            options: options.parse()?,
            implementation: implementation.parse()?,
        })
    }
}

impl CoercionImpl {
    /// The options of `#[miniextendr(...)]` on the impl, on top of the S3
    /// parse of its method. The class's own impl block has every option that
    /// is about the class.
    fn impl_attrs(&self) -> syn::Result<ImplAttrs> {
        use syn::parse::Parser as _;
        let options = &self.options;
        let list = syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated
            .parse2(options.clone())?;
        for option in &list {
            let name = option.path().get_ident().map(ToString::to_string);
            let name = name.as_deref().unwrap_or_default();
            if matches!(name, "noexport" | "strict" | "no_strict" | "call") {
                continue;
            }
            let trait_name = &self.trait_name;
            let ty = &self.implementation.self_ty;
            let ty = quote::quote!(#ty).to_string();
            return Err(syn::Error::new_spanned(
                option,
                format!(
                    "`{name}` cannot be set on an `{trait_name}` impl: the `#[miniextendr]` impl \
                     block that defines the class of `{ty}` decides its class system, its \
                     `class = \"...\"` name and `internal`. Write `#[miniextendr] impl \
                     {trait_name} for {ty}`, which works with every class system; it takes \
                     `noexport`, `strict`, `no_strict` and `call = none`",
                ),
            ));
        }
        syn::parse2(quote::quote!(s3, #options))
    }
}

/// Expand the trait form: the impl itself, the C wrapper of its method and the
/// registration of its R method.
///
/// A method that doesn't have the trait's receiver, or a missing one, gets no
/// wrapper, so the only error is rustc's.
pub(crate) fn expand(input: CoercionImpl) -> syn::Result<TokenStream> {
    let attrs = input.impl_attrs()?;
    let trait_name = &input.trait_name;
    let implementation = &input.implementation;
    let target = TARGETS
        .iter()
        .find(|t| trait_name == t.trait_name)
        .ok_or_else(|| syn::Error::new_spanned(trait_name, "not an `RCoerce*` trait"))?;

    // The impl is emitted without the options and roxygen tags it carries for R.
    let emitted =
        crate::miniextendr_impl::strip_miniextendr_attrs_from_impl(implementation.clone());
    let emitted = quote::quote! {
        #[allow(refining_impl_trait)]
        #emitted
    };
    let Some(method) = implementation.items.iter().find_map(|item| match item {
        syn::ImplItem::Fn(f) if f.sig.ident == target.method => Some(f),
        _ => None,
    }) else {
        return Ok(emitted);
    };
    let by_ref = matches!(
        method.sig.inputs.first(),
        Some(syn::FnArg::Receiver(r)) if r.reference.is_some() && r.mutability.is_none()
    );
    if !by_ref {
        return Ok(emitted);
    }
    if let Some(extra) = method.sig.inputs.iter().nth(1) {
        return Err(syn::Error::new_spanned(
            extra,
            format!(
                "`{trait_name}::{}` takes `&self` alone. For an `{}()` method with further R \
                 arguments, write the method in the type's own `#[miniextendr]` impl block with \
                 `#[miniextendr(as = \"{}\")]`",
                target.method, target.generic, target.name,
            ),
        ));
    }

    // The same method in an inherent impl block, which the attribute form
    // parses. The class system only decides which other options are valid.
    let self_ty = crate::miniextendr_impl_trait::unwrap_group_type(&implementation.self_ty);
    let mut method = method.clone();
    method.vis = syn::parse_quote!(pub);
    let mut inherent = implementation.clone();
    inherent.trait_ = None;
    inherent.self_ty = Box::new(self_ty.clone());
    inherent.items = vec![syn::ImplItem::Fn(method)];
    let mut parsed = ParsedImpl::parse(attrs, inherent)?;
    parsed.class_name = Some(CLASS.to_string());
    for method in &mut parsed.methods {
        if let Some((option, _)) = method.method_attrs.as_coercion_span {
            return Err(syn::Error::new(
                option,
                format!(
                    "`as` on a method of `{trait_name}`: the trait already makes it the \
                     `{}()` method. Remove the option",
                    target.generic,
                ),
            ));
        }
        let attrs = &method.method_attrs;
        if attrs.r_name.is_some() || attrs.postfix.is_some() || attrs.generic.is_some() {
            return Err(syn::Error::new(
                method.ident.span(),
                format!(
                    "`r_name`, `postfix` and `generic` cannot rename a method of `{trait_name}`: \
                     it is the `{}()` method of the class",
                    target.generic,
                ),
            ));
        }
        method.method_attrs.as_coercion = Some(target);
        method.coercion_trait = Some(trait_name.clone());
        // A return type spelled through an alias is the trait's `Result` all
        // the same, whose `Err` is an R error.
        if !method.method_attrs.serialize
            && !crate::return_type_analysis::output_is_result(&method.sig.output)
        {
            method.sig.output = syn::parse_quote! {
                -> ::core::result::Result<_, ::miniextendr_api::r_coerce::RCoerceError>
            };
        }
    }
    let Some(method) = parsed.as_coercion_methods().next() else {
        return Ok(emitted);
    };
    let c_wrapper = crate::miniextendr_impl::generate_method_c_wrapper(&parsed, method);
    let formals =
        crate::r_shadowing::formal_names(std::iter::once((&method.sig.inputs, method.formals())));

    // What the method is in a class with a help page, under `@noRd`, and in a
    // `noexport` class. The impl's own `noexport` or `@noRd` leaves less.
    let (noexport, no_rd) = (
        parsed.noexport,
        crate::roxygen::has_roxygen_tag(&parsed.doc_tags, "noRd"),
    );
    let mut rendering = |class_noexport: bool, class_no_rd: bool| {
        parsed.noexport = noexport || class_noexport;
        parsed.doc_tags = if no_rd || class_no_rd {
            vec!["@noRd".to_string()]
        } else {
            Vec::new()
        };
        crate::r_wrapper_raw_literal(
            &crate::miniextendr_impl::generate_as_coercion_methods(&parsed),
            &formals,
        )
    };
    let documented = rendering(false, false);
    let undocumented = rendering(false, true);
    let local = rendering(true, false);

    let type_ident = &parsed.type_ident;
    // The wrapper names the type by its identifier, which a type written with
    // a path does not bring into scope.
    let import = match &self_ty {
        syn::Type::Path(p) if p.path.segments.len() > 1 || p.path.leading_colon.is_some() => {
            let mut path = p.path.clone();
            for segment in &mut path.segments {
                segment.arguments = syn::PathArguments::None;
            }
            Some(quote::quote! {
                #[allow(unused_imports)]
                use #path as #type_ident;
            })
        }
        _ => None,
    };
    let start = type_ident.span().start();
    let line = syn::LitInt::new(&start.line.to_string(), type_ident.span());
    let column = syn::LitInt::new(&(start.column + 1).to_string(), type_ident.span());
    let header = quote::quote! {
        "# Generated from Rust impl `", ::core::stringify!(#trait_name), "` for `",
        ::core::stringify!(#type_ident), "` (", ::core::file!(), ":", #line, ":", #column, ")"
    };
    let generic = target.generic;
    let param_warnings = &parsed.param_warnings;
    let cfg_attrs = &parsed.cfg_attrs;

    Ok(quote::quote! {
        #emitted
        #param_warnings

        #(#cfg_attrs)*
        const _: () = {
            #import
            #c_wrapper

            #[cfg(not(target_arch = "wasm32"))]
            #[::miniextendr_api::linkme::distributed_slice(::miniextendr_api::registry::MX_TRAIT_IMPLS)]
            #[linkme(crate = ::miniextendr_api::linkme)]
            static COERCION: ::miniextendr_api::registry::TraitImplEntry =
                ::miniextendr_api::registry::TraitImplEntry {
                    type_path: || ::core::any::type_name::<#type_ident>(),
                    trait_name: ::core::stringify!(#trait_name),
                    class_system: "s3",
                    binds_namespace: false,
                    r6_generator_binding: false,
                    default_topic: ::core::stringify!(#type_ident),
                    wrapper: &::miniextendr_api::registry::RWrapperEntry {
                        priority: ::miniextendr_api::registry::RWrapperPriority::TraitImpl,
                        source_file: ::core::file!(),
                        source_line: #line,
                        content: ::core::concat!(#header, #documented),
                    },
                    coercion: ::core::option::Option::Some(
                        ::miniextendr_api::registry::CoercionImplEntry {
                            generic: #generic,
                            undocumented: ::core::concat!(#header, #undocumented),
                            local: ::core::concat!(#header, #local),
                        },
                    ),
                };
        };
    })
}

/// The `impl RCoerce*` items the attribute form writes, so that Rust code
/// generic over a trait takes the type whichever form it uses, and so that a
/// second method for the same generic is a compile error naming both.
///
/// The trait has one signature: `&self` to `Result<T, RCoerceError>`. A method
/// of another shape gets its R method alone, and so does one whose value isn't
/// `IntoR` by itself: `Self`, or a type only `serialize` or an explicit class
/// wrap converts.
pub(crate) fn attribute_trait_impls(parsed: &ParsedImpl) -> TokenStream {
    let cfg_attrs = &parsed.cfg_attrs;
    let (impl_generics, _, where_clause) = parsed.original_impl.generics.split_for_impl();
    let impls = parsed.as_coercion_methods().filter_map(|method| {
        let attrs = &method.method_attrs;
        let target = attrs.as_coercion?;
        if method.env != ReceiverKind::Ref
            || !method.sig.inputs.is_empty()
            || method.rng_guard.is_some()
            || method.return_wrap.is_some()
            || method.sig.asyncness.is_some()
            || attrs.serialize
        {
            return None;
        }
        let syn::ReturnType::Type(_, output) = &method.sig.output else {
            return None;
        };
        let syn::Type::Path(result) = output.as_ref() else {
            return None;
        };
        let result = result.path.segments.last().filter(|s| s.ident == "Result")?;
        let value = crate::type_inspect::first_type_argument(result)?;
        let error = crate::type_inspect::second_type_argument(result)?;
        if !matches!(error, syn::Type::Path(p)
            if p.path.segments.last().is_some_and(|s| s.ident == "RCoerceError"))
            || mentions_self(quote::quote!(#value))
        {
            return None;
        }
        // The trait has no lifetime parameters to name in the return type.
        let value = if method.sig.generics.params.is_empty() {
            quote::quote!(#value)
        } else {
            quote::quote!(impl ::miniextendr_api::IntoR)
        };

        let (first, last) = attrs.as_coercion_span?;
        // From the option's name to its value, where E0119 points.
        let first = Span::call_site().located_at(first);
        let last = Span::call_site().located_at(last);
        let self_ty = &parsed.original_impl.self_ty;
        let self_ty: TokenStream = quote::quote!(#self_ty)
            .into_iter()
            .map(|mut token| {
                token.set_span(last);
                token
            })
            .collect();
        let trait_ident = syn::Ident::new(target.trait_name, first);
        let trait_method = syn::Ident::new(target.method, first);
        let user_method = &method.ident;
        // The trait returns the bare `Result`, without the method's markers.
        // The method is the type's own, which Rust prefers over the trait's.
        let call = method
            .markers
            .unwrap(quote::quote_spanned!(first=> self.#user_method()));
        Some(quote::quote_spanned! {first=>
            #(#cfg_attrs)*
            #[allow(deprecated, refining_impl_trait)]
            impl #impl_generics ::miniextendr_api::r_coerce::#trait_ident for #self_ty #where_clause {
                fn #trait_method(&self) -> ::core::result::Result<
                    #value,
                    ::miniextendr_api::r_coerce::RCoerceError,
                > {
                    #call
                }
            }
        })
    });
    quote::quote! { #(#impls)* }
}

/// Whether `Self` is anywhere in the type.
fn mentions_self(ty: TokenStream) -> bool {
    ty.into_iter().any(|token| match token {
        proc_macro2::TokenTree::Ident(ident) => ident == "Self",
        proc_macro2::TokenTree::Group(group) => mentions_self(group.stream()),
        _ => false,
    })
}

#[cfg(test)]
mod tests;
