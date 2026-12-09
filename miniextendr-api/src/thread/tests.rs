use super::*;
use crate::unwind_protect::panic_payload_to_string;

#[test]
fn with_r_thread_runs_inline_on_the_main_thread() {
    crate::r_test_utils::with_r_thread(|| {
        assert!(is_r_main_thread());
        let current = std::thread::current().id();
        assert_eq!(with_r_thread(|| std::thread::current().id()), current);
    });
}

#[test]
fn with_r_thread_panics_on_another_thread() {
    // The test runner and the shared R engine are different threads.
    crate::r_test_utils::with_r_thread(|| assert!(is_r_main_thread()));
    assert!(!is_r_main_thread());
    let payload = std::panic::catch_unwind(|| with_r_thread(|| 42))
        .expect_err("R calls on the test runner thread should be refused");
    let message = panic_payload_to_string(payload.as_ref());
    assert!(message.contains("other than R's main thread"), "{message}");
}
