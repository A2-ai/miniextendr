//! Safe API for R's `R_UnwindProtect`
//!
//! A miniextendr boundary translates Rust panics and resumes R exits.
//! To run Rust destructors on an R exit, catch the jump at the individual
//! operation that can raise it. [`call_unwinding`], the handler-preserving
//! evaluators and the checked binding lookup use this pattern.
//! A raw R call can longjmp over every Rust local between it and the outer
//! boundary. The outer cleanup only runs after those frames have been skipped.
//!
//! ## When to reach for this
//!
//! - **Calling R from a Rust body that owns resources**: use
//!   [`crate::expression::eval_with_handlers`] or [`call_unwinding`]. The
//!   callback passed to `call_unwinding` must have nothing to drop across
//!   the R call.
//! - A [`with_r_unwind_protect`] body runs on the main thread, so a
//!   `*_unchecked` FFI call may skip the thread check there (MXL301).
//!   The caller still has to handle longjmps at a fallible operation.
//!
//! ## You probably don't need this from a `#[miniextendr]` body
//!
//! The proc-macro already wraps every function and method in a guard that
//! converts panics into the tagged-condition transport ([`crate::error_value`]).
//! Returning `Result::Err`, `Option::None`, or calling `panic!()` /
//! [`crate::error!`] / [`crate::warning!`] / [`crate::message!`] is the
//! idiomatic path. Another outer guard would still let a raw R exit skip
//! the locals between the operation and that guard.
//!
//! ## Don't use `Rf_error`
//!
//! R's `Rf_error` and `Rf_errorcall` jump past Rust destructors. The public
//! bindings omit both. Use [`crate::error!`] or return `Err(...)` so that
//! Rust finishes cleanup before the generated wrapper raises the condition.
//!
//! ## Leaks
//!
//! A direct longjmp out of a raw FFI call can skip the body's destructors;
//! the size of the skipped resources depends on what that body owns.
//! The cleanup marker accounts only for the outer guard's own bookkeeping.
//!
//! ## Log drain
//!
//! Every call to `with_r_unwind_protect` (and its variants) drains the
//! cross-thread log queue via the crate-private `drain_log_queue_if_available`
//! helper before returning or re-raising an R error. This ensures that records
//! buffered by other threads (Rayon, `std::thread`) are flushed to R's console on every FFI exit —
//! including error paths.
//!
//! ## Cross references
//!
//! - [`crate::with_r_thread`] — checks for R's main thread and runs a closure.
//! - [`crate::ffi_guard`] — unified panic-catching trampoline that consumes
//!   `with_r_unwind_protect_sourced` for ALTREP `RUnwind` mode.
//! - [`crate::error_value`] / [`mod@crate::condition`] — panic → R condition
//!   transport.
use std::{
    any::Any,
    borrow::Cow,
    cell::{Cell, OnceCell},
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::mpsc::{Receiver, SyncSender, sync_channel},
    sync::{Mutex, OnceLock, PoisonError},
};

use crate::thread::WorkerNotification;

// ALTREP callbacks must return a physical value. Unwind to their guard
// before signalling a returned Err in R, without invoking the panic hook.
// This private payload cannot be confused with a panic from user code.
struct ReturnedError(crate::condition::ErrParts);

#[cold]
pub(crate) fn return_altrep_error(parts: crate::condition::ErrParts) -> ! {
    std::panic::resume_unwind(Box::new(ReturnedError(parts)))
}

// region: raise_rust_condition_via_stop — Approach 3 for ALTREP RUnwind path

/// Raise the R condition for a tagged condition value by evaluating the
/// shared `.miniextendr_raise_condition` helper on it, the helper every
/// generated R wrapper calls on the value its `.Call()` returns.
///
/// This is **Approach 3** from the issue-345 plan: an `Rf_eval` that ends in
/// `stop(structure(...))`, for contexts with no outer R wrapper to inspect a
/// tagged SEXP. It is the only viable option for ALTREP callbacks, which are
/// invoked directly by R's runtime (no `.Call` frame, no R wrapper).
///
/// `tagged_value` builds the value (with [`crate::error_value`]'s
/// constructors). Because the helper raises it, the condition is the one the
/// wrapper raises for the same value, field for field (#1768): `message`,
/// `call`, `kind`, then the `data =` fields spliced with `utils::modifyList`,
/// so a data field named `message`, `call` or `kind` replaces the base field
/// on both transports (#1315); the classes ahead of the `rust_*` layering.
/// The copy evaluated here lives in the base namespace, so the caller
/// resolves `arg_error!`'s class marker in Rust first.
///
/// The value must be of an error kind (`stop()` longjmps, so this function
/// never returns); the helper's warning / message / condition arms return.
///
/// ## Nothing Rust-owned survives the longjmp
///
/// The longjmp skips every Rust frame above R's, so no destructor runs past
/// this point. `tagged_value` consumes what it captures (message, classes,
/// data) and is itself dropped before `Rf_eval`; the SEXPs are rooted with
/// plain `Rf_protect`, whose stack R resets on the jump, rather than a
/// drop guard that would never run.
///
/// # Safety
///
/// Must be called from R's main thread in a context where R longjmps are
/// safe, with no Rust value that needs dropping left on the caller's frames.
/// In practice, always called from `with_r_unwind_protect_sourced` (ALTREP
/// `RUnwind` guards, [`with_r_unwind_protect_or_raise`]) after its guarded
/// closure has returned.
pub(crate) unsafe fn raise_rust_condition_via_stop(
    tagged_value: impl FnOnce() -> SEXP,
    call: Option<SEXP>,
) -> ! {
    use crate::sys::{R_BaseEnv, Rf_eval, Rf_lang3, Rf_protect};

    unsafe {
        let helper = crate::deferred_condition::raise_condition_helper();
        let tagged = Rf_protect(tagged_value());
        let expr = Rf_protect(Rf_lang3(helper, tagged, call.unwrap_or_default()));
        // Longjmps through `stop()`; R pops the protect stack on the way out.
        Rf_eval(expr, R_BaseEnv);
    }
    // Only a non-error tagged value (a bug in the caller) gets here, and
    // unwinding out of an ALTREP callback would cross R's C frames.
    std::process::abort()
}

