use super::{LinalgError, check_info};

#[test]
fn check_info_separates_failures_from_invalid_arguments() {
    let positive = |index| LinalgError::Singular { index };
    assert_eq!(check_info("DGESV", 0, positive), Ok(()));
    assert_eq!(
        check_info("DGESV", 2, positive),
        Err(LinalgError::Singular { index: 2 })
    );
    assert_eq!(
        check_info("DGESV", -8, positive),
        Err(LinalgError::InvalidArgument {
            routine: "DGESV",
            position: 8
        })
    );
}
