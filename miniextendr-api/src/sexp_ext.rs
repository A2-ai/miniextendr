//! `SexpExt` — the ergonomic extension trait on `SEXP` — and `PairListExt`,
//! its pairlist (call) counterpart.
//!
//! Provides safe(r) accessors and type checks. This is the actual user-facing
//! API surface most callers reach for; both are re-exported from
//! [`crate::prelude`].

use std::marker::PhantomData;

use crate::from_r::{charsxp_to_str_or_panic, try_charsxp_to_str};
use crate::sexp_types::{R_xlen_t, RNativeType, Rboolean, Rcomplex, SEXPTYPE};
use crate::{IsNA, SEXP};
// Pull in everything raw from sys. Type re-exports (SEXP, SEXPTYPE, etc.)
// that `sys` itself promotes are identical items, so glob import is safe;
// we still bring SEXP/SEXPTYPE in via crate root above so the file reads
// naturally.
use crate::sys::{
    ALTREP, CAR, CAR_unchecked, CDR, CDR_unchecked, COMPLEX_ELT, DATAPTR_RO, DATAPTR_RO_unchecked,
    IDENT_USE_CLOENV, INTEGER_ELT, LOGICAL_ELT, PRINTNAME, R_CHAR, R_CHAR_unchecked, R_ClassSymbol,
    R_DimNamesSymbol, R_DimSymbol, R_LevelsSymbol, R_NaString, R_NamesSymbol, R_RowNamesSymbol,
    R_compute_identical, RAW_ELT, REAL_ELT, Rf_asChar, Rf_asInteger, Rf_asLogical, Rf_asReal,
    Rf_classgets, Rf_coerceVector, Rf_cons, Rf_cons_unchecked, Rf_copyMostAttrib,
    Rf_copyMostAttrib_unchecked, Rf_duplicate, Rf_getAttrib, Rf_getAttrib_unchecked, Rf_inherits,
    Rf_isArray, Rf_isFactor, Rf_isFunction, Rf_isList, Rf_isMatrix, Rf_isObject, Rf_isS4, Rf_lcons,
    Rf_setAttrib, Rf_setAttrib_unchecked, Rf_shallow_duplicate, Rf_xlength, Rf_xlength_unchecked,
    Rf_xlengthgets, SET_COMPLEX_ELT, SET_INTEGER_ELT, SET_LOGICAL_ELT, SET_RAW_ELT, SET_REAL_ELT,
    SET_STRING_ELT, SET_STRING_ELT_unchecked, SET_TAG, SET_TAG_unchecked, SET_VECTOR_ELT,
    SET_VECTOR_ELT_unchecked, SETCAR, SETCAR_unchecked, SETCDR, SETCDR_unchecked, STRING_ELT,
    STRING_ELT_unchecked, TAG, TYPEOF, VECTOR_ELT, VECTOR_ELT_unchecked,
};

/// Extension trait for SEXP providing safe(r) accessors and type checking.
///
/// This trait provides idiomatic Rust methods for working with SEXPs,
/// equivalent to R's inline macros and type checking functions.
pub trait SexpExt {
    /// Get the type of this SEXP.
    ///
    /// Equivalent to `TYPEOF(x)` macro.
    ///
    /// # Safety
    ///
    /// The SEXP must be valid (not null and not freed).
    #[must_use]
    fn type_of(&self) -> SEXPTYPE;

    /// Get the length of this SEXP as `usize`.
    ///
    /// # Safety
    ///
    /// The SEXP must be valid.
    #[must_use]
    fn len(&self) -> usize;

    /// Get the length as `R_xlen_t`.
    ///
    /// # Safety
    ///
    /// The SEXP must be valid.
    #[must_use]
    fn xlength(&self) -> R_xlen_t;

    /// Get the length as `R_xlen_t` without thread checks.
    ///
    /// # Safety
    ///
    /// Must be called from R's main thread. No debug assertions.
    #[must_use]
    unsafe fn xlength_unchecked(&self) -> R_xlen_t;

    /// Get the length without thread checks.
    ///
    /// # Safety
    ///
    /// Must be called from R's main thread. No debug assertions.
    #[must_use]
    unsafe fn len_unchecked(&self) -> usize;

    /// Get a slice view of this SEXP's data.
    ///
    /// # Safety
    ///
    /// - The SEXP must be valid and of the correct type for `T`
    /// - The SEXP must be protected from R's garbage collector for the entire
    ///   duration the returned slice is used. This typically means the SEXP must
    ///   be either:
    ///   - An argument to a `.Call` function (protected by R's calling convention)
    ///   - Explicitly protected via `PROTECT`/`UNPROTECT` or `R_PreserveObject`
    ///   - Part of a protected container (e.g., element of a protected list)
    /// - The returned slice has `'static` lifetime for API convenience, but this
    ///   is a lie - the actual lifetime is tied to the SEXP's protection status.
    ///   Holding the slice after the SEXP is unprotected is undefined behavior.
    unsafe fn as_slice<T: RNativeType>(&self) -> &'static [T];

    /// Get a slice view without thread checks.
    ///
    /// # Safety
    ///
    /// - All safety requirements of [`as_slice`](Self::as_slice) apply
    /// - Additionally, must be called from R's main thread (no debug assertions)
    unsafe fn as_slice_unchecked<T: RNativeType>(&self) -> &'static [T];

    /// Get a mutable slice view of this SEXP's data.
    ///
    /// # Safety
    ///
    /// - All safety requirements of [`as_slice`](Self::as_slice) apply.
    /// - The caller must ensure **exclusive access**: no other `&[T]` or `&mut [T]`
    ///   slices derived from this SEXP may exist simultaneously. Multiple calls to
    ///   `as_mut_slice` on the same SEXP without dropping the previous slice is UB.
    /// - The SEXP must not be shared (ALTREP or NAMED > 0 objects may alias).
    /// - Every element must be initialized. `Rf_allocVector` leaves a numeric
    ///   payload uninitialized; write a fresh vector through
    ///   `MaybeUninit<T>` slots (or raw pointer writes) instead.
    unsafe fn as_mut_slice<T: RNativeType>(&self) -> &'static mut [T];

    // Type checking methods (equivalent to R's type check macros)

    /// Check if this SEXP is an integer vector (INTSXP).
    #[must_use]
    fn is_integer(&self) -> bool;

