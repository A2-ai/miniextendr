//! Configurable panic hook for miniextendr-based R packages.
//!
//! The hook installed by `std::panic::set_hook` belongs to the Rust runtime
//! linked into this package. The closure lives in the package DLL. Remove it
//! before the loader can unmap the image. Other DLLs can link their own runtime.
//!
//! Package initialization installs the hook. If R resolves `R_unload_<pkg>`,
//! it removes the hook through `thread::miniextendr_runtime_shutdown`. Both
//! calls are idempotent. R can skip the unload hook with strict symbol lookup.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};

/// Tracks installation in this DLL image, including a reload that reuses it.
static INSTALLED: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// Source location of the most recent panic on *this* thread, captured by
    /// the panic hook. `Location` borrows the `PanicHookInfo`, so we snapshot an
    /// owned `(file, line)`.
    ///
    /// Per-thread because the hook fires on the panicking thread: a panic on a
    /// spawned thread records there; a main-thread panic records here on main.
    /// [`take_last_panic_location`] reads-and-clears so a stale location can never
    /// leak onto a later, location-less message on the same (reused) thread.
    static LAST_PANIC_LOCATION: Cell<Option<(String, u32)>> = const { Cell::new(None) };
}

/// Record a panic's source location into the current thread's take-once slot.
///
/// Called unconditionally from the hook (before the `MINIEXTENDR_BACKTRACE`
/// env check) so the location is available to the panic-stringification sites
/// regardless of whether the stderr traceback is enabled.
fn record_panic_location(info: &std::panic::PanicHookInfo<'_>) {
    let loc = info.location().map(|l| (l.file().to_string(), l.line()));
    LAST_PANIC_LOCATION.with(|cell| cell.set(loc));
}

/// Take (read + clear) the last panic location recorded on the current thread.
///
/// Returns `None` when no panic hook fired on this thread since the last take
/// (e.g. the hook was never installed, as in some unit tests / the engine).
/// Clearing on read means a location from a panic that was caught-and-diverted
/// (e.g. the internal `RErrorMarker` on the R-longjmp path) never bleeds onto an
/// unrelated later message.
pub(crate) fn take_last_panic_location() -> Option<(String, u32)> {
    LAST_PANIC_LOCATION.with(|cell| cell.take())
}

/// Register the miniextendr panic hook.
///
/// If `MINIEXTENDR_BACKTRACE` is truthy (`yes`/`true`/`1`/`on`, per
/// `crate::env_flag::parse_bool`), the hook saved at installation runs
/// (normally the standard stderr report); otherwise the hook swallows the panic output
/// silently so the R error the framework raises is what users see.
/// Unrecognized values default to off.
///
/// Repeated calls leave an installed hook in place. Shutdown clears the flag
/// so a later initialization can install the hook again in the same image.
#[cfg_attr(not(target_arch = "wasm32"), unsafe(no_mangle))]
pub extern "C-unwind" fn miniextendr_panic_hook() {
    if INSTALLED
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }

    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |x| {
        // Capture the panic location for the R-facing message BEFORE the env
        // check, so `(at file:line)` is surfaced whether or not the stderr
        // traceback is enabled.
        record_panic_location(x);
        let show_traceback = std::env::var("MINIEXTENDR_BACKTRACE")
            .ok()
            .and_then(|v| crate::env_flag::parse_bool(&v))
            .unwrap_or(false);
        if show_traceback {
            default_hook(x)
        }
    }));
}

/// Remove the miniextendr panic hook and revert to Rust's default.
///
/// Called from `miniextendr_runtime_shutdown` in `R_unload_<pkg>`, while the
/// hook's closure and its destructor are still mapped. Idempotent.
pub(crate) fn miniextendr_panic_hook_uninstall() {
    if !INSTALLED.swap(false, Ordering::AcqRel) {
        return;
    }
    // Reset this runtime's hook slot to the Rust default and drop the
    // current closure, including the previous hook it captured.
    let _our_hook = std::panic::take_hook();
}
