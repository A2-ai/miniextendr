//! Integration tests for TryFromSexp conversions.

use crate::r_test_utils;

use miniextendr_api::TryFromRoot;

use miniextendr_api::altrep_traits::{NA_INTEGER, NA_LOGICAL, NA_REAL};
use miniextendr_api::coerce::Coerced;
use miniextendr_api::condition::ConditionParent;
use miniextendr_api::from_r::{SexpError, TryFromSexp};
use miniextendr_api::prelude::{IntoR, SEXP, SexpExt};
use miniextendr_api::sys::{Rf_allocVector, Rf_protect, Rf_unprotect};
use miniextendr_api::{AsDenseNumericVec, AsInteger, AsNumeric, R_xlen_t, SEXPTYPE};
use std::collections::{BTreeSet, HashSet};

// A provider that signals a classed R condition when its Elt callback runs.
#[derive(miniextendr_api::AltrepInteger)]
#[altrep(manual, class = "EmbeddedFailingScalar")]
struct EmbeddedFailingScalar;

impl miniextendr_api::altrep_data::AltrepLen for EmbeddedFailingScalar {
    fn altrep_len(&self) -> usize {
        1
    }
}

impl miniextendr_api::altrep_data::AltIntegerData for EmbeddedFailingScalar {
    fn elt(&self, _: usize) -> i32 {
        miniextendr_api::error!(class = "embedded_scalar_error", "embedded element failed")
    }
}

#[test]
fn embedded_numeric_reads_return_a_provider_error_without_an_mx_boundary() {
    r_test_utils::with_r_thread(|| unsafe {
        let root =
            miniextendr_api::gc_protect::OwnedProtect::new(EmbeddedFailingScalar.into_sexp());
        for result in [
            i32::try_from_sexp(root.get()).expect_err("an Elt error"),
            i32::try_from_sexp_unchecked(root.get()).expect_err("an Elt error"),
            AsNumeric::try_from_sexp(root.get()).expect_err("an Elt error"),
            AsInteger::try_from_sexp(root.get()).expect_err("an Elt error"),
            AsDenseNumericVec::try_from_sexp(root.get()).expect_err("a region error"),
        ] {
            let SexpError::Condition(error) = result else {
                panic!("expected the provider's condition, got {result:?}");
            };
            // R's message; R's classes belong with R's condition object, not
            // on the condition miniextendr would build from this error. The
            // object itself is the error's cause.
            assert_eq!(error.message_str(), "embedded element failed");
            assert!(error.classes().is_empty(), "{:?}", error.classes());
            let Some(ConditionParent::R(cause)) = error.parent() else {
                panic!(
                    "expected R's condition as the cause, got {:?}",
                    error.parent()
                );
            };
            assert_eq!(cause.message(), "embedded element failed");
            assert_eq!(cause.classes()[0], "embedded_scalar_error");
        }
    });
}

#[test]
fn matrix_metadata_unwinds_owners_and_preserves_provider_errors() {
    use miniextendr_api::{Preserved, RMatrix, Rboolean, sys};
    use std::cell::Cell;
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, Ordering};

    static FAIL_LENGTH: AtomicBool = AtomicBool::new(false);

    // A foreign-style provider: the Length method exits directly through R.
    // Keep working even when R has already requested the dimension buffer.
    unsafe extern "C-unwind" fn length(x: SEXP) -> R_xlen_t {
        if FAIL_LENGTH.swap(false, Ordering::Relaxed) {
            unsafe { sys::Rf_eval(sys::R_altrep_data2(x), sys::R_GlobalEnv) };
        }
        2
    }
    unsafe extern "C-unwind" fn dataptr(x: SEXP, _: Rboolean) -> *mut c_void {
        unsafe { <i32 as miniextendr_api::RNativeType>::dataptr_mut(sys::R_altrep_data1(x)).cast() }
    }
    struct Witness<'a>(&'a Cell<bool>);
    impl Drop for Witness<'_> {
        fn drop(&mut self) {
            self.0.set(true);
        }
    }

    // Model the generated wrapper inside an R error catcher. A missed inner
    // bridge still reaches the catcher, but skips the Rust witness.
    unsafe extern "C-unwind" fn read_length(data: *mut c_void) {
        let (matrix, dropped) = unsafe { &*data.cast::<(RMatrix<i32>, Cell<bool>)>() };
        miniextendr_api::unwind_protect::with_r_unwind_protect_or_raise(
            || {
                let _witness = Witness(dropped);
                RMatrix::<i32>::try_from_sexp(matrix.as_sexp())
                    .unwrap()
                    .is_empty()
            },
            None,
        );
    }
    unsafe extern "C-unwind" {
        fn R_ToplevelExec(
            f: unsafe extern "C-unwind" fn(*mut c_void),
            data: *mut c_void,
        ) -> Rboolean;
    }
    r_test_utils::with_r_thread(|| unsafe {
        let class = sys::altrep::R_make_altinteger_class(
            c"MatrixMetadataInts".as_ptr(),
            c"miniextendr_test".as_ptr(),
            miniextendr_api::altrep_dll_info(),
        );
        class.set_length_method(Some(length));
        class.set_dataptr_method(Some(dataptr));
        let backing = Preserved::new([1_i32, 2]);
        let signal = Preserved::new(miniextendr_api::r_eval_str_global(
            "quote(stop(errorCondition('length failed', class='matrix_length_error', detail=42L)))",
        ).unwrap());
        let provider = Preserved::new(class.new_altrep(backing.as_sexp(), signal.as_sexp()));
        provider.as_sexp().set_dim(backing.as_sexp());
        let matrix = RMatrix::<i32>::try_from_sexp(provider.as_sexp()).unwrap();

        FAIL_LENGTH.store(true, Ordering::Relaxed);
        assert_eq!(matrix.len(), 2); // cached metadata does not reenter R
        let Err(SexpError::Condition(error)) = RMatrix::<i32>::try_from_sexp(matrix.as_sexp())
        else {
            panic!("expected a length error at admission")
        };
        let Some(ConditionParent::R(err)) = error.parent() else {
            panic!("expected the R length condition")
        };
        assert_eq!(err.classes()[0], "matrix_length_error");
        assert_eq!(err.message(), "length failed");

        FAIL_LENGTH.store(true, Ordering::Relaxed);
        let mut call = (matrix, Cell::new(false));
        assert_eq!(
            R_ToplevelExec(read_length, (&raw mut call).cast()),
            Rboolean::FALSE
        );
        assert!(call.1.get());
        assert_eq!(call.0.len(), 2);

        // Rf_dimgets may materialize the integer dim to validate it. It keeps
        // the very same ALTREP object, whose Length method can still fail.
        let ordinary = Preserved::new([10_i32, 20]);
        ordinary.as_sexp().set_dim(provider.as_sexp());
        assert_eq!(ordinary.as_sexp().get_dim(), provider.as_sexp());
        let view = RMatrix::<i32>::try_from_sexp(ordinary.as_sexp()).unwrap();
        FAIL_LENGTH.store(true, Ordering::Relaxed);
        assert_eq!(view.dims(), [1, 2]);
        let Err(SexpError::Condition(error)) = RMatrix::<i32>::try_from_sexp(ordinary.as_sexp())
        else {
            panic!("expected a condition from dimension rank admission");
        };
        assert_eq!(error.message_str(), "length failed");
        assert!(error.classes().is_empty(), "{:?}", error.classes());
        let Some(ConditionParent::R(cause)) = error.parent() else {
            panic!(
                "expected R's condition as the cause, got {:?}",
                error.parent()
            );
        };
        assert_eq!(
            cause.classes(),
            ["matrix_length_error", "error", "condition"]
        );
    });
}

