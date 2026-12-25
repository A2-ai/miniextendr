use super::*;

#[test]
fn integer_widening_advances_across_scratch_blocks() {
    crate::tests::with_r_thread(|| {
        let input = RVector::<i32>::from_fn(2 * BLOCK + 5, |i| {
            if [BLOCK, BLOCK + 1, 2 * BLOCK].contains(&i) {
                i32::R_NA
            } else {
                i32::try_from(i).unwrap()
            }
        })
        .unwrap();
        let mut out = [0.0; 2 * BLOCK + 1];
        // SAFETY: integer storage, rooted input and a valid range starting at 1.
        unsafe { <Option<i32> as map::Input>::fill(input.as_sexp(), 1, &mut out) }.unwrap();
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
