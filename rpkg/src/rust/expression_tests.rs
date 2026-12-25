//! Fixtures for the expression subsystem (`RCall`, `REnv`, `RSymbol`,
//! `r_eval_str`).
//!
//! Standalone `#[miniextendr]` functions run on the R main thread by default,
//! which is exactly what the expression module requires. `RCall::eval` and
//! `r_eval_str` catch an R error as `Err(REvalError)`, R's condition, never a
//! longjmp through Rust frames. Returned from a function, the `Err` raises
//! R's condition object again as it is.
//!
//! See docs/EXPRESSION_EVAL.md.

use miniextendr_api::expression::{
    RCall, REnv, REvalError, RSymbol, r_eval_str, r_eval_str_global,
};
use miniextendr_api::from_r::{SexpClassError, SexpError};
use miniextendr_api::into_r::IntoR;
use miniextendr_api::prelude::{OwnedProtect, SEXP, SexpExt, TryFromSexp};
use miniextendr_api::{List, ProtectScope, miniextendr, rust_error};

/// An environment argument. `REnv::from_sexp` trusts its caller, and R reads
/// whatever it is given as an environment, so anything else is refused here.
pub struct EnvArg(REnv);

impl TryFromSexp for EnvArg {
    type Error = SexpError;
    const R_EXPECTATION: Option<&'static str> = Some("an environment");

    ::miniextendr_api::owned_sexp!();
    fn try_from_sexp(env: SEXP) -> Result<Self, Self::Error> {
        if !env.is_environment() {
            return Err(SexpError::Class(SexpClassError {
                expected: "an environment",
                actual: env.type_of(),
            }));
        }
        // SAFETY: checked above.
        Ok(EnvArg(unsafe { REnv::from_sexp(env) }))
    }
}

/// Parse and evaluate R source in the global environment; returns the value
/// of the last top-level expression (NULL for empty input).
/// @param code Character scalar of R source.
#[miniextendr]
pub fn expr_eval_str(code: &str) -> Result<SEXP, REvalError> {
    unsafe { r_eval_str_global(code) }
}

/// Build and evaluate `sum(x, na.rm = TRUE)` via the RCall builder
/// (positional + named argument paths).
/// @param x Numeric vector (may contain NA).
#[miniextendr]
pub fn expr_call_builder(x: SEXP) -> Result<SEXP, REvalError> {
    unsafe {
        let na_rm = OwnedProtect::new(SEXP::scalar_logical(true));
        RCall::new("sum")
            .arg(x)
            .named_arg("na.rm", na_rm.get())
            .eval_base()
    }
}

/// Build `c(1L, ..., 8L)` with freshly allocated inline arguments.
///
/// This exercises the ergonomic builder form shown in the public docs: each
/// argument must remain reachable while later scalar allocations occur.
#[miniextendr(noexport)]
pub fn expr_call_inline_arguments() -> Result<SEXP, REvalError> {
    unsafe {
        RCall::new("c")
            .arg(SEXP::scalar_integer(1))
            .arg(SEXP::scalar_integer(2))
            .arg(SEXP::scalar_integer(3))
            .arg(SEXP::scalar_integer(4))
            .arg(SEXP::scalar_integer(5))
            .arg(SEXP::scalar_integer(6))
            .arg(SEXP::scalar_integer(7))
            .arg(SEXP::scalar_integer(8))
            .eval_base()
    }
}

/// Resolve `name` in the base namespace and report whether it is a function.
/// Errors if the name does not resolve.
/// @param name Character scalar name to look up.
#[miniextendr]
pub fn expr_env_lookup(name: &str) -> Result<bool, REvalError> {
    unsafe {
        let env = REnv::base_namespace();
        let value = r_eval_str(name, env.as_sexp())?;
        Ok(value.is_function())
    }
}

/// `REnv::get` on `env`, or `REnv::get_inherits` when `inherits`:
/// `list(value = <value>)` for a binding (a `NULL` one included), `NULL` when
/// there is none.
/// @param env An environment.
/// @param name Character scalar name to look up.
/// @param inherits Whether to search the enclosing environments.
#[miniextendr(noexport)]
pub fn expr_env_get(env: EnvArg, name: &str, inherits: bool) -> SEXP {
    // SAFETY: R's main thread, in this call's boundary; `env` is the rooted
    // `.Call()` argument.
    unsafe {
        found(if inherits {
            env.0.get_inherits(name)
        } else {
            env.0.get(name)
        })
    }
}

/// `REnv::get` on the namespace of package `pkg`, in the shape of
/// [`expr_env_get`].
/// @param pkg Character scalar package name.
/// @param name Character scalar name to look up.
#[miniextendr(noexport)]
pub fn expr_namespace_get(pkg: &str, name: &str) -> Result<SEXP, REvalError> {
    // SAFETY: R's main thread, in this call's boundary.
    unsafe { Ok(found(REnv::package_namespace(pkg)?.get(name))) }
}

/// `list(value = <value>)`, or `NULL` for `None`.
///
/// # Safety
///
/// R's main thread; `value` is unprotected.
unsafe fn found(value: Option<SEXP>) -> SEXP {
    match value {
        Some(value) => unsafe {
            let value = OwnedProtect::new(value);
            List::from_raw_pairs(vec![("value", value.get())]).into_sexp()
        },
        None => SEXP::nil(),
    }
}

/// `REnv::define(name, value)` on `env`.
/// @param env An environment.
/// @param name Character scalar name to bind.
/// @param value Any R object.
#[miniextendr(noexport)]
pub fn expr_env_define(env: EnvArg, name: &str, value: SEXP) {
    // SAFETY: R's main thread, in this call's boundary; both arguments are
    // rooted `.Call()` arguments.
    unsafe { env.0.define(name, value) }
}

