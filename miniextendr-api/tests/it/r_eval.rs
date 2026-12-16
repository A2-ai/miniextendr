//! Integration tests for the `r!` / `r_str!` eval macros and the underlying
//! `r_eval_str` parse + eval helper (issue #687).
//!
//! These exercise the real R runtime: parse a string of R source, evaluate it
//! with full GC protection, and verify the parse-error path returns `Err`
//! rather than segfaulting or silently producing a wrong value.
//!
//! The `r_lowering_*` tests specifically exercise the `Rf_lang*` lowering path
//! added in PR #938 item 2: they verify that lowered calls produce results
//! identical to the string-eval fallback path.

use crate::r_test_utils;

use miniextendr_api::condition::RError;
use miniextendr_api::expression::{RCall, REnv, r_eval_str};
use miniextendr_api::sys::R_GlobalEnv;
use miniextendr_api::{SEXP, SEXPTYPE, SexpExt, r, r_str};

#[test]
fn r_eval_suite() {
    r_test_utils::with_r_thread(|| {
        test_r_str_arithmetic();
        test_r_macro_arithmetic();
        test_assignment_and_lookup();
        test_env_form();
        test_empty_source();
        test_parse_error_is_err();
        test_eval_error_is_err();
        test_dynamic_format_string();
    });
}

#[test]
fn r_lowering_suite() {
    r_test_utils::with_r_thread(|| {
        test_lowering_c_integers();
        test_lowering_sum();
        test_lowering_paste();
        test_lowering_named_arg();
        test_lowering_nested_call();
        test_lowering_namespaced();
        test_namespaced_invalid_names();
        test_lowering_identity_true();
        test_lowering_is_null_null();
        test_lowering_bare_na_is_logical();
        test_lowering_complex_na();
        test_r_interpolation();
        test_r_interpolation_errors();
        test_lowering_plain_numeric_is_double();
        test_lowering_fallback_arithmetic();
        test_lowering_fallback_assignment_sequence();
    });
}

/// `r_str!("1L + 2L")` → INTSXP 3.
fn test_r_str_arithmetic() {
    let result = r_str!("1L + 2L").expect("1L + 2L should evaluate");
    assert_eq!(result.as_integer(), Some(3), "expected INTSXP 3");
}

/// `r!(1L + 2L)` (token form) lowers to the same static string and yields 3.
fn test_r_macro_arithmetic() {
    let result = r!(1L + 2L).expect("r!(1L + 2L) should evaluate");
    assert_eq!(result.as_integer(), Some(3), "expected INTSXP 3");

    // A more elaborate single-expression call tree (the issue's motivating
    // shape): nested calls + string args, all in one token stream.
    let nchars = r!(nchar("hello")).expect("nchar(\"hello\") should evaluate");
    assert_eq!(nchars.as_integer(), Some(5));
}

/// Symbol / environment case: assign into the global env, then read it back.
/// Verifies that side-effecting statements take effect and the *last*
/// expression's value is what comes back.
fn test_assignment_and_lookup() {
    // Assignment is not a valid Rust `expr`, so it must go through the token
    // stream (`r!`) or the string form (`r_str!`).
    let assigned = r!(.mx687_x <- 41L + 1L).expect("assignment should evaluate");
    // `<-` returns its value invisibly; we get 42 back.
    assert_eq!(assigned.as_integer(), Some(42));

    let looked_up = r_str!(".mx687_x").expect("lookup should evaluate");
    assert_eq!(looked_up.as_integer(), Some(42));
}

/// Explicit environment form: evaluate in a fresh child environment and confirm
/// the binding lands there, not in the global env.
fn test_env_form() {
    // Build a new environment and bind it in R, then evaluate against it.
    let env = r_str!("new.env()").expect("new.env() should evaluate");
    // env is unprotected; protect it across the next eval (which allocates).
    let _guard = unsafe { miniextendr_api::OwnedProtect::new(env) };

    let v = r!(env: env; local_val <- 7L; local_val * 6L).expect("env eval should work");
    assert_eq!(v.as_integer(), Some(42));

    // The binding must NOT have leaked into the global env.
    let exists = r_str!("exists(\"local_val\", envir = globalenv(), inherits = FALSE)")
        .expect("exists() should evaluate");
    assert_eq!(exists.as_logical(), Some(false));
}