    /// Check if this SEXP is a real/numeric vector (REALSXP).
    #[must_use]
    fn is_real(&self) -> bool;

    /// Check if this SEXP is a logical vector (LGLSXP).
    #[must_use]
    fn is_logical(&self) -> bool;

    /// Check if this SEXP is a character/string vector (STRSXP).
    #[must_use]
    fn is_character(&self) -> bool;

    /// Check if this SEXP is a raw vector (RAWSXP).
    #[must_use]
    fn is_raw(&self) -> bool;

    /// Check if this SEXP is a complex vector (CPLXSXP).
    #[must_use]
    fn is_complex(&self) -> bool;

    /// Check if this SEXP is a list/generic vector (VECSXP).
    #[must_use]
    fn is_list(&self) -> bool;

    /// Check if this SEXP is an external pointer (EXTPTRSXP).
    #[must_use]
    fn is_external_ptr(&self) -> bool;

    /// Check if this SEXP is an environment (ENVSXP).
    #[must_use]
    fn is_environment(&self) -> bool;

    /// Check if this SEXP is a symbol (SYMSXP).
    #[must_use]
    fn is_symbol(&self) -> bool;

    /// Check if this SEXP is a language object (LANGSXP).
    #[must_use]
    fn is_language(&self) -> bool;

    /// Check if this SEXP is an ALTREP object.
    ///
    /// Equivalent to R's `ALTREP(x)` macro.
    #[must_use]
    fn is_altrep(&self) -> bool;

    /// Check if this `SEXP` contains any elements.
    #[must_use]
    fn is_empty(&self) -> bool;

    /// Check if this SEXP is a factor.
    ///
    /// Equivalent to R's `Rf_isFactor(x)`.
    #[must_use]
    fn is_factor(&self) -> bool;

    /// Check if this SEXP is a pairlist (LISTSXP or NILSXP).
    ///
    /// Equivalent to R's `Rf_isList(x)`.
    #[must_use]
    fn is_pair_list(&self) -> bool;

    /// Check if this SEXP is a matrix.
    ///
    /// Equivalent to R's `Rf_isMatrix(x)`.
    #[must_use]
    fn is_matrix(&self) -> bool;

    /// Check if this SEXP is an array.
    ///
    /// Equivalent to R's `Rf_isArray(x)`.
    #[must_use]
    fn is_array(&self) -> bool;

    /// Check if this SEXP is a function (closure, builtin, or special).
    ///
    /// Equivalent to R's `Rf_isFunction(x)`.
    #[must_use]
    fn is_function(&self) -> bool;

    /// Check if this SEXP is an S4 object.
    ///
    /// Equivalent to R's `Rf_isS4(x)`.
    #[must_use]
    fn is_s4(&self) -> bool;

    /// Check if this SEXP is a data.frame.
    ///
    /// Equivalent to R's `Rf_isDataFrame(x)`.
    #[must_use]
    fn is_data_frame(&self) -> bool;

    /// Check if this SEXP is a numeric type (integer, logical, or real, excluding factors).
    ///
    /// Equivalent to R's `Rf_isNumeric(x)`.
    #[must_use]
    fn is_numeric(&self) -> bool;

    /// Check if this SEXP is a number type (numeric or complex).
    ///
    /// Equivalent to R's `Rf_isNumber(x)`.
    #[must_use]
    fn is_number(&self) -> bool;

    /// Check if this SEXP is an atomic vector.
    ///
    /// Returns true for logical, integer, real, complex, character, and raw vectors.
    #[must_use]
    fn is_vector_atomic(&self) -> bool;

    /// Check if this SEXP is a vector list (VECSXP or EXPRSXP).
    #[must_use]
    fn is_vector_list(&self) -> bool;

    /// Check if this SEXP is a vector (atomic vector or list).
    #[must_use]
    fn is_vector(&self) -> bool;

    /// Check if this SEXP is an R "object" (has a class attribute).
    #[must_use]
    fn is_object(&self) -> bool;

    // region: Coercion and scalar extraction

    /// Coerce this SEXP to the given type, returning a new SEXP.
    ///
    /// The result is guaranteed to have the requested SEXPTYPE.
    /// Equivalent to R's `Rf_coerceVector(x, target)`.
    #[must_use]
    fn coerce(&self, target: SEXPTYPE) -> SEXP;

    /// Extract a scalar logical value.
    ///
    /// Returns `None` for `NA`. Coerces non-logical inputs.
    /// Equivalent to R's `Rf_asLogical(x)`.
    #[must_use]
    fn as_logical(&self) -> Option<bool>;

    /// Extract a scalar integer value.
    ///
    /// Returns `None` for `NA_integer_`. Coerces non-integer inputs.
    /// Equivalent to R's `Rf_asInteger(x)`.
    #[must_use]
    fn as_integer(&self) -> Option<i32>;

    /// Extract a scalar real value.
    ///
    /// Returns `None` for `NA_real_` (NaN). Coerces non-real inputs.
    /// Equivalent to R's `Rf_asReal(x)`.
    #[must_use]
    fn as_real(&self) -> Option<f64>;

    /// Extract a scalar CHARSXP from this SEXP.
    ///
    /// The result is guaranteed to be a CHARSXP.
    /// Equivalent to R's `Rf_asChar(x)`.
    #[must_use]
    fn as_char(&self) -> SEXP;

    // endregion

    // region: Attribute access

    /// Get an attribute by symbol.
    #[must_use]
    fn get_attr(&self, name: SEXP) -> SEXP;

    /// Get an attribute by symbol, returning `None` for `R_NilValue`.
    #[must_use]
    fn get_attr_opt(&self, name: SEXP) -> Option<SEXP> {
        let attr = self.get_attr(name);
        if attr.is_nil() { None } else { Some(attr) }
    }

    /// Set an attribute by symbol.
    fn set_attr(&self, name: SEXP, val: SEXP);

    /// Get the `names` attribute.
    #[must_use]
    fn get_names(&self) -> SEXP;

    /// Set names in place. `NULL` removes names, including the labels of
    /// a one-dimensional array, without changing its shape.
    fn set_names(&self, names: SEXP);

    /// Get the `class` attribute.
    #[must_use]
    fn get_class(&self) -> SEXP;

