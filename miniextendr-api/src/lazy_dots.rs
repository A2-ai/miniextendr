//! The dots left unforced: [`LazyDots`].
//!
//! A `&Dots` parameter receives `list(...)`, which the generated wrapper
//! evaluates before the Rust body runs: every element is forced, and an empty
//! argument (`f(a = )`, `x[1, , , ]`) stops the call with R's "argument is
//! missing, with no default". A parameter typed `LazyDots` is R's `...` too,
//! but the wrapper passes its own frame, `environment()`, in place of
//! `list(...)`, and nothing is evaluated on the way in. The body counts and
//! names the dots, sees which are empty, reads what was written, and forces
//! the elements it wants, each in its own environment.
//!
//! ```ignore
//! use miniextendr_api::{LazyDots, SEXP, miniextendr};
//!
//! /// `subset()` for whole rows only: anything in `...` is refused before it
//! /// is evaluated, so `subset(x, TRUE, select = ID)` reports `select`, not
//! /// "object 'ID' not found".
//! #[miniextendr(s3(generic = "subset", class = "my_tbl"))]
//! pub fn my_tbl_subset(x: SEXP, subset: SEXP, rest: LazyDots) -> Result<SEXP, String> {
//!     if !rest.is_empty() {
//!         let names: Vec<_> = rest.iter().map(|dot| dot.name().unwrap_or("")).collect();
//!         return Err(format!("unsupported arguments: {}", names.join(", ")));
//!     }
//!     // ...
//! #   Ok(x)
//! }
//! ```
//!
//! | method | R equivalent | forces |
//! |---|---|---|
//! | [`len`](LazyDots::len) / [`is_empty`](LazyDots::is_empty) | `...length()` | nothing |
//! | [`names`](LazyDots::names) | `...names()` | nothing |
//! | [`get(name)`](LazyDots::get) | the element `list(...)[[name]]` picks: the first named exactly `name` | nothing |
//! | [`iter()`](LazyDots::iter) / `for dot in &rest` | each element in order, as a [`LazyDot`] | nothing |
//! | [`is_missing_arg(i)`](LazyDots::is_missing_arg) | element `i` of `substitute(list(...))` is the empty argument | nothing |
//! | [`expr(i)`](LazyDots::expr) | element `i` of `substitute(list(...))` | nothing |
//! | `state(i)`, R >= 4.6 only | `R_GetDotType()`, and the environment of an unforced promise | nothing |
//! | [`force(i)`](LazyDots::force) | `..k` (`k = i + 1`) | element `i` |
//! | [`try_force(i)`](LazyDots::try_force) | `..k`, with an R error returned as `Err` | element `i` |
//! | [`forward(call)`](LazyDots::forward) | `f(<args>, ...)`, evaluated in the frame | what `f` forces |
//! | [`try_forward(call)`](LazyDots::try_forward) | the same, with an R error returned as `Err` | what `f` forces |
//! | [`next_method()`](LazyDots::next_method) | `NextMethod()` | what the next method forces |
//! | [`enquos(scope)`](LazyDots::enquos) | `rlang::enquos(...)` | only what `!!` and `!!!` inject |
//! | [`enquos_with(scope, ignore_empty)`](LazyDots::enquos_with) | `rlang::enquos(..., .ignore_empty = )` | only what `!!` and `!!!` inject |
//! | [`list2()`](LazyDots::list2) | `rlang::list2(...)` | every element |
//!
//! Indices are 0-based, as in [`List::get_index`](crate::List::get_index):
//! element `i` is R's `..k` with `k = i + 1`. An index past the end panics
//! before anything is read or forced for it, as slice indexing does.
//!
//! # Elements by name and in order
//!
//! A [`LazyDot`] is one element: the `LazyDots` and an index, with
//! [`index`](LazyDot::index), [`name`](LazyDot::name) and the per-element
//! methods above (`is_missing_arg`, `expr`, `force`, `try_force`), each the
//! `LazyDots` method for its index. [`iter`](LazyDots::iter) (and `for dot in
//! &rest`) gives one per element in order, and [`get`](LazyDots::get) the
//! first element with exactly that name, as `[[` picks it from `list(...)`: no
//! partial matching, `""` matches nothing, and of a repeated name
//! (`f(a = 1, a = 2)`) the first. Neither forces anything.
//!
//! ```ignore
//! use miniextendr_api::{LazyDots, SEXP, miniextendr};
//!
//! /// `format()` for `my_obj`: an unnamed argument is refused before it is
//! /// evaluated, and `width` is forced when given.
//! #[miniextendr(s3(generic = "format", class = "my_obj"))]
//! pub fn my_obj_format(x: SEXP, rest: LazyDots) -> Result<Vec<String>, String> {
//!     if let Some(dot) = rest.iter().find(|dot| dot.name().is_none()) {
//!         return Err(format!("argument ..{} must be named", dot.index() + 1));
//!     }
//!     let width = rest.get("width").map(|dot| dot.force());
//!     // ... format `x` to `width`
//! #   let _ = (x, width);
//! #   Ok(Vec::new())
//! }
//! ```
//!
//! # Forwarded dots
//!
//! Each element keeps the environment it was written in, also when another
//! function passed its own dots on (`g <- function(...) f(x, ...)`):
//! `force(i)` evaluates `..k` in the wrapper's frame, which forces the
//! element's promise in that environment, and `expr(i)` gives what the caller
//! of `g` wrote.
//!
//! # Passing the dots on
//!
//! [`forward`](LazyDots::forward) evaluates an [`RCall`] in the wrapper's
//! frame with `...` added last (or where [`RCall::dots`] put it), so R hands
//! the callee each element as the promise it matched: unevaluated, with the
//! environment it was written in. A data-masking function evaluates them
//! itself, against its own data, as when R code writes `f(x, ...)`:
//!
//! ```ignore
//! use miniextendr_api::{LazyDots, SEXP, expression::RCall, miniextendr};
//!
//! /// `group_by()` on the plain data frame inside the object.
//! #[miniextendr(s3(generic = "group_by", class = "my_results"))]
//! pub fn my_results_group_by(data: SEXP, rest: LazyDots) -> Result<SEXP, String> {
//!     let plain = plain_frame(data); // the data frame inside the object
//!     // `dplyr::group_by(plain, ...)`; dplyr is only suggested.
//!     let group_by = RCall::namespaced("dplyr", "group_by").map_err(|e| e.to_string())?;
//!     Ok(rest.forward(group_by.arg(plain)))
//! }
//! ```
//!
//! [`next_method`](LazyDots::next_method) evaluates `NextMethod()` in the
//! frame. The frame is the S3 method's own, so R finds the dispatch it is in
//! and calls the next method with the method's arguments, the dots passed on
//! unevaluated.
//!
//! # Empty and missing elements
//!
//! [`is_missing_arg(i)`](LazyDots::is_missing_arg) is `true` only for a
//! literally empty slot, the element R stores as the missing argument:
//! `f(a = )`, the fourth position of `x[1, , , ]`. That is what R 4.6's
//! `R_GetDotType()` reports as missing.
//!
//! An element forwarded from a missing argument is not empty: in
//! `g <- function(a) f(1, a)` called as `g()`, element 1 is the promise of
//! `a`, so `is_missing_arg(1)` is `false`. Forcing it raises R's own error,
//! `argument "a" is missing, with no default`, as `list(...)` would.
//!
//! Forcing an empty element raises R's error for it,
//! `argument "..k" is missing, with no default` (class `missingArgError`
//! from R 4.6, `simpleError` before), whose call is the generated function's
//! own call. A body that accepts empty arguments checks `is_missing_arg(i)`
//! before forcing.
//!
//! # Conditions
//!
//! [`force`](LazyDots::force) evaluates through
//! [`eval_with_handlers`](crate::expression::eval_with_handlers): the caller's
//! `withCallingHandlers()` / `suppressWarnings()` see what forcing signals,
//! and an error, or the exit of a `tryCatch()` handler, unwinds through the
//! Rust frames (running their destructors) and carries on in R as the
//! original condition. [`try_force`](LazyDots::try_force) evaluates through
//! [`try_eval_with_handlers`](crate::expression::try_eval_with_handlers):
//! warnings and messages still reach the caller's handlers, and an R error
//! comes back as `Err(`[`REvalError`]`)` for the body to handle. What
//! `len`, `names`, `is_missing_arg` and `expr` call (see [R versions](#r-versions))
//! runs through [`call_unwinding`](crate::unwind_protect::call_unwinding) or
//! `eval_with_handlers` too, never a bare `Rf_eval` or a bare call that can
//! raise an R error over the Rust frames.
//!
//! # R versions
//!
//! Built against R 4.6 or later (`miniextendr-api`'s `r_4_6` cfg), `len`,
//! `names`, `is_missing_arg` and `expr` read the frame's `...` through R's
//! dots C API (`R_DotsLength()`, `R_DotsNames()`, `R_GetDotType()`,
//! `R_DotDelayedExpression()`, `R_DotForcedExpression()`, `R_DotsElt()`).
//! Built against R 4.4 or 4.5, which lack that API, they evaluate
//! `...length()`, `...names()` and `substitute(list(...))` in the frame. The
//! signatures and the answers are the same on both.
//!
//! Only a build against R 4.6 or later has `state(i)` and `DotState`, which
//! report whether an element is empty, a value, an unforced promise (with
//! the environment it will be forced in) or a forced one: R 4.4 and 4.5 have
//! no way to ask, and referencing the API's symbols would stop the package
//! from loading there. Code that calls `state` builds only against R >= 4.6:
//! declare `Depends: R (>= 4.6)`, or gate the code on `#[cfg(r_4_6)]`, this
//! crate's own cfg, which a package's `build.rs` sets for its crate too
//! (`miniextendr_lint::build_script()`).
//!
//! A promise passed on through forwarded dots is a chain of promises; R's
//! API reads the innermost, so `state(i)` reports whether the innermost was
//! forced and gives its environment, and `expr(i)` is its expression, as
//! `substitute(list(...))` gives it.
//!
//! R marks the dots API experimental, so a later R may report a dot type
//! this build doesn't know. Nothing panics then: `is_missing_arg(i)` and
//! `expr(i)` answer for that element through `substitute(list(...))`, as a
//! build against R 4.4 does, and `state(i)` is `DotState::Unrecognized`
//! with R's code. `len` and `names` don't depend on the type.
//!
//! # Caching
//!
//! - **Forced values are not cached in Rust.** R stores a promise's value in
//!   the promise, so forcing an element twice evaluates it once and the
//!   second `force(i)` returns the stored value.
//! - **The count and the names are read once per value.** The first call
//!   that needs them evaluates `...length()` / `...names()` (from R 4.6,
//!   `R_DotsLength()` / `R_DotsNames()`), and the value keeps the result, so
//!   a loop over the elements, or [`get`](LazyDots::get) in one, reads each
//!   once. Before R 4.6 the expressions are too: the first call that needs
//!   them evaluates `substitute(list(...))`, and the value keeps the result,
//!   so a loop over the elements copies the expressions once. From R 4.6,
//!   `is_missing_arg(i)` and `expr(i)` read element `i` from the frame on
//!   each call, copying nothing, except for an element of a dot type this
//!   build doesn't know, which reads the expressions as before R 4.6.
//!
//! # Restrictions
//!
//! - Main thread only: the type is `!Send` and borrows the `.Call()`
//!   argument for the call.
//! - It takes no per-parameter option (`default`, `coerce`, `match_arg`,
//!   `no_na`, ...) and no `dots = typed_list!(..)`, which validates a forced
//!   list. `&LazyDots`, `Option<LazyDots>` and `Missing<LazyDots>` are compile
//!   errors: the parameter is always present, taken by value.
//! - A function takes at most one `...`: `&Dots` or `LazyDots`, not both.
//! - Standalone functions, `s3(...)` functions, and the impl-block methods of
//!   every class system (env, R6, S3, S4, S7, vctrs) accept it. Trait methods
//!   and `extern "C-unwind"` functions do not.
//!
//! # GC
//!
//! The frame is a `.Call()` argument, which R protects for the call, and the
//! dots are its `...` binding: the promises, their expressions and the values
//! they cache stay reachable until the call returns. Whenever the list
//! `substitute(list(...))` gives is read (before R 4.6, or for a dot type a
//! build against R 4.6 doesn't know), it is rooted by the `LazyDots` value
//! (`R_PreserveObject`) and released when it drops. A name is the print name
//! of an argument tag, which R never collects, or, for a tag that needs
//! translation to UTF-8, R's translated copy on its memory stack
//! (`Rf_translateCharUTF8`), which R frees when the `.Call()` returns. Either
//! outlives `'a`, which the `.Call()` argument bounds, and a name is only
//! ever handed out as `&'a str`. A [`LazyDot`] holds no R object of its own.
//!
//! A promise's environment is different: R clears it when it forces the
//! promise, so after `force(i)` nothing in the frame reaches the environment
//! `state(i)` reported. The `LazyDots` value roots every environment `state`
//! hands out until it drops, and a `DotState` borrows the value, so the
//! environment it carries can't outlive that root.

