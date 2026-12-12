//! Tagged condition value transport.
//!
//! Rust-origin failures (panics, `Result::Err`, `Option::None`) and user-raised
//! conditions (`error!()`, `warning!()`, `message!()`, `condition!()`) are
//! converted to a tagged SEXP value instead of raising an R error immediately.
//! The generated R wrapper inspects this tagged value and escalates it to a
//! proper R condition past the Rust boundary, with `rust_*` class layering.
//!
//! # Why tagged SEXP instead of `Rf_error`
//!
//! The naive way to surface a Rust error in R is to call `Rf_error`, which
//! `longjmp`s out of the call frame. That works for C — C has no destructors —
//! but in Rust it skips every drop on the stack: open files, `Mutex` guards,
//! `Box::into_raw` round-trips, `RefCell` borrows. Anything
//! holding a resource leaks or corrupts.
//!
//! The framework instead catches every Rust panic (and every `RCondition`
//! `panic_any` payload) at the boundary inside
//! [`crate::unwind_protect::with_r_unwind_protect`], encodes it as the
//! 4-element list described below, and *returns* that SEXP normally. The
//! generated R wrapper then re-raises with `stop(structure(..., class =
//! c("rust_*", ...)))`. Destructors run; `tryCatch` sees the right class.
//!
//! There is one accepted leak: on the R-longjmp branch inside
//! `with_r_unwind_protect` (when an R-origin error is propagated through via
//! `R_ContinueUnwind`), the `RErrorMarker` panic payload — about 8 bytes plus
//! `Box` header — escapes Rust drop ordering. This is the price we pay for
//! routing Rust failures through real R conditions instead of
//! `Rf_error`-via-longjmp, and is exactly why lint MXL300 forbids direct
//! `Rf_error` / `Rf_errorcall` in user code: every `Rf_error` skips Rust
//! destructors unconditionally, not just on the (rare) R-longjmp path.
//!
//! # The three error-emission entry points
//!
//! Authors of `#[miniextendr]` functions reach for one of:
//!
//! 1. **`panic!(msg)`** — escape hatch. Produces `kind = "panic"` and R class
//!    `c("rust_error", "simpleError", "error", "condition")`. Use for true
//!    bugs / impossible states; the caller has nothing to catch by class.
//! 2. **`miniextendr_api::error!("msg")`** — typed condition. Produces `kind
//!    = "error"` and the same `rust_error` class layering. The `class =
//!    "my_class"` form prepends a user class, giving R-side
//!    `c("rust_my_class", "rust_error", "simpleError", "error", "condition")`
//!    — exactly what a caller's `tryCatch(my_class = …)` matches on. The
//!    sibling [`crate::warning!`], [`crate::message!`], [`crate::condition!`]
//!    macros cover the non-error condition kinds.
//! 3. **`Result<_, E>` where `E: std::error::Error`**, often via
//!    [`crate::condition::AsRError`] — value-style propagation through Rust
//!    code. Converts at the boundary using `kind = "result_err"`.
//!    `Option::None` follows the same path with `kind = "none_err"`.
//!
//! # `error_in_r` is the default
//!
//! For every `#[miniextendr]` fn / method, the proc macro emits a wrapper that
//! routes through this tagged-SEXP transport — i.e. `error_in_r = true` is the
//! default. The opt-outs are documented on the macro:
//!
//! - `#[miniextendr(no_error_in_r)]` — bypass the tagged-SEXP path entirely.
//!   Useful for trait-ABI vtable shims and benchmarks; Rust panics become
//!   classic `Rf_error` longjmps. Drops the leak above at the cost of skipping
//!   Rust destructors universally.
//! - `#[miniextendr(unwrap_in_r)]` — `Result<T, E>` returns are unwrapped on
//!   the R side rather than encoded as `kind = "result_err"`. Orthogonal to
//!   the transport: still rides this SEXP path, just changes how `Err` is
//!   stringified.
//!
//! Older comments suggesting `Rf_error` is the user-facing path predate PR
//! #344 and are wrong. The wrapper preambles now consistently use this
//! transport.
//!
//! # Condition value structure (`make_rust_condition_value`)
//!
//! The tagged SEXP is a 5-element named list:
//! - `error`: error message (character scalar)
//! - `kind`: condition kind string — one of the constants in [`kind`]
//! - `class`: optional user-supplied custom class (character scalar or `NULL`)
//! - `call`: the R call SEXP, `NULL` if not available (the R helper then uses
//!   the wrapper's call), `FALSE` for a condition raised without a call
//!   ([`ConditionCall::None`]: the helper signals it with `call = NULL`, like
//!   R's `call. = FALSE`), or the call a condition names
//!   ([`ConditionCall::Given`])
//! - `data`: optional named-list condition-data payload (from the macros'
//!   `data = ...` form), or `NULL`. The R helper splices these named fields
//!   into the condition object so handlers can read `e$<name>`.
//! - class attribute: `"rust_condition_value"`
//! - `__rust_condition__` attribute: `TRUE`
//!
//! # PROTECT discipline (read before editing)
//!
//! [`make_rust_condition_value`] allocates SEXPs that must remain live
//! across subsequent allocations (`SET_VECTOR_ELT` / `SETATTRIB` both
//! trigger old-to-new GC barriers): the list itself, the message scalar
//! STRSXP, the kind scalar STRSXP, the optional class scalar STRSXP, the
//! `FALSE` no-call marker LGLSXP when the condition has no call, the
//! `TRUE` marker LGLSXP, and — when a `data` payload is present — the data
//! VECSXP, its names STRSXP, and each materialised field value. Each is
//! added to a single [`ProtectScope`](crate::ProtectScope) before the next
//! allocation; the scope releases them all together (`UNPROTECT`) when it
//! drops at function exit — on every branch. Field values are
//! materialised one at a time and rooted into the protected data list
//! immediately (same shape as `List::from_pairs`) so an unrooted value SEXP
//! never survives across the next allocation.
//!
//! R-devel runs a more aggressive GC than R-release/oldrel and *will* fire
//! inside the window between two allocations. PR #344 commit `af6b4875`
//! tracked down a `recursive gc invocation` segfault that lit up only on
//! R-devel because the pre-existing 3-element version was lucky-not-safe;
//! adding the class slot crossed the threshold. **If you add another fresh
//! allocation, protect it.** A green R-release CI run is *not* proof of
//! safety here; run `gctorture(TRUE)` on R-devel before merging.