#[test]
fn standalone_matrix_cell_and_column_return_provider_conditions() {
    use miniextendr_api::{Preserved, RMatrix, sys};
    use std::sync::atomic::{AtomicBool, Ordering};

    static FAIL_NEXT: AtomicBool = AtomicBool::new(false);

    unsafe extern "C-unwind" fn length(_: SEXP) -> R_xlen_t {
        1
    }
    unsafe extern "C-unwind" fn elt(x: SEXP, _: R_xlen_t) -> f64 {
        if FAIL_NEXT.swap(false, Ordering::Relaxed) {
            unsafe { sys::Rf_eval(sys::R_altrep_data1(x), sys::R_GlobalEnv) };
        }
        17.0
    }

    r_test_utils::with_r_thread(|| unsafe {
        let class = sys::altrep::R_make_altreal_class(
            c"StandaloneMatrixReal".as_ptr(),
            c"miniextendr_test".as_ptr(),
            miniextendr_api::altrep_dll_info(),
        );
        class.set_length_method(Some(length));
        // R's default real Get_region reads through this same Elt callback.
        class.set_real_elt_method(Some(elt));
        let signal = Preserved::new(
            miniextendr_api::r_eval_str_global(
                "quote(stop(errorCondition('matrix read failed', class='matrix_read_error')))",
            )
            .unwrap(),
        );
        let provider = Preserved::new(class.new_altrep(signal.as_sexp(), SEXP::nil()));
        let shape = Preserved::new([1_i32, 1]);
        provider.as_sexp().set_dim(shape.as_sexp());
        let matrix = RMatrix::<f64>::try_from_sexp(provider.as_sexp()).unwrap();

        FAIL_NEXT.store(true, Ordering::Relaxed);
        let Err(SexpError::Condition(error)) = matrix.get([0, 0]) else {
            panic!("expected a provider condition from a cell")
        };
        assert_eq!(error.message_str(), "matrix read failed");
        assert_eq!(matrix.get([0, 0]).unwrap(), 17.0);

        FAIL_NEXT.store(true, Ordering::Relaxed);
        let Err(SexpError::Condition(error)) = matrix.column(0).unwrap().try_copy_to_r() else {
            panic!("standalone column read should return a provider condition");
        };
        assert_eq!(error.message_str(), "matrix read failed");
        assert!(error.classes().is_empty(), "{:?}", error.classes());
        let Some(ConditionParent::R(cause)) = error.parent() else {
            panic!(
                "expected R's condition as the cause, got {:?}",
                error.parent()
            );
        };
        assert_eq!(cause.classes(), ["matrix_read_error", "error", "condition"]);
        let column = matrix.column(0).unwrap().try_copy_to_r().unwrap();
        assert_eq!(column.get(0).unwrap(), 17.0);
    });
}

#[test]
fn matrix_columns_of_every_native_type_copy_through_regions() {
    use miniextendr_api::{Preserved, RLogical, RMatrix, RNativeType, Rcomplex, sys};
    use std::os::raw::c_int;

    // 300-by-2 providers with an Elt method and no Dataptr: the second column
    // arrives through R's default Get_region, a 256- then a 44-element read.
    const ROWS: R_xlen_t = 300;
    unsafe extern "C-unwind" fn length(_: SEXP) -> R_xlen_t {
        2 * ROWS
    }
    fn small(i: R_xlen_t) -> i32 {
        i32::try_from(i).unwrap()
    }
    unsafe extern "C-unwind" fn integer(_: SEXP, i: R_xlen_t) -> c_int {
        small(i)
    }
    unsafe extern "C-unwind" fn logical(_: SEXP, i: R_xlen_t) -> c_int {
        [0, 1, NA_LOGICAL][usize::try_from(i % 3).unwrap()]
    }
    unsafe extern "C-unwind" fn raw(_: SEXP, i: R_xlen_t) -> u8 {
        u8::try_from(i % 256).unwrap()
    }
    unsafe extern "C-unwind" fn complex(_: SEXP, i: R_xlen_t) -> Rcomplex {
        Rcomplex {
            r: f64::from(small(i)),
            i: -f64::from(small(i)),
        }
    }

    unsafe fn second_column<T: RNativeType + miniextendr_api::RVectorElement>(
        provider: SEXP,
    ) -> Vec<T> {
        let provider = Preserved::new(provider);
        let shape = Preserved::new([300_i32, 2]);
        provider.as_sexp().set_dim(shape.as_sexp());
        assert!(unsafe { T::dataptr_or_null(provider.as_sexp()) }.is_null());
        let matrix = RMatrix::<T>::try_from_sexp(provider.as_sexp()).unwrap();
        let column = matrix.column(1).unwrap().try_copy_to_r().unwrap();
        assert_eq!(column.as_sexp().type_of(), T::SEXP_TYPE);
        assert!(column.as_sexp().get_dim().is_nil());
        unsafe { column.as_sexp().as_slice::<T>() }.to_vec()
    }

    r_test_utils::with_r_thread(|| unsafe {
        let info = miniextendr_api::altrep_dll_info();
        let pkg = c"miniextendr_test".as_ptr();
        let integer_class =
            sys::altrep::R_make_altinteger_class(c"RegionColumnInteger".as_ptr(), pkg, info);
        integer_class.set_length_method(Some(length));
        integer_class.set_integer_elt_method(Some(integer));
        let logical_class =
            sys::altrep::R_make_altlogical_class(c"RegionColumnLogical".as_ptr(), pkg, info);
        logical_class.set_length_method(Some(length));
        logical_class.set_logical_elt_method(Some(logical));
        let raw_class = sys::altrep::R_make_altraw_class(c"RegionColumnRaw".as_ptr(), pkg, info);
        raw_class.set_length_method(Some(length));
        raw_class.set_raw_elt_method(Some(raw));
        let complex_class =
            sys::altrep::R_make_altcomplex_class(c"RegionColumnComplex".as_ptr(), pkg, info);
        complex_class.set_length_method(Some(length));
        complex_class.set_complex_elt_method(Some(complex));

        let rows = ROWS..2 * ROWS;
        let nil = SEXP::nil();
        assert_eq!(
            second_column::<i32>(integer_class.new_altrep(nil, nil)),
            rows.clone().map(small).collect::<Vec<_>>()
        );
        let logicals = second_column::<RLogical>(logical_class.new_altrep(nil, nil));
        assert_eq!(
            logicals.iter().map(|x| x.to_i32()).collect::<Vec<_>>(),
            rows.clone().map(|i| logical(nil, i)).collect::<Vec<_>>()
        );
        assert_eq!(
            second_column::<u8>(raw_class.new_altrep(nil, nil)),
            rows.clone().map(|i| raw(nil, i)).collect::<Vec<_>>()
        );
        let complexes = second_column::<Rcomplex>(complex_class.new_altrep(nil, nil));
        assert_eq!(
            complexes.iter().map(|z| (z.r, z.i)).collect::<Vec<_>>(),
            rows.map(|i| (f64::from(small(i)), -f64::from(small(i))))
                .collect::<Vec<_>>()
        );

        // R's compact integer sequence keeps no buffer: its column is read
        // through the class's own Get_region, and the sequence stays compact.
        // The dim is set in place, as for the providers above: `structure()`
        // would return a wrapper, whose `Dataptr_or_null` expands shared
        // compact data from R 4.6.2.
        let compact = Preserved::new(miniextendr_api::r_eval_str_global("seq_len(600L)").unwrap());
        let shape = Preserved::new([300_i32, 2]);
        compact.as_sexp().set_dim(shape.as_sexp());
        assert!(compact.as_sexp().is_altrep());
        assert!(
            i32::dataptr_or_null(compact.as_sexp()).is_null(),
            "R expanded the compact sequence before the copy"
        );
        let matrix = RMatrix::<i32>::try_from_sexp(compact.as_sexp()).unwrap();
        let column = matrix.column(1).unwrap().try_copy_to_r().unwrap();
        assert_eq!(
            column.as_sexp().as_slice::<i32>(),
            (301..=600).collect::<Vec<_>>().as_slice()
        );
        assert!(
            i32::dataptr_or_null(compact.as_sexp()).is_null(),
            "the column copy expanded the compact sequence"
        );
    });
}

// A genuinely unguarded native entry that R reaches through .Call(). Catch
// the old inherited-boundary unwind here so the regression itself can never
// unwind through R's evaluator.
unsafe extern "C-unwind" fn unguarded_scalar_probe(x: SEXP) -> SEXP {
    let result = std::panic::catch_unwind(|| i32::try_from_sexp(x));
    SEXP::scalar_logical(matches!(result, Ok(Err(SexpError::Condition(_)))))
}

#[test]
fn unguarded_r_reentry_cannot_resume_an_outer_rust_boundary() {
    use miniextendr_api::expression::RCall;
    use miniextendr_api::unwind_protect::with_r_unwind_protect;
    use miniextendr_api::{IntoR, OwnedProtect};

    r_test_utils::with_r_thread(|| unsafe {
        let value = OwnedProtect::new(EmbeddedFailingScalar.into_sexp());
        let address = OwnedProtect::new(miniextendr_api::sys::R_MakeExternalPtrFn(
            Some(std::mem::transmute::<
                unsafe extern "C-unwind" fn(SEXP) -> SEXP,
                unsafe extern "C-unwind" fn() -> *mut std::ffi::c_void,
            >(unguarded_scalar_probe)),
            miniextendr_api::sys::Rf_install(c"native symbol".as_ptr()),
            SEXP::nil(),
        ));
        let call = RCall::new(".Call").arg(address.get()).arg(value.get());
        let both_returned_errors = with_r_unwind_protect(
            || {
                let isolated = call.eval_base().unwrap().logical_elt(0);
                let with_handlers = call
                    .try_eval_with_handlers(miniextendr_api::sys::R_BaseEnv)
                    .unwrap()
                    .logical_elt(0);
                SEXP::scalar_logical(isolated == 1 && with_handlers == 1)
            },
            None,
        );
        assert_eq!(both_returned_errors.logical_elt(0), 1);
    });
}

