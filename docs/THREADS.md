# Thread Safety in miniextendr

Packages call R on the thread that loaded the package. They can spawn Rust
threads for computation and convert the results to R after joining.

## Non-negotiable rule: R API calls stay on R's main thread

R's API, global state, garbage collector, and error signaling are designed for
the main R thread. Calling the API from an arbitrary `std::thread` or Rayon
worker can corrupt memory or segfault even when calls appear serialized.

Writing R Extensions explicitly requires R API entry points to be called from
the main thread. It also says packages must not change R's stack-check globals
to call stack-checking internals on a secondary thread.

## Stack checking is one failure mode, not a safety boundary

### How R's Stack Checking Works

R tracks three global variables (defined in `Rinterface.h`, all non-API):

```c
uintptr_t R_CStackStart;  // Top of the main thread's stack
uintptr_t R_CStackLimit;  // Stack size limit
int R_CStackDir;          // Stack growth direction (-1 = down, 1 = up)
```

During initialization (`Rf_initialize_R`), R sets these based on the main thread's stack:

- **Unix**: Uses `getrlimit(RLIMIT_STACK)`, `__libc_stack_end`, or `KERN_USRSTACK`
- **Windows**: Uses `VirtualQuery` to determine stack bounds

Many R API functions call `R_CheckStack()`:

```c
void R_CheckStack(void) {
    int dummy;
    intptr_t usage = R_CStackDir * (R_CStackStart - (uintptr_t)&dummy);

    if (R_CStackLimit != -1 && usage > ((intptr_t) R_CStackLimit))
        R_SignalCStackOverflow(usage);
}
```

When called from a different thread, `&dummy` points to a completely different stack, causing:

- `usage` to be a huge negative or positive number
- False stack overflow detection
- Segfault or abort

Setting `R_CStackLimit` to `(uintptr_t)-1` disables this check, but only this
check. It does not make R's allocator, GC, global state, external libraries, or
error longjmps thread-safe. The OS still enforces its real stack limit.

## Where generated code runs

Generated functions and methods run on R's main thread inside
`R_UnwindProtect`. A Rust panic becomes an R condition; an R error unwinds
through the Rust frames, running their destructors.

Code on other threads (Rayon, `std::thread`) stays pure Rust: collect its
results, return to the main thread, and convert them to R objects there. The
Rayon bridge (`with_r_vec`, `par_collect_r`, ...) does exactly this: it
allocates the R vector on the main thread, fills its data pointer in
parallel, and returns. See [RAYON.md](RAYON.md).

`with_r_thread(f)` checks that it runs on R's main thread and runs `f`
inline; anywhere else it panics before `f` reaches R. `is_r_main_thread()`
answers the question without panicking. Neither moves work between threads.

### Checked vs Unchecked R FFI

Most `miniextendr_api::sys::*` functions are **checked** (via `#[r_ffi_checked]`).
They run the call inside `with_r_thread`: directly on the main thread, and a
panic on any other thread.

Use `*_unchecked` only when the surrounding context has already established
that execution is on R's main thread, such as an ALTREP callback, an
`R_UnwindProtect` body, or a `with_r_thread` closure. They are never an escape
hatch for calling R from another thread.

## Stack Size Requirements

### Automatic Configuration

`miniextendr-api`'s `build.rs` emits linker flags for an 8 MiB stack for its
binaries, tests, examples, and cdylib targets. This happens independently of
the `nonapi` feature and does not change the R API main-thread rule:

| Platform | Linker Flag |
|----------|-------------|
| Windows MSVC | `/STACK:8388608` |
| Windows GNU | `-Wl,--stack,8388608` |
| macOS | `-Wl,-stack_size,800000` |
| Linux/BSD | `-Wl,-z,stack-size=8388608` |