    /// Set the `class` attribute.
    fn set_class(&self, class: SEXP);

    /// Get the `dim` attribute.
    #[must_use]
    fn get_dim(&self) -> SEXP;

    /// Set the `dim` attribute. `NULL` removes both dimensions and axis labels.
    fn set_dim(&self, dim: SEXP);

    /// Get the `dimnames` attribute.
    #[must_use]
    fn get_dimnames(&self) -> SEXP;

    /// Set the `dimnames` attribute. `NULL` removes labels but keeps the shape.
    fn set_dimnames(&self, dimnames: SEXP);

    /// Get the `levels` attribute (factors).
    #[must_use]
    fn get_levels(&self) -> SEXP;

    /// Set the `levels` attribute (factors).
    fn set_levels(&self, levels: SEXP);

    /// Get the `row.names` attribute.
    #[must_use]
    fn get_row_names(&self) -> SEXP;

    /// Set the `row.names` attribute.
    fn set_row_names(&self, row_names: SEXP);

    /// Copy every attribute of `from` except `names`, `dim` and `dimnames` onto
    /// this object, as R's `Rf_copyMostAttrib(from, self)` does.
    ///
    /// The rule is R's, used where a result built from a vector should keep
    /// its class but not its shape (subsetting, `rbind` of typed parts):
    ///
    /// - `class`, `levels`, `tzone`, `units` and every other attribute are
    ///   copied. A copied attribute replaces one of the same name on `self`;
    ///   the rest of `self`'s attributes, its `names` included, stay.
    /// - The values are shared, not duplicated: `self` and `from` point at the
    ///   same attribute objects.
    /// - When `from` is an object (it has a `class` attribute), `self` is
    ///   marked as one. An object bit `self` already has stays set.
    /// - `self`'s S4 bit is set to `from`'s.
    ///
    /// The attributes are not checked against `self`'s type: copying
    /// `factor`'s class and levels onto a double vector gives an object R
    /// considers malformed. R raises its error when `self` is `NULL`.
    fn copy_most_attrib(&self, from: SEXP);

    /// Check if this SEXP inherits from a class.
    ///
    /// Equivalent to R's `inherits(x, "class_name")`.
    #[must_use]
    fn inherits_class(&self, class: &std::ffi::CStr) -> bool;

    /// Check whether this SEXP carries any attributes.
    ///
    /// Same answer as `!is.null(attributes(x))` in R. For a pairlist
    /// (`LISTSXP`), tag names count, because `attributes()` reports them as a
    /// `names` attribute: `pairlist(a = 1)` has attributes, `pairlist(1)`
    /// does not. A `CHARSXP` (an element of a character vector) has none:
    /// R uses its attribute slot for the global string cache, and
    /// `identical()` skips it too.
    ///
    /// On R 4.5 and newer, this checks the attribute slot directly and asks
    /// for the names of a pairlist with an empty slot. On R 4.4 it evaluates
    /// `attributes(quote(x))` in the base environment.
    ///
    /// To reproduce R's `identical(x, y)`, which compares attributes as well
    /// as values, use [`is_identical`](Self::is_identical).
    ///
    /// ```ignore
    /// // attributes(c(a = 1)) is list(names = "a")
    /// assert!(named_vector.has_attributes());
    /// assert!(!SEXP::scalar_logical(false).has_attributes());
    /// ```
    #[must_use]
    fn has_attributes(&self) -> bool;

    // endregion

    // region: String element access

    /// Get the i-th CHARSXP element from a STRSXP.
    ///
    /// Equivalent to R's `STRING_ELT(x, i)`.
    #[must_use]
    fn string_elt(&self, i: isize) -> SEXP;

    /// Get the i-th string element as `Option<&str>`.
    ///
    /// Returns `None` for `NA_character_`. The element is read with its own
    /// encoding: a UTF-8 or ASCII string, or a native one in a UTF-8 session,
    /// borrows from R's internal string cache (CHARSXP global pool) and is
    /// valid as long as the parent STRSXP is protected from GC. A Latin-1
    /// string, or a native non-ASCII one in a session whose locale isn't
    /// UTF-8, is translated with `Rf_translateCharUTF8`, whose buffer lives on
    /// R's memory stack until the enclosing `.Call` returns; the translation
    /// allocates, so it can run the GC. The lifetime is tied to `&self` by the borrow checker, but the true
    /// validity depends on GC protection — do not hold the `&str` across
    /// allocation boundaries without ensuring the SEXP remains protected.
    ///
    /// # Panics
    ///
    /// On an element marked as bytes, or one that is not valid UTF-8: it is
    /// not text. A conversion that returns a `Result` refuses it instead
    /// (`Vec<String>`, `Vec<Option<String>>`).
    #[must_use]
    fn string_elt_str(&self, i: isize) -> Option<&str>;

    /// Set the i-th CHARSXP element of a STRSXP.
    ///
    /// Equivalent to R's `SET_STRING_ELT(x, i, v)`.
    fn set_string_elt(&self, i: isize, charsxp: SEXP);

    /// Check if this CHARSXP is `NA_character_`.
    #[must_use]
    fn is_na_string(&self) -> bool;

    // endregion

    // region: List element access

    /// Get the i-th element of a VECSXP (generic vector / list).
    ///
    /// Equivalent to R's `VECTOR_ELT(x, i)`.
    #[must_use]
    fn vector_elt(&self, i: isize) -> SEXP;

    /// Set the i-th element of a VECSXP.
    ///
    /// Equivalent to R's `SET_VECTOR_ELT(x, i, v)`.
    fn set_vector_elt(&self, i: isize, val: SEXP);

    // endregion

    // region: Typed single-element access

    /// Get the i-th integer element.
    #[must_use]
    fn integer_elt(&self, i: isize) -> i32;
    /// Get the i-th real element.
    #[must_use]
    fn real_elt(&self, i: isize) -> f64;
    /// Get the i-th logical element (raw i32: 0/1/NA_LOGICAL).
    #[must_use]
    fn logical_elt(&self, i: isize) -> i32;
    /// Get the i-th complex element.
    #[must_use]
    fn complex_elt(&self, i: isize) -> Rcomplex;
    /// Get the i-th raw element.
    #[must_use]
    fn raw_elt(&self, i: isize) -> u8;

