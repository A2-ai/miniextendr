//! Retain a single immutable R string, not its parent vector.
use std::{borrow::Cow, fmt, ops::Deref};

use super::{PoolRoot, call_r_callback};
use crate::from_r::{is_null_or_plain_na, scalar_charsxp, try_charsxp_to_cow};
use crate::{IntoR, OwnedProtect, SEXP, SEXPTYPE, SexpError, SexpExt, SexpNaError, TryFromSexp};

/// One non-missing R character element, independently rooted on R's thread.
///
/// Use `RVector<RString>` to inspect text and reuse unchanged elements, or
/// `RVector<Option<RString>>` to keep missing values. Dereferencing borrows
/// UTF-8 text. Only a required encoding translation owns Rust text; returning
/// either kind preserves the original R string and its encoding mark. Use
/// `String` instead to move the text off R's thread.
///
/// ```no_run
/// # use miniextendr_api::{RString, RVector, SexpError};
/// fn trim(x: &mut RVector<RString>) -> Result<(), SexpError> {
///     x.try_update(|s| {
///         let trimmed = s.trim();
///         if trimmed.len() == s.len() { Ok(s) } else { RString::new(trimmed) }
///     })
/// }
/// ```
///
/// ```compile_fail,E0277
/// fn assert_send<T: Send>() {}
/// assert_send::<miniextendr_api::RString>();
/// ```
///
/// ```compile_fail,E0515
/// fn escape(s: miniextendr_api::RString) -> &'static str { &s }
/// ```
pub struct RString {
    // The decoder's internal lifetime is erased. A borrowed view points only
    // into the immutable CHARSXP kept alive by `root`, never a translation
    // buffer. Expose text only through a borrow of self, never the Cow.
    text: Cow<'static, str>,
    root: PoolRoot,
}

impl RString {
    /// Intern UTF-8 text in R. Embedded NULs and oversized strings are errors.
    pub fn new(text: impl AsRef<str>) -> Result<Self, SexpError> {
        let text = text.as_ref();
        crate::with_r_thread(|| unsafe {
            call_r_callback(|| Self::intern(text).and_then(|ch| Self::retain(ch)))?
        })
    }

    // The caller must install or root the result before the next allocation.
    pub(super) fn intern(text: &str) -> Result<SEXP, SexpError> {
        if text.as_bytes().contains(&0) {
            return Err("embedded NUL in string".into());
        }
        if i32::try_from(text.len()).is_err() {
            return Err("string exceeds i32::MAX bytes".into());
        }
        Ok(SEXP::charsxp(text))
    }

    // SAFETY: ch is a live CHARSXP on R's thread, inside an R exit boundary.
    pub(super) unsafe fn retain(ch: SEXP) -> Result<Self, SexpError> {
        if ch.is_na_string() {
            return Err(SexpNaError {
                sexp_type: SEXPTYPE::STRSXP,
            }
            .into());
        }
        // An ALTSTRING provider need not retain its Elt across translation.
        let _child = unsafe { OwnedProtect::new(ch) };
        let text = unsafe { try_charsxp_to_cow(ch)? };
        let root = unsafe { PoolRoot::new(ch) };
        Ok(Self { text, root })
    }

    /// The original CHARSXP, rooted for the lifetime of this handle. This
    /// is an element, not a length-one character vector; use `IntoR` for that.
    pub fn as_charsxp(&self) -> SEXP {
        self.root.get()
    }
}

impl Clone for RString {
    fn clone(&self) -> Self {
        // SAFETY: the source root is live and confined to R's thread.
        let root = unsafe { PoolRoot::new(self.as_charsxp()) };
        Self {
            text: self.text.clone(),
            root,
        }
    }
}

impl Deref for RString {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

impl AsRef<str> for RString {
    fn as_ref(&self) -> &str {
        self
    }
}

impl fmt::Debug for RString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&**self, f)
    }
}

impl fmt::Display for RString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self)
    }
}

impl PartialEq for RString {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}
impl Eq for RString {}

impl TryFromSexp for RString {
    type Error = SexpError;
    const CHARACTER_ONLY: bool = true;
    crate::owned_sexp!();
    fn try_from_sexp(x: SEXP) -> Result<Self, Self::Error> {
        crate::with_r_thread(|| unsafe { call_r_callback(|| Self::retain(scalar_charsxp(x)?))? })
    }
}

impl TryFromSexp for Option<RString> {
    type Error = SexpError;
    const CHARACTER_ONLY: bool = true;
    crate::owned_sexp!();
    fn try_from_sexp(x: SEXP) -> Result<Self, Self::Error> {
        crate::with_r_thread(|| unsafe {
            call_r_callback(|| {
                if is_null_or_plain_na(x) {
                    return Ok(None);
                }
                let ch = scalar_charsxp(x)?;
                if ch.is_na_string() {
                    Ok(None)
                } else {
                    RString::retain(ch).map(Some)
                }
            })?
        })
    }
}

impl IntoR for RString {
    type Error = crate::expression::REvalError;
    const OUTLIVES_CALL: bool = true;
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Some(self).try_into_sexp()
    }
}

impl IntoR for Option<RString> {
    type Error = crate::expression::REvalError;
    const OUTLIVES_CALL: bool = true;
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        crate::with_r_thread(|| {
            let ch = self
                .as_ref()
                .map_or_else(SEXP::na_string, RString::as_charsxp);
            // Keep the child alive until the new scalar is rooted and the
            // scalar alive until the R callback boundary has returned.
            let scalar = unsafe { call_r_callback(|| PoolRoot::new(SEXP::scalar_string(ch)))? };
            Ok(scalar.get())
        })
    }
}