/// Blank source yields `R_NilValue`.
fn test_empty_source() {
    let nil = r_str!("   ").expect("whitespace-only source should be Ok(NULL)");
    assert!(nil.is_nil(), "blank source should evaluate to NULL");
}

/// A genuine R syntax error must return `Err`, not crash or wrong-answer. It
/// has no R condition, so it comes back as a `simpleError` built for it.
fn test_parse_error_is_err() {
    // Unbalanced paren — a classic parse failure.
    let err =
        unsafe { r_eval_str("1 + (2", R_GlobalEnv) }.expect_err("unbalanced paren must be an Err");
    assert_eq!(
        err.message(),
        "incomplete R expression (unbalanced delimiter?): 1 + (2"
    );
    assert_eq!(err.classes(), ["simpleError", "error", "condition"]);
    assert!(err.call().is_none());
    assert!(err.condition().inherits_class(c"error"));

    // Outright garbage tokens.
    let err2 = unsafe { r_eval_str("if if if", R_GlobalEnv) }.expect_err("garbage must be an Err");
    assert!(err2.message().contains("syntax error"), "got: {err2}");
}

/// A runtime R error (valid syntax, failing eval) is captured as `Err`
/// holding R's condition: the message alone, no call for a `stop()` at the
/// top of the source.
fn test_eval_error_is_err() {
    let err = r_str!("stop(\"boom from R\")").expect_err("stop() should surface as Err");
    assert_eq!(err.message(), "boom from R");
    assert_eq!(
        err.to_string(),
        "boom from R",
        "Display is the message alone"
    );
    assert_eq!(err.classes(), ["simpleError", "error", "condition"]);
    assert!(
        err.call().is_none(),
        "a top-level stop() has no call of its own"
    );
    assert!(err.condition().inherits_class(c"simpleError"));

    // Calling an undefined function is also an eval-time error.
    let err2 = r_str!("this_function_does_not_exist_687()")
        .expect_err("undefined function should surface as Err");
    assert!(
        err2.message()
            .contains("could not find function \"this_function_does_not_exist_687\""),
        "got: {err2}"
    );
}

#[test]
fn r_eval_error_suite() {
    r_test_utils::with_r_thread(|| {
        test_classed_condition_from_function();
        test_nested_error_has_no_traceback();
        test_err_parts_carry_the_r_condition();
        test_missing_package_condition();
        test_error_survives_gc();
    });
}

#[test]
fn rejected_symbol_names_leave_the_embedded_session_usable() {
    use miniextendr_api::expression::RSymbol;
    use std::ffi::CString;
    use std::panic::catch_unwind;

    r_test_utils::with_r_thread(|| unsafe {
        let longest = "x".repeat(10_000);
        let too_long = format!("{longest}x");
        assert_eq!(RSymbol::new(&longest).as_sexp(), SEXP::symbol(&longest));
        for (name, reason) in [
            ("", "zero-length variable name"),
            (&*too_long, "10000 bytes"),
        ] {
            let native = CString::new(name).unwrap();
            let errors = [
                catch_unwind(|| {
                    RSymbol::from_cstr(&native);
                }),
                catch_unwind(|| {
                    RCall::new(name);
                }),
                catch_unwind(|| {
                    RCall::from_cstr(&native);
                }),
                catch_unwind(|| {
                    RCall::namespaced(name, "sum").unwrap();
                }),
                catch_unwind(|| {
                    RCall::namespaced("base", name).unwrap();
                }),
                catch_unwind(|| {
                    RCall::new("list").named_value(name, 1).build();
                }),
                catch_unwind(|| {
                    SEXP::symbol(name);
                }),
                catch_unwind(|| {
                    SEXP::install_char(SEXP::charsxp(name));
                }),
            ];
            for err in errors {
                let payload = err.unwrap_err();
                let message = miniextendr_api::unwind_protect::panic_payload_to_string(&*payload);
                assert!(message.contains(reason), "{message}");
            }
        }
        let utf8 = SEXP::symbol("café");
        assert_eq!(utf8, SEXP::install_char(SEXP::charsxp("café")));
        assert_eq!(
            RCall::new("sum")
                .arg_value(3)
                .eval_base_as::<i32>()
                .unwrap(),
            3
        );
    });
}