#[test]
fn native_scalars_read_an_element_only_altrep() {
    use miniextendr_api::{Preserved, RLogical, Rcomplex, sys};
    use std::os::raw::c_int;

    // Length-one classes with an Elt method and no Dataptr: R's default
    // Dataptr refuses them, so only an element read converts them.
    unsafe extern "C-unwind" fn length(_: SEXP) -> R_xlen_t {
        1
    }
    unsafe extern "C-unwind" fn real(_: SEXP, _: R_xlen_t) -> f64 {
        2.5
    }
    unsafe extern "C-unwind" fn logical(_: SEXP, _: R_xlen_t) -> c_int {
        1
    }
    unsafe extern "C-unwind" fn raw(_: SEXP, _: R_xlen_t) -> u8 {
        7
    }
    unsafe extern "C-unwind" fn complex(_: SEXP, _: R_xlen_t) -> Rcomplex {
        Rcomplex { r: 1.0, i: -1.0 }
    }

    r_test_utils::with_r_thread(|| unsafe {
        let info = miniextendr_api::altrep_dll_info();
        let pkg = c"miniextendr_test".as_ptr();
        let real_class = sys::altrep::R_make_altreal_class(c"ElementOnlyReal".as_ptr(), pkg, info);
        real_class.set_length_method(Some(length));
        real_class.set_real_elt_method(Some(real));
        let logical_class =
            sys::altrep::R_make_altlogical_class(c"ElementOnlyLogical".as_ptr(), pkg, info);
        logical_class.set_length_method(Some(length));
        logical_class.set_logical_elt_method(Some(logical));
        let raw_class = sys::altrep::R_make_altraw_class(c"ElementOnlyRaw".as_ptr(), pkg, info);
        raw_class.set_length_method(Some(length));
        raw_class.set_raw_elt_method(Some(raw));
        let complex_class =
            sys::altrep::R_make_altcomplex_class(c"ElementOnlyComplex".as_ptr(), pkg, info);
        complex_class.set_length_method(Some(length));
        complex_class.set_complex_elt_method(Some(complex));

        let real_x = Preserved::new(real_class.new_altrep(SEXP::nil(), SEXP::nil()));
        let logical_x = Preserved::new(logical_class.new_altrep(SEXP::nil(), SEXP::nil()));
        let raw_x = Preserved::new(raw_class.new_altrep(SEXP::nil(), SEXP::nil()));
        let complex_x = Preserved::new(complex_class.new_altrep(SEXP::nil(), SEXP::nil()));

        assert_eq!(
            AsNumeric::try_from_sexp(real_x.as_sexp()).unwrap().0,
            Some(2.5)
        );
        assert_eq!(
            AsNumeric::try_from_sexp(logical_x.as_sexp()).unwrap().0,
            Some(1.0)
        );
        assert_eq!(
            AsInteger::try_from_sexp(logical_x.as_sexp()).unwrap().0,
            Some(1)
        );
        assert_eq!(f64::try_from_sexp(real_x.as_sexp()).unwrap(), 2.5);
        assert_eq!(f64::try_from_sexp_unchecked(real_x.as_sexp()).unwrap(), 2.5);
        assert_eq!(
            Option::<f64>::try_from_sexp(real_x.as_sexp()).unwrap(),
            Some(2.5)
        );
        assert_eq!(
            RLogical::try_from_sexp(logical_x.as_sexp()).unwrap(),
            RLogical::TRUE
        );
        assert!(bool::try_from_sexp(logical_x.as_sexp()).unwrap());
        assert_eq!(u8::try_from_sexp(raw_x.as_sexp()).unwrap(), 7);
        let z = Rcomplex::try_from_sexp(complex_x.as_sexp()).unwrap();
        assert_eq!((z.r, z.i), (1.0, -1.0));
    });
}

#[test]
fn integer_conversions_refuse_a_factor_but_not_another_class() {
    use miniextendr_api::{Preserved, RArray};
    use std::collections::VecDeque;

    fn is_factor_error<T>(result: Result<T, SexpError>) -> bool {
        matches!(result, Err(SexpError::InvalidValue(ref m)) if m == "got a factor")
    }

    r_test_utils::with_r_thread(|| unsafe {
        let eval = |code: &str| Preserved::new(miniextendr_api::r_eval_str_global(code).unwrap());
        for code in ["factor(c('b', 'a'))", "ordered(c('b', 'a'))"] {
            let f = eval(code);
            let x = f.as_sexp();
            let roots = miniextendr_api::ProtectScope::new();
            assert!(
                is_factor_error(<&[i32]>::try_from_root(roots.protect(x))),
                "{code}"
            );
            assert!(is_factor_error(<&[i32]>::try_from_sexp_unchecked(x)));
            assert!(is_factor_error(Vec::<i32>::try_from_sexp(x)));
            assert!(is_factor_error(Box::<[i32]>::try_from_sexp(x)));
            assert!(is_factor_error(VecDeque::<i32>::try_from_sexp(x)));
            assert!(is_factor_error(HashSet::<i32>::try_from_sexp(x)));
            assert!(is_factor_error(Vec::<Option<i32>>::try_from_sexp(x)));
            assert!(is_factor_error(Vec::<i64>::try_from_sexp(x)));
            assert!(is_factor_error(Vec::<Option<i64>>::try_from_sexp(x)));
            assert!(is_factor_error(RArray::<i32, 1>::try_from_sexp(x)));
        }
        let one = eval("factor('b', levels = c('a', 'b'))");
        assert!(is_factor_error(i32::try_from_sexp(one.as_sexp())));
        assert!(is_factor_error(Option::<i32>::try_from_sexp(one.as_sexp())));
        assert!(is_factor_error(Option::<i64>::try_from_sexp(one.as_sexp())));
        assert!(is_factor_error(i64::try_from_sexp(one.as_sexp())));

        // Another S3 class on an integer is not refused.
        let classed = eval("structure(c(3L, 4L), class = 'my_ids')");
        let roots = miniextendr_api::ProtectScope::new();
        assert_eq!(
            <&[i32]>::try_from_root(roots.protect(classed.as_sexp())).unwrap(),
            &[3, 4]
        );
        assert_eq!(
            Vec::<i32>::try_from_sexp(classed.as_sexp()).unwrap(),
            [3, 4]
        );
        let scalar = eval("structure(7L, class = 'my_id')");
        assert_eq!(i32::try_from_sexp(scalar.as_sexp()).unwrap(), 7);
        assert_eq!(
            Option::<i64>::try_from_sexp(scalar.as_sexp()).unwrap(),
            Some(7)
        );
    });
}

#[derive(Default)]
struct ProtectCount(i32);

impl ProtectCount {
    unsafe fn protect(&mut self, sexp: SEXP) -> SEXP {
        unsafe { Rf_protect(sexp) };
        self.0 += 1;
        sexp
    }
}

impl Drop for ProtectCount {
    fn drop(&mut self) {
        if self.0 > 0 {
            unsafe { Rf_unprotect(self.0) };
        }
    }
}

unsafe fn make_int_vec(values: &[i32], guard: &mut ProtectCount) -> SEXP {
    unsafe { guard.protect(values.into_sexp()) }
}

unsafe fn make_real_vec(values: &[f64], guard: &mut ProtectCount) -> SEXP {
    unsafe { guard.protect(values.into_sexp()) }
}

unsafe fn make_logical_vec(values: &[i32], guard: &mut ProtectCount) -> SEXP {
    let len = values.len() as R_xlen_t;
    let sexp = unsafe { guard.protect(Rf_allocVector(SEXPTYPE::LGLSXP, len)) };
    for (i, &v) in values.iter().enumerate() {
        sexp.set_logical_elt(i as isize, v);
    }
    sexp
}

unsafe fn make_raw_vec(values: &[u8], guard: &mut ProtectCount) -> SEXP {
    unsafe { guard.protect(values.into_sexp()) }
}

