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
//! pass the call and the arguments, and get a condition back as a value. The
//! conversion refuses the same storage and lengths there.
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
//! # Checking
//!
//! A formal whose Rust type says which R values it reads is checked as soon
//! as it is forced, before the next formal is: `add("a", stop("later"))`
//! refuses `x` and never runs `stop("later")`. The check reads the value's
//! type and length ([`ArgCheck`]), which costs a few nanoseconds and
//! allocates nothing. Whether the elements fit (a whole number, a sign, a
//! range, an `NA`) is the conversion's to say, after every formal is forced.
//!
//! An object is answered by R's own `is.numeric()`, `length()` and `is.na()`,
//! called in the frame, so a class's methods decide as they would in R code
//! written there. A method can run any R code: it runs where forcing does,
//! with nothing Rust-owned on the stack and the forced values protected.
//!
//! A refusal is the condition the argument's conversion would give, with the
//! same message, classes, `e$param` and `e$rust_type`, raised as the ones the
//! C wrapper returns are.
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

use crate::{IsNA, R_xlen_t, Rboolean, SEXP, SEXPTYPE, SexpExt, sys};

// region: what a formal's value must be

/// What a formal's value must be for its conversion to read it, as far as the
/// value's type and length say. Generated code writes one per checked
/// parameter; user code has no reason to.
#[doc(hidden)]
pub struct ArgCheck {
    /// The storage the conversion reads.
    pub storage: Storage,
    /// The value must have length one.
    pub scalar: bool,
    /// Which values stand for no value.
    pub absent: Absent,
    /// `'<p>' must be <expected>`, the conversion's message prefix.
    pub prefix: &'static str,
    /// The Rust type as written, `e$rust_type`.
    pub rust_type: &'static str,
}

/// Which R values a conversion reads, by storage. "Numeric" means that R's
/// `is.numeric()` is `TRUE`, which a plain integer or double always is and an
/// object's class can deny: a `Date` stores a double and is no number.
#[doc(hidden)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Storage {
    /// Integer, and not a factor.
    Integer,
    /// Double.
    Double,
    /// Logical.
    Logical,
    /// Character.
    Character,
    /// Raw.
    Raw,
    /// Complex.
    Complex,
    /// Any atomic vector.
    Atomic,
    /// A list. Not a pairlist, which `is.list()` admits and no conversion
    /// reads.
    List,
    /// A closure, builtin or special.
    Function,
    /// Logical, or an integer that is not a factor.
    LogicalOrInteger,
    /// A numeric integer or double, logical or raw.
    Numeric,
    /// An integer that is not a factor, or a double, logical or raw of any
    /// class: what a coerced `RVector` reads.
    AnyNumeric,
    /// A numeric integer or double: a strict reader's scalar.
    StrictNumeric,
    /// An integer that is not a factor, a numeric double, logical or raw.
    Whole,
    /// An integer that is not a factor or a numeric double: a strict
    /// reader's vector.
    StrictWhole,
    /// An integer that is not a factor, or any double, whose class the
    /// reader asks about itself.
    IntegerOrDouble,
    /// A numeric integer or double, a factor, logical or character.
    NumberOrText,
}

/// Which values an optional parameter reads as `None` whatever it reads
/// otherwise.
#[doc(hidden)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Absent {
    /// None: the parameter is not optional.
    Never,
    /// `NULL`.
    Null,
    /// `NULL`, or a plain `NA` (a logical `NA` of length one): an optional
    /// scalar.
    NullOrPlainNa,
}

/// Why a value was refused. `Copy`, so that nothing needs dropping while R
/// code runs: [`refused`] words it once no more R code is to run.
#[derive(Clone, Copy)]
enum Refusal {
    /// The conversion does not read this storage.
    Storage,
    /// A factor, whose codes are no numbers.
    Factor,
    /// An object R does not call numeric.
    Class,
    /// Not of length one: the length, or `None` when a `length()` method
    /// gave no number.
    Length(Option<R_xlen_t>),
}

/// A formal's forced value, with what its header says. The checks run on every
/// call, so the header is read once, through the unchecked variants: R called
/// the frame entry, so this is its main thread.
#[derive(Clone, Copy)]
struct Forced {
    value: SEXP,
    storage: SEXPTYPE,
    object: bool,
    /// The formal's symbol, for the class's methods.
    formal: SEXP,
    frame: SEXP,
}