use crate::cached_class::{
    condition_names_sexp, rust_condition_attr_symbol, rust_condition_class_sexp,
};
use crate::condition::{ConditionCall, ConditionParent, ErrParts, PARENT_FIELD, RCondition};
use crate::sexp_types::CE_UTF8;
use crate::sys::{self};
use crate::{IntoR, SEXP, SEXPTYPE, SexpExt};

/// Canonical kind strings for tagged condition values.
///
/// These constants are emitted into the `kind` slot of
/// [`make_rust_condition_value`] and consumed by the R-side
/// `.miniextendr_raise_condition` switch (see
/// `registry::write_r_wrappers_to_file`). Reference these constants
/// from codegen and runtime sites instead of bare string literals so a
/// typo cannot silently change which switch arm fires.
///
/// The constants are kept in lockstep with the generated R helper; if a new
/// kind is added, both the emission site and the R helper need to learn it.
pub mod kind {
    /// Default kind for Rust panics that surface to R via the generic panic
    /// path (no `RCondition` payload). Layered as `rust_error`.
    pub const PANIC: &str = "panic";
    /// `Result<_, E>::Err(...)` formatted via `Debug` (raised when the user
    /// returns an `Err` from a `#[miniextendr]` fn/method).
    pub const RESULT_ERR: &str = "result_err";
    /// `Option<T>::None` reached where a value was required (raised by the
    /// `NoneOnErr` / required-Option return paths).
    pub const NONE_ERR: &str = "none_err";
    /// An argument error: a `TryFromSexp` / coerce / strict-mode conversion
    /// failed at argument unmarshalling, a post-conversion check refused the
    /// value, or a body raised `arg_error!(...)`.
    pub const CONVERSION: &str = "conversion";
    /// User-raised `error!(...)` condition.
    pub const ERROR: &str = "error";
    /// User-raised `warning!(...)` condition.
    pub const WARNING: &str = "warning";
    /// User-raised `message!(...)` condition.
    pub const MESSAGE: &str = "message";
    /// User-raised `condition!(...)` condition.
    pub const CONDITION: &str = "condition";
    /// Fallback kind written by [`super::make_rust_condition_value`] when the
    /// caller's `kind` argument contained an interior NUL and could not be
    /// converted to a `CString`. Should not appear in normal flow; the match
    /// arm in [`crate::condition::RCondition::from_tagged_sexp`] handles it
    /// defensively by degrading to an error (`ConditionKind::Error`).
    pub const OTHER_RUST_ERROR: &str = "other_rust_error";
}