unsafe fn make_str_vec(values: &[Option<&str>], guard: &mut ProtectCount) -> SEXP {
    let len = values.len() as R_xlen_t;
    let sexp = unsafe { guard.protect(Rf_allocVector(SEXPTYPE::STRSXP, len)) };
    for (i, value) in values.iter().enumerate() {
        let charsxp = match value {
            Some(s) => SEXP::charsxp(s),
            None => SEXP::na_string(),
        };
        sexp.set_string_elt(i as R_xlen_t, charsxp);
    }
    sexp
}

#[test]
fn from_r_suite() {
    r_test_utils::with_r_thread(|| {
        test_scalar_conversions();
        test_option_scalars();
        test_slice_and_sets();
        test_vec_option_conversions();
        test_string_conversions();
        test_coerced_conversions();
        test_error_cases();
        test_na_logical_bare_scalar_rejected();
        test_computed_na_real();
        test_na_real_is_na_on_integer_targets();
    });
}

/// An integer target refuses `NA_real_` as NA, not as a NaN: R tells them
/// apart (`is.nan(NA_real_)` is `FALSE`). A float target keeps it, and a real
/// NaN is still `NaN cannot be converted`.
fn test_na_real_is_na_on_integer_targets() {
    let mut guard = ProtectCount::default();
    unsafe {
        let na = guard.protect(SEXP::scalar_real(NA_REAL));
        let nan = guard.protect(SEXP::scalar_real(f64::NAN));
        for result in [
            <i64 as TryFromSexp>::try_from_sexp(na).map(|_| ()),
            <i64 as TryFromSexp>::try_from_sexp_unchecked(na).map(|_| ()),
            <u16 as TryFromSexp>::try_from_sexp(na).map(|_| ()),
            <usize as TryFromSexp>::try_from_sexp(na).map(|_| ()),
        ] {
            assert!(matches!(result, Err(SexpError::Na(_))), "{result:?}");
        }
        match <i64 as TryFromSexp>::try_from_sexp(nan) {
            Err(SexpError::InvalidValue(msg)) => assert_eq!(msg, "NaN cannot be converted"),
            other => panic!("expected NaN refusal, got {other:?}"),
        }
        let f: f32 = TryFromSexp::try_from_sexp(na).unwrap();
        assert!(f.is_nan());
    }
}

/// `NA_real_ * 1` as R computes it: arithmetic quiets the NaN, so the high word
/// differs from `NA_REAL`'s (`0x7FF0_0000_0000_07A2`) while the low word stays 1954.
const COMPUTED_NA: f64 = f64::from_bits(0x7FF8_0000_0000_07A2);

/// Every inbound path that decides "is this R's NA" follows `R_IsNA`: a computed
/// NA is NA, a plain NaN is a value.
fn test_computed_na_real() {
    let mut guard = ProtectCount::default();
    unsafe {
        let scalar = guard.protect(SEXP::scalar_real(COMPUTED_NA));
        let opt: Option<f64> = TryFromSexp::try_from_sexp(scalar).unwrap();
        assert_eq!(opt, None);
        assert_eq!(scalar.as_real(), None, "SexpExt::as_real");

        let nan = guard.protect(SEXP::scalar_real(f64::NAN));
        let opt: Option<f64> = TryFromSexp::try_from_sexp(nan).unwrap();
        assert!(opt.is_some_and(f64::is_nan));
        assert!(nan.as_real().is_some_and(f64::is_nan), "SexpExt::as_real");

        let vec = make_real_vec(&[1.0, COMPUTED_NA, f64::NAN], &mut guard);
        let opts: Vec<Option<f64>> = TryFromSexp::try_from_sexp(vec).unwrap();
        assert_eq!(opts.len(), 3);
        assert_eq!(opts[0], Some(1.0));
        assert_eq!(opts[1], None);
        assert!(opts[2].is_some_and(f64::is_nan));
    }
}

fn test_scalar_conversions() {
    let mut guard = ProtectCount::default();
    unsafe {
        let int_sexp = guard.protect(SEXP::scalar_integer(42));
        let real_sexp = guard.protect(SEXP::scalar_real(3.5));
        let log_sexp = guard.protect(SEXP::scalar_logical(true));

        let int_val: i32 = TryFromSexp::try_from_sexp(int_sexp).unwrap();
        let real_val: f64 = TryFromSexp::try_from_sexp(real_sexp).unwrap();
        let bool_val: bool = TryFromSexp::try_from_sexp(log_sexp).unwrap();

        assert_eq!(int_val, 42);
        assert_eq!(real_val, 3.5);
        assert!(bool_val);
    }
}

fn test_option_scalars() {
    let mut guard = ProtectCount::default();
    unsafe {
        let na_int = guard.protect(SEXP::scalar_integer(NA_INTEGER));
        let na_real = guard.protect(SEXP::scalar_real(NA_REAL));
        let na_log = guard.protect(SEXP::scalar_logical_raw(NA_LOGICAL));

        let opt_i32: Option<i32> = TryFromSexp::try_from_sexp(na_int).unwrap();
        let opt_f64: Option<f64> = TryFromSexp::try_from_sexp(na_real).unwrap();
        let opt_bool: Option<bool> = TryFromSexp::try_from_sexp(na_log).unwrap();

        assert!(opt_i32.is_none());
        assert!(opt_f64.is_none());
        assert!(opt_bool.is_none());
    }
}

fn test_slice_and_sets() {
    let mut guard = ProtectCount::default();
    unsafe {
        let int_vec = make_int_vec(&[1, 2, 3, 2], &mut guard);
        let real_vec = make_real_vec(&[1.0, 2.5], &mut guard);
        let raw_vec = make_raw_vec(&[1, 2, 3], &mut guard);

        let roots = miniextendr_api::ProtectScope::new();
        let slice: &[i32] = TryFromRoot::try_from_root(roots.protect(int_vec)).unwrap();
        assert_eq!(slice, &[1, 2, 3, 2]);

        let roots = miniextendr_api::ProtectScope::new();
        let real_slice: &[f64] = TryFromRoot::try_from_root(roots.protect(real_vec)).unwrap();
        assert_eq!(real_slice, &[1.0, 2.5]);

        let roots = miniextendr_api::ProtectScope::new();
        let raw_slice: &[u8] = TryFromRoot::try_from_root(roots.protect(raw_vec)).unwrap();
        assert_eq!(raw_slice, &[1, 2, 3]);

        let set: HashSet<i32> = TryFromSexp::try_from_sexp(int_vec).unwrap();
        let btree: BTreeSet<i32> = TryFromSexp::try_from_sexp(int_vec).unwrap();
        assert_eq!(set.len(), 3);
        assert!(set.contains(&1) && set.contains(&2) && set.contains(&3));
        assert_eq!(btree.iter().copied().collect::<Vec<_>>(), vec![1, 2, 3]);
    }
}

fn test_vec_option_conversions() {
    let mut guard = ProtectCount::default();
    unsafe {
        let int_vec = make_int_vec(&[1, NA_INTEGER, 3], &mut guard);
        let real_vec = make_real_vec(&[1.0, NA_REAL, 3.5], &mut guard);
        let log_vec = make_logical_vec(&[1, NA_LOGICAL, 0], &mut guard);
        let str_vec = make_str_vec(&[Some("a"), None, Some("c")], &mut guard);

        let int_opts: Vec<Option<i32>> = TryFromSexp::try_from_sexp(int_vec).unwrap();
        let real_opts: Vec<Option<f64>> = TryFromSexp::try_from_sexp(real_vec).unwrap();
        let log_opts: Vec<Option<bool>> = TryFromSexp::try_from_sexp(log_vec).unwrap();
        let str_opts: Vec<Option<String>> = TryFromSexp::try_from_sexp(str_vec).unwrap();

        assert_eq!(int_opts, vec![Some(1), None, Some(3)]);
        assert_eq!(real_opts, vec![Some(1.0), None, Some(3.5)]);
        assert_eq!(log_opts, vec![Some(true), None, Some(false)]);
        assert_eq!(
            str_opts,
            vec![Some("a".to_string()), None, Some("c".to_string())]
        );
    }
}

