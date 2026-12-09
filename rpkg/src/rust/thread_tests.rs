//! Tests for RThreadBuilder and thread safety.

use miniextendr_api::miniextendr;
use miniextendr_api::prelude::SEXP;
use miniextendr_api::thread::RThreadBuilder;

/// Test RThreadBuilder spawn with explicit stack size and thread name.
/// @name rpkg_thread_builder
/// @examples
/// \dontrun{
/// unsafe_C_test_r_thread_builder()
/// unsafe_C_test_r_thread_builder_spawn_join()
/// }
/// @aliases unsafe_C_test_r_thread_builder unsafe_C_test_r_thread_builder_spawn_join
#[miniextendr(noexport)]
#[unsafe(no_mangle)]
#[allow(non_snake_case)]
pub unsafe extern "C-unwind" fn C_test_r_thread_builder() -> SEXP {
    let handle = RThreadBuilder::new()
        .stack_size(16 * 1024 * 1024) // 16 MiB
        .name("test-r-worker".to_string())
        .spawn(|| {
            assert_eq!(std::thread::current().name(), Some("test-r-worker"));
            123
        })
        .expect("failed to spawn thread");

    let result = handle.join().expect("thread panicked");
    miniextendr_api::SEXP::scalar_integer(result)
}

/// Test RThreadBuilder spawn_join convenience method.
#[miniextendr(noexport)]
#[unsafe(no_mangle)]
#[allow(non_snake_case)]
pub unsafe extern "C-unwind" fn C_test_r_thread_builder_spawn_join() -> SEXP {
    let result = RThreadBuilder::new()
        .spawn_join(|| 456)
        .expect("thread failed");

    miniextendr_api::SEXP::scalar_integer(result)
}
