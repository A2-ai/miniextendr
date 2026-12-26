use super::*;

#[test]
fn integer_widening_advances_across_scratch_blocks() {
    crate::tests::with_r_thread(|| {
        let input = (0..2 * BLOCK + 5)
            .map(|i| {
                if [BLOCK, BLOCK + 1, 2 * BLOCK].contains(&i) {
                    i32::R_NA
                } else {
                    i32::try_from(i).unwrap()
                }
            })
            .collect::<RVector<i32>>();
        let mut out = [0.0; 2 * BLOCK + 1];
        // SAFETY: integer storage, rooted input and a valid range starting at 1.
        unsafe { <Option<i32> as map::Codec>::fill(input.as_sexp(), 1, &mut out) }.unwrap();
        for (i, slot) in out.into_iter().enumerate() {
            let n = input.get(i + 1).unwrap();
            if n.is_na() {
                assert!(slot.is_na());
            } else {
                assert_eq!(slot, f64::from(n));
            }
        }
    });
}

#[test]
fn ordered_positions_use_only_their_own_span_and_keep_empty_pages() {
    use selection::Rows;
    let end = usize::try_from(i32::MAX).unwrap();
    let start = end - 2048;
    let mut idx = (start..end)
        .filter(|&i| i % 3 != 1 && !(start + 480..start + 1600).contains(&i))
        .collect::<Vec<_>>();
    let rows = Rows::checked(&idx, end).unwrap();
    assert!(matches!(rows, Rows::Bitmap(_)));
    assert_eq!(rows.len(), idx.len());
    assert!(matches!(
        Rows::checked(&[0, 3, end - 1], end).unwrap(),
        Rows::Indexed(_)
    ));
    idx.swap(509, 510);
    assert!(matches!(
        Rows::checked(&idx, end).unwrap(),
        Rows::Indexed(_)
    ));
    idx[510] = idx[509];
    assert!(matches!(
        Rows::checked(&idx, end).unwrap(),
        Rows::Indexed(_)
    ));
}

#[test]
fn filter_tracks_the_span_of_matches_without_replaying_sparse_tails() {
    crate::tests::with_r_thread(|| {
        let x = (0..65536).collect::<RVector<i32>>();
        // A cluster, then a single isolated match, then enough matches in
        // the second cluster to justify filling the gap with empty pages.
        for tail in [0, 1, 2000] {
            let keep =
                |i| (1234..1800).contains(&i) && i % 3 != 1 || (62000..62000 + tail).contains(&i);
            let mut visits = 0;
            let rows = Rows::matching(&x, |&i| {
                visits += 1;
                keep(i)
            })
            .unwrap();
            assert_eq!(visits, x.len());
            assert_eq!(matches!(rows, Rows::Bitmap(_)), tail != 1);
            let expected = (0..65536).filter(|&i| keep(i)).collect::<Vec<_>>();
            let filtered = x.filter(|&i| keep(i)).unwrap();
            assert_eq!(filtered.try_copy(..).unwrap(), expected);
            for i in (0..expected.len()).rev().step_by(31) {
                assert_eq!(filtered.get(i).unwrap(), expected[i]);
            }
        }
    });
}
