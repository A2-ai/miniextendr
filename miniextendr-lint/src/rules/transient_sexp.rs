//! MXL306 catches a raw R value held across a later allocation. A Rust
//! binding does not root a SEXP, even for cached strings (#2233).

use crate::{CrateIndex, Diagnostic, LintCode};
use syn::visit::{self, Visit};
use syn::{Expr, Pat, Stmt};

pub fn check(index: &CrateIndex, diagnostics: &mut Vec<Diagnostic>) {
    for (path, data) in &index.file_data {
        for (name, line) in &data.transient_sexps {
            diagnostics.push(
                Diagnostic::new(
                    LintCode::MXL306,
                    path,
                    *line,
                    format!(
                        "R may collect the unprotected SEXP `{name}` during an allocation \
                         before its next use."
                    ),
                )
                .with_help(
                    "Root the value with `OwnedProtect` or `ProtectScope` when creating it, \
                     or insert it immediately into an already protected destination. \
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
                && matches!(effect(unwrapped(&init.expr)), Effect::Raw)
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
    match expr {
        Expr::Paren(paren) => unwrapped(&paren.expr),
        Expr::Unsafe(block) => match &block.block.stmts[..] {
            [Stmt::Expr(inner, None)] => unwrapped(inner),
            _ => expr,
        },
        _ => expr,
    }
}

enum Effect {
    /// May allocate and return an unprotected SEXP.
    Raw,
    /// May collect an earlier value, even if its own result is rooted.
    Allocates,
    /// Inspects the value without making it reachable from R.
    Read,
    Other,
}

/// Classify the outer call only. This keeps `scope.protect_raw(alloc())`
/// out of the candidate set, while the visitor still sees the allocation.
fn effect(expr: &Expr) -> Effect {
    let (ident, owner) = match expr {
        Expr::Call(call) => {
            let Expr::Path(path) = &*call.func else {
                return Effect::Other;
            };
            let mut segments = path.path.segments.iter().rev();
            let Some(last) = segments.next() else {
                return Effect::Other;
            };
            (&last.ident, segments.next().map(|s| &s.ident))
        }
        Expr::MethodCall(call) => (&call.method, None),
        _ => return Effect::Other,
    };
    let ident = ident.to_string();
    let name = ident.strip_suffix("_unchecked").unwrap_or(&ident);
    let method = matches!(expr, Expr::MethodCall(_));
    if name == "into_sexp" && (method || owner.is_some_and(|r| r == "IntoR")) {
        return Effect::Raw;
    }
    if method || owner.is_some_and(|r| r == "ProtectScope") {
        return scope_or_method_effect(name);
    }
    if owner.is_some_and(|r| r == "SEXP") {
        return match name {
            "charsxp"
            | "alloc"
            | "alloc_list"
            | "alloc_strsxp"
            | "scalar_integer"
            | "scalar_real"
            | "scalar_raw"
            | "scalar_complex"
            | "scalar_string"
            | "scalar_string_from_str" => Effect::Raw,
            "symbol" | "install_char" => Effect::Allocates,
            _ => Effect::Other,
        };
    }
    ffi_effect(name)
}

// Rf_ScalarLogical and its SEXP wrappers return one of three permanent singletons.
fn ffi_effect(name: &str) -> Effect {
    match name {
        "Rf_mkChar"
        | "Rf_mkCharLen"
        | "Rf_mkCharCE"
        | "Rf_mkCharLenCE"
        | "Rf_mkString"
        | "Rf_allocVector"
        | "Rf_allocMatrix"
        | "Rf_allocArray"
        | "Rf_alloc3DArray"
        | "Rf_allocLang"
        | "Rf_allocList"
        | "Rf_allocS4Object"
        | "Rf_lengthgets"
        | "Rf_xlengthgets"
        | "Rf_ScalarInteger"
        | "Rf_ScalarReal"
        | "Rf_ScalarRaw"
        | "Rf_ScalarComplex"
        | "Rf_ScalarString"
        | "Rf_duplicate"
        | "Rf_shallow_duplicate"
        | "Rf_coerceVector"
        | "Rf_cons"
        | "Rf_lcons"
        | "Rf_list1"
        | "Rf_list2"
        | "Rf_list3"
        | "Rf_list4"
        | "Rf_lang1"
        | "Rf_lang2"
        | "Rf_lang3"
        | "Rf_lang4"
        | "Rf_lang5"
        | "Rf_lang6"
        | "R_NewEnv"
        | "R_MakeExternalPtr"
        | "R_MakeExternalPtrFn" => Effect::Raw,
        "R_gc"
        | "Rf_install"
        | "Rf_installChar"
        | "Rf_eval"
        | "R_forceAndCall"
        | "Rf_applyClosure"
        | "R_CheckUserInterrupt"
        | "R_PreserveObject" => Effect::Allocates,
        "TYPEOF" | "Rf_length" | "Rf_xlength" | "XLENGTH" | "LENGTH" | "INTEGER_ELT"
        | "REAL_ELT" | "STRING_ELT" | "VECTOR_ELT" | "LOGICAL_ELT" | "COMPLEX_ELT" | "RAW_ELT" => {
            Effect::Read
        }
        _ => Effect::Other,
    }
}

fn scope_or_method_effect(name: &str) -> Effect {
    match name {
        "alloc_vector" | "alloc_matrix" | "alloc_list" | "alloc_strsxp" | "alloc_vecsxp"
        | "alloc_character" | "alloc_integer" | "alloc_real" | "alloc_logical" | "alloc_raw"
        | "alloc_complex" | "alloc_array" | "alloc_3d_array" | "alloc_lang" | "alloc_s4_object"
        | "scalar_integer" | "scalar_real" | "scalar_complex" | "scalar_raw" | "scalar_string"
        | "mkchar" | "mkchar_len_ce" | "mkchar_ce" | "duplicate" | "shallow_duplicate"
        | "coerce" | "new_env" | "cons" | "lcons" | "make_external_ptr" | "lengthgets"
        | "xlengthgets" => Effect::Allocates,
        "len" | "xlength" | "type_of" | "is_empty" | "is_nil" | "as_ptr" | "integer_elt"
        | "real_elt" | "string_elt" | "vector_elt" | "logical_elt" | "complex_elt" | "raw_elt" => {
            Effect::Read
        }
        _ => Effect::Other,
    }
}

/// A use other than a known read may protect or attach the value. Stop
/// there instead of inferring what an arbitrary callee does with it.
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
            usage: Usage::None,
            allocates: false,
            uncertain: false,
        };
        step.visit_expr(expr);
        if step.uncertain {
            break;
        }
        match step.usage {
            Usage::Other => return allocated,
            Usage::Read if allocated => return true,
            _ => {}
        }
        if matches!(expr, Expr::Return(_)) {
            break;
        }
        allocated |= step.allocates;
    }
    false
}

enum Usage {
    None,
    Read,
    Other,
}

struct Step<'a> {
    name: &'a syn::Ident,
    usage: Usage,
    allocates: bool,
    uncertain: bool,
}

