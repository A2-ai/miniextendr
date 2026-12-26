use super::{bessel_j, choose, dpois, pnorm, scalar};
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

type Call = fn() -> f64;

/// A call that makes R warn, and what the entry point under it left behind.
struct NativeWarning {
    call: Call,
    dropped: bool,
    returned: bool,
}

unsafe extern "C-unwind" fn native_warning(data: *mut c_void) -> SEXP {
    with_r_unwind_protect(
        || {
            // SAFETY: try_call passed the unique pointer for this synchronous call.
            let run = unsafe { &mut *data.cast::<NativeWarning>() };
            let _probe = DropProbe(&mut run.dropped);
            (run.call)();
            run.returned = true;
            SEXP::nil()
        },
        None,
    )
}

/// nmath's own warnings, promoted to R errors in the middle of a routine: the
/// Rust caller unwinds, and the workspace the Bessel routine had taken from
/// `R_alloc` is released.
#[test]
fn promoted_native_warnings_leave_nothing_behind() {
    crate::tests::with_r_thread(|| unsafe {
        let cases: [(Call, &str); 3] = [
            (|| dpois(1.5, 2.0, false), "non-integer x = 1.5"),
            (|| choose(5.0, 2.5), "must be integer"),
            // Warns after it has allocated. A large `x` would not do: R 4.6.2
            // no longer warns about it.
            (|| bessel_j(1e-10, 50.0), "precision lost in result"),
        ];
        let options = OwnedProtect::new(r_eval_str_global("options(warn = 2L)").unwrap());
        let memory = sys::vmaxget();
        let results = cases.map(|(call, expected)| {
            let mut run = NativeWarning {
                call,
                dropped: false,
                returned: false,
            };
            let error = try_call(native_warning, (&raw mut run).cast());
            (run, error, expected, sys::vmaxget())
        });
        RCall::new("options")
            .arg(options.get())
            .eval_base()
            .unwrap();

        for (run, error, expected, memory_after) in results {
            let error = error.expect_err("the R caller must see the promoted warning");
            assert!(error.message().contains(expected), "{error}");
            assert!(run.dropped && !run.returned, "{expected}");
            assert_eq!(memory_after, memory, "{expected}: R_alloc memory");
        }
    });
}
