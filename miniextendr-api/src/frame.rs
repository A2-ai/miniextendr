//! Arguments read from the generated wrapper's frame.
//!
//! A `#[miniextendr]` function has a C wrapper that takes its call and one
//! argument per parameter, `C_<pkg>_<fn>(call, x, y)`. When every argument
//! of the R wrapper is one of its formals, the function gets a second
//! routine, the frame entry `C_<pkg>__mx_frame_<fn>(frame)`, and its R
//! wrapper calls that one with its frame alone:
//!
//! ```r
//! add <- function(x, y = 0L) {
//!   .Call(C_pkg__mx_frame_add, environment())
//! }
//! ```
//!
//! The frame entry reads each formal from the frame, in signature order,
//! calls the C wrapper with the values, and raises what the C wrapper
//! returns when that is a condition. The frame stands for the call in every
//! condition: the call is looked up from the frame only then, so a call that
//! raises nothing never builds it.
//!
//! The C wrapper is unchanged. Rust code and R code that call it directly
//! pass the call and the arguments, and get a condition back as a value.
//!
//! # Forcing
//!
//! An argument the caller wrote is a promise in the frame until something
//! reads it. The frame entry forces a formal by evaluating its symbol in the
//! frame, as the R statement `x` would: R runs the promise in the environment
//! it was written in, a default is evaluated in the frame, and an argument
//! left out with no default raises R's own `argument "x" is missing, with no
//! default`. Every formal is forced before the C wrapper converts the first.
//!
//! Forcing runs R code, which can raise, signal or exit. The frame entry
//! evaluates with nothing Rust-owned on its stack and no unwind boundary of
//! its own, as R did when it evaluated the arguments of `.Call()`: the
//! caller's handlers and restarts see what the argument signals, and an exit
//! jumps over the frame entry as it would over C code. The function's own
//! boundary starts in the C wrapper, after the last formal is forced.
//!
//! Every forced value is protected until the C wrapper returns. The frame
//! alone doesn't keep it: a default such as `y = { x <- NULL; 1 }` rebinds an
//! earlier formal, after which only the protect stack reaches the value `x`
//! was forced to.
//!
//! # Conditions
//!
//! An error the function raises (a panic, an `Err`, `error!()`, a failed
//! conversion) comes back from the C wrapper as a tagged condition value.
//! The frame entry, which holds nothing to drop by then, evaluates
//! `return(.miniextendr_raise_condition(.val, <frame>))` in the frame, the
//! statement the other generated wrappers run after their `.Call()`. The R
//! function has no check to make. A `warning!()`, `message!()` or
//! `condition!()` exit is signalled by the same statement, whose `return`
//! then leaves the R function with `invisible(NULL)`.
//!
//! # Calling the frame entry directly
//!
//! R code that skips the generated function passes the frame of a function
//! that binds every formal by name and can reach the package's namespace,
//! for instance its own: `.Call(C_pkg__mx_frame_add, environment())` from a
//! function with `x` and `y` bound. The conditions then report that
//! function's call. An environment no function is running in can't be
//! returned from, so a condition raised there is R's `no function to return
//! from` error; call the C wrapper with the arguments in that case.

use std::ffi::CStr;
use std::sync::OnceLock;

use crate::{SEXP, SEXPTYPE, SexpExt};

/// One formal of a generated wrapper: its name, and its symbol once the
/// formal was first read. Generated code declares one per parameter and
/// passes them to [`__mx_call`]; user code has no reason to.
#[doc(hidden)]
pub struct Formal {
    /// The R formal, as the wrapper spells it.
    name: &'static CStr,
    /// Its symbol, interned on first use. R never collects a symbol.
    symbol: OnceLock<SEXP>,
}

impl Formal {
    /// The formal named `name`.
    #[doc(hidden)]
    pub const fn new(name: &'static CStr) -> Self {
        Formal {
            name,
            symbol: OnceLock::new(),
        }
    }

    /// The formal's symbol.
    ///
    /// # Safety
    ///
    /// R's main thread.
    unsafe fn symbol(&self) -> SEXP {
        match self.symbol.get() {
            Some(&symbol) => symbol,
            None => {
                // Interned outside the cell's initialisation: `Rf_install`
                // can raise, and no guard may be live across that.
                // SAFETY: main thread (caller contract).
                let symbol = unsafe { crate::sys::Rf_install(self.name.as_ptr()) };
                // Set once per formal; a lost race stores the same symbol.
                let _ = self.symbol.set(symbol);
                symbol
            }
        }
    }
}