/// The tagged value of a generic panic, `kind = "panic"`: what
/// [`with_r_unwind_protect`] returns for one.
fn panic_condition_value(message: &str, call: Option<SEXP>) -> SEXP {
    // SAFETY: only called by `raise_rust_condition_via_stop`, on the main thread.
    unsafe {
        crate::error_value::make_rust_condition_value(
            message,
            crate::error_value::kind::PANIC,
            None,
            call,
        )
    }
}

// endregion

use crate::sys::{self, R_ContinueUnwind, R_UnwindProtect_C_unwind};
use crate::{Rboolean, SEXP};

/// Global continuation token for R_UnwindProtect.
///
/// Using a single global token instead of thread-local tokens avoids leaking
/// one token per thread that uses `with_r_unwind_protect`.
///
/// # Safety
///
/// The token is created and preserved once during first use. It remains valid
/// for the entire R session.
static R_CONTINUATION_TOKEN: OnceLock<SEXP> = OnceLock::new();

/// Get or create the global continuation token.
fn get_continuation_token() -> SEXP {
    *R_CONTINUATION_TOKEN.get_or_init(|| {
        // The continuation token must be created on R's main thread
        // (R_MakeUnwindCont is an R API call). OnceLock ensures it is
        // only created once and safely shared.
        unsafe {
            let token = sys::R_MakeUnwindCont();
            sys::R_PreserveObject(token);
            token
        }
    })
}

/// Extract a message from a panic payload.
///
/// Handles `&str`, `String`, `&String` and
/// [`RCondition`](struct@crate::condition::RCondition) payloads (the condition's
/// message) consistently. The borrowed variants are returned as
/// `Cow::Borrowed`, so the common `panic!("literal")` case avoids the heap
/// allocation that a `String` return would force. Unrecognised payload types
/// fall back to a `Cow::Borrowed` static string.
///
/// Call `.into_owned()` (or `.to_string()`) at sites that need an owned
/// `String`.
pub fn panic_payload_to_string(payload: &(dyn Any + Send)) -> Cow<'_, str> {
    if let Some(&s) = payload.downcast_ref::<&str>() {
        Cow::Borrowed(s)
    } else if let Some(s) = payload.downcast_ref::<String>() {
        Cow::Borrowed(s.as_str())
    } else if let Some(s) = payload.downcast_ref::<&String>() {
        Cow::Borrowed(s.as_str())
    } else if let Some(condition) = payload.downcast_ref::<crate::condition::RCondition>() {
        Cow::Borrowed(&condition.message)
    } else {
        Cow::Borrowed("unknown panic")
    }
}

/// Stringify a panic payload and fold in the Rust source location the panic
/// hook recorded on the *current* thread, producing the final R-facing message.
///
/// Returns `panic_payload_to_string(payload)` with a `\n(at file:line)` suffix
/// when [`crate::backtrace::take_last_panic_location`] has a location for this
/// thread, otherwise the bare message. The location is captured in the process
/// panic hook (`backtrace.rs`), which fires on the panicking thread — so this
/// **must be called on the same thread that ran the panicking closure** (R's
/// main thread for `#[miniextendr]` fns).
///
/// Only the *generic panic* path uses this. `error!`/`warning!`/`message!`/
/// `condition!` (and `Result::Err` / `Option::None`) travel the typed
/// `RCondition` / tagged-value branches and are deliberately left byte-for-byte
/// unchanged — they carry no location suffix.
pub(crate) fn panic_message_with_location(payload: &(dyn Any + Send)) -> String {
    let msg = panic_payload_to_string(payload);
    match crate::backtrace::take_last_panic_location() {
        Some((file, line)) => format!("{msg}\n(at {file}:{line})"),
        None => msg.into_owned(),
    }
}

// region: R exits carried as a Rust unwind (#1835)

thread_local! {
    /// The innermost [`Boundary`] on this thread; `0` outside any.
    static BOUNDARY: Cell<u64> = const { Cell::new(0) };
    /// The last boundary id handed out on this thread.
    static LAST_BOUNDARY: Cell<u64> = const { Cell::new(0) };
}

/// A miniextendr boundary that resumes R exits ([`RUnwind`]): the innermost on
/// its thread from [`enter`](Self::enter) until it is dropped or
/// [`leave`](Self::leave)s.
///
/// An exit belongs to the boundary that was innermost when its evaluation
/// started, and only that boundary may resume it. Its jump target is an R
/// context on the C stack, alive only while that boundary's call is: an exit
/// caught with `catch_unwind`, kept, and resumed after the call returned would
/// jump into a frame that no longer exists. [`resume_if_r_unwind`] refuses it.
pub(crate) struct Boundary {
    id: u64,
    outer: u64,
}

impl Boundary {
    /// Become the innermost boundary on this thread.
    #[inline]
    pub(crate) fn enter() -> Self {
        release_pending_roots();
        let id = LAST_BOUNDARY.with(|last| {
            let id = last.get() + 1;
            last.set(id);
            id
        });
        let outer = BOUNDARY.with(|current| current.replace(id));
        Boundary { id, outer }
    }

    /// Hide the caller's Rust boundary while R may enter another native routine.
    /// A guarded reentry establishes its own boundary; an unguarded routine
    /// has no Rust frame here that could safely resume its R continuation.
    #[inline]
    pub(crate) fn without_inherited<T>(f: impl FnOnce() -> T) -> T {
        let _restore = Self {
            id: 0,
            outer: BOUNDARY.with(|current| current.replace(0)),
        };
        f()
    }

    /// Whether a boundary is the innermost on this thread, so an R exit
    /// carried out of an evaluation here ([`call_unwinding`]) reaches a frame
    /// that resumes it. `false` outside any boundary, and while R code runs
    /// under the framework's own evaluators, an ALTREP callback with the
    /// `unsafe` guard or a finalizer: each hides the boundary of the call it
    /// runs in ([`without_inherited`](Self::without_inherited)).
    #[inline]
    pub(crate) fn active() -> bool {
        BOUNDARY.with(Cell::get) != 0
    }

    /// Make the enclosing boundary the innermost again. Call it before leaving
    /// by an R jump, which skips `Drop`.
    #[inline]
    pub(crate) fn leave(&self) {
        BOUNDARY.with(|current| current.set(self.outer));
    }
}