    /// Set the i-th integer element.
    fn set_integer_elt(&self, i: isize, v: i32);
    /// Set the i-th real element.
    fn set_real_elt(&self, i: isize, v: f64);
    /// Set the i-th logical element (raw i32: 0/1/NA_LOGICAL).
    fn set_logical_elt(&self, i: isize, v: i32);
    /// Set the i-th complex element.
    fn set_complex_elt(&self, i: isize, v: Rcomplex);
    /// Set the i-th raw element.
    fn set_raw_elt(&self, i: isize, v: u8);

    // endregion

    // region: Symbol and CHARSXP access

    /// Get the print name (CHARSXP) of a symbol (SYMSXP).
    ///
    /// # Safety
    ///
    /// The SEXP must be a valid SYMSXP.
    #[must_use]
    fn printname(&self) -> SEXP;

    /// Get the C string pointer from a CHARSXP.
    ///
    /// The returned pointer is valid as long as the CHARSXP is protected.
    ///
    /// # Safety
    ///
    /// The SEXP must be a valid CHARSXP.
    #[must_use]
    fn r_char(&self) -> *const ::std::os::raw::c_char;

    /// Get a `&str` from a CHARSXP. Returns `None` for `NA_character_`.
    ///
    /// Read with the string's own encoding, as
    /// [`string_elt_str`](Self::string_elt_str) reads an element: a Latin-1
    /// string, or a native non-ASCII one in a session whose locale isn't
    /// UTF-8, is translated (into R's memory stack, until the enclosing
    /// `.Call` returns).
    ///
    /// # Panics
    ///
    /// On a string marked as bytes, or one that is not valid UTF-8.
    #[must_use]
    fn r_char_str(&self) -> Option<&str>;

    // endregion

    // region: Vector resizing

    /// Resize a vector to a new length, returning a (possibly new) SEXP.
    ///
    /// If the new length is shorter, elements are truncated.
    /// If longer, new elements are filled with NA/NULL.
    /// Equivalent to R's `Rf_xlengthgets(x, newlen)`.
    #[must_use]
    fn resize(&self, newlen: R_xlen_t) -> SEXP;

    // endregion

    // region: Duplication

    /// Deep-copy this SEXP. Equivalent to R's `Rf_duplicate(x)`.
    #[must_use]
    fn duplicate(&self) -> SEXP;

    /// Shallow-copy this SEXP. Equivalent to R's `Rf_shallow_duplicate(x)`.
    #[must_use]
    fn shallow_duplicate(&self) -> SEXP;

    // endregion

    // region: Comparison

    /// Check whether this SEXP is identical to `other` under the defaults of
    /// R's `identical(x, y)`.
    ///
    /// Calls `R_compute_identical(x, y, IDENT_USE_CLOENV)`. Flag 16 is what
    /// `identical()` passes with its default arguments: `num.eq`,
    /// `single.NA`, `attrib.as.set`, `ignore.bytecode` and `ignore.srcref`
    /// are `TRUE`, and `ignore.environment` and `extptr.as.ref` are `FALSE`.
    /// Attributes take part in the comparison, so `structure(FALSE, foo = 1)`
    /// is not identical to `FALSE`.
    ///
    /// The `==` operator on `SEXP` compares pointers, not values.
    ///
    /// ```ignore
    /// // R's identical(x, FALSE)
    /// let is_false = x.is_identical(SEXP::scalar_logical(false));
    /// ```
    #[must_use]
    fn is_identical(&self, other: SEXP) -> bool;

    // endregion

    // region: Unchecked variants (bypass thread-check, for perf-critical paths)

    /// Get the i-th CHARSXP from a STRSXP. No thread check.
    ///
    /// # Safety
    /// Must be called from R's main thread.
    #[must_use]
    unsafe fn string_elt_unchecked(&self, i: isize) -> SEXP;
    /// Set the i-th CHARSXP of a STRSXP. No thread check.
    ///
    /// # Safety
    /// Must be called from R's main thread.
    unsafe fn set_string_elt_unchecked(&self, i: isize, charsxp: SEXP);
    /// Get the i-th element of a VECSXP. No thread check.
    ///
    /// # Safety
    /// Must be called from R's main thread.
    #[must_use]
    unsafe fn vector_elt_unchecked(&self, i: isize) -> SEXP;
    /// Set the i-th element of a VECSXP. No thread check.
    ///
    /// # Safety
    /// Must be called from R's main thread.
    unsafe fn set_vector_elt_unchecked(&self, i: isize, val: SEXP);
    /// Get an attribute by symbol. No thread check.
    ///
    /// # Safety
    /// Must be called from R's main thread.
    #[must_use]
    unsafe fn get_attr_unchecked(&self, name: SEXP) -> SEXP;
    /// Set an attribute by symbol. No thread check.
    ///
    /// # Safety
    /// Must be called from R's main thread.
    unsafe fn set_attr_unchecked(&self, name: SEXP, val: SEXP);
    /// Copy every attribute of `from` except `names`, `dim` and `dimnames`
    /// onto this object, as [`copy_most_attrib`](Self::copy_most_attrib). No
    /// thread check.
    ///
    /// # Safety
    /// Must be called from R's main thread.
    unsafe fn copy_most_attrib_unchecked(&self, from: SEXP);

    /// Get C string pointer from a CHARSXP. No thread check.
    ///
    /// # Safety
    /// Must be called from R's main thread. The SEXP must be a valid CHARSXP.
    #[must_use]
    unsafe fn r_char_unchecked(&self) -> *const ::std::os::raw::c_char;

    // endregion
}

/// Root all setter inputs before the callback boundary can allocate. Each
/// operation calls exactly one R setter and owns nothing across its R exit.
#[inline]
fn set_attribute<const N: usize>(inputs: [SEXP; N], set: impl FnOnce([SEXP; N]) -> SEXP + Copy) {
    // SAFETY: OwnedProtect checks R's thread. The roots stay outside the
    // callback, and the in-place setters discard their return values.
    let _roots = inputs.map(|value| unsafe { crate::OwnedProtect::new(value) });
    unsafe {
        crate::unwind_protect::call_r_callback(|| {
            set(inputs);
        })
    }
    .unwrap_or_else(|err| panic!("R attribute assignment failed: {err}"));
}

