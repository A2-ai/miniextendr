//! One explicit class-wrapping decision for marker and attribute spellings.

use crate::miniextendr_impl::ClassSystem;
use crate::type_inspect::first_type_argument;
use proc_macro2::TokenStream;
use quote::quote;
use syn::{GenericArgument, PathArguments, ReturnType, Type};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Container {
    Option,
    Result,
    Vec,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConversionKind {
    To,
    From,
}

#[derive(Debug, Clone)]
pub struct ReturnWrap {
    system: ClassSystem,
    target: String,
    containers: Vec<Container>,
    typed: bool,
    pub(crate) conversion: Option<ConversionKind>,
}

pub(crate) fn parse_system(value: &syn::LitStr) -> syn::Result<ClassSystem> {
    value
        .value()
        .parse()
        .map_err(|message| syn::Error::new(value.span(), message))
}

fn marker_system(name: &syn::Ident) -> Option<ClassSystem> {
    Some(match name.to_string().as_str() {
        "WrapAsR6" => ClassSystem::R6,
        "WrapAsS7" | "ConvertTo" | "ConvertFrom" => ClassSystem::S7,
        "WrapAsS4" => ClassSystem::S4,
        "WrapAsS3" => ClassSystem::S3,
        "WrapAsEnv" => ClassSystem::Env,
        "WrapAsVctrs" => ClassSystem::Vctrs,
        _ => return None,
    })
}

pub(crate) fn contains_marker(ty: &Type) -> bool {
    match ty {
        Type::Path(path) => path.path.segments.iter().any(|segment| {
            marker_system(&segment.ident).is_some()
                || match &segment.arguments {
                    PathArguments::AngleBracketed(args) => args
                        .args
                        .iter()
                        .any(|arg| matches!(arg, GenericArgument::Type(ty) if contains_marker(ty))),
                    _ => false,
                }
        }),
        Type::Reference(ty) => contains_marker(&ty.elem),
        Type::Paren(ty) => contains_marker(&ty.elem),
        Type::Group(ty) => contains_marker(&ty.elem),
        Type::Slice(ty) => contains_marker(&ty.elem),
        Type::Array(ty) => contains_marker(&ty.elem),
        Type::Tuple(ty) => ty.elems.iter().any(contains_marker),
        _ => false,
    }
}

/// Peel a marker under the supported boundary containers, or select the same
/// plan from `wrap = "..."`. Visibility has already been peeled by the caller.
pub(crate) fn resolve(
    output: &ReturnType,
    attribute: Option<ClassSystem>,
) -> syn::Result<(Option<ReturnWrap>, ReturnType)> {
    let ReturnType::Type(arrow, ty) = output else {
        if attribute.is_some() {
            return Err(syn::Error::new_spanned(
                output,
                "`wrap` requires a named class return value",
            ));
        }
        return Ok((None, output.clone()));
    };
    if attribute.is_none() && !contains_marker(ty) {
        return Ok((None, output.clone()));
    }
    let mut leaf = ty.as_ref();
    let mut containers = Vec::new();
    while let Type::Path(path) = leaf {
        let segment = path.path.segments.last().expect("type path has a segment");
        let container = match segment.ident.to_string().as_str() {
            "Option" => Container::Option,
            "Result" => Container::Result,
            "Vec" => Container::Vec,
            _ => break,
        };
        let PathArguments::AngleBracketed(args) = &segment.arguments else {
            break;
        };
        if container == Container::Result
            && let Some(GenericArgument::Type(error)) = args.args.iter().nth(1)
        {
            if contains_marker(error) {
                return Err(syn::Error::new_spanned(
                    error,
                    "WrapAs* belongs on the successful Result payload",
                ));
            }
            if matches!(error, Type::Tuple(tuple) if tuple.elems.is_empty()) {
                return Err(syn::Error::new_spanned(
                    error,
                    "explicit class wrapping does not support Result<T, ()>; use a non-unit error type",
                ));
            }
        }
        let Some(GenericArgument::Type(inner)) = args.args.first() else {
            break;
        };
        containers.push(container);
        leaf = inner;
    }
    if !matches!(
        containers.as_slice(),
        [] | [Container::Option]
            | [Container::Result]
            | [Container::Vec]
            | [Container::Option, Container::Vec]
            | [Container::Result, Container::Vec]
    ) {
        return Err(syn::Error::new_spanned(
            ty,
            "explicit class wrapping supports T, Option<T>, Result<T, E>, Vec<T>, Option<Vec<T>>, or Result<Vec<T>, E>",
        ));
    }
    let marker = if let Type::Path(path) = leaf {
        path.path
            .segments
            .last()
            .and_then(|segment| marker_system(&segment.ident).map(|system| (system, segment)))
    } else {
        None
    };
    let conversion =
        marker
            .as_ref()
            .and_then(|(_, segment)| match segment.ident.to_string().as_str() {
                "ConvertTo" => Some(ConversionKind::To),
                "ConvertFrom" => Some(ConversionKind::From),
                _ => None,
            });
    let typed = marker.is_some();
    let (system, payload) = match marker {
        Some((system, segment)) => {
            if attribute.is_some_and(|attribute| attribute != system) {
                return Err(syn::Error::new_spanned(
                    ty,
                    "the WrapAs* marker and `wrap` attribute select different class systems",
                ));
            }
            let inner = first_type_argument(segment)
                .ok_or_else(|| {
                    syn::Error::new_spanned(segment, "WrapAs* requires one class type argument")
                })?
                .clone();
            if !matches!(&segment.arguments, PathArguments::AngleBracketed(args) if args.args.len() == 1)
            {
                return Err(syn::Error::new_spanned(
                    segment,
                    "WrapAs* requires exactly one class type argument",
                ));
            }
            (system, inner)
        }
        None => (attribute.ok_or_else(|| syn::Error::new_spanned(ty, "place WrapAs* directly around the class payload, inside Option, Result, or Vec"))?, leaf.clone()),
    };
    // An `ExternalPtr<Class>` payload names `Class`; the Rust return type keeps
    // the handle, which converts to the same `EXTPTRSXP` (#1375).
    let leaf = crate::type_inspect::peel_external_ptr(&payload);
    let Type::Path(path) = leaf else {
        return Err(syn::Error::new_spanned(
            leaf,
            "explicit wrapping requires an owned, named class type",
        ));
    };
    let segment = path.path.segments.last().expect("type path has a segment");
    if !matches!(segment.arguments, PathArguments::None) || contains_marker(leaf) {
        return Err(syn::Error::new_spanned(
            leaf,
            "WrapAs* must be closest to the named class type; put containers and visibility outside it",
        ));
    }
    let target = crate::naming::ident_name(&segment.ident);
    // Validate through shared borrows above, then replace the known payload slot.
    let mut peeled = (**ty).clone();
    let mut slot = &mut peeled;
    for _ in &containers {
        let Type::Path(path) = slot else {
            unreachable!("validated container path")
        };
        let PathArguments::AngleBracketed(args) = &mut path
            .path
            .segments
            .last_mut()
            .expect("validated path")
            .arguments
        else {
            unreachable!("validated container arguments")
        };
        let GenericArgument::Type(inner) = args.args.first_mut().expect("validated payload") else {
            unreachable!("validated type argument")
        };
        slot = inner;
    }
    *slot = payload;

    Ok((
        Some(ReturnWrap {
            system,
            target,
            containers,
            typed,
            conversion,
        }),
        ReturnType::Type(*arrow, Box::new(peeled)),
    ))
}

impl ReturnWrap {
    pub(crate) fn system(&self) -> ClassSystem {
        self.system
    }
    pub(crate) fn target(&self) -> &str {
        &self.target
    }
    pub(crate) fn set_target(&mut self, target: String) {
        self.target = target;
    }
    pub(crate) fn has_vector(&self) -> bool {
        self.containers.contains(&Container::Vec)
    }

    /// `Option<Class>`, the one wrapped shape without an `IntoR` impl for its
    /// `Option` (the orphan rule refuses one in the class's crate): the C wrapper
    /// converts the payload and gives `NULL` for `None`
    /// (`ReturnHandling::OptionClassPayload`).
    pub(crate) fn is_optional_class(&self) -> bool {
        self.containers == [Container::Option]
    }

    /// Unwrap only syntactic marker values; attributes keep the user's value.
    pub(crate) fn prepare_value(&self, call: TokenStream) -> TokenStream {
        fn map(call: TokenStream, containers: &[Container]) -> TokenStream {
            match containers.split_first() {
                None => quote!((#call).0),
                Some((container, rest)) => {
                    let inner = map(quote!(__mx_value), rest);
                    if *container == Container::Vec {
                        quote!({
                            let __mx_values = ::core::iter::IntoIterator::into_iter(#call);
                            ::core::iter::Iterator::collect::<::std::vec::Vec<_>>(::core::iter::Iterator::map(__mx_values, |__mx_value| #inner))
                        })
                    } else {
                        quote!((#call).map(|__mx_value| #inner))
                    }
                }
            }
        }
        if self.typed {
            map(call, &self.containers)
        } else {
            call
        }
    }

    /// Emit the chosen class system's constructor. `Self` is `self_type`, the
    /// implementing class as its generator names it; any other target is
    /// named through the write-time class registry, so a `class = "..."`
    /// rename applies, while the system stays the marker's (#2265,
    /// [`class_ref_for`](crate::r_class_formatter::class_ref_for)). The
    /// placeholder is applied here, not stored: [`Self::target`] stays the
    /// Rust name that `s7_conversion` compares.
    pub(crate) fn r_expression(&self, value: &str, self_type: Option<&str>) -> String {
        let target = if self.target == "Self" {
            self_type.unwrap_or("Self").to_owned()
        } else {
            crate::r_class_formatter::class_ref_for(self.system, &self.target)
        };
        let target = match self.system {
            ClassSystem::R6 | ClassSystem::S7 => crate::r_class_formatter::constructor_ref(&target),
            _ => target,
        };
        let wrap = |value: &str| match self.system {
            ClassSystem::R6 => format!("{target}$new(.ptr = {value})"),
            ClassSystem::S7 => format!("{target}(.ptr = {value})"),
            ClassSystem::S4 => format!("methods::new(\"{target}\", ptr = {value})"),
            ClassSystem::S3 | ClassSystem::Env => {
                format!("structure({value}, class = \"{target}\")")
            }
            ClassSystem::Vctrs => {
                format!("structure({value}, class = unique(c(\"{target}\", class({value}))))")
            }
        };
        let wrapped = if self.containers.contains(&Container::Vec) {
            format!("lapply({value}, function(.item) {})", wrap(".item"))
        } else {
            wrap(value)
        };
        // `None` arrives as `NULL` (an `Option` converts as a function's does);
        // no constructor takes it, and `lapply()` would turn it into `list()`.
        if self.containers.first() == Some(&Container::Option) {
            format!("if (is.null({value})) NULL else {wrapped}")
        } else {
            wrapped
        }
    }
}

#[cfg(test)]
mod tests;