#[test]
fn r_call_value_suite() {
    r_test_utils::with_r_thread(|| {
        test_arg_value_and_named_value();
        test_arg_value_rooted_under_gctorture();
        test_build_then_append();
        test_eval_then_append();
        test_eval_as_in_env();
        test_eval_as_r_error();
        test_eval_as_unreadable_result();
    });
}

/// `arg_value` / `named_value` convert Rust values in place, and
/// `eval_base_as` reads the result back.
fn test_arg_value_and_named_value() {
    let pasted: Vec<String> = unsafe {
        RCall::new("paste")
            .arg_value("a")
            .arg_value(vec![1i32, 2])
            .named_value("sep", "-")
            .eval_base_as()
    }
    .expect("paste() evaluates");
    assert_eq!(pasted, ["a-1", "a-2"]);
}

/// Repeated builds share argument cells. Editing a private copy and
/// appending to the builder both leave previously built calls alone.
fn test_build_then_append() {
    use miniextendr_api::{OwnedProtect, PairListExt};

    unsafe {
        let empty = RCall::new("list");
        let zero = OwnedProtect::new(empty.build());
        let call = empty.arg_value(1).named_value("x", 2).named_value("x", 3);
        let first = OwnedProtect::new(call.build());
        let again = OwnedProtect::new(call.build());
        assert_ne!(first.get(), again.get());
        assert_eq!(first.get().cdr(), again.get().cdr());

        let edit = OwnedProtect::new(first.get().shallow_duplicate());
        edit.get().cdr().set_car(SEXP::scalar_integer(99));
        assert_eq!(edit.get().cdr().car().as_integer(), Some(99));

        let call = call.arg_value(4).named_value("y", 5);
        let last = OwnedProtect::new(call.build());
        drop(call);
        assert!(zero.get().cdr().is_nil());
        assert_eq!(first.get().cdr().car(), last.get().cdr().car());
        let expected = OwnedProtect::new(r_str!("quote(list(1L, x = 2L, x = 3L))").unwrap());
        assert_r_identical(first.get(), expected.get());
        assert_r_identical(again.get(), expected.get());
        assert_r_identical(
            last.get(),
            r_str!("quote(list(1L, x = 2L, x = 3L, 4L, y = 5L))").unwrap(),
        );
    }
}

/// Evaluation can hand the call back to R. Its arguments must stay put too.
fn test_eval_then_append() {
    use miniextendr_api::{OwnedProtect, PairListExt};

    unsafe {
        let call = RCall::from_sexp(r_str!("function(...) sys.call()").unwrap()).arg_value(1);
        let first = OwnedProtect::new(call.eval_base().unwrap());
        let again = OwnedProtect::new(call.eval_base().unwrap());
        let call = call.named_value("more", 2);
        let last = OwnedProtect::new(call.eval_base().unwrap());
        assert_r_identical(first.get(), again.get());
        assert_eq!(first.get().args().count(), 1);
        assert_eq!(last.get().args().count(), 2);
        assert_eq!(last.get().args().last().unwrap().0, Some("more"));
    }
}

