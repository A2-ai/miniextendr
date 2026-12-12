//! Drive Rust futures on R's main thread with the `tokio` feature.
//!
//! An exported `async fn` waits for its result inside the original `.Call`.
//! R sees the same return conversion and conditions as for a synchronous
//! function. The top-level future may borrow its arguments and need not be
//! `Send`. Keep spawned work pure Rust and await it within the call.
//! Checked R calls panic in spawned tasks, including `spawn_local` on this
//! same thread. Pass owned Rust data back via a join handle or a channel
//! and run R callbacks in the top-level future.

use std::time::Duration;

/// Run a future to completion while checking for R interrupts during waits.
///
/// Generated wrappers call this automatically for `async fn`. A synchronous
/// export can also use it directly. Construct timers and I/O objects inside
/// the async block so the runtime is active when they are created.
///
/// ```no_run
/// use miniextendr_api::{tokio, tokio_bridge};
/// let value = tokio_bridge::block_on(async {
///     tokio::time::sleep(std::time::Duration::from_millis(5)).await;
///     42
/// });
/// assert_eq!(value, 42);
/// ```
///
/// One call owns one current-thread runtime. Returning or unwinding drops
/// its outstanding async tasks. A future must yield for interrupts to run.
/// Started blocking operations, including file I/O, can delay shutdown.
/// Never carry R protect-stack guards across interleaved futures.
///
/// # Panics
///
/// Panics off R's main thread, inside an entered Tokio runtime, or if the
/// runtime cannot start. In a generated wrapper these become R conditions.
pub fn block_on<F: Future>(future: F) -> F::Output {
    crate::with_r_thread(|| {
        assert!(
            tokio::runtime::Handle::try_current().is_err(),
            "cannot enter a nested Tokio runtime from R; use .await inside async code"
        );
        let runtime = super::current_thread_runtime()
            .unwrap_or_else(|err| panic!("cannot start Tokio for R: {err}"));
        runtime.block_on(async {
            let mut future = std::pin::pin!(future);
            // Time out only the borrow. Re-poll the same future after each
            // checkpoint, even if it never registers a wake-up of its own.
            loop {
                if let Ok(value) =
                    tokio::time::timeout(Duration::from_millis(50), future.as_mut()).await
                {
                    return value;
                }
                crate::check_user_interrupt();
            }
        })
    })
}

#[cfg(test)]
mod tests;
