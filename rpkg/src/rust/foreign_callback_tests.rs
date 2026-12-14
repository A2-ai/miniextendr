//! `unwind_protect::call_unwinding` under a frame an unwind must not cross
//! (#1946): the pattern of an R callback that a C or Fortran library calls.

use std::any::Any;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use miniextendr_api::altrep_data::{AltIntegerData, AltrepDataptr, AltrepLen};
use miniextendr_api::unwind_protect::call_unwinding;
use miniextendr_api::{SEXP, miniextendr, sys};

/// What the callback reads and leaves for the caller.
struct Step {
    f: SEXP,
    value: SEXP,
    exit: Option<Box<dyn Any + Send>>,
}

/// Stands in for a C or Fortran solver. It is `extern "C"`, so an unwind
/// leaving it aborts the process: a passing test shows the R exit never
/// crossed it.
extern "C" fn foreign_solver(
    callback: extern "C" fn(*mut c_void) -> i32,
    data: *mut c_void,
) -> i32 {
    callback(data)
}

/// Runs `f()`, called from C by `call_unwinding`; it holds nothing to drop.
unsafe extern "C-unwind" fn call_f(data: *mut c_void) -> SEXP {
    let step = unsafe { &*data.cast::<Step>() };
    unsafe {
        let call = sys::Rf_protect(sys::Rf_lang1(step.f));
        let value = sys::Rf_eval(call, sys::R_GlobalEnv);
        sys::Rf_unprotect(1);
        value
    }
}

/// The solver's callback: an R exit is caught here, before the solver's
/// frame, and left in `Step` for the caller to resume.
extern "C" fn callback(data: *mut c_void) -> i32 {
    // SAFETY: R's main thread, inside `foreign_frame_call`'s boundary; `data`
    // is the caller's `Step`, which outlives the call.
    let outcome = catch_unwind(AssertUnwindSafe(|| unsafe { call_unwinding(call_f, data) }));
    let step = unsafe { &mut *data.cast::<Step>() };
    match outcome {
        Ok(value) => {
            step.value = value;
            0
        }
        Err(exit) => {
            step.exit = Some(exit);
            1
        }
    }
}

/// Call `f()` through a foreign frame: its value, or the R exit it took
/// (an error, the caller's `tryCatch()` exit, a restart), continued past the
/// frame.
/// @param f A function of no arguments.
#[miniextendr(noexport)]
pub fn foreign_frame_call(f: SEXP) -> SEXP {
    let mut step = Step {
        f,
        value: SEXP::nil(),
        exit: None,
    };
    let status = foreign_solver(callback, (&raw mut step).cast());
    if let Some(exit) = step.exit.take() {
        // Past the solver, in the same call: continue the R exit.
        resume_unwind(exit);
    }
    assert_eq!(status, 0, "the solver stopped without an exit");
    // Unprotected since `f()` returned; nothing has allocated since.
    step.value
}

// region: checked R operations during conversion and callbacks

thread_local! {
    static COUNTS: std::cell::Cell<[i32; 3]> = const { std::cell::Cell::new([0; 3]) };
}

fn record(index: usize) {
    COUNTS.with(|counts| {
        let mut values = counts.get();
        values[index] += 1;
        counts.set(values);
    });
}

/// A converted argument or callback local with observable destruction.
pub struct Counted;

impl Counted {
    fn new() -> Self {
        record(0);
        Self
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        record(1);
    }
}

impl miniextendr_api::TryFromSexp for Counted {
    type Error = miniextendr_api::SexpError;

    ::miniextendr_api::owned_sexp!();
    fn try_from_sexp(_: SEXP) -> Result<Self, Self::Error> {
        Ok(Self::new())
    }
}

pub struct BindingInput;

impl miniextendr_api::TryFromSexp for BindingInput {
    type Error = miniextendr_api::SexpError;

    ::miniextendr_api::owned_sexp!();
    fn try_from_sexp(env: SEXP) -> Result<Self, Self::Error> {
        use miniextendr_api::SexpExt;
        if !env.is_environment() {
            return Err(miniextendr_api::SexpError::InvalidValue(
                "expected an environment".into(),
            ));
        }
        let _local = Counted::new();
        let symbol = SEXP::symbol("input");
        unsafe {
            #[cfg(r_4_5)]
            sys::R_getVarEx(
                symbol,
                env,
                miniextendr_api::Rboolean::FALSE,
                sys::R_UnboundValue,
            );
            #[cfg(not(r_4_5))]
            miniextendr_api::expression::eval_with_handlers(symbol, env);
        }
        Ok(Self)
    }
}

