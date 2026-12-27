//! `s3(generic = "format", print)`: the `print` method that shows what a
//! `format` method returns, on a function and on a class.

use miniextendr_api::{List, SEXP, miniextendr};

/// A receipt as text
///
/// @param x A receipt.
/// @param ... Not used.
/// @return `format()` gives the lines, and `print()` shows them.
#[miniextendr(s3(generic = "format", class = "mx_receipt", print))]
pub fn format_mx_receipt(x: List, _dots: ...) -> Vec<String> {
    vec!["A receipt".to_string(), format!("{} entries", x.len())]
}

/// @param x An object.
#[miniextendr(noexport, s3(generic = "format", class = "mx_receipt_hidden", print))]
pub fn format_mx_receipt_hidden(x: SEXP, _dots: ...) -> String {
    let _ = x;
    "hidden".to_string()
}

/// A counter that prints its text
#[derive(miniextendr_api::ExternalPtr)]
pub struct PrintedCounter {
    n: i32,
}

#[miniextendr(s3)]
impl PrintedCounter {
    /// @param n Where it starts.
    pub fn new(n: i32) -> Self {
        Self { n }
    }

    /// The text of the counter.
    #[miniextendr(s3(generic = "format", print))]
    pub fn format(&self) -> String {
        format!("<counter at {}>", self.n)
    }
}
