//! MXL206: make the default loss of `[name()]` and `[pkg::name()]` links
//! visible. An explicit setting acknowledges the choice in either direction.

use crate::crate_index::CrateIndex;
use crate::diagnostic::Diagnostic;
use crate::lint_code::LintCode;

pub fn check(index: &CrateIndex, diagnostics: &mut Vec<Diagnostic>) {
    if index.prose_links_keep.is_some() {
        return;
    }
    for (path, data) in &index.file_data {
        for (written, line) in &data.doc_links.prose_calls {
            diagnostics.push(
                Diagnostic::new(
                    LintCode::MXL206,
                    path,
                    *line,
                    format!("The default `roxygen_prose_links` setting turns `{written}` in leading prose into plain text in R help."),
                )
                .with_help(
                    "Set `roxygen_prose_links = \"keep\"` in `[package.metadata.miniextendr]` or move this prose under `@description`. \
                     To strip links intentionally, set `roxygen_prose_links = \"strip\"`.",
                ),
            );
        }
    }
}
