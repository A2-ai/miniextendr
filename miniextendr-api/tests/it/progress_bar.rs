//! `RTxtProgressBar` against R's own `txtProgressBar()`.

#![cfg(feature = "connections")]

use crate::r_test_utils::with_r_thread;

use miniextendr_api::TryFromSexp;
use miniextendr_api::condition::catch_condition;
use miniextendr_api::expression::r_eval_str_global;
use miniextendr_api::txt_progress_bar::RTxtProgressBar;

/// `utils::txtProgressBar()` refuses a bar over nothing. Its message is the
/// error's, not a panic that prints the Rust error value (#2455).
#[test]
fn a_bar_over_an_empty_input_raises_rs_message() {
    with_r_thread(|| {
        let rs = "tryCatch(utils::txtProgressBar(0, 0), error = conditionMessage)";
        let rs = String::try_from_sexp(unsafe { r_eval_str_global(rs) }.unwrap()).unwrap();
        let refused = catch_condition(|| RTxtProgressBar::builder(0.0, 0.0).build());
        assert_eq!(refused.err().unwrap().message, rs);
    });
}
