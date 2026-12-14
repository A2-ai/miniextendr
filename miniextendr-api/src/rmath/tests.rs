use super::{pnorm, scalar};
use crate::expression::try_call;
use crate::unwind_protect::with_r_unwind_protect;
use crate::{OwnedProtect, RCall, SEXP, r_eval_str_global, sys};
use std::ffi::c_void;

struct DropProbe<'a>(&'a mut bool);

impl Drop for DropProbe<'_> {
    fn drop(&mut self) {
        *self.0 = true;
    }
}

// Use the same entry guard as a generated .Call. Native convergence warnings
// depend on R's implementation and inputs, so signal one directly through
// the scalar guard without relying on a particular qchisq iteration failing.
unsafe extern "C-unwind" fn warning_probe(data: *mut c_void) -> SEXP {
    with_r_unwind_protect(
        || {
            // SAFETY: try_call passed the unique pointer for this synchronous call.
            let _probe = DropProbe(unsafe { &mut *data.cast::<bool>() });
            // SAFETY: this callback runs on R's main thread. The scalar body
            // holds only pointers to static C strings across the R warning.
            unsafe {
                scalar(|| {
                    sys::Rf_warning(c"%s".as_ptr(), c"Rmath precision warning".as_ptr());
                    0.0
                });
            }
            SEXP::nil()
        },
        None,
    )
}

#[test]
fn promoted_warning_drops_rust_state_and_reaches_r() {
    crate::tests::with_r_thread(|| unsafe {
        let options = OwnedProtect::new(r_eval_str_global("options(warn = 2L)").unwrap());
        let mut dropped = false;
        let result = try_call(warning_probe, (&raw mut dropped).cast());
        RCall::new("options")
            .arg(options.get())
            .eval_base()
            .unwrap();

        let error = result.expect_err("the R caller must see the promoted warning");
        assert!(
            error.message().contains("Rmath precision warning"),
            "{error}"
        );
        assert!(dropped);
        assert_eq!(pnorm(0.0, 0.0, 1.0, true, false), 0.5);
    });
}