impl Drop for Boundary {
    #[inline]
    fn drop(&mut self) {
        self.leave();
    }
}

/// An R non-local exit that [`call_unwinding`] carries out of its callback
/// as a Rust unwind: an error, a condition caught by an exiting handler set up
/// outside the call (`tryCatch(warning = )`), a restart, an interrupt.
///
/// The unwind runs the destructors of the Rust frames between the evaluation
/// and the boundary that catches it. The boundary ([`run_r_unwind_protect`],
/// the FFI guards) then resumes the exit with
/// `R_ContinueUnwind`, and R carries on to the context it was jumping to, with
/// the condition object and call it was jumping with.
///
/// The continuation token is private to the evaluation that exited and
/// preserved until the exit resumes, so R code that a destructor runs during
/// the unwind (a protected call of its own, which reuses the shared token)
/// cannot overwrite the pending jump or let the collector reclaim it (#1507).
/// [`call_unwinding`] reuses a token only after an evaluation that returned.
pub(crate) struct RUnwind {
    /// `R_MakeUnwindCont()`, preserved: the jump target and the value R was
    /// jumping with.
    token: SEXP,
    /// The [`Boundary`] that was innermost when the evaluation started.
    boundary: u64,
}

impl RUnwind {
    /// Whether `boundary` may resume this exit: the boundary its evaluation
    /// ran in, still on the stack.
    #[inline]
    pub(crate) fn belongs_to(&self, boundary: &Boundary) -> bool {
        self.boundary == boundary.id
    }

    /// Continue the R exit where `R_UnwindProtect` stopped it. Never returns.
    ///
    /// # Safety
    ///
    /// R's main thread, at the boundary the exit [`belongs_to`](Self::belongs_to),
    /// after its [`Boundary::leave`], with no Rust value left to drop between
    /// this call and the R context that owns the frame (the C entry point R
    /// called).
    pub(crate) unsafe fn resume(self) -> ! {
        let token = self.token;
        std::mem::forget(self);
        unsafe {
            // `R_jumpctxt` roots the value it jumps with only after the cleanups
            // of the contexts it passes have run (it sets `R_ReturnedValue`
            // after `R_run_onexits`), and those may allocate. The protection
            // keeps the token, and with it the value, alive until then; the
            // jump resets the protect stack (`R_restore_globals`), which ends it.
            sys::Rf_protect(token);
            sys::R_ReleaseObject(token);
            R_ContinueUnwind(token)
        }
    }

    /// The payload a boundary raises in place of an exit it may not resume
    /// (see [`Boundary`]). The exit is dropped.
    pub(crate) fn stray(self: Box<Self>) -> Box<dyn Any + Send> {
        drop(self);
        Box::new(
            "an R exit (an error, a condition handler's exit or a restart) was caught with \
             `catch_unwind` and resumed outside the call that raised it; it cannot continue",
        )
    }
}

impl Drop for RUnwind {
    /// Reached when something other than the exit's boundary caught the unwind
    /// and dropped it, or the boundary refused it ([`RUnwind::stray`]). The R
    /// exit is abandoned: R carries on from where the evaluation stopped, as
    /// after `R_tryEval`. Release the token, on R's main thread: dropped on
    /// another thread (code that moved the caught payload there), it goes to
    /// the main thread with the other preserved objects.
    fn drop(&mut self) {
        // SAFETY: this exit owns one preserved continuation token.
        unsafe { release_preserved(self.token) };
    }
}

/// A worker cannot wait for the main thread to receive: it may be joining
/// that worker. The usual drop fits in this channel without allocation.
static RELEASE_SENDER: OnceLock<SyncSender<SEXP>> = OnceLock::new();
static RELEASE_NOTIFIED: WorkerNotification = WorkerNotification::new();
thread_local! {
    static RELEASE_RECEIVER: OnceCell<Receiver<SEXP>> = const { OnceCell::new() };
}

/// A batch of Arrow buffers can exceed the channel capacity in one drop.
/// Each spill entry owns one already-preserved root. The mutex only protects
/// the vector; a thread never holds it while calling R or joining a worker.
static RELEASE_OVERFLOW: OnceLock<Mutex<Vec<SEXP>>> = OnceLock::new();

pub(crate) fn open_release_channel() {
    RELEASE_SENDER.get_or_init(|| {
        let (tx, rx) = sync_channel(64);
        RELEASE_RECEIVER.with(|cell| {
            cell.get_or_init(|| rx);
        });
        tx
    });
}

/// Release one precious-list entry on R's main thread. A drop elsewhere
/// transfers ownership to the next main-thread call boundary.
///
/// # Safety
///
/// The caller transfers exactly one live `R_PreserveObject(object)` entry.
pub(crate) unsafe fn release_preserved(object: SEXP) {
    if crate::is_r_main_thread() {
        unsafe { sys::R_ReleaseObject(object) };
        return;
    }
    if !RELEASE_SENDER
        .get()
        .is_some_and(|tx| tx.try_send(object).is_ok())
    {
        RELEASE_OVERFLOW
            .get_or_init(Mutex::default)
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(object);
    }
    RELEASE_NOTIFIED.notify();
}

/// Only the thread that initialized R has a receiver. Detach the overflow
/// batch before releasing its entries, so workers can keep transferring roots.
pub(crate) fn release_pending_roots() {
    RELEASE_NOTIFIED.drain(&RELEASE_RECEIVER, |rx| {
        for object in rx.try_iter() {
            // SAFETY: receiving takes ownership of that preserved entry.
            unsafe { sys::R_ReleaseObject(object) };
        }
        if let Some(overflow) = RELEASE_OVERFLOW.get() {
            let batch =
                std::mem::take(&mut *overflow.lock().unwrap_or_else(PoisonError::into_inner));
            for object in batch {
                unsafe { sys::R_ReleaseObject(object) };
            }
        }
    });
}

