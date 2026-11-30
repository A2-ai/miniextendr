//! A trait method's value whose conversion into R fails with the condition R
//! raised (an `IntoR::Error` that is an `REvalError`, #2437). The
//! implementing shim puts R's condition object in the message slot of the
//! tagged value it returns; the View reads it as the condition's cause.

use miniextendr_api::expression::{RCall, REvalError};
use miniextendr_api::{ExternalPtr, IntoR, SEXP, TryFromSexp, miniextendr};

/// A call of an R function: converting it into R calls the function, so the
/// conversion fails with the condition the function raised. Read back from
/// R, it holds the function's value.
pub struct CallsR(SEXP);

impl IntoR for CallsR {
    type Error = REvalError;

    fn try_into_sexp(self) -> Result<SEXP, REvalError> {
        // SAFETY: R's main thread; the function is the View's rooted argument.
        unsafe { RCall::from_sexp(self.0).eval_base() }
    }
}

impl TryFromSexp for CallsR {
    type Error = std::convert::Infallible;

    fn try_from_sexp(sexp: SEXP) -> Result<Self, std::convert::Infallible> {
        Ok(CallsR(sexp))
    }
}

#[miniextendr]
pub trait CallsInR {
    /// The call of `f`, converted into R by the implementing shim.
    fn call_in_r(&self, f: SEXP) -> CallsR;
}

/// A type whose trait method returns a [`CallsR`].
#[derive(ExternalPtr)]
pub struct RCaller;

#[miniextendr(env, noexport)]
impl RCaller {
    pub fn new() -> Self {
        RCaller
    }
}

#[miniextendr(env, noexport)]
impl CallsInR for RCaller {
    fn call_in_r(&self, f: SEXP) -> CallsR {
        CallsR(f)
    }
}

/// Call `f` through a `CallsInR` View on an erased `RCaller`: the shim calls
/// it as it converts the return value, and the View reads the value back.
/// @param f A function of no arguments.
#[miniextendr(noexport)]
pub fn trait_view_calls_r(f: SEXP) -> SEXP {
    unsafe {
        let erased = __mx_wrap_RCaller(RCaller);
        let sexp = miniextendr_api::gc_protect::OwnedProtect::new(
            miniextendr_api::trait_abi::ccall::mx_wrap(erased),
        );
        CallsInRView::from_sexp(sexp.get()).call_in_r(f).0
    }
}