/// Every converted argument stays rooted while later ones allocate, with a
/// collection at every allocation.
fn test_arg_value_rooted_under_gctorture() {
    r_str!("gctorture(TRUE)").expect("gctorture(TRUE)");
    let joined: Result<Vec<String>, _> = unsafe {
        RCall::new("paste")
            .arg_value(vec!["x".to_string(), "y".to_string()])
            .arg_value(vec![1.5f64, 2.5])
            .arg_value(vec![Some(3i32), None])
            .named_value("sep", ":")
            .eval_base_as()
    };
    r_str!("gctorture(FALSE)").expect("gctorture(FALSE)");
    assert_eq!(joined.expect("paste() evaluates"), ["x:1.5:3", "y:2.5:NA"]);
}

/// `eval_as` evaluates in the environment given.
fn test_eval_as_in_env() {
    let env = fresh_env();
    r_str!("twice <- function(x) x * 2", env = env.get()).expect("defining twice() works");
    let doubled: Vec<f64> = unsafe {
        RCall::new("twice")
            .arg_value(vec![1.0f64, 21.0])
            .eval_as(env.get())
    }
    .expect("twice() evaluates");
    assert_eq!(doubled, [2.0, 42.0]);
}

/// An R error comes back as the caught condition, as from `eval`.
fn test_eval_as_r_error() {
    let err = unsafe { RCall::new("stop").arg_value("boom").eval_base_as::<i32>() }
        .expect_err("stop() raises");
    assert_eq!(err.message(), "boom");
    assert!(err.inherits("simpleError"));
}

/// A result `T` can't read is a `simpleError` with the conversion's message
/// and no call.
fn test_eval_as_unreadable_result() {
    let err = unsafe {
        RCall::new("list")
            .arg_value(1i32)
            .eval_base_as::<Vec<f64>>()
    }
    .expect_err("a list is not a double vector");
    assert!(!err.message().is_empty());
    assert_eq!(err.classes(), ["simpleError", "error", "condition"]);
    assert!(err.call().is_none());
}

/// A fresh child of the global environment, rooted for the caller.
fn fresh_env() -> miniextendr_api::OwnedProtect {
    let env = r_str!("new.env()").expect("new.env() evaluates");
    unsafe { miniextendr_api::OwnedProtect::new(env) }
}

/// The head of a call: its function name, for `f(...)`.
fn head(call: SEXP) -> SEXP {
    unsafe { miniextendr_api::sys::CAR(call) }
}

/// A classed condition raised by the called function arrives with its class
/// vector, its message and its call.
fn test_classed_condition_from_function() {
    let env = fresh_env();
    r_str!(
        r#"check_input <- function(x) {
            stop(errorCondition("bad input", class = "my_input_error", call = sys.call()))
        }"#,
        env = env.get()
    )
    .expect("defining the function works");

    let err = unsafe {
        let one = miniextendr_api::OwnedProtect::new(SEXP::scalar_integer(1));
        RCall::new("check_input").arg(one.get()).eval(env.get())
    }
    .expect_err("check_input() raises");
    assert_eq!(err.message(), "bad input");
    assert_eq!(err.classes(), ["my_input_error", "error", "condition"]);
    assert!(err.inherits("my_input_error"));
    assert!(!err.inherits("simpleError"));

    let call = err.call().expect("the condition has a call");
    assert_eq!(call.type_of(), SEXPTYPE::LANGSXP);
    assert_eq!(head(call), SEXP::symbol("check_input"));
    assert!(err.condition().inherits_class(c"my_input_error"));
}

/// A `stop()` two functions deep, with `showErrorCalls` on (as in `Rscript`):
/// R's printed error would read `Error in g() : boom` plus a `Calls: f -> g`
/// line; the caught message is `boom` and the call `g()`.
fn test_nested_error_has_no_traceback() {
    let env = fresh_env();
    r_str!(
        r#"f <- function() g(); g <- function() stop("boom")"#,
        env = env.get()
    )
    .expect("defining the functions works");

    let old = r_str!("options(showErrorCalls = TRUE)").expect("options() evaluates");
    let old = unsafe { miniextendr_api::OwnedProtect::new(old) };
    let err = unsafe { RCall::new("f").eval(env.get()) }.expect_err("f() raises");
    unsafe { RCall::new("options").arg(old.get()).eval_base() }.expect("options restored");

    assert_eq!(err.message(), "boom");
    let call = err.call().expect("stop() inside g() has a call");
    assert_eq!(head(call), SEXP::symbol("g"));
}

