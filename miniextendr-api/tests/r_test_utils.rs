#![allow(dead_code)]

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{OnceLock, mpsc};

use miniextendr_api::thread::RThreadBuilder;

type Job = Box<dyn FnOnce() + Send + 'static>;

/// The R thread's job queue, and the extra startup arguments its R got.
static R_THREAD: OnceLock<(mpsc::SyncSender<Job>, &'static [&'static str])> = OnceLock::new();

fn initialize_r(extra_args: &[&str]) {
    let mut args = vec!["R", "--quiet", "--vanilla"];
    args.extend_from_slice(extra_args);
    unsafe {
        let _engine = miniextendr_engine::REngine::build()
            .with_args(&args)
            .init()
            .expect("Failed to initialize R");
        // Initialize in same order as package_init() (called by miniextendr_init!)
        miniextendr_api::backtrace::miniextendr_panic_hook();
        miniextendr_api::miniextendr_runtime_init();
        assert!(
            miniextendr_engine::r_initialized_sentinel(),
            "Rf_initialize_R did not set C stack sentinels"
        );
    }
}

pub fn with_r_thread<T, F>(f: F) -> T
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    with_r_thread_args(&[], f)
}

/// [`with_r_thread`] in a test binary whose R starts with `extra_args` after
/// `--quiet --vanilla`, such as `--max-ppsize=10000`.
///
/// Each test binary is its own process with its own R, started by the first
/// call; every call in one binary must pass the same arguments.
pub fn with_r_thread_args<T, F>(extra_args: &'static [&'static str], f: F) -> T
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let (sender, started_with) = R_THREAD.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel(16);
        RThreadBuilder::new()
            .name("r-test-main".to_string())
            .stack_size(16 * 1024 * 1024)
            .spawn(move || {
                initialize_r(extra_args);
                rx.into_iter().for_each(|job: Job| job());
            })
            .expect("Failed to spawn R test thread");
        (tx, extra_args)
    });
    assert_eq!(
        *started_with, extra_args,
        "this test binary's R was started with other arguments"
    );

    let (result_tx, result_rx) = mpsc::sync_channel(1);
    let job: Job = Box::new(move || {
        let result = catch_unwind(AssertUnwindSafe(f));
        if result.is_err() {
            // The test may have panicked under `gctorture(TRUE)`; every later
            // test of this binary would run under it.
            unsafe { miniextendr_api::expression::r_eval_str_global("gctorture(FALSE)") }
                .expect("gctorture(FALSE)");
        }
        let _ = result_tx.send(result);
    });

    sender.send(job).expect("R test thread stopped");
    match result_rx
        .recv()
        .expect("R test thread dropped the response")
    {
        Ok(value) => value,
        Err(panic) => {
            // The R thread's panic printed nothing: miniextendr's panic hook
            // is silent without MINIEXTENDR_BACKTRACE, and `resume_unwind`
            // runs no hook. Print the message here, on the test's thread,
            // where libtest captures it into the failure report.
            let message = panic
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| panic.downcast_ref::<String>().map(String::as_str));
            eprintln!(
                "the R thread panicked: {}",
                message.unwrap_or("(a payload that is not a string)")
            );
            std::panic::resume_unwind(panic)
        }
    }
}