/// Convert a `&str` to a `CString`, falling back to `fallback` on interior NUL bytes.
///
/// Used internally by [`make_rust_condition_value`] to avoid duplicating the
/// `CString::new(s).unwrap_or_else(…)` pattern across every slot.
fn to_cstring_lossy(s: &str, fallback: &str) -> std::ffi::CString {
    std::ffi::CString::new(s).unwrap_or_else(|_| std::ffi::CString::new(fallback).unwrap())
}

/// Build a tagged condition value with no structured `data` payload.
///
/// Thin wrapper over [`make_rust_condition_value_with_data`] with `data =
/// None` and at most one class. Generated code uses it for the unclassed
/// kinds (`Option::None`); classed `Result::Err` values go through
/// [`result_err_condition_value`], argument-conversion failures through
/// [`conversion_condition_value`], a post-conversion `no_na` refusal through
/// [`arg_check_condition_value`], and the user-facing `error!()` /
/// `warning!()` / `message!()` / `condition!()` macros (routed through
/// [`crate::unwind_protect`]) attach their own `data`.
///
/// # Safety
///
/// Must be called from R's main thread in a valid R allocation context — the
/// body performs raw R allocation (`Rf_allocVector`, `SET_VECTOR_ELT`,
/// `SETATTRIB`) which is UB off the main thread. See
/// [`make_rust_condition_value_with_data`] for the full contract.
#[inline]
pub unsafe fn make_rust_condition_value(
    message: &str,
    kind: &str,
    class: Option<&str>,
    call: Option<SEXP>,
) -> SEXP {
    let class: Vec<String> = class.map(|c| vec![c.to_string()]).unwrap_or_default();
    // SAFETY: caller upholds the main-thread + valid-allocation-context contract.
    unsafe {
        make_rust_condition_value_with_data(
            message,
            kind,
            &class,
            call,
            None,
            ConditionCall::Inherit,
            None,
        )
    }
}

/// A required method return was `None`. The ordinary `none_err` message is
/// the fallback for a direct native call. The R condition builder can name
/// the entry as called, including S3 dispatch and S7 shortcuts (#2077).
///
/// # Safety
///
/// The caller must meet [`make_rust_condition_value`]'s allocation contract.
#[doc(hidden)]
pub unsafe fn method_none_condition_value(message: &str, call: SEXP) -> SEXP {
    // SAFETY: the caller provides the R allocation context. Keep the condition
    // rooted while interning the attribute name and installing the marker.
    let value = unsafe {
        crate::gc_protect::OwnedProtect::new(make_rust_condition_value(
            message,
            kind::NONE_ERR,
            None,
            Some(call),
        ))
    };
    let marker = value.get().get_attr(rust_condition_attr_symbol());
    value
        .get()
        .set_attr(SEXP::symbol(".mx_method_none"), marker);
    value.get()
}