/// Resume `payload` if it carries an R exit ([`RUnwind`]) that belongs to
/// `boundary`; return it otherwise, or [`RUnwind::stray`] for an exit from
/// elsewhere. Conditions deferred since `deferred_mark` belong to the call the
/// exit abandons and are discarded first, as on the R-error path.
///
/// # Safety
///
/// As [`RUnwind::resume`]: R's main thread, at `boundary`, with nothing left
/// to drop above the C entry point.
pub(crate) unsafe fn resume_if_r_unwind(
    payload: Box<dyn Any + Send>,
    deferred_mark: usize,
    boundary: &Boundary,
) -> Box<dyn Any + Send> {
    match payload.downcast::<RUnwind>() {
        Ok(exit) if exit.belongs_to(boundary) => {
            crate::deferred_condition::discard(deferred_mark);
            boundary.leave();
            unsafe { exit.resume() }
        }
        Ok(exit) => exit.stray(),
        Err(payload) => payload,
    }
}

/// Evaluate `expr` in `env` with `Rf_eval`, in the caller's R context: the
/// condition handlers and restarts established around the `.Call()` stay in
/// place, unlike under `R_tryEval`, whose `R_ToplevelExec` empties the handler
/// and restart stacks for the duration. An R exit leaves as [`RUnwind`]
/// ([`call_unwinding`]).
///
/// # Safety
///
/// As [`call_unwinding`]; `expr` and `env` are rooted for the call, `env` an
/// environment. The result is unprotected.
pub(crate) unsafe fn eval_unwinding(expr: SEXP, env: SEXP) -> SEXP {
    struct EvalData {
        expr: SEXP,
        env: SEXP,
    }

    unsafe extern "C-unwind" fn eval(data: *mut c_void) -> SEXP {
        let data = unsafe { &*data.cast::<EvalData>() };
        unsafe { sys::Rf_eval(data.expr, data.env) }
    }

    let mut data = EvalData { expr, env };
    unsafe { call_unwinding(eval, (&raw mut data).cast()) }
}

/// Call `fun(data)` in its own `R_UnwindProtect`, in the caller's R context,
/// and return its value.
///
/// `fun` may call the R API directly (`Rf_eval`, `R_forceAndCall`, ...). The
/// caller's condition handlers and restarts stay in place, as under
/// [`eval_with_handlers`](crate::expression::eval_with_handlers), which is
/// this function around `Rf_eval`. An R exit from `fun` (an error, an exiting
/// handler of the caller's `tryCatch()`, a restart, an interrupt) stops at
/// this function's frame, never jumping over a Rust frame, and leaves it as a
/// Rust unwind whose payload is an opaque `Box<dyn Any + Send>`. The
/// miniextendr boundary of the current call (the generated wrapper of a
/// `#[miniextendr]` function) recognises the payload and hands the exit back
/// to R, which carries on to the handler or restart it was going to, with the
/// original condition object.
///
/// Use it where R code runs under frames an unwind must not cross: a callback
/// that a C or Fortran library calls. Catch the unwind in the callback with
/// [`catch_unwind`], return normally through the foreign frames, then continue
/// the exit with [`resume_unwind`](std::panic::resume_unwind) once they have
/// returned:
///
/// ```ignore
/// use std::any::Any;
/// use std::ffi::c_void;
/// use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
///
/// use miniextendr_api::unwind_protect::call_unwinding;
/// use miniextendr_api::{SEXP, miniextendr, sys};
///
/// // A solver in C or Fortran, calling `callback(data)` once per step. An
/// // unwind must not cross its frames.
/// unsafe extern "C" {
///     fn solve(callback: extern "C" fn(*mut c_void) -> i32, data: *mut c_void) -> i32;
/// }
///
/// struct Step {
///     f: SEXP,
///     exit: Option<Box<dyn Any + Send>>,
/// }
///
/// // Called from C by `call_unwinding`: it holds nothing to drop.
/// unsafe extern "C-unwind" fn call_f(data: *mut c_void) -> SEXP {
///     let step = unsafe { &*data.cast::<Step>() };
///     unsafe {
///         let call = sys::Rf_protect(sys::Rf_lang1(step.f));
///         let value = sys::Rf_eval(call, sys::R_GlobalEnv);
///         sys::Rf_unprotect(1);
///         value
///     }
/// }
///
/// extern "C" fn callback(data: *mut c_void) -> i32 {
///     // The R exit leaves `call_unwinding` as a Rust unwind: stop it here,
///     // before it reaches the solver's frames.
///     let outcome = catch_unwind(AssertUnwindSafe(|| unsafe { call_unwinding(call_f, data) }));
///     let step = unsafe { &mut *data.cast::<Step>() };
///     match outcome {
///         Ok(_value) => 0,
///         Err(exit) => {
///             step.exit = Some(exit);
///             1 // tell the solver to stop
///         }
///     }
/// }
///
/// #[miniextendr]
/// pub fn run_solver(f: SEXP) -> i32 {
///     let mut step = Step { f, exit: None };
///     let status = unsafe { solve(callback, (&raw mut step).cast()) };
///     if let Some(exit) = step.exit.take() {
///         // Past the solver, in the same call: continue the R exit.
///         resume_unwind(exit);
///     }
///     status
/// }
/// ```
///
/// A caught payload has exactly one correct use: `resume_unwind(payload)` on
/// the same thread before the current call returns. Dropping it abandons the
/// R exit (R carries on as after `R_tryEval`: the caller's handler never
/// runs, the restart is never taken). Resuming it in a later call finds its
/// target gone, and the boundary raises an error in its place.
///
/// # Safety
///
/// - R's main thread, inside a miniextendr boundary: a `#[miniextendr]`
///   function body, a [`with_r_unwind_protect`] closure, an ALTREP callback
///   with the `r_unwind` or `rust_unwind` guard, a connection callback.
/// - `fun` holds nothing to drop across an R jump (it is called from C), and
///   what `data` points to outlives the call.
/// - A caught payload is resumed as above.
///
/// # Returns
///
/// `fun`'s value, **unprotected**: protect it before the next allocation.
pub unsafe fn call_unwinding(
    fun: unsafe extern "C-unwind" fn(*mut c_void) -> SEXP,
    data: *mut c_void,
) -> SEXP {
    struct CallData {
        fun: unsafe extern "C-unwind" fn(*mut c_void) -> SEXP,
        data: *mut c_void,
        token: SEXP,
        boundary: u64,
        value: SEXP,
    }

    thread_local! {
        /// A preserved continuation token kept between calls, so a call that
        /// returns costs no `R_MakeUnwindCont` and no preserve/release. A
        /// call takes it (a nested call makes its own), an R exit keeps its
        /// token in the `RUnwind`, and a return puts it back.
        static SPARE_TOKEN: Cell<Option<SEXP>> = const { Cell::new(None) };
    }

    unsafe extern "C-unwind" fn trampoline(data: *mut c_void) -> SEXP {
        let data = unsafe { &mut *data.cast::<CallData>() };
        // An R exit from here jumps to `R_UnwindProtect`, over no Rust frame
        // that holds anything to drop. The value stays out of the token
        // (`R_UnwindProtect` stores the trampoline's value in it), which
        // outlives the call: nothing between this return and
        // `R_UnwindProtect`'s allocates, so the value needs no root there.
        data.value = unsafe { (data.fun)(data.data) };
        SEXP::nil()
    }

    unsafe extern "C-unwind" fn cleanup(data: *mut c_void, jump: Rboolean) {
        if jump != Rboolean::FALSE {
            let data = unsafe { &*data.cast::<CallData>() };
            // A boundary the R code entered and an R jump left skipped its
            // `leave`; this evaluation's boundary is the innermost again.
            BOUNDARY.with(|current| current.set(data.boundary));
            // R stopped its jump at our frame and would continue it after this
            // returns. Carry it out as a Rust unwind instead. `resume_unwind`
            // skips the panic hook: this is no panic.
            std::panic::resume_unwind(Box::new(RUnwind {
                token: data.token,
                boundary: data.boundary,
            }));
        }
    }

    let boundary = BOUNDARY.with(Cell::get);
    Boundary::without_inherited(|| unsafe {
        release_pending_roots();
        let token = SPARE_TOKEN.with(Cell::take).unwrap_or_else(|| {
            let token = sys::R_MakeUnwindCont();
            sys::R_PreserveObject(token);
            token
        });
        let mut data = CallData {
            fun,
            data,
            token,
            boundary,
            value: SEXP::nil(),
        };
        R_UnwindProtect_C_unwind(
            Some(trampoline),
            (&raw mut data).cast(),
            Some(cleanup),
            (&raw mut data).cast(),
            token,
        );
        // A nested call that returned first left its token; keep one.
        if let Some(other) = SPARE_TOKEN.with(|spare| spare.replace(Some(token))) {
            sys::R_ReleaseObject(other);
        }
        data.value
    })
}