impl<'ast> Visit<'ast> for Step<'_> {
    fn visit_expr(&mut self, expr: &'ast Expr) {
        let expr = unwrapped(expr);
        match effect(expr) {
            Effect::Raw | Effect::Allocates => self.allocates = true,
            Effect::Read => {
                let (value, args) = match expr {
                    Expr::MethodCall(call) => (&*call.receiver, call.args.iter()),
                    Expr::Call(call) => {
                        let mut args = call.args.iter();
                        let Some(first) = args.next() else { return };
                        (first, args)
                    }
                    _ => return,
                };
                if matches!(value, Expr::Path(p) if p.path.is_ident(self.name)) {
                    if matches!(self.usage, Usage::None) {
                        self.usage = Usage::Read;
                    }
                } else {
                    self.visit_expr(value);
                }
                for arg in args {
                    self.visit_expr(arg);
                }
                return;
            }
            Effect::Other => {}
        }
        match expr {
            Expr::Path(p) if p.path.is_ident(self.name) => self.usage = Usage::Other,
            Expr::Call(_)
            | Expr::MethodCall(_)
            | Expr::Reference(_)
            | Expr::Paren(_)
            | Expr::Cast(_)
            | Expr::Array(_)
            | Expr::Field(_)
            | Expr::Lit(_)
            | Expr::Path(_)
            | Expr::Return(_) => visit::visit_expr(self, expr),
            // Stop at branches, shadowing scopes, macros, and assignments.
            _ => self.uncertain = true,
        }
    }
}