/// Returned as an `Err`, a caught error is raised as R's own condition
/// object: its parts carry it, with no classes of their own. A failure Rust
/// built (a parse failure) carries none and is raised from its message.
fn test_err_parts_carry_the_r_condition() {
    let err = r_str!(r#"stop(errorCondition("x", call = quote(fit(x)), class = c("vctrs_error_x", "rlang_error")))"#)
        .expect_err("raises");
    let parts = miniextendr_api::condition::into_r_err_parts(&err);
    assert_eq!(parts.message, "x");
    assert!(parts.class.is_empty());
    // SAFETY: this suite runs on the R thread. The tag and the error root
    // both objects through the identity check.
    let tagged = unsafe {
        miniextendr_api::gc_protect::OwnedProtect::new(
            miniextendr_api::error_value::result_err_condition_value(parts, None),
        )
    };
    assert_eq!(tagged.get().vector_elt(0), err.condition());

    // Converted to `RError` (Send, takes data fields): R's message, the
    // classes given.
    let carried = RError::from(err).class("pkg_error");
    assert_eq!(carried.message_str(), "x");
    assert_eq!(carried.classes(), ["pkg_error"]);

    let err = unsafe { r_eval_str("1 +)", R_GlobalEnv) }.expect_err("a parse failure is an Err");
    let parts = miniextendr_api::condition::into_r_err_parts(&err);
    assert!(parts.r_condition.is_none());
    assert_eq!(parts.message, err.message());
}

/// `REnv::package_namespace` for a package that is not installed returns R's
/// `packageNotFoundError`, message included.
fn test_missing_package_condition() {
    let err = unsafe { REnv::package_namespace("mxNoSuchPackage1861") }
        .map(|_| ())
        .expect_err("no such package");
    assert!(err.inherits("packageNotFoundError"), "{:?}", err.classes());
    assert!(
        err.message()
            .contains("there is no package called \u{2018}mxNoSuchPackage1861\u{2019}")
            || err
                .message()
                .contains("there is no package called 'mxNoSuchPackage1861'"),
        "got: {err}"
    );
}

/// The condition and its call stay rooted while the error is held across
/// collections.
fn test_error_survives_gc() {
    let env = fresh_env();
    r_str!(
        r#"h <- function() {
            stop(errorCondition(paste("held", "error"), class = "held_error", call = sys.call()))
        }"#,
        env = env.get()
    )
    .expect("defining the function works");
    let err = unsafe { RCall::new("h").eval(env.get()) }.expect_err("h() raises");
    for _ in 0..5 {
        r_str!("invisible(lapply(1:200, function(i) paste(i, 'x'))); gc()").expect("gc runs");
    }
    assert_eq!(err.message(), "held error");
    assert!(err.condition().inherits_class(c"held_error"));
    let message = err.condition().vector_elt(0);
    assert_eq!(message.string_elt_str(0), Some("held error"));
    assert_eq!(head(err.call().expect("h() call")), SEXP::symbol("h"));
}

/// The runtime-string use case from the issue: `format!`-built source.
fn test_dynamic_format_string() {
    let obj = "c(1L, 2L, 3L, 4L)";
    let code = format!("sum({obj})");
    let total = r_str!(&code).expect("dynamic sum should evaluate");
    assert_eq!(total.as_integer(), Some(10));
}

// region: Lowering equivalence tests

/// Helper: assert two SEXPs are identical via R's `identical()`.
fn assert_r_identical(a: miniextendr_api::SEXP, b: miniextendr_api::SEXP) {
    // R_compute_identical returns Rboolean (TRUE=1, FALSE=0).
    // Use From<Rboolean> for bool to convert without naming the private enum.
    let result = unsafe { miniextendr_api::sys::R_compute_identical(a, b, 15) };
    let is_ident: bool = result.into();
    assert!(
        is_ident,
        "R values are not identical: {:?} vs {:?}",
        a.as_integer(),
        b.as_integer()
    );
}