/// `REnv::exists` on `env`, or `REnv::exists_inherits` when `inherits`.
/// @param env An environment.
/// @param name Character scalar name to look for.
/// @param inherits Whether to search the enclosing environments.
#[miniextendr(noexport)]
pub fn expr_env_exists(env: EnvArg, name: &str, inherits: bool) -> bool {
    // SAFETY: R's main thread; `env` is the rooted `.Call()` argument.
    unsafe {
        if inherits {
            env.0.exists_inherits(name)
        } else {
            env.0.exists(name)
        }
    }
}

/// `REnv::parent` of `env`: its enclosing environment, `NULL` for the empty
/// environment.
/// @param env An environment.
#[miniextendr(noexport)]
pub fn expr_env_parent(env: EnvArg) -> SEXP {
    // SAFETY: R's main thread; `env` is the rooted `.Call()` argument, which
    // keeps its parent reachable.
    unsafe { env.0.parent() }.map_or(SEXP::nil(), |parent| parent.as_sexp())
}

/// The symbol `name` (`as.name(name)`), interned by `RSymbol::new`.
/// @param name Character scalar name.
#[miniextendr(noexport)]
pub fn expr_symbol(name: &str) -> SEXP {
    let _sentinel = crate::quoted_tests::DropSentinel;
    // SAFETY: R's main thread, in this call's boundary.
    unsafe { RSymbol::new(name) }.as_sexp()
}

/// The value of the variable `name` in `env`, read as R evaluates a symbol
/// passed in a call: `identity(<name>)`, built with the `RSymbol` as its
/// argument and evaluated in `env`. An unbound name is R's
/// `object '<name>' not found`, as an `REvalError`.
/// @param env An environment.
/// @param name Character scalar name to look up.
#[miniextendr(noexport)]
pub fn expr_symbol_value(env: EnvArg, name: &str) -> Result<SEXP, REvalError> {
    // SAFETY: R's main thread, in this call's boundary; `env` is the rooted
    // `.Call()` argument, and a symbol needs no root.
    unsafe {
        let symbol = RSymbol::new(name);
        RCall::new("identity")
            .arg(symbol.as_sexp())
            .eval(env.0.as_sexp())
    }
}

/// Call `f()` through `RCall::eval_base`: `list(value = <value>)`, or, when
/// it raises an R error, the caught `REvalError`'s parts:
/// `list(message, classes, call, condition)`.
#[miniextendr(noexport)]
pub fn expr_catch_error(f: SEXP) -> SEXP {
    // SAFETY: R's main thread; `f` is the rooted `.Call()` argument.
    caught_parts(unsafe { RCall::from_sexp(f).eval_base() })
}

/// [`expr_catch_error`] for R source evaluated by `r_eval_str` in the global
/// environment.
/// @param code Character scalar of R source.
#[miniextendr(noexport)]
pub fn expr_catch_error_str(code: &str) -> SEXP {
    // SAFETY: R's main thread.
    caught_parts(unsafe { r_eval_str_global(code) })
}

/// `list(value = <value>)`, or the error's parts as an R list.
pub(crate) fn caught_parts(result: Result<SEXP, REvalError>) -> SEXP {
    // SAFETY: R's main thread; every part is protected (or rooted by `error`)
    // before the next allocation.
    unsafe {
        let error = match result {
            Ok(value) => {
                let value = OwnedProtect::new(value);
                return List::from_raw_pairs(vec![("value", value.get())]).into_sexp();
            }
            Err(error) => error,
        };
        let scope = ProtectScope::new();
        let message = scope.protect_raw(SEXP::scalar_string_from_str(error.message()));
        let classes = scope.protect_raw(strings(error.classes()));
        List::from_raw_pairs(vec![
            ("message", message),
            ("classes", classes),
            ("call", error.call().unwrap_or(SEXP::nil())),
            ("condition", error.condition()),
        ])
        .into_sexp()
    }
}

/// A character vector of `values`, unprotected.
fn strings(values: &[String]) -> SEXP {
    values.to_vec().into_sexp()
}

/// Call `f()` through `RCall::eval_base` and, when it raises an R error, raise
/// the package's own `mx_reraised` error with R's message.
#[miniextendr(noexport)]
pub fn expr_raise_own(f: SEXP) -> SEXP {
    // SAFETY: R's main thread; `f` is the rooted `.Call()` argument.
    match unsafe { RCall::from_sexp(f).eval_base() } {
        Ok(value) => value,
        Err(e) => rust_error!(class = "mx_reraised", "{e}"),
    }
}

/// Queue a warning, then call `f()` through `RCall::eval_base` and return its
/// error as the `Err`: R's condition is raised as it is, after the warning.
#[miniextendr(noexport)]
pub fn expr_return_err(f: SEXP) -> Result<SEXP, REvalError> {
    miniextendr_api::defer_warning!("queued before the error");
    // SAFETY: R's main thread; `f` is the rooted `.Call()` argument.
    unsafe { RCall::from_sexp(f).eval_base() }
}

/// [`expr_return_err`] for R source parsed and evaluated by `r_eval_str`: a
/// parse failure is an error Rust built, with no R condition to raise.
/// @param code Character scalar of R source.
#[miniextendr(noexport)]
pub fn expr_return_err_str(code: &str) -> Result<SEXP, REvalError> {
    miniextendr_api::defer_warning!("queued before the error");
    // SAFETY: R's main thread.
    unsafe { r_eval_str_global(code) }
}
