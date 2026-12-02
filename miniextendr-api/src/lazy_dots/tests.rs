//! The dot-type mapping `LazyDots` reads R 4.6's `R_GetDotType()` through.
//! Pure Rust, no R: a code a later R might add can't be produced from R, so
//! the mapping is checked directly.
#![cfg(r_4_6)]

use super::*;

#[test]
fn the_four_codes_map_to_their_types() {
    assert_eq!(
        DotType::from_code(crate::sys::R_DotTypeValue),
        DotType::Value
    );
    assert_eq!(
        DotType::from_code(crate::sys::R_DotTypeMissing),
        DotType::Missing
    );
    assert_eq!(
        DotType::from_code(crate::sys::R_DotTypeDelayed),
        DotType::Delayed
    );
    assert_eq!(
        DotType::from_code(crate::sys::R_DotTypeForced),
        DotType::Forced
    );
}

#[test]
fn the_constants_are_rinternals_values() {
    // `typedef enum { R_DotTypeValue, R_DotTypeMissing, R_DotTypeDelayed,
    // R_DotTypeForced } R_DotType_t;` in R 4.6's Rinternals.h.
    assert_eq!(
        [
            crate::sys::R_DotTypeValue,
            crate::sys::R_DotTypeMissing,
            crate::sys::R_DotTypeDelayed,
            crate::sys::R_DotTypeForced,
        ],
        [0, 1, 2, 3],
    );
}

#[test]
fn any_other_code_is_unrecognized_and_kept() {
    for code in [4, 5, -1, c_int::MAX, c_int::MIN] {
        assert_eq!(DotType::from_code(code), DotType::Unrecognized(code));
    }
}
