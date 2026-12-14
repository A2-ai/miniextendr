//! Unwind protection benchmarks.

use miniextendr_api::unwind_protect::with_r_unwind_protect_or_raise;
use miniextendr_bench::raw_ffi;

fn main() {
    miniextendr_bench::init();
    divan::main();
}

#[divan::bench]
fn unwind_protect_noop() {
    let out: i32 = with_r_unwind_protect_or_raise(|| 42, None);
    divan::black_box(out);
}

#[divan::bench]
fn direct_noop() {
    let out: i32 = 42;
    divan::black_box(out);
}

// region: Closure with a trivial R API call inside unwind protection

#[divan::bench]
fn unwind_r_call() {
    let out = with_r_unwind_protect_or_raise(|| unsafe { raw_ffi::Rf_ScalarInteger(1) }, None);
    divan::black_box(out);
}
// endregion

// region: catch_unwind overhead — measures the cost of panic-catching infrastructure

/// Baseline: std::panic::catch_unwind on a non-panicking closure.
#[divan::bench]
fn catch_unwind_success() {
    let result = std::panic::catch_unwind(|| 42i32);
    divan::black_box(result.unwrap());
}

/// Measure catch_unwind cost when a panic IS caught.
/// Installs a no-op panic hook to suppress output during benchmarking.
#[divan::bench]
fn catch_unwind_panic(bencher: divan::Bencher) {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    bencher.bench_local(|| {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> i32 {
            panic!("bench panic")
        }));
        divan::black_box(result.is_err());
    });
    std::panic::set_hook(prev);
}
// endregion

// region: Nested unwind protection — measures cost of stacking protection layers

#[divan::bench]
fn unwind_nested_2() {
    let out = with_r_unwind_protect_or_raise(
        || with_r_unwind_protect_or_raise(|| unsafe { raw_ffi::Rf_ScalarInteger(1) }, None),
        None,
    );
    divan::black_box(out);
}

#[divan::bench]
fn unwind_nested_5() {
    let out = with_r_unwind_protect_or_raise(
        || {
            with_r_unwind_protect_or_raise(
                || {
                    with_r_unwind_protect_or_raise(
                        || {
                            with_r_unwind_protect_or_raise(
                                || {
                                    with_r_unwind_protect_or_raise(
                                        || unsafe { raw_ffi::Rf_ScalarInteger(1) },
                                        None,
                                    )
                                },
                                None,
                            )
                        },
                        None,
                    )
                },
                None,
            )
        },
        None,
    );
    divan::black_box(out);
}

// NOTE: R error path (Rf_error inside with_r_unwind_protect_or_raise) and panic-through-R-unwind
// benchmarks require subprocess isolation since the error/panic longjmps past the divan
// harness. These paths are tested for correctness in rpkg/tests/testthat/test-subprocess-isolated.R.
// endregion

// region: call_unwinding — R code under R_UnwindProtect, an R exit as a Rust unwind

unsafe extern "C-unwind" fn return_nil(_data: *mut std::ffi::c_void) -> miniextendr_api::SEXP {
    miniextendr_api::SEXP::nil()
}

/// One idle poll inside a running miniextendr call. Keep the boundary
/// outside the timed loop so the standalone embedding fallback stays off.
#[divan::bench]
fn check_user_interrupt(bencher: divan::Bencher) {
    with_r_unwind_protect_or_raise(
        || bencher.bench_local(miniextendr_api::check_user_interrupt),
        None,
    );
}

/// One evaluation under `call_unwinding` that returns: the continuation token
/// and the `R_UnwindProtect` frame, with nothing evaluated (a View call's
/// guard, `REnv::get`, `eval_with_handlers` pay this per call).
#[divan::bench]
fn call_unwinding_noop() {
    // SAFETY: R's main thread; `return_nil` never exits, so no boundary has
    // to resume anything.
    let out = unsafe {
        miniextendr_api::unwind_protect::call_unwinding(return_nil, std::ptr::null_mut())
    };
    divan::black_box(out);
}
// endregion
