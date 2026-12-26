//! ALTREP owners with `#[r_data] Sidecar<T>` fields, for `test-altrep-sidecar.R`.
use miniextendr_api::altrep_data::{AltIntegerData, AltrepLen};
use miniextendr_api::altrep_registration::RegisterAltrep;
use miniextendr_api::externalptr::Sidecar;
use miniextendr_api::{RNativeType, SEXP, SexpExt, miniextendr};

// region: high-level callbacks reading a sidecar

/// Integers read from an R vector that the owner roots in a sidecar.
#[derive(miniextendr_api::AltrepInteger)]
#[altrep(reader = SidecarReader)]
pub struct SidecarVector {
    #[r_data(ref)]
    values: Sidecar<SEXP>,
}

impl AltrepLen for SidecarReader<'_> {
    fn altrep_len(&self) -> usize {
        SidecarVector::values(&self.owner).len()
    }
}

impl AltIntegerData for SidecarReader<'_> {
    fn elt(&self, i: usize) -> i32 {
        i32::elt(SidecarVector::values(&self.owner), i.try_into().unwrap())
    }
}

/// An ALTREP view of the integer vector `values`, which it keeps alive.
#[miniextendr(noexport)]
pub fn make_sidecar_altrep(values: SEXP) -> SidecarVector {
    assert_eq!(values.type_of(), miniextendr_api::SEXPTYPE::INTSXP);
    SidecarVector {
        values: Sidecar::new(values),
    }
}
// endregion

// region: a clone-policy copy shares the sidecars

/// Integers from a Rust field, with an R value in a sidecar. A clone-policy
/// copy clones the handle, so it holds the same R value.
#[derive(Clone, miniextendr_api::AltrepInteger)]
#[altrep(manual, duplicate = "clone", class = "ClonedSidecarInts")]
pub struct ClonedSidecarInts {
    values: Vec<i32>,
    #[r_data(ref)]
    tag: Sidecar<SEXP>,
}

impl AltrepLen for ClonedSidecarInts {
    fn altrep_len(&self) -> usize {
        self.values.len()
    }
}

impl AltIntegerData for ClonedSidecarInts {
    fn elt(&self, i: usize) -> i32 {
        self.values[i]
    }
}

/// An integer ALTREP of `values` whose owner keeps `tag` alive.
#[miniextendr(noexport)]
pub fn altrep_cloned_sidecar_ints(values: Vec<i32>, tag: SEXP) -> ClonedSidecarInts {
    ClonedSidecarInts {
        values,
        tag: Sidecar::new(tag),
    }
}

/// The `tag` sidecar of a vector from `altrep_cloned_sidecar_ints()`.
#[miniextendr(noexport)]
pub fn altrep_cloned_sidecar_tag(x: SEXP) -> SEXP {
    let class = ClonedSidecarInts::get_or_init_class();
    assert!(
        x.is_altrep() && unsafe { class.inherits(x) },
        "not a ClonedSidecarInts vector"
    );
    let owner = unsafe { miniextendr_api::altrep_data1_as::<ClonedSidecarInts>(x) }
        .expect("ClonedSidecarInts owner");
    ClonedSidecarInts::tag(&owner)
}
// endregion
