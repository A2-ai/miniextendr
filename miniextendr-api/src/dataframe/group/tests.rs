use super::*;

#[test]
fn group_rows_partitions_and_orders_by_key() {
    let rows = vec![("b", 1), ("a", 2), ("b", 3), ("c", 4)];
    let grouped = group_rows(rows, |r| r.0);
    let keys: Vec<&str> = grouped.keys().copied().collect();
    assert_eq!(keys, vec!["a", "b", "c"]);
    assert_eq!(grouped["b"], vec![("b", 1), ("b", 3)]);
}

#[test]
fn group_rows_option_key_gives_na_a_home() {
    let rows = vec![(Some(2), "x"), (None, "y"), (Some(1), "z")];
    let grouped = group_rows(rows, |r| r.0);
    let keys: Vec<Option<i32>> = grouped.keys().copied().collect();
    assert_eq!(keys, vec![None, Some(1), Some(2)]);
}

#[test]
fn group_key_labels_match_r_printing() {
    assert_eq!(GroupKey::Str("a".into()).label(), "a");
    assert_eq!(GroupKey::Int(-3).label(), "-3");
    assert_eq!(GroupKey::Bool(true).label(), "TRUE");
    assert_eq!(GroupKey::Bool(false).label(), "FALSE");
    assert_eq!(GroupKey::Na.label(), "NA");
    assert_eq!(GroupKey::Na.to_string(), "NA");
}

#[test]
fn tuple_key_labels_join_with_dot() {
    let key = GroupKey::Tuple(vec![
        GroupKey::Str("a".into()),
        GroupKey::Int(2),
        GroupKey::Real(RealKey::new(2.5, "2.5")),
        GroupKey::Bool(true),
        GroupKey::Na,
    ]);
    assert_eq!(key.label(), "a.2.2.5.TRUE.NA");
    assert_eq!(key.to_string(), "a.2.2.5.TRUE.NA");
}

fn hash_of(key: &RealKey) -> u64 {
    use std::hash::{BuildHasher, BuildHasherDefault};
    BuildHasherDefault::<std::collections::hash_map::DefaultHasher>::default().hash_one(key)
}

#[test]
fn real_key_equality_follows_vctrs() {
    // -0 and 0 are one key (and hash alike).
    let neg_zero = RealKey::new(-0.0, "0");
    let zero = RealKey::new(0.0, "0");
    assert_eq!(neg_zero, zero);
    assert_eq!(hash_of(&neg_zero), hash_of(&zero));
    assert!(neg_zero.value().is_sign_positive());

    // Every NaN is one key, stored as the canonical positive NaN —
    // including x86's negative `0/0` NaN.
    let nan = RealKey::new(f64::NAN, "NaN");
    let neg_nan = RealKey::new(f64::from_bits(0xFFF8_0000_0000_0000), "NaN");
    assert_eq!(nan, neg_nan);
    assert_eq!(hash_of(&nan), hash_of(&neg_nan));
    assert_eq!(neg_nan.value().to_bits(), CANONICAL_NAN_BITS);
    assert!(!nan.value().is_na());

    // The label plays no part in equality; distinct values differ.
    assert_eq!(RealKey::new(1.5, "x"), RealKey::new(1.5, "y"));
    assert_ne!(RealKey::new(1.5, "1.5"), RealKey::new(2.5, "2.5"));
}

#[test]
fn real_key_label_and_order() {
    let key = GroupKey::Real(RealKey::new(19724.0, "2024-01-02"));
    assert_eq!(key.label(), "2024-01-02");
    assert_eq!(key.to_string(), "2024-01-02");

    // Normalised values sort -Inf < numbers < Inf < NaN under total_cmp.
    let mut values: Vec<f64> = [f64::NAN, 1.0, f64::INFINITY, -0.0, f64::NEG_INFINITY]
        .into_iter()
        .map(normalize_real)
        .collect();
    values.sort_by(f64::total_cmp);
    assert_eq!(values[0], f64::NEG_INFINITY);
    assert_eq!(values[1].to_bits(), 0.0f64.to_bits());
    assert_eq!(values[2], 1.0);
    assert_eq!(values[3], f64::INFINITY);
    assert!(values[4].is_nan());
}

