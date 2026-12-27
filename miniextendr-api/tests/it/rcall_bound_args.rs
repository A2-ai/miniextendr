//! `RCall::bound_arg` / `named_bound_arg`: arguments bound to a name in an
//! environment of the evaluation's own, so the call shows names (#2048).

use crate::r_test_utils::with_r_thread;

use std::panic::{AssertUnwindSafe, catch_unwind};

use miniextendr_api::expression::{RCall, REnv, REvalError, r_eval_str, r_eval_str_global};
use miniextendr_api::gc_protect::{OwnedProtect, ProtectScope};
use miniextendr_api::unwind_protect::{panic_payload_to_string, with_r_unwind_protect_or_raise};
use miniextendr_api::{IntoR, SEXP, SexpExt, sys};

/// An environment holding what `code` binds, enclosed by the base environment.
unsafe fn env_with(scope: &ProtectScope, code: &str) -> SEXP {
    let code = format!("local({{ {code}; environment() }}, new.env(parent = baseenv()))");
    unsafe { scope.protect_raw(r_eval_str_global(&code).unwrap()) }
}

/// `value`, a language object, as R source.
unsafe fn deparse(value: SEXP) -> String {
    unsafe { RCall::new("deparse").quoted_arg(value).eval_base_as() }.unwrap()
}

/// `ls(env)`.
unsafe fn names(env: SEXP) -> Vec<String> {
    unsafe { RCall::new("ls").arg(env).eval_base_as() }.unwrap()
}

/// The message `f` panics with.
fn panic_message(f: impl FnOnce() -> RCall) -> String {
    let payload = catch_unwind(AssertUnwindSafe(|| drop(f()))).expect_err("the builder refuses");
    panic_payload_to_string(&*payload).into_owned()
}

#[test]
fn every_evaluator_shows_names_and_binds_the_values() {
    with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let env = env_with(
            &scope,
            "f <- function(a, na.rm) c(deparse(sys.call()), deparse(match.call()), a, na.rm)",
        );
        let call = || {
            RCall::new("f")
                .bound_arg("x", "data".into_sexp())
                .named_bound_arg("na.rm", "flag", "yes".into_sexp())
        };
        let expected = [
            "f(x, na.rm = flag)",
            "f(a = x, na.rm = flag)",
            "data",
            "yes",
        ];
        let strings = |value: SEXP| -> Vec<String> {
            let value = OwnedProtect::new(value);
            (0..value.get().xlength())
                .map(|i| value.get().string_elt_str(i).unwrap().to_owned())
                .collect()
        };

        assert_eq!(strings(call().eval(env).unwrap()), expected);
        assert_eq!(call().eval_as::<Vec<String>>(env).unwrap(), expected);
        let kept = with_r_unwind_protect_or_raise(|| strings(call().eval_with_handlers(env)), None);
        assert_eq!(kept, expected);
        let tried = with_r_unwind_protect_or_raise(
            || call().try_eval_with_handlers(env).map(strings).ok(),
            None,
        );
        assert_eq!(tried.unwrap(), expected);

        // The base-environment forms.
        let sum = || RCall::new("sum").bound_arg("x", vec![1, 2].into_sexp());
        assert_eq!(sum().eval_base().unwrap().as_integer(), Some(3));
        assert_eq!(sum().eval_base_as::<i32>().unwrap(), 3);

        // Nothing was bound in the environment given.
        assert_eq!(names(env), ["f"]);
    });
}

#[test]
fn a_failing_call_reports_the_names() {
    with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let env = env_with(&scope, "f <- function(a, b) stop('no')");
        let call = RCall::new("f")
            .bound_arg("x", vec![1, 2, 3].into_sexp())
            .bound_arg("y", "data".into_sexp());
        let check = |error: REvalError| {
            assert_eq!(error.message(), "no");
            assert_eq!(deparse(error.call().unwrap()), "f(x, y)");
        };
        check(call.eval(env).unwrap_err());
        let error = with_r_unwind_protect_or_raise(|| call.try_eval_with_handlers(env).err(), None);
        check(error.unwrap());
    });
}

#[test]
fn values_arrive_unevaluated_and_unchanged() {
    with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let env = env_with(&scope, "f <- function(a) a");
        for code in [
            "NULL",
            "quote(stop('evaluated'))",
            "quote(mx_unbound_symbol)",
            "c(a = 1, b = NA)",
            "sum",
            "globalenv()",
        ] {
            let value = scope.protect_raw(r_eval_str_global(code).unwrap());
            let got = RCall::new("f").bound_arg("x", value).eval(env).unwrap();
            assert_eq!(got, value, "{code}");
        }
    });
}

