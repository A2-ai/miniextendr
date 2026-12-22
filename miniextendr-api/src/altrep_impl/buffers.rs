//! Registered native buffers with value duplication and retained allocations.
use crate::AltrepBuffer;

macro_rules! buffer_class {
    ($elem:ty, $storage:ty, $methods:ident, $infer:ident, $class:literal) => {
        crate::__impl_altrep_base!(
            AltrepBuffer<$elem>,
            RUnwind,
            extra = {
                const HAS_DUPLICATE: bool = true;
                fn duplicate(x: crate::SEXP, _deep: bool) -> crate::SEXP {
                    unsafe { super::duplicate_altrep_owner::<Self>(x) }
                }
            }
        );
        crate::__impl_altvec_dataptr!(AltrepBuffer<$elem>, $storage);
        crate::$methods!(AltrepBuffer<$elem>);
        crate::$infer!(AltrepBuffer<$elem>);
        super::builtins::impl_register_altrep_builtin!(AltrepBuffer<$elem>, $class);
    };
}

buffer_class!(
    i32,
    i32,
    __impl_altinteger_methods,
    impl_inferbase_integer,
    "Buffer_i32"
);
buffer_class!(
    f64,
    f64,
    __impl_altreal_methods,
    impl_inferbase_real,
    "Buffer_f64"
);
buffer_class!(
    u8,
    u8,
    __impl_altraw_methods,
    impl_inferbase_raw,
    "Buffer_u8"
);
buffer_class!(
    crate::Rcomplex,
    crate::Rcomplex,
    __impl_altcomplex_methods,
    impl_inferbase_complex,
    "Buffer_Rcomplex"
);
buffer_class!(
    crate::RLogical,
    i32,
    __impl_altlogical_methods,
    impl_inferbase_logical,
    "Buffer_RLogical"
);
