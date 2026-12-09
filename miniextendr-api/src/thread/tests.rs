use super::*;

// region: R's main thread

#[test]
fn with_r_thread_panics_before_init() {
    // If another test already called miniextendr_runtime_init, we can't test
    // the pre-init path. Verify at least that it panics from the wrong thread.
    if R_MAIN_THREAD_ID.get().is_some() {
        let handle = std::thread::spawn(|| std::panic::catch_unwind(|| with_r_thread(|| 42)));
        let result = handle.join().expect("thread panicked outside catch_unwind");
        assert!(
            result.is_err(),
            "with_r_thread should panic from non-main thread"
        );
        return;
    }
    let result = std::panic::catch_unwind(|| {
        with_r_thread(|| 42);
    });
    assert!(result.is_err());
    // A parallel test can initialize the runtime between the check above and
    // the call; `with_r_thread` then refuses this thread instead.
    if R_MAIN_THREAD_ID.get().is_some() {
        return;
    }
    let payload = result.unwrap_err();
    let msg = crate::unwind_protect::panic_payload_to_string(payload.as_ref());
    assert!(
        msg.contains("miniextendr_runtime_init"),
        "expected init error message, got: {msg}"
    );
}

#[test]
fn with_r_thread_runs_inline_on_the_main_thread() {
    miniextendr_runtime_init();
    // If another parallel test already set R_MAIN_THREAD_ID to a different
    // thread (OnceLock), we aren't "main" and with_r_thread rightfully
    // panics. Skip in that case.
    if !is_r_main_thread() {
        return;
    }
    assert_eq!(with_r_thread(|| 42), 42);
}

#[test]
fn with_r_thread_panics_on_another_thread() {
    miniextendr_runtime_init();

    let handle = std::thread::spawn(|| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| with_r_thread(|| 42)))
    });

    let payload = handle
        .join()
        .expect("thread panicked outside catch_unwind")
        .expect_err("with_r_thread should panic when called from a non-main thread");
    let msg = crate::unwind_protect::panic_payload_to_string(payload.as_ref());
    assert!(
        msg.contains("other than R's main thread"),
        "unexpected message: {msg}"
    );
}
// endregion