impl Storage {
    /// Whether a conversion of this storage reads `forced`.
    ///
    /// # Safety
    ///
    /// As [`base_call`].
    #[inline]
    unsafe fn test(self, forced: Forced) -> Result<(), Refusal> {
        use SEXPTYPE::*;
        let storage = forced.storage;
        // A factor is an object, so a plain integer isn't asked.
        let factor = || forced.object && forced.value.is_factor();
        let reads = match (self, storage) {
            (Storage::NumberOrText, INTSXP) if factor() => true,
            // The other arms of an integer read its values, and a factor's
            // are level codes.
            (
                Storage::Integer
                | Storage::LogicalOrInteger
                | Storage::Numeric
                | Storage::StrictNumeric
                | Storage::Whole
                | Storage::StrictWhole
                | Storage::IntegerOrDouble
                | Storage::AnyNumeric,
                INTSXP,
            ) if factor() => return Err(Refusal::Factor),
            // An object's class can deny that its integer or double is a
            // number.
            (Storage::Numeric | Storage::StrictNumeric | Storage::NumberOrText, INTSXP)
            | (
                Storage::Numeric
                | Storage::StrictNumeric
                | Storage::Whole
                | Storage::StrictWhole
                | Storage::NumberOrText,
                REALSXP,
            ) => {
                // SAFETY: caller contract.
                if forced.object && !unsafe { forced.is_true(c"is.numeric") } {
                    return Err(Refusal::Class);
                }
                true
            }
            (Storage::Integer | Storage::StrictWhole, _) => storage == INTSXP,
            (Storage::Double, _) => storage == REALSXP,
            (Storage::Logical, _) => storage == LGLSXP,
            (Storage::Character, _) => storage == STRSXP,
            (Storage::Raw, _) => storage == RAWSXP,
            (Storage::Complex, _) => storage == CPLXSXP,
            (Storage::Atomic, _) => {
                matches!(
                    storage,
                    LGLSXP | INTSXP | REALSXP | CPLXSXP | STRSXP | RAWSXP
                )
            }
            (Storage::List, _) => storage == VECSXP,
            (Storage::Function, _) => matches!(storage, CLOSXP | BUILTINSXP | SPECIALSXP),
            (Storage::LogicalOrInteger, _) => matches!(storage, LGLSXP | INTSXP),
            (Storage::Numeric, _) => matches!(storage, LGLSXP | RAWSXP),
            (Storage::AnyNumeric, _) => {
                matches!(storage, INTSXP | REALSXP | LGLSXP | RAWSXP)
            }
            (Storage::StrictNumeric, _) => false,
            (Storage::Whole, _) => matches!(storage, INTSXP | LGLSXP | RAWSXP),
            (Storage::IntegerOrDouble, _) => matches!(storage, INTSXP | REALSXP),
            (Storage::NumberOrText, _) => matches!(storage, LGLSXP | STRSXP),
        };
        if reads { Ok(()) } else { Err(Refusal::Storage) }
    }
}

impl ArgCheck {
    /// Whether the conversion can read `forced` by its type and length.
    ///
    /// # Safety
    ///
    /// As [`base_call`].
    #[inline]
    unsafe fn test(&self, forced: Forced) -> Result<(), Refusal> {
        if self.absent != Absent::Never && forced.storage == SEXPTYPE::NILSXP {
            return Ok(());
        }
        // A classed `NA` is asked for before each test: the class's methods
        // run as often, and in the order, that two R checks would run them.
        let plain_na = || {
            self.absent == Absent::NullOrPlainNa
                && forced.storage == SEXPTYPE::LGLSXP
                // SAFETY: caller contract.
                && unsafe { forced.length() } == Some(1)
                && if forced.object {
                    // SAFETY: caller contract.
                    unsafe { forced.is_true(c"is.na") }
                } else {
                    crate::RLogical::from_i32(forced.value.logical_elt(0)).is_na()
                }
        };
        if !plain_na() {
            // SAFETY: caller contract.
            unsafe { self.storage.test(forced) }?;
        }
        if self.scalar && !plain_na() {
            // SAFETY: caller contract.
            let length = unsafe { forced.length() };
            if length != Some(1) {
                return Err(Refusal::Length(length));
            }
        }
        Ok(())
    }
}