fn test_string_conversions() {
    let mut guard = ProtectCount::default();
    unsafe {
        let str_vec = make_str_vec(&[Some("alpha"), None, Some("")], &mut guard);

        let vec_str: Vec<String> = TryFromSexp::try_from_sexp(str_vec).unwrap();
        assert_eq!(
            vec_str,
            vec!["alpha".to_string(), "".to_string(), "".to_string()]
        );

        let str_scalar = guard.protect(Rf_allocVector(SEXPTYPE::STRSXP, 1));
        str_scalar.set_string_elt(0, SEXP::charsxp("hello"));

        let roots = miniextendr_api::ProtectScope::new();
        let as_str: &str = TryFromRoot::try_from_root(roots.protect(str_scalar)).unwrap();
        let as_string: String = TryFromSexp::try_from_sexp(str_scalar).unwrap();
        assert_eq!(as_str, "hello");
        assert_eq!(as_string, "hello".to_string());

        let na_scalar = guard.protect(Rf_allocVector(SEXPTYPE::STRSXP, 1));
        na_scalar.set_string_elt(0, SEXP::na_string());
        let roots = miniextendr_api::ProtectScope::new();
        let na_str: &str = TryFromRoot::try_from_root(roots.protect(na_scalar)).unwrap();
        let na_string: String = TryFromSexp::try_from_sexp(na_scalar).unwrap();
        let opt_string: Option<String> = TryFromSexp::try_from_sexp(na_scalar).unwrap();
        assert_eq!(na_str, "");
        assert_eq!(na_string, "".to_string());
        assert!(opt_string.is_none());

        let set: HashSet<String> = TryFromSexp::try_from_sexp(str_vec).unwrap();
        let btree: BTreeSet<String> = TryFromSexp::try_from_sexp(str_vec).unwrap();
        assert!(set.contains("alpha"));
        assert!(set.contains(""));
        assert_eq!(btree.iter().next().unwrap(), "");
    }
}

fn test_coerced_conversions() {
    let mut guard = ProtectCount::default();
    unsafe {
        let int_scalar = guard.protect(SEXP::scalar_integer(7));
        let coerced: Coerced<i64, i32> = TryFromSexp::try_from_sexp(int_scalar).unwrap();
        assert_eq!(coerced.into_inner(), 7i64);
    }
}

fn test_error_cases() {
    let mut guard = ProtectCount::default();
    unsafe {
        let int_scalar = guard.protect(SEXP::scalar_integer(1));
        let real_scalar = guard.protect(SEXP::scalar_real(1.0));
        let int_vec = make_int_vec(&[1, 2], &mut guard);

        let err = <i32 as TryFromSexp>::try_from_sexp(real_scalar).unwrap_err();
        assert!(matches!(err, miniextendr_api::from_r::SexpError::Type(_)));

        let err = <i32 as TryFromSexp>::try_from_sexp(int_vec).unwrap_err();
        assert!(matches!(err, miniextendr_api::from_r::SexpError::Length(_)));

        let na_log = guard.protect(SEXP::scalar_logical_raw(NA_LOGICAL));
        let err = <bool as TryFromSexp>::try_from_sexp(na_log).unwrap_err();
        assert!(matches!(err, miniextendr_api::from_r::SexpError::Na(_)));

        let coerced_err: Result<Coerced<i8, i32>, SexpError> =
            TryFromSexp::try_from_sexp(int_scalar);
        assert!(coerced_err.is_ok());

        let big_int = guard.protect(SEXP::scalar_integer(1000));
        let coerced_err: Result<Coerced<u8, i32>, SexpError> = TryFromSexp::try_from_sexp(big_int);
        assert!(matches!(coerced_err, Err(SexpError::InvalidValue(_))));
    }
}

/// Regression test for #761: a bare integer / float scalar conversion from a
/// `LGLSXP` holding `NA_logical_` must return `Err(SexpError::Na(_))`, NOT the
/// silently-coerced `NA_LOGICAL` sentinel (`i32::MIN`). The `Option<T>` path
/// must keep returning `Ok(None)`, and non-NA logicals must keep working.
fn test_na_logical_bare_scalar_rejected() {
    let mut guard = ProtectCount::default();
    unsafe {
        let na_log = guard.protect(SEXP::scalar_logical_raw(NA_LOGICAL));
        let true_log = guard.protect(SEXP::scalar_logical(true));
        let false_log = guard.protect(SEXP::scalar_logical(false));

        // The coerced multi-source integer/float targets (i64/u64/i8/i16/u16/
        // u32/isize/usize/f32) accept a LGLSXP and must reject NA with
        // SexpError::Na rather than coercing R's NA_LOGICAL sentinel
        // (i32::MIN). Bare `i32`/`f64` are the *strict* native paths and
        // reject LGLSXP outright (SexpError::Type), so they're not exercised
        // here — only the coerced targets had the silent-passthrough bug.
        let err = <i64 as TryFromSexp>::try_from_sexp(na_log).unwrap_err();
        assert!(matches!(err, SexpError::Na(_)), "i64: {err:?}");
        let err = <i8 as TryFromSexp>::try_from_sexp(na_log).unwrap_err();
        assert!(matches!(err, SexpError::Na(_)), "i8: {err:?}");
        let err = <i16 as TryFromSexp>::try_from_sexp(na_log).unwrap_err();
        assert!(matches!(err, SexpError::Na(_)), "i16: {err:?}");
        let err = <u16 as TryFromSexp>::try_from_sexp(na_log).unwrap_err();
        assert!(matches!(err, SexpError::Na(_)), "u16: {err:?}");
        let err = <u32 as TryFromSexp>::try_from_sexp(na_log).unwrap_err();
        assert!(matches!(err, SexpError::Na(_)), "u32: {err:?}");
        let err = <u64 as TryFromSexp>::try_from_sexp(na_log).unwrap_err();
        assert!(matches!(err, SexpError::Na(_)), "u64: {err:?}");
        let err = <f32 as TryFromSexp>::try_from_sexp(na_log).unwrap_err();
        assert!(matches!(err, SexpError::Na(_)), "f32: {err:?}");
        let err = <usize as TryFromSexp>::try_from_sexp(na_log).unwrap_err();
        assert!(matches!(err, SexpError::Na(_)), "usize: {err:?}");
        let err = <isize as TryFromSexp>::try_from_sexp(na_log).unwrap_err();
        assert!(matches!(err, SexpError::Na(_)), "isize: {err:?}");

        // The Option<T> path still maps NA logical to None.
        let opt_i64: Option<i64> = TryFromSexp::try_from_sexp(na_log).unwrap();
        assert!(opt_i64.is_none());
        let opt_isize: Option<isize> = TryFromSexp::try_from_sexp(na_log).unwrap();
        assert!(opt_isize.is_none());
        let opt_usize: Option<usize> = TryFromSexp::try_from_sexp(na_log).unwrap();
        assert!(opt_usize.is_none());
        let opt_f32: Option<f32> = TryFromSexp::try_from_sexp(na_log).unwrap();
        assert!(opt_f32.is_none());

        // Non-NA logicals still coerce on the coerced path: TRUE -> 1, FALSE -> 0.
        let one: i64 = TryFromSexp::try_from_sexp(true_log).unwrap();
        let zero: i64 = TryFromSexp::try_from_sexp(false_log).unwrap();
        assert_eq!(one, 1);
        assert_eq!(zero, 0);
        let one_f32: f32 = TryFromSexp::try_from_sexp(true_log).unwrap();
        assert_eq!(one_f32, 1.0);
        let zero_isize: isize = TryFromSexp::try_from_sexp(false_log).unwrap();
        assert_eq!(zero_isize, 0);
        let one_usize: usize = TryFromSexp::try_from_sexp(true_log).unwrap();
        assert_eq!(one_usize, 1);
    }
}

// region: Feature-gated tests for macro-based conversions

/// Helper to create a VECSXP (R list) from SEXPs
#[cfg(any(feature = "serde_json", feature = "aho-corasick"))]
unsafe fn make_list(elements: &[SEXP], guard: &mut ProtectCount) -> SEXP {
    use miniextendr_api::prelude::SexpExt;
    let len = elements.len() as R_xlen_t;
    let sexp = unsafe { guard.protect(Rf_allocVector(SEXPTYPE::VECSXP, len)) };
    for (i, &elem) in elements.iter().enumerate() {
        sexp.set_vector_elt(i as R_xlen_t, elem);
    }
    sexp
}
// endregion

// region: aho-corasick feature tests

#[cfg(feature = "aho-corasick")]
#[test]
fn aho_corasick_option_from_nil() {
    use miniextendr_api::aho_corasick_impl::AhoCorasick;

    r_test_utils::with_r_thread(|| {
        let nil = miniextendr_api::SEXP::nil();
        let opt: Option<AhoCorasick> = TryFromSexp::try_from_sexp(nil).unwrap();
        assert!(opt.is_none());
    });
}

#[cfg(feature = "aho-corasick")]
#[test]
fn aho_corasick_option_from_patterns() {
    use miniextendr_api::aho_corasick_impl::AhoCorasick;

    r_test_utils::with_r_thread(|| {
        let mut guard = ProtectCount::default();
        unsafe {
            let patterns = make_str_vec(&[Some("foo"), Some("bar")], &mut guard);
            let opt: Option<AhoCorasick> = TryFromSexp::try_from_sexp(patterns).unwrap();
            assert!(opt.is_some());
            let ac = opt.unwrap();
            assert_eq!(ac.patterns_len(), 2);
        }
    });
}

