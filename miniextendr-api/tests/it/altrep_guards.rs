//! Guard selection must not silently disable the default data pointer.
use crate::r_test_utils;

use miniextendr_api::altrep_traits::{Altrep, AltrepGuard};
use miniextendr_api::gc_protect::OwnedProtect;
use miniextendr_api::{AltIntegerData, AltrepLen, IntoR};

#[derive(miniextendr_api::AltrepInteger)]
#[altrep(manual, rust_unwind, class = "GuardedPureIntegers")]
struct PureIntegers;

impl AltrepLen for PureIntegers {
    fn altrep_len(&self) -> usize {
        3
    }
}
impl AltIntegerData for PureIntegers {
    fn elt(&self, i: usize) -> i32 {
        [10, 20, 30][i]
    }
}

#[derive(miniextendr_api::AltrepInteger)]
#[altrep(manual, r#unsafe, class = "GuardedTrivialIntegers")]
struct TrivialIntegers;

impl AltrepLen for TrivialIntegers {
    fn altrep_len(&self) -> usize {
        3
    }
}
impl AltIntegerData for TrivialIntegers {
    fn elt(&self, _: usize) -> i32 {
        42
    }
}

#[test]
fn native_read_guards_keep_materializing_dataptr() {
    r_test_utils::with_r_thread(|| unsafe {
        assert_eq!(PureIntegers::GUARD, AltrepGuard::RustUnwind);
        assert_eq!(TrivialIntegers::GUARD, AltrepGuard::Unsafe);
        let pure = OwnedProtect::new(PureIntegers.into_sexp());
        let trivial = OwnedProtect::new(TrivialIntegers.into_sexp());
        let p = miniextendr_api::altrep_bridge::t_dataptr::<PureIntegers>(
            pure.get(),
            miniextendr_api::Rboolean::FALSE,
        );
        let q = miniextendr_api::altrep_bridge::t_dataptr::<TrivialIntegers>(
            trivial.get(),
            miniextendr_api::Rboolean::FALSE,
        );
        assert_eq!(
            std::slice::from_raw_parts(p.cast::<i32>(), 3),
            &[10, 20, 30]
        );
        assert_eq!(
            std::slice::from_raw_parts(q.cast::<i32>(), 3),
            &[42, 42, 42]
        );
    });
}

#[test]
fn trivial_and_pure_reads_report_the_borrow_conflict_to_r() {
    use miniextendr_api::TryFromSexp;
    use miniextendr_api::expression::RCall;

    r_test_utils::with_r_thread(|| unsafe {
        let pure = OwnedProtect::new(PureIntegers.into_sexp());
        let trivial = OwnedProtect::new(TrivialIntegers.into_sexp());
        let pure_owner = PureIntegersMut::try_from_sexp(pure.get()).unwrap();
        let trivial_owner = TrivialIntegersMut::try_from_sexp(trivial.get()).unwrap();
        {
            let _pure = pure_owner.borrow_mut();
            let _trivial = trivial_owner.borrow_mut();
            for x in [pure.get(), trivial.get()] {
                let error = RCall::new("length").arg(x).eval_base().unwrap_err();
                assert!(
                    error
                        .classes()
                        .iter()
                        .any(|c| c == "miniextendr_borrow_conflict"),
                    "{error:?}"
                );
            }
        }
        for x in [pure.get(), trivial.get()] {
            let len = OwnedProtect::new(RCall::new("length").arg(x).eval_base().unwrap());
            assert_eq!(i32::try_from_sexp(len.get()).unwrap(), 3);
        }
    });
}
