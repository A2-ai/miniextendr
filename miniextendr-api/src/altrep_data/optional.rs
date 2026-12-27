//! Value-dependent ALTREP storage for optional integers. R fixes the base
//! type at creation, so the sentinel scan cannot be deferred to the first read.
use super::{AltIntegerData, AltRealData, AltrepLen};
use crate::altrep::{RegisterAltrep, generic_altrep_class};
use crate::sys::altrep::R_altrep_class_t;
use crate::{IntoRAltrep, RNativeType, SEXP, TypedExternal};
use std::ops::Index;

pub(crate) struct OptionalIntegers<const WIDE: bool, S>(S, usize);

impl<const WIDE: bool, S> AsRef<S> for OptionalIntegers<WIDE, S> {
    fn as_ref(&self) -> &S {
        &self.0
    }
}

impl<const WIDE: bool, S: 'static> TypedExternal for OptionalIntegers<WIDE, S> {
    const TYPE_NAME: &'static str = "OptionalIntegers";
    const TYPE_NAME_CSTR: &'static [u8] = b"OptionalIntegers\0";
    const TYPE_ID_CSTR: &'static [u8] = b"miniextendr_api::OptionalIntegers\0";
}

impl<const WIDE: bool, S: 'static> AltrepLen for OptionalIntegers<WIDE, S> {
    fn altrep_len(&self) -> usize {
        self.1
    }
}

impl<S: Index<usize, Output = Option<i32>> + 'static> AltIntegerData
    for OptionalIntegers<false, S>
{
    numeric_summaries!(AltIntegerData, (s => (0..s.1).map(|i| s.elt(i))));
    fn elt(&self, i: usize) -> i32 {
        self.0[i].unwrap_or(i32::R_NA)
    }
}
impl<S: Index<usize, Output = Option<i32>> + 'static> AltRealData for OptionalIntegers<true, S> {
    numeric_summaries!(AltRealData, (s => (0..s.1).map(|i| s.elt(i))));
    fn elt(&self, i: usize) -> f64 {
        self.0[i].map_or(f64::R_NA, f64::from)
    }
}
// Both widths expose only R's private cache, never an Option<i32> pointer.
crate::altrep_impl::builtins::snapshot!(@base {const WIDE: bool, S: 'static} OptionalIntegers<WIDE, S>);
macro_rules! optional_slots {
    ($wide:literal, $slot:ty, $methods:ident, $infer:ident) => {
        crate::__impl_altvec_materializing_dataptr!({S} OptionalIntegers<$wide, S> {S: Index<usize, Output=Option<i32>> + 'static}, $slot);
        crate::$methods!({S} OptionalIntegers<$wide, S> {S: Index<usize, Output=Option<i32>> + 'static});
        crate::$infer!({S} OptionalIntegers<$wide, S> {S: Index<usize, Output=Option<i32>> + 'static});
    };
}
optional_slots!(
    false,
    i32,
    __impl_altinteger_methods,
    impl_inferbase_integer
);
optional_slots!(true, f64, __impl_altreal_methods, impl_inferbase_real);

impl<const WIDE: bool, S: 'static> RegisterAltrep for OptionalIntegers<WIDE, S>
where
    Self: super::InferBase,
{
    fn get_or_init_class() -> R_altrep_class_t {
        generic_altrep_class::<Self>(|| std::any::type_name::<Self>().to_owned())
    }
}

pub(super) fn into_optional_altrep<S: Index<usize, Output = Option<i32>> + 'static>(
    len: usize,
    values: S,
) -> SEXP {
    if crate::into_r::optional_integers_need_real((0..len).map(|i| &values[i])) {
        OptionalIntegers::<true, _>(values, len).into_sexp_altrep()
    } else {
        OptionalIntegers::<false, _>(values, len).into_sexp_altrep()
    }
}

impl IntoRAltrep for Vec<Option<i32>> {
    fn into_sexp_altrep(self) -> SEXP {
        into_optional_altrep(self.len(), self)
    }
}

// The widening scan indexes the logical sequence. Keep both segments of
// the ring in their original allocation even when the result is REALSXP.
impl IntoRAltrep for std::collections::VecDeque<Option<i32>> {
    fn into_sexp_altrep(self) -> SEXP {
        into_optional_altrep(self.len(), self)
    }
}

impl IntoRAltrep for Box<[Option<i32>]> {
    fn into_sexp_altrep(self) -> SEXP {
        self.into_vec().into_sexp_altrep()
    }
}
impl<const N: usize> IntoRAltrep for [Option<i32>; N] {
    fn into_sexp_altrep(self) -> SEXP {
        Vec::from(self).into_sexp_altrep()
    }
}