/// Build the tagged value for an [`RCondition`](struct@RCondition) payload (`error!()`,
/// `warning!()`, `message!()`, `condition!()`, a queued `defer_*` entry, or a
/// payload reconstructed across a package boundary): its kind, message,
/// classes and data, and `call` unless the payload says
/// [`ConditionCall::None`].
///
/// # Safety
///
/// Same contract as [`make_rust_condition_value_with_data`]: R main thread,
/// valid allocation context.
#[doc(hidden)]
pub unsafe fn rust_condition_value(condition: RCondition, call: Option<SEXP>) -> SEXP {
    let (kind, parts) = condition.into_parts();
    // SAFETY: forwarded from the caller.
    unsafe { condition_parts_value(kind, parts, call) }
}

/// [`make_rust_condition_value_with_data`] over the [`ErrParts`] of a
/// condition.
///
/// # Safety
///
/// Same contract as [`make_rust_condition_value_with_data`].
pub(crate) unsafe fn condition_parts_value(
    kind: &str,
    parts: ErrParts,
    call: Option<SEXP>,
) -> SEXP {
    // SAFETY: forwarded from the caller.
    unsafe {
        let scope = crate::ProtectScope::new();
        // The cause's own tagged value, built first and protected until the
        // data list holds it as `.mx_parent`, where the R helper builds
        // `e$parent` from it. A cause Rust built reports the call this
        // condition captured unless it has its own; R's condition object is
        // the message slot of an otherwise empty tagged value, raised as it
        // is (below). The kept object is released only once that value is
        // protected.
        let parent = parts.parent.map(|parent| match parent {
            ConditionParent::Rust(cause) => scope.protect_raw(rust_condition_value(*cause, call)),
            ConditionParent::R(object) => scope.protect_raw(condition_parts_value(
                kind::ERROR,
                ErrParts {
                    r_condition: Some(object),
                    message: String::new(),
                    class: Vec::new(),
                    data: None,
                    call: ConditionCall::Inherit,
                    parent: None,
                },
                call,
            )),
        });
        let value = scope.protect_raw(make_rust_condition_value_with_data(
            &parts.message,
            kind,
            &parts.class,
            call,
            parts.data,
            parts.call,
            parent,
        ));
        // R's own condition object goes in the message slot, where the R
        // helper raises it as it is. Copying it without the `tryCatch()`
        // frame's call allocates, so the value is protected meanwhile; the
        // handle roots the condition until the value holds it.
        if let Some(cond) = parts.r_condition {
            value.set_vector_elt(
                0,
                crate::expression::without_try_catch_frame_call(cond.sexp()),
            );
        }
        value
    }
}

/// Build the tagged value for a `Result<T, E>::Err` from the parts the
/// generated wrapper probed off `e` (see
/// [`crate::__mx_result_err_parts!`]): `kind = "result_err"`, the error's
/// class vector (empty for the plain `Debug` fallback), its structured
/// fields, and no call when its [`RConditionData::call`](crate::condition::RConditionData::call)
/// is [`ConditionCall::None`] (an [`RError::without_call`](crate::condition::RError::without_call)).
///
/// # Safety
///
/// Same contract as [`make_rust_condition_value_with_data`]: R main thread,
/// valid allocation context. Every generated `Err` arm runs inside the
/// wrapper's `with_r_unwind_protect` closure, which satisfies it.
pub unsafe fn result_err_condition_value(parts: ErrParts, call: Option<SEXP>) -> SEXP {
    // SAFETY: forwarded from the caller.
    unsafe { condition_parts_value(kind::RESULT_ERR, parts, call) }
}

