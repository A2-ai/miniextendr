use super::block_on;
use crate::tests::with_r_thread;
use std::time::Duration;

#[test]
fn borrowed_future_survives_several_checkpoints() {
    with_r_thread(|| {
        let local = std::rc::Rc::new(42);
        let result = block_on(async {
            let value = &*local;
            tokio::time::sleep(Duration::from_millis(120)).await;
            assert!(crate::is_r_main_thread());
            assert_eq!(
                tokio::runtime::Handle::current().runtime_flavor(),
                tokio::runtime::RuntimeFlavor::CurrentThread
            );
            value
        });
        assert!(std::ptr::eq(result, &*local));
    });
}

#[test]
fn spawned_tasks_cannot_enter_r_even_on_the_calling_thread() {
    with_r_thread(|| {
        block_on(async {
            let main = std::thread::current().id();
            let check = move || {
                assert_eq!(std::thread::current().id(), main);
                assert!(!crate::is_r_main_thread());
                // Go through a generated checked FFI binding.
                let _ = crate::SEXP::scalar_integer(42);
            };
            let local = tokio::task::LocalSet::new();
            for result in [
                tokio::spawn(async move { check() }).await,
                local
                    .run_until(local.spawn_local(async move { check() }))
                    .await,
                tokio::task::spawn_blocking(crate::check_user_interrupt).await,
            ] {
                let panic = result.unwrap_err().into_panic();
                assert!(
                    crate::unwind_protect::panic_payload_to_string(panic.as_ref())
                        .contains("spawned Tokio task")
                );
                crate::check_user_interrupt();
            }
        });
    });
}

#[test]
fn local_task_drop_defers_preserved_release() {
    with_r_thread(|| {
        block_on(async {
            let root = crate::Preserved::new(42_i32);
            let local = tokio::task::LocalSet::new();
            let task = local.spawn_local(async move { drop(root) });
            local.run_until(task).await.unwrap();
        });
        crate::unwind_protect::release_pending_roots();
        crate::check_user_interrupt();
    });
}

#[cfg(feature = "connections")]
#[test]
fn local_task_drop_closes_owned_connections_back_in_r() {
    use crate::SexpExt;
    use crate::connection::RNullConnection;
    use crate::expression::r_eval_str_global;
    use crate::txt_progress_bar::RTxtProgressBar;

    with_r_thread(|| unsafe {
        let count = || {
            r_eval_str_global("nrow(showConnections(all = TRUE))")
                .unwrap()
                .as_integer()
                .unwrap()
        };
        let before = count();
        block_on(async {
            let con = RNullConnection::new();
            let pb = RTxtProgressBar::builder(0.0, 1.0).file(con.sexp()).build();
            let local = tokio::task::LocalSet::new();
            local
                .run_until(local.spawn_local(async move {
                    drop(pb);
                    drop(con);
                }))
                .await
                .unwrap();
        });
        assert_eq!(count(), before + 1);
        crate::unwind_protect::run_r_unwind_protect(|| ()).unwrap();
        assert_eq!(count(), before);
        crate::unwind_protect::run_r_unwind_protect(|| ()).unwrap();
        assert_eq!(count(), before);
    });
}

#[test]
fn rejects_nested_entry_and_recovers() {
    with_r_thread(|| {
        let err = std::panic::catch_unwind(|| block_on(async { block_on(async {}) }))
            .expect_err("nested runtime");
        assert!(
            crate::unwind_protect::panic_payload_to_string(err.as_ref())
                .contains("nested Tokio runtime")
        );
        assert_eq!(block_on(async { 42 }), 42);
    });
}

#[test]
fn unfinished_tasks_drop_before_the_next_call() {
    with_r_thread(|| {
        let token = std::sync::Arc::new(());
        block_on(async {
            let copy = token.clone();
            let task = tokio::spawn(async move {
                std::future::pending::<()>().await;
                drop(copy);
            });
            tokio::task::yield_now().await;
            drop(task);
        });
        assert_eq!(std::sync::Arc::strong_count(&token), 1);
    });
}

#[cfg(all(feature = "tokio-macros", feature = "tokio-sync"))]
#[test]
fn futures_can_make_progress_together() {
    with_r_thread(|| {
        block_on(async {
            let (tx, rx) = tokio::sync::oneshot::channel();
            let (value, sent) = tokio::join!(rx, async { tx.send(42) });
            sent.unwrap();
            assert_eq!(value.unwrap(), 42);
        })
    });
}

#[cfg(all(feature = "tokio-net", feature = "tokio-io-util"))]
#[test]
fn driver_serves_loopback_io() {
    with_r_thread(|| {
        block_on(async {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            use tokio::net::{TcpListener, TcpStream};
            let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
            let addr = listener.local_addr().unwrap();
            let client = tokio::spawn(async move {
                TcpStream::connect(addr)
                    .await
                    .unwrap()
                    .write_u8(42)
                    .await
                    .unwrap();
            });
            let (mut socket, _) = listener.accept().await.unwrap();
            assert_eq!(socket.read_u8().await.unwrap(), 42);
            client.await.unwrap();
        })
    });
}

#[cfg(feature = "tokio-fs")]
#[test]
fn file_io_finishes_before_the_runtime_exits() {
    with_r_thread(|| {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let text = block_on(async { tokio::fs::read_to_string(path).await }).unwrap();
        assert_eq!(text, include_str!("../../../Cargo.toml"));
    });
}