impl Forced {
    /// The value `formal` has in `frame`.
    ///
    /// # Safety
    ///
    /// R's main thread.
    #[inline]
    unsafe fn new(value: SEXP, formal: SEXP, frame: SEXP) -> Self {
        // SAFETY: caller contract.
        unsafe {
            Forced {
                value,
                storage: sys::TYPEOF_unchecked(value),
                object: sys::Rf_isObject_unchecked(value) != Rboolean::FALSE,
                formal,
                frame,
            }
        }
    }

    /// `length(<formal>)`: a plain value's own length, an object's by its
    /// class's method. `None` when a method gave anything but one integer
    /// (R's `length()` turns a whole double into one).
    ///
    /// # Safety
    ///
    /// As [`base_call`].
    #[inline]
    unsafe fn length(&self) -> Option<R_xlen_t> {
        if !self.object {
            // SAFETY: caller contract.
            return Some(unsafe { self.value.xlength_unchecked() });
        }
        // SAFETY: caller contract.
        unsafe {
            base_call(c"length", self.formal, self.frame, |answer| {
                (answer.type_of() == SEXPTYPE::INTSXP && answer.xlength() == 1)
                    .then(|| answer.integer_elt(0))
                    .filter(|length| !length.is_na())
                    .and_then(|length| R_xlen_t::try_from(length).ok())
            })
        }
    }

    /// Whether base R's `function(<formal>)` is a single `TRUE`.
    ///
    /// # Safety
    ///
    /// As [`base_call`].
    unsafe fn is_true(&self, function: &CStr) -> bool {
        // SAFETY: caller contract.
        unsafe {
            base_call(function, self.formal, self.frame, |answer| {
                answer.type_of() == SEXPTYPE::LGLSXP
                    && answer.xlength() == 1
                    && answer.logical_elt(0) == 1
            })
        }
    }
}

/// What `read` makes of base R's `function(<formal>)`, evaluated in `frame`:
/// the class's method is found from the package's code, as a call written in
/// the R wrapper would find it, and no binding named like the function takes
/// its place. The answer is protected while `read` runs, since a method can
/// return an ALTREP vector, whose own methods may allocate.
///
/// # Safety
///
/// R's main thread, with `formal` bound in `frame`. A method runs any R code
/// and can leave by an R jump over the caller's Rust frames, which must hold
/// nothing to drop and every value they still need protected.
#[cold]
unsafe fn base_call<T: Copy>(
    function: &CStr,
    formal: SEXP,
    frame: SEXP,
    read: impl FnOnce(SEXP) -> T,
) -> T {
    use sys::{R_BaseEnv, Rf_eval, Rf_install, Rf_lang2, Rf_protect, Rf_unprotect};

    // SAFETY: caller contract. The function is base's own, which R keeps.
    unsafe {
        let function = Rf_eval(Rf_install(function.as_ptr()), R_BaseEnv);
        let call = Rf_protect(Rf_lang2(function, formal));
        let answer = read(Rf_protect(Rf_eval(call, frame)));
        Rf_unprotect(2);
        answer
    }
}

/// The condition for a refused `value` of `formal`: what the argument's
/// conversion would have given (`error_value::conversion_condition_value`).
/// It holds Rust strings while it allocates in R, so it is built behind an
/// unwind boundary of its own. Only a refusal gets here.
#[cold]
fn refused(refusal: Refusal, check: &ArgCheck, formal: &Formal, value: SEXP, frame: SEXP) -> SEXP {
    use crate::condition::ConversionErrBuiltin;
    use crate::from_r::{SexpError, SexpTypeError};

    crate::unwind_protect::with_r_unwind_protect(
        || {
            let error = match refusal {
                Refusal::Storage => SexpTypeError {
                    // Only a list's refusal names what was expected: a
                    // pairlist gets the way to convert it.
                    expected: if check.storage == Storage::List {
                        SEXPTYPE::VECSXP
                    } else {
                        SEXPTYPE::NILSXP
                    },
                    actual: value.type_of(),
                }
                .into(),
                Refusal::Factor => SexpError::InvalidValue("got a factor".to_string()),
                Refusal::Class => SexpError::object_of_class(value),
                Refusal::Length(Some(length)) => {
                    SexpError::InvalidValue(format!("got length {length}"))
                }
                Refusal::Length(None) => SexpError::InvalidValue("got length NA".to_string()),
            };
            // SAFETY: R's main thread, inside the unwind boundary.
            unsafe {
                crate::error_value::conversion_condition_value(
                    check.prefix,
                    &formal.name.to_string_lossy(),
                    Some(check.rust_type),
                    crate::registry::conversion_error_class(),
                    error.__mx_conversion_parts(true),
                    None,
                    Some(frame),
                )
            }
        },
        Some(frame),
    )
}

