//! Public L-BFGS-B adapter on the embedded R thread. The raw ABI tests in
//! `lbfgsb.rs` also cover the invalid nbd codes a Bound cannot express.

use crate::r_test_utils;

use miniextendr_api::optim::{
    Bound, LbfgsbError, LbfgsbOptions, LbfgsbResult, LbfgsbStatus, lbfgsb,
};
use miniextendr_api::{OwnedProtect, r_str, sys};
use std::panic::{AssertUnwindSafe, catch_unwind};

fn solve(
    x0: &[f64],
    bounds: &[Bound],
    options: LbfgsbOptions,
) -> Result<LbfgsbResult, LbfgsbError> {
    lbfgsb(
        |x| x.iter().map(|x| (x - 3.0).powi(2)).sum(),
        |x, g| {
            for (g, x) in g.iter_mut().zip(x) {
                *g = 2.0 * (x - 3.0);
            }
        },
        x0,
        bounds,
        options,
    )
}

#[test]
fn bounds_counts_and_limits() {
    r_test_utils::with_r_thread(|| {
        let start = [0.0; 5];
        let bounds = [
            Bound::Free,
            Bound::Upper(2.0),
            Bound::Lower(4.0),
            Bound::Both(-2.0, 1.0),
            Bound::Fixed(5.0),
        ];
        let before = unsafe { sys::vmaxget() };
        let fit = solve(&start, &bounds, Default::default()).unwrap();
        assert_eq!(unsafe { sys::vmaxget() }, before);
        assert_eq!(fit.status, LbfgsbStatus::Converged);
        assert!(fit.message.starts_with("CONVERGENCE"));
        assert_eq!(fit.fncount, fit.grcount);
        assert!(fit.fncount > 0);
        assert_eq!(start, [0.0; 5]);
        for (x, expected) in fit.par.iter().zip([3.0, 2.0, 4.0, 1.0, 5.0]) {
            assert!((x - expected).abs() < 1e-6);
        }
        assert!((fit.value - 10.0).abs() < 1e-10);

        let limited = solve(
            &[10.0],
            &[Bound::Free],
            LbfgsbOptions {
                maxit: 0,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(limited.status, LbfgsbStatus::MaxIter);
        assert_eq!(limited.message, "NEW_X");

        let mut calls = 0;
        let empty = lbfgsb(
            |x| {
                calls += 1;
                assert!(x.is_empty());
                7.0
            },
            |_, _| panic!("R must not ask for a gradient"),
            &[],
            &[],
            Default::default(),
        )
        .unwrap();
        assert_eq!(calls, 1);
        assert!(empty.par.is_empty());
        assert_eq!(empty.value, 7.0);
        assert_eq!((empty.fncount, empty.grcount), (1, 0));
        assert_eq!(empty.status, LbfgsbStatus::Converged);
        assert_eq!(empty.message, "NOTHING TO DO");
    });
}

#[test]
fn invalid_inputs_are_refused_before_evaluation() {
    r_test_utils::with_r_thread(|| {
        let check = |x: &[f64], bounds: &[Bound], options| {
            lbfgsb(
                |_| panic!("invalid input reached R"),
                |_, _| unreachable!(),
                x,
                bounds,
                options,
            )
            .unwrap_err()
        };
        let default = LbfgsbOptions::default();
        for options in [
            LbfgsbOptions { m: 0, ..default },
            LbfgsbOptions {
                nreport: 0,
                ..default
            },
            LbfgsbOptions {
                maxit: -1,
                ..default
            },
            LbfgsbOptions {
                maxit: i32::MAX,
                ..default
            },
            LbfgsbOptions {
                trace: 7,
                ..default
            },
            LbfgsbOptions {
                factr: -1.0,
                ..default
            },
            LbfgsbOptions {
                pgtol: f64::NAN,
                ..default
            },
            LbfgsbOptions {
                m: i32::MAX,
                ..default
            },
        ] {
            assert!(matches!(
                check(&[1.0], &[Bound::Free], options),
                LbfgsbError::InvalidInput(_)
            ));
        }
        assert!(matches!(
            check(&[1.0], &[], default),
            LbfgsbError::InvalidInput(_)
        ));
        let bad = check(
            &[0.0, 0.0, f64::NAN, 1.0],
            &[
                Bound::Both(2.0, 1.0),
                Bound::Lower(f64::INFINITY),
                Bound::Free,
                Bound::Fixed(1.0),
            ],
            default,
        );
        assert!(matches!(bad, LbfgsbError::InvalidCoordinates(v) if v == [1, 2, 3]));
    });
}

#[test]
fn callback_failures_stop_user_calls_and_release_workspace() {
    r_test_utils::with_r_thread(|| {
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut calls = 0;
            let fit = lbfgsb(
                |_| {
                    calls += 1;
                    value
                },
                |_, _| panic!("gradient after failure"),
                &[1.0],
                &[Bound::Free],
                Default::default(),
            );
            assert!(matches!(fit, Err(LbfgsbError::NonFiniteObjective)));
            assert_eq!(calls, 1);
        }
        assert!(matches!(
            lbfgsb(
                |_| f64::NAN,
                |_, _| unreachable!(),
                &[],
                &[],
                Default::default()
            ),
            Err(LbfgsbError::NonFiniteObjective)
        ));
        for write_inf in [true, false] {
            let fit = lbfgsb(
                |_| 0.0,
                |_, g| {
                    if write_inf {
                        g[0] = f64::INFINITY
                    }
                },
                &[0.0],
                &[Bound::Free],
                Default::default(),
            );
            assert!(matches!(fit, Err(LbfgsbError::NonFiniteGradient)));
        }

        for panic_in_objective in [true, false] {
            let (mut f_calls, mut g_calls) = (0, 0);
            let before = unsafe { sys::vmaxget() };
            let panic = catch_unwind(AssertUnwindSafe(|| {
                lbfgsb(
                    |_| {
                        f_calls += 1;
                        if panic_in_objective {
                            std::panic::panic_any(19u32);
                        }
                        1.0
                    },
                    |_, _| {
                        g_calls += 1;
                        std::panic::panic_any(29u32);
                    },
                    &[1.0],
                    &[Bound::Free],
                    Default::default(),
                )
            }))
            .unwrap_err();
            assert_eq!(unsafe { sys::vmaxget() }, before);
            assert_eq!(
                panic.downcast_ref::<u32>(),
                Some(if panic_in_objective { &19 } else { &29 })
            );
            assert_eq!((f_calls, g_calls), (1, i32::from(!panic_in_objective)));
        }

        let fit = lbfgsb(
            |_| {
                assert!(matches!(
                    solve(&[0.0; 3], &[Bound::Free; 3], Default::default()),
                    Err(LbfgsbError::RecursiveCall)
                ));
                1.0
            },
            |_, g| g.fill(0.0),
            &[1.0],
            &[Bound::Free],
            Default::default(),
        )
        .unwrap();
        assert_eq!(fit.status, LbfgsbStatus::Converged);
    });
}

#[test]
fn standalone_r_error_and_off_thread_call() {
    r_test_utils::with_r_thread(|| {
        // Simulate an R error in the native routine with a stack-only callback.
        // The expression and all Rust owners stay outside the guarded C call.
        let expr = r_str!("quote(stop('optimizer callback failed'))").unwrap();
        let expr = unsafe { OwnedProtect::new(expr) };
        let before = unsafe { sys::vmaxget() };
        let result = lbfgsb(
            |_| {
                unsafe { sys::Rf_eval(expr.get(), sys::R_BaseEnv) };
                0.0
            },
            |_, _| unreachable!(),
            &[1.0],
            &[Bound::Free],
            Default::default(),
        );
        let Err(LbfgsbError::R(error)) = result else {
            panic!("{result:?}")
        };
        assert_eq!(error.message(), "optimizer callback failed");
        assert_eq!(unsafe { sys::vmaxget() }, before);
        assert!(solve(&[0.0], &[Bound::Free], Default::default()).is_ok());
        let child = std::thread::spawn(|| {
            let _ = solve(&[0.0], &[Bound::Free], Default::default());
        });
        assert!(child.join().is_err());
    });
}
