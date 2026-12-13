//! Exercise the generated Result arms and the R helper that signals them.

use super::with_r_thread;
use crate::RCall;
use crate::expression::r_eval_str_global;
use crate::prelude::*;
use std::io::Error;

#[derive(Debug)]
struct Input(Error);

impl std::fmt::Display for Input {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("input")
    }
}

impl std::error::Error for Input {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

/// Run the handler in R, where a missing class or a lost cause fails the test.
fn check_report(value: SEXP, class: &str, checks: &str) {
    let code = format!(
        "function(value, raise) {{
            e <- tryCatch(raise(value, quote(read_input())), {class} = identity)
            stopifnot(inherits(e, 'rust_error'), identical(e$kind, 'result_err'),
                      identical(conditionCall(e), quote(read_input())))
            {checks}
            TRUE
        }}"
    );
    // SAFETY: the tests run on the R thread. Keep the wrapper result rooted
    // while parsing the check and constructing the R call.
    unsafe {
        let value = OwnedProtect::new(value);
        let check = RCall::from_sexp(r_eval_str_global(&code).unwrap())
            .arg(value.get())
            .arg(crate::deferred_condition::raise_condition_helper());
        assert!(check.eval_base_as::<bool>().unwrap());
    }
}

#[cfg(feature = "rootcause")]
#[miniextendr(noexport)]
pub fn report_input(text: &str) -> rootcause::Result<i32> {
    use rootcause::prelude::ResultExt;
    Ok(text
        .parse::<i32>()
        .context("invalid count")
        .attach("column n")?)
}

#[cfg(feature = "rootcause")]
#[test]
fn rootcause_result_keeps_context_and_attachments() {
    with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let call = |text: &str| {
            C_miniextendr_api_report_input(SEXP::nil(), scope.protect_raw(text.into_sexp()))
        };
        assert_eq!(
            i32::try_from_sexp(scope.protect_raw(call("17"))).unwrap(),
            17
        );
        check_report(
            call("bad"),
            "miniextendr_rootcause_error",
            "
            stopifnot(identical(conditionMessage(e), 'invalid count'),
                      'column n' %in% e$attachments,
                      inherits(e$parent, 'miniextendr_rootcause_error'),
                      identical(conditionMessage(e$parent), 'invalid digit found in string'),
                      is.null(e$parent$parent), is.null(e$errors))
        ",
        );
    });
}

#[cfg(feature = "rootcause")]
#[test]
fn rootcause_skips_hidden_and_opaque_attachments_before_formatting() {
    use crate::condition::RConditionData;
    use rootcause::handlers::{
        AttachmentFormattingPlacement as Placement, AttachmentFormattingStyle, AttachmentHandler,
        FormattingFunction,
    };

    struct Private;
    impl AttachmentHandler<Placement> for Private {
        fn preferred_formatting_style(
            placement: &Placement,
            _: FormattingFunction,
        ) -> AttachmentFormattingStyle {
            AttachmentFormattingStyle {
                placement: *placement,
                ..Default::default()
            }
        }

        fn display(_: &Placement, _: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            panic!("formatted a private attachment")
        }

        fn debug(_: &Placement, _: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            panic!("formatted a private attachment")
        }
    }

    let report = Report::new_sendsync(Error::other("input"))
        .attach("visible")
        .attach_custom::<Private, _>(Placement::Hidden)
        .attach_custom::<Private, _>(Placement::Opaque);
    let fields = report.data().unwrap();
    assert!(matches!(&fields[0].1, crate::RValue::Character(values)
        if values.iter().flatten().any(|text| text == "visible")));
}

#[cfg(feature = "rootcause")]
#[test]
fn typed_local_cloneable_report_keeps_source_and_sibling() {
    use crate::condition::{RError, into_r_err_parts};
    use crate::error_value::result_err_condition_value;

    with_r_thread(|| unsafe {
        let mut report = Report::new_local(Input(Error::other("source")));
        let err = result_err_condition_value(into_r_err_parts(&report), None);
        check_report(
            err,
            "miniextendr_rootcause_error",
            "
            stopifnot(identical(conditionMessage(e$parent), 'source'), is.null(e$errors))
        ",
        );
        report.children_mut().push(
            Report::new_local(Error::other("child"))
                .into_dynamic()
                .into_cloneable(),
        );
        let converted = RError::from_condition(report.into_cloneable());
        let err = result_err_condition_value(into_r_err_parts(&converted), None);
        check_report(
            err,
            "miniextendr_rootcause_error",
            "
            stopifnot(is.null(e$parent), length(e$errors) == 2L,
                      identical(conditionMessage(e$errors[[1]]$condition), 'source'),
                      identical(conditionMessage(e$errors[[2]]$condition), 'child'))
        ",
        );
    });
}