use std::cell::{Cell, OnceCell};
use std::ffi::CStr;
#[cfg(r_4_6)]
use std::ffi::{c_int, c_void};
use std::marker::PhantomData;

use crate::expression::{RCall, REvalError, try_eval_unwinding};
use crate::from_r::charsxp_to_str_or_panic;
use crate::gc_protect::{OwnedProtect, ProtectScope};
use crate::quoted::Quosure;
use crate::sexp_ext::PairListExt;
use crate::unwind_protect::eval_unwinding;
use crate::{BuiltList, Preserved, SEXP, SEXPTYPE, SexpExt};

mod element;
pub use element::{LazyDot, LazyDotsIter};

/// The expressions `substitute(list(...))` gives in the frame, read once:
/// always before R 4.6, and from R 4.6 only for an element of a dot type
/// this build doesn't know.
struct Exprs {
    /// Roots the `list(...)` call until the [`LazyDots`] drops; only held.
    _root: crate::Preserved,
    /// Its arguments, one per element; rooted by `_root`.
    elts: Vec<SEXP>,
}

/// The state of one element of `...`, as [`LazyDots::state`] reads it with
/// R's `R_GetDotType()`. Only in builds against R 4.6 or later (`r_4_6`);
/// see [R versions](self#r-versions).
///
/// A promise passed on through forwarded dots reports the innermost promise
/// of its chain: `Forced` once that one was forced, even by another
/// function, and `Delayed` with its environment otherwise.
///
/// `Value` and `Delayed` tell how R passed the element, not what the caller
/// wrote: whether a constant such as `f(1)` arrives as a value or as a
/// promise depends on whether R byte-compiled the calling function (see
/// [`Value`](Self::Value)). To learn what the caller wrote, read
/// [`LazyDots::expr`].
///
/// The enum is `#[non_exhaustive]`: R marks its dots API experimental, and a
/// later R may add a state, which this build reports as
/// [`Unrecognized`](Self::Unrecognized) and a later miniextendr may give a
/// variant of its own. A `match` outside this crate needs a `_` arm.
///
/// The lifetime is the borrow of the [`LazyDots`] that read the state, which
/// roots the environment of a `Delayed` element.
#[cfg(r_4_6)]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DotState<'d> {
    /// An empty slot, the missing argument (`f(a = )`, the fourth position of
    /// `x[1, , , ]`): [`LazyDots::is_missing_arg`] is `true`. Forcing it
    /// raises R's missing-argument error.
    Missing,
    /// A value, not a promise: forcing returns it and evaluates nothing.
    ///
    /// A byte-compiled caller passes a constant this way; an interpreted
    /// call passes every argument as a promise ([`Delayed`](Self::Delayed)).
    /// Which one a call gets depends on R's compiler, not on what was
    /// written: a function from an installed package is byte-compiled, and
    /// R's JIT compiles other closures as they run. At R's default JIT level
    /// (3), an uncompiled `w <- function() f(1)` passes `1` as a promise on
    /// its first call and as a value from its second; with the JIT off
    /// (`R_ENABLE_JIT=0`, `compiler::enableJIT(0)`) it passes a promise on
    /// every call. Don't branch on `Value` against `Delayed` to learn what
    /// the caller wrote; read [`LazyDots::expr`].
    Value,
    /// A promise not yet forced: forcing evaluates [`LazyDots::expr`] in
    /// `env`.
    Delayed {
        /// The environment the element will be forced in, where its
        /// expression was written (for a forwarded element, the frame of the
        /// call that first wrote it). Rooted by the [`LazyDots`] value this
        /// borrows, so it stays valid after `force(i)`, which makes R drop
        /// its own reference.
        env: &'d SEXP,
    },
    /// A promise already forced: forcing returns the value R stored in it
    /// and evaluates nothing.
    Forced,
    /// A dot type this build doesn't know, with the code `R_GetDotType()`
    /// returned: a state a later R added. Nothing else is read for it;
    /// [`LazyDots::is_missing_arg`] and [`LazyDots::expr`] still answer for
    /// the element, through the R calls a build against R 4.4 makes.
    Unrecognized(c_int),
}

