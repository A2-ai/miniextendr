//! Trait impls written in another module than their type's derive (#2440).
//! The erased object and each impl's dispatch row name the type by its
//! `TypedExternal` identity, so a View finds an impl whichever module of the
//! package it is written in.

use miniextendr_api::miniextendr;

#[miniextendr]
pub trait ModuleProbe {
    fn probe(&self) -> i32;
}

#[miniextendr]
pub trait ModuleDefaults {
    fn inherited(&self) -> i32 {
        -1
    }
}

/// The Rust impl an empty `#[miniextendr]` impl registers.
impl<T: ModuleProbe> ModuleDefaults for T {}

pub mod host {
    use miniextendr_api::{ExternalPtr, miniextendr};

    /// A type whose trait impls sit in other modules.
    #[derive(ExternalPtr)]
    pub struct ModuleHost {
        value: i32,
    }

    #[miniextendr(env, noexport)]
    impl ModuleHost {
        /// @param value Integer scalar.
        pub fn new(value: i32) -> Self {
            Self { value }
        }
    }

    /// A written impl, in a child module.
    pub mod child {
        use super::ModuleHost;
        use miniextendr_api::miniextendr;

        #[miniextendr(env, noexport)]
        impl crate::trait_impl_module_tests::ModuleProbe for ModuleHost {
            fn probe(&self) -> i32 {
                self.value
            }
        }
    }

    /// Calls both traits through their Views on one erased host, so the
    /// written impl in `child` and the registration in `sibling` are found.
    #[miniextendr(noexport)]
    pub fn trait_impl_modules_through_view() -> Vec<i32> {
        unsafe {
            let erased = __mx_wrap_ModuleHost(ModuleHost { value: 42 });
            let sexp = miniextendr_api::gc_protect::OwnedProtect::new(
                miniextendr_api::trait_abi::ccall::mx_wrap(erased),
            );
            vec![
                super::ModuleProbeView::from_sexp(sexp.get()).probe(),
                super::ModuleDefaultsView::from_sexp(sexp.get()).inherited(),
            ]
        }
    }
}

/// An empty impl, registering the blanket impl for the type, in a sibling
/// module of the type's.
pub mod sibling {
    use super::host::ModuleHost;
    use miniextendr_api::miniextendr;

    #[miniextendr(env, noexport)]
    impl super::ModuleDefaults for ModuleHost {}
}
