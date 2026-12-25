//! Shared slice owners with coordinated COW and duplicate policies.
//!
//! Element/region reads share Rc/Arc storage. A native contiguous pointer request
//! establishes unique ownership, including detaching any Weak references. Once
//! unique, duplication copies the allocation instead of re-sharing it, preserving
//! exposed pointers. This conservatively copies even an unexposed unique owner.
//!
//! bool and String keep R's values in data2 (a logical vector or the string
//! element cache). Duplication copies data2 when present, through
//! `duplicate_altrep_data2`, and R serializes the current values as an
//! ordinary vector, independent of the Rust owner.

use std::rc::Rc;
use std::sync::Arc;

use crate::altrep_data::{AltrepExtract, materialized_altrep_data2};
use crate::altrep_ext::AltrepSexpExt;
use crate::altrep_traits::Altrep;
use crate::{IntoR, OwnedProtect, SEXP, SexpExt};

macro_rules! impl_shared_slice {
    ($owner:ident, $elem:ty, $class:literal) => {
        impl Altrep for $owner<[$elem]> {
            fn length(x: SEXP) -> crate::R_xlen_t {
                if let Some(cache) = unsafe { materialized_altrep_data2(x) } {
                    return cache
                        .len()
                        .try_into()
                        .expect("ALTREP length exceeds R_xlen_t");
                }
                unsafe { Self::with_altrep_data(x, |data| data.len()) }
                    .try_into()
                    .expect("ALTREP length exceeds R_xlen_t")
            }

            const HAS_DUPLICATE: bool = true;
            fn duplicate(x: SEXP, _deep: bool) -> SEXP {
                let owner = unsafe {
                    Self::with_altrep_data(x, |data| {
                        if $owner::strong_count(data) == 1 && $owner::weak_count(data) == 0 {
                            // This allocation may have an outstanding R pointer.
                            $owner::<[$elem]>::from(data.as_ref())
                        } else {
                            $owner::clone(data)
                        }
                    })
                };
                let out = unsafe { OwnedProtect::new(crate::Altrep(owner).into_sexp()) };
                if let Some(data2) = unsafe { crate::altrep_data::cached_altrep_data2(x) } {
                    // R may have written into data2: copy its current values
                    // rather than rebuild them from data1.
                    unsafe {
                        let copy = super::duplicate_altrep_data2(data2);
                        AltrepSexpExt::set_altrep_data2(&out.get(), copy);
                    }
                }
                out.get()
            }
        }

        super::builtins::impl_register_altrep_builtin!($owner<[$elem]>, $class);
    };
}

macro_rules! impl_shared_native {
    ($owner:ident, $elem:ty, $storage:ty, $methods:ident, $infer:ident) => {
        crate::__impl_altvec_dataptr!($owner<[$elem]>, $storage);
        crate::$methods!($owner<[$elem]>);
        crate::$infer!($owner<[$elem]>);
    };
}

impl_shared_native!(
    Rc,
    i32,
    i32,
    __impl_altinteger_methods,
    impl_inferbase_integer
);
impl_shared_native!(Rc, f64, f64, __impl_altreal_methods, impl_inferbase_real);
impl_shared_native!(Rc, u8, u8, __impl_altraw_methods, impl_inferbase_raw);
impl_shared_native!(
    Rc,
    crate::Rcomplex,
    crate::Rcomplex,
    __impl_altcomplex_methods,
    impl_inferbase_complex
);
impl_shared_native!(
    Rc,
    crate::RLogical,
    i32,
    __impl_altlogical_methods,
    impl_inferbase_logical
);
crate::__impl_altvec_materializing_dataptr!(Rc<[bool]>, crate::RLogical);
crate::__impl_altlogical_methods!(Rc<[bool]>);
crate::impl_inferbase_logical!(Rc<[bool]>);
crate::__impl_altvec_string_dataptr!(Rc<[String]>);
crate::__impl_altstring_methods!(Rc<[String]>);
crate::impl_inferbase_string!(Rc<[String]>);
impl_shared_slice!(Rc, i32, "Rc_i32");
impl_shared_slice!(Rc, f64, "Rc_f64");
impl_shared_slice!(Rc, u8, "Rc_u8");
impl_shared_slice!(Rc, crate::Rcomplex, "Rc_Rcomplex");
impl_shared_slice!(Rc, crate::RLogical, "Rc_RLogical");
impl_shared_slice!(Rc, bool, "Rc_bool");
impl_shared_slice!(Rc, String, "Rc_String");
impl_shared_native!(
    Arc,
    i32,
    i32,
    __impl_altinteger_methods,
    impl_inferbase_integer
);
impl_shared_native!(Arc, f64, f64, __impl_altreal_methods, impl_inferbase_real);
impl_shared_native!(Arc, u8, u8, __impl_altraw_methods, impl_inferbase_raw);
impl_shared_native!(
    Arc,
    crate::Rcomplex,
    crate::Rcomplex,
    __impl_altcomplex_methods,
    impl_inferbase_complex
);
impl_shared_native!(
    Arc,
    crate::RLogical,
    i32,
    __impl_altlogical_methods,
    impl_inferbase_logical
);
crate::__impl_altvec_materializing_dataptr!(Arc<[bool]>, crate::RLogical);
crate::__impl_altlogical_methods!(Arc<[bool]>);
crate::impl_inferbase_logical!(Arc<[bool]>);
crate::__impl_altvec_string_dataptr!(Arc<[String]>);
crate::__impl_altstring_methods!(Arc<[String]>);
crate::impl_inferbase_string!(Arc<[String]>);
impl_shared_slice!(Arc, i32, "Arc_i32");
impl_shared_slice!(Arc, f64, "Arc_f64");
impl_shared_slice!(Arc, u8, "Arc_u8");
impl_shared_slice!(Arc, crate::Rcomplex, "Arc_Rcomplex");
impl_shared_slice!(Arc, crate::RLogical, "Arc_RLogical");
impl_shared_slice!(Arc, bool, "Arc_bool");
impl_shared_slice!(Arc, String, "Arc_String");