/// The environments [`LazyDots::state`] handed out (R >= 4.6), allocated on
/// first use with one slot per element.
#[cfg(r_4_6)]
struct Envs {
    /// A list of `len()` with element `i`'s environment in slot `i`: roots
    /// each one until the [`LazyDots`] drops, since forcing an element
    /// clears its promise's environment. Only written.
    root: crate::Preserved,
    /// The same environments, which a [`DotState::Delayed`] borrows. Written
    /// once each: an unforced promise's environment never changes.
    slots: Box<[OnceCell<SEXP>]>,
}

/// R's `R_DotType_t`, the type `R_GetDotType()` reports (R >= 4.6).
#[cfg(r_4_6)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DotType {
    /// `R_DotTypeValue`.
    Value,
    /// `R_DotTypeMissing`.
    Missing,
    /// `R_DotTypeDelayed`.
    Delayed,
    /// `R_DotTypeForced`.
    Forced,
    /// A code this build has no constant for.
    Unrecognized(c_int),
}

#[cfg(r_4_6)]
impl DotType {
    /// The type `R_GetDotType()` returned as `code`. R marks the dots API
    /// experimental, so a later R may return a code this build doesn't
    /// know: that one is `Unrecognized`, and every caller answers for it
    /// without panicking.
    fn from_code(code: c_int) -> Self {
        match code {
            crate::sys::R_DotTypeValue => DotType::Value,
            crate::sys::R_DotTypeMissing => DotType::Missing,
            crate::sys::R_DotTypeDelayed => DotType::Delayed,
            crate::sys::R_DotTypeForced => DotType::Forced,
            other => DotType::Unrecognized(other),
        }
    }
}

