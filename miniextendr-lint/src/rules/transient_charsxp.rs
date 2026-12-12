//! MXL306 catches the allocation order that left a time-zone string
//! unprotected in #2233. The string cache is weak, so passing a GC stress
//! test alone does not establish that the string was reachable.

use crate::{CrateIndex, Diagnostic, LintCode};
use syn::visit::{self, Visit};
use syn::{Expr, Pat, Stmt};

pub fn check(index: &CrateIndex, diagnostics: &mut Vec<Diagnostic>) {
    for (path, data) in &index.file_data {
        for (name, line) in &data.transient_charsxps {
            diagnostics.push(
                Diagnostic::new(
                    LintCode::MXL306,
                    path,
                    *line,
                    format!(
                        "R can collect the unprotected CHARSXP `{name}` during an allocation \
                         before its first use."
                    ),
                )
                .with_help(
                    "Allocate and protect the destination vector first, then insert the string \
                     immediately. Otherwise protect the string with `OwnedProtect` when creating it. \
                     Suppress a proven safe binding with `// mxl::allow(MXL306)`.",
                ),
            );
        }
    }
}

pub(crate) fn collect(file: &syn::File) -> Vec<(String, usize)> {
    let mut bindings = Bindings::default();
    bindings.visit_file(file);
    bindings.0
}

#[derive(Default)]
struct Bindings(Vec<(String, usize)>);

impl<'ast> Visit<'ast> for Bindings {
    fn visit_block(&mut self, block: &'ast syn::Block) {
        for (i, stmt) in block.stmts.iter().enumerate() {
            if let Stmt::Local(local) = stmt
                && let Pat::Ident(binding) = pattern(local)
                && let Some(init) = &local.init
                && let Expr::Call(call) = unwrapped(&init.expr)
                && creates_string(call)
                && crosses_allocation(&binding.ident, &block.stmts[i + 1..])
            {
                self.0
                    .push((binding.ident.to_string(), binding.ident.span().start().line));
            }
        }
        visit::visit_block(self, block);
    }
}

fn pattern(local: &syn::Local) -> &Pat {
    match &local.pat {
        Pat::Type(typed) => &typed.pat,
        pat => pat,
    }
}

/// A raw FFI call is often the sole expression of an unsafe block.
fn unwrapped(expr: &Expr) -> &Expr {
    if let Expr::Unsafe(block) = expr
        && let [Stmt::Expr(inner, None)] = &block.block.stmts[..]
    {
        return inner;
    }
    expr
}

fn creates_string(call: &syn::ExprCall) -> bool {
    let Expr::Path(path) = &*call.func else {
        return false;
    };
    let mut segments = path.path.segments.iter().rev();
    let Some(last) = segments.next() else {
        return false;
    };
    let name = last.ident.to_string();
    match name.strip_suffix("_unchecked").unwrap_or(&name) {
        "charsxp" => segments.next().is_some_and(|s| s.ident == "SEXP"),
        "Rf_mkChar" | "Rf_mkCharLen" | "Rf_mkCharCE" | "Rf_mkCharLenCE" => true,
        _ => false,
    }
}

/// Only follow straight-line statements to the first use. That use may
/// protect or attach the string, so later uses cannot establish a gap.
fn crosses_allocation(name: &syn::Ident, rest: &[Stmt]) -> bool {
    let mut allocated = false;
    for stmt in rest {
        let expr = match stmt {
            Stmt::Local(local) => {
                match pattern(local) {
                    Pat::Ident(p) if p.ident != *name => {}
                    Pat::Wild(_) => {}
                    _ => break,
                }
                let Some(init) = &local.init else { break };
                &*init.expr
            }
            Stmt::Expr(expr, _) => expr,
            _ => break,
        };
        let mut step = Step {
            name,
            used: false,
            allocates: false,
            uncertain: false,
        };
        step.visit_expr(unwrapped(expr));
        if step.uncertain {
            break;
        }
        if step.used {
            return allocated;
        }
        allocated |= step.allocates;
    }
    false
}

struct Step<'a> {
    name: &'a syn::Ident,
    used: bool,
    allocates: bool,
    uncertain: bool,
}

impl<'ast> Visit<'ast> for Step<'_> {
    fn visit_expr(&mut self, expr: &'ast Expr) {
        match expr {
            Expr::Path(p) if p.path.is_ident(self.name) => self.used = true,
            Expr::Call(call) => {
                if let Expr::Path(p) = &*call.func
                    && let Some(last) = p.path.segments.last()
                {
                    let name = last.ident.to_string();
                    self.allocates |= creates_string(call)
                        || matches!(
                            name.strip_suffix("_unchecked").unwrap_or(&name),
                            "Rf_allocVector" | "Rf_allocMatrix" | "Rf_mkString" | "R_gc"
                        );
                }
                visit::visit_expr_call(self, call);
            }
            Expr::MethodCall(_)
            | Expr::Reference(_)
            | Expr::Paren(_)
            | Expr::Cast(_)
            | Expr::Array(_)
            | Expr::Field(_)
            | Expr::Lit(_)
            | Expr::Path(_) => visit::visit_expr(self, expr),
            // Stop at branches, shadowing scopes, macros, and assignments.
            _ => self.uncertain = true,
        }
    }
}