// endregion

/// One formal of a generated wrapper: its name, its symbol once the formal
/// was first read, and what its value must be, when its type says. Generated
/// code declares one per parameter and passes them to [`__mx_call`]; user
/// code has no reason to.
#[doc(hidden)]
pub struct Formal {
    /// The R formal, as the wrapper spells it.
    name: &'static CStr,
    /// Its symbol, interned on first use. R never collects a symbol.
    symbol: OnceLock<SEXP>,
    /// The check of its value, unless the R wrapper made it already or the
    /// type is one only its conversion knows.
    check: Option<ArgCheck>,
}

impl Formal {
    /// The formal named `name`, whose value is not checked here.
    #[doc(hidden)]
    pub const fn new(name: &'static CStr) -> Self {
        Formal {
            name,
            symbol: OnceLock::new(),
            check: None,
        }
    }

    /// The formal named `name`, whose value must pass `check`.
    #[doc(hidden)]
    pub const fn checked(name: &'static CStr, check: ArgCheck) -> Self {
        Formal {
            name,
            symbol: OnceLock::new(),
            check: Some(check),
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

/// The body of a frame entry: force `formals` in `frame`, in order, checking
/// each value before the next formal is forced, hand the values to `routine`
/// (the function's C wrapper, called with the frame as its call), and return
/// its value, or raise it when it is a tagged condition value. See
/// [Forcing](self#forcing), [Checking](self#checking) and
/// [Conditions](self#conditions).
///
/// `routine` is `Copy`, so it owns nothing with a destructor: an R exit from
/// an argument or from a class's method, and the raise at the end, jump over
/// this frame.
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
    let mut values = [SEXP::nil(); N];
    for (value, formal) in values.iter_mut().zip(formals) {
        // SAFETY: main thread (caller contract, so the unchecked variants
        // do); a symbol needs no root and R keeps the frame for the call.
        // Nothing here has a destructor, so an exit from the argument's code
        // may jump from this evaluation. The value is protected before the
        // next formal's code can run.
        let symbol = unsafe { formal.symbol() };
        *value = unsafe { sys::Rf_protect_unchecked(sys::Rf_eval_unchecked(symbol, frame)) };
        // SAFETY: as above. The check of an object can run its class's
        // methods; every value forced so far is protected, and a refusal
        // owns nothing.
        if let Some(check) = &formal.check
            && let Err(refusal) = unsafe { check.test(Forced::new(*value, symbol, frame)) }
        {
            // The raise jumps out, and R then drops the protects made here.
            return unsafe { raise(refused(refusal, check, formal, *value, frame), frame) };
        }
    }
    let value = routine(values);
    for _ in 0..N {
        // SAFETY: main thread; one entry per formal protected above, and
        // the C wrapper left the protect stack as it found it.
        unsafe { sys::Rf_unprotect_unchecked(1) };
    }
    // The test of an ordinary result stays here, on every call's path.
    if !crate::error_value::is_condition_candidate(value) {
        return value;
    }
    // SAFETY: the frame is live and no caller holds anything to drop.
    unsafe { finish_candidate(value, frame) }
}

/// The rest of the return for a possible tagged condition, shared by every
/// instantiation of [`__mx_call`]: read the marker with the value protected.
///
/// # Safety
///
/// As for [`__mx_call`]. The result may be unrooted, so nothing may allocate
/// before the candidate is protected. A lazy marker or a raise can jump out.
#[cold]
#[inline(never)]
unsafe fn finish_candidate(value: SEXP, frame: SEXP) -> SEXP {
    // SAFETY: main thread. A lazy marker can allocate or jump. As with the
    // formals, use the R stack directly so a jump skips no destructor.
    unsafe { sys::Rf_protect_unchecked(value) };
    let marked = crate::error_value::has_condition_marker(value);
    unsafe { sys::Rf_unprotect_unchecked(1) };
    if !marked {
        return value;
    }
    // SAFETY: caller contract: nothing to drop here or in the caller.
    unsafe { raise(value, frame) }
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
