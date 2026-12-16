use crate::r_test_utils;

#[test]
fn checkpoint_checks_the_thread_before_calling_r() {
    r_test_utils::with_r_thread(miniextendr_api::check_user_interrupt);
    let error = std::thread::spawn(miniextendr_api::check_user_interrupt)
        .join()
        .expect_err("worker must be rejected");
    assert!(
        miniextendr_api::unwind_protect::panic_payload_to_string(&*error)
            .contains("other than R's main thread")
    );
}
