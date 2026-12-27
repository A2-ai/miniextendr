//! `Preserved`: one precious-list root per handle, released on drop.

use crate::r_test_utils;

use miniextendr_api::expression::r_eval_str_global;
use miniextendr_api::{IntoR, Preserved, SexpExt};

/// Run R's collector, which also runs the finalizers it made ready.
fn gc() {
    unsafe { r_eval_str_global("invisible(gc())").unwrap() };
}

/// Whether the finalizer registered by [`watched_env`] has run.
fn finalized() -> bool {
    unsafe { r_eval_str_global("isTRUE(mx_preserved_finalized)").unwrap() }
        .as_logical()
        .unwrap()
}

/// A new environment whose finalizer sets `mx_preserved_finalized`, held by
/// nothing but the returned handle.
fn watched_env() -> Preserved {
    Preserved::new(unsafe {
        r_eval_str_global(
            "mx_preserved_finalized <- FALSE
             local({
                 e <- new.env()
                 reg.finalizer(e, function(e) mx_preserved_finalized <<- TRUE)
                 e
             })",
        )
        .unwrap()
    })
}

#[test]
fn every_handle_keeps_the_object_until_it_drops() {
    r_test_utils::with_r_thread(|| {
        let env = watched_env();
        gc();
        assert!(!finalized(), "the handle roots the object");

        // Each clone holds its own entry, so the handles drop in any order.
        let first = env.clone();
        let second = first.clone();
        assert_eq!(*second, *env);
        drop(env);
        gc();
        assert!(!finalized(), "two clones still root the object");
        drop(second);
        gc();
        assert!(!finalized(), "the last clone still roots the object");
        drop(first);
        gc();
        assert!(
            finalized(),
            "the object is collected once every handle drops"
        );
        unsafe { r_eval_str_global("rm(mx_preserved_finalized)").unwrap() };
    });
}

#[test]
fn into_sexp_hands_over_the_object() {
    r_test_utils::with_r_thread(|| {
        let env = watched_env();
        let sexp = env.as_sexp();
        let protected = unsafe { miniextendr_api::OwnedProtect::new(env.into_sexp()) };
        assert_eq!(*protected, sexp);
        gc();
        assert!(!finalized(), "the new owner roots the object");
        drop(protected);
        gc();
        assert!(finalized(), "into_sexp released the handle's entry");
        unsafe { r_eval_str_global("rm(mx_preserved_finalized)").unwrap() };
    });
}

#[test]
fn handles_hold_values_across_allocations() {
    r_test_utils::with_r_thread(|| {
        unsafe { r_eval_str_global("gctorture(TRUE)").unwrap() };
        let mut held: Vec<Preserved> = (0..16).map(|i| Preserved::new(vec![i; 32])).collect();
        // Release out of order, and clone some, while R allocates.
        held.retain(|value| ints(value)[0] % 3 != 0);
        let clones: Vec<Preserved> = held.iter().step_by(2).cloned().collect();
        for i in 0..64 {
            let _ = vec![i; 64].into_sexp();
        }
        held.reverse();
        drop(held.split_off(3));
        unsafe { r_eval_str_global("gctorture(FALSE)").unwrap() };

        for value in held.iter().chain(&clones) {
            let first = ints(value)[0];
            assert_ne!(first % 3, 0);
            assert_eq!(ints(value), &[first; 32]);
            assert_eq!(value.type_of(), miniextendr_api::SEXPTYPE::INTSXP);
        }
    });
}

/// The values of a preserved integer vector.
fn ints(value: &Preserved) -> &[i32] {
    unsafe { value.as_slice::<i32>() }
}

// R weak references accept an environment as their key. Attach one to the
// source so it lives exactly as long as the vector or connection being watched.
#[cfg(any(
    feature = "arrow",
    feature = "indicatif",
    feature = "tokio",
    feature = "nalgebra",
    feature = "ndarray"
))]
fn watch_source(source: miniextendr_api::SEXP) -> Preserved {
    use miniextendr_api::{ProtectScope, Rboolean, SEXP, sys};
    unsafe {
        let scope = ProtectScope::new();
        let key = scope.new_env(sys::R_EmptyEnv, false, 0).get();
        sys::Rf_setAttrib(source, sys::Rf_install(c"mx_watch".as_ptr()), key);
        Preserved::new(sys::R_MakeWeakRef(
            key,
            SEXP::nil(),
            SEXP::nil(),
            Rboolean::FALSE,
        ))
    }
}

#[cfg(feature = "tokio")]
#[test]
fn cancelling_a_local_task_releases_its_root_on_the_next_call() {
    use miniextendr_api::{SEXP, sys, tokio, tokio_bridge, unwind_protect::with_r_unwind_protect};
    r_test_utils::with_r_thread(|| unsafe {
        let root = Preserved::new(vec![42_i32]);
        let watch = watch_source(*root);
        tokio_bridge::block_on(async {
            let local = tokio::task::LocalSet::new();
            let task = local.spawn_local(async move {
                std::future::pending::<()>().await;
                drop(root);
            });
            task.abort();
            assert!(local.run_until(task).await.unwrap_err().is_cancelled());
        });
        sys::R_gc();
        assert!(!sys::R_WeakRefKey(*watch).is_nil());
        with_r_unwind_protect(SEXP::nil, None);
        sys::R_gc();
        assert!(sys::R_WeakRefKey(*watch).is_nil());
    });
}