#[cfg(feature = "rootcause")]
#[test]
fn borrowed_and_compat_reports_keep_context_and_fields() {
    use crate::condition::{RConditionData, RError, into_r_err_parts};
    use crate::error_value::result_err_condition_value;
    use rootcause::compat::{MainReport, ReportAsError};

    fn check(report: impl RConditionData) {
        let converted = RError::from_condition(report);
        // SAFETY: this test runs each check on the embedded R thread.
        let err = unsafe { result_err_condition_value(into_r_err_parts(&converted), None) };
        check_report(
            err,
            "miniextendr_rootcause_error",
            "
            stopifnot(identical(conditionMessage(e), 'parse'),
                      'column n' %in% e$attachments,
                      identical(conditionMessage(e$parent), 'bad digit'))
        ",
        );
    }

    with_r_thread(|| {
        let mut report = Report::new_sendsync(Error::other("bad digit"))
            .context("parse")
            .attach("column n");
        check(report.as_ref());
        check(report.as_mut());
        let shared = report.into_cloneable();
        check(ReportAsError(shared.clone()));
        check(MainReport::from(shared));
    });
}

#[cfg(feature = "rootcause")]
#[miniextendr(noexport)]
pub fn report_batch(n: i32) -> Result<i32, rootcause::report_collection::ReportCollection<Error>> {
    let mut reports = rootcause::report_collection::ReportCollection::new_sendsync();
    for i in 1..=n {
        reports.push(Report::new_sendsync(Error::other(format!("row {i}"))).into_cloneable());
    }
    Err(reports)
}

#[cfg(feature = "rootcause")]
#[test]
fn report_collection_keeps_zero_one_and_many_causes() {
    with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let check = |n: i32, checks| {
            let err = C_miniextendr_api_report_batch(SEXP::nil(), scope.protect_raw(n.into_sexp()));
            check_report(err, "miniextendr_rootcause_error", checks);
        };
        check(
            0,
            "stopifnot(identical(conditionMessage(e), '0 errors'),
                            is.null(e$parent), is.null(e$errors))",
        );
        check(
            1,
            "stopifnot(identical(conditionMessage(e), '1 error'),
                            identical(conditionMessage(e$parent), 'row 1'), is.null(e$errors))",
        );
        check(
            2,
            "stopifnot(identical(conditionMessage(e), '2 errors'), is.null(e$parent),
                            length(e$errors) == 2L,
                            identical(conditionMessage(e$errors[[1]]$condition), 'row 1'),
                            identical(conditionMessage(e$errors[[2]]$condition), 'row 2'))",
        );
    });
}

#[cfg(feature = "exn")]
#[miniextendr(noexport)]
pub fn exception_input(ok: bool) -> exn::Result<i32, Error> {
    if ok {
        return Ok(17);
    }
    let causes = [
        Exn::new(Error::other("bad digit")).raise(Error::other("first")),
        Exn::new(Error::other("second")),
    ];
    Err(Exn::raise_all(Error::other("invalid rows"), causes))
}

#[cfg(feature = "exn")]
#[test]
fn exn_result_keeps_sibling_order_and_nested_causes() {
    with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let call = |ok: bool| {
            C_miniextendr_api_exception_input(SEXP::nil(), scope.protect_raw(ok.into_sexp()))
        };
        assert_eq!(
            i32::try_from_sexp(scope.protect_raw(call(true))).unwrap(),
            17
        );
        check_report(
            call(false),
            "miniextendr_exn_error",
            "
            first <- e$errors[[1]]$condition
            stopifnot(identical(conditionMessage(e), 'invalid rows'),
                      grepl('error_reports.rs', e$location, fixed = TRUE),
                      is.null(e$parent), length(e$errors) == 2L,
                      identical(e$errors[[1]]$index, 1L), identical(e$errors[[2]]$index, 2L),
                      inherits(first, 'miniextendr_exn_error'),
                      identical(conditionMessage(first), 'first'),
                      identical(conditionMessage(first$parent), 'bad digit'),
                      identical(conditionMessage(e$errors[[2]]$condition), 'second'))
        ",
        );
    });
}

#[cfg(feature = "exn")]
#[test]
fn exn_frame_keeps_a_standard_source_once() {
    use crate::condition::into_r_err_parts;
    use crate::error_value::result_err_condition_value;

    with_r_thread(|| unsafe {
        let exn = Exn::new(Input(Error::other("source")));
        let err = result_err_condition_value(into_r_err_parts(exn.frame()), None);
        check_report(
            err,
            "miniextendr_exn_error",
            "
            stopifnot(identical(conditionMessage(e), 'input'), is.null(e$errors),
                      identical(conditionMessage(e$parent), 'source'),
                      is.null(e$parent$parent), identical(e$location, e$parent$location))
        ",
        );
    });
}

#[cfg(feature = "exn")]
#[test]
fn wide_report_uses_bounded_protect_headroom() {
    use crate::condition::into_r_err_parts;
    use crate::error_value::result_err_condition_value;
    use crate::protect_headroom::with_protect_headroom;

    with_r_thread(|| {
        let children = (0..5_000).map(|i| Exn::new(Error::other(i.to_string())));
        let report = Exn::raise_all(Error::other("batch"), children);
        with_protect_headroom(1_000, || unsafe {
            let err = result_err_condition_value(into_r_err_parts(&report), None);
            check_report(
                err,
                "miniextendr_exn_error",
                "
                stopifnot(length(e$errors) == 5000L,
                          identical(conditionMessage(e$errors[[5000]]$condition), '4999'))
            ",
            );
        });
    });
}
