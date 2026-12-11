//! This test needs a fresh process in which no thread has initialized R.

use miniextendr_api::unwind_protect::panic_payload_to_string;
use miniextendr_api::{is_r_main_thread, with_r_thread};

#[test]
fn with_r_thread_panics_before_init() {
    assert!(!is_r_main_thread());
    let payload = std::panic::catch_unwind(|| with_r_thread(|| 42))
        .expect_err("R calls before runtime initialization should be refused");
    let message = panic_payload_to_string(payload.as_ref());
    assert!(message.contains("miniextendr_runtime_init"), "{message}");
}
