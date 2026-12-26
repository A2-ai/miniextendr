//! Value containers use ordinary R serialization: no reader to register at load.
//! Compact ranges need a reader even in a session that never constructs one.

use crate::altrep::RegisterAltrep;
use std::borrow::Cow;
use std::collections::VecDeque;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

macro_rules! impl_register_altrep_builtin {
    ($ty:ty, $class_name:expr) => {
        impl crate::altrep::RegisterAltrep for $ty {
            fn get_or_init_class() -> crate::sys::altrep::R_altrep_class_t {
                // Reuse the per-load TypeId registry so scoped readers can
                // recognize an existing owner without registering a class.
                crate::altrep::generic_altrep_class::<Self>(|| $class_name.to_owned())
            }
        }
    };
}

pub(crate) use impl_register_altrep_builtin;

// These built-ins only expose writable pointers to R's private cache. Sharing
// their immutable source is safe even for an otherwise unique Rc or Arc.
macro_rules! snapshot {
    ($family:ident, {$($gen:tt)*} $ty:ty) => {
        super::builtins::snapshot!(@base {$($gen)*} $ty);
        super::builtins::snapshot!(@$family {$($gen)*} $ty);
    };
    (@base {$($gen:tt)*} $ty:ty) => {
        crate::__impl_altrep_base!({$($gen)*} $ty {}, RUnwind, extra = {
            const HAS_DUPLICATE: bool = true;
            fn duplicate(x: crate::SEXP, _deep: bool) -> crate::SEXP {
                unsafe { crate::altrep_impl::duplicate_altrep_snapshot(x) }
            }
        });
    };
    (@string {$($gen:tt)*} $ty:ty) => {
        crate::__impl_altvec_string_dataptr!({$($gen)*} $ty {});
        crate::__impl_altstring_methods!({$($gen)*} $ty {});
        crate::impl_inferbase_string!({$($gen)*} $ty {});
    };
    (@logical {$($gen:tt)*} $ty:ty) => {
        crate::__impl_altvec_materializing_dataptr!({$($gen)*} $ty {}, crate::RLogical);
        crate::__impl_altlogical_methods!({$($gen)*} $ty {});
        crate::impl_inferbase_logical!({$($gen)*} $ty {});
    };
    ($family:ident, $ty:ty, $name:literal) => {
        super::builtins::snapshot!($family, {} $ty);
        super::builtins::impl_register_altrep_builtin!($ty, $name);
    };
}

pub(super) use snapshot;

// Keep each class name and its callbacks together.
macro_rules! builtin {
    ($ty:ty, $name:literal, $family:ident $(, $option:ident)*) => {
        crate::$family!($ty $(, $option)*);
        impl_register_altrep_builtin!($ty, $name);
    };
}