/// Check for a pending R interrupt from a long-running loop on R's main thread.
///
/// In a `#[miniextendr]` function or method an interrupt unwinds the Rust
/// frames, releasing their borrows, then continues to the caller's R interrupt
/// handler. Event processing can also raise an R error, which follows the same
/// path. A check with nothing pending returns normally.
///
/// # Panics
///
/// Called outside R's main thread or before runtime initialization. In an
/// embedding without a miniextendr unwind boundary, an R exit from the check
/// becomes a Rust panic.
///
/// ```no_run
/// # fn work(chunks: &[Vec<i32>]) -> i32 {
/// let mut total = 0;
/// for chunk in chunks {
///     miniextendr_api::check_user_interrupt();
///     total += chunk.iter().sum::<i32>();
/// }
/// # total
/// # }
/// ```
pub fn check_user_interrupt() {
    crate::with_r_thread(|| {
        // SAFETY: the thread is checked, the callback holds no Rust values,
        // and there are no R objects to root.
        unsafe { call_r_callback(|| sys::R_CheckUserInterrupt_unchecked()) }
    })
    .unwrap_or_else(|err| panic!("R interrupt check failed: {err}"));
}

/// Run a potentially dispatching R accessor while Rust callers hold live values.
/// Within an mx boundary, an R exit unwinds Rust before resuming the original R
/// condition or restart. In a standalone embedding or unguarded reentry, return
/// the isolated R error. An isolated non-error exit yields the same generic
/// evaluation error as `RCall::eval`.
/// Rust panics leave the trampoline only after R has restored its context.
///
/// # Safety
///
/// R's main thread. Root all SEXP inputs and SEXP outputs across the call.
/// An R exit can jump out of `body`, so it must hold no Rust values requiring
/// destruction across a dispatching operation. Captures must be copyable.
pub(crate) unsafe fn call_r_callback<T, F>(body: F) -> Result<T, crate::expression::REvalError>
where
    F: FnOnce() -> T + Copy,
{
    struct Callback<F, T> {
        body: F,
        outcome: Option<std::thread::Result<T>>,
    }

    unsafe extern "C-unwind" fn run<T, F: FnOnce() -> T + Copy>(data: *mut c_void) -> SEXP {
        let callback = unsafe { &mut *data.cast::<Callback<F, T>>() };
        callback.outcome = Some(catch_unwind(AssertUnwindSafe(callback.body)));
        SEXP::nil()
    }

    let mut callback: Callback<F, T> = Callback {
        body,
        outcome: None,
    };
    let data = (&raw mut callback).cast();
    if Boundary::active() {
        unsafe { call_unwinding(run::<T, F>, data) };
    } else {
        unsafe { crate::expression::try_call(run::<T, F>, data)? };
    }
    match callback
        .outcome
        .expect("R accessor returned without an outcome")
    {
        Ok(value) => Ok(value),
        Err(payload) => std::panic::resume_unwind(payload),
    }
}

// endregion

// region: Log drain integration

/// Drain the cross-thread log queue if the `log` feature is enabled.
///
/// This is called at every exit point of `run_r_unwind_protect` (normal
/// return, Rust panic, and immediately before `R_ContinueUnwind`) so that
/// off-main-thread log records always reach R's console before the FFI call
/// returns or re-raises an R error.
///
/// When the `log` feature is disabled this compiles to a no-op; there is
/// no runtime overhead.
#[inline]
fn drain_log_queue_if_available() {
    #[cfg(feature = "log")]
    crate::optionals::log_impl::drain_log_queue();
}

// endregion

