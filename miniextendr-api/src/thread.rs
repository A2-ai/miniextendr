//! R's main thread and stack sizing for pure Rust worker threads.
//!
//! # R's main thread
//!
//! R's C API may only be called on R's main thread: the thread that loaded the
//! package and ran [`miniextendr_runtime_init`] from `R_init_<pkg>`. Every
//! generated `.Call` entry point, ALTREP callback and connection callback runs
//! there.
//!
//! - [`is_r_main_thread`] — whether the current execution context can call R.
//! - [`with_r_thread`] — run a closure that calls R, after checking that this
//!   is R's main thread. The checked FFI bindings in [`crate::sys`] go through
//!   it, so an R call from a Rayon or `std::thread` thread panics with a clear
//!   message instead of reaching R.
//!
//! Inside a [`with_r_thread`] body the check has been made: the
//! `*_unchecked` variants in [`crate::sys`] are fine there (the lint
//! **MXL301** recognises the body, alongside ALTREP callbacks and
//! [`crate::unwind_protect::with_r_unwind_protect`] bodies).
//!
//! Threads the package spawns stay pure Rust: compute there, then hand the
//! results to R on the main thread (see `rayon_bridge` for the pattern).
//!
use std::cell::{Cell, OnceCell};
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::thread::LocalKey;

// region: R's main thread

/// Completed by the first [`miniextendr_runtime_init`].
static RUNTIME_INIT: Once = Once::new();

thread_local! {
    /// Set on the thread of the first [`miniextendr_runtime_init`]. Every
    /// checked R call reads it, so it is a flag and not a comparison with
    /// `std::thread::current().id()`, which clones and drops an `Arc`.
    static IS_R_MAIN_THREAD: Cell<bool> = const { Cell::new(false) };
}

// Tokio catches panics at task boundaries. An R unwind must reach the
// original .Call wrapper, even on a single-threaded executor. The future
// passed directly to Runtime::block_on runs outside any spawned task.
#[inline]
fn in_tokio_task() -> bool {
    #[cfg(any(feature = "tokio", feature = "datafusion"))]
    {
        tokio::task::try_id().is_some()
    }
    #[cfg(not(any(feature = "tokio", feature = "datafusion")))]
    {
        false
    }
}

/// Check whether this execution context can call R on its main thread.
///
/// Returns `false` before runtime initialization, on other threads and, with
/// the `tokio` or `datafusion` feature, inside spawned Tokio tasks. A task
/// can run on the same OS thread as its caller and still be unable to call R.
#[inline(always)]
pub fn is_r_main_thread() -> bool {
    IS_R_MAIN_THREAD.get() && !in_tokio_task()
}

/// Run a closure that calls R's C API, after checking that this is R's main
/// thread.
///
/// On R's main thread, runs `f` and returns its value. R's C API may not be
/// called from any other thread, so this has nowhere to send the closure:
/// called from a Rayon or `std::thread` thread it panics instead. Inside
/// the closure the `*_unchecked` FFI variants are fine (lint **MXL301**).
///
/// # Panics
///
/// - If `miniextendr_runtime_init()` hasn't been called yet
/// - If called from a thread other than R's main thread or a spawned Tokio task
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::with_r_thread;
///
/// let sexp = with_r_thread(|| unsafe {
///     miniextendr_api::sys::Rf_ScalarInteger_unchecked(1)
/// });
/// ```
#[inline]
pub fn with_r_thread<F, R>(f: F) -> R
where
    F: FnOnce() -> R,
{
    if !is_r_main_thread() {
        refuse_r_call();
    }
    f()
}