impl SexpExt for SEXP {
    #[inline]
    fn type_of(&self) -> SEXPTYPE {
        unsafe { TYPEOF(*self) }
    }

    #[inline]
    fn len(&self) -> usize {
        unsafe { Rf_xlength(*self) as usize }
    }

    #[inline]
    fn xlength(&self) -> R_xlen_t {
        unsafe { Rf_xlength(*self) }
    }

    #[inline]
    unsafe fn xlength_unchecked(&self) -> R_xlen_t {
        unsafe { Rf_xlength_unchecked(*self) }
    }

    #[inline]
    unsafe fn len_unchecked(&self) -> usize {
        unsafe { Rf_xlength_unchecked(*self) as usize }
    }

    #[inline]
    unsafe fn as_slice<T: RNativeType>(&self) -> &'static [T] {
        debug_assert!(
            self.type_of() == T::SEXP_TYPE,
            "SEXP type mismatch: expected {:?}, got {:?}",
            T::SEXP_TYPE,
            self.type_of()
        );
        unsafe { crate::from_r::r_slice(DATAPTR_RO(*self).cast(), self.len()) }
    }

    #[inline]
    unsafe fn as_mut_slice<T: RNativeType>(&self) -> &'static mut [T] {
        debug_assert!(
            self.type_of() == T::SEXP_TYPE,
            "SEXP type mismatch: expected {:?}, got {:?}",
            T::SEXP_TYPE,
            self.type_of()
        );
        unsafe { crate::from_r::r_slice_mut(T::dataptr_mut(*self), self.len()) }
    }

    #[inline]
    unsafe fn as_slice_unchecked<T: RNativeType>(&self) -> &'static [T] {
        debug_assert!(
            self.type_of() == T::SEXP_TYPE,
            "SEXP type mismatch: expected {:?}, got {:?}",
            T::SEXP_TYPE,
            self.type_of()
        );
        unsafe { crate::from_r::r_slice(DATAPTR_RO_unchecked(*self).cast(), self.len_unchecked()) }
    }

    // Type checking methods

    #[inline]
    fn is_integer(&self) -> bool {
        self.type_of() == SEXPTYPE::INTSXP
    }

    #[inline]
    fn is_real(&self) -> bool {
        self.type_of() == SEXPTYPE::REALSXP
    }

    #[inline]
    fn is_logical(&self) -> bool {
        self.type_of() == SEXPTYPE::LGLSXP
    }

    #[inline]
    fn is_character(&self) -> bool {
        self.type_of() == SEXPTYPE::STRSXP
    }

    #[inline]
    fn is_raw(&self) -> bool {
        self.type_of() == SEXPTYPE::RAWSXP
    }

    #[inline]
    fn is_complex(&self) -> bool {
        self.type_of() == SEXPTYPE::CPLXSXP
    }

    #[inline]
    fn is_list(&self) -> bool {
        self.type_of() == SEXPTYPE::VECSXP
    }

    #[inline]
    fn is_external_ptr(&self) -> bool {
        self.type_of() == SEXPTYPE::EXTPTRSXP
    }

    #[inline]
    fn is_environment(&self) -> bool {
        self.type_of() == SEXPTYPE::ENVSXP
    }

    #[inline]
    fn is_symbol(&self) -> bool {
        self.type_of() == SEXPTYPE::SYMSXP
    }

    #[inline]
    fn is_language(&self) -> bool {
        self.type_of() == SEXPTYPE::LANGSXP
    }

    #[inline]
    fn is_altrep(&self) -> bool {
        unsafe { ALTREP(*self) != 0 }
    }

    #[inline]
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[inline]
    fn is_factor(&self) -> bool {
        unsafe { Rf_isFactor(*self) != Rboolean::FALSE }
    }

    #[inline]
    fn is_pair_list(&self) -> bool {
        unsafe { Rf_isList(*self) != Rboolean::FALSE }
    }

    #[inline]
    fn is_matrix(&self) -> bool {
        unsafe { Rf_isMatrix(*self) != Rboolean::FALSE }
    }

    #[inline]
    fn is_array(&self) -> bool {
        unsafe { Rf_isArray(*self) != Rboolean::FALSE }
    }

    #[inline]
    fn is_function(&self) -> bool {
        unsafe { Rf_isFunction(*self) != Rboolean::FALSE }
    }

    #[inline]
    fn is_s4(&self) -> bool {
        unsafe { Rf_isS4(*self) != Rboolean::FALSE }
    }

    #[inline]
    fn is_data_frame(&self) -> bool {
        self.inherits_class(c"data.frame")
    }

    #[inline]
    fn is_numeric(&self) -> bool {
        let typ = self.type_of();
        (typ == SEXPTYPE::INTSXP || typ == SEXPTYPE::LGLSXP || typ == SEXPTYPE::REALSXP)
            && !self.is_factor()
    }

    #[inline]
    fn is_number(&self) -> bool {
        self.is_numeric() || self.is_complex()
    }

    #[inline]
    fn is_vector_atomic(&self) -> bool {
        matches!(
            self.type_of(),
            SEXPTYPE::LGLSXP
                | SEXPTYPE::INTSXP
                | SEXPTYPE::REALSXP
                | SEXPTYPE::CPLXSXP
                | SEXPTYPE::STRSXP
                | SEXPTYPE::RAWSXP
        )
    }

    #[inline]
    fn is_vector_list(&self) -> bool {
        let typ = self.type_of();
        typ == SEXPTYPE::VECSXP || typ == SEXPTYPE::EXPRSXP
    }

    #[inline]
    fn is_vector(&self) -> bool {
        self.is_vector_atomic() || self.is_vector_list()
    }

    #[inline]
    fn is_object(&self) -> bool {
        unsafe { Rf_isObject(*self) != Rboolean::FALSE }
    }

    // region: Coercion and scalar extraction

    #[inline]
    fn coerce(&self, target: SEXPTYPE) -> SEXP {
        unsafe { Rf_coerceVector(*self, target) }
    }

    #[inline]
    fn as_logical(&self) -> Option<bool> {
        let v = unsafe { Rf_asLogical(*self) };
        if v.is_na() { None } else { Some(v != 0) }
    }

    #[inline]
    fn as_integer(&self) -> Option<i32> {
        let v = unsafe { Rf_asInteger(*self) };
        if v.is_na() { None } else { Some(v) }
    }

    #[inline]
    fn as_real(&self) -> Option<f64> {
        let v = unsafe { Rf_asReal(*self) };
        // `R_IsNA`: a computed NA is `None` too; any other NaN is a value.
        if v.is_na() { None } else { Some(v) }
    }

    #[inline]
    fn as_char(&self) -> SEXP {
        unsafe { Rf_asChar(*self) }
    }

    // endregion

    // region: Attribute access

    #[inline]
    fn get_attr(&self, name: SEXP) -> SEXP {
        unsafe { Rf_getAttrib(*self, name) }
    }

    #[inline]
    fn set_attr(&self, name: SEXP, val: SEXP) {
        set_attribute([*self, name, val], |[object, name, value]| unsafe {
            Rf_setAttrib(object, name, value)
        });
    }

    #[inline]
    fn get_names(&self) -> SEXP {
        unsafe { Rf_getAttrib(*self, R_NamesSymbol) }
    }

    #[inline]
    fn set_names(&self, names: SEXP) {
        set_attribute([*self, names], |[object, value]| unsafe {
            // R's do_namesgets clears the axis of a rank-one array, but
            // preserves its title when there are no labels to remove.
            if value.is_nil() && object.get_dim().len() == 1 {
                if object.get_names().is_nil() {
                    return object;
                }
                Rf_setAttrib(object, R_DimNamesSymbol, value)
            } else {
                Rf_setAttrib(object, R_NamesSymbol, value)
            }
        });
    }

    #[inline]
    fn get_class(&self) -> SEXP {
        unsafe { Rf_getAttrib(*self, R_ClassSymbol) }
    }

    #[inline]
    fn set_class(&self, class: SEXP) {
        set_attribute([*self, class], |[object, value]| unsafe {
            Rf_classgets(object, value)
        });
    }

    #[inline]
    fn get_dim(&self) -> SEXP {
        unsafe { Rf_getAttrib(*self, R_DimSymbol) }
    }

    #[inline]
    fn set_dim(&self, dim: SEXP) {
        self.set_attr(unsafe { R_DimSymbol }, dim);
    }

    #[inline]
    fn get_dimnames(&self) -> SEXP {
        unsafe { Rf_getAttrib(*self, R_DimNamesSymbol) }
    }

    #[inline]
    fn set_dimnames(&self, dimnames: SEXP) {
        self.set_attr(unsafe { R_DimNamesSymbol }, dimnames);
    }

    #[inline]
    fn get_levels(&self) -> SEXP {
        unsafe { Rf_getAttrib(*self, R_LevelsSymbol) }
    }

    #[inline]
    fn set_levels(&self, levels: SEXP) {
        self.set_attr(unsafe { R_LevelsSymbol }, levels);
    }

    #[inline]
    fn get_row_names(&self) -> SEXP {
        unsafe { Rf_getAttrib(*self, R_RowNamesSymbol) }
    }

    #[inline]
    fn set_row_names(&self, row_names: SEXP) {
        self.set_attr(unsafe { R_RowNamesSymbol }, row_names);
    }

    #[inline]
    fn copy_most_attrib(&self, from: SEXP) {
        unsafe { Rf_copyMostAttrib(from, *self) }
    }

    #[inline]
    fn inherits_class(&self, class: &std::ffi::CStr) -> bool {
        unsafe { Rf_inherits(*self, class.as_ptr()) != Rboolean::FALSE }
    }

    fn has_attributes(&self) -> bool {
        // A CHARSXP's ATTRIB slot links the string-cache hash chain;
        // `attributes()` would walk those CHARSXPs as if they were pairlist
        // nodes.
        let kind = self.type_of();
        if kind == SEXPTYPE::CHARSXP {
            return false;
        }
        #[cfg(r_4_5)]
        {
            (unsafe { crate::sys::ANY_ATTRIB(*self) != 0 })
                || (kind == SEXPTYPE::LISTSXP && !self.get_names().is_nil())
        }
        // `attributes` is a builtin, so its argument is evaluated: wrap the
        // value in `quote()` so a symbol, call or promise is passed as is.
        #[cfg(not(r_4_5))]
        unsafe {
            use crate::gc_protect::ProtectScope;
            use crate::sys::{R_BaseEnv, Rf_eval, Rf_install, Rf_lang2};

            let scope = ProtectScope::new();
            let quoted = scope.protect_raw(Rf_lang2(Rf_install(c"quote".as_ptr()), *self));
            let call = scope.protect_raw(Rf_lang2(Rf_install(c"attributes".as_ptr()), quoted));
            !Rf_eval(call, R_BaseEnv).is_nil()
        }
    }

    // endregion

    // region: String element access

    #[inline]
    fn string_elt(&self, i: isize) -> SEXP {
        unsafe { STRING_ELT(*self, i) }
    }

    #[inline]
    fn string_elt_str(&self, i: isize) -> Option<&str> {
        let charsxp = self.string_elt(i);
        if charsxp.is_na_string() {
            return None;
        }
        // SAFETY: a non-NA CHARSXP element of this STRSXP.
        let text = unsafe { try_charsxp_to_str(charsxp) }.unwrap_or_else(|e| {
            panic!(
                "cannot read element {} of a character vector as Rust text: {}",
                i + 1,
                e.r_reason(false)
            )
        });
        Some(text)
    }

    #[inline]
    fn set_string_elt(&self, i: isize, charsxp: SEXP) {
        unsafe { SET_STRING_ELT(*self, i, charsxp) }
    }

    #[inline]
    fn is_na_string(&self) -> bool {
        unsafe { std::ptr::addr_eq(self.0, R_NaString.0) }
    }

    // endregion

    // region: List element access

    #[inline]
    fn vector_elt(&self, i: isize) -> SEXP {
        unsafe { VECTOR_ELT(*self, i) }
    }

    #[inline]
    fn set_vector_elt(&self, i: isize, val: SEXP) {
        unsafe {
            SET_VECTOR_ELT(*self, i, val);
        }
    }

    // endregion

    // region: Typed single-element access

    #[inline]
    fn integer_elt(&self, i: isize) -> i32 {
        unsafe { INTEGER_ELT(*self, i) }
    }
    #[inline]
    fn real_elt(&self, i: isize) -> f64 {
        unsafe { REAL_ELT(*self, i) }
    }
    #[inline]
    fn logical_elt(&self, i: isize) -> i32 {
        unsafe { LOGICAL_ELT(*self, i) }
    }
    #[inline]
    fn complex_elt(&self, i: isize) -> Rcomplex {
        unsafe { COMPLEX_ELT(*self, i) }
    }
    #[inline]
    fn raw_elt(&self, i: isize) -> u8 {
        unsafe { RAW_ELT(*self, i) }
    }
    #[inline]
    fn set_integer_elt(&self, i: isize, v: i32) {
        unsafe { SET_INTEGER_ELT(*self, i, v) }
    }
    #[inline]
    fn set_real_elt(&self, i: isize, v: f64) {
        unsafe { SET_REAL_ELT(*self, i, v) }
    }
    #[inline]
    fn set_logical_elt(&self, i: isize, v: i32) {
        unsafe { SET_LOGICAL_ELT(*self, i, v) }
    }
    #[inline]
    fn set_complex_elt(&self, i: isize, v: Rcomplex) {
        unsafe { SET_COMPLEX_ELT(*self, i, v) }
    }
    #[inline]
    fn set_raw_elt(&self, i: isize, v: u8) {
        unsafe { SET_RAW_ELT(*self, i, v) }
    }

    // endregion

    // region: Symbol and CHARSXP access

    #[inline]
    fn printname(&self) -> SEXP {
        unsafe { PRINTNAME(*self) }
    }

    #[inline]
    fn r_char(&self) -> *const ::std::os::raw::c_char {
        unsafe { R_CHAR(*self) }
    }

    #[inline]
    fn r_char_str(&self) -> Option<&str> {
        if self.is_na_string() {
            return None;
        }
        // SAFETY: a non-NA CHARSXP (trait contract).
        Some(unsafe { charsxp_to_str_or_panic(*self) })
    }

    // endregion

    // region: Vector resizing

    #[inline]
    fn resize(&self, newlen: R_xlen_t) -> SEXP {
        unsafe { Rf_xlengthgets(*self, newlen) }
    }

    // endregion

    // region: Duplication

    #[inline]
    fn duplicate(&self) -> SEXP {
        unsafe { Rf_duplicate(*self) }
    }

    #[inline]
    fn shallow_duplicate(&self) -> SEXP {
        unsafe { Rf_shallow_duplicate(*self) }
    }

    // endregion

    // region: Comparison

    #[inline]
    fn is_identical(&self, other: SEXP) -> bool {
        unsafe { R_compute_identical(*self, other, IDENT_USE_CLOENV) != Rboolean::FALSE }
    }

    // endregion

    // region: Unchecked variants

    #[inline]
    unsafe fn string_elt_unchecked(&self, i: isize) -> SEXP {
        unsafe { STRING_ELT_unchecked(*self, i) }
    }

    #[inline]
    unsafe fn set_string_elt_unchecked(&self, i: isize, charsxp: SEXP) {
        unsafe { SET_STRING_ELT_unchecked(*self, i, charsxp) }
    }

    #[inline]
    unsafe fn vector_elt_unchecked(&self, i: isize) -> SEXP {
        unsafe { VECTOR_ELT_unchecked(*self, i) }
    }

    #[inline]
    unsafe fn set_vector_elt_unchecked(&self, i: isize, val: SEXP) {
        unsafe {
            SET_VECTOR_ELT_unchecked(*self, i, val);
        }
    }

    #[inline]
    unsafe fn get_attr_unchecked(&self, name: SEXP) -> SEXP {
        unsafe { Rf_getAttrib_unchecked(*self, name) }
    }

    #[inline]
    unsafe fn set_attr_unchecked(&self, name: SEXP, val: SEXP) {
        unsafe {
            Rf_setAttrib_unchecked(*self, name, val);
        }
    }

    #[inline]
    unsafe fn copy_most_attrib_unchecked(&self, from: SEXP) {
        unsafe { Rf_copyMostAttrib_unchecked(from, *self) }
    }

    #[inline]
    unsafe fn r_char_unchecked(&self) -> *const ::std::os::raw::c_char {
        unsafe { R_CHAR_unchecked(*self) }
    }

    // endregion
}