/// The body of a frame entry: force `formals` in `frame`, in order, hand the
/// values to `routine` (the function's C wrapper, called with the frame as
/// its call), and return its value, or raise it when it is a tagged
/// condition value. See [Forcing](self#forcing) and
/// [Conditions](self#conditions).
///
/// `routine` is `Copy`, so it owns nothing with a destructor: an R exit from
/// an argument, and the raise at the end, jump over this frame.
///
/// # Safety
///
/// R's main thread, as the whole body of a native routine R called with
/// `frame`: forcing and raising leave through R jumps over the caller's
/// frame, which must hold nothing to drop.
#[doc(hidden)]
pub unsafe fn __mx_call<const N: usize>(
    frame: SEXP,
    formals: &[Formal; N],
    routine: impl FnOnce([SEXP; N]) -> SEXP + Copy,
) -> SEXP {
    use crate::sys::{Rf_eval, Rf_protect, Rf_unprotect};

    let mut values = [SEXP::nil(); N];
    for (value, formal) in values.iter_mut().zip(formals) {
        // SAFETY: main thread (caller contract); a symbol needs no root and
        // R keeps the frame for the call. Nothing here has a destructor, so
        // an exit from the argument's code may jump from this evaluation.
        // The value is protected before the next formal's code can run.
        *value = unsafe { Rf_protect(Rf_eval(formal.symbol(), frame)) };
    }
    let value = routine(values);
    for _ in 0..N {
        // SAFETY: main thread; one entry per formal protected above, and
        // the C wrapper left the protect stack as it found it.
        unsafe { Rf_unprotect(1) };
    }
    if !is_condition_value(value) {
        return value;
    }
    // SAFETY: caller contract: nothing to drop here or in the caller.
    unsafe { raise(value, frame) }
}

/// Whether `value` is a tagged condition value: the transport class and its
/// marker attribute. A value a function returns with that class and no
/// marker is an ordinary value.
fn is_condition_value(value: SEXP) -> bool {
    if value.type_of() != SEXPTYPE::VECSXP || !value.inherits_class(c"rust_condition_value") {
        return false;
    }
    let marker = value.get_attr(crate::cached_class::rust_condition_attr_symbol());
    marker.is_logical() && marker.len() == 1 && marker.logical_elt(0) == 1
}

/// Raise the tagged condition `value` as the R function owning `frame` would:
/// `return(.miniextendr_raise_condition(.val, <frame>))`, evaluated in the
/// frame, so the package's own helper runs (it knows the crate's conversion
/// classes) and resolves the frame to the call. An error leaves through
/// `stop()`. After a warning, message or plain condition whose handlers
/// returned, the `return` leaves the R function with the helper's
/// `invisible(NULL)`, skipping the rest of its body.
///
/// # Safety
///
/// As [`__mx_call`]: the evaluation jumps out over this frame and the
/// native routine's, which hold nothing to drop.
unsafe fn raise(value: SEXP, frame: SEXP) -> SEXP {
    use crate::sys::{
        R_BaseEnv, Rf_defineVar, Rf_eval, Rf_install, Rf_lang2, Rf_lang3, Rf_protect,
    };

    // SAFETY: main thread, nothing to drop (caller contract). Every object
    // built here is protected across the next allocation, and R pops the
    // protect stack when it jumps.
    unsafe {
        let value = Rf_protect(value);
        // Bound as `.val`, where the R wrappers that check their own value
        // keep it, so a traceback shows the helper's call with a name in it,
        // not a deparsed list.
        let val = Rf_install(c".val".as_ptr());
        Rf_defineVar(val, value, frame);
        let helper = Rf_install(c".miniextendr_raise_condition".as_ptr());
        let raise = Rf_protect(Rf_lang3(helper, val, frame));
        // Base's own `return` as the call head: no formal can shadow it.
        let return_fn = Rf_eval(Rf_install(c"return".as_ptr()), R_BaseEnv);
        let call = Rf_protect(Rf_lang2(return_fn, raise));
        Rf_eval(call, frame);
    }
    // `return` comes back only by raising (no function owns `frame`), so
    // nothing gets here.
    SEXP::nil()
}
