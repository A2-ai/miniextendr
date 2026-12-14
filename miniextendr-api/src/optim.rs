//! Minimise a differentiable function subject to box constraints using R's
//! L-BFGS-B routine, the same solver as `stats::optim(method = "L-BFGS-B")`.
//!
//! ```no_run
//! use miniextendr_api::optim::{Bound, LbfgsbStatus, lbfgsb};
//!
//! // Run on R's main thread, for example in a #[miniextendr] function.
//! let fit = lbfgsb(
//!     |x| (x[0] - 3.0).powi(2),
//!     |x, g| g[0] = 2.0 * (x[0] - 3.0),
//!     &[0.0],
//!     &[Bound::Upper(2.0)],
//!     Default::default(),
//! )?;
//! assert_eq!(fit.status, LbfgsbStatus::Converged);
//! assert_eq!(fit.par, [2.0]);
//! # Ok::<(), miniextendr_api::optim::LbfgsbError>(())
//! ```

use crate::unwind_protect::call_r_callback;
use crate::{REvalError, sys, with_r_thread};
use std::any::Any;
use std::cell::Cell;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

// region: Public types

/// The constraint on one coordinate. Supply only finite endpoints.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bound {
    /// No constraint.
    Free,
    /// Inclusive lower endpoint.
    Lower(f64),
    /// Inclusive upper endpoint.
    Upper(f64),
    /// Inclusive lower and upper endpoints, in that order.
    Both(f64, f64),
    /// Hold the coordinate at this value.
    Fixed(f64),
}

/// Solver controls. Defaults match `stats::optim` for L-BFGS-B.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LbfgsbOptions {
    /// Number of correction pairs (`lmm` in R), at least one.
    pub m: i32,
    /// Relative reduction tolerance in units of machine epsilon.
    pub factr: f64,
    /// Projected-gradient tolerance.
    pub pgtol: f64,
    /// Iteration limit, zero or greater.
    pub maxit: i32,
    /// Progress level, from 0 (silent) to 6.
    pub trace: i32,
    /// Report interval in iterations. Must be positive even when silent.
    pub nreport: i32,
}

impl Default for LbfgsbOptions {
    fn default() -> Self {
        Self {
            m: 5,
            factr: 1e7,
            pgtol: 0.0,
            maxit: 100,
            trace: 0,
            nreport: 10,
        }
    }
}

/// R's termination code. See [`LbfgsbResult::message`] for details.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LbfgsbStatus {
    /// Converged, including a problem with no parameters (0).
    Converged,
    /// Reached the iteration limit (1).
    MaxIter,
    /// A solver warning (51).
    Warning,
    /// A solver error, for example a failed line search (52).
    Error,
}

/// Outcome of a completed call. Check `status` before using the estimates.
/// The limited-memory approximation is for the search only. Compute a
/// Hessian separately if you need standard errors.
#[derive(Debug)]
pub struct LbfgsbResult {
    /// Final parameters.
    pub par: Vec<f64>,
    /// Last objective value reported by R.
    pub value: f64,
    /// Reason for termination.
    pub status: LbfgsbStatus,
    /// Objective evaluations reported by R.
    pub fncount: i32,
    /// Gradient evaluations reported by R.
    pub grcount: i32,
    /// R's termination message.
    pub message: String,
}

/// A problem with the inputs, the callbacks or the R runtime.
#[derive(Debug)]
pub enum LbfgsbError {
    /// A control, dimension or workspace size was invalid.
    InvalidInput(&'static str),
    /// All coordinates with invalid starts or bounds, numbered from one.
    InvalidCoordinates(Vec<usize>),
    /// The objective returned NA, NaN or infinity.
    NonFiniteObjective,
    /// The gradient left at least one entry unwritten or non-finite.
    NonFiniteGradient,
    /// The adapter was called again from an active solve.
    RecursiveCall,
    /// R raised an error in a standalone embedding.
    R(REvalError),
}

impl fmt::Display for LbfgsbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput(message) => f.write_str(message),
            Self::InvalidCoordinates(indices) => write!(
                f,
                "expected finite starts and finite bounds with lower <= upper at coordinates {indices:?}"
            ),
            Self::NonFiniteObjective => f.write_str("the objective must return a finite value"),
            Self::NonFiniteGradient => {
                f.write_str("the gradient must fill every entry with a finite value")
            }
            Self::RecursiveCall => f.write_str("R's L-BFGS-B solver cannot be called recursively"),
            Self::R(error) => fmt::Display::fmt(error, f),
        }
    }
}

impl std::error::Error for LbfgsbError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::R(error) => Some(error),
            _ => None,
        }
    }
}

/// Return the diagnostic to R when a package propagates a solver error.
impl crate::condition::RConditionData for LbfgsbError {
    fn message(&self) -> String {
        self.to_string()
    }
}

// endregion

// region: Validation