#[cold]
fn refuse_r_call() -> ! {
    if !RUNTIME_INIT.is_completed() {
        panic!(
            "miniextendr_runtime_init() must be called before using R FFI APIs.\n\
             \n\
             This is typically done in R_init_<pkgname>() via:\n\
             \n\
             void R_init_pkgname(DllInfo *dll) {{\n\
             miniextendr_runtime_init();\n\
             R_registerRoutines(dll, NULL, CallEntries, NULL, NULL);\n\
             }}\n\
             \n\
             If you're embedding R in Rust, call miniextendr_runtime_init() from the main thread \
             before any R API calls."
        );
    }
    if in_tokio_task() {
        panic!(
            "R's C API cannot be called from a spawned Tokio task. \
             Return Rust data to the calling future and call R there."
        );
    }
    panic!(
        "R's C API was called from a thread other than R's main thread.\n\
         \n\
         R API calls can only happen on R's main thread. Keep code on other \
         threads (Rayon, std::thread) pure Rust: collect its results and convert \
         them to R objects after the parallel section returns."
    );
}

/// Convert a joined worker's panic into an error for a `#[miniextendr]` return.
/// Accepts the result of joining either an ordinary or a scoped Rust thread.
///
/// ```
/// use miniextendr_api::thread::join_result;
///
/// assert_eq!(join_result(std::thread::spawn(|| 42).join()), Ok(42));
/// assert_eq!(
///     std::thread::scope(|s| join_result(s.spawn(|| panic!("worker failed")).join())),
///     Err::<(), _>("worker failed".to_owned()),
/// );
/// ```
pub fn join_result<T>(result: std::thread::Result<T>) -> Result<T, String> {
    result.map_err(|payload| crate::unwind_protect::panic_payload_to_string(&*payload).into_owned())
}

/// Skip polling a worker channel on every guarded callback (one per byte
/// in a connection's `fgetc`). Only the channel's owner may clear the flag.
pub(crate) struct WorkerNotification(AtomicBool);

impl WorkerNotification {
    pub(crate) const fn new() -> Self {
        Self(AtomicBool::new(false))
    }

    /// Publish after the send or its overflow handling. A read-modify-write
    /// keeps concurrent senders in one release sequence, so acquiring the
    /// last notification also covers the earlier senders.
    pub(crate) fn notify(&self) {
        self.0.swap(true, Ordering::Release);
    }

    /// Clear before draining so a racing sender always leaves another
    /// notification, even if this drain already took its entry. Drain at
    /// least one full channel capacity (or until empty) and any overflow.
    pub(crate) fn drain<T>(
        &self,
        receiver: &'static LocalKey<OnceCell<Receiver<T>>>,
        drain: impl FnOnce(&Receiver<T>),
    ) {
        if !self.0.load(Ordering::Relaxed) {
            return;
        }
        receiver.with(|cell| {
            if let Some(rx) = cell.get()
                && self.0.swap(false, Ordering::Acquire)
            {
                drain(rx);
            }
        });
    }
}

/// Initialize the miniextendr runtime: record the calling thread as R's main
/// thread, and open there the channels that bring it the deferred conditions
/// queued on other threads and the preserved objects released there.
///
/// Must be called from R's main thread, typically from `R_init_<pkgname>`.
/// Idempotent: later calls keep the first thread.
#[doc(hidden)]
#[cfg_attr(not(target_arch = "wasm32"), unsafe(no_mangle))]
pub extern "C-unwind" fn miniextendr_runtime_init() {
    RUNTIME_INIT.call_once(|| IS_R_MAIN_THREAD.set(true));
    crate::deferred_condition::open_channel();
    crate::unwind_protect::open_release_channel();
}

/// Drain pending roots, forget unloaded ALTREP classes and remove the panic hook.
///
/// Called by the generated `R_unload_<pkg>` if R resolves it during removal.
/// Package initialization also resets the classes independently. Idempotent.
#[doc(hidden)]
#[cfg_attr(not(target_arch = "wasm32"), unsafe(no_mangle))]
pub extern "C-unwind" fn miniextendr_runtime_shutdown() {
    #[cfg(feature = "connections")]
    crate::connection::close_pending();
    crate::unwind_protect::release_pending_roots();
    crate::altrep::clear_class_caches();
    crate::set_altrep_dll_info(std::ptr::null_mut());
    crate::backtrace::miniextendr_panic_hook_uninstall();
}
// endregion

// region: Thread stack sizing