/// Pairlist (cons cell) operations on a `SEXP`: R's calls (`LANGSXP`) and
/// pairlists (`LISTSXP`, such as `formals(f)` or `pairlist(...)`).
///
/// Each node has three slots: CAR (the value), CDR (the next node, `NULL`
/// after the last) and TAG (the name, a symbol, or `NULL` when unnamed). A
/// call's first node holds the function, the following nodes its arguments:
///
/// ```ignore
/// use miniextendr_api::{PairListExt, SEXP};
///
/// // `call` is `c(time = TAD, dose = NA)`, rooted by the caller.
/// fn roles(call: SEXP) -> Vec<(Option<String>, SEXP)> {
///     call.args().map(|(name, value)| (name.map(str::to_owned), value)).collect()
/// }
/// ```
///
/// The values read from a node are reachable from the pairlist, so they stay
/// rooted while it does. A pairlist R handed you (a `.Call()` argument, a
/// quosure's expression) is shared: change only a node you own, such as one
/// of a `shallow_duplicate()` of the call.
pub trait PairListExt {
    /// A new pairlist node, `CONS(self, cdr)`: this SEXP as its value, `cdr`
    /// as the rest. The node is unprotected.
    fn cons(self, cdr: SEXP) -> SEXP;

    /// A new call node, `LCONS(self, cdr)`: this SEXP (the function) as its
    /// value, `cdr` (the arguments) as the rest. The node is unprotected.
    fn lcons(self, cdr: SEXP) -> SEXP;