/// Build the tagged value for an argument that failed its Rust-side
/// conversion: `kind = "conversion"`, the parts probed off the error by
/// [`crate::__mx_conversion_err_parts!`] (class, message and data from an
/// [`RConditionData`](crate::condition::RConditionData) impl, the R-worded
/// reason for a built-in conversion error, else the `Display` text), with
/// `prefix` before the message (`'x' must be a single integer`, or
/// `invalid 'x' argument` when the macro has no R-facing expectation for the
/// type), the crate's `conversion_error_class` (`crate_class`, supplied by the
/// package registry) after the error's own
/// classes, the parameter's R name as `e$param` and the Rust type as
/// `e$rust_type`. `arg_message`, when the error words the whole argument
/// error itself ([`crate::__mx_conversion_arg_message!`]: a `match_arg`
/// choice error, in the words of the R-side `match_arg` check, #1767), is
/// the message instead of `<prefix>: <reason>`. See
/// `condition::conversion_err_parts` for how they combine.
///
/// The R-side argument checks raise the same condition from R
/// (`.miniextendr_arg_error`, #1591), so a handler for the crate class, or
/// for `rust_error`, sees every argument error whichever side caught it.
///
/// # Safety
///
/// Same contract as [`make_rust_condition_value_with_data`]: R main thread,
/// valid allocation context. Every generated conversion `Err` arm runs inside
/// the wrapper's `with_r_unwind_protect` closure, which satisfies it.
pub unsafe fn conversion_condition_value(
    prefix: &str,
    param: &str,
    rust_type: Option<&str>,
    crate_class: &[&str],
    parts: ErrParts,
    arg_message: Option<String>,
    call: Option<SEXP>,
) -> SEXP {
    let parts = crate::condition::conversion_err_parts(
        prefix,
        param,
        rust_type,
        crate_class,
        parts,
        arg_message,
    );
    // SAFETY: forwarded from the caller.
    unsafe { condition_parts_value(kind::CONVERSION, parts, call) }
}

/// Build the tagged value for an argument check that failed in Rust after
/// the conversion: `#[miniextendr(no_na)]` on a value its type reads as
/// missing where R's `anyNA()` saw none (the text `"NA"` or a blank string
/// for `AsNumeric*` / `AsInteger*`, a factor `NA` level for `AsCharacter*`,
/// ...), or on an `Either`, which has no R guard, an `NA` the arm taken
/// refuses.
///
/// The condition is the one `no_na`'s R guard raises
/// (`.miniextendr_arg_error`): `kind = "conversion"`, `message` as given,
/// the crate's `conversion_error_class` (`crate_class`) before `rust_error`,
/// and `e$param`. See `condition::arg_check_parts`.
///
/// This is the generated code's form of the argument error: it returns the
/// value from the conversion arm with the classes registered by the package. A function body raises
/// the same condition with the safe [`crate::arg_error!`] instead, whose
/// classes the generated R wrapper fills in (#1740).
///
/// # Safety
///
/// Same contract as [`make_rust_condition_value_with_data`]: R main thread,
/// valid allocation context. The generated check runs right after the
/// argument's conversion, where the conversion `Err` arms run, which
/// satisfies it.
pub unsafe fn arg_check_condition_value(
    message: &str,
    param: &str,
    crate_class: &[&str],
    call: Option<SEXP>,
) -> SEXP {
    let parts = crate::condition::arg_check_parts(message, param, crate_class);
    // SAFETY: forwarded from the caller.
    unsafe { condition_parts_value(kind::CONVERSION, parts, call) }
}

