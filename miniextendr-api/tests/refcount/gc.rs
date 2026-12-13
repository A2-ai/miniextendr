use miniextendr_api::expression::r_eval_str_global;
use miniextendr_api::{IntoR, Preserved, Rboolean, SEXP, sys};

/// A weak reference lets us observe collection without reading freed memory.
pub(super) fn check_insertion(protect: impl FnOnce(SEXP) -> SEXP, release: impl FnOnce(SEXP)) {
    unsafe {
        let env = Preserved::new(r_eval_str_global("new.env()").unwrap());
        let watch = Preserved::new(sys::R_MakeWeakRef(
            *env,
            SEXP::nil(),
            SEXP::nil(),
            Rboolean::FALSE,
        ));

        // Release the only root immediately before calling protect. Every
        // allocation, including the backing-list allocation, collects.
        r_eval_str_global("gctorture(TRUE)").unwrap();
        let value = protect(env.into_sexp());
        r_eval_str_global("gctorture(FALSE)").unwrap();
        r_eval_str_global("invisible(gc())").unwrap();
        assert_eq!(sys::R_WeakRefKey(*watch), value);

        release(value);
        r_eval_str_global("invisible(gc())").unwrap();
        assert!(sys::R_WeakRefKey(*watch).is_nil());
    }
}
