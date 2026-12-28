//! The promises that make calls, environments and evaluation safe to use:
//! arguments need no root of their own, a wrong thread is refused before R is
//! reached, and an R error never jumps over a Rust frame.

use crate::r_test_utils;

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};

use miniextendr_api::expression::{
    RCall, REnv, RSymbol, dollar_extract, eval_with_handlers, r_eval_str, r_eval_str_global,
    try_eval_with_handlers,
};
use miniextendr_api::gc_protect::ProtectScope;
use miniextendr_api::sys::{self, R_BaseEnv, R_GlobalEnv};
use miniextendr_api::unwind_protect::with_r_unwind_protect_or_raise;
use miniextendr_api::{IntoR, PairListExt, Preserved, Quosure, SEXP, SexpExt, TryFromSexp};

// region: Harness

/// Run `f` with `gctorture(TRUE)`, turned off again however `f` ends.
fn with_gctorture<T>(f: impl FnOnce() -> T) -> T {
    struct Off;
    impl Drop for Off {
        fn drop(&mut self) {
            r_eval_str_global("gctorture(FALSE)").unwrap();
        }
    }
    r_eval_str_global("gctorture(TRUE)").unwrap();
    let _off = Off;
    f()
}

/// Run `f` as a `#[miniextendr]` body runs, under R's `tryCatch(error = )`:
/// its value, or the message of the R error it raised.
fn catch_r_error<T, F: FnOnce() -> T>(f: F) -> Result<T, String> {
    struct Call<F, T> {
        f: Option<F>,
        outcome: Option<Result<T, String>>,
    }
    unsafe extern "C-unwind" fn body<F: FnOnce() -> T, T>(data: *mut c_void) -> SEXP {
        let call = data.cast::<Call<F, T>>();
        let f = unsafe { (*call).f.take() }.expect("body runs once");
        let value = with_r_unwind_protect_or_raise(f, None);
        unsafe { (*call).outcome = Some(Ok(value)) };
        SEXP::nil()
    }
    unsafe extern "C-unwind" fn handler<F, T>(cond: SEXP, data: *mut c_void) -> SEXP {
        let message = cond.vector_elt(0).string_elt_str(0).map(str::to_owned);
        unsafe { (*data.cast::<Call<F, T>>()).outcome = Some(Err(message.unwrap())) };
        SEXP::nil()
    }
    unsafe extern "C-unwind" {
        fn R_tryCatchError(
            body: unsafe extern "C-unwind" fn(*mut c_void) -> SEXP,
            bdata: *mut c_void,
            handler: unsafe extern "C-unwind" fn(SEXP, *mut c_void) -> SEXP,
            hdata: *mut c_void,
        ) -> SEXP;
    }
    let mut call = Call {
        f: Some(f),
        outcome: None,
    };
    let data = (&raw mut call).cast();
    unsafe { R_tryCatchError(body::<F, T>, data, handler::<F, T>, data) };
    call.outcome.expect("the body or the handler ran")
}

/// Whether `f` is left through its Rust frames (its values dropped) with an
/// `Err`, not by an R jump over them.
fn returns_err_without_a_jump<T, E: std::fmt::Display>(f: impl FnOnce() -> Result<T, E>) -> String {
    struct Flag<'a>(&'a mut bool);
    impl Drop for Flag<'_> {
        fn drop(&mut self) {
            *self.0 = true;
        }
    }
    let mut dropped = false;
    let flag = Flag(&mut dropped);
    let outcome = catch_r_error(move || {
        let _flag = flag;
        f().map(drop).map_err(|e| e.to_string())
    });
    assert!(dropped, "an R error jumped over a Rust frame: {outcome:?}");
    outcome
        .expect("no R error leaves the body")
        .expect_err("the call fails")
}

fn panic_message<T>(f: impl FnOnce() -> T) -> String {
    let payload = catch_unwind(AssertUnwindSafe(f))
        .err()
        .expect("the closure panics");
    miniextendr_api::unwind_protect::panic_payload_to_string(&*payload).into_owned()
}

fn collect() {
    unsafe { sys::R_gc() };
}

// endregion

// region: Rooting

