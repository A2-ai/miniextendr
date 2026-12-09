#![cfg(feature = "rayon")]

use miniextendr_api::parallel::set_threads;

#[test]
fn setting_threads_after_a_failed_external_pool_returns_an_error() {
    // This binary has its own global pool. The spawn handler fails before
    // starting any worker, as an embedding application is allowed to do.
    let failed = rayon::ThreadPoolBuilder::new()
        .num_threads(1)
        .spawn_handler(|_| Err(std::io::Error::other("test worker unavailable")))
        .build_global();
    assert!(failed.is_err());
    assert!(set_threads(1).is_err());
    assert!(set_threads(1).is_err());
}
