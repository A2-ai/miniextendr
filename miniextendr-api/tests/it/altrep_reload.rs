//! Runtime shutdown and reinitialization in one resident image (#2347).
//! The R subprocess test also exercises R's reset of the old method tables.

use crate::r_test_utils;

use miniextendr_api::altrep::RegisterAltrep;
use miniextendr_api::thread::{miniextendr_runtime_init, miniextendr_runtime_shutdown};
use miniextendr_api::{IntoR, OwnedProtect, SEXP, SexpExt};

// The generated cache type must not shadow a user's type of the same name.
#[derive(miniextendr_api::Altrep)]
struct ClassCell(Vec<i32>);

fn classes() -> [SEXP; 4] {
    [
        ClassCell::get_or_init_class().ptr,
        Vec::<i32>::get_or_init_class().ptr,
        <[i32; 2]>::get_or_init_class().ptr,
        <[i32; 3]>::get_or_init_class().ptr,
    ]
}

#[test]
fn classes_are_reused_only_within_the_same_dll_load() {
    r_test_utils::with_r_thread(|| {
        let first = classes();
        assert_ne!(first[2], first[3]);
        assert_eq!(classes(), first);

        miniextendr_runtime_shutdown();
        miniextendr_runtime_shutdown();
        miniextendr_runtime_init();
        let second = classes();
        assert_eq!(classes(), second);
        for (old, new) in first.into_iter().zip(second) {
            assert_ne!(old, new);
        }

        // SAFETY: on R's main thread. The vector is rooted while R reads it.
        let x = unsafe { OwnedProtect::new(ClassCell(vec![42]).into_sexp()) };
        assert_eq!(x.get().integer_elt(0), 42);
    });
}

#[derive(miniextendr_api::Altrep)]
#[altrep(class = "Vec_i32")]
struct CollidingOwner(Vec<i32>);

#[test]
fn a_late_registration_cannot_overwrite_an_existing_class() {
    r_test_utils::with_r_thread(|| {
        let class = Vec::<i32>::get_or_init_class();
        assert!(std::panic::catch_unwind(CollidingOwner::get_or_init_class).is_err());
        assert_eq!(Vec::<i32>::get_or_init_class().ptr, class.ptr);
        let x = unsafe { OwnedProtect::new(miniextendr_api::Altrep(vec![42i32]).into_sexp()) };
        assert_eq!(x.get().integer_elt(0), 42);
    });
}