/// `r!(c(1L, 2L, 3L))` — lowered multi-arg call, equivalence with string path.
fn test_lowering_c_integers() {
    let lowered = r!(c(1L, 2L, 3L)).expect("lowered c(1L, 2L, 3L)");
    let string = r_str!("c(1L, 2L, 3L)").expect("string c(1L, 2L, 3L)");
    assert_r_identical(lowered, string);
    assert_eq!(lowered.xlength(), 3);
    assert_eq!(lowered.integer_elt(0), 1);
}

/// `r!(sum(1L, 2L))` — lowered, result equals 3L.
fn test_lowering_sum() {
    let result = r!(sum(1L, 2L)).expect("lowered sum(1L, 2L)");
    let expected = r_str!("sum(1L, 2L)").expect("string sum");
    assert_r_identical(result, expected);
    assert_eq!(result.as_integer(), Some(3));
}

/// `r!(paste("a", "b"))` — string-arg lowering.
fn test_lowering_paste() {
    let lowered = r!(paste("a", "b")).expect("lowered paste");
    let string = r_str!(r#"paste("a", "b")"#).expect("string paste");
    assert_r_identical(lowered, string);
}

/// `r!(seq(1L, 10L, by = 2L))` — named arg lowering.
fn test_lowering_named_arg() {
    let lowered = r!(seq(1L, 10L, by = 2L)).expect("lowered seq with named arg");
    let string = r_str!("seq(1L, 10L, by = 2L)").expect("string seq");
    assert_r_identical(lowered, string);
    assert_eq!(lowered.xlength(), 5);
}

/// `r!(c(1L, c(2L, 3L)))` — nested call lowering.
fn test_lowering_nested_call() {
    let lowered = r!(c(1L, c(2L, 3L))).expect("lowered nested c");
    let string = r_str!("c(1L, c(2L, 3L))").expect("string nested c");
    assert_r_identical(lowered, string);
    assert_eq!(lowered.xlength(), 3);
    assert_eq!(lowered.integer_elt(1), 2);
    assert_eq!(lowered.integer_elt(2), 3);
}

/// `r!(base::sum(1L, 2L))` — pkg::fn lowering.
fn test_lowering_namespaced() {
    let lowered = r!(base::sum(1L, 2L)).expect("lowered base::sum");
    let string = r_str!("base::sum(1L, 2L)").expect("string base::sum");
    assert_r_identical(lowered, string);
    assert_eq!(lowered.as_integer(), Some(3));
}

fn test_namespaced_invalid_names() {
    for (pkg, fun, message) in [
        ("ba\0se", "sum", "package name contains a NUL byte"),
        ("base", "su\0m", "function name contains a NUL byte"),
    ] {
        // SAFETY: the suite runs on the embedded R thread.
        let Err(err) = (unsafe { RCall::namespaced(pkg, fun) }) else {
            panic!("accepted a name containing NUL");
        };
        assert_eq!(err.message(), message);
        assert!(err.inherits("simpleError"));
        assert!(err.call().is_none());
    }
}

/// `r!(identity(TRUE))` — bool atom lowering.
fn test_lowering_identity_true() {
    let lowered = r!(identity(TRUE)).expect("lowered identity(TRUE)");
    let string = r_str!("identity(TRUE)").expect("string identity(TRUE)");
    assert_r_identical(lowered, string);
    assert_eq!(lowered.as_logical(), Some(true));
}

/// `r!(is.null(NULL))` — NULL atom lowering.
fn test_lowering_is_null_null() {
    let lowered = r!(is.null(NULL)).expect("lowered is.null(NULL)");
    let string = r_str!("is.null(NULL)").expect("string is.null(NULL)");
    assert_r_identical(lowered, string);
    assert_eq!(lowered.as_logical(), Some(true));
}

/// `r!(identity(NA))` — bare NA must lower as LOGICAL NA (`typeof(NA)` is
/// "logical"), identical to what R's parser produces on the string path.
fn test_lowering_bare_na_is_logical() {
    // identical() distinguishes logical NA from NA_integer_, so this fails
    // if the lowering emits the wrong NA type.
    let lowered = r!(identity(NA)).expect("lowered identity(NA)");
    let string = r_str!("identity(NA)").expect("string identity(NA)");
    assert_r_identical(lowered, string);
}

fn test_lowering_complex_na() {
    let value = r!(identity(NA_complex_)).expect("lowered NA_complex_");
    let value = unsafe { miniextendr_api::OwnedProtect::new(value) };
    let expected = r_str!("NA_complex_").expect("R's NA_complex_");
    assert_r_identical(value.get(), expected);
    let z = value.get().complex_elt(0);
    for part in [z.r, z.i] {
        assert_eq!(
            part.to_bits(),
            miniextendr_api::altrep_traits::NA_REAL.to_bits()
        );
    }
}

fn test_r_interpolation() {
    // Use the same spelling for the R symbol and Rust value. The fallback
    // must also leave a user-supplied mx_interp_0 untouched.
    let env = r_str!("list2env(list(x = 1L, mx_interp_0 = 2L))").expect("environment");
    let _guard = unsafe { miniextendr_api::OwnedProtect::new(env) };
    let x = 40i32;
    let direct = r!(env: env; base::sum(#x, x, x)).expect("lowered call");
    assert_eq!(direct.as_integer(), Some(42));
    let fallback = r!(env: env; { .tmp <- #x; .tmp + mx_interp_0 }).expect("fallback");
    assert_eq!(fallback.as_integer(), Some(42));
    let frame = unsafe { REnv::from_sexp(env) };
    assert!(!unsafe { frame.exists(".tmp") });
    assert!(!unsafe { frame.exists("mx_interp__0") });

    let v = vec![40i32, 2];
    let indexed = r!(#v[1L] + list(a = #v[2L])$a).expect("index and field lookup");
    assert_eq!(indexed.as_integer(), Some(42));
}

fn test_r_interpolation_errors() {
    struct Fails;
    impl miniextendr_api::into_r::IntoR for Fails {
        type Error = RError;
        fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
            Err(RError::new("could not convert value"))
        }
    }

    let x = Fails;
    let y = Fails;
    for result in [r!(identity(#x)), r!(identity(#y) + 1L)] {
        let error = result.expect_err("conversion should fail before evaluation");
        assert!(error.inherits("simpleError"));
        assert_eq!(error.message(), "could not convert value");
    }
}

/// `r!(identity(42))` — unsuffixed numeric literals are DOUBLE in R
/// (`typeof(42)` is "double"; only `42L` is integer).
fn test_lowering_plain_numeric_is_double() {
    let lowered = r!(identity(42)).expect("lowered identity(42)");
    let string = r_str!("identity(42)").expect("string identity(42)");
    assert_r_identical(lowered, string);
    assert_eq!(lowered.as_real(), Some(42.0));
}

/// `r!(1L + 2L)` — arithmetic falls back to string path, still evaluates correctly.
fn test_lowering_fallback_arithmetic() {
    let result = r!(1L + 2L).expect("fallback: 1L + 2L");
    assert_eq!(
        result.as_integer(),
        Some(3),
        "arithmetic fallback should give 3L"
    );
}

/// `r!(x <- 5L; x)` — statement sequence falls back, still evaluates correctly.
fn test_lowering_fallback_assignment_sequence() {
    let result = r!(.mx938_test_x <- 5L; .mx938_test_x).expect("fallback: assignment sequence");
    assert_eq!(
        result.as_integer(),
        Some(5),
        "assignment sequence fallback should give 5L"
    );
}

// endregion