#[cfg(feature = "aho-corasick")]
#[test]
fn aho_corasick_vec_from_list() {
    use miniextendr_api::aho_corasick_impl::AhoCorasick;

    r_test_utils::with_r_thread(|| {
        let mut guard = ProtectCount::default();
        unsafe {
            let patterns1 = make_str_vec(&[Some("a"), Some("b")], &mut guard);
            let patterns2 = make_str_vec(&[Some("x"), Some("y"), Some("z")], &mut guard);
            let list = make_list(&[patterns1, patterns2], &mut guard);

            let vec: Vec<AhoCorasick> = TryFromSexp::try_from_sexp(list).unwrap();
            assert_eq!(vec.len(), 2);
            assert_eq!(vec[0].patterns_len(), 2);
            assert_eq!(vec[1].patterns_len(), 3);
        }
    });
}

#[cfg(feature = "aho-corasick")]
#[test]
fn aho_corasick_vec_option_from_list() {
    use miniextendr_api::aho_corasick_impl::AhoCorasick;

    r_test_utils::with_r_thread(|| {
        let mut guard = ProtectCount::default();
        unsafe {
            let patterns1 = make_str_vec(&[Some("hello")], &mut guard);
            let nil = miniextendr_api::SEXP::nil();
            let patterns2 = make_str_vec(&[Some("world")], &mut guard);
            let list = make_list(&[patterns1, nil, patterns2], &mut guard);

            let vec: Vec<Option<AhoCorasick>> = TryFromSexp::try_from_sexp(list).unwrap();
            assert_eq!(vec.len(), 3);
            assert!(vec[0].is_some());
            assert!(vec[1].is_none());
            assert!(vec[2].is_some());
        }
    });
}
// endregion

// region: serde (JSON) feature tests

#[cfg(feature = "serde_json")]
#[test]
fn json_object_preserves_unique_list_keys() {
    use miniextendr_api::OwnedProtect;
    use miniextendr_api::expression::r_eval_str_global;
    use miniextendr_api::serde_impl::JsonValue;
    r_test_utils::with_r_thread(|| unsafe {
        for (src, reason) in [
            ("list(x = 1L, x = 2L)", "duplicate name 'x'"),
            (
                "setNames(list(1L, 2L), c(NA_character_, 'V1'))",
                "duplicate name 'V1'",
            ),
            (
                "list(nested = setNames(list(1L, 2L), c('', '')))",
                "entry 'nested': duplicate name ''",
            ),
        ] {
            let input = OwnedProtect::new(r_eval_str_global(src).unwrap());
            let error = JsonValue::try_from_sexp(input.get()).unwrap_err();
            assert_eq!(error.r_reason(true), reason, "{src}");
        }
        let src = "setNames(list(1L, 2L, 3L), c('', NA_character_, 'last'))";
        let input = OwnedProtect::new(r_eval_str_global(src).unwrap());
        assert_eq!(
            JsonValue::try_from_sexp(input.get()).unwrap(),
            serde_json::json!({"":1, "V2":2, "last":3})
        );
    });
}

#[cfg(feature = "serde_json")]
#[test]
fn json_factor_labels_distinguish_missing_from_na_text() {
    use miniextendr_api::OwnedProtect;
    use miniextendr_api::expression::r_eval_str_global;
    use miniextendr_api::serde_impl::{
        FactorHandling, JsonOptions, NaHandling, json_from_sexp_with,
    };
    r_test_utils::with_r_thread(|| unsafe {
        let f = OwnedProtect::new(
            r_eval_str_global(
                "factor(c(NA_character_, 'NA'), levels = c('NA', NA_character_), exclude = NULL)",
            )
            .unwrap(),
        );
        assert_eq!(
            json_from_sexp_with(f.get(), &JsonOptions::default()).unwrap(),
            serde_json::json!([null, "NA"])
        );
        assert_eq!(
            json_from_sexp_with(
                f.get(),
                &JsonOptions::new().na(NaHandling::String("missing".into()))
            )
            .unwrap(),
            serde_json::json!(["missing", "NA"])
        );
        assert!(json_from_sexp_with(f.get(), &JsonOptions::strict()).is_err());
        assert_eq!(
            json_from_sexp_with(
                f.get(),
                &JsonOptions::strict().factor(FactorHandling::Index)
            )
            .unwrap(),
            serde_json::json!([2, 1])
        );
    });
}

#[cfg(feature = "serde_json")]
#[test]
fn json_value_option_from_nil() {
    use miniextendr_api::serde_impl::JsonValue;

    r_test_utils::with_r_thread(|| {
        let nil = miniextendr_api::SEXP::nil();
        let opt: Option<JsonValue> = TryFromSexp::try_from_sexp(nil).unwrap();
        assert!(opt.is_none());
    });
}

#[cfg(feature = "serde_json")]
#[test]
fn json_value_option_from_sexp() {
    use miniextendr_api::serde_impl::JsonValue;

    r_test_utils::with_r_thread(|| {
        let mut guard = ProtectCount::default();
        unsafe {
            // Test with an integer scalar - converts to JSON number
            let int_sexp = guard.protect(SEXP::scalar_integer(42));
            let opt: Option<JsonValue> = TryFromSexp::try_from_sexp(int_sexp).unwrap();
            assert!(opt.is_some());
            let val = opt.unwrap();
            assert!(val.is_number());
            assert_eq!(val.as_i64(), Some(42));
        }
    });
}

#[cfg(feature = "serde_json")]
#[test]
fn json_value_vec_from_list() {
    use miniextendr_api::serde_impl::JsonValue;

    r_test_utils::with_r_thread(|| {
        let mut guard = ProtectCount::default();
        unsafe {
            // Create R objects that convert to different JSON types
            let int_sexp = guard.protect(SEXP::scalar_integer(42)); // -> JSON number
            let str_vec = make_str_vec(&[Some("hello"), Some("world")], &mut guard); // -> JSON array
            let list = make_list(&[int_sexp, str_vec], &mut guard);

            let vec: Vec<JsonValue> = TryFromSexp::try_from_sexp(list).unwrap();
            assert_eq!(vec.len(), 2);
            assert!(vec[0].is_number());
            assert!(vec[1].is_array());
        }
    });
}

#[cfg(feature = "serde_json")]
#[test]
fn json_value_vec_option_from_list() {
    use miniextendr_api::serde_impl::JsonValue;

    r_test_utils::with_r_thread(|| {
        let mut guard = ProtectCount::default();
        unsafe {
            // Create R objects: logical -> JSON bool, NULL -> None, integer -> JSON number
            let bool_sexp = guard.protect(SEXP::scalar_logical(true)); // -> JSON true
            let nil = miniextendr_api::SEXP::nil();
            let int_sexp = guard.protect(SEXP::scalar_integer(42)); // -> JSON 42
            let list = make_list(&[bool_sexp, nil, int_sexp], &mut guard);

            let vec: Vec<Option<JsonValue>> = TryFromSexp::try_from_sexp(list).unwrap();
            assert_eq!(vec.len(), 3);
            assert!(vec[0].as_ref().unwrap().is_boolean());
            assert!(vec[1].is_none());
            assert!(vec[2].as_ref().unwrap().is_number());
        }
    });
}
// endregion

// region: toml feature tests

#[cfg(feature = "toml")]
#[test]
fn toml_value_option_from_nil() {
    use miniextendr_api::toml_impl::TomlValue;

    r_test_utils::with_r_thread(|| {
        let nil = miniextendr_api::SEXP::nil();
        let opt: Option<TomlValue> = TryFromSexp::try_from_sexp(nil).unwrap();
        assert!(opt.is_none());
    });
}

#[cfg(feature = "toml")]
#[test]
fn toml_value_option_from_string() {
    use miniextendr_api::into_r::IntoR;
    use miniextendr_api::toml_impl::TomlValue;

    r_test_utils::with_r_thread(|| {
        let mut guard = ProtectCount::default();
        unsafe {
            let toml_str = r#"key = "value""#.to_string();
            let sexp = guard.protect(toml_str.into_sexp());
            let opt: Option<TomlValue> = TryFromSexp::try_from_sexp(sexp).unwrap();
            assert!(opt.is_some());
            let val = opt.unwrap();
            assert!(val.is_table());
        }
    });
}
// endregion

// region: bitvec feature tests