#[cfg(feature = "arrow")]
#[test]
fn a_batch_of_worker_releases_keeps_each_arrow_source_until_the_next_call() {
    use miniextendr_api::{
        SEXP, arrow_impl::alloc_r_backed_buffer, sys, unwind_protect::with_r_unwind_protect,
    };
    r_test_utils::with_r_thread(|| unsafe {
        let (buffers, watches): (Vec<_>, Vec<_>) = (0..100)
            .map(|i| {
                let (buffer, source) =
                    alloc_r_backed_buffer::<i32>(if i % 2 == 0 { 0 } else { 4 }).unwrap();
                (buffer, watch_source(source))
            })
            .unzip();
        std::thread::spawn(move || drop(buffers)).join().unwrap();
        sys::R_gc();
        assert!(watches.iter().all(|w| !sys::R_WeakRefKey(**w).is_nil()));
        with_r_unwind_protect(SEXP::nil, None);
        sys::R_gc();
        assert!(watches.iter().all(|w| sys::R_WeakRefKey(**w).is_nil()));
    });
}

#[cfg(feature = "indicatif")]
#[test]
fn a_terminal_dropped_on_a_worker_releases_its_connection_on_the_next_call() {
    use miniextendr_api::{
        SEXP, connection::RStderr, progress::RTerm, sys, unwind_protect::with_r_unwind_protect,
    };
    r_test_utils::with_r_thread(|| unsafe {
        let term = RTerm::new(RStderr, 80);
        let watch = watch_source(term.sexp());
        std::thread::spawn(move || drop(term)).join().unwrap();
        sys::R_gc();
        assert!(!sys::R_WeakRefKey(*watch).is_nil());
        with_r_unwind_protect(SEXP::nil, None);
        sys::R_gc();
        assert!(sys::R_WeakRefKey(*watch).is_nil());
    });
}

#[cfg(any(feature = "ndarray", feature = "nalgebra"))]
mod array_init {
    use super::{Preserved, r_test_utils, watch_source};
    use miniextendr_api::condition::RCondition;
    #[cfg(feature = "nalgebra")]
    use miniextendr_api::optionals::RVecStorage;
    #[cfg(feature = "ndarray")]
    use miniextendr_api::optionals::{RndMat, RndVec};
    use miniextendr_api::unwind_protect::with_r_unwind_protect;
    use miniextendr_api::{R_xlen_t, RNativeType, SEXP, SEXPTYPE, sys};

    // The initializer sees only the slice. Install the same weak watch as
    // above at the point where its backing SEXP gives us the data pointer.
    #[derive(Clone, Copy)]
    #[repr(transparent)]
    struct Watched(i32);

    thread_local! {
        static WATCH: std::cell::RefCell<Option<Preserved>> = const { std::cell::RefCell::new(None) };
    }

    impl RNativeType for Watched {
        type Storage = i32;
        fn into_storage(self) -> i32 {
            self.0
        }
        fn from_storage(value: i32) -> Self {
            Self(value)
        }

        const SEXP_TYPE: SEXPTYPE = i32::SEXP_TYPE;
        const R_NA: Self = Self(i32::R_NA);

        unsafe fn dataptr_mut(sexp: SEXP) -> *mut Self {
            WATCH.set(Some(watch_source(sexp)));
            unsafe { i32::dataptr_mut(sexp).cast() }
        }

        fn elt(sexp: SEXP, i: isize) -> Self {
            Self(i32::elt(sexp, i))
        }

        unsafe fn dataptr_or_null(sexp: SEXP) -> *const Self {
            unsafe { i32::dataptr_or_null(sexp).cast() }
        }

        unsafe fn get_region(sexp: SEXP, i: R_xlen_t, n: R_xlen_t, buf: *mut Self) -> R_xlen_t {
            unsafe { i32::get_region(sexp, i, n, buf.cast()) }
        }
    }

    fn fail(values: &mut [Watched]) {
        unsafe { sys::R_gc() };
        WATCH.with_borrow(|watch| {
            assert!(!unsafe { sys::R_WeakRefKey(**watch.as_ref().unwrap()) }.is_nil());
        });
        assert!(values.iter().all(|v| v.0 == i32::R_NA));
        panic!("intentional initializer panic");
    }

    fn check<T>(new: impl Fn(fn(&mut [Watched])) -> T + Send + 'static) {
        r_test_utils::with_r_thread(move || unsafe {
            let owner = new(|_| {});
            let watch = WATCH.take().unwrap();
            sys::R_gc();
            assert!(!sys::R_WeakRefKey(*watch).is_nil());
            drop(owner);
            sys::R_gc();
            assert!(sys::R_WeakRefKey(*watch).is_nil());

            let result = with_r_unwind_protect(
                || {
                    drop(new(fail));
                    SEXP::nil()
                },
                None,
            );
            let error = RCondition::from_tagged_sexp(result).unwrap();
            assert!(
                error.message.contains("intentional initializer panic"),
                "{error:?}"
            );
            let watch = WATCH.take().unwrap();
            sys::R_gc();
            assert!(
                sys::R_WeakRefKey(*watch).is_nil(),
                "abandoned vector still rooted"
            );
        });
    }

    #[cfg(feature = "ndarray")]
    #[test]
    fn ndarray_vector_releases_root_on_panic() {
        check(|init| unsafe { RndVec::new(4, init) });
    }

    #[cfg(feature = "ndarray")]
    #[test]
    fn ndarray_matrix_releases_root_on_panic() {
        check(|init| unsafe { RndMat::new(2, 2, init) });
    }

    #[cfg(feature = "nalgebra")]
    #[test]
    fn nalgebra_vector_releases_root_on_panic() {
        check(|init| unsafe { RVecStorage::new_vector(4, init) });
    }

    #[cfg(feature = "nalgebra")]
    #[test]
    fn nalgebra_matrix_releases_root_on_panic() {
        check(|init| unsafe { RVecStorage::new_matrix(2, 2, init) });
    }
}
