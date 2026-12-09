//! A separate process owns its log facade, so this test can install a foreign logger.
#![cfg(feature = "log")]

use miniextendr_api::optionals::log_impl::{install_r_logger, log};
use std::sync::atomic::{AtomicUsize, Ordering};

#[test]
fn existing_logger_keeps_receiving_records() {
    struct Counter(AtomicUsize);
    impl log::Log for Counter {
        fn enabled(&self, _: &log::Metadata<'_>) -> bool {
            true
        }
        fn log(&self, _: &log::Record<'_>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
        fn flush(&self) {}
    }
    static LOGGER: Counter = Counter(AtomicUsize::new(0));
    log::set_logger(&LOGGER).unwrap();
    log::set_max_level(log::LevelFilter::Info);
    install_r_logger();
    log::info!("record after package initialization");
    assert_eq!(log::max_level(), log::LevelFilter::Info);
    assert_eq!(LOGGER.0.load(Ordering::Relaxed), 1);
}
