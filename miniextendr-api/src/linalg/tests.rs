use super::{LinalgError, check_info, with_workspace};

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

#[test]
fn with_workspace_never_goes_below_the_documented_minimum() {
    let positive = |index| LinalgError::Singular { index };
    // (what the query answers, the length the second call must get)
    for (answer, want) in [(40.0, 40), (7.0, 10), (-2.0e9, 10)] {
        let mut seen = Vec::new();
        let status = with_workspace("DGEQP3", 10, positive, |work, &lwork| {
            seen.push((work.len(), lwork));
            work[0] = answer;
            0
        });
        assert_eq!(status, Ok(()));
        let len = usize::try_from(want).unwrap();
        assert_eq!(seen, [(1, -1), (len, want)]);
    }
}

#[test]
fn with_workspace_refuses_what_an_integer_cannot_hold() {
    let positive = |index| LinalgError::Singular { index };
    let invalid = Err(LinalgError::InvalidWorkspace { routine: "DGEQP3" });
    // A documented minimum that is too large: no call at all.
    let status = with_workspace("DGEQP3", usize::MAX, positive, |_, _| unreachable!());
    assert_eq!(status, invalid);
    // A query answer that is not a 32-bit integer: no second call.
    for answer in [f64::NAN, 1e12] {
        let mut calls = 0;
        let status = with_workspace("DGEQP3", 1, positive, |work, _| {
            calls += 1;
            work[0] = answer;
            0
        });
        assert_eq!((status, calls), (invalid.clone(), 1));
    }
}

#[test]
fn with_workspace_reports_info_of_either_call() {
    let positive = |index| LinalgError::Singular { index };
    for failing in [1, 2] {
        let mut calls = 0;
        let status = with_workspace("DGEQP3", 1, positive, |_, _| {
            calls += 1;
            if calls == failing { 3 } else { 0 }
        });
        assert_eq!(
            (status, calls),
            (Err(LinalgError::Singular { index: 3 }), failing)
        );
    }
}