/// Core R_UnwindProtect wrapper. Returns `Ok(result)` on success,
/// `Err(payload)` on Rust panic, or diverges via `R_ContinueUnwind` on R longjmp.
///
/// Owns the callback state across the trampoline, cleanup handler and
/// continuation. R uses the pointer only during the protected call.
///
/// Drains the cross-thread log queue (when the `log` feature is enabled) at
/// each exit point so off-main-thread records reach R's console before the FFI
/// boundary is crossed.
pub(crate) fn run_r_unwind_protect<F, R>(f: F) -> Result<R, Box<dyn Any + Send>>
where
    F: FnOnce() -> R,
{
    /// Marker type for R errors caught by R_UnwindProtect's cleanup handler.
    struct RErrorMarker;

    struct CallData<F, R> {
        f: Option<F>,
        result: Option<R>,
        panic_payload: Option<Box<dyn Any + Send>>,
    }

    unsafe extern "C-unwind" fn trampoline<F, R>(data: *mut c_void) -> SEXP
    where
        F: FnOnce() -> R,
    {
        assert!(!data.is_null(), "trampoline: data pointer is null");
        let data = unsafe { &mut *data.cast::<CallData<F, R>>() };
        let f = data.f.take().expect("trampoline: closure already consumed");

        match catch_unwind(AssertUnwindSafe(f)) {
            Ok(result) => {
                data.result = Some(result);
                crate::SEXP::nil()
            }
            Err(payload) => {
                data.panic_payload = Some(payload);
                crate::SEXP::nil()
            }
        }
    }

    unsafe extern "C-unwind" fn cleanup_handler(_data: *mut c_void, jump: Rboolean) {
        if jump != Rboolean::FALSE {
            // R is about to longjmp - trigger a Rust panic so we can unwind properly
            std::panic::panic_any(RErrorMarker);
        }
    }

    // Closing can allocate, unlike releasing a root. Only do this at
    // call entry, never in the middle of evaluating a raw R operation.
    #[cfg(feature = "connections")]
    crate::connection::close_pending();
    let deferred_mark = crate::deferred_condition::mark();
    let boundary = Boundary::enter();
    unsafe {
        let token = get_continuation_token();

        // The trampoline runs synchronously. As in `call_unwinding`, its
        // state lives in this frame, outside the protected call.
        let mut data = CallData::<F, R> {
            f: Some(f),
            result: None,
            panic_payload: None,
        };

        let panic_result = catch_unwind(AssertUnwindSafe(|| {
            R_UnwindProtect_C_unwind(
                Some(trampoline::<F, R>),
                (&raw mut data).cast(),
                Some(cleanup_handler),
                std::ptr::null_mut(),
                token,
            )
        }));

        match panic_result {
            Ok(_) => {
                // Check if trampoline caught a panic
                if let Some(payload) = data.panic_payload.take() {
                    drop(data);
                    // Drain off-main-thread log records before returning the panic
                    // payload to the caller (which will convert it to an R error).
                    drain_log_queue_if_available();
                    // An R exit carried out of `call_unwinding` (#1835): the Rust
                    // frames it crossed have dropped their values; continue it.
                    let payload = resume_if_r_unwind(payload, deferred_mark, &boundary);
                    Err(payload)
                } else {
                    // Normal completion - return the result
                    let result = data
                        .result
                        .take()
                        .expect("result not set after successful completion");
                    drop(data);
                    // Drain off-main-thread log records on the normal success path.
                    drain_log_queue_if_available();
                    Ok(result)
                }
            }
            Err(payload) => {
                // Drop data first to run destructors
                drop(data);
                // Check if this was an R error or a Rust panic
                if payload.downcast_ref::<RErrorMarker>().is_some() {
                    // R error - drain log records before re-raising so off-main
                    // thread output is not lost even on error exits.
                    drain_log_queue_if_available();
                    // No signalling while resuming an R error or exiting handler.
                    // Conditions from the abandoned call must not survive it.
                    crate::deferred_condition::discard(deferred_mark);
                    boundary.leave();
                    // Continue R's unwind (diverges, never returns)
                    R_ContinueUnwind(token);
                } else {
                    // Rust panic — drain before returning the payload.
                    drain_log_queue_if_available();
                    Err(payload)
                }
            }
        }
    }
}

/// Execute a closure with R unwind protection, raising any Rust panic as the R
/// error a generated wrapper would raise for it.
///
/// If the closure panics, the panic is caught and converted to an R error
/// (longjmp) with `rust_*` class layering. An R exit carried by [`call_unwinding`] runs Rust
/// destructors up to this boundary. A direct raw longjmp skips its Rust callers.
///
/// **This is NOT the user-facing path for `#[miniextendr]` functions.** That
/// path is [`with_r_unwind_protect`], which returns a tagged SEXP instead of
/// longjmping (the macro-generated R wrapper raises the structured condition).
///
/// This raising-variant exists for guard sites that have no R wrapper between
/// them and R's runtime:
/// - ALTREP `RUnwind` guard callbacks (via the crate-private
///   `with_r_unwind_protect_sourced`)
/// - FFI guard tests / benchmarks exercising the raw `R_UnwindProtect` mechanism
///
/// In those contexts there is no consumer-side R wrapper to inspect a tagged
/// SEXP. Panics are routed through `raise_rust_condition_via_stop` so they
/// still receive `rust_*` class layering (issue #345), the same `kind` and
/// the same fields as the wrapper's condition (#1768). Trait-ABI shims use a
/// separate SEXP-returning variant ([`with_r_unwind_protect_shim`]) that
/// re-panics at the View boundary.
///
/// # Arguments
///
/// * `f` - The closure to execute
/// * `call` - Optional R call SEXP for better error messages
///
/// Deferred conditions are signalled before the outcome is returned or raised.
/// Any R objects held by the generic return value must remain rooted during
/// signalling. Return an [`crate::OwnedProtect`] for a freshly allocated SEXP,
/// then call its `get()` after this guard returns. ALTREP's SEXP trampolines do
/// this automatically. An R-origin error discards this call's queued conditions.
pub fn with_r_unwind_protect_or_raise<F, R>(f: F, call: Option<SEXP>) -> R
where
    F: FnOnce() -> R,
{
    with_r_unwind_protect_sourced(f, call, crate::panic_telemetry::PanicSource::UnwindProtect)
}