#[test]
fn other_names_resolve_in_the_given_environment() {
    with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let env = env_with(
            &scope,
            "free <- 10L; x <- 'hidden'; f <- function(a, b) a + b",
        );
        let value = RCall::new("f")
            .bound_arg("x", 1.into_sexp())
            .arg(SEXP::symbol("free"))
            .eval_as::<i32>(env)
            .unwrap();
        assert_eq!(value, 11);
        // The given environment's own `x` is as it was.
        assert_eq!(
            REnv::from_sexp(env).get("x").unwrap().string_elt_str(0),
            Some("hidden")
        );

        // `...` of a frame given as the environment is found from the call's.
        let frame = scope.protect_raw(
            r_eval_str("(function(...) environment())(2L, 3L)", sys::R_BaseEnv).unwrap(),
        );
        let sum = RCall::new("sum").bound_arg("x", 1.into_sexp()).dots();
        assert_eq!(sum.eval_as::<i32>(frame).unwrap(), 6);
    });
}

#[test]
fn each_evaluation_has_its_own_environment() {
    with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let env = env_with(
            &scope,
            "f <- function(a) { assign('x', 'changed', envir = parent.frame()); parent.frame() }
             g <- function(a) a",
        );
        let call = RCall::new("f").bound_arg("x", 1.into_sexp());
        let first = scope.protect_raw(call.eval(env).unwrap());
        let second = scope.protect_raw(call.eval(env).unwrap());
        assert_ne!(first, second);
        assert_ne!(first, env);

        let call = RCall::new("g").bound_arg("x", 1.into_sexp());
        assert_eq!(call.eval_as::<i32>(env).unwrap(), 1);
        // Growing the call after an evaluation leaves its first binding.
        let call = call.named_bound_arg("b", "y", 2.into_sexp());
        assert_eq!(deparse(call.build()), "g(x, b = y)");
        let error = call.eval(env).unwrap_err();
        assert_eq!(error.message(), "unused argument (b = y)");
        assert_eq!(names(env), ["f", "g"]);
    });
}

#[test]
fn only_a_function_clashes_with_the_name_called() {
    with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let env = env_with(&scope, "f <- function(a) list('f', a)");
        // R skips a binding that is not a function when it looks for one.
        for code in ["1L", "NULL", "quote(f)", "quote(f(1))"] {
            let value = scope.protect_raw(r_eval_str_global(code).unwrap());
            let out = RCall::new("f").bound_arg("f", value).eval(env).unwrap();
            assert_eq!(out.vector_elt(0).string_elt_str(0), Some("f"), "{code}");
            assert_eq!(out.vector_elt(1), value, "{code}");
        }
        // A function under another name is an ordinary value.
        let sum = scope.protect_raw(r_eval_str_global("sum").unwrap());
        let out = RCall::new("f").bound_arg("g", sum).eval(env).unwrap();
        assert_eq!(out.vector_elt(1), sum);

        let closure = scope.protect_raw(r_eval_str_global("function(a) 'wrong'").unwrap());
        for fun in [sum, closure] {
            let expected = "cannot bind a function to `f`: the call would call it instead of \
                            the function it names";
            assert_eq!(
                panic_message(|| RCall::new("f").bound_arg("f", fun)),
                expected
            );
            assert_eq!(
                panic_message(|| RCall::new("f").named_bound_arg("a", "f", fun)),
                expected
            );
        }
        // What the refusal prevents: R calls the binding nearest to the call.
        REnv::from_sexp(env).define("wrong", closure);
        let shadowed = r_eval_str("local({ f <- wrong; f(1) })", env).unwrap();
        assert_eq!(shadowed.string_elt_str(0), Some("wrong"));
    });
}

#[test]
fn a_name_is_bound_once_and_is_not_a_dots_name() {
    with_r_thread(|| unsafe {
        let bound = || RCall::new("list").bound_arg("x", 1.into_sexp());
        let expected = "`x` is already bound to an argument of this call";
        assert_eq!(
            panic_message(|| bound()
                .bound_arg("y", 2.into_sexp())
                .bound_arg("x", 3.into_sexp())),
            expected
        );
        assert_eq!(
            panic_message(|| bound().named_bound_arg("b", "x", SEXP::nil())),
            expected
        );
        for name in ["...", "..1", "..12"] {
            assert_eq!(
                panic_message(|| bound().bound_arg(name, SEXP::nil())),
                format!("cannot bind an argument to `{name}`: R reads it from a function's dots")
            );
        }
        for name in ["..", "..a", "...x", "a b"] {
            assert_eq!(
                bound()
                    .bound_arg(name, 2.into_sexp())
                    .eval_base()
                    .unwrap()
                    .xlength(),
                2,
                "{name}"
            );
        }
        panic_message(|| bound().bound_arg("", SEXP::nil()));
        assert_eq!(
            panic_message(|| bound().bound_arg("a\0b", SEXP::nil())),
            "binding name contains a NUL at byte offset 1"
        );
    });
}