impl LbfgsbOptions {
    fn validate(self, n: c_int) -> Result<(), LbfgsbError> {
        use LbfgsbError::InvalidInput;
        if self.m < 1 {
            return Err(InvalidInput("m must be at least one"));
        }
        if self.nreport < 1 {
            return Err(InvalidInput("nreport must be at least one"));
        }
        if !(0..c_int::MAX).contains(&self.maxit) {
            // R increments iter before checking iter > maxit.
            return Err(InvalidInput("maxit must be nonnegative and below INT_MAX"));
        }
        if !(0..=6).contains(&self.trace) {
            return Err(InvalidInput("trace must be between 0 and 6"));
        }
        if !self.factr.is_finite() || self.factr < 0.0 {
            return Err(InvalidInput("factr must be finite and nonnegative"));
        }
        if !self.pgtol.is_finite() || self.pgtol < 0.0 {
            return Err(InvalidInput("pgtol must be finite and nonnegative"));
        }
        // R's optim.c computes the S_alloc element count and the offsets
        // into that workspace in signed int arithmetic. This also covers
        // the smaller 3*n integer workspace. n = 0 bypasses both.
        let (m, n) = (i128::from(self.m), i128::from(n));
        if n > 0 && 2 * m * n + 4 * n + 11 * m * m + 8 * m > i128::from(c_int::MAX) {
            return Err(InvalidInput("L-BFGS-B workspace exceeds R's integer range"));
        }
        Ok(())
    }
}

struct Bounds {
    lower: Vec<f64>,
    upper: Vec<f64>,
    codes: Vec<c_int>,
}

impl Bounds {
    fn new(x: &[f64], bounds: &[Bound]) -> Result<Self, LbfgsbError> {
        if bounds.len() != x.len() {
            return Err(LbfgsbError::InvalidInput(
                "supply one bound per starting value",
            ));
        }
        let mut out = Self {
            lower: Vec::with_capacity(x.len()),
            upper: Vec::with_capacity(x.len()),
            codes: Vec::with_capacity(x.len()),
        };
        let mut invalid = Vec::new();
        for (i, (&start, &bound)) in x.iter().zip(bounds).enumerate() {
            let (code, lo, hi) = match bound {
                Bound::Free => (0, 0.0, 0.0),
                Bound::Lower(lo) => (1, lo, 0.0),
                Bound::Upper(hi) => (3, 0.0, hi),
                Bound::Both(lo, hi) => (2, lo, hi),
                Bound::Fixed(v) => (2, v, v),
            };
            if !start.is_finite() || !lo.is_finite() || !hi.is_finite() || (code == 2 && lo > hi) {
                invalid.push(i + 1);
            }
            out.lower.push(lo);
            out.upper.push(hi);
            out.codes.push(code);
        }
        if invalid.is_empty() {
            Ok(out)
        } else {
            Err(LbfgsbError::InvalidCoordinates(invalid))
        }
    }
}

// endregion

// region: Callbacks

enum Failure {
    Panic(Box<dyn Any + Send>),
    Error(LbfgsbError),
}

struct Callbacks<'a> {
    objective: &'a mut dyn FnMut(&[f64]) -> f64,
    gradient: &'a mut dyn FnMut(&[f64], &mut [f64]),
    len: usize,
    failure: Option<Failure>,
}