#[test]
fn malformed_factor_codes_report_every_bad_row() {
    crate::tests::with_r_thread(|| {
        let x = crate::r_str!(
            "structure(list(
            g = structure(c(1L, 0L, 3L, NA_integer_, -2L, 0L),
                          levels = c('a', 'b'), class = 'factor'),
            y = 1:6), class = 'data.frame', row.names = 1:6)"
        )
        .unwrap();
        let frame = unsafe { crate::OwnedProtect::new(x) };
        let df = DataFrame::from_sexp(frame.get()).unwrap();
        for cols in [&["g"][..], &["g", "y"][..]] {
            let Err(DataFrameError::Conversion(message)) = df.group_by_multi(cols) else {
                panic!("expected a factor conversion error");
            };
            assert_eq!(
                message,
                "cannot group by column 'g': factor code 0 outside 1..=2 (rows 2, 6); factor code 3 outside 1..=2 (row 3); factor code -2 outside 1..=2 (row 5)"
            );
        }
    });
}

#[test]
fn factor_groups_keep_unused_levels_and_missing_codes() {
    crate::tests::with_r_thread(|| {
        let x =
            crate::r_str!("factor(c('b', NA, 'a', 'b'), levels = c('b', 'unused', 'a'))").unwrap();
        let factor = unsafe { crate::OwnedProtect::new(x) };
        assert_eq!(
            factor_groups(factor.get(), "g").unwrap(),
            vec![
                (GroupKey::Str("b".into()), vec![0, 3]),
                (GroupKey::Str("unused".into()), vec![]),
                (GroupKey::Str("a".into()), vec![2]),
                (GroupKey::Na, vec![1]),
            ]
        );
    });
}

#[test]
fn factor_na_level_and_missing_codes_share_one_trailing_group() {
    crate::tests::with_r_thread(|| {
        let x = crate::r_str!(
            "structure(c(2L, NA_integer_, 1L, 2L, NA_integer_),
            levels = c('b', NA_character_, 'unused'), class = 'factor')"
        )
        .unwrap();
        let factor = unsafe { crate::OwnedProtect::new(x) };
        assert_eq!(
            factor_groups(factor.get(), "g").unwrap(),
            vec![
                (GroupKey::Str("b".into()), vec![2]),
                (GroupKey::Str("unused".into()), vec![]),
                (GroupKey::Na, vec![0, 1, 3, 4]),
            ]
        );
        let x = crate::r_str!("addNA(factor(character()))").unwrap();
        let empty = unsafe { crate::OwnedProtect::new(x) };
        assert_eq!(
            factor_groups(empty.get(), "g").unwrap(),
            vec![(GroupKey::Na, vec![])]
        );
    });
}

#[test]
fn malformed_factor_levels_are_not_row_numbers() {
    crate::tests::with_r_thread(|| {
        let x = crate::r_str!(
            r#"local({
            bad <- rawToChar(as.raw(255L))
            Encoding(bad) <- 'bytes'
            structure(c(2L, 1L, 0L), levels = c('a', bad), class = 'factor')
        })"#
        )
        .unwrap();
        let factor = unsafe { crate::OwnedProtect::new(x) };
        let err = factor_groups(factor.get(), "g").unwrap_err();
        assert_eq!(
            err.to_string(),
            "cannot group by column 'g': factor code 0 outside 1..=2 (row 3); marked as bytes, not text (level 2)"
        );

        let x = crate::r_str!("structure(1L, levels = 1:2, class = 'factor')").unwrap();
        let factor = unsafe { crate::OwnedProtect::new(x) };
        let err = factor_groups(factor.get(), "g").unwrap_err();
        assert_eq!(
            err.to_string(),
            "cannot group by column 'g': factor levels must be character"
        );
    });
}

#[test]
fn factor_groups_decode_deferred_labels_and_keep_level_order() {
    crate::tests::with_r_thread(|| {
        let x = crate::r_str!(
            "structure(c(10L, 1L, 10L),
            levels = as.character(1:10), class = 'factor')"
        )
        .unwrap();
        let factor = unsafe { crate::OwnedProtect::new(x) };
        let groups = factor_groups(factor.get(), "g").unwrap();
        assert_eq!(groups.len(), 10);
        assert_eq!(groups[0], (GroupKey::Str("1".into()), vec![1]));
        assert_eq!(groups[9], (GroupKey::Str("10".into()), vec![0, 2]));
    });
}
