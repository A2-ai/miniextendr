//! Temporary paths and scratch storage for an R session.
//!
//! Enable the `tempfile` feature and call these helpers on R's main thread.
//! [Base R](https://stat.ethz.ch/R-manual/R-devel/library/base/html/tempfile.html)
//! chooses the directory at startup. Reading it on each call respects later
//! changes made by R, including recreation by `tempdir(check = TRUE)`.
//!
//! Use [`r_tempfile`] for candidate names. For exclusive creation use
//! [`scratch_file`] or [`scratch_dir`]. The resulting owners can move to a
//! Rust worker. Finish using them before the session ends. Dropping an owner
//! attempts cleanup, including during unwinding. Use `close()` to check errors.
//!
//! ```no_run
//! # use miniextendr_api::{condition::RError, scratch_file};
//! # use std::io::Write;
//! # fn example() -> Result<(), RError> {
//! let mut scratch = scratch_file("model-")?;
//! scratch.write_all(b"intermediate result")?;
//! scratch.close()?;
//! # Ok(())
//! # }
//! ```

use std::path::PathBuf;

use crate::{RCall, condition::RError, expression::REvalError, with_r_thread};
use tempfile::Builder;
pub use tempfile::{NamedTempFile, TempDir};

/// Retain the original R condition when a base function rejects a request.
fn base_error(error: REvalError) -> RError {
    RError::new(error.message()).with_parent(error)
}

/// Return the current R session's temporary directory as an owned path.
///
/// Pass `true` to ask R to check and, if necessary, recreate the directory.
/// Returns an error if R fails or the path is relative or cannot be read as
/// a Unicode string. A relative path might resolve elsewhere after a change
/// of working directory.
///
/// # Panics
/// Panics outside R's main thread.
pub fn r_tempdir(check: bool) -> Result<PathBuf, RError> {
    // SAFETY: with_r_thread checks the calling thread. The call owns its
    // arguments and eval_base_as roots the result during conversion.
    let path = with_r_thread(|| unsafe {
        RCall::from_cstr(c"tempdir")
            .arg_value(check)
            .eval_base_as::<String>()
    })
    .map_err(base_error)?;
    let path = PathBuf::from(path);
    if !path.is_absolute() {
        return Err(RError::new("R returned a non-absolute session directory"));
    }
    Ok(path)
}

/// Ask `base::tempfile(pattern, tmpdir, fileext)` for unused names.
///
/// Pass `None` to use R's temporary directory. R recycles the vectors and
/// supplies the random components. A name does not reserve a file.
/// Returns an error for embedded NULs, R errors or failed string conversions.
///
/// # Panics
/// Panics outside R's main thread.
pub fn r_tempfile(
    pattern: &[&str],
    tmpdir: Option<&[&str]>,
    fileext: &[&str],
) -> Result<Vec<String>, RError> {
    let mut invalid = Vec::new();
    for (name, values) in [
        ("pattern", pattern),
        ("tmpdir", tmpdir.unwrap_or_default()),
        ("fileext", fileext),
    ] {
        for (i, value) in values.iter().enumerate() {
            if value.contains('\0') {
                invalid.push(format!("{name}[{}]", i + 1));
            }
        }
    }
    if !invalid.is_empty() {
        return Err(RError::new(format!(
            "temporary name arguments contain NUL in {}",
            invalid.join(", ")
        ))
        .class("invalid_argument"));
    }
    // SAFETY: the inputs are plain character vectors. RCall roots each
    // argument and evaluates the call in the base environment on R's thread.
    with_r_thread(|| unsafe {
        let call = RCall::from_cstr(c"tempfile").arg_value(pattern);
        let call = match tmpdir {
            Some(dirs) => call.arg_value(dirs),
            None => call,
        };
        call.named_value("fileext", fileext)
            .eval_base_as::<Vec<String>>()
    })
    .map_err(base_error)
}

/// Accept a file name prefix, never a path or a Windows drive or stream name.
fn scratch_builder(prefix: &str) -> Result<Builder<'_, 'static>, RError> {
    if prefix.contains(['/', '\\', ':', '\0']) || matches!(prefix, "." | "..") {
        return Err(RError::new(
            "expected a file name prefix without path components, colons or NULs",
        )
        .class("invalid_argument"));
    }
    let mut builder = Builder::new();
    builder.prefix(prefix);
    Ok(builder)
}

/// Create and open a uniquely named file under the current R session temporary directory.
///
/// Call on R's main thread with a prefix such as `"fit-"`. Invalid prefixes,
/// lookup failures and creation errors are returned without trying another
/// directory. Keep the owner alive while using its path.
///
/// # Panics
/// Panics if called outside R's main thread with a valid prefix.
pub fn scratch_file(prefix: &str) -> Result<NamedTempFile, RError> {
    Ok(scratch_builder(prefix)?.tempfile_in(r_tempdir(false)?)?)
}

/// Create a uniquely named directory under the current R session temporary directory.
///
/// Call on R's main thread with a prefix such as `"fit-"`. As for
/// [`scratch_file`], invalid prefixes, lookup failures and creation errors
/// are returned directly. On Unix the requested mode is 0700. Closing the
/// owner removes the directory and its contents.
///
/// # Panics
/// Panics if called outside R's main thread with a valid prefix.
pub fn scratch_dir(prefix: &str) -> Result<TempDir, RError> {
    let builder = scratch_builder(prefix)?;
    #[cfg(unix)]
    let builder = {
        use std::{fs::Permissions, os::unix::fs::PermissionsExt};
        let mut builder = builder;
        builder.permissions(Permissions::from_mode(0o700));
        builder
    };
    Ok(builder.tempdir_in(r_tempdir(false)?)?)
}