/// Read an active binding during conversion, after creating the first argument.
/// @noRd
#[miniextendr(noexport)]
pub fn checked_binding_drops(_first: Counted, _second: BindingInput) {
    record(2);
}

/// Evaluate the active binding while a callback owns a capture and a local.
/// @noRd
#[miniextendr(noexport)]
pub fn checked_callback_drops(env: SEXP) {
    let capture = Counted::new();
    miniextendr_api::with_r_thread(move || {
        let _local = Counted::new();
        checked_eval(env);
        drop(capture);
        record(2);
    });
}

fn checked_eval(env: SEXP) {
    unsafe { miniextendr_api::expression::eval_with_handlers(SEXP::symbol("input"), env) };
}

/// Run another protected R operation while the original exit still owns
/// its continuation. The nested call must neither reuse nor unroot it.
struct CollectOnDrop;

impl Drop for CollectOnDrop {
    fn drop(&mut self) {
        unsafe extern "C-unwind" fn collect(_: *mut c_void) -> SEXP {
            unsafe { sys::R_gc() };
            SEXP::nil()
        }

        // SAFETY: still inside the wrapper on R's main thread. The callback
        // ignores its argument and has no Rust resources across collection.
        unsafe { call_unwinding(collect, std::ptr::null_mut()) };
        record(1);
    }
}

/// @noRd
#[miniextendr(noexport)]
pub fn checked_cleanup_drops(env: SEXP) {
    let _outer = Counted::new();
    miniextendr_api::with_r_thread(|| {
        record(0);
        let _cleanup = CollectOnDrop;
        checked_eval(env);
        record(2);
    });
}

/// @noRd
#[miniextendr(noexport)]
pub fn checked_manual_rng(env: SEXP) -> f64 {
    miniextendr_api::rng::with_rng(|rng| checked_draw(env, rng))
}

/// @noRd
#[miniextendr(noexport, rng)]
pub fn checked_wrapper_rng(env: SEXP, rng: &miniextendr_api::RngGuard) -> f64 {
    checked_draw(env, rng)
}

fn checked_draw(env: SEXP, rng: &miniextendr_api::RngGuard) -> f64 {
    let _local = Counted::new();
    let value = rng.unif_rand();
    checked_eval(env);
    record(2);
    value
}

/// The vector can be inspected, but a request for contiguous data fails.
#[derive(miniextendr_api::AltrepInteger)]
#[altrep(manual, dataptr, class = "PointerError")]
pub struct PointerError;

impl AltrepLen for PointerError {
    fn altrep_len(&self) -> usize {
        2
    }
}

impl AltIntegerData for PointerError {
    fn elt(&self, _: usize) -> i32 {
        1
    }
}

impl AltrepDataptr<i32> for PointerError {
    fn dataptr(&mut self, writable: bool) -> Option<*mut i32> {
        miniextendr_api::error!(
            class = "mx_pointer_error",
            "unavailable (writable={writable})"
        );
    }
}

/// @noRd
#[miniextendr(noexport)]
pub fn checked_pointer_input() -> SEXP {
    use miniextendr_api::IntoR;
    PointerError.into_sexp()
}

pub struct MaterializedInput;

impl miniextendr_api::TryFromSexp for MaterializedInput {
    type Error = miniextendr_api::SexpError;

    ::miniextendr_api::owned_sexp!();
    fn try_from_sexp(value: SEXP) -> Result<Self, Self::Error> {
        let _local = Counted::new();
        SEXP::try_from_sexp(value)?;
        Ok(Self)
    }
}

/// @noRd
#[miniextendr(noexport)]
pub fn checked_materialize_drops(_first: Counted, _second: MaterializedInput) {
    record(2);
}

/// @noRd
#[miniextendr(noexport)]
pub fn checked_slice_drops(_first: Counted, _second: &[i32]) {
    record(2);
}

/// @noRd
#[miniextendr(noexport)]
pub fn checked_mut_slice_drops(_first: Counted, _second: &mut [i32]) {
    record(2);
}

/// Read and reset creation, destruction and dispatch counters.
/// @noRd
#[miniextendr(noexport)]
pub fn checked_drop_counts() -> Vec<i32> {
    COUNTS.with(|counts| counts.replace([0; 3]).to_vec())
}

// endregion
