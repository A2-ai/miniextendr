use super::{LinalgError, dsyev_status};

#[test]
fn dsyev_status_distinguishes_nonconvergence_from_invalid_arguments() {
    assert_eq!(dsyev_status(0), Ok(()));
    assert_eq!(
        dsyev_status(2),
        Err(LinalgError::NonConvergence { remaining: 2 })
    );
    assert_eq!(
        dsyev_status(-8),
        Err(LinalgError::InvalidArgument {
            routine: "DSYEV",
            position: 8
        })
    );
}
