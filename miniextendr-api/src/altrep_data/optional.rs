//! Value-dependent ALTREP storage for optional integers. R fixes the base
//! type at creation, so the sentinel scan cannot be deferred to the first read.
use super::{AltIntegerData, AltRealData, AltrepLen};
use crate::altrep::{RegisterAltrep, generic_altrep_class};
use crate::sys::altrep::R_altrep_class_t;
use crate::{IntoRAltrep, RNativeType, SEXP, TypedExternal};

struct OptionalIntegers<const WIDE: bool>(Vec<Option<i32>>);

impl<const WIDE: bool> TypedExternal for OptionalIntegers<WIDE> {
    const TYPE_NAME: &'static str = "OptionalIntegers";
    const TYPE_NAME_CSTR: &'static [u8] = b"OptionalIntegers\0";
    const TYPE_ID_CSTR: &'static [u8] = b"miniextendr_api::OptionalIntegers\0";
}

impl<const WIDE: bool> AltrepLen for OptionalIntegers<WIDE> {
    fn altrep_len(&self) -> usize {
        self.0.len()
    }
}

impl AltIntegerData for OptionalIntegers<false> {
    fn elt(&self, i: usize) -> i32 {
        self.0[i].unwrap_or(i32::R_NA)
    }
}
impl AltRealData for OptionalIntegers<true> {
    fn elt(&self, i: usize) -> f64 {
        self.0[i].map_or(f64::R_NA, f64::from)
    }
}
crate::impl_altinteger_from_data!(OptionalIntegers<false>);
crate::impl_altreal_from_data!(OptionalIntegers<true>);

impl<const WIDE: bool> RegisterAltrep for OptionalIntegers<WIDE>
where
    Self: super::InferBase,
{
    fn get_or_init_class() -> R_altrep_class_t {
        generic_altrep_class::<Self>(|| std::any::type_name::<Self>().to_owned())
    }
}

impl IntoRAltrep for Vec<Option<i32>> {
    fn into_sexp_altrep(self) -> SEXP {
        if crate::into_r::optional_integers_need_real(&self) {
            OptionalIntegers::<true>(self).into_sexp_altrep()
        } else {
            OptionalIntegers::<false>(self).into_sexp_altrep()
        }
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