#[cfg(feature = "bitvec")]
#[test]
fn bitvec_option_from_nil() {
    use miniextendr_api::bitvec_impl::RBitVec;

    r_test_utils::with_r_thread(|| {
        let nil = miniextendr_api::SEXP::nil();
        let opt: Option<RBitVec> = TryFromSexp::try_from_sexp(nil).unwrap();
        assert!(opt.is_none());
    });
}

#[cfg(feature = "bitvec")]
#[test]
fn bitvec_option_from_logical() {
    use miniextendr_api::bitvec_impl::RBitVec;

    r_test_utils::with_r_thread(|| {
        let mut guard = ProtectCount::default();
        unsafe {
            let log_vec = make_logical_vec(&[1, 0, 1, 1, 0], &mut guard);
            let opt: Option<RBitVec> = TryFromSexp::try_from_sexp(log_vec).unwrap();
            assert!(opt.is_some());
            let bits = opt.unwrap();
            assert_eq!(bits.len(), 5);
            assert!(bits[0]);
            assert!(!bits[1]);
            assert!(bits[2]);
            assert!(bits[3]);
            assert!(!bits[4]);
        }
    });
}

#[cfg(feature = "bitvec")]
#[test]
fn bitvec_msb0_option_from_nil() {
    use miniextendr_api::bitvec_impl::{BitVec, Msb0};

    r_test_utils::with_r_thread(|| {
        let nil = miniextendr_api::SEXP::nil();
        let opt: Option<BitVec<u8, Msb0>> = TryFromSexp::try_from_sexp(nil).unwrap();
        assert!(opt.is_none());
    });
}

#[cfg(feature = "bitvec")]
#[test]
fn bitvec_msb0_option_from_logical() {
    use miniextendr_api::bitvec_impl::{BitVec, Msb0};

    r_test_utils::with_r_thread(|| {
        let mut guard = ProtectCount::default();
        unsafe {
            let log_vec = make_logical_vec(&[0, 1, 0], &mut guard);
            let opt: Option<BitVec<u8, Msb0>> = TryFromSexp::try_from_sexp(log_vec).unwrap();
            assert!(opt.is_some());
            let bits = opt.unwrap();
            assert_eq!(bits.len(), 3);
            assert!(!bits[0]);
            assert!(bits[1]);
            assert!(!bits[2]);
        }
    });
}
// endregion

// region: either feature tests

/// `no_na` on an `Either` whose left arm is an `Option` (an optional value or
/// a table): the arm the value converted to reads the input
/// (`__mx_input_has_na`). `NULL` converts to `Left(None)` and passes. An `NA`
/// is refused, also where the arm itself reads it as `None` (`Option<f64>`,
/// `Option<String>`). A data frame reaches the `DataFrame` arm with its `NA`
/// cells.
#[cfg(feature = "either")]
#[test]
fn either_option_arm_no_na_reads_the_input() {
    use miniextendr_api::either_impl::Either;
    use miniextendr_api::gc_protect::OwnedProtect;
    use miniextendr_api::{AsNumeric, DataFrame, r_str};

    /// `src` evaluated and converted; `Some(left)` for the left arm, `None`
    /// for the data frame arm, and whether `no_na` refuses the value.
    fn arm_of<L>(src: &str) -> (Option<L>, bool)
    where
        L: TryFromSexp<Access: miniextendr_api::from_r::access::RawReadable>,
        L::Error: Into<SexpError>,
    {
        let input = unsafe { OwnedProtect::new(r_str!(src).expect("R source should evaluate")) };
        let value = <Either<L, DataFrame>>::try_from_sexp(input.get()).expect("an arm converts it");
        let refused = value.__mx_input_has_na(input.get());
        (value.left(), refused)
    }

    const TABLE: &str = "data.frame(id = 1:2, v = c(1, NA))";

    r_test_utils::with_r_thread(|| {
        for (src, left, refused) in [
            ("NULL", Some(None), false),
            ("NA", Some(Some(None)), true),
            ("NA_real_", Some(Some(None)), true),
            ("'NA'", Some(Some(None)), true),
            ("3", Some(Some(Some(3.0))), false),
            (TABLE, None, false),
        ] {
            let (arm, has_na) = arm_of::<Option<AsNumeric>>(src);
            let arm = arm.map(|n| n.map(|n| n.0));
            assert_eq!((arm, has_na), (left, refused), "Option<AsNumeric>: {src}");
        }
        for (src, left, refused) in [
            ("NULL", Some(None), false),
            ("NA_real_", Some(None), true),
            ("3", Some(Some(3.0)), false),
            (TABLE, None, false),
        ] {
            assert_eq!(
                arm_of::<Option<f64>>(src),
                (left, refused),
                "Option<f64>: {src}"
            );
        }
        for (src, left, refused) in [
            ("NULL", Some(None), false),
            ("c(1, NA)", Some(Some(2)), true),
            ("c(1, 2)", Some(Some(2)), false),
            (TABLE, None, false),
        ] {
            let (arm, has_na) = arm_of::<Option<Vec<f64>>>(src);
            let arm = arm.map(|v| v.map(|v| v.len()));
            assert_eq!((arm, has_na), (left, refused), "Option<Vec<f64>>: {src}");
        }
        for (src, left, refused) in [
            ("NULL", Some(None), false),
            ("NA_character_", Some(None), true),
            ("'a'", Some(Some("a".to_string())), false),
            (TABLE, None, false),
        ] {
            assert_eq!(
                arm_of::<Option<String>>(src),
                (left, refused),
                "Option<String>: {src}"
            );
        }
    });
}

/// `no_na` on an `Either` whose arm is a `Result<T, ()>` or a
/// `#[derive(TryFromSexp)]` newtype: the wrapper asks its value
/// (`__mx_input_has_na`). A data frame behind it keeps its `NA` cells, a
/// number behind it still refuses `NA` and `"NA"`, and `NULL` (`Err(())`)
/// passes.
#[cfg(feature = "either")]
#[test]
fn either_wrapped_arm_no_na_reads_its_value() {
    use miniextendr_api::either_impl::Either;
    use miniextendr_api::gc_protect::OwnedProtect;
    use miniextendr_api::{AsNumeric, DataFrame, r_str};

    #[derive(miniextendr_api::TryFromSexp)]
    struct Table(DataFrame);

    #[derive(miniextendr_api::TryFromSexp)]
    struct Number(AsNumeric);

    /// `src` evaluated and converted to `Either<L, R>`: whether the value
    /// took the left arm, and whether `no_na` refuses it.
    fn check<L, R>(src: &str) -> (bool, bool)
    where
        L: TryFromSexp<Access: miniextendr_api::from_r::access::RawReadable>,
        L::Error: Into<SexpError>,
        R: TryFromSexp<Access: miniextendr_api::from_r::access::RawReadable>,
        R::Error: Into<SexpError>,
    {
        let input = unsafe { OwnedProtect::new(r_str!(src).expect("R source should evaluate")) };
        let value = <Either<L, R>>::try_from_sexp(input.get()).expect("an arm converts it");
        (value.is_left(), value.__mx_input_has_na(input.get()))
    }

    const TABLE: &str = "data.frame(id = 1:2, v = c(1, NA))";

    r_test_utils::with_r_thread(|| {
        for (src, left, refused) in [
            ("3", true, false),
            ("NA", true, true),
            ("'NA'", true, true),
            (TABLE, false, false),
        ] {
            // A data frame behind the right arm's wrapper keeps its NA cells.
            assert_eq!(
                check::<AsNumeric, Table>(src),
                (left, refused),
                "Either<AsNumeric, Table>: {src}"
            );
            assert_eq!(
                check::<AsNumeric, Result<DataFrame, ()>>(src),
                (left, refused),
                "Either<AsNumeric, Result<DataFrame, ()>>: {src}"
            );
            // A number behind the left arm's wrapper still refuses NA.
            assert_eq!(
                check::<Number, DataFrame>(src),
                (left, refused),
                "Either<Number, DataFrame>: {src}"
            );
            assert_eq!(
                check::<Result<AsNumeric, ()>, DataFrame>(src),
                (left, refused),
                "Either<Result<AsNumeric, ()>, DataFrame>: {src}"
            );
        }
        // `NULL` is `Left(Err(()))`: not given, and it holds no NA.
        assert_eq!(
            check::<Result<AsNumeric, ()>, DataFrame>("NULL"),
            (true, false)
        );
    });
}

