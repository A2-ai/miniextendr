use super::*;
use crate::unwind_protect::panic_payload_to_string;

#[test]
fn with_r_thread_runs_inline_on_the_main_thread() {
    crate::tests::with_r_thread(|| {
        assert!(is_r_main_thread());
        let current = std::thread::current().id();
        assert_eq!(with_r_thread(|| std::thread::current().id()), current);
    });
}

#[test]
fn with_r_thread_panics_on_another_thread() {
    // The test runner and the shared R engine are different threads.
    crate::tests::with_r_thread(|| assert!(is_r_main_thread()));
    assert!(!is_r_main_thread());
    let payload = std::panic::catch_unwind(|| with_r_thread(|| 42))
        .expect_err("R calls on the test runner thread should be refused");
    let message = panic_payload_to_string(payload.as_ref());
    assert!(message.contains("other than R's main thread"), "{message}");
}

#[test]
fn a_refill_during_a_bounded_drain_notifies_the_next_drain() {
    thread_local! {
        static RX: OnceCell<Receiver<i32>> = const { OnceCell::new() };
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(2);
    RX.with(|cell| cell.set(rx).unwrap());
    let signal = WorkerNotification::new();
    let send = |value| {
        tx.try_send(value).unwrap();
        signal.notify();
    };

    let mut received = Vec::new();
    signal.drain(&RX, |_| panic!("empty channel polled"));
    send(1);
    send(2);
    signal.drain(&RX, |rx| {
        signal.drain(&RX, |_| panic!("reentrant drain before a new send"));
        received.push(rx.try_recv().unwrap());
        std::thread::scope(|s| {
            s.spawn(|| send(3));
        });
        // The second slot completes this pass. The refill is still queued.
        received.push(rx.try_recv().unwrap());
    });
    signal.drain(&RX, |rx| received.extend(rx.try_iter()));
    assert_eq!(received, [1, 2, 3]);
    signal.drain(&RX, |_| panic!("notification already consumed"));
}
