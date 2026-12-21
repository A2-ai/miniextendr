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
                use crate::altrep::ClassCell;
                static CLASS: ClassCell = ClassCell::new();
                CLASS.get_or_init(|| {
                    // Class name as null-terminated C string
                    const CLASS_NAME: &[u8] = concat!($class_name, "\0").as_bytes();
                    let cls = unsafe {
                        <$ty as crate::altrep_data::InferBase>::make_class(
                            CLASS_NAME.as_ptr().cast::<std::ffi::c_char>(),
                            crate::AltrepPkgName::as_ptr(),
                        )
                    };
                    unsafe {
                        <$ty as crate::altrep_data::InferBase>::install_methods(cls);
                    }
                    cls
                })
            }
        }
    };
}

pub(crate) use impl_register_altrep_builtin;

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
builtin!(Vec<bool>, "Vec_bool", impl_altlogical_from_data);
builtin!(Vec<u8>, "Vec_u8", impl_altraw_from_data, dataptr);
builtin!(Vec<String>, "Vec_String", impl_altstring_from_data);
builtin!(
    Vec<Option<String>>,
    "Vec_Option_String",
    impl_altstring_from_data
);
builtin!(
    Vec<Cow<'static, str>>,
    "Vec_Cow_str",
    impl_altstring_from_data
);
builtin!(
    Vec<Option<Cow<'static, str>>>,
    "Vec_Option_Cow_str",
    impl_altstring_from_data
);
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
builtin!(Box<[bool]>, "Box_bool", impl_altlogical_from_data);
builtin!(Box<[u8]>, "Box_u8", impl_altraw_from_data, dataptr);
builtin!(Box<[String]>, "Box_String", impl_altstring_from_data);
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
builtin!(Vec<Box<str>>, "Vec_Box_str", impl_altstring_from_data);
builtin!(
    Vec<Option<Box<str>>>,
    "Vec_Option_Box_str",
    impl_altstring_from_data
);
builtin!(Vec<Rc<str>>, "Vec_Rc_str", impl_altstring_from_data);
builtin!(
    Vec<Option<Rc<str>>>,
    "Vec_Option_Rc_str",
    impl_altstring_from_data
);
builtin!(Vec<Arc<str>>, "Vec_Arc_str", impl_altstring_from_data);
builtin!(
    Vec<Option<Arc<str>>>,
    "Vec_Option_Arc_str",
    impl_altstring_from_data
);

// The wasm snapshot refers to the reader by Rust path, not by a C export.
macro_rules! range_reader {
    ($ty:ty, $name:literal, $family:ident, $register:ident) => {
        builtin!(Range<$ty>, $name, $family, serialize);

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
    impl_altinteger_from_data,
    __mx_altrep_reg_builtin_Range_i32
);
range_reader!(
    i64,
    "Range_i64",
    impl_altinteger_from_data,
    __mx_altrep_reg_builtin_Range_i64
);
range_reader!(
    f64,
    "Range_f64",
    impl_altreal_from_data,
    __mx_altrep_reg_builtin_Range_f64
);
