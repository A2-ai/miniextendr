//! Aliases for `match_arg` choices (#1843): `#[match_arg(alias = "grey")]`
//! on `Shade::Gray` lets a user write `"grey"` for the choice `"gray"`
//! without making it a fourth choice. The alias is matched only when typed in
//! full (`"gr"` stays the prefix of `"gray"`), on every parameter shape below
//! and by the Rust matchers. Every error that lists the choices names it
//! after them, `(or "grey" for "gray")`, unless it says `listed = false`
//! (#2148); the formal, the usage and the `@param` line list the choices
//! only.

use miniextendr_api::{MatchArg, Missing, SEXP, miniextendr};

/// A colour with an alias on one choice.
#[derive(Copy, Clone, Debug, PartialEq, MatchArg)]
#[match_arg(rename_all = "lower")]
pub enum Shade {
    /// Highlight a warning.
    Red,
    /// Use a neutral shade
    /// at 50% brightness.
    #[match_arg(alias = "grey")]
    Gray,
    Blue,
}

/// Check whether the palette includes the selected colour.
#[miniextendr(internal)]
pub fn match_arg_palette_contains(
    #[miniextendr(match_arg, default = "\"gray\"")] color: Shade,
    #[miniextendr(match_arg, several_ok)] colors: Vec<Shade>,
) -> bool {
    colors.contains(&color)
}

/// `color` matched by the generated wrapper.
///
/// @param color A colour.
#[miniextendr(internal)]
pub fn match_arg_alias_shade(#[miniextendr(match_arg)] color: Shade) -> String {
    format!("{color:?}")
}

/// `color` with a `NULL` default: `NULL` is no colour.
///
/// @param color A colour, or `NULL`.
#[miniextendr(internal)]
pub fn match_arg_alias_shade_optional(#[miniextendr(match_arg)] color: Option<Shade>) -> String {
    match color {
        Some(color) => format!("{color:?}"),
        None => "none".to_string(),
    }
}

/// `color` that may be omitted.
///
/// @param color A colour; omitted is reported as such.
#[miniextendr(internal)]
pub fn match_arg_alias_shade_omitted(#[miniextendr(match_arg)] color: Missing<Shade>) -> String {
    match color {
        Missing::Absent => "absent".to_string(),
        Missing::Present(color) => format!("{color:?}"),
    }
}

/// Several colours, each matched on its own.
///
/// @param colors One or more colours.
#[miniextendr(internal)]
pub fn match_arg_alias_shades(#[miniextendr(match_arg, several_ok)] colors: Vec<Shade>) -> String {
    colors
        .iter()
        .map(|color| format!("{color:?}"))
        .collect::<Vec<_>>()
        .join(",")
}

/// `color` whose default is `"blue"`.
///
/// @param color A colour, `"blue"` by default.
#[miniextendr(internal)]
pub fn match_arg_alias_shade_default(
    #[miniextendr(match_arg, default = "\"blue\"")] color: Shade,
) -> String {
    format!("{color:?}")
}

/// `color` next to a parameter named `c`: the choices and the aliases are
/// written with `base::c`.
///
/// @param color A colour.
/// @param c A number that shadows `c()`.
#[miniextendr(internal)]
pub fn match_arg_alias_shade_shadowed(#[miniextendr(match_arg)] color: Shade, c: i32) -> String {
    format!("{color:?}:{c}")
}

/// `color` converted by `Shade`'s own `TryFromSexp`, with no `match_arg`
/// check in the wrapper.
///
/// @param color A colour.
#[miniextendr(internal)]
pub fn match_arg_alias_shade_converted(color: Shade) -> String {
    format!("{color:?}")
}

/// `color` matched by the body with `match_arg_param()`.
///
/// @param color A colour.
#[miniextendr(internal)]
pub fn match_arg_alias_shade_param(color: SEXP) -> String {
    let color: Shade =
        miniextendr_api::match_arg_param(color, "color").unwrap_or_else(|e| e.raise());
    format!("{color:?}")
}

