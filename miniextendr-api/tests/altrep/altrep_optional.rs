//! Missing values retain their representation when the owner moves into R.
use crate::r_test_utils;
use miniextendr_api::expression::{RCall, r_eval_str};
use miniextendr_api::{
    Altrep, IntoR, IntoRAltrep, IsNA, MatchArg, OwnedProtect, RFactor, RLogical, RNativeType,
    Rcomplex, SEXPTYPE, SexpExt, TryFromSexp, altrep_data1_as, sys,
};

#[derive(miniextendr_api::ExternalPtr)]
struct SampleBuffer(Option<Vec<i32>>);

#[miniextendr_api::miniextendr(env)]
impl SampleBuffer {
    #[miniextendr(prefer = "lazy")]
    pub fn take(&mut self) -> Option<Vec<i32>> {
        self.0.take()
    }
}

#[test]
fn lazy_method_moves_the_original_allocation_and_then_returns_null() {
    use miniextendr_api::{RVector, SEXP};

    let mut sample = SampleBuffer(Some(vec![2, 3, 5]));
    let values: Vec<i32> = sample.take().unwrap();
    let address = values.as_ptr().addr();
    // SAFETY: R runs both calls on the main thread. The receiver is protected
    // across them and the vector is rooted before any other R operation.
    r_test_utils::with_r_thread(move || unsafe {
        let owner = OwnedProtect::new(SampleBuffer(Some(values)).into_sexp());
        let result = C_altrep_SampleBuffer__take(SEXP::nil(), owner.get());
        let x = RVector::<i32>::try_from_sexp(result).unwrap();
        assert!(x.is_altrep());
        // A temporary read-back Vec can reuse the address of a freed owner.
        // Check R's own storage while the rooted vector is still alive.
        assert_eq!(sys::DATAPTR_RO(result).addr(), address);
        assert!(C_altrep_SampleBuffer__take(SEXP::nil(), owner.get()).is_nil());
        x.try_with_slice(|data| {
            assert_eq!(data.as_ptr().addr(), address);
            assert_eq!(data, [2, 3, 5]);
        })
        .unwrap();
    });
}

// Deliberately neither Copy nor Clone.
#[derive(Debug, PartialEq, RFactor)]
enum Grade {
    A,
    B,
}
#[derive(MatchArg)]
enum Mode {
    Fast,
    Safe,
}

fn assert_in_r(value: impl IntoR, code: &str) {
    // SAFETY: the tests run on R's thread, and the argument stays protected
    // through symbol installation, environment allocation and evaluation.
    unsafe {
        let x = OwnedProtect::new(value.into_sexp());
        assert!(x.get().is_altrep());
        let env = OwnedProtect::new(RCall::new("new.env").eval_base().unwrap());
        sys::Rf_defineVar(sys::Rf_install(c"x".as_ptr()), x.get(), env.get());
        r_eval_str(code, env.get()).unwrap();
    }
}

#[test]
fn optional_integers_follow_the_eager_rule_even_when_classes_alternate() {
    r_test_utils::with_r_thread(|| unsafe {
        for unchecked in [false, true] {
            for values in [
                vec![],
                vec![None],
                vec![Some(i32::MIN + 1), None],
                vec![None, Some(i32::MIN), Some(3), None],
                vec![Some(42)],
            ] {
                let expected = OwnedProtect::new(values.clone().into_sexp());
                let lazy = Altrep(values);
                let actual = OwnedProtect::new(if unchecked {
                    lazy.into_sexp_unchecked()
                } else {
                    lazy.into_sexp()
                });
                let x = actual.get();
                let y = expected.get();
                assert!(x.is_altrep());
                assert_eq!(x.type_of(), y.type_of());
                assert_eq!(x.len(), y.len());
                for i in 0..x.xlength() {
                    if y.type_of() == SEXPTYPE::REALSXP {
                        assert_eq!(x.real_elt(i).to_bits(), y.real_elt(i).to_bits());
                    } else {
                        assert_eq!(x.integer_elt(i), y.integer_elt(i));
                    }
                }
                assert!(sys::DATAPTR_OR_NULL(x).is_null());
            }
        }
        let wide = miniextendr_api::AltrepSexp::try_from(Altrep([None, Some(i32::MIN)])).unwrap();
        let x = OwnedProtect::new(wide.into_sexp());
        let mut region = [0.0; 2];
        assert_eq!(sys::REAL_GET_REGION(x.get(), 0, 2, region.as_mut_ptr()), 2);
        assert!(region[0].is_na());
        assert_eq!(region[1], f64::from(i32::MIN));
        assert!(sys::DATAPTR_OR_NULL(x.get()).is_null());
        assert_in_r(
            Altrep(vec![Some(1_i32), None].into_boxed_slice()),
            "alias <- x; x[2] <- 5L; stopifnot(identical(alias,c(1L,NA_integer_)), identical(unserialize(serialize(x,NULL)),c(1L,5L)))",
        );
    });
}