builtin!(Vec<i32>, "Vec_i32", impl_altinteger_from_data, dataptr);
builtin!(Vec<f64>, "Vec_f64", impl_altreal_from_data, dataptr);
builtin!(
    Vec<crate::RLogical>,
    "Vec_RLogical",
    impl_altlogical_from_data,
    dataptr
);
snapshot!(logical, Vec<bool>, "Vec_bool");
builtin!(Vec<u8>, "Vec_u8", impl_altraw_from_data, dataptr);
snapshot!(string, Vec<String>, "Vec_String");
snapshot!(string, Vec<Option<String>>, "Vec_Option_String");
snapshot!(string, Vec<Cow<'static, str>>, "Vec_Cow_str");
snapshot!(string, Vec<Option<Cow<'static, str>>>, "Vec_Option_Cow_str");
builtin!(
    Vec<crate::Rcomplex>,
    "Vec_Rcomplex",
    impl_altcomplex_from_data,
    dataptr
);
builtin!(Box<[i32]>, "Box_i32", impl_altinteger_from_data, dataptr);
builtin!(Box<[f64]>, "Box_f64", impl_altreal_from_data, dataptr);
builtin!(
    Box<[crate::RLogical]>,
    "Box_RLogical",
    impl_altlogical_from_data,
    dataptr
);
snapshot!(logical, Box<[bool]>, "Box_bool");
builtin!(Box<[u8]>, "Box_u8", impl_altraw_from_data, dataptr);
snapshot!(string, Box<[String]>, "Box_String");
builtin!(
    Box<[crate::Rcomplex]>,
    "Box_Rcomplex",
    impl_altcomplex_from_data,
    dataptr
);
builtin!(
    Cow<'static, [crate::RLogical]>,
    "Cow_RLogical",
    impl_altlogical_from_data,
    dataptr
);
builtin!(
    Cow<'static, [i32]>,
    "Cow_i32",
    impl_altinteger_from_data,
    dataptr
);
builtin!(
    Cow<'static, [f64]>,
    "Cow_f64",
    impl_altreal_from_data,
    dataptr
);
builtin!(Cow<'static, [u8]>, "Cow_u8", impl_altraw_from_data, dataptr);
builtin!(
    Cow<'static, [crate::Rcomplex]>,
    "Cow_Rcomplex",
    impl_altcomplex_from_data,
    dataptr
);
builtin!(
    VecDeque<i32>,
    "VecDeque_i32",
    impl_altinteger_from_data,
    dataptr
);
builtin!(
    VecDeque<f64>,
    "VecDeque_f64",
    impl_altreal_from_data,
    dataptr
);
builtin!(VecDeque<u8>, "VecDeque_u8", impl_altraw_from_data, dataptr);
builtin!(
    VecDeque<crate::Rcomplex>,
    "VecDeque_Rcomplex",
    impl_altcomplex_from_data,
    dataptr
);
snapshot!(string, Vec<Box<str>>, "Vec_Box_str");
snapshot!(string, Vec<Option<Box<str>>>, "Vec_Option_Box_str");
snapshot!(string, Vec<Rc<str>>, "Vec_Rc_str");
snapshot!(string, Vec<Option<Rc<str>>>, "Vec_Option_Rc_str");
snapshot!(string, Vec<Arc<str>>, "Vec_Arc_str");
snapshot!(string, Vec<Option<Arc<str>>>, "Vec_Option_Arc_str");

snapshot!(logical, Rc<[bool]>, "Rc_bool");
snapshot!(logical, Arc<[bool]>, "Arc_bool");
snapshot!(string, Rc<[String]>, "Rc_String");
snapshot!(string, Arc<[String]>, "Arc_String");

// The wasm snapshot refers to the reader by Rust path, not by a C export.
macro_rules! range_reader {
    ($ty:ty, $name:literal, $slot:ty, $methods:ident, $infer:ident, $register:ident) => {
        crate::__impl_altrep_base!(
            Range<$ty>,
            RUnwind,
            with_serialize,
            extra = {
                const HAS_DUPLICATE: bool = true;
                fn duplicate(x: crate::SEXP, _deep: bool) -> crate::SEXP {
                    // The endpoints are immutable. Rebuild even a read-only cache
                    // on demand, but let R copy the actual values after a write.
                    unsafe {
                        if crate::altrep_data::altrep_values_written(x) {
                            return crate::SEXP::null();
                        }
                        let class = crate::sys::altrep::R_altrep_class_t::from_sexp(
                            crate::sys::ALTREP_CLASS(x),
                        );
                        class.new_altrep_unchecked(x.altrep_data1_raw(), crate::SEXP::nil())
                    }
                }
            }
        );
        crate::__impl_altvec_materializing_dataptr!(Range<$ty>, $slot);
        crate::$methods!(Range<$ty>);
        crate::$infer!(Range<$ty>);
        impl_register_altrep_builtin!(Range<$ty>, $name);

        #[doc(hidden)]
        #[cfg_attr(not(target_arch = "wasm32"), unsafe(no_mangle))]
        #[cfg_attr(target_arch = "wasm32", allow(non_snake_case))]
        pub extern "C-unwind" fn $register() {
            Range::<$ty>::get_or_init_class();
        }
        #[cfg(not(target_arch = "wasm32"))]
        const _: () = {
            #[crate::linkme::distributed_slice(crate::registry::MX_ALTREP_REGISTRATIONS)]
            #[linkme(crate = crate::linkme)]
            static ENTRY: crate::registry::AltrepRegistration =
                crate::registry::AltrepRegistration {
                    register: $register,
                    symbol: concat!("::", module_path!(), "::", stringify!($register)),
                };
        };
    };
}

range_reader!(
    i32,
    "Range_i32",
    i32,
    __impl_altinteger_methods,
    impl_inferbase_integer,
    __mx_altrep_reg_builtin_Range_i32
);
range_reader!(
    i64,
    "Range_i64",
    i32,
    __impl_altinteger_methods,
    impl_inferbase_integer,
    __mx_altrep_reg_builtin_Range_i64
);
range_reader!(
    f64,
    "Range_f64",
    f64,
    __impl_altreal_methods,
    impl_inferbase_real,
    __mx_altrep_reg_builtin_Range_f64
);

#[cfg(test)]
mod tests;