/// Build a tagged condition-value SEXP for transport across the Rust→R boundary.
///
/// Used for all Rust-origin failures and user-facing conditions. The R-side
/// switch in `condition_check_lines` reads `.val$kind` to select the condition
/// type and `.val$class` to prepend optional user classes before the standard
/// `rust_*` layering.
///
/// # Safety
///
/// Must be called from R's main thread in a valid R allocation context
/// (standard R API constraint): the body performs raw R allocation
/// (`Rf_allocVector`, `SET_VECTOR_ELT`, `SETATTRIB`) which is UB off the main
/// thread. In practice every caller reaches this through
/// [`crate::unwind_protect::with_r_unwind_protect`] (or a proc-macro-generated
/// panic handler), both of which run on the main thread.
/// The returned SEXP is unprotected — caller must protect if needed.
///
/// # PROTECT discipline
///
/// Every fresh allocation (msg, kind, optional class, the no-call marker,
/// true-marker, and — when present — the `data` VECSXP, its names, and each
/// field value) is added to a
/// single [`ProtectScope`](crate::ProtectScope) before the next allocation
/// that might trigger a GC barrier. The scope releases them all together
/// (`UNPROTECT`) when it drops at function exit, on every branch — the RAII
/// equivalent of the former hand-counted `prot` / `Rf_unprotect(prot)` ladder.
/// This discipline was established by PR #344 commit `af6b4875` to fix a
/// `recursive gc invocation` segfault on R-devel.
///
/// # Arguments
///
/// * `message` - Human-readable condition message
/// * `kind` - Condition kind — one of the constants in [`kind`].
/// * `class` - User-supplied classes to prepend to the layered vector, most
///   specific first (`c(<class…>, "rust_error", …)`); empty for none.
/// * `call` - Optional R call SEXP for error context. When `None`, uses `R_NilValue`.
/// * `data` - Optional named condition-data payload (from the macros' `data =
///   ...` form). When `Some`, each `(name, value)` becomes a named element of a
///   list stored in slot `[4]`; the R helper splices these into the condition
///   object so handlers can read `e$<name>`. When `None`, slot `[4]` is `NULL`.
/// * `call_choice` - [`ConditionCall::None`] writes the "no call" marker,
///   `FALSE`, into slot `[3]` instead of `call`: the R helper then signals the
///   condition with `call = NULL` rather than falling back to the wrapper's
///   call. [`ConditionCall::Given`] writes its call, built here (`call` when
///   R can't build it). [`RCondition::from_tagged_sexp`] reads either choice
///   back across a package boundary.
/// * `parent` - The tagged value of the condition's cause, already protected
///   by the caller, added after the `data` fields as `.mx_parent`; the R
///   helper builds `e$parent` from it.
pub unsafe fn make_rust_condition_value_with_data(
    message: &str,
    kind: &str,
    class: &[String],
    call: Option<SEXP>,
    data: Option<crate::condition::ConditionData>,
    call_choice: ConditionCall,
    parent: Option<SEXP>,
) -> SEXP {
    unsafe {
        // PROTECT discipline: every fresh allocation that's live across another
        // allocation must be protected. SET_VECTOR_ELT and SETATTRIB can both
        // trigger old-to-new GC barriers; R-devel's GC fires more aggressively
        // here than R-release/oldrel, so unprotected intermediates corrupt the
        // heap on R-devel even when R 4.5/4.4 happen to survive (PR #344 fix).
        // A single ProtectScope roots every intermediate; it releases them all
        // when it drops at function exit.
        let scope = crate::ProtectScope::new();
        let list = scope.protect_raw(sys::Rf_allocVector(SEXPTYPE::VECSXP, 5));

        // Element 0: error message
        let msg_cstr = to_cstring_lossy(message, "<invalid error message>");
        let msg_charsxp = sys::Rf_mkCharCE(msg_cstr.as_ptr(), CE_UTF8);
        let msg_sexp = scope.protect_raw(SEXP::scalar_string(msg_charsxp));
        list.set_vector_elt(0, msg_sexp);

        // Element 1: kind string
        let kind_cstr = to_cstring_lossy(kind, kind::OTHER_RUST_ERROR);
        let kind_charsxp = sys::Rf_mkCharCE(kind_cstr.as_ptr(), CE_UTF8);
        let kind_sexp = scope.protect_raw(SEXP::scalar_string(kind_charsxp));
        list.set_vector_elt(1, kind_sexp);

        // Element 2: optional custom class vector (NULL when empty). The STRSXP
        // is protected before its CHARSXPs are allocated; the R helper splices
        // it with `c(.class, "rust_error", ...)`, so any length works.
        let class_sexp = if class.is_empty() {
            SEXP::nil()
        } else {
            let n: isize = class
                .len()
                .try_into()
                .expect("condition class count exceeds isize::MAX");
            let class_vec = scope.protect_raw(sys::Rf_allocVector(SEXPTYPE::STRSXP, n));
            for (i, class_name) in class.iter().enumerate() {
                let idx: isize = i.try_into().expect("index exceeds isize::MAX");
                let class_cstr = to_cstring_lossy(class_name, "rust_condition");
                let class_charsxp = sys::Rf_mkCharCE(class_cstr.as_ptr(), CE_UTF8);
                class_vec.set_string_elt(idx, class_charsxp);
            }
            class_vec
        };
        list.set_vector_elt(2, class_sexp);

        // Element 3: the call. A caller-owned SEXP (already protected) or
        // R_NilValue; for a call-less condition the "no call" marker, a fresh
        // FALSE LGLSXP; for a given call the call built here. Both fresh ones
        // are protected until the list roots them. A given call R can't build
        // would raise an R error while building it, so it falls back to the
        // captured call.
        let captured = call.unwrap_or_default();
        let call_sexp = match call_choice {
            ConditionCall::Inherit => captured,
            ConditionCall::None => scope.protect_raw(SEXP::scalar_logical(false)),
            ConditionCall::Given(given) => match given.unbuildable() {
                None => scope.protect_raw((*given).build()),
                Some(_) => captured,
            },
        };
        list.set_vector_elt(3, call_sexp);

        // Element 4: optional named-list condition data (NULL when absent).
        //
        // PROTECT discipline: we build a fresh VECSXP `data_list` plus a STRSXP
        // `data_names`, and each field's materialised SEXP. Every one of these
        // is live across subsequent allocations, so each is protected before
        // the next alloc:
        //   - data_list protected before any field materialisation,
        //   - data_names protected before per-field CHARSXP allocations,
        //   - each field value materialised then immediately stored into the
        //     protected data_list (so it is rooted by the list before the next
        //     field allocates — same shape as `List::from_pairs`).
        // The cause's tagged value, when there is one, is the last field.
        let data_sexp = if data.is_some() || parent.is_some() {
            let fields = data.unwrap_or_default();
            let n: isize = (fields.len() + usize::from(parent.is_some()))
                .try_into()
                .expect("condition data length exceeds isize::MAX");
            let data_list = scope.protect_raw(sys::Rf_allocVector(SEXPTYPE::VECSXP, n));
            let data_names = scope.protect_raw(sys::Rf_allocVector(SEXPTYPE::STRSXP, n));
            if let Some(parent) = parent {
                data_list.set_vector_elt(n - 1, parent);
                data_names.set_string_elt(n - 1, SEXP::charsxp(PARENT_FIELD));
            }
            for (i, (name, value)) in fields.into_iter().enumerate() {
                let idx: isize = i.try_into().expect("index exceeds isize::MAX");
                // Materialise the value and immediately root it in data_list
                // (protected) before the name CHARSXP allocation below.
                let value_sexp = value.into_sexp();
                data_list.set_vector_elt(idx, value_sexp);
                let name_cstr = to_cstring_lossy(&name, "<invalid name>");
                let name_charsxp = sys::Rf_mkCharCE(name_cstr.as_ptr(), CE_UTF8);
                data_names.set_string_elt(idx, name_charsxp);
            }
            data_list.set_names(data_names);
            data_list
        } else {
            SEXP::nil()
        };
        list.set_vector_elt(4, data_sexp);

        // Names / class symbols are cached. The TRUE marker on set_attr is a
        // fresh LGLSXP — protect across the SETATTRIB call.
        list.set_names(condition_names_sexp());
        list.set_class(rust_condition_class_sexp());
        let true_marker = scope.protect_raw(SEXP::scalar_logical(true));
        list.set_attr(rust_condition_attr_symbol(), true_marker);

        list
    }
}
