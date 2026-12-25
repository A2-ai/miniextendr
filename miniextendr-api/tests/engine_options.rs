//! `REngineBuilder` options that hold for a whole process: this binary starts
//! its own R instead of the shared one of `common/r_test_utils.rs`.

use miniextendr_api::expression::r_eval_str_global;
use miniextendr_api::from_r::TryFromSexp;
use miniextendr_api::thread::RThreadBuilder;
use miniextendr_engine::{REngine, REngineError};

#[test]
fn builder_options_reach_r_and_a_second_start_is_refused() {
    let r = RThreadBuilder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(|| {
            // SAFETY: the only R of this process, used on this thread alone.
            unsafe {
                REngine::build()
                    .with_args(&["R", "--quiet", "--vanilla", "--args", "first", "second one"])
                    .interactive(true)
                    .signal_handlers(false)
                    .init()
                    .expect("R starts");
                miniextendr_api::miniextendr_runtime_init();

                let interactive = r_eval_str_global("interactive()").expect("interactive()");
                assert!(bool::try_from_sexp(interactive).unwrap());
                let args = r_eval_str_global("commandArgs(trailingOnly = TRUE)").expect("args");
                assert_eq!(
                    Vec::<String>::try_from_sexp(args).unwrap(),
                    ["first", "second one"]
                );

                let Err(second) = REngine::build().init() else {
                    panic!("R started twice");
                };
                assert!(matches!(second, REngineError::AlreadyInitialized));
                assert!(second.to_string().contains("already initialized"));
            }
        })
        .expect("a thread");
    r.join().expect("the R thread's checks hold");
}
