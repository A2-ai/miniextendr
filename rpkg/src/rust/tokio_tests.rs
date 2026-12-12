//! Async wrappers keep the calling frame alive until the future completes.

use miniextendr_api::{ExternalPtr, RFunction, miniextendr, tokio};
use std::time::Duration;

#[miniextendr(noexport)]
pub async fn tokio_echo(text: &str) -> Result<String, String> {
    let owner = std::rc::Rc::new(text);
    tokio::time::sleep(Duration::from_millis(1)).await;
    assert!(miniextendr_api::is_r_main_thread());
    match *owner {
        "error" => Err("async failure".to_owned()),
        "panic" => panic!("panic after await"),
        _ => Ok((*owner).to_owned()),
    }
}

#[miniextendr(noexport)]
pub async fn tokio_first(values: &[i32]) -> Option<i32> {
    tokio::task::yield_now().await;
    values.first().copied()
}

#[miniextendr(noexport)]
pub async fn tokio_task_r_api(blocking: bool) -> Result<(), String> {
    let task = if blocking {
        tokio::task::spawn_blocking(miniextendr_api::check_user_interrupt)
    } else {
        tokio::spawn(async { miniextendr_api::check_user_interrupt() })
    };
    task.await.map_err(|err| err.to_string())
}

#[miniextendr(noexport)]
pub async fn tokio_progress(n: i32, on_progress: RFunction) -> Result<i32, String> {
    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    let task = tokio::spawn(async move {
        let mut sent = 0;
        for i in 1..=n {
            if tx.send(i).await.is_err() {
                break;
            }
            sent += 1;
        }
        sent
    });
    while let Some(i) = rx.recv().await {
        // SAFETY: only the original .Call future accesses the rooted
        // callback. An R exit drops the receiver and the call's runtime.
        unsafe {
            on_progress
                .call()
                .arg_value(i)
                .eval_with_handlers(miniextendr_api::sys::R_GlobalEnv)
        };
    }
    task.await.map_err(|err| err.to_string())
}

#[derive(ExternalPtr)]
pub struct TokioCounter(i32);

#[miniextendr(env, noexport)]
impl TokioCounter {
    async fn new() -> Self {
        tokio::task::yield_now().await;
        Self(0)
    }

    async fn add(&mut self, n: i32) -> &mut Self {
        self.0 += tokio::spawn(async move { n }).await.expect("addition task");
        self
    }

    async fn get(&self) -> i32 {
        tokio::task::yield_now().await;
        self.0
    }

    async fn wait(&mut self, ready: &str) {
        self.0 += 1;
        std::fs::write(ready, []).expect("create interrupt-test marker");
        tokio::time::sleep(Duration::from_secs(30)).await;
        panic!("no interrupt reached the pending future");
    }
}

#[cfg(feature = "datafusion")]
#[miniextendr(noexport)]
pub async fn tokio_query(
    blocking: bool,
) -> Result<miniextendr_api::arrow_impl::RecordBatch, String> {
    let session = miniextendr_api::datafusion_impl::RSessionContext::new();
    let sql = "SELECT 42.0 AS answer";
    if blocking {
        return session.sql_to_record_batch(sql);
    }
    let frame = session
        .context()
        .sql(sql)
        .await
        .map_err(|e| e.to_string())?;
    let mut batches = frame.collect().await.map_err(|e| e.to_string())?;
    Ok(batches.remove(0))
}
