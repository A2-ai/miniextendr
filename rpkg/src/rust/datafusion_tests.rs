//! Test fixtures for DataFusion integration (RSessionContext + RDataFrame).

use miniextendr_api::condition::RError;
use miniextendr_api::miniextendr;
use miniextendr_api::optionals::arrow_impl::{RecordBatch, RecordBatches};
use miniextendr_api::optionals::datafusion_impl::{RSessionContext, datafusion::arrow};
use std::fs::File;

// region: RSessionContext — SQL queries

#[miniextendr(noexport)]
pub fn test_df_sql_query(df: RecordBatch, sql: &str) -> RecordBatch {
    let ctx = RSessionContext::new();
    ctx.register_record_batch("df", df).unwrap();
    ctx.sql_to_record_batch(sql).unwrap()
}

// endregion

// region: RDataFrame — lazy operations

#[miniextendr(noexport)]
pub fn test_df_select(df: RecordBatch, cols: Vec<String>) -> RecordBatch {
    let ctx = RSessionContext::new();
    ctx.register_record_batch("t", df).unwrap();
    let col_refs: Vec<&str> = cols.iter().map(|s| s.as_str()).collect();
    ctx.sql("SELECT * FROM t")
        .unwrap()
        .select(&col_refs)
        .unwrap()
        .collect()
        .unwrap()
}

#[miniextendr(noexport)]
pub fn test_df_sort_limit(df: RecordBatch, col: &str, asc: bool, n: i32) -> RecordBatch {
    let ctx = RSessionContext::new();
    ctx.register_record_batch("t", df).unwrap();
    ctx.sql("SELECT * FROM t")
        .unwrap()
        .sort(col, asc)
        .unwrap()
        .limit(n as usize)
        .unwrap()
        .collect()
        .unwrap()
}

#[miniextendr(noexport)]
pub fn test_df_columns(df: RecordBatch) -> Vec<String> {
    let ctx = RSessionContext::new();
    ctx.register_record_batch("t", df).unwrap();
    ctx.sql("SELECT * FROM t").unwrap().columns()
}

#[miniextendr(noexport)]
pub fn test_df_chain(df: RecordBatch) -> RecordBatch {
    let ctx = RSessionContext::new();
    ctx.register_record_batch("t", df).unwrap();
    ctx.sql("SELECT * FROM t WHERE x > 2")
        .unwrap()
        .sort("x", true)
        .unwrap()
        .limit(3)
        .unwrap()
        .collect()
        .unwrap()
}

#[miniextendr(noexport)]
pub fn test_df_aggregate(df: RecordBatch) -> RecordBatch {
    let ctx = RSessionContext::new();
    ctx.register_record_batch("t", df).unwrap();
    ctx.sql("SELECT * FROM t")
        .unwrap()
        .aggregate(&["name"], &[("total", "sum", "y"), ("cnt", "count", "y")])
        .unwrap()
        .sort("name", true)
        .unwrap()
        .collect()
        .unwrap()
}

#[miniextendr(noexport)]
pub fn test_df_global_agg(df: RecordBatch) -> RecordBatch {
    let ctx = RSessionContext::new();
    ctx.register_record_batch("t", df).unwrap();
    ctx.sql("SELECT * FROM t")
        .unwrap()
        .aggregate(&[], &[("avg_y", "avg", "y"), ("max_x", "max", "x")])
        .unwrap()
        .collect()
        .unwrap()
}

#[miniextendr(noexport)]
pub fn test_df_count(df: RecordBatch) -> i32 {
    let ctx = RSessionContext::new();
    ctx.register_record_batch("t", df).unwrap();
    ctx.sql("SELECT * FROM t WHERE x > 2")
        .unwrap()
        .count()
        .unwrap() as i32
}

// endregion

// region: File readers that give record batches (Arrow IPC, CSV)

/// Write a data frame to an Arrow IPC file, `batch_rows` rows in each batch,
/// and read the file back.
/// @param df Data frame.
/// @param batch_rows Rows of each batch.
/// @param path File to write.
#[miniextendr(noexport)]
pub fn test_ipc_roundtrip(
    df: RecordBatch,
    batch_rows: i32,
    path: &str,
) -> Result<RecordBatches, RError> {
    use arrow::ipc::{reader::FileReader, writer::FileWriter};

    let batch_rows = usize::try_from(batch_rows).expect("a number of rows");
    let mut writer = FileWriter::try_new(File::create(path)?, &df.schema())?;
    for start in (0..df.num_rows()).step_by(batch_rows) {
        writer.write(&df.slice(start, batch_rows.min(df.num_rows() - start)))?;
    }
    writer.finish()?;
    let reader = FileReader::try_new(File::open(path)?, None)?;
    Ok(RecordBatches::try_from_reader(reader)?)
}

/// Read a CSV file in batches of `batch_rows` rows. The first two rows decide
/// the column types.
/// @param path CSV file with a header.
/// @param batch_rows Rows of each batch.
#[miniextendr(noexport)]
pub fn test_read_csv(path: &str, batch_rows: i32) -> Result<RecordBatches, RError> {
    use arrow::csv::{ReaderBuilder, reader::Format};

    let format = Format::default().with_header(true);
    let (schema, _) = format.infer_schema(File::open(path)?, Some(2))?;
    let reader = ReaderBuilder::new(std::sync::Arc::new(schema))
        .with_header(true)
        .with_batch_size(usize::try_from(batch_rows).expect("a number of rows"))
        .build(File::open(path)?)?;
    Ok(RecordBatches::try_from_reader(reader)?)
}

// endregion

// region: Upstream example-derived fixtures

/// JOIN two record batches via SQL.
/// @param left Left RecordBatch.
/// @param right Right RecordBatch.
/// @param sql SQL query with tables "left_t" and "right_t".
#[miniextendr(noexport)]
pub fn test_df_join(left: RecordBatch, right: RecordBatch, sql: &str) -> RecordBatch {
    let ctx = RSessionContext::new();
    ctx.register_record_batch("left_t", left).unwrap();
    ctx.register_record_batch("right_t", right).unwrap();
    ctx.sql_to_record_batch(sql).unwrap()
}

// endregion
