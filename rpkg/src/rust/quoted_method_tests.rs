//! Class and trait method captures (#1839). Return the original objects
//! so R can check identity, promises and caller frames across dispatch.
use miniextendr_api::{ExternalPtr, Missing, NamedListBuilder, Quosure, Quoted, SEXP, miniextendr};

fn capture(expr: Quoted, tidy: Missing<Quosure>) -> NamedListBuilder {
    let mut out = NamedListBuilder::new();
    out.push_sexp("expr", expr.expr());
    out.push_sexp("env", expr.env());
    if let Missing::Present(tidy) = tidy {
        out.push_sexp("tidy", tidy.sexp());
    }
    out
}

macro_rules! quoted_class {
    ($name:ident, $system:ident, $visibility:ident, $method:ident) => {
        #[derive(ExternalPtr, Default)]
        pub struct $name;

        /// @noRd
        #[miniextendr($system, $visibility)]
        impl $name {
            pub fn new() -> Self {
                Self
            }

            #[miniextendr(formal(expr = "cond"), defaults(tidy = "stop('forced')"))]
            pub fn $method(&self, expr: Quoted, tidy: Missing<Quosure>) -> NamedListBuilder {
                capture(expr, tidy)
            }
        }
    };
}

quoted_class!(QuotedEnv, env, noexport, mx_capture);
quoted_class!(QuotedR6, r6, noexport, mx_capture);
quoted_class!(QuotedS3, s3, internal, mx_capture_s3);
quoted_class!(QuotedS4, s4, noexport, mx_capture);
quoted_class!(QuotedS7, s7, noexport, mx_capture_s7);

#[cfg(feature = "vctrs")]
mod vctrs {
    use super::*;
    pub struct QuotedVector;

    /// @noRd
    #[miniextendr(vctrs(kind = "vctr", base = "double", abbr = "qv"), noexport)]
    impl QuotedVector {
        #[allow(clippy::new_ret_no_self)]
        pub fn new(values: Vec<f64>) -> Vec<f64> {
            values
        }

        #[miniextendr(defaults(tidy = "stop('forced')"))]
        pub fn mx_capture(
            _values: Vec<f64>,
            cond: Quoted,
            tidy: Missing<Quosure>,
        ) -> NamedListBuilder {
            capture(cond, tidy)
        }
    }
}

#[miniextendr]
pub trait CaptureArgument {
    fn mx_trait_capture(&self, expr: Missing<Quoted>, tidy: Quosure) -> SEXP;
}

#[miniextendr(s7, noexport)]
impl CaptureArgument for QuotedS7 {
    fn mx_trait_capture(&self, expr: Missing<Quoted>, tidy: Quosure) -> SEXP {
        match expr {
            Missing::Absent => tidy.sexp(),
            Missing::Present(expr) => expr.env(),
        }
    }
}