/// Which empty arguments [`LazyDots::enquos_with`] drops, rlang's
/// `.ignore_empty`.
///
/// Only an unnamed empty argument is ever dropped: `f(a = )` keeps `a` under
/// each of the three.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum IgnoreEmpty {
    /// The last argument, when it is empty: the trailing comma of `f(a, )`.
    /// The empty argument of `f(a, , b)` is kept. rlang's default.
    #[default]
    Trailing,
    /// None: every empty argument is kept.
    None,
    /// Every unnamed empty argument.
    All,
}

/// R's `...`, passed unforced: the generated wrapper's own frame, whose `...`
/// binding holds the dots as R matched them.
///
/// Take it as a `#[miniextendr]` parameter, at the position of `...`:
/// `fn f(x: SEXP, rest: LazyDots)` becomes `f <- function(x, ...)`, and the
/// wrapper passes `environment()` where a `&Dots` parameter's passes
/// `list(...)`. See the [module docs](self).
///
/// ```ignore
/// use miniextendr_api::{LazyDots, SEXP, miniextendr};
///
/// /// `update()` with a step per named argument; an empty `select = ` runs the
/// /// step without its argument.
/// #[miniextendr(s3(generic = "update", class = "my_obj"))]
/// pub fn my_obj_update(object: SEXP, rest: LazyDots) -> SEXP {
///     for dot in &rest {
///         let arg = if dot.is_missing_arg() { None } else { Some(dot.force()) };
///         // ... run step `dot.name()` with `arg`
/// #       let _ = arg;
///     }
///     object
/// }
/// ```
pub struct LazyDots<'a> {
    /// The generated wrapper's frame (`environment()`).
    env: SEXP,
    /// The number of elements, read once.
    len: Cell<Option<usize>>,
    /// `...names()`, read once. Stored as the `&'static str` that
    /// `charsxp_to_str_or_panic` returns, but not valid for `'static`: a tag
    /// that needs translation to UTF-8 is R's copy on its memory stack, freed
    /// when the `.Call()` returns. Sound only because nothing hands a name out
    /// beyond `&'a str`, and `'a` is bounded by the `.Call()` argument.
    /// Holding no `'a` here keeps `LazyDots` covariant in `'a`.
    names: OnceCell<Vec<Option<&'static str>>>,
    /// `substitute(list(...))`, read once (from R 4.6, only for a dot type
    /// this build doesn't know).
    exprs: OnceCell<Exprs>,
    /// The environments [`state`](Self::state) handed out.
    #[cfg(r_4_6)]
    envs: OnceCell<Envs>,
    /// Borrows the `.Call()` argument that roots the frame.
    _arg: PhantomData<&'a SEXP>,
    /// R objects stay on R's main thread.
    _not_send: PhantomData<*const ()>,
}

impl<'a> LazyDots<'a> {
    /// Read the argument a generated wrapper passed for a `LazyDots`
    /// parameter: its own frame. Generated code calls this; user code has no
    /// reason to.
    ///
    /// # Panics
    ///
    /// When `arg` is not an environment.
    ///
    /// # Safety
    ///
    /// R's main thread; `arg` is the frame of a function with a `...` formal
    /// and stays rooted for `'a`.
    #[doc(hidden)]
    pub unsafe fn __mx_from_wrapper_arg(arg: &'a SEXP) -> Self {
        let env = *arg;
        assert!(
            env.is_environment(),
            "a `LazyDots` argument is passed as `environment()`, got {}",
            env.type_of().type_name(),
        );
        LazyDots {
            env,
            len: Cell::new(None),
            names: OnceCell::new(),
            exprs: OnceCell::new(),
            #[cfg(r_4_6)]
            envs: OnceCell::new(),
            _arg: PhantomData,
            _not_send: PhantomData,
        }
    }

    /// The number of elements in `...` (`...length()`). Empty elements count.
    /// Forces nothing.
    pub fn len(&self) -> usize {
        if let Some(n) = self.len.get() {
            return n;
        }
        #[cfg(r_4_6)]
        let n = usize::try_from(self.query(DotsQuery::Length).1)
            .expect("`R_DotsLength()` is non-negative");
        // SAFETY: a `LazyDots` exists only inside the `#[miniextendr]` call
        // that received it, on R's main thread; the frame is rooted by it.
        #[cfg(not(r_4_6))]
        let n = unsafe {
            let n = OwnedProtect::new(self.call_in_frame(c"...length", None));
            n.get()
                .as_integer()
                .and_then(|n| usize::try_from(n).ok())
                .expect("`...length()` is a non-negative integer")
        };
        self.len.set(Some(n));
        n
    }