// Both callbacks are synchronous. R passes the original ex and n, the
// current x (u for n = 0), and a separate writable gradient array. Keep
// the first failure, skip all subsequent user calls and give R a finite
// value and zero gradient until it returns through its own C frames.
unsafe extern "C-unwind" fn objective(_: c_int, x: *mut f64, ex: *mut c_void) -> f64 {
    let state = unsafe { &mut *ex.cast::<Callbacks<'_>>() };
    if state.failure.is_none() {
        let x = unsafe { std::slice::from_raw_parts(x, state.len) };
        let failure = match catch_unwind(AssertUnwindSafe(|| (state.objective)(x))) {
            Ok(value) if value.is_finite() => return value,
            Ok(_) => Failure::Error(LbfgsbError::NonFiniteObjective),
            Err(payload) => Failure::Panic(payload),
        };
        state.failure = Some(failure);
    }
    0.0
}

unsafe extern "C-unwind" fn gradient(_: c_int, x: *mut f64, g: *mut f64, ex: *mut c_void) {
    let state = unsafe { &mut *ex.cast::<Callbacks<'_>>() };
    if state.failure.is_none() {
        let x = unsafe { std::slice::from_raw_parts(x, state.len) };
        // R supplies uninitialised doubles. Fill with NaN before making
        // a Rust slice so an unwritten coordinate is detected as well.
        unsafe { g.write_bytes(0xff, state.len) };
        let grad = unsafe { std::slice::from_raw_parts_mut(g, state.len) };
        let failure = match catch_unwind(AssertUnwindSafe(|| (state.gradient)(x, grad))) {
            Ok(()) if grad.iter().all(|v| v.is_finite()) => return,
            Ok(()) => Failure::Error(LbfgsbError::NonFiniteGradient),
            Err(payload) => Failure::Panic(payload),
        };
        state.failure = Some(failure);
    }
    unsafe { g.write_bytes(0, state.len) };
}

// endregion

// region: R call

thread_local! {
    // R's setulb and mainlb store workspace offsets and search state in
    // static variables between callback requests.
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
}

struct Workspace(*mut c_void);

impl Workspace {
    fn enter() -> Result<Self, LbfgsbError> {
        if ACTIVE.replace(true) {
            return Err(LbfgsbError::RecursiveCall);
        }
        // SAFETY: created only inside with_r_thread.
        Ok(Self(unsafe { sys::vmaxget_unchecked() }))
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        // SAFETY: restore the R_alloc watermark on this same thread,
        // including standalone calls without an enclosing .Call frame.
        unsafe { sys::vmaxset_unchecked(self.0) };
        ACTIVE.set(false);
    }
}

/// Minimise `objective` starting at `x0`, with one bound per coordinate.
/// The gradient closure must write every component of its output slice.
/// Both closures run synchronously on R's main thread and may borrow local
/// state. R projects finite starting values into their bounds. With no
/// coordinates it evaluates the objective once and skips the gradient.
///
/// Keep callbacks numerical. R's solver uses static state. Do not start
/// another L-BFGS-B solve through R or a different package while it runs.
/// A nested call to this adapter returns [`LbfgsbError::RecursiveCall`].
///
/// # Errors
///
/// Invalid inputs are rejected before calling R. A non-finite objective or
/// incomplete or non-finite gradient stops further callbacks and returns
/// an error. For a solver termination, inspect [`LbfgsbResult::status`].
/// In an embedding, R errors return as [`LbfgsbError::R`]. Inside an R
/// entry point, R exits resume after Rust cleanup.
///
/// # Panics
///
/// Panics off R's main thread or before runtime initialisation. A callback
/// panic resumes after R's C frames have returned.
pub fn lbfgsb(
    mut f: impl FnMut(&[f64]) -> f64,
    mut gr: impl FnMut(&[f64], &mut [f64]),
    x0: &[f64],
    bounds: &[Bound],
    options: LbfgsbOptions,
) -> Result<LbfgsbResult, LbfgsbError> {
    with_r_thread(|| {
        let n = c_int::try_from(x0.len())
            .map_err(|_| LbfgsbError::InvalidInput("too many parameters"))?;
        options.validate(n)?;
        let mut bounds = Bounds::new(x0, bounds)?;
        let mut par = x0.to_vec();
        let mut state = Callbacks {
            objective: &mut f,
            gradient: &mut gr,
            len: x0.len(),
            failure: None,
        };
        let mut value = 0.0;
        let mut fail = 0;
        let mut fncount = 0;
        let mut grcount = 0;
        let mut msg: [c_char; 60] = [0; 60];

        // Keep ownership outside the guarded callback. It captures only
        // scalars and pointers, so an R exit skips no Rust destructors.
        let x = par.as_mut_ptr();
        let l = bounds.lower.as_mut_ptr();
        let u = bounds.upper.as_mut_ptr();
        let nbd = bounds.codes.as_mut_ptr();
        let ex = (&raw mut state).cast::<c_void>();
        let fmin = &raw mut value;
        let code = &raw mut fail;
        let nfn = &raw mut fncount;
        let ngr = &raw mut grcount;
        let message = msg.as_mut_ptr();
        {
            let _workspace = Workspace::enter()?;
            // SAFETY: all four arrays hold n elements. Even an empty Vec
            // supplies the non-null aligned pointer needed for fn(0, u, ex).
            // R writes at most 60 bytes to msg. All pointers and the
            // callbacks' borrows remain valid until this synchronous return.
            unsafe {
                call_r_callback(|| {
                    sys::lbfgsb_unchecked(
                        n,
                        options.m,
                        x,
                        l,
                        u,
                        nbd,
                        fmin,
                        objective,
                        gradient,
                        code,
                        ex,
                        options.factr,
                        options.pgtol,
                        nfn,
                        ngr,
                        options.maxit,
                        message,
                        options.trace,
                        options.nreport,
                    )
                })
            }
            .map_err(LbfgsbError::R)?;
        }
        match state.failure {
            Some(Failure::Panic(payload)) => resume_unwind(payload),
            Some(Failure::Error(error)) => return Err(error),
            None => {}
        }
        let status = match fail {
            0 => LbfgsbStatus::Converged,
            1 => LbfgsbStatus::MaxIter,
            51 => LbfgsbStatus::Warning,
            _ => LbfgsbStatus::Error,
        };
        // SAFETY: R copies a NUL-terminated status into the 60-byte buffer.
        let message = unsafe { CStr::from_ptr(msg.as_ptr()) }
            .to_string_lossy()
            .into_owned();
        Ok(LbfgsbResult {
            par,
            value,
            status,
            fncount,
            grcount,
            message,
        })
    })
}

// endregion