    /// The value of this node (`CAR`). On a call, the function.
    fn car(&self) -> SEXP;

    /// The rest of the pairlist after this node (`CDR`): the next node, or
    /// `NULL` after the last. On a call, its arguments.
    fn cdr(&self) -> SEXP;

    /// The name of this node (`TAG`): a symbol, or `NULL` when it has none.
    fn tag(&self) -> SEXP;

    /// The arguments of a call, or the elements of a pairlist, as
    /// `(name, value)`. The name is `None` for an unnamed one; a repeated
    /// name is kept.
    ///
    /// | `self` | yields |
    /// |---|---|
    /// | a call, `f(a, b = 2)` | its arguments, `(None, a)` then `(Some("b"), 2)`; the function is not one of them |
    /// | a pairlist, `pairlist(a = 1, 2)` | every element, `(Some("a"), 1)` then `(None, 2)` |
    /// | `NULL` (the empty pairlist) | nothing |
    ///
    /// An empty argument, the slot of `f(a = )`, is the missing argument
    /// ([`SEXP::missing_arg()`]); a `NULL` argument does not end the walk.
    /// The names are the print names of the tags; the borrow of `self` stands
    /// for the root that keeps the pairlist alive.
    ///
    /// # Panics
    ///
    /// When `self` is not a call, a pairlist or `NULL`.
    fn args(&self) -> PairListArgs<'_>;

