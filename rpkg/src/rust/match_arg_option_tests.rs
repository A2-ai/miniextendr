//! R options as a source of choice values (#2254). All keys are
//! fixture-specific so the ordinary defaults stay independent of user options.

use crate::match_arg_aliases_tests::Shade;
use miniextendr_api::{Missing, miniextendr};

/// Select a shade, preferring blue when there is no option.
#[miniextendr(internal)]
pub fn match_arg_option_shade(
    #[miniextendr(
        match_arg,
        option = "miniextendr.test.shade",
        default = "\"blue\"",
        r_name = "line.color"
    )]
    line_color: Shade,
) -> String {
    format!("{line_color:?}")
}

/// Match aliases and prefixes in a vector supplied by an option.
///
/// @param colors The colours to include.
#[miniextendr(internal, call = caller)]
pub fn match_arg_option_shades(
    #[miniextendr(match_arg, several_ok, option = "miniextendr.test.shades")] colors: Vec<Shade>,
) -> String {
    crate::match_arg_aliases_tests::match_arg_alias_shades(colors)
}

/// Distinguish an omitted choice from an explicit NULL when the option is unset.
#[miniextendr(internal)]
pub fn choices_option_omitted(
    #[miniextendr(choices("high"), option = "miniextendr.test.level")] level: Missing<
        Option<String>,
    >,
) -> String {
    match level {
        Missing::Absent => "absent".to_string(),
        Missing::Present(None) => "null".to_string(),
        Missing::Present(Some(level)) => level,
    }
}

/// Apply explicit checks to a choice supplied by an option.
#[miniextendr(internal)]
pub fn choices_option_checked(
    #[miniextendr(
        choices("low", "high"),
        option = "miniextendr.test.level",
        no_default,
        no_na,
        not_inherits = "disallowed"
    )]
    level: String,
    #[miniextendr(choices("light", "dark"), option = "miniextendr.test-tint")] tint: Option<String>,
) -> String {
    match tint {
        Some(tint) => format!("{level} {tint}"),
        None => level,
    }
}
