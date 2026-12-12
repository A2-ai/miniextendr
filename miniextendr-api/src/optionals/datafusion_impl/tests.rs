use super::run_query;
use std::sync::Arc;

#[test]
fn blocking_worker_exits_before_query_returns() {
    // A current-thread scheduler still has a blocking pool for local file I/O.
    // The worker's TLS holds the only strong reference until the thread exits.
    let worker = run_query(async {
        Ok(tokio::task::spawn_blocking(|| {
            thread_local! {
                static LIVE: Arc<()> = Arc::new(());
            }
            LIVE.with(Arc::downgrade)
        })
        .await
        .unwrap())
    })
    .unwrap();

    assert!(worker.upgrade().is_none());
}

#[cfg(feature = "datafusion-sql")]
#[test]
fn session_and_lazy_plan_outlive_their_queries() {
    let session = super::RSessionContext::new();
    let batch = session.sql_to_record_batch("SELECT 1 AS x").unwrap();
    session.register_record_batch("items", batch).unwrap();
    let plan = session.sql("SELECT x FROM items").unwrap();
    assert_eq!(
        session.sql("SELECT x FROM items").unwrap().count().unwrap(),
        1
    );
    assert_eq!(plan.collect().unwrap().num_rows(), 1);
}