    /// Set the name of this node (`SET_TAG`): a symbol, or `NULL`.
    ///
    /// Only on a node you own, such as one of a `shallow_duplicate()` of the
    /// call, never on a call or pairlist R handed you: R shares them.
    fn set_tag(&self, tag: SEXP);

    /// Set the value of this node (`SETCAR`); returns `value`.
    ///
    /// Only on a node you own, such as one of a `shallow_duplicate()` of the
    /// call, never on a call or pairlist R handed you: R shares them.
    fn set_car(&self, value: SEXP) -> SEXP;

    /// Set the rest of the pairlist after this node (`SETCDR`); returns
    /// `tail`.
    ///
    /// Only on a node you own, such as one of a `shallow_duplicate()` of the
    /// call, never on a call or pairlist R handed you: R shares them.
    fn set_cdr(&self, tail: SEXP) -> SEXP;

    /// Create a cons cell (no thread check).
    /// # Safety
    /// Must be called from R's main thread.
    unsafe fn cons_unchecked(self, cdr: SEXP) -> SEXP;

    /// Get the CAR (no thread check).
    /// # Safety
    /// Must be called from R's main thread.
    unsafe fn car_unchecked(&self) -> SEXP;

    /// Get the CDR (no thread check).
    /// # Safety
    /// Must be called from R's main thread.
    unsafe fn cdr_unchecked(&self) -> SEXP;

    /// Set the TAG (no thread check).
    /// # Safety
    /// Must be called from R's main thread.
    unsafe fn set_tag_unchecked(&self, tag: SEXP);

    /// Set the CAR (no thread check).
    /// # Safety
    /// Must be called from R's main thread.
    unsafe fn set_car_unchecked(&self, value: SEXP) -> SEXP;

    /// Set the CDR (no thread check).
    /// # Safety
    /// Must be called from R's main thread.
    unsafe fn set_cdr_unchecked(&self, tail: SEXP) -> SEXP;
}

impl PairListExt for SEXP {
    #[inline]
    fn cons(self, cdr: SEXP) -> SEXP {
        unsafe { Rf_cons(self, cdr) }
    }

    #[inline]
    fn lcons(self, cdr: SEXP) -> SEXP {
        unsafe { Rf_lcons(self, cdr) }
    }

    #[inline]
    fn car(&self) -> SEXP {
        unsafe { CAR(*self) }
    }

    #[inline]
    fn cdr(&self) -> SEXP {
        unsafe { CDR(*self) }
    }

    #[inline]
    fn tag(&self) -> SEXP {
        unsafe { TAG(*self) }
    }

    fn args(&self) -> PairListArgs<'_> {
        let first = match self.type_of() {
            SEXPTYPE::LANGSXP => self.cdr(),
            SEXPTYPE::LISTSXP | SEXPTYPE::NILSXP => *self,
            other => panic!(
                "`args()` reads a call, a pairlist or NULL, not {}",
                other.type_name()
            ),
        };
        PairListArgs {
            node: first,
            _list: PhantomData,
        }
    }

    #[inline]
    fn set_tag(&self, tag: SEXP) {
        unsafe { SET_TAG(*self, tag) }
    }

    #[inline]
    fn set_car(&self, value: SEXP) -> SEXP {
        unsafe { SETCAR(*self, value) }
    }

    #[inline]
    fn set_cdr(&self, tail: SEXP) -> SEXP {
        unsafe { SETCDR(*self, tail) }
    }

    #[inline]
    unsafe fn cons_unchecked(self, cdr: SEXP) -> SEXP {
        unsafe { Rf_cons_unchecked(self, cdr) }
    }

    #[inline]
    unsafe fn car_unchecked(&self) -> SEXP {
        unsafe { CAR_unchecked(*self) }
    }

    #[inline]
    unsafe fn cdr_unchecked(&self) -> SEXP {
        unsafe { CDR_unchecked(*self) }
    }

    #[inline]
    unsafe fn set_tag_unchecked(&self, tag: SEXP) {
        unsafe { SET_TAG_unchecked(*self, tag) }
    }

    #[inline]
    unsafe fn set_car_unchecked(&self, value: SEXP) -> SEXP {
        unsafe { SETCAR_unchecked(*self, value) }
    }

    #[inline]
    unsafe fn set_cdr_unchecked(&self, tail: SEXP) -> SEXP {
        unsafe { SETCDR_unchecked(*self, tail) }
    }
}

/// The arguments of a call, or the elements of a pairlist, as
/// `(name, value)`: see [`PairListExt::args`].
///
/// The `'a` borrow stands for the root that keeps the pairlist alive; the
/// names borrow it too.
pub struct PairListArgs<'a> {
    /// The next node to read, `NULL` once every node has been read.
    node: SEXP,
    /// Borrows the root of the pairlist.
    _list: PhantomData<&'a SEXP>,
}

impl<'a> Iterator for PairListArgs<'a> {
    type Item = (Option<&'a str>, SEXP);

    fn next(&mut self) -> Option<Self::Item> {
        let node = self.node;
        if node.is_nil() {
            return None;
        }
        self.node = node.cdr();
        let tag = node.tag();
        // A tag is a symbol; its print name lives for the session.
        let name = if tag.is_symbol() {
            let name = unsafe { charsxp_to_str_or_panic(tag.printname()) };
            (!name.is_empty()).then_some(name)
        } else {
            None
        };
        Some((name, node.car()))
    }
}

impl std::iter::FusedIterator for PairListArgs<'_> {}