#[test]
fn moving_optional_values_keeps_sources_private_and_materializes_only_on_request() {
    r_test_utils::with_r_thread(|| unsafe {
        let data = vec![Some(1.0), None, Some(f64::NAN)];
        let ptr = data.as_ptr();
        let x = OwnedProtect::new(data.into_sexp_altrep());
        let source = altrep_data1_as::<Vec<Option<f64>>>(x.get()).unwrap();
        assert_eq!(source.borrow().as_ptr(), ptr);
        let mut buf = [0.; 3];
        assert_eq!(sys::REAL_GET_REGION(x.get(), 0, 3, buf.as_mut_ptr()), 3);
        assert_eq!(buf[0], 1.);
        assert!(buf[1].is_na());
        assert!(buf[2].is_nan() && !buf[2].is_na());
        assert!(sys::DATAPTR_OR_NULL(x.get()).is_null());
        let r = f64::dataptr_mut(x.get());
        assert_ne!(r.cast_const().cast::<Option<f64>>(), ptr);
        *r.add(1) = 8.;
        assert_eq!(x.get().real_elt(1), 8.);
        assert_eq!(source.borrow()[1], None);
        let logical = OwnedProtect::new(Altrep([Some(true), None, Some(false)]).into_sexp());
        assert_eq!(
            Vec::<Option<bool>>::try_from_sexp(logical.get()).unwrap(),
            [Some(true), None, Some(false)]
        );
        let flags = OwnedProtect::new(
            Altrep(vec![Some(RLogical::TRUE), None, Some(RLogical::NA)]).into_sexp(),
        );
        assert_eq!(flags.get().logical_elt(0), 1);
        assert_eq!(flags.get().logical_elt(1), i32::MIN);
        assert_eq!(flags.get().logical_elt(2), i32::MIN);
        let complex =
            OwnedProtect::new(Altrep([Some(Rcomplex { r: 1., i: 2. }), None]).into_sexp());
        assert_eq!(complex.get().complex_elt(0).i, 2.);
        assert!(complex.get().complex_elt(1).is_na());
    });
}

#[test]
fn factors_keep_levels_through_na_assignment_and_serialization() {
    r_test_utils::with_r_thread(|| {
        assert_in_r(
            Altrep(vec![Some(Grade::B), None, Some(Grade::A)]),
            "expected <- factor(c('B', NA, 'A'), levels=c('A','B'))
             stopifnot(identical(x,expected))
             alias <- x; x[3:1] <- x
             stopifnot(identical(alias,expected), identical(x,expected[3:1]))
             x[2] <- 'B'; gc()
             stopifnot(identical(unserialize(serialize(x,NULL)),factor(c('A','B','B'))))",
        );
        assert_in_r(
            Altrep(Vec::<Option<Grade>>::new()),
            "stopifnot(is.factor(x), identical(levels(x),c('A','B')),length(x)==0L)",
        );
        assert_in_r(
            Altrep([None::<Grade>]),
            "stopifnot(is.factor(x), is.na(x), identical(levels(x),c('A','B')))",
        );
        assert_in_r(
            Altrep(vec![Grade::A, Grade::B].into_boxed_slice()),
            "stopifnot(identical(x,factor(c('A','B'))))",
        );
    });
}