/// Bare `f64`, `i32` and `bool` arms read one R type each, so an R integer or
/// logical passes over an `f64` / `i32` left arm, while a widening left arm
/// (`AsNumeric`, `i64`) takes it: the module docs' quick reference.
#[cfg(feature = "either")]
#[test]
fn either_bare_arms_are_strict() {
    use miniextendr_api::either_impl::Either;
    use miniextendr_api::gc_protect::OwnedProtect;
    use miniextendr_api::{AsNumeric, r_str};

    /// Whether `src`, evaluated, converts to the left arm of `Either<L, R>`.
    fn takes_left<L, R>(src: &str) -> bool
    where
        L: TryFromSexp<Access: miniextendr_api::from_r::access::RawReadable>,
        L::Error: Into<SexpError>,
        R: TryFromSexp<Access: miniextendr_api::from_r::access::RawReadable>,
        R::Error: Into<SexpError>,
    {
        let input = unsafe { OwnedProtect::new(r_str!(src).expect("R source should evaluate")) };
        <Either<L, R>>::try_from_sexp(input.get())
            .unwrap_or_else(|e| panic!("an arm should convert {src}: {e}"))
            .is_left()
    }

    r_test_utils::with_r_thread(|| {
        assert!(takes_left::<f64, i32>("1"));
        assert!(!takes_left::<f64, i32>("1L"));
        assert!(takes_left::<Vec<f64>, Vec<i32>>("c(1, 2)"));
        assert!(!takes_left::<Vec<f64>, Vec<i32>>("1:3"));
        assert!(!takes_left::<f64, bool>("TRUE"));
        assert!(!takes_left::<i32, bool>("TRUE"));
        // A scalar is a length-1 vector.
        assert!(takes_left::<Vec<f64>, f64>("1"));
        // A widening left arm takes what the right arm was meant for.
        assert!(takes_left::<AsNumeric, i32>("1L"));
        assert!(takes_left::<i64, bool>("TRUE"));
    });
}
// endregion

// region: Test try_from_sexp_unchecked propagation

#[cfg(feature = "aho-corasick")]
#[test]
fn aho_corasick_unchecked_option() {
    use miniextendr_api::aho_corasick_impl::AhoCorasick;

    r_test_utils::with_r_thread(|| {
        let mut guard = ProtectCount::default();
        unsafe {
            // Test with patterns
            let patterns = make_str_vec(&[Some("test")], &mut guard);
            let opt: Option<AhoCorasick> = TryFromSexp::try_from_sexp_unchecked(patterns).unwrap();
            assert!(opt.is_some());

            // Test with nil
            let nil = miniextendr_api::SEXP::nil();
            let opt_nil: Option<AhoCorasick> = TryFromSexp::try_from_sexp_unchecked(nil).unwrap();
            assert!(opt_nil.is_none());
        }
    });
}

#[cfg(feature = "aho-corasick")]
#[test]
fn aho_corasick_unchecked_vec() {
    use miniextendr_api::aho_corasick_impl::AhoCorasick;

    r_test_utils::with_r_thread(|| {
        let mut guard = ProtectCount::default();
        unsafe {
            let patterns1 = make_str_vec(&[Some("a")], &mut guard);
            let patterns2 = make_str_vec(&[Some("b")], &mut guard);
            let list = make_list(&[patterns1, patterns2], &mut guard);

            let vec: Vec<AhoCorasick> = TryFromSexp::try_from_sexp_unchecked(list).unwrap();
            assert_eq!(vec.len(), 2);
        }
    });
}

#[cfg(feature = "serde_json")]
#[test]
fn json_value_unchecked_vec_option() {
    use miniextendr_api::serde_impl::JsonValue;

    r_test_utils::with_r_thread(|| {
        let mut guard = ProtectCount::default();
        unsafe {
            let int_sexp = guard.protect(SEXP::scalar_integer(100));
            let nil = miniextendr_api::SEXP::nil();
            let list = make_list(&[int_sexp, nil], &mut guard);

            let vec: Vec<Option<JsonValue>> = TryFromSexp::try_from_sexp_unchecked(list).unwrap();
            assert_eq!(vec.len(), 2);
            assert!(vec[0].is_some());
            assert!(vec[1].is_none());
        }
    });
}

#[cfg(feature = "bitvec")]
#[test]
fn bitvec_unchecked_option() {
    use miniextendr_api::bitvec_impl::RBitVec;

    r_test_utils::with_r_thread(|| {
        let mut guard = ProtectCount::default();
        unsafe {
            let log_vec = make_logical_vec(&[1, 0], &mut guard);
            let opt: Option<RBitVec> = TryFromSexp::try_from_sexp_unchecked(log_vec).unwrap();
            assert!(opt.is_some());
            assert_eq!(opt.unwrap().len(), 2);

            let nil = miniextendr_api::SEXP::nil();
            let opt_nil: Option<RBitVec> = TryFromSexp::try_from_sexp_unchecked(nil).unwrap();
            assert!(opt_nil.is_none());
        }
    });
}
// endregion

// region: Tests for blanket impl with arbitrary lifetimes

#[test]
fn slice_arbitrary_lifetime_i32() {
    // Test that &[T] works with arbitrary lifetimes (not just &'static [T])
    r_test_utils::with_r_thread(|| {
        unsafe {
            let sexp = make_int_vec(&[1, 2, 3], &mut ProtectCount::default());

            // This should work with non-static lifetime
            let roots = miniextendr_api::ProtectScope::new();
            let slice: &[i32] = TryFromRoot::try_from_root(roots.protect(sexp)).unwrap();
            assert_eq!(slice.len(), 3);
            assert_eq!(slice[0], 1);
            assert_eq!(slice[1], 2);
            assert_eq!(slice[2], 3);
        }
    });
}

#[test]
fn slice_arbitrary_lifetime_f64() {
    r_test_utils::with_r_thread(|| unsafe {
        let sexp = make_real_vec(&[1.5, 2.5, 3.5], &mut ProtectCount::default());

        let roots = miniextendr_api::ProtectScope::new();
        let slice: &[f64] = TryFromRoot::try_from_root(roots.protect(sexp)).unwrap();
        assert_eq!(slice.len(), 3);
        assert_eq!(slice[0], 1.5);
        assert_eq!(slice[1], 2.5);
        assert_eq!(slice[2], 3.5);
    });
}

#[test]
fn slice_mut_arbitrary_lifetime() {
    r_test_utils::with_r_thread(|| {
        unsafe {
            let sexp = make_int_vec(&[10, 20, 30], &mut ProtectCount::default());

            // Get mutable slice
            let _root = miniextendr_api::ProtectScope::new();
            let sexp = _root.protect_raw(sexp);
            // SAFETY: this test owns the only live borrow of the protected input.
            let slice: &mut [i32] = TryFromSexp::__mx_read(sexp).unwrap();
            assert_eq!(slice.len(), 3);

            // Modify in place
            slice[0] = 100;
            slice[1] = 200;

            // Verify modification worked
            assert_eq!(slice[0], 100);
            assert_eq!(slice[1], 200);
            assert_eq!(slice[2], 30);
        }
    });
}

#[test]
fn option_slice_arbitrary_lifetime() {
    r_test_utils::with_r_thread(|| {
        unsafe {
            // Test Some case
            let sexp = make_int_vec(&[1, 2], &mut ProtectCount::default());
            let roots = miniextendr_api::ProtectScope::new();
            let opt: Option<&[i32]> = TryFromRoot::try_from_root(roots.protect(sexp)).unwrap();
            assert!(opt.is_some());
            let slice = opt.unwrap();
            assert_eq!(slice.len(), 2);

            // Test None case
            let nil = miniextendr_api::SEXP::nil();
            let roots = miniextendr_api::ProtectScope::new();
            let opt_nil: Option<&[i32]> = TryFromRoot::try_from_root(roots.protect(nil)).unwrap();
            assert!(opt_nil.is_none());
        }
    });
}

#[test]
fn option_slice_mut_arbitrary_lifetime() {
    r_test_utils::with_r_thread(|| {
        unsafe {
            // Test Some case with mutation
            let sexp = make_int_vec(&[5, 10], &mut ProtectCount::default());
            let _root = miniextendr_api::ProtectScope::new();
            let sexp = _root.protect_raw(sexp);
            // SAFETY: this test owns the only live borrow of the protected input.
            let opt: Option<&mut [i32]> = TryFromSexp::__mx_read(sexp).unwrap();
            assert!(opt.is_some());
            let slice = opt.unwrap();
            slice[0] = 50;
            assert_eq!(slice[0], 50);
            assert_eq!(slice[1], 10);

            // Test None case
            let nil = miniextendr_api::SEXP::nil();
            // SAFETY: this test owns the only live borrow of the protected input.
            let opt_nil: Option<&mut [i32]> = TryFromSexp::__mx_read(nil).unwrap();
            assert!(opt_nil.is_none());
        }
    });
}
// endregion
