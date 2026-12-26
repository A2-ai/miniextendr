use super::*;

/// `NA_real_ * 1` as R computes it: the NaN is quieted, the low word stays 1954.
const COMPUTED_NA: f64 = f64::from_bits(0x7FF8_0000_0000_07A2);

#[cfg(not(miri))]
#[test]
fn record_batch_checks_row_names_even_without_columns() {
    use arrow_array::RecordBatchOptions;

    let batch = |rows| {
        let options = RecordBatchOptions::new().with_row_count(Some(rows));
        RecordBatch::try_new_with_options(std::sync::Arc::new(Schema::empty()), vec![], &options)
            .unwrap()
    };

    let max = i32::MAX as usize;
    let err = batch(max + 1).try_into_sexp().unwrap_err();
    assert_eq!(err.message_str(), "data frame nrow exceeds i32::MAX");

    // The rows of all batches count together, and their sum may not overflow.
    for rows in [vec![max, 1], vec![usize::MAX, usize::MAX]] {
        let batches = rows.into_iter().map(batch);
        let err = RecordBatches::try_new(std::sync::Arc::new(Schema::empty()), batches)
            .unwrap()
            .try_into_sexp()
            .unwrap_err();
        assert_eq!(err.message_str(), "data frame nrow exceeds i32::MAX");
    }

    crate::tests::with_r_thread(move || {
        let batches = RecordBatches::try_new(
            std::sync::Arc::new(Schema::empty()),
            [batch(max - 2), batch(0), batch(2)],
        );
        let frame = crate::Preserved::new(batches.unwrap().try_into_sexp().unwrap());
        assert_eq!(
            crate::dataframe::DataFrame::try_from_sexp(*frame)
                .unwrap()
                .nrow(),
            max
        );
        for n in [0, 3, max] {
            let frame = crate::Preserved::new(batch(n).try_into_sexp().unwrap());
            assert_eq!(
                crate::dataframe::DataFrame::try_from_sexp(*frame)
                    .unwrap()
                    .nrow(),
                n
            );
        }
    });
}

#[test]
fn f64_null_buffer_follows_r_is_na() {
    let nulls = build_null_buffer(&[1.0, COMPUTED_NA, f64::NAN, NA_REAL])
        .expect("the NAs need a null buffer");
    // Only the two NAs are null; the plain NaN stays a valid value.
    assert_eq!(nulls.null_count(), 2);
    assert!(nulls.is_valid(0) && nulls.is_null(1) && nulls.is_valid(2) && nulls.is_null(3));
    assert!(build_null_buffer(&[1.0, f64::NAN]).is_none());
}

#[test]
fn float64_array_no_na_counts_nan() {
    let clean = Float64Array::from(vec![1.0, 2.0]);
    assert_eq!(AltRealData::no_na(&clean), Some(true));
    let with_nan = Float64Array::from(vec![1.0, f64::NAN]);
    assert_eq!(AltRealData::no_na(&with_nan), Some(false));
    let with_null = Float64Array::from(vec![Some(1.0), None]);
    assert_eq!(AltRealData::no_na(&with_null), Some(false));
}