/// Default stack size for the legacy R-sized thread builder (8 MiB).
///
/// R doesn't enforce a specific stack size - it uses whatever the OS provides:
/// - **Unix**: Typically 8 MiB from `ulimit -s`
/// - **Windows**: 64 MiB for the main thread (since R 4.2)
///
/// Rust's default thread stack is only 2 MiB. The legacy builder reserves
/// 8 MiB to match common R-hosting configurations; this sizing choice does not
/// make R API access from the spawned thread supported.
pub const DEFAULT_R_STACK_SIZE: usize = 8 * 1024 * 1024;

/// Stack size matching Windows R (64 MiB).
///
/// Use this for a deep pure-Rust workload that needs a reservation comparable
/// to Windows R's main thread. It does not authorize R API calls on the spawned
/// thread. Windows R uses 64 MiB for its main thread since R 4.2.
///
/// # Why larger than [`DEFAULT_R_STACK_SIZE`]
///
/// This is 8x the [`DEFAULT_R_STACK_SIZE`] used on other platforms. Two factors
/// motivate the larger reservation on Windows:
///
/// - Newly spawned Windows threads get a comparatively small *committed* stack by
///   default, and the OS does not grow a thread stack the way `ulimit -s` allows
///   on typical Unix configurations — so the size we ask for up front is closer to
///   the size we actually get.
/// - R's own choice of 64 MiB for its Windows main thread (since R 4.2) provides
///   a conservative reference point for stack-heavy native workloads.
///
/// This is a conservative reservation, not a precise measurement of any single
/// Rust call's stack frame.
#[cfg(windows)]
pub const WINDOWS_R_STACK_SIZE: usize = 64 * 1024 * 1024;

/// Builder for spawning pure-Rust threads with a legacy R-sized stack.
///
/// This builder is always available and configures threads with stack sizes
/// suitable for stack-heavy Rust workloads (8 MiB default, vs Rust's 2 MiB default).
///
/// Convert the result to an R object on R's main thread after joining.
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::thread::RThreadBuilder;
///
/// let handle = RThreadBuilder::new()
///     .stack_size(16 * 1024 * 1024)  // 16 MiB
///     .name("r-worker".to_string())
///     .spawn(expensive_pure_rust_computation)?;
/// ```
pub struct RThreadBuilder {
    stack_size: usize,
    name: Option<String>,
}

impl Default for RThreadBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl RThreadBuilder {
    /// Create a new builder with default settings.
    ///
    /// Default stack size is [`DEFAULT_R_STACK_SIZE`] (8 MiB).
    #[must_use]
    pub fn new() -> Self {
        Self {
            stack_size: DEFAULT_R_STACK_SIZE,
            name: None,
        }
    }

    /// Set the stack size for the thread.
    ///
    /// The default is 8 MiB, matching the legacy R-sized configuration rather
    /// than Rust's typical 2 MiB spawned-thread default.
    #[must_use]
    pub fn stack_size(mut self, size: usize) -> Self {
        self.stack_size = size;
        self
    }

    /// Set the name for the thread (for debugging).
    #[must_use]
    pub fn name(mut self, name: String) -> Self {
        self.name = Some(name);
        self
    }

    /// Spawn the thread with the configured settings.
    pub fn spawn<F, T>(self, f: F) -> std::io::Result<std::thread::JoinHandle<T>>
    where
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        let mut builder = std::thread::Builder::new().stack_size(self.stack_size);

        if let Some(name) = self.name {
            builder = builder.name(name);
        }

        builder.spawn(f)
    }

    /// Spawn and immediately join, returning the result.
    ///
    /// Convenience method for synchronously joining a configured thread.
    ///
    /// # Example
    ///
    /// ```ignore
    /// let result = RThreadBuilder::new().spawn_join(|| 40 + 2).unwrap();
    /// ```
    pub fn spawn_join<F, T>(self, f: F) -> std::thread::Result<T>
    where
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        self.spawn(f)
            .map_err(|e| Box::new(e) as Box<dyn std::any::Any + Send>)?
            .join()
    }
}

// endregion

#[cfg(test)]
mod tests;