/// Like [`with_r_unwind_protect_or_raise`], but reports panics with a custom
/// `PanicSource`.
///
/// Used by `guarded_altrep_call` so that panics inside ALTREP callbacks with
/// `AltrepGuard::RUnwind` are still attributed to `PanicSource::Altrep`.
///
/// Every outcome is raised through [`raise_rust_condition_via_stop`], which
/// hands the tagged value [`with_r_unwind_protect`] would return to the R
/// helper the generated wrappers call, so the condition is the wrapper's, with
/// its `kind` (#1768). This works even in ALTREP callback context, where there
/// is no R wrapper to inspect a tagged SEXP (Approach 3 from the issue-345
/// plan):
///
/// - `ConditionKind::Error` (`error!()`) — `kind = "error"`, its classes ahead of
///   the `rust_*` layering, its `data =` fields.
///
/// - `ConditionKind::Conversion` (`arg_error!`) — `kind = "conversion"`, with the
///   crate-class marker replaced in Rust by the classes `miniextendr_init!`
///   registered: no generated R is there to resolve it.
///
/// - A generic panic — `kind = "panic"`, with the `(at file:line)` suffix.
///
/// - `Warning`, `Message`, `Condition` — a plain R error with a diagnostic
///   message and `kind = "panic"`. `warning!()`/`message!()` from ALTREP
///   context cannot suspend execution for non-fatal signals; documented
///   limitation.
pub(crate) fn with_r_unwind_protect_sourced<F, R>(
    f: F,
    call: Option<SEXP>,
    source: crate::panic_telemetry::PanicSource,
) -> R
where
    F: FnOnce() -> R,
{
    let deferred_mark = crate::deferred_condition::mark();
    let outcome = run_r_unwind_protect(f);
    // Preserve the original panic site before condition handlers can re-enter
    // Rust and overwrite the panic hook's thread-local location.
    let panic_message = outcome.as_ref().err().and_then(|payload| {
        (!payload.is::<crate::condition::RCondition>() && !payload.is::<ReturnedError>())
            .then(|| panic_message_with_location(payload.as_ref()))
    });
    let queued = crate::deferred_condition::take_pending(deferred_mark);
    let (outcome, panic_message) = if queued.is_empty() {
        (outcome, panic_message)
    } else {
        // Move both the outcome and saved panic text INTO this guard: an
        // exiting R handler must drop all their Rust resources too.
        // SEXP-bearing outcomes must own their roots.
        match run_r_unwind_protect(move || {
            unsafe { crate::deferred_condition::signal_now(queued, call) };
            (outcome, panic_message)
        }) {
            Ok(outcome) => outcome,
            Err(payload) => (Err(payload), None),
        }
    };
    match outcome {
        Ok(result) => result,
        Err(payload) if payload.is::<ReturnedError>() => {
            let ReturnedError(parts) = *payload.downcast::<ReturnedError>().unwrap();
            // SAFETY: the provider and all of its guards have dropped. Move
            // the parts into the builder so they drop before R raises.
            unsafe {
                raise_rust_condition_via_stop(
                    move || crate::error_value::result_err_condition_value(parts, call),
                    call,
                )
            }
        }
        Err(payload) => {
            // region: RCondition recognition for the raising-variant path
            if payload.is::<crate::condition::RCondition>() {
                // Take ownership so the payload's parts move into the tagged
                // value without cloning — same idiom as `with_r_unwind_protect_shim`.
                let cond = *payload
                    .downcast::<crate::condition::RCondition>()
                    .expect("checked is::<RCondition> above");
                use crate::condition::ConditionKind;
                let error_kind = match cond.kind {
                    ConditionKind::Error
                    | ConditionKind::Conversion
                    | ConditionKind::Panic
                    | ConditionKind::ResultErr
                    | ConditionKind::NoneErr => true,
                    ConditionKind::Warning | ConditionKind::Message | ConditionKind::Condition => {
                        false
                    }
                };
                // The kind is the one the tagged path writes for this payload.
                let (kind, mut parts) = cond.into_parts();
                if error_kind {
                    // Approach 3 (issue-345): the helper the wrappers use raises
                    // the value, so `tryCatch(rust_error = h, ...)`,
                    // `tryCatch(my_class = h, ...)`, `e$kind` and the `data`
                    // fields (issue #996 path 2) all match the wrapper's
                    // condition. That copy of the helper cannot resolve an
                    // `arg_error!`'s class marker (#1740): Rust puts the
                    // package's registered classes in its place.
                    parts.class = crate::condition::resolve_conversion_error_class_marker(
                        parts.class,
                        crate::condition::crate_conversion_error_class(),
                    );
                    crate::panic_telemetry::fire(&parts.message, source);
                    unsafe {
                        raise_rust_condition_via_stop(
                            move || crate::error_value::condition_parts_value(kind, parts, call),
                            call,
                        )
                    }
                } else {
                    // warning!/message!/condition! cannot be cleanly raised from an ALTREP
                    // or connection callback (no mechanism to suspend execution for
                    // non-fatal signals).
                    // Documented degradation: a plain R error with a fixed diagnostic,
                    // raised like the generic-panic branch below (`kind = "panic"`,
                    // `rust_error` class layering, issue #366): an error reporting the
                    // original kind would claim to be a warning. The classes and data
                    // fields are dropped along with the message; the call choice is
                    // kept (`call = none` drops the guard's call, a given call
                    // replaces it).
                    // The raise longjmps over this frame: free the rest first.
                    let call_choice = std::mem::take(&mut parts.call);
                    drop(parts);
                    let msg = "warning!/message!/condition! from an ALTREP or connection \
                               callback context cannot be raised as non-fatal signals; use \
                               error!() instead. This context has no R wrapper to handle \
                               signal restart.";
                    crate::panic_telemetry::fire(msg, source);
                    unsafe {
                        raise_rust_condition_via_stop(
                            move || {
                                crate::error_value::make_rust_condition_value_with_data(
                                    msg,
                                    crate::error_value::kind::PANIC,
                                    &[],
                                    call,
                                    None,
                                    call_choice,
                                    None,
                                )
                            },
                            call,
                        )
                    }
                }
            } else {
                // Generic panic — no class layering, plain error string plus the
                // `(at file:line)` suffix folded from the panic hook (this branch
                // runs on the panicking thread for the ALTREP/FFI-guard path).
                // Fire telemetry and raise via Approach 3 with rust_error class so
                // tryCatch(rust_error = h, ...) matches even for plain panics.
                let msg =
                    panic_message.unwrap_or_else(|| panic_message_with_location(payload.as_ref()));
                // The raise longjmps over this frame: free the payload first.
                drop(payload);
                crate::panic_telemetry::fire(&msg, source);
                unsafe {
                    raise_rust_condition_via_stop(move || panic_condition_value(&msg, call), call)
                }
            }
            // endregion
        }
    }
}