To override (e.g., for Windows R's 64 MiB), add to `.cargo/config.toml`:

```toml
[target.x86_64-pc-windows-msvc]
rustflags = ["-C", "link-arg=/STACK:67108864"]  # 64 MiB
```

### Platform Defaults

R doesn't enforce a specific stack size - it uses whatever the OS provides:

| Platform | Default Stack Size | Source |
|----------|-------------------|--------|
| Linux | ~8 MiB | `ulimit -s` / `getrlimit(RLIMIT_STACK)` |
| macOS | ~8 MiB | `sysctl KERN_USRSTACK` |
| Windows | **64 MiB** | Linker flag (since R 4.2) |

For a stack-heavy Rust computation, `RThreadBuilder::new()` reserves
8 MiB by default. Use `.stack_size(bytes)` to choose a different size.

### Available Constants

```rust
/// 8 MiB - conservative default, matches Unix R
/// (Always available, no feature gate required)
pub const DEFAULT_R_STACK_SIZE: usize = 8 * 1024 * 1024;

/// 64 MiB - matches Windows R for heavy workloads
/// Only available on Windows (#[cfg(windows)])
pub const WINDOWS_R_STACK_SIZE: usize = 64 * 1024 * 1024;
```

## Main-thread invariant

Serializing arbitrary spawned-thread calls with a mutex is not sufficient: R
requires the calls themselves, its GC interactions, and error signaling to run
on the main thread.

The supported pattern is pure Rust computation on other threads, joined
before the function returns, with every R API call on the main thread:

```rust
use miniextendr_api::miniextendr;
use rayon::prelude::*;

#[miniextendr]
fn normalized(x: Vec<f64>) -> Vec<f64> {
    let total: f64 = x.par_iter().sum();
    // Return conversion runs on the main thread, at the framework boundary.
    x.par_iter().map(|v| v / total).collect()
}
```

To return a joined worker's panic to R, pass its join result through
`miniextendr_api::thread::join_result`. A generated `#[miniextendr]`
wrapper converts the resulting `Err(String)` on R's main thread.

```rust
#[miniextendr_api::miniextendr]
pub fn sum_on_worker(values: Vec<f64>) -> Result<f64, String> {
    let worker = std::thread::spawn(move || values.into_iter().sum());
    miniextendr_api::thread::join_result(worker.join())
}
```

### ALTREP Callbacks

R calls ALTREP methods on the main thread. If a method spawns threads, keep
those closures Rust-only, join them, and perform R API work in the original callback.

### ALTREP and Thread Safety

A generated wrapper prepares a `SEXP` parameter on the R main thread.
Its ALTREP class can still run callbacks during later R API calls. Copy the
values into owned Rust data before handing them to a worker.

For explicit ALTREP handling, use `AltrepSexp`, a `!Send + !Sync` wrapper
that prevents un-materialized ALTREP vectors from reaching rayon or other
threads at compile time.

See [Receiving ALTREP from R](ALTREP_SEXP.md) for the full guide.

## Checking for interrupts

In a long-running `#[miniextendr]` function or method, call
`miniextendr_api::check_user_interrupt()` **on R's main thread** between
bounded chunks of work. The `#[miniextendr(check_interrupt)]` attribute
checks once before the body takes borrows. For work on another thread, check
in the main-thread pump and have the worker stop on a failed send.

Choose a chunk by the longest time you can spend away from R. For example,
polling every 10 ms of work gives R about 100 chances per second to process
a pending interrupt. Measure the slowest chunk, including blocking calls.
One idle poll took about 23 ns on an M3 Max with R 4.6.1
([measurement and host checks](../miniextendr-bench/BENCH_RESULTS_2026-12-14-interrupt.md)).
Processing events, unwinding and joining a worker can take longer.

R owns interrupt delivery. Its calling handlers can run **while Rust borrows
are still active**. If the check leaves the call, the Rust frames unwind
before the caller's exiting `tryCatch(interrupt = ...)` handler or restart
runs. R can defer delivery under `suspendInterrupts()` until a later check.
An R error raised during event processing follows the error path. Neither
package in a cross-package View call needs a special interrupt feature.

Use the protected check in Rust. Calling `R_CheckUserInterrupt` directly
can jump past destructors. In standalone embeddings without a miniextendr
unwind boundary the protected check turns an R exit into a Rust panic.

## Progress from a worker thread (`WorkerPump`)

A long computation that should report as it goes (a progress bar, a log
line, an R callback the user passed) cannot call R from the thread doing the
work. `miniextendr_api::pump::WorkerPump<T>` splits it in two:

- the **worker**, a closure that runs on a scoped thread, computes in pure
  Rust and sends messages of type `T` through the `SyncSender<T>` it is given;
- the **pump**, a closure that runs on R's main thread, the thread that called
  `run`, once for each message, in the order sent. It is the only side that
  calls R.

`run(worker, pump)` returns when the worker has returned and the pump has
handled every message the worker sent. Its result is the worker's
`Result<R, WorkerError>` (`WorkerError` is
`Box<dyn Error + Send + Sync>`); a worker that panics gives
`Err("WorkerPump worker panicked")`. Call it from a `#[miniextendr]` body,
which runs on R's main thread.

```rust
use miniextendr_api::expression::RCall;
use miniextendr_api::pump::WorkerPump;
use miniextendr_api::{SEXP, miniextendr};

#[miniextendr]
pub fn sum_squares(n: i32, on_progress: SEXP) -> Result<f64, String> {
    WorkerPump::<(i32, f64)>::new()
        .run(
            // Worker: another thread, pure Rust.
            |tx| {
                let mut total = 0.0;
                for i in 1..=n {
                    total += f64::from(i) * f64::from(i);
                    if tx.send((i, total)).is_err() {
                        break; // the pump is gone: stop
                    }
                }
                Ok(total)
            },
            // Pump: R's main thread, once per message.
            |(i, partial)| unsafe {
                RCall::from_sexp(on_progress)
                    .arg_value(i)
                    .arg_value(partial)
                    .eval_with_handlers(miniextendr_api::sys::R_GlobalEnv);
            },
        )
        .map_err(|e| e.to_string())
}
```

The pump calls R through the APIs that turn an R exit into a Rust unwind:
`RCall::eval_with_handlers` / `try_eval_with_handlers` (and `Quoted::eval`,
`Quosure::eval_tidy`, which use them). When R leaves the call early (an
error, a `tryCatch()` exit, an interrupt while R runs), the unwind runs
through `run`: the receiver drops, the worker's next `send` returns `Err`,
`run` waits for the worker to return, and the R condition then goes on to
the function's caller. The caller's `withCallingHandlers()` handlers see the
conditions the pump's R code signals, as they would from R code.

Never let R jump over `run` instead: a bare `Rf_eval` or `Rf_error` in the
pump longjmps past `run`'s frames without running their destructors, so the
worker, which borrows from them, is never joined. Nor should the worker
ignore a failed `send`: it keeps
computing, and the error waits until it returns. A worker that computes for
a long time between sends delays it the same way.

Two settings:

- `channel_capacity(n)` (default 64): how many messages the worker may send
  before it waits for the pump. `0` makes every `send` wait until the pump
  takes the message.
- `drain_logs_each_tick(on)` (default `true`): with the `log` feature, the
  pump prints the `log` records other threads queued before each message, so
  the worker's `log::info!` lines appear as it runs, not when the function
  returns.

## Async calls

With [`tokio`](FEATURES.md#tokio), a generated wrapper converts arguments,
borrows the receiver and drives the top-level future on R's thread. It then
converts the result and signals conditions as usual. The R call is synchronous.
Overlapping I/O can reduce the wait, while an interactive R prompt still waits
for the whole call.

- The future can borrow an input or `&mut self` until return. Keep R API calls
  in that top-level future. Use a `Preserved` root for a new R object that must
  survive allocations. R's protect stack requires reverse drop order, so keep
  stack guards out of interleaved futures, including branches of `join!`.
  A `!Send` type can still be captured by `spawn_local`. Keep R handles in
  the caller even when the task runs on the same thread.
- Spawn pure Rust work with owned inputs. A `SEXP` can satisfy `Send` and still
  be unsafe to access. Checked R calls panic in `tokio::spawn`, `spawn_local`
  and `spawn_blocking`. Even on R's thread, Tokio catches a task's panic and
  would intercept an R unwind. Never use unchecked bindings to bypass this.
- Await each task and propagate its `JoinError`. Dropping the handle detaches
  the task and hides failures. A call owns its runtime and drops pending async
  tasks on exit. Work already running on the blocking pool, including ordinary
  file operations, can delay return.
- While the future is pending the wrapper wakes about every 50 ms to run
  `check_user_interrupt()`. An interrupt unwinds the future, releases borrows
  and reaches R's interrupt handler. A long computation between awaits must
  still yield or call `check_user_interrupt()` itself.
- From a synchronous Rust export, call `tokio_bridge::block_on(async { ... })`.
  Create timers and sockets inside the block. Inside an async function, use
  `.await` directly. Nested runtime entry, including through an R callback,
  raises an error.

### Reporting progress from a task

Enable `tokio-sync` to send owned values to the calling future. Only that
future holds the R callback. A bounded channel makes the producer wait when
the callback falls behind. If the callback raises an R error, the receiver
drops and the wrapper resumes the original R exit.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RFunction, miniextendr, tokio};

#[miniextendr]
pub async fn report_steps(n: i32, progress: RFunction) -> Result<(), String> {
    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    let task = tokio::spawn(async move {
        for step in 1..=n {
            if tx.send(step).await.is_err() {
                break;
            }
        }
    });
    while let Some(step) = rx.recv().await {
        // SAFETY: progress is rooted by this .Call, on R's thread.
        unsafe {
            progress.call()
                .arg_value(step)
                .eval_with_handlers(miniextendr_api::sys::R_GlobalEnv)
        };
    }
    task.await.map_err(|err| err.to_string())
}
```

For a request that needs a reply, send a `tokio::sync::oneshot::Sender`
alongside the request. Convert the callback result to owned Rust data before
sending it back. Keep the receiver loop in the top-level future so the task
can receive its reply before you join it.

## Unload

`unloadNamespace()` runs a package's `.onUnload` hook. The example package
and generated packages have no hook that unloads their DLL, so removing the
namespace can leave the DLL registered in R. Development tools such as pkgload
can explicitly unload it during a reload.

When R removes the DLL through `dyn.unload()` (also called by
`library.dynam.unload()`), it looks for `R_unload_<pkg>`. In R 4.6,
`R_callDLLUnload` uses `R_dlsym` for this lookup. miniextendr disables
dynamic lookup and does not register its unload hook as an R routine, so
R can skip the hook even when the DLL exports it. Whether the image remains
mapped depends on the system loader and other references. [Writing R Extensions, Loading of compiled code](https://cran.r-project.org/doc/manuals/r-release/R-exts.html#dyn_002eload-and-dyn_002eunload)

### Panic hooks and live objects

`miniextendr_panic_hook()` installs a hook in the Rust runtime linked into
the package. Its closure contains code from the package DLL. If called,
`R_unload_<pkg>` invokes `miniextendr_runtime_shutdown()`, which drains pending
R roots and calls `std::panic::take_hook()` to restore that runtime's default
hook while the closure can still be dropped. A separately linked Rust package
can have its own hook slot.

R resets the DLL's ALTREP methods during removal. Each `R_init_<pkg>` clears
the cached class handles before registering fresh classes for new objects.
This works even if shutdown never ran and the loader reuses the same image.

An external pointer can outlive its namespace and still carry a native
finalizer. An existing ALTREP object can lose its methods. Background
threads, including threads in Rayon's global pool, can still need code in
the DLL. Release native objects and finish background work before explicitly
unloading the DLL. Use a fresh R session if these objects or threads may
still exist, or to ensure that a rebuild at the same path loads new code.
The package unload policy is tracked in [#2347](https://github.com/A2-ai/miniextendr/issues/2347).

## Known Limitations

- Async exports return the final value to R. For background computation in a separate R process, see [GAPS.md, section 4.3](GAPS.md#4-incomplete-features).
- Hand-written `extern "C-unwind"` entry points own their panic boundary. A Rust-ABI export can return a joined panic through [`join_result`](#main-thread-invariant).
- **Debug-only SEXP thread assertions** mean release builds may not detect SEXP access from wrong threads. Checked FFI wrappers provide runtime checks in all build modes.

See [GAPS.md](GAPS.md) for the full catalog of known limitations.

---

## See Also

- [SAFETY.md](SAFETY.md) -- Safety invariants and the main-thread model
- [ERROR_HANDLING.md](ERROR_HANDLING.md) -- Panic handling and R error propagation
- [RAYON.md](RAYON.md) -- Parallel iteration with Rayon

## References

- Writing R Extensions: "OpenMP support" and "Embedding R in other applications — Threading issues"
- R source: `src/main/errors.c` - `R_CheckStack()` implementation
- R source: `src/unix/system.c` - Unix stack initialization
- R source: `src/gnuwin32/system.c` - Windows stack initialization
- R NEWS: "On Windows, the C stack size has been increased to 64MB" (R 4.2)
