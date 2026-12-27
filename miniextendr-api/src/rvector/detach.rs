//! Ordinary copies of lazy vectors, which release what those read from.
use super::{RObject, RVector, copy_range};
use crate::unwind_protect::call_r_callback;
use crate::{RLogical, Rcomplex, SEXP, SEXPTYPE, SexpError, SexpExt, sys};

/// `x` without ALTREP storage: itself when it has none, else an ordinary copy
/// with the same attributes. Covers the elements of a list, and the names, row
/// names and dimension labels, which can be views of their own.
///
/// SAFETY: R's thread; `x` is rooted.
pub(crate) unsafe fn detached(x: SEXP) -> Result<RObject, SexpError> {
    let kind = x.type_of();
    let mut out = RObject::root(x);
    if !x.is_vector() {
        return Ok(out);
    }
    let len = x.len();
    macro_rules! native {
        ($t:ty) => {
            RObject::from(unsafe {
                RVector::<$t>::init_native(len, |dst| copy_range(x, 0, dst, len))?
            })
        };
    }
    let is_list = matches!(kind, SEXPTYPE::VECSXP | SEXPTYPE::EXPRSXP);
    if x.is_altrep() {
        out = match kind {
            SEXPTYPE::INTSXP => native!(i32),
            SEXPTYPE::REALSXP => native!(f64),
            SEXPTYPE::LGLSXP => native!(RLogical),
            SEXPTYPE::RAWSXP => native!(u8),
            SEXPTYPE::CPLXSXP => native!(Rcomplex),
            SEXPTYPE::STRSXP | SEXPTYPE::VECSXP | SEXPTYPE::EXPRSXP => unsafe { fresh(x, kind)? },
            _ => return Ok(out),
        };
        if kind == SEXPTYPE::STRSXP {
            let to = out.as_sexp();
            // SAFETY: both vectors are rooted, and each element goes in at once.
            unsafe {
                call_r_callback(|| {
                    for i in 0..x.xlength() {
                        to.set_string_elt(i, x.string_elt(i));
                    }
                })?
            };
        }
    }
    if is_list {
        for i in 0..x.xlength() {
            // An ALTREP list can make a new element on each read.
            let from = RObject::root(unsafe { call_r_callback(|| x.vector_elt(i))? });
            let child = unsafe { detached(from.as_sexp())? };
            if out.as_sexp() == x {
                if child.as_sexp() == from.as_sexp() {
                    continue;
                }
                // The first element that changes: the rest is shared so far.
                out = RObject::root(unsafe { call_r_callback(|| sys::Rf_shallow_duplicate(x))? });
            }
            out.as_sexp().set_vector_elt(i, child.as_sexp());
        }
    }
    if !x.has_attributes() {
        return Ok(out);
    }
    if out.as_sexp() != x {
        let to = out.as_sexp();
        unsafe { call_r_callback(|| sys::SHALLOW_DUPLICATE_ATTRIB(to, x))? };
    }
    // The labels that can be as long as the vector itself.
    for name in [c"names", c"dimnames", c"row.names"] {
        let symbol = unsafe { sys::Rf_install(name.as_ptr()) };
        let labels = RObject::root(unsafe { call_r_callback(|| x.get_attr(symbol))? });
        // Compact integer row names stay compact.
        if !matches!(labels.sexptype(), SEXPTYPE::STRSXP | SEXPTYPE::VECSXP) {
            continue;
        }
        let plain = unsafe { detached(labels.as_sexp())? };
        if plain.as_sexp() == labels.as_sexp() {
            continue;
        }
        if out.as_sexp() == x {
            out = RObject::root(unsafe { call_r_callback(|| sys::Rf_shallow_duplicate(x))? });
        }
        let (to, plain) = (out.as_sexp(), plain.as_sexp());
        unsafe { call_r_callback(|| to.set_attr(symbol, plain))? };
    }
    Ok(out)
}

/// SAFETY: R's thread.
unsafe fn fresh(x: SEXP, kind: SEXPTYPE) -> Result<RObject, SexpError> {
    let n = x.xlength();
    Ok(RObject::root(unsafe {
        call_r_callback(|| sys::Rf_allocVector(kind, n))?
    }))
}

impl<T> RVector<T> {
    /// The same values and attributes in ordinary R storage. A lazy vector, such
    /// as a mapped or selected one, is copied, so that R can free what it reads
    /// from once nothing else uses it. An ordinary vector is returned as it is.
    ///
    /// Use [`try_copy_to_r`](RVector::try_copy_to_r) for a copy without attributes.
    pub fn detach(&self) -> Result<Self, SexpError> {
        // SAFETY: the handle roots its vector, and is on R's thread.
        let out = unsafe { detached(self.as_sexp())? };
        Ok(unsafe { Self::from_storage(out.as_sexp(), self.len) })
    }
}