/// A colour or a number.
///
/// @param color A colour, or a number.
#[cfg(feature = "either")]
#[miniextendr(internal)]
pub fn match_arg_alias_shade_or_number(
    #[miniextendr(match_arg)] color: miniextendr_api::either_impl::Either<Shade, f64>,
) -> String {
    match color {
        miniextendr_api::either_impl::Either::Left(color) => format!("{color:?}"),
        miniextendr_api::either_impl::Either::Right(n) => format!("number:{n}"),
    }
}

// region: listed and unlisted aliases (#2148)

/// A dosing route: `"oral"` and `"infusion"` are listed aliases, `"ev"` an
/// unlisted one.
#[derive(Copy, Clone, Debug, PartialEq, MatchArg)]
#[match_arg(rename_all = "snake_case")]
pub enum Route {
    #[match_arg(alias = "oral")]
    #[match_arg(alias = "ev", listed = false)]
    Extravascular,
    IvBolus,
    #[match_arg(alias = "infusion")]
    IvInfusion,
}

/// `route` matched by the generated wrapper.
///
/// @param route A dosing route.
#[miniextendr(internal)]
pub fn match_arg_alias_route(#[miniextendr(match_arg)] route: Route) -> String {
    format!("{route:?}")
}

/// Several routes, each matched on its own.
///
/// @param routes One or more dosing routes.
#[miniextendr(internal)]
pub fn match_arg_alias_routes(#[miniextendr(match_arg, several_ok)] routes: Vec<Route>) -> String {
    routes
        .iter()
        .map(|route| format!("{route:?}"))
        .collect::<Vec<_>>()
        .join(",")
}

/// `route` converted by `Route`'s own `TryFromSexp`, with no `match_arg`
/// check in the wrapper.
///
/// @param route A dosing route.
#[miniextendr(internal)]
pub fn match_arg_alias_route_converted(route: Route) -> String {
    format!("{route:?}")
}

/// `route` matched by the body with `match_arg_param()`.
///
/// @param route A dosing route.
#[miniextendr(internal)]
pub fn match_arg_alias_route_param(route: SEXP) -> String {
    let route: Route =
        miniextendr_api::match_arg_param(route, "route").unwrap_or_else(|e| e.raise());
    format!("{route:?}")
}

/// A dosing route or a number.
///
/// @param route A dosing route, or a number.
#[cfg(feature = "either")]
#[miniextendr(internal)]
pub fn match_arg_alias_route_or_number(
    #[miniextendr(match_arg)] route: miniextendr_api::either_impl::Either<Route, f64>,
) -> String {
    match route {
        miniextendr_api::either_impl::Either::Left(route) => format!("{route:?}"),
        miniextendr_api::either_impl::Either::Right(n) => format!("number:{n}"),
    }
}

/// A colour whose one alias is unlisted: its errors read as without aliases.
#[derive(Copy, Clone, Debug, PartialEq, MatchArg)]
#[match_arg(rename_all = "lower")]
pub enum QuietShade {
    Red,
    #[match_arg(alias = "grey", listed = false)]
    Gray,
    Blue,
}

/// `color` matched by the generated wrapper.
///
/// @param color A colour.
#[miniextendr(internal)]
pub fn match_arg_alias_quiet_shade(#[miniextendr(match_arg)] color: QuietShade) -> String {
    format!("{color:?}")
}

/// `color` converted by `QuietShade`'s own `TryFromSexp`.
///
/// @param color A colour.
#[miniextendr(internal)]
pub fn match_arg_alias_quiet_shade_converted(color: QuietShade) -> String {
    format!("{color:?}")
}

// endregion

// region: an impl-block method

/// A palette holding one colour, for the method-level `match_arg(p)`.
#[derive(miniextendr_api::ExternalPtr)]
pub struct AliasPalette {
    color: Shade,
}

#[miniextendr(env)]
impl AliasPalette {
    #[miniextendr(match_arg(color))]
    pub fn new(color: Shade) -> Self {
        Self { color }
    }

    /// Replace the colour and return it.
    #[miniextendr(match_arg(color), option(color = "miniextendr.test.paint"))]
    pub fn paint(&mut self, color: Shade) -> String {
        self.color = color;
        format!("{:?}", self.color)
    }
}

// endregion