/// Arguments nothing else roots survive collections between building the call
/// and evaluating it, and between two evaluations.
#[test]
fn a_call_roots_fresh_arguments() {
    r_test_utils::with_r_thread(|| {
        let call = RCall::new("c")
            .arg(vec![1, 2, 3].into_sexp())
            .named_arg("four", 4.into_sexp());
        for _ in 0..2 {
            collect();
            for _ in 0..1_000 {
                std::hint::black_box(vec![-1, -1, -1].into_sexp());
            }
            let value = call.eval_base_as::<Vec<i32>>().unwrap();
            assert_eq!(value, [1, 2, 3, 4]);
        }
        // A fresh closure as the function.
        let call = RCall::from_sexp(r_eval_str_global("function(x) x + 1L").unwrap());
        collect();
        let value = call.arg_value(1).eval_base_as::<i32>();
        assert_eq!(value.unwrap(), 2);
    });
}

#[test]
fn a_call_roots_fresh_arguments_under_gctorture() {
    r_test_utils::with_r_thread(|| {
        let values = with_gctorture(|| unsafe {
            let call = RCall::new("sum")
                .arg(vec![1, 2, 3].into_sexp())
                .named_arg("a", 4.into_sexp())
                .bound_arg("bound_value", 5.into_sexp());
            // A fresh environment, held by nothing but the evaluation.
            let env = || r_eval_str("new.env()", R_BaseEnv).unwrap();
            [
                call.eval_as::<i32>(env()).unwrap(),
                Preserved::new(call.eval_with_handlers(env()))
                    .as_integer()
                    .unwrap(),
                Preserved::new(call.try_eval_with_handlers(env()).unwrap())
                    .as_integer()
                    .unwrap(),
            ]
        });
        assert_eq!(values, [15; 3]);
    });
}

/// `eval_with_handlers` and `try_eval_with_handlers` root the call and the
/// environment they are given.
#[test]
fn evaluators_root_a_fresh_expression() {
    r_test_utils::with_r_thread(|| {
        // The argument is reachable only through the unrooted call.
        let fresh = || RCall::new("sum").arg_value(vec![20, 22]).build();
        with_gctorture(|| unsafe {
            let value = Preserved::new(eval_with_handlers(fresh(), R_BaseEnv));
            assert_eq!(value.as_integer(), Some(42));
            let value = Preserved::new(try_eval_with_handlers(fresh(), R_BaseEnv).unwrap());
            assert_eq!(value.as_integer(), Some(42));
        });
    });
}

/// `Quosure::new` roots the expression and environment while it loads rlang.
#[test]
fn a_new_quosure_roots_its_parts() {
    r_test_utils::with_r_thread(|| {
        let rlang = "requireNamespace('rlang', quietly = TRUE)";
        if r_eval_str_global(rlang).unwrap().as_logical() != Some(true) {
            return;
        }
        let scope = unsafe { ProtectScope::new() };
        with_gctorture(|| {
            // One fresh object at a time: the other is rooted.
            let expr = RCall::new("sum").arg_value(vec![20, 22]).build();
            let quosure = unsafe { Quosure::new(expr, R_GlobalEnv, &scope) };
            assert_eq!(
                Vec::<i32>::try_from_sexp(quosure.expr().cdr().car()).unwrap(),
                [20, 22]
            );

            let env = unsafe { r_eval_str("list2env(list(z = 7L))", R_BaseEnv) }.unwrap();
            let quosure = Quosure::new(RSymbol::new("z").as_sexp(), env, &scope);
            let z = REnv::from_sexp(quosure.env()).get("z");
            assert_eq!(z.unwrap().as_integer(), Some(7));
        });
    });
}

/// `Quosure::rooted` keeps a quosure nothing else holds.
#[test]
fn a_rooted_quosure_outlives_its_source() {
    r_test_utils::with_r_thread(|| {
        let scope = unsafe { ProtectScope::new() };
        let source = "structure(as.call(list(as.name('~'), 'NAME')), \
                      class = c('quosure', 'formula'), .Environment = new.env())";
        let names = with_gctorture(|| {
            let quosure = Quosure::rooted(r_eval_str_global(source).unwrap(), &scope).unwrap();
            assert!(Quosure::rooted(1.into_sexp(), &scope).is_none());
            for _ in 0..10 {
                std::hint::black_box("OTHER".into_sexp());
            }
            assert!(quosure.env().is_environment());
            quosure.as_name().unwrap().map(str::to_owned)
        });
        assert_eq!(names.as_deref(), Some("NAME"));
    });
}

