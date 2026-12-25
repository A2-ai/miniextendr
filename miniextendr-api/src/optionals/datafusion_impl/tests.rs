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

/// A POSIXct column is a microsecond timestamp: SQL compares it with a literal,
/// keeps its fraction and time zone, and returns it as a timestamp.
#[cfg(feature = "datafusion-sql")]
#[test]
fn microsecond_timestamps_through_sql() {
    use super::super::arrow_impl::{
        ArrayRef, DataType, Field, RecordBatch, Schema, TimestampMicrosecondArray,
        arrow_schema::TimeUnit,
    };
    for zone in [None, Some("UTC")] {
        let times = |values: Vec<Option<i64>>| -> ArrayRef {
            Arc::new(TimestampMicrosecondArray::from(values).with_timezone_opt(zone))
        };
        let data_type = DataType::Timestamp(TimeUnit::Microsecond, zone.map(Arc::from));
        let batch = RecordBatch::try_new(
            Arc::new(Schema::new(vec![Field::new("t", data_type, true)])),
            vec![times(vec![Some(500_000), None, Some(90_250_000)])],
        )
        .unwrap();
        let session = super::RSessionContext::new();
        session.register_record_batch("df", batch).unwrap();
        for query in [
            "SELECT t FROM df WHERE t > TIMESTAMP '1970-01-01 00:00:01'",
            "SELECT MAX(t) AS t FROM df",
        ] {
            let result = session.sql_to_record_batch(query).unwrap();
            assert_eq!(result.column(0), &times(vec![Some(90_250_000)]), "{query}");
        }
    }
}