    /// Whether `...` holds no elements (`...length() == 0`).
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The name of each element, as written (`...names()`): `None` for an
    /// unnamed one, every entry `None` when nothing is named. A repeated name
    /// is kept (`f(a = 1, a = 2)` gives `a`, `a`). Forces nothing.
    ///
    /// A name is the print name of an argument tag, which R never collects,
    /// or, for a tag that needs translation to UTF-8, R's translated copy,
    /// which lives until the `.Call()` returns: either outlives the `'a`
    /// borrow. The first call (or [`Self::get`], or a [`LazyDot::name`])
    /// reads them; the value keeps them.
    pub fn names(&self) -> Vec<Option<&'a str>> {
        self.cached_names().to_vec()
    }

    /// `...names()` in the frame (from R 4.6, `R_DotsNames()`), read by
    /// [`Self::cached_names`].
    fn read_names(&self) -> Vec<Option<&'static str>> {
        let n = self.len();
        // SAFETY: as in `len`. Each string is a symbol print name (or the
        // empty string), which R never collects, or R's UTF-8 translation of
        // one on its memory stack, freed when the `.Call()` returns. The
        // `'static` is not real: callers hand the names out only as `&'a str`,
        // which the `.Call()` argument bounds.
        unsafe {
            #[cfg(r_4_6)]
            let names = OwnedProtect::new(self.query(DotsQuery::Names).0);
            #[cfg(not(r_4_6))]
            let names = OwnedProtect::new(self.call_in_frame(c"...names", None));
            let names = names.get();
            if names.type_of() != SEXPTYPE::STRSXP {
                return vec![None; n];
            }
            (0..n)
                .map(|i| {
                    let elt = names.string_elt(r_index(i));
                    if elt.is_na_string() {
                        return None;
                    }
                    let name = charsxp_to_str_or_panic(elt);
                    (!name.is_empty()).then_some(name)
                })
                .collect()
        }
    }

    /// Whether element `i` is empty: the slot of `f(a = )` or of the fourth
    /// position of `x[1, , , ]`, which R stores as the missing argument.
    /// Forces nothing.
    ///
    /// Only a literally empty slot counts. An element forwarded from a
    /// missing argument (`g <- function(a) f(1, a)` called as `g()`) is the
    /// promise of `a`, so this is `false`; forcing it raises
    /// `argument "a" is missing, with no default`.
    ///
    /// From R 4.6 this is R's `R_GetDotType()` reporting the missing argument;
    /// before, the first call reads `substitute(list(...))` in the frame and
    /// the value keeps it, so a loop over the elements reads it once. A dot
    /// type a later R added is answered the pre-4.6 way.
    ///
    /// # Panics
    ///
    /// When `i >= self.len()`.
    pub fn is_missing_arg(&self, i: usize) -> bool {
        self.check_index(i);
        #[cfg(r_4_6)]
        match DotType::from_code(self.query(DotsQuery::Type(dot_index(i))).1) {
            DotType::Missing => true,
            DotType::Value | DotType::Delayed | DotType::Forced => false,
            DotType::Unrecognized(_) => self.exprs().elts[i] == SEXP::missing_arg(),
        }
        #[cfg(not(r_4_6))]
        {
            self.exprs().elts[i] == SEXP::missing_arg()
        }
    }

    /// The expression element `i` was written as, as `substitute(list(...))`
    /// gives it: a promise's expression (for a forwarded element, what the
    /// caller of the forwarding function wrote), a constant as it is, and the
    /// empty symbol (`quote(expr = )`) for an empty element. Forces nothing.
    ///
    /// The expression stays valid until the `LazyDots` drops. From R 4.6 it
    /// is read from the frame's `...` binding (R's dots C API), which keeps
    /// it reachable for the call: R keeps a promise's expression when it
    /// forces the promise. Before, the first call reads
    /// `substitute(list(...))` in the frame, which this value roots, and
    /// later calls reuse it; a dot type a later R added is read that way too.
    ///
    /// # Panics
    ///
    /// When `i >= self.len()`.
    pub fn expr(&self, i: usize) -> SEXP {
        self.check_index(i);
        #[cfg(r_4_6)]
        {
            let k = dot_index(i);
            // A value is returned as it is; `R_DotsElt()` evaluates only a
            // promise or the missing argument.
            let query = match DotType::from_code(self.query(DotsQuery::Type(k)).1) {
                DotType::Missing => return SEXP::missing_arg(),
                DotType::Value => DotsQuery::Value(k),
                DotType::Delayed => DotsQuery::DelayedExpression(k),
                DotType::Forced => DotsQuery::ForcedExpression(k),
                DotType::Unrecognized(_) => return self.exprs().elts[i],
            };
            self.query(query).0
        }
        #[cfg(not(r_4_6))]
        {
            self.exprs().elts[i]
        }
    }

    /// The state of element `i`: empty, a value, a promise not yet forced
    /// (with the environment it will be forced in), or a forced promise.
    /// Forces nothing. Only in builds against R 4.6 or later (`r_4_6`), whose
    /// `R_GetDotType()` it reads; see [R versions](self#r-versions).
    ///
    /// ```ignore
    /// use miniextendr_api::{DotState, LazyDots, REnv, SEXP, expression::RCall, miniextendr};
    ///
    /// /// Evaluate the first element against the columns of `data`, then the
    /// /// environment it was written in, as `eval(expr, data, env)` does. The
    /// /// element itself stays unforced.
    /// #[miniextendr]
    /// pub fn eval_first(data: SEXP, rest: LazyDots) -> SEXP {
    ///     let DotState::Delayed { env } = rest.state(0) else {
    ///         panic!("`..1` is not an unforced promise");
    ///     };
    ///     RCall::new("eval")
    ///         .quoted_arg(rest.expr(0))
    ///         .arg(data)
    ///         .arg(*env)
    ///         .eval_with_handlers(REnv::base().as_sexp())
    /// }
    /// ```
    ///
    /// A forwarded element reports the innermost promise of its chain (see
    /// [`DotState`]). The environment of a `Delayed` element is rooted by
    /// this value until it drops (forcing the element makes R drop its own
    /// reference to it), and the returned state borrows this value, so the
    /// `&SEXP` can't outlive the root:
    ///
    /// ```compile_fail,E0515
    /// fn escape<'a>(rest: miniextendr_api::LazyDots<'a>) -> miniextendr_api::DotState<'a> {
    ///     rest.state(0)
    /// }
    /// ```
    ///
    /// Whether a constant is a `Value` or a `Delayed` promise depends on
    /// whether R byte-compiled the calling function (R's JIT included), not
    /// on what the caller wrote; see [`DotState::Value`]. Read
    /// [`expr`](Self::expr) for what was written. A dot type a later R added
    /// is [`DotState::Unrecognized`], never a panic.
    ///
    /// # Panics
    ///
    /// When `i >= self.len()`, before anything is read.
    #[cfg(r_4_6)]
    pub fn state(&self, i: usize) -> DotState<'_> {
        self.check_index(i);
        let k = dot_index(i);
        match DotType::from_code(self.query(DotsQuery::Type(k)).1) {
            DotType::Missing => DotState::Missing,
            DotType::Value => DotState::Value,
            DotType::Forced => DotState::Forced,
            DotType::Unrecognized(code) => DotState::Unrecognized(code),
            DotType::Delayed => {
                let env = self.query(DotsQuery::DelayedEnvironment(k)).0;
                // The unforced promise keeps `env` reachable while the list
                // is allocated; the list keeps it after the promise is forced.
                let envs = self.envs.get_or_init(|| Envs {
                    // SAFETY: as in `len`.
                    root: crate::Preserved::new(unsafe { SEXP::alloc_list(r_index(self.len())) }),
                    slots: (0..self.len()).map(|_| OnceCell::new()).collect(),
                });
                // `SET_VECTOR_ELT` allocates nothing, so `env` needs no root
                // of its own between the two writes.
                let env = envs.slots[i].get_or_init(|| {
                    envs.root.set_vector_elt(r_index(i), env);
                    env
                });
                DotState::Delayed { env }
            }
        }
    }

    /// Force element `i` and return its value, as `..k` (`k = i + 1`) gives it
    /// in the frame: a promise is forced in its own environment, and a
    /// constant comes back as it is.
    ///
    /// Evaluated with
    /// [`eval_with_handlers`](crate::expression::eval_with_handlers): the
    /// caller's handlers see what forcing signals, and an R error unwinds as
    /// the original condition. An empty element raises
    /// `argument "..k" is missing, with no default`; check
    /// [`Self::is_missing_arg`] first to accept one.
    ///
    /// R caches a promise's value, so forcing an element again returns the
    /// stored value without evaluating anything. The value is reachable from
    /// the frame (the promise, or the `...` binding itself) until the call
    /// returns.
    ///
    /// # Panics
    ///
    /// When `i >= self.len()`, before anything is forced.
    pub fn force(&self, i: usize) -> SEXP {
        self.check_index(i);
        // SAFETY: on R's main thread, which `dot_symbol` checks. A symbol is
        // never collected; the frame is the wrapper's own, rooted for `'a` by
        // the `.Call()` argument.
        unsafe { eval_unwinding(dot_symbol(i), self.env) }
    }

    /// [`Self::force`], but an R error raised while forcing comes back as
    /// `Err(`[`REvalError`]`)` instead of unwinding.
    ///
    /// Evaluated with
    /// [`try_eval_with_handlers`](crate::expression::try_eval_with_handlers):
    /// warnings and messages still reach the caller's handlers, and any other
    /// exit (a `tryCatch()` handler's, a restart) unwinds as under
    /// [`Self::force`]. An empty element is an `Err` with R's
    /// `argument "..k" is missing, with no default`.
    ///
    /// # Panics
    ///
    /// When `i >= self.len()`, before anything is forced.
    pub fn try_force(&self, i: usize) -> Result<SEXP, REvalError> {
        self.check_index(i);
        // SAFETY: as in `force`.
        unsafe { try_eval_unwinding(dot_symbol(i), self.env) }
    }

    /// Evaluate `call` in the generated wrapper's frame with the dots passed
    /// on: `f(<args>, ...)`, so the callee gets each element as the promise R
    /// matched, unevaluated, with the environment it was written in.
    /// `...` goes last unless [`RCall::dots`] put it elsewhere. Nothing is
    /// forced here; the callee forces what it reads, or evaluates the
    /// expressions against its own data (a data-masking function).
    ///
    /// Evaluated with
    /// [`eval_with_handlers`](crate::expression::eval_with_handlers), as
    /// `f(x, ...)` in the wrapper would be: the caller's handlers see the
    /// callee's conditions, and an R error unwinds through the Rust frames as
    /// the callee raised it.
    ///
    /// Arguments added with [`RCall::arg_value`] / [`RCall::named_value`] are
    /// values. A symbol or call added with [`RCall::arg`] is evaluated in the
    /// frame, where the wrapper's formals are bound, so pass a language
    /// object with [`RCall::quoted_arg`]. A function named by a symbol
    /// ([`RCall::new`]) is looked up from the frame, as code in the wrapper
    /// would look it up: the package's namespace, its imports, then base and
    /// the search path. Name a function from a package that is only
    /// suggested with [`RCall::namespaced`].
    ///
    /// The value is unprotected.
    pub fn forward(&self, call: RCall) -> SEXP {
        let call = with_dots(call);
        call.eval_with_handlers(self.env)
    }

    /// [`Self::forward`], but an R error raised by the call comes back as
    /// `Err(`[`REvalError`]`)` instead of unwinding.
    ///
    /// Evaluated with
    /// [`try_eval_with_handlers`](crate::expression::try_eval_with_handlers):
    /// warnings and messages still reach the caller's handlers, and any other
    /// exit (a `tryCatch()` handler's, a restart) unwinds as under
    /// [`Self::forward`].
    pub fn try_forward(&self, call: RCall) -> Result<SEXP, REvalError> {
        let call = with_dots(call);
        call.try_eval_with_handlers(self.env)
    }

    /// The dots as quosures, `rlang::enquos(...)`: each expression as the user
    /// wrote it, with its environment and its name. rlang's syntax works
    /// (`!!x`, `!!!xs`, `{{ x }}`, `"{name}" := x`), so there can be more
    /// quosures than [`len()`](Self::len) says. Only what is injected is
    /// evaluated.
    ///
    /// ```ignore
    /// #[miniextendr]
    /// pub fn my_filter(data: SEXP, rest: LazyDots) -> BuiltList {
    ///     let scope = unsafe { ProtectScope::new() };
    ///     rest.enquos(&scope)
    ///         .iter()
    ///         .map(|(_, condition)| condition.eval_tidy(data))
    ///         .collect()
    /// }
    /// ```
    ///
    /// A trailing comma is allowed: an empty last argument is dropped. Choose
    /// otherwise with [`enquos_with`](Self::enquos_with), which also says how
    /// to recognise an empty argument that is kept.
    ///
    /// `scope` protects one list, which holds them all. The package lists
    /// rlang in `Imports`, as for a [`Quosure`] parameter.
    ///
    /// # Panics
    ///
    /// When rlang cannot be loaded.
    pub fn enquos<'s>(&self, scope: &'s ProtectScope) -> Vec<(Option<&'s str>, Quosure<'s>)> {
        self.enquos_with(scope, IgnoreEmpty::Trailing)
    }

    /// [`enquos`](Self::enquos) with a choice of which empty arguments are
    /// dropped, `rlang::enquos(..., .ignore_empty = )`.
    ///
    /// An empty argument that is kept is a quosure whose
    /// [`expr()`](Quosure::expr) is [`SEXP::missing_arg()`], under its name
    /// if it has one. Check for it before evaluating the quosure:
    ///
    /// ```ignore
    /// #[miniextendr]
    /// pub fn my_select(data: SEXP, rest: LazyDots) -> Result<BuiltList, String> {
    ///     let scope = unsafe { ProtectScope::new() };
    ///     let columns = rest.enquos_with(&scope, IgnoreEmpty::None);
    ///     if let Some(i) = columns
    ///         .iter()
    ///         .position(|(_, column)| column.expr() == SEXP::missing_arg())
    ///     {
    ///         return Err(format!("argument {} is empty", i + 1));
    ///     }
    ///     Ok(columns.iter().map(|(_, column)| column.eval_tidy(data)).collect())
    /// }
    /// ```
    ///
    /// # Panics
    ///
    /// When rlang cannot be loaded.
    pub fn enquos_with<'s>(
        &self,
        scope: &'s ProtectScope,
        ignore_empty: IgnoreEmpty,
    ) -> Vec<(Option<&'s str>, Quosure<'s>)> {
        // SAFETY: as in `len`. `scope` roots the quosures and their names.
        unsafe {
            let call = rlang("enquos");
            let call = match ignore_empty {
                // rlang's default.
                IgnoreEmpty::Trailing => call,
                IgnoreEmpty::None => call.named_value(".ignore_empty", "none"),
                IgnoreEmpty::All => call.named_value(".ignore_empty", "all"),
            };
            let quosures = scope.protect_raw(self.forward(call));
            let names = quosures.get_names();
            (0..quosures.xlength())
                .map(|i| {
                    let name = names
                        .is_character()
                        .then(|| charsxp_to_str_or_panic(names.string_elt(i)))
                        .filter(|name| !name.is_empty());
                    (name, Quosure::read(quosures.vector_elt(i)))
                })
                .collect()
        }
    }

    /// The values of the dots, `rlang::list2(...)`: like `list(...)`, with
    /// `!!!xs` for several arguments at once, `"{name}" := x` for a computed
    /// name, and a trailing comma allowed. Forces every element. Any other
    /// empty argument is rlang's error, "Argument 2 can't be empty".
    ///
    /// The package lists rlang in `Imports`.
    ///
    /// # Panics
    ///
    /// When rlang cannot be loaded.
    pub fn list2(&self) -> BuiltList {
        // SAFETY: as in `len`; `list2()` returns a list.
        unsafe { BuiltList::from_root(Preserved::new(self.forward(rlang("list2")))) }
    }

    /// Call the next S3 method: `NextMethod()`, evaluated in the generated
    /// wrapper's frame. The frame is the S3 method's own, so R finds the
    /// dispatch it is in (`.Generic`, `.Class`) and calls the next method
    /// with the method's arguments as R matched them, the dots passed on
    /// unevaluated.
    ///
    /// Only an S3 method has a dispatch to continue: an `s3(...)` function or
    /// an S3 (or vctrs) impl-block method. Anywhere else R raises its own
    /// `NextMethod` error ("generic function not specified"). Conditions
    /// behave as under [`Self::forward`]. The value is unprotected.
    pub fn next_method(&self) -> SEXP {
        // SAFETY: as in `len`.
        unsafe { self.call_in_frame(c"NextMethod", None) }
    }

    /// Panic on an index past the end, as slice indexing does.
    fn check_index(&self, i: usize) {
        let len = self.len();
        assert!(
            i < len,
            "index out of bounds: `...` has {len} element{} but the index is {i}",
            if len == 1 { "" } else { "s" },
        );
    }

    /// The names, read on first use and kept. Valid for `'a` only, despite
    /// the `'static` (see the `names` field): hand them out as `&'a str`.
    fn cached_names(&self) -> &[Option<&'static str>] {
        self.names.get_or_init(|| self.read_names())
    }

    /// `substitute(list(...))` in the frame, read on first use and rooted
    /// until the value drops.
    fn exprs(&self) -> &Exprs {
        self.exprs.get_or_init(|| {
            // SAFETY: as in `len`. The list is rooted until the value drops.
            unsafe {
                let list_call = OwnedProtect::new(crate::sys::Rf_lang2(
                    crate::sys::Rf_install(c"list".as_ptr()),
                    crate::sys::Rf_install(c"...".as_ptr()),
                ));
                let list =
                    crate::Preserved::new(self.call_in_frame(c"substitute", Some(list_call.get())));
                let mut elts = Vec::with_capacity(self.len());
                let mut node = list.cdr();
                while node.type_of() != SEXPTYPE::NILSXP {
                    elts.push(node.car());
                    node = node.cdr();
                }
                debug_assert_eq!(elts.len(), self.len());
                Exprs { _root: list, elts }
            }
        })
    }

    /// Evaluate `fun()` or `fun(arg)` in the frame, `fun` the base function of
    /// that name. The call's head is the function itself, looked up in the
    /// base environment, so no formal or variable named like it can shadow
    /// it; `arg` is passed as written (the functions used here either take no
    /// argument or don't evaluate it).
    ///
    /// # Safety
    ///
    /// R's main thread, inside the `#[miniextendr]` call; `arg` is rooted.
    /// The result is unprotected.
    unsafe fn call_in_frame(&self, fun: &CStr, arg: Option<SEXP>) -> SEXP {
        unsafe {
            // SAFETY: both evaluations get rooted inputs: a symbol, which is
            // never collected, in the base environment; then `call`, held by
            // its guard, in the wrapper's frame, which the `.Call()` argument
            // roots for `'a`.
            // A base binding: base keeps the function for the session.
            let fun = eval_unwinding(crate::sys::Rf_install(fun.as_ptr()), crate::sys::R_BaseEnv);
            let call = OwnedProtect::new(match arg {
                None => crate::sys::Rf_lang1(fun),
                Some(arg) => crate::sys::Rf_lang2(fun, arg),
            });
            eval_unwinding(call.get(), self.env)
        }
    }

    /// Make one call into R's dots C API on the frame, inside
    /// [`call_unwinding`](crate::unwind_protect::call_unwinding): each entry
    /// point raises an R error on a frame or index it refuses, which then
    /// unwinds through the Rust frames as an `RUnwind`, never a longjmp over
    /// them. Returns the SEXP the entry point gives (nil for the ones giving
    /// an `int`), unprotected, and the `int` (0 for the others).
    #[cfg(r_4_6)]
    fn query(&self, query: DotsQuery) -> (SEXP, c_int) {
        struct Call {
            query: DotsQuery,
            frame: SEXP,
            int: c_int,
        }

        unsafe extern "C-unwind" fn run(data: *mut c_void) -> SEXP {
            use crate::sys::{
                R_DotDelayedEnvironment, R_DotDelayedExpression, R_DotForcedExpression, R_DotsElt,
                R_DotsLength, R_DotsNames, R_GetDotType,
            };
            let call = unsafe { &mut *data.cast::<Call>() };
            let frame = call.frame;
            unsafe {
                match call.query {
                    DotsQuery::Length => {
                        call.int = R_DotsLength(frame);
                        SEXP::nil()
                    }
                    DotsQuery::Names => R_DotsNames(frame),
                    DotsQuery::Type(k) => {
                        call.int = R_GetDotType(k, frame);
                        SEXP::nil()
                    }
                    DotsQuery::Value(k) => R_DotsElt(k, frame),
                    DotsQuery::DelayedExpression(k) => R_DotDelayedExpression(k, frame),
                    DotsQuery::DelayedEnvironment(k) => R_DotDelayedEnvironment(k, frame),
                    DotsQuery::ForcedExpression(k) => R_DotForcedExpression(k, frame),
                }
            }
        }

        let mut call = Call {
            query,
            frame: self.env,
            int: 0,
        };
        // SAFETY: as in `len`, inside the `#[miniextendr]` call (a boundary);
        // `run` holds nothing to drop and `call` outlives it. The frame is
        // rooted by the `.Call()` argument.
        let sexp = unsafe { crate::unwind_protect::call_unwinding(run, (&raw mut call).cast()) };
        (sexp, call.int)
    }
}

