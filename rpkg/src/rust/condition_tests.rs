//! Test fixtures for AsRError structured error adapter.

use miniextendr_api::condition::{
    AsRError, ConditionCall, ConditionKind, RCondition, RConditionObject, RError, catch_condition,
};
use miniextendr_api::expression::r_eval_str_global;
use miniextendr_api::from_r::{SexpError, TryFromSexp};
use miniextendr_api::{RCallPart, RCallValue, RValue, SEXP, miniextendr};

// region: Simple errors

#[miniextendr(noexport)]
pub fn test_condition_parse_int(s: &str) -> Result<i32, AsRError<std::num::ParseIntError>> {
    s.parse::<i32>().map_err(AsRError)
}

#[miniextendr(noexport)]
pub fn test_condition_ok() -> Result<i32, AsRError<std::num::ParseIntError>> {
    Ok(42)
}

// endregion

// region: Chained errors (custom error with source)

#[derive(Debug)]
pub struct ConfigError {
    msg: String,
    source: std::num::ParseIntError,
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "config error: {}", self.msg)
    }
}

impl std::error::Error for ConfigError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

#[miniextendr(noexport)]
pub fn test_condition_chained(s: &str) -> Result<i32, AsRError<ConfigError>> {
    let value = s.parse::<i32>().map_err(|e| {
        AsRError(ConfigError {
            msg: format!("failed to parse '{s}' as max_threads"),
            source: e,
        })
    })?;
    Ok(value)
}

// endregion

// region: Cause chains (`RCondition::with_parent`, #2146)

fn parse_setting(line: &str) -> i32 {
    line.trim().parse().unwrap_or_else(|_| {
        miniextendr_api::error!(
            class = "pkg_error_parse",
            data = ("line", line),
            "not a number: {line}"
        )
    })
}

/// The `with_parent` example in `docs/CONDITIONS.md`.
#[miniextendr(noexport)]
pub fn test_condition_with_parent(line: &str) -> i32 {
    match catch_condition(|| parse_setting(line)) {
        Ok(value) => value,
        Err(cause) => RCondition {
            kind: ConditionKind::Error,
            message: "could not load the setting".into(),
            class: vec!["pkg_error_load".into()],
            ..Default::default()
        }
        .with_parent(cause)
        .raise(),
    }
}

/// An error whose cause is a warning without a call, whose own cause is a
/// message. The error's `parent` data field and its first cause are both
/// replaced by the second `with_parent`.
#[miniextendr(noexport)]
pub fn test_condition_with_parent_chain() -> i32 {
    let root = RCondition {
        kind: ConditionKind::Message,
        message: "root".into(),
        class: vec!["pkg_root".into()],
        ..Default::default()
    };
    let middle = RCondition {
        kind: ConditionKind::Warning,
        message: "middle".into(),
        class: vec!["pkg_middle".into()],
        data: Some(vec![("step".into(), RValue::Integer(vec![Some(2)]))]),
        call: ConditionCall::None,
        ..Default::default()
    }
    .with_parent(root);
    let replaced = RCondition {
        kind: ConditionKind::Error,
        message: "replaced".into(),
        class: vec!["pkg_replaced".into()],
        ..Default::default()
    };
    RCondition {
        kind: ConditionKind::Error,
        message: "top".into(),
        class: vec!["pkg_top".into()],
        data: Some(vec![(
            "parent".into(),
            RValue::Character(vec![Some("a field".into())]),
        )]),
        ..Default::default()
    }
    .with_parent(replaced)
    .with_parent(middle)
    .raise()
}

/// The R error `test_condition_with_r_parent` and
/// `test_condition_from_data_r_parent` take as their cause.
const R_CAUSE: &str = "stop(errorCondition('bad row', class = 'pkg_r_cause', row = 3L, \
                       call = quote(read_row(3L))))";

/// An error whose cause is the condition R raised: `e$parent` is R's object
/// as it is.
#[miniextendr(noexport)]
pub fn test_condition_with_r_parent() -> i32 {
    // SAFETY: R's main thread, inside the call's boundary.
    let cause = unsafe { r_eval_str_global(R_CAUSE) }.expect_err("stop() raises");
    RCondition {
        message: "could not read the table".into(),
        class: vec!["pkg_error_read".into()],
        ..Default::default()
    }
    .with_parent(cause)
    .raise()
}

/// Attach an existing R object without invoking its condition methods.
#[miniextendr(noexport)]
pub fn test_condition_supplied_parent(object: SEXP) -> Result<i32, RError> {
    let parent = RConditionObject::from_sexp_with_message(object, "cached message")?;
    Err(RError::new("could not read the table")
        .class("pkg_error_read")
        .with_parent(parent))
}

/// `RCondition::from_data` of an R error: R's message, R's condition as the
/// parent.
#[miniextendr(noexport)]
pub fn test_condition_from_data_r_parent() -> i32 {
    // SAFETY: R's main thread, inside the call's boundary.
    let e = unsafe { r_eval_str_global(R_CAUSE) }.expect_err("stop() raises");
    RCondition::from_data(&e).raise()
}

/// A row number R checks: past row 2 its conversion evaluates an R check
/// that raises a classed error, which `?` turns into the conversion error.
pub struct CheckedRow(i32);

impl TryFromSexp for CheckedRow {
    type Error = SexpError;

    ::miniextendr_api::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, SexpError> {
        let row = i32::try_from_sexp(sexp)?;
        if row > 2 {
            // SAFETY: R's main thread, inside the call's boundary.
            unsafe {
                r_eval_str_global(
                    "stop(errorCondition('row out of range', class = 'pkg_row_error', row = 3L))",
                )
            }?;
        }
        Ok(CheckedRow(row))
    }
}

/// The row, converted by `CheckedRow`: the argument error of a row past 2
/// has R's error as its cause.
/// @param row A row number.
#[miniextendr(noexport)]
pub fn test_condition_checked_row(row: CheckedRow) -> i32 {
    row.0
}

/// A cause given its own call reports it, not the call of the condition it
/// causes.
#[miniextendr(noexport)]
pub fn test_condition_parent_given_call() -> i32 {
    let cause = RCondition {
        message: "no such file".into(),
        class: vec!["pkg_error_io".into()],
        call: RCallValue::new("read_setting")
            .arg(RCallPart::symbol("path"))
            .into(),
        ..Default::default()
    };
    RCondition {
        message: "could not load the setting".into(),
        ..Default::default()
    }
    .with_parent(cause)
    .raise()
}

// endregion
