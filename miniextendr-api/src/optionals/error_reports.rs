//! Keep the report tree in the existing condition transport. One cause
//! becomes `e$parent`. Siblings share `e$errors` in the order reported.

use crate::RValue;
use crate::condition::{ConditionData, ConditionParent, ERRORS_FIELD, RCondition, RConditionData};
use crate::into_r_error::error_entry;
#[cfg(feature = "rootcause")]
use rootcause::report_collection::ReportCollection;

fn sibling_errors(causes: impl Iterator<Item = RCondition>) -> (String, RValue) {
    let entries = causes
        .enumerate()
        .map(|(i, cause)| error_entry(&[i + 1], None, cause))
        .collect();
    (ERRORS_FIELD.into(), RValue::List(entries))
}

// Wrappers expose the same condition as their report or frame. Keep the
// internal siblings field on the way through RError::from_condition too.
macro_rules! delegate_report {
    ($this:ident => $report:expr) => {
        fn message(&$this) -> String {
            ($report).message()
        }

        fn class(&$this) -> Vec<String> {
            ($report).class()
        }

        fn data(&$this) -> Option<ConditionData> {
            ($report).data()
        }

        fn __mx_parent(&$this) -> Option<ConditionParent> {
            ($report).__mx_parent()
        }

        fn __mx_keeps_internal_fields(&$this) -> bool {
            true
        }
    };
}

// region: rootcause

/// A context's standard error source is separate from its child reports.
#[cfg(feature = "rootcause")]
fn source_condition(error: &dyn std::error::Error) -> RCondition {
    RCondition {
        message: error.to_string(),
        parent: error.source().map(|cause| source_condition(cause).into()),
        ..Default::default()
    }
}

/// Each report keeps its current context as the message and its visible
/// attachments as a character vector. A standard error source comes before
/// any child reports at the same level.
#[cfg(feature = "rootcause")]
impl<C: ?Sized, O, T> RConditionData for rootcause::ReportRef<'_, C, O, T> {
    fn message(&self) -> String {
        self.format_current_context().to_string()
    }

    fn class(&self) -> Vec<String> {
        vec!["miniextendr_rootcause_error".into()]
    }

    fn data(&self) -> Option<ConditionData> {
        use rootcause::handlers::{AttachmentFormattingPlacement, FormattingFunction};

        let mut fields = report_siblings(self.current_context_error_source(), self.children())
            .unwrap_or_default();
        let attachments: Vec<String> = self
            .attachments()
            .iter()
            .filter_map(|attachment| {
                let style = attachment.preferred_formatting_style(FormattingFunction::Display);
                if matches!(
                    style.placement,
                    AttachmentFormattingPlacement::Hidden | AttachmentFormattingPlacement::Opaque
                ) {
                    return None;
                }
                Some(match style.function {
                    FormattingFunction::Display => attachment.to_string(),
                    FormattingFunction::Debug => format!("{attachment:?}"),
                })
            })
            .collect();
        if !attachments.is_empty() {
            fields.push(("attachments".into(), attachments.into()));
        }

        (!fields.is_empty()).then_some(fields)
    }

    fn __mx_parent(&self) -> Option<ConditionParent> {
        report_parent(self.current_context_error_source(), self.children())
    }

    fn __mx_keeps_internal_fields(&self) -> bool {
        true
    }
}

#[cfg(feature = "rootcause")]
fn report_siblings<C: ?Sized, T>(
    source: Option<&dyn std::error::Error>,
    reports: &ReportCollection<C, T>,
) -> Option<ConditionData> {
    (reports.len() + usize::from(source.is_some()) > 1).then(|| {
        let children = reports.iter().map(|child| RCondition::from_data(&child));
        vec![sibling_errors(
            source.into_iter().map(source_condition).chain(children),
        )]
    })
}

#[cfg(feature = "rootcause")]
fn report_parent<C: ?Sized, T>(
    source: Option<&dyn std::error::Error>,
    reports: &ReportCollection<C, T>,
) -> Option<ConditionParent> {
    match (source, reports.len()) {
        (Some(source), 0) => Some(source_condition(source).into()),
        (None, 1) => reports
            .get(0)
            .map(|child| RCondition::from_data(&child).into()),
        _ => None,
    }
}

#[cfg(feature = "rootcause")]
impl<C: ?Sized, O: rootcause::markers::ReportOwnershipMarker, T> RConditionData
    for rootcause::Report<C, O, T>
{
    delegate_report!(self => self.as_ref());
}

#[cfg(feature = "rootcause")]
impl<C: ?Sized, T> RConditionData for rootcause::ReportMut<'_, C, T> {
    delegate_report!(self => self.as_ref());
}

#[cfg(feature = "rootcause")]
impl<C: ?Sized, T> RConditionData for rootcause::compat::ReportAsError<C, T> {
    delegate_report!(self => self.0);
}

#[cfg(feature = "rootcause")]
impl RConditionData for rootcause::compat::MainReport {
    // MainReport only exposes the underlying report by value. Its Clone
    // shares the same report, so the wrapper can stay borrowed.
    delegate_report!(self => rootcause::Report::from(self.clone()));
}

/// A bare collection has no enclosing context. Give it a count and
/// preserve each report with the same parent/sibling rule as a context.
#[cfg(feature = "rootcause")]
impl<C: ?Sized, T> RConditionData for ReportCollection<C, T> {
    fn message(&self) -> String {
        match self.len() {
            1 => "1 error".into(),
            n => format!("{n} errors"),
        }
    }

    fn class(&self) -> Vec<String> {
        vec!["miniextendr_rootcause_error".into()]
    }

    fn data(&self) -> Option<ConditionData> {
        report_siblings(None, self)
    }

    fn __mx_parent(&self) -> Option<ConditionParent> {
        report_parent(None, self)
    }

    fn __mx_keeps_internal_fields(&self) -> bool {
        true
    }
}

// endregion

// region: exn

/// Exn already turns standard error sources into frames. Walk each frame
/// once and keep its location separate from its message.
#[cfg(feature = "exn")]
impl RConditionData for exn::Frame {
    fn message(&self) -> String {
        self.to_string()
    }

    fn class(&self) -> Vec<String> {
        vec!["miniextendr_exn_error".into()]
    }

    fn data(&self) -> Option<ConditionData> {
        let mut fields = vec![("location".into(), self.location().to_string().into())];
        if self.children().len() > 1 {
            fields.push(sibling_errors(
                self.children().iter().map(RCondition::from_data),
            ));
        }
        Some(fields)
    }

    fn __mx_parent(&self) -> Option<ConditionParent> {
        match self.children() {
            [cause] => Some(RCondition::from_data(cause).into()),
            _ => None,
        }
    }

    fn __mx_keeps_internal_fields(&self) -> bool {
        true
    }
}

#[cfg(feature = "exn")]
impl<E: std::error::Error + Send + Sync + 'static> RConditionData for exn::Exn<E> {
    delegate_report!(self => self.frame());
}

// endregion
