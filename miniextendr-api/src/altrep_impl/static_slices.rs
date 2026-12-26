//! A static native slice can lend its address indefinitely for reads. Never
//! cast it to writable storage: returning `None` sends writes to R's data2
//! cache. The ordinary family callbacks then read that cache before data1.

macro_rules! native_slice {
    ($elem:ty, $name:literal, $methods:ident, $infer:ident) => {
        impl crate::altrep_data::AltrepDataptr<$elem> for &'static [$elem] {
            fn dataptr(&mut self, _writable: bool) -> Option<*mut $elem> {
                None
            }

            fn dataptr_or_null(&self) -> Option<*const $elem> {
                Some(self.as_ptr())
            }
        }
        super::builtins::snapshot!(@base {} &'static [$elem]);
        crate::__impl_altvec_dataptr!(&'static [$elem], $elem);
        crate::$methods!(&'static [$elem]);
        crate::$infer!(&'static [$elem]);
        super::builtins::impl_register_altrep_builtin!(&'static [$elem], $name);
    };
}

native_slice!(
    i32,
    "Static_i32",
    __impl_altinteger_methods,
    impl_inferbase_integer
);
native_slice!(
    f64,
    "Static_f64",
    __impl_altreal_methods,
    impl_inferbase_real
);
native_slice!(u8, "Static_u8", __impl_altraw_methods, impl_inferbase_raw);
native_slice!(
    crate::RLogical,
    "Static_RLogical",
    __impl_altlogical_methods,
    impl_inferbase_logical
);
native_slice!(
    crate::Rcomplex,
    "Static_Rcomplex",
    __impl_altcomplex_methods,
    impl_inferbase_complex
);

super::builtins::snapshot!(logical, &'static [bool], "Static_bool");
super::builtins::snapshot!(string, &'static [String], "Static_String");
super::builtins::snapshot!(string, &'static [&'static str], "Static_str");