#[test]
fn missing_character_and_choice_elements_are_not_literal_na() {
    r_test_utils::with_r_thread(|| {
        assert_in_r(Altrep(vec![Some(Mode::Fast), None, Some(Mode::Safe)].into_boxed_slice()),
            "alias <- x; x[1L] <- NA_character_; x[2L] <- 'changed'
             stopifnot(identical(alias,c('Fast',NA,'Safe')),identical(unserialize(serialize(x,NULL)),c(NA,'changed','Safe')))");
        assert_in_r(
            Altrep([Some(String::from("NA")), None, Some(String::new())]),
            "stopifnot(identical(x,c('NA',NA_character_,'')))",
        );
        assert_in_r(
            Altrep([Mode::Fast, Mode::Safe]),
            "stopifnot(identical(x,c('Fast','Safe')))",
        );
    });
}

#[test]
fn shared_nullable_matrix() {
    use miniextendr_api::{RVector, RVectorElement, SexpError};
    use std::{rc::Rc, sync::Arc};

    fn check<T, S>(owner: S, expected: &[Option<T>], r: &str)
    where
        T: std::fmt::Debug + PartialEq,
        S: AsRef<[Option<T>]> + IntoRAltrep,
        Option<T>: RVectorElement,
        RVector<Option<T>>: TryFrom<S, Error = SexpError>,
    {
        let address = owner.as_ref().as_ptr();
        let x = RVector::<Option<T>>::try_from(owner).unwrap();
        assert!(x.is_altrep());
        assert_eq!(x.get(1).unwrap(), None);
        assert_eq!(x.get(0).unwrap(), expected[0]);
        x.try_with_slice(|s| assert_eq!(s.as_ptr(), address))
            .unwrap();
        // SAFETY: R runs on the main thread; both headers are rooted for
        // the callback. A duplicate shares the owner, not R's edits.
        unsafe {
            assert!(sys::DATAPTR_OR_NULL(x.as_sexp()).is_null());
            let y = RVector::<Option<T>>::try_from_sexp(sys::Rf_duplicate(x.as_sexp())).unwrap();
            assert!(y.is_altrep());
            y.try_with_slice(|s| assert_eq!(s.as_ptr(), address))
                .unwrap();
            assert!(sys::DATAPTR_OR_NULL(x.as_sexp()).is_null());
            assert_in_r(
                y,
                &format!(
                    "expected <- {r}; before <- x; x[2] <- x[1];
                 stopifnot(identical(before, expected), identical(x, expected[c(1,1)]),
                           identical(unserialize(serialize(before, NULL)), expected),
                           identical(unserialize(serialize(x, NULL)), x))"
                ),
            );
        }
        x.try_with_slice(|s| assert_eq!(s, expected)).unwrap();
    }

    r_test_utils::with_r_thread(|| {
        macro_rules! owners {
            ($t:ty, $value:expr, $r:literal) => {{
                static VALUES: &[Option<$t>] = &[Some($value), None];
                check(Rc::from(VALUES), VALUES, $r);
                check(Arc::from(VALUES), VALUES, $r);
                check(VALUES, VALUES, $r);
            }};
        }
        owners!(i32, 7, "c(7L, NA_integer_)");
        owners!(i32, i32::MIN, "c(-2147483648, NA_real_)");
        owners!(f64, 1.25, "c(1.25, NA_real_)");
        owners!(bool, true, "c(TRUE, NA)");
        owners!(RLogical, RLogical::FALSE, "c(FALSE, NA)");
        owners!(Rcomplex, Rcomplex { r: 1., i: 2. }, "c(1+2i, NA_complex_)");
        owners!(String, String::new(), "c('', NA_character_)");
    });
}

#[test]
fn shared_nullable_writable_cache_supersedes_the_source() {
    use miniextendr_api::RVector;
    use std::sync::Arc;

    r_test_utils::with_r_thread(|| unsafe {
        let original: Arc<[_]> = Arc::from([Some(f64::NAN), None, Some(2.)]);
        let weak = Arc::downgrade(&original);
        let x = RVector::<Option<f64>>::try_from(original).unwrap();
        let value = x.get(0).unwrap().unwrap();
        assert!(value.is_nan() && !value.is_na());
        assert_eq!(x.get(1).unwrap(), None);
        *f64::dataptr_mut(x.as_sexp()).add(1) = 8.;
        let y = RVector::<Option<f64>>::try_from_sexp(sys::Rf_duplicate(x.as_sexp())).unwrap();
        *f64::dataptr_mut(y.as_sexp()).add(1) = 9.;
        x.try_with_slice(|s| assert_eq!(s[1], Some(8.))).unwrap();
        y.try_with_slice(|s| assert_eq!(s[1], Some(9.))).unwrap();
        drop(x);
        sys::R_gc();
        assert_eq!(weak.upgrade().unwrap()[1], None);
        drop(y);
        sys::R_gc();
        assert!(weak.upgrade().is_none());
    });
}

#[test]
fn shared_nullable_strings_survive_gc_and_rds() {
    use std::rc::Rc;

    r_test_utils::with_r_thread(|| {
        let source: Rc<[_]> =
            Rc::from([Some(String::from("café")), None, Some(String::from("last"))]);
        let weak = Rc::downgrade(&source);
        assert_in_r(
            Altrep(source),
            "con <- rawConnection(raw(), 'w')
             gctorture(TRUE)
             tryCatch({
               stopifnot(identical(x[[1]], 'café'))
               alias <- x; x[2] <- 'edited'
               saveRDS(list(alias, x), con)
             }, finally = gctorture(FALSE))
             input <- rawConnection(rawConnectionValue(con)); close(con)
             restored <- readRDS(input); close(input)
             stopifnot(identical(restored, list(c('café', NA_character_, 'last'),
                                               c('café', 'edited', 'last'))))",
        );
        unsafe { sys::R_gc() };
        assert!(weak.upgrade().is_none());
    });
}