/// Like [`with_r_unwind_protect`], but tailored for trait-ABI vtable shims.
///
/// Same tagged-SEXP behaviour as [`with_r_unwind_protect`], but intended for
/// shim functions that have no R wrapper of their own. The tagged SEXP is
/// returned to the View method wrapper, which calls
/// [`crate::condition::repanic_if_rust_error`] to re-panic with the
/// reconstructed [`struct@crate::condition::RCondition`]. The outer
/// `with_r_unwind_protect` in the consumer's C entry point then catches the
/// re-panic and builds the final tagged SEXP for the consumer's R wrapper.
///
/// R-origin errors (longjmp) still pass through via `R_ContinueUnwind` — the
/// outer guard will catch them.
///
/// An `arg_error!` raised by the implementation gets the implementing
/// package's `conversion_error_class` here, in place of its class marker, as
/// the shim's own conversion failures do
/// ([`crate::trait_abi::conversion_error_class`]): the consumer's R helper
/// would otherwise fill in the consumer's.
///
/// # PROTECT note
///
/// The returned SEXP is unprotected. The View method wrapper must not call any
/// R API functions between receiving it and passing it to
/// `repanic_if_rust_error`. `repanic_if_rust_error` reads the message/kind/class
/// strings immediately and then panics (or returns), so the SEXP does not need
/// protection beyond that window.
pub fn with_r_unwind_protect_shim<F>(f: F) -> SEXP
where
    F: FnOnce() -> SEXP,
{
    // Conditions queued with `defer_warning` & co. inside the shim are signalled
    // at this boundary: the consumer's queue is a different static (every
    // package links its own copy of this crate), so nothing may be left behind.
    let deferred_mark = crate::deferred_condition::mark();
    let result = match run_r_unwind_protect(f) {
        Ok(result) => result,
        Err(payload) => {
            // region: RCondition recognition — same as the tagged-SEXP path
            if payload.is::<crate::condition::RCondition>() {
                // Take ownership of the payload so the `data` Vec can be moved
                // into `make_rust_condition_value` (consumed when materialised).
                // A call-less payload writes the "no call" marker, which
                // `from_tagged_sexp` reads back on the consumer's side.
                let cond = *payload
                    .downcast::<crate::condition::RCondition>()
                    .expect("checked is::<RCondition> above");
                let (kind, mut parts) = cond.into_parts();
                // An `arg_error!` in the implementation takes the implementing
                // package's classes, as from its own `.Call` wrapper: this
                // copy of the crate is that package's, while the consumer's R
                // helper would put the consumer's in place of the marker.
                parts.class = crate::condition::resolve_conversion_error_class_marker(
                    parts.class,
                    crate::condition::crate_conversion_error_class(),
                );
                // SAFETY: on the R main thread inside R_UnwindProtect.
                unsafe { crate::error_value::condition_parts_value(kind, parts, None) }
            } else {
                // Generic panic path — fold the hook-captured `(at file:line)` into
                // the message (this shim runs on the panicking thread).
                let msg = panic_message_with_location(payload.as_ref());
                crate::panic_telemetry::fire(
                    &msg,
                    crate::panic_telemetry::PanicSource::UnwindProtect,
                );
                // SAFETY: on the R main thread inside R_UnwindProtect.
                unsafe {
                    crate::error_value::make_rust_condition_value(
                        &msg,
                        crate::error_value::kind::PANIC,
                        None,
                        None,
                    )
                }
            }
            // endregion
        }
    };
    // SAFETY: vtable shims run on R's main thread, inside the consumer's `.Call`.
    unsafe { crate::deferred_condition::finish(deferred_mark, result, None) }
}

/// Run a closure under `R_UnwindProtect`, returning a tagged condition SEXP on
/// Rust panics instead of raising an R error.
///
/// This is **the** transport for all `#[miniextendr]` functions and methods.
/// The returned error/condition SEXP is inspected by the generated R wrapper
/// which raises a proper R condition past the Rust boundary, with `rust_*`
/// class layering.
///
/// Recognises [`struct@crate::condition::RCondition`] payloads (from `error!()`,
/// `warning!()`, `message!()`, `condition!()`) before falling through to the
/// generic panic→string path.
///
/// R-origin errors (longjmp) still pass through via `R_ContinueUnwind`.
///
/// For guard sites that have no R wrapper to inspect a tagged SEXP (ALTREP
/// `RUnwind` callbacks, FFI guard tests) see [`with_r_unwind_protect_or_raise`];
/// for trait-ABI vtable shims see [`with_r_unwind_protect_shim`].
pub fn with_r_unwind_protect<F>(f: F, call: Option<SEXP>) -> SEXP
where
    F: FnOnce() -> SEXP,
{
    match run_r_unwind_protect(f) {
        Ok(result) => result,
        Err(payload) => {
            // region: RCondition recognition — must come before generic panic path
            if payload.is::<crate::condition::RCondition>() {
                // Take ownership so the `data` payload can be moved into
                // `make_rust_condition_value` (consumed during materialisation).
                let cond = *payload
                    .downcast::<crate::condition::RCondition>()
                    .expect("checked is::<RCondition> above");
                // No panic telemetry for user-raised conditions — they are intentional.
                // SAFETY: on the R main thread inside R_UnwindProtect.
                return unsafe { crate::error_value::rust_condition_value(cond, call) };
            }
            // endregion

            // Generic panic path — the primary user-facing route for
            // `#[miniextendr]` fns running on the main thread. Fold the
            // hook-captured `(at file:line)` into the message. (The RCondition
            // branch above is deliberately untouched: error!/warning!/message!/
            // condition! and Err/None carry no location suffix.)
            let msg = panic_message_with_location(payload.as_ref());
            crate::panic_telemetry::fire(&msg, crate::panic_telemetry::PanicSource::UnwindProtect);
            // SAFETY: on the R main thread inside R_UnwindProtect.
            unsafe {
                crate::error_value::make_rust_condition_value(
                    &msg,
                    crate::error_value::kind::PANIC,
                    None,
                    call,
                )
            }
        }
    }
}