/// One call into R's dots C API (R >= 4.6), made by [`LazyDots::query`].
/// The index is R's 1-based `k` of `..k`.
#[cfg(r_4_6)]
#[derive(Clone, Copy)]
enum DotsQuery {
    /// `R_DotsLength()`, an `int`.
    Length,
    /// `R_DotsNames()`.
    Names,
    /// `R_GetDotType()`, an `int`.
    Type(c_int),
    /// `R_DotsElt()` of an element `R_GetDotType()` reported a value, which
    /// evaluates nothing.
    Value(c_int),
    /// `R_DotDelayedExpression()`.
    DelayedExpression(c_int),
    /// `R_DotDelayedEnvironment()`.
    DelayedEnvironment(c_int),
    /// `R_DotForcedExpression()`.
    ForcedExpression(c_int),
}

impl std::fmt::Debug for LazyDots<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LazyDots")
            .field("len", &self.len.get())
            .finish_non_exhaustive()
    }
}

/// A call of a function of rlang.
///
/// # Panics
///
/// When rlang cannot be loaded.
///
/// # Safety
///
/// R's main thread.
unsafe fn rlang(function: &str) -> RCall {
    RCall::namespaced("rlang", function)
        .unwrap_or_else(|e| panic!("`LazyDots::{function}()` needs the rlang package: {e}"))
}

/// `call` with `...` added last, unless it already passes the dots.
fn with_dots(call: RCall) -> RCall {
    if call.has_dots() { call } else { call.dots() }
}

/// The symbol `..k` for 0-based element `i` (`k = i + 1`).
///
/// # Safety
///
/// R's main thread. Symbols are never collected.
unsafe fn dot_symbol(i: usize) -> SEXP {
    crate::expression::RSymbol::new(&format!("..{}", i + 1)).as_sexp()
}

/// An R vector index.
fn r_index(i: usize) -> isize {
    isize::try_from(i).expect("an R vector index fits in isize")
}

/// R's dots index `k` of 0-based element `i` (`k = i + 1`).
#[cfg(r_4_6)]
fn dot_index(i: usize) -> c_int {
    i.checked_add(1)
        .and_then(|k| c_int::try_from(k).ok())
        .expect("a `...` index fits in an R int")
}

#[cfg(test)]
mod tests;
