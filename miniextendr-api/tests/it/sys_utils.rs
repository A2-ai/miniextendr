//! Exercise the actual libR exports behind the short names in R_ext/Utils.h.

use crate::r_test_utils;

use miniextendr_api::{Rcomplex, sys};
use std::ffi::c_void;

#[test]
fn remapped_sorts() {
    r_test_utils::with_r_thread(|| unsafe {
        let mut values = [1., 3., 2.];
        let mut indices = [1, 2, 3];
        sys::Rf_revsort(values.as_mut_ptr(), indices.as_mut_ptr(), 3);
        assert_eq!(values, [3., 2., 1.]);
        assert_eq!(indices, [2, 3, 1]);

        sys::Rf_iPsort(indices.as_mut_ptr(), 3, 1);
        assert_eq!(indices[1], 2);

        sys::Rf_rPsort(values.as_mut_ptr(), 3, 0);
        assert_eq!(values[0], 1.);

        let mut z = [3., 1., 2.].map(|r| Rcomplex { r, i: -r });
        sys::Rf_cPsort(z.as_mut_ptr(), 3, 1);
        assert_eq!(z[1], Rcomplex { r: 2., i: -2. });
    });
}

#[cfg(any(r_4_5, feature = "nonapi"))]
#[test]
fn remapped_string_predicates() {
    r_test_utils::with_r_thread(|| unsafe {
        assert!(bool::from(sys::Rf_StringFalse(c"FALSE".as_ptr())));
        assert!(bool::from(sys::Rf_StringTrue(c"True".as_ptr())));
        assert!(bool::from(sys::Rf_isBlankString(c" \t".as_ptr())));
        assert!(!bool::from(sys::Rf_isBlankString(c"text".as_ptr())));
    });
}

#[test]
fn long_double_storage_is_opaque() {
    let _: unsafe extern "C-unwind" fn(usize) -> *mut c_void = sys::R_allocLD_unchecked;
    r_test_utils::with_r_thread(|| unsafe {
        let watermark = sys::vmaxget();
        let storage: *mut c_void = sys::R_allocLD(2);
        sys::vmaxset(watermark);
        assert!(!storage.is_null());
    });
}
