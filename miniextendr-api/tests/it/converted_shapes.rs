//! Std and third-party shapes that convert between R and Rust (#2323), one
//! table per family.
//!
//! A row names an R expression and the Rust value it stands for:
//! [`Checks::both`] checks the two directions, [`Checks::reads`] and
//! [`Checks::returns`] one of them, and [`Checks::refuses`] an input's error
//! text. Every failing row is reported with the Rust type's name.

use crate::r_test_utils;

use miniextendr_api::expression::r_eval_str_global;
use miniextendr_api::from_r::TryFromSexp;
use miniextendr_api::from_r::access::RawReadable;
use miniextendr_api::gc_protect::OwnedProtect;
use miniextendr_api::{IntoR, SexpExt};
use std::fmt::{Debug, Display};

#[cfg(feature = "arrow")]
mod arrow;
mod durations;
#[cfg(feature = "num-rational")]
mod fractions;
#[cfg(feature = "ndarray")]
mod ndarray;
mod optionals;
mod std_types;
mod wide_integers;

/// The rows of one table that failed, one message each.
#[derive(Default)]
struct Checks {
    failures: Vec<String>,
}

/// Runs a table on the R thread. The assertion runs there too:
/// `with_r_thread` prints its message, while miniextendr's panic hook, which
/// is silent by default, hides the message of a panic on the test's thread.
fn check(table: impl FnOnce(&mut Checks) + Send + 'static) {
    r_test_utils::with_r_thread(move || {
        let mut checks = Checks::default();
        table(&mut checks);
        let failures = checks.failures;
        assert!(failures.is_empty(), "\n{}\n", failures.join("\n"));
    });
}

/// `src` evaluated in R's global environment, kept rooted.
fn eval(src: &str) -> OwnedProtect {
    unsafe {
        OwnedProtect::new(r_eval_str_global(src).unwrap_or_else(|e| panic!("`{src}` failed: {e}")))
    }
}

/// `value`'s R object as R prints its source, for a failure message.
fn deparse(value: &OwnedProtect) -> String {
    let lines = unsafe {
        miniextendr_api::expression::RCall::new("deparse")
            .arg(value.get())
            .eval_base()
            .expect("deparse() should not fail")
    };
    let lines = unsafe { OwnedProtect::new(lines) };
    Vec::<String>::try_from_sexp(lines.get())
        .expect("deparse() returns strings")
        .join(" ")
}

impl Checks {
    /// `src` converts to `expected`.
    fn reads<T>(&mut self, src: &str, expected: &T)
    where
        T: TryFromSexp<Access: RawReadable, Error: Display> + PartialEq + Debug,
    {
        let shape = std::any::type_name::<T>();
        let input = eval(src);
        match T::try_from_sexp(input.get()) {
            Ok(value) if value == *expected => {}
            Ok(value) => self.failures.push(format!(
                "{shape}: `{src}` read as {value:?}, not {expected:?}"
            )),
            Err(e) => self
                .failures
                .push(format!("{shape}: `{src}` was refused: {e}")),
        }
    }

    /// `src` does not convert to `T`, and the error is exactly `message`.
    fn refuses<T>(&mut self, src: &str, message: &str)
    where
        T: TryFromSexp<Access: RawReadable, Error: Display>,
    {
        let shape = std::any::type_name::<T>();
        let input = eval(src);
        match T::try_from_sexp(input.get()) {
            Ok(_) => self
                .failures
                .push(format!("{shape}: `{src}` was accepted, not refused")),
            Err(e) if e.to_string() == message => {}
            Err(e) => self.failures.push(format!(
                "{shape}: `{src}` was refused with {:?}, not {message:?}",
                e.to_string()
            )),
        }
    }

    /// `value` returns to R as an object `identical()` to `src`.
    fn returns<T: IntoR>(&mut self, value: T, src: &str) {
        let shape = std::any::type_name::<T>();
        let expected = eval(src);
        let actual = unsafe { OwnedProtect::new(value.into_sexp()) };
        if !actual.get().is_identical(expected.get()) {
            self.failures.push(format!(
                "{shape}: returned `{}`, not `{src}`",
                deparse(&actual)
            ));
        }
    }

    /// `src` converts to `value`, and `value` returns as `src`.
    fn both<T>(&mut self, src: &str, value: T)
    where
        T: TryFromSexp<Access: RawReadable, Error: Display> + IntoR + PartialEq + Debug,
    {
        self.reads(src, &value);
        self.returns(value, src);
    }
}