// endregion

// region: Threads

/// Every constructor and evaluator panics off R's main thread, before R runs.
#[test]
fn another_thread_is_refused() {
    r_test_utils::with_r_thread(|| {
        let attempts: [(&str, fn()); 9] = [
            ("RSymbol::new", || {
                RSymbol::new("x");
            }),
            ("RCall::new", || drop(RCall::new("sum"))),
            ("RCall::from_sexp", || {
                drop(RCall::from_sexp(SEXP::nil()));
            }),
            ("RCall::namespaced", || {
                drop(RCall::namespaced("stats", "sd"));
            }),
            ("REnv::package_namespace", || {
                drop(REnv::package_namespace("stats"));
            }),
            ("REnv::from_sexp", || {
                unsafe { REnv::from_sexp(R_BaseEnv) };
            }),
            ("REnv::get", || {
                REnv::base().get("pi");
            }),
            ("eval_with_handlers", || {
                unsafe { eval_with_handlers(SEXP::nil(), R_BaseEnv) };
            }),
            ("r_eval_str", || drop(r_eval_str_global("1"))),
        ];
        for (name, attempt) in attempts {
            let message = std::thread::spawn(move || panic_message(attempt))
                .join()
                .unwrap();
            assert!(
                message.contains("other than R's main thread"),
                "{name}: {message}"
            );
        }
    });
}

// endregion

// region: R errors

/// R's lexer raises an R error for a malformed escape instead of returning a
/// parse status.
#[test]
fn a_lexer_error_is_an_err() {
    r_test_utils::with_r_thread(|| {
        let message = returns_err_without_a_jump(|| r_eval_str_global(r#""\xZZ""#));
        assert!(message.contains("without hex digits"), "{message}");
        // The parser is usable again.
        let value = r_eval_str_global("1L; 2L").unwrap();
        assert_eq!(value.as_integer(), Some(2));
    });
}

/// R's strings can't hold a NUL byte.
#[test]
fn a_nul_byte_is_an_err() {
    r_test_utils::with_r_thread(|| {
        let message = returns_err_without_a_jump(|| r_eval_str_global("1L\0"));
        assert_eq!(message, "R source contains a NUL byte");
        let message = returns_err_without_a_jump(|| REnv::package_namespace("a\0b"));
        assert_eq!(message, "package name contains a NUL byte");
        let message = returns_err_without_a_jump(|| dollar_extract(SEXP::nil(), "a\0"));
        assert_eq!(message, "element name contains a NUL byte");
    });
}

/// R evaluates in an environment only.
#[test]
fn a_non_environment_is_refused() {
    r_test_utils::with_r_thread(|| {
        let not_env = Preserved::new(1);
        let message = panic_message(|| REnv::from_sexp(*not_env));
        assert_eq!(message, "expected an environment, got integer");

        let call = RCall::new("sum").arg_value(1);
        returns_err_without_a_jump(|| call.eval(*not_env));
        returns_err_without_a_jump(|| call.try_eval_with_handlers(*not_env));

        // Bound arguments get an environment enclosed by the one given, which
        // R does not check.
        let call = RCall::new("sum").bound_arg("x", 1.into_sexp());
        let message = panic_message(|| call.eval(*not_env));
        assert_eq!(message, "expected an environment, got integer");
    });
}

/// Without a boundary an R error leaves as a Rust panic, and R goes on.
#[test]
fn an_error_outside_a_boundary_is_a_panic() {
    r_test_utils::with_r_thread(|| {
        let depth = miniextendr_api::protect_headroom::protect_stack_depth();
        let call = RCall::new("stop").arg_value("boom");
        for _ in 0..3 {
            let outcome = catch_unwind(AssertUnwindSafe(|| unsafe {
                call.eval_with_handlers(R_BaseEnv)
            }));
            assert!(outcome.is_err());
            let error = call.eval_base().unwrap_err();
            assert_eq!(error.message(), "boom");
            assert!(catch_unwind(AssertUnwindSafe(|| error.reraise())).is_err());
        }
        collect();
        assert_eq!(
            miniextendr_api::protect_headroom::protect_stack_depth(),
            depth
        );
    });
}

// endregion
