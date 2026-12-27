//! Fixtures for GC stress tests.
//!
//! Provides `SharedData` (R6 class) and `into_sexp_altrep` for the GC stress
//! and ALTREP serialization test suites.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use miniextendr_api::SEXPTYPE;
use miniextendr_api::into_r::IntoR;
use miniextendr_api::prelude::{OwnedProtect, SEXP, SexpExt};
use miniextendr_api::{IntoDataFrameSplit, IntoRAltrep, miniextendr};
#[cfg(feature = "jiff")]
use miniextendr_api::{JiffZonedVec, Timestamp};

use crate::dataframe_enum_payload_matrix::{
    BTreeMapEvent, BTreeMapEventDataFrame, Direction, HashMapEvent, HashMapEventDataFrame,
    NestedFactorEvent, NestedFactorEventDataFrame, NestedFlattenEvent, NestedFlattenEventDataFrame,
    NestedListEvent, NestedListEventDataFrame, Point, Status, StructFlattenEvent,
    StructFlattenEventDataFrame, StructListEvent, StructListEventDataFrame,
};

/// Allocate in R during iteration, then widen to distinguish the minimum from NA.
#[miniextendr(noexport)]
pub fn gc_stress_collect_nullable() -> miniextendr_api::RVector<Option<i32>> {
    [None, Some(i32::MIN), Some(42), None, Some(i32::MIN)]
        .into_iter()
        .inspect(|_| {
            let _ = 1_i32.into_sexp();
        })
        .collect()
}

/// Keep a rooted R value alive while Tokio yields and R collects.
#[cfg(feature = "tokio")]
#[miniextendr(noexport)]
pub async fn gc_stress_tokio() {
    let root = miniextendr_api::Preserved::new(vec![1_i32, 2, 3]);
    miniextendr_api::tokio::task::yield_now().await;
    unsafe { miniextendr_api::sys::R_gc() };
    assert_eq!(unsafe { root.as_sexp().as_slice::<i32>() }, &[1, 2, 3]);
}

/// Simple R6 class for GC stress tests.
#[derive(miniextendr_api::ExternalPtr)]
pub struct SharedData {
    x: f64,
    y: f64,
    label: String,
}

/// @param x Numeric x-coordinate.
/// @param y Numeric y-coordinate.
/// @param label Character label.
#[miniextendr(r6)]
impl SharedData {
    pub fn new(x: f64, y: f64, label: String) -> Self {
        SharedData { x, y, label }
    }

    pub fn get_x(&self) -> f64 {
        self.x
    }

    pub fn get_y(&self) -> f64 {
        self.y
    }

    pub fn get_label(&self) -> String {
        self.label.clone()
    }
}

/// Copy a matrix column in several allocating ALTREP callbacks and check it
/// after the source root is dropped.
#[miniextendr(noexport)]
pub fn gc_stress_rarray_column() {
    use miniextendr_api::{RMatrix, TryFromSexp};

    let named = crate::rarray_tests::rarray_lazy_grid().unwrap();
    unsafe { miniextendr_api::sys::R_gc() };
    assert_eq!(named.get([1, 2]).unwrap(), 6);
    let labels = named.axis_names(1).unwrap().unwrap();
    drop(named);
    unsafe { miniextendr_api::sys::R_gc() };
    assert_eq!(labels.get(2).unwrap().as_deref(), Some("c"));
    let source = crate::rarray_tests::rarray_region_matrix(false, false);
    let matrix = RMatrix::<f64>::try_from_sexp(source.as_sexp()).unwrap();
    drop(source);
    unsafe { miniextendr_api::sys::R_gc() };
    assert_eq!(Vec::try_from(matrix.row(1).unwrap()).unwrap(), [1., 6.]);
    let column = matrix.column(1).unwrap().try_copy_to_r().unwrap();
    drop(matrix);
    unsafe { miniextendr_api::sys::R_gc() };
    assert_eq!(
        unsafe { column.as_sexp().as_slice::<f64>() },
        &[5., 6., 7., 8., 9.]
    );
}

/// Build a `Vec<ExternalPtr<T>>` the *naive* way and read every handle back
/// through `R_ExternalPtrAddr`, under GC pressure.
///
/// This is the regression fixture for #836: `ExternalPtr::new` roots its
/// `EXTPTRSXP` via `R_PreserveObject` for the handle's whole Rust lifetime, so
/// the per-element allocation in `.map(ExternalPtr::new).collect()` cannot
/// collect the earlier handles already sitting in the `Vec`. Pre-#836 this
/// reliably corrupted under `gctorture(TRUE)`; the `#827` fixtures had to root
/// each handle manually with a `ProtectScope`.
///
/// The readback re-wraps via `wrap_sexp` (the *honest* check — it inspects
/// `R_ExternalPtrAddr`), not the cached `*mut T` `Deref`, which would read
/// freed memory and silently "pass". The throwaway-batch loop also drives the
/// new `Drop` → `R_ReleaseObject` path while the kept handles are still live.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_externalptr_vec() {
    use miniextendr_api::externalptr::ExternalPtr;

    let n = 24;

    // NAIVE construction — no manual rooting. Each `ExternalPtr::new` allocates
    // (prot VECSXP + EXTPTRSXP); under GC pressure those allocations would
    // collect the earlier, unrooted handles pre-#836.
    let handles: Vec<ExternalPtr<SharedData>> = (0..n)
        .map(|i| {
            ExternalPtr::new(SharedData {
                x: i as f64,
                y: (i * 2) as f64,
                label: format!("bag-{i}"),
            })
        })
        .collect();

    // Churn the GC further while still holding every kept handle: build and
    // immediately drop a second batch. The drop releases each throwaway's root
    // (the new `Drop` path) and must not disturb the handles we keep.
    for i in 0..n {
        let _throwaway = ExternalPtr::new(SharedData {
            x: -1.0,
            y: i as f64,
            label: String::from("throwaway"),
        });
    }

    // Honest readback: a collected handle has a null `R_ExternalPtrAddr`, so
    // `wrap_sexp` returns `None`.
    for (i, h) in handles.iter().enumerate() {
        let reread = unsafe { ExternalPtr::<SharedData>::wrap_sexp(h.as_sexp()) }
            .expect("ExternalPtr handle was collected (R_ExternalPtrAddr is null)");
        assert_eq!(reread.borrow().get_x(), i as f64);
        assert_eq!(reread.borrow().get_label(), format!("bag-{i}"));
    }
}

/// Build an R `list()` of external pointers via `ExternalPtr::collect_into_r_list`
/// under GC pressure, then read every element back through `R_ExternalPtrAddr`.
///
/// Regression fixture for the destination-rooting bulk builder — the safe, no-pool
/// alternative to a hot `Vec<ExternalPtr>` build. `collect_into_r_list` creates
/// each `EXTPTRSXP` *directly into the protected result list*, so every earlier
/// element stays rooted by the list while later elements allocate. Under
/// `gctorture(TRUE)` each per-element allocation forces a full GC; if the list
/// did not root the elements (a missing `Rf_protect` or `SET_VECTOR_ELT`), the
/// earlier ones would be collected and the readback would see a null
/// `R_ExternalPtrAddr`.
///
/// The readback is allocation-free (`VECTOR_ELT` + `R_ExternalPtrAddr` are
/// pointer reads), so no GC can fire between the build and the reads — the
/// returned (caller-rooted-by-contract) list stays live on the Rust stack
/// without us touching R's protect stack off the main thread.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_externalptr_collect_list() {
    use miniextendr_api::externalptr::ExternalPtr;

    let n: usize = 24;

    // Bulk-build the list with no manual rooting and no pool: each element is
    // allocated straight into the protected list inside `collect_into_r_list`.
    let list = ExternalPtr::<SharedData>::collect_into_r_list((0..n).map(|i| SharedData {
        x: i as f64,
        y: (i * 2) as f64,
        label: format!("item-{i}"),
    }));

    // Honest, allocation-free readback: a collected element has a null
    // `R_ExternalPtrAddr`, so `wrap_sexp` returns `None`.
    assert_eq!(list.len(), n, "collect_into_r_list produced wrong length");
    for i in 0..n {
        let elt = list.vector_elt(i as isize);
        let reread = unsafe { ExternalPtr::<SharedData>::wrap_sexp(elt) }
            .expect("collect_into_r_list element was collected (R_ExternalPtrAddr is null)");
        assert_eq!(reread.borrow().get_x(), i as f64);
        assert_eq!(reread.borrow().get_label(), format!("item-{i}"));
    }
}

/// Hold a borrow of a class-wrapped `ExternalPtr<T>` argument, as a
/// generated wrapper does for a `&T` argument (#2106), while the pointer's
/// only other reference, an environment's `.ptr` binding, is cleared and the
/// GC runs; then the same for the elements of a `Vec<ExternalPtr<T>>`.
///
/// Conversion roots a pointer it unwrapped from a class handle for as long as
/// the handle lives; without the root the finalizer would free the value
/// under the borrow, and the honest readback through `R_ExternalPtrAddr`
/// would see a null address.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_externalptr_argument_root() {
    use miniextendr_api::TryFromSexp;
    use miniextendr_api::expression::r_eval_str_global;
    use miniextendr_api::externalptr::ExternalPtr;
    use miniextendr_api::sys::{R_gc, Rf_defineVar, Rf_install};

    unsafe {
        let handle = OwnedProtect::new(r_eval_str_global("new.env(parent = emptyenv())").unwrap());
        let ptr_symbol = Rf_install(c".ptr".as_ptr());
        let ptr = ExternalPtr::new(SharedData {
            x: 1.0,
            y: 2.0,
            label: String::from("argument"),
        });
        Rf_defineVar(ptr_symbol, ptr.as_sexp(), handle.get());
        drop(ptr);

        let arg = ExternalPtr::<SharedData>::try_from_sexp(handle.get()).unwrap();
        let value = arg.borrow();
        Rf_defineVar(ptr_symbol, SEXP::nil(), handle.get());
        R_gc();
        for i in 0..8 {
            let _churn = OwnedProtect::new(vec![i; 64].into_sexp());
        }
        let reread = ExternalPtr::<SharedData>::wrap_sexp(arg.as_sexp())
            .expect("the argument was collected (R_ExternalPtrAddr is null)");
        assert_eq!(reread.borrow().label, "argument");
        assert_eq!(value.x, 1.0);

        // The same for the elements of a `Vec` argument: each one converted
        // from a class handle carries its own root.
        let list = OwnedProtect::new(
            r_eval_str_global("list(new.env(parent = emptyenv()), new.env(parent = emptyenv()))")
                .unwrap(),
        );
        for i in 0..2 {
            let ptr = ExternalPtr::new(SharedData {
                x: i as f64,
                y: 0.0,
                label: format!("element-{i}"),
            });
            Rf_defineVar(ptr_symbol, ptr.as_sexp(), list.get().vector_elt(i));
        }
        let elements = Vec::<ExternalPtr<SharedData>>::try_from_sexp(list.get()).unwrap();
        let values: Vec<_> = elements.iter().map(ExternalPtr::borrow).collect();
        for i in 0..2 {
            Rf_defineVar(ptr_symbol, SEXP::nil(), list.get().vector_elt(i));
        }
        R_gc();
        for i in 0..8 {
            let _churn = OwnedProtect::new(vec![i; 64].into_sexp());
        }
        for (i, element) in elements.iter().enumerate() {
            let reread = ExternalPtr::<SharedData>::wrap_sexp(element.as_sexp())
                .expect("a Vec element was collected (R_ExternalPtrAddr is null)");
            assert_eq!(reread.borrow().label, format!("element-{i}"));
            assert_eq!(values[i].x, i as f64);
        }
    }
}

/// Convert a `Vec<SharedData>` to an R `list()` of external pointers through
/// the production `-> Vec<Class>` return path under GC pressure (#1284).
///
/// Drives the `IntoR for Vec<T>` blanket via the `IntoRVecElement` impl that
/// `#[derive(ExternalPtr)]` emits — the exact conversion a
/// `#[miniextendr] fn ... -> Vec<SharedData>` return performs. Internally this
/// funnels into `ExternalPtr::collect_into_r_list`, which allocates each
/// `EXTPTRSXP` directly into the already-protected destination list; under
/// `gctorture(TRUE)` every per-element allocation forces a full GC, so a
/// missing root on the list (or an element stored before rooting) would leave
/// earlier elements collected and the readback would see a null
/// `R_ExternalPtrAddr`.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_vec_class_return() {
    use miniextendr_api::externalptr::ExternalPtr;

    let n: usize = 24;

    let values: Vec<SharedData> = (0..n)
        .map(|i| SharedData {
            x: i as f64,
            y: (i * 2) as f64,
            label: format!("vec-{i}"),
        })
        .collect();

    // The production `-> Vec<Class>` conversion: IntoR for Vec<SharedData>.
    let list = values.into_sexp();

    // Honest, allocation-free readback: a collected element has a null
    // `R_ExternalPtrAddr`, so `wrap_sexp` returns `None`.
    assert_eq!(list.len(), n, "Vec<Class> IntoR produced wrong length");
    for i in 0..n {
        let elt = list.vector_elt(i as isize);
        let reread = unsafe { ExternalPtr::<SharedData>::wrap_sexp(elt) }
            .expect("Vec<Class> list element was collected (R_ExternalPtrAddr is null)");
        assert_eq!(reread.borrow().get_x(), i as f64);
        assert_eq!(reread.borrow().get_label(), format!("vec-{i}"));
    }
}

/// Read back each live pointer across the intervening allocations and
/// missing entries of a `Vec<Option<Class>>` return (#1374).
#[miniextendr(noexport)]
pub fn gc_stress_vec_option_class_return() {
    use miniextendr_api::{ExternalPtr, TryFromSexp};

    let values: Vec<_> = (0..24)
        .map(|i| (i % 3 != 0).then(|| SharedData::new(f64::from(i), 0.0, format!("item-{i}"))))
        .collect();
    let list = unsafe { OwnedProtect::new(values.into_sexp()) };
    let items = Vec::<Option<ExternalPtr<SharedData>>>::try_from_sexp(list.get()).unwrap();
    assert_eq!(items.len(), 24);
    for (i, item) in items.iter().enumerate() {
        assert_eq!(item.is_none(), i % 3 == 0);
        if let Some(ptr) = item {
            assert_eq!(ptr.borrow().get_label(), format!("item-{i}"));
        }
    }
}

/// Exercise `Vec<Option<collection>>` conversions under GC pressure.
///
/// Allocates `Vec<Option<Vec<i32>>>`, `Vec<Option<HashSet<String>>>`, and
/// `Vec<Option<BTreeSet<i32>>>` and converts each to SEXP, verifying that the
/// `OwnedProtect` in `vec_option_of_into_r_to_list` keeps the outer list live
/// across inner `into_sexp()` calls.
#[miniextendr(noexport)]
pub fn gc_stress_vec_option_collection() {
    // Vec<Option<Vec<i32>>>: mix of Some and None
    let vec_opt: Vec<Option<Vec<i32>>> = vec![
        Some(vec![1, 2, 3]),
        None,
        Some(vec![4, 5]),
        None,
        Some(vec![]),
    ];
    let _ = vec_opt.into_sexp();

    // Vec<Option<HashSet<String>>>: some with multiple strings, some None
    let hs_opt: Vec<Option<HashSet<String>>> = vec![
        Some(["a", "b", "c"].iter().map(|s| s.to_string()).collect()),
        None,
        Some(["d"].iter().map(|s| s.to_string()).collect()),
    ];
    let _ = hs_opt.into_sexp();

    // Vec<Option<BTreeSet<i32>>>: sorted elements, some None
    let bt_opt: Vec<Option<BTreeSet<i32>>> = vec![
        Some([3, 1, 2].iter().copied().collect()),
        None,
        Some([5, 4].iter().copied().collect()),
    ];
    let _ = bt_opt.into_sexp();
}

/// Exercise `Vec<Option<&str>>` and `Vec<Option<&[T]>>` conversions under GC pressure.
///
/// Allocates STRSXP + list-column SEXPs with interleaved None/Some values to verify
/// PROTECT discipline across string and slice allocations.
#[miniextendr(noexport)]
pub fn gc_stress_vec_option_borrowed() {
    // Vec<Option<&str>>: STRSXP with NA_character_
    let another = String::from("héllo");
    let str_opt = vec![
        Some("héllo"),
        Some("héllo"),
        Some(another.as_str()),
        None,
        Some(""),
        Some(""),
        Some("world"),
    ];
    let strings = unsafe { OwnedProtect::new(str_opt.clone().into_sexp()) };
    unsafe { miniextendr_api::sys::R_gc() };
    for (i, expected) in str_opt.into_iter().enumerate() {
        let i = isize::try_from(i).unwrap();
        let cached = expected.map_or_else(SEXP::na_string, SEXP::charsxp);
        assert_eq!(strings.get().string_elt(i), cached);
    }

    // Vec<Option<&[f64]>>: list-column, NULL for None
    let a: &[f64] = &[1.0, 2.0, 3.0];
    let b: &[f64] = &[4.0];
    let slice_opt: Vec<Option<&[f64]>> = vec![Some(a), None, Some(b), None];
    let _ = slice_opt.into_sexp();

    // Vec<Option<&[String]>>: list-column (character vector per row)
    let sa: Vec<String> = vec!["x".to_string(), "y".to_string()];
    let sb: Vec<String> = vec!["z".to_string()];
    let str_slice_opt: Vec<Option<&[String]>> =
        vec![Some(sa.as_slice()), None, Some(sb.as_slice())];
    let _ = str_slice_opt.into_sexp();
}

/// The checked handle is the only root between creation and return.
#[miniextendr(noexport)]
pub fn gc_stress_altrep_handle() -> miniextendr_api::AltrepSexp {
    use miniextendr_api::{Altrep, AltrepSexp, TryFromSexp};
    let x = AltrepSexp::try_from(Altrep(vec![Some(7), None, Some(i32::MIN)])).unwrap();
    let held = AltrepSexp::try_from_sexp(x.as_sexp()).unwrap();
    drop(x);
    unsafe { miniextendr_api::sys::R_gc() };
    assert_eq!(held.as_sexp().real_elt(2), f64::from(i32::MIN));
    held
}

/// Exercise the string ALTREP element cache (data2) under GC pressure.
///
/// Fills the cache one slot at a time through `Elt`, writes a value and an NA
/// through `Set_elt`, then fills the rest through `Dataptr`. Every CHARSXP the
/// cache hands out must stay reachable from the vector across the allocations
/// in between. Returns the vector: `"written"`, `NA`, then `cache-<i>` for
/// `i` in `2..256`, with `NA` where `i % 5 == 0`.
#[miniextendr(noexport)]
pub fn gc_stress_altrep_string_cache() -> SEXP {
    use miniextendr_api::altrep_traits::{AltString, AltVec};
    type Data = Vec<Option<String>>;

    let values: Data = (0..256)
        .map(|i| (i % 5 != 0).then(|| format!("cache-{i}")))
        .collect();
    let x = unsafe { OwnedProtect::new(miniextendr_api::Altrep(values).into_sexp()) };
    let _ = <Data as AltString>::elt(x.get(), 0);
    let written = unsafe { OwnedProtect::new(SEXP::charsxp("written")) };
    <Data as AltString>::set_elt(x.get(), 0, written.get());
    <Data as AltString>::set_elt(x.get(), 1, SEXP::na_string());
    // Rehash the edits while sparse, then request the contiguous buffer.
    for i in (2..256).step_by(17) {
        let _ = <Data as AltString>::elt(x.get(), i);
    }
    let _ = <Data as AltVec>::dataptr(x.get(), false);
    x.get()
}

#[derive(Clone, miniextendr_api::AltrepString)]
#[altrep(manual, duplicate = "clone", class = "GcStressCloneCache")]
struct GcStressCloneCache(Vec<Option<String>>);

impl miniextendr_api::altrep_data::AltrepLen for GcStressCloneCache {
    fn altrep_len(&self) -> usize {
        self.0.len()
    }
}
impl miniextendr_api::altrep_data::AltStringData for GcStressCloneCache {
    fn elt(&self, i: usize) -> Option<&str> {
        self.0[i].as_deref()
    }
}

/// Exercise `duplicate = "clone"` over a string ALTREP cache under GC pressure.
///
/// Duplicates a partly filled cache (still-empty C NULL slots), writes a value
/// and an NA into the copy through `Set_elt`, fills it through `Dataptr`, then
/// duplicates again: the copy's data2, not the original Rust values, wins.
/// Returns the second copy, which is still ALTREP: `"written"`, `NA`, then
/// `cache-<i>` for `i` in `2..24`, with `NA` where `i % 5 == 0`.
#[miniextendr(noexport)]
pub fn gc_stress_altrep_clone_cache() -> SEXP {
    use miniextendr_api::altrep_traits::{AltString, AltVec};
    type Data = GcStressCloneCache;

    // Reach both sides of a page boundary and a short final page under
    // gctorture, then edit the duplicate without changing the source.
    let mut sparse = vec![None; 1025];
    sparse[511] = Some("left".into());
    sparse[1024] = Some("last".into());
    unsafe {
        let source = OwnedProtect::new(GcStressCloneCache(sparse).into_sexp());
        let last = <Data as AltString>::elt(source.get(), 1024);
        assert_eq!(
            <Data as AltString>::elt(source.get(), 512),
            SEXP::na_string()
        );
        let left = <Data as AltString>::elt(source.get(), 511);
        let copy = OwnedProtect::new(miniextendr_api::sys::Rf_duplicate(source.get()));
        <Data as AltString>::set_elt(copy.get(), 1024, SEXP::na_string());
        assert_eq!(<Data as AltString>::elt(source.get(), 1024), last);
        assert_eq!(
            <Data as AltString>::elt(copy.get(), 1024),
            SEXP::na_string()
        );
        assert_eq!(<Data as AltString>::elt(copy.get(), 511), left);
    }

    let values: Vec<Option<String>> = (0..24)
        .map(|i| (i % 5 != 0).then(|| format!("cache-{i}")))
        .collect();
    let x = unsafe { OwnedProtect::new(GcStressCloneCache(values).into_sexp()) };
    for i in (0..24).step_by(3) {
        let _ = <Data as AltString>::elt(x.get(), i);
    }
    let x = unsafe { OwnedProtect::new(miniextendr_api::sys::Rf_duplicate(x.get())) };
    let written = unsafe { OwnedProtect::new(SEXP::charsxp("written")) };
    <Data as AltString>::set_elt(x.get(), 0, written.get());
    <Data as AltString>::set_elt(x.get(), 1, SEXP::na_string());
    let _ = <Data as AltVec>::dataptr(x.get(), false);
    unsafe { miniextendr_api::sys::Rf_duplicate(x.get()) }
}

/// Duplicate a partial string snapshot, then write both sides under GC pressure.
#[miniextendr(noexport)]
pub fn gc_stress_altrep_snapshot() -> SEXP {
    use crate::altrep_shared_slice_tests::{WordSnapshot, altrep_word_snapshot};
    use miniextendr_api::altrep_traits::AltString;

    unsafe {
        let x = OwnedProtect::new(altrep_word_snapshot().into_sexp());
        <WordSnapshot as AltString>::elt(x.get(), 0);
        let y = OwnedProtect::new(miniextendr_api::sys::Rf_duplicate(x.get()));
        <WordSnapshot as AltString>::set_elt(x.get(), 0, SEXP::na_string());
        <WordSnapshot as AltString>::set_elt(y.get(), 1, SEXP::na_string());
        y.get()
    }
}

/// Drive the allocating ALTREP bridges of classes with a non-default
/// native-read guard under GC pressure, through R's own entry points: a
/// materializing `Dataptr` (`rust_unwind`), then string `Elt`, `Set_elt` and
/// `Duplicate` (`unsafe`). Returns `list(ints, strings)`: 64 sevens, and the
/// duplicated strings `"written"`, `s1` ... `s31`.
#[miniextendr(noexport)]
pub fn gc_stress_altrep_guarded_bridges() -> SEXP {
    use crate::altrep_ownership_tests::{RustUnwindInts, UnsafeStrings};
    use miniextendr_api::sys;

    unsafe {
        let ints = OwnedProtect::new(RustUnwindInts { len: 64, value: 7 }.into_sexp());
        let _ = sys::DATAPTR_RO(ints.get());
        let strings: Vec<String> = (0..32).map(|i| format!("s{i}")).collect();
        let strings = OwnedProtect::new(UnsafeStrings(strings).into_sexp());
        for i in 0..32 {
            let _ = sys::STRING_ELT(strings.get(), i);
        }
        let written = OwnedProtect::new(SEXP::charsxp("written"));
        sys::SET_STRING_ELT(strings.get(), 0, written.get());
        let copy = OwnedProtect::new(sys::Rf_duplicate(strings.get()));
        let out = OwnedProtect::new(sys::Rf_allocVector(SEXPTYPE::VECSXP, 2));
        out.get().set_vector_elt(0, ints.get());
        out.get().set_vector_elt(1, copy.get());
        let names = OwnedProtect::new(vec!["ints", "strings"].into_sexp());
        sys::Rf_setAttrib(out.get(), sys::R_NamesSymbol, names.get());
        out.get()
    }
}

/// A generated data1 handle keeps its owner alive after its ALTREP is released.
#[miniextendr(noexport)]
pub fn gc_stress_altrep_checked_borrow() -> i32 {
    use crate::altrep_ownership_tests::{RustUnwindInts, RustUnwindIntsRef};
    use miniextendr_api::TryFromSexp;

    unsafe {
        let handle = {
            let x = OwnedProtect::new(RustUnwindInts { len: 1, value: 37 }.into_sexp());
            RustUnwindIntsRef::try_from_sexp(x.get()).unwrap()
        };
        miniextendr_api::sys::R_gc();
        handle.borrow().value
    }
}

/// Root R values only through ALTREP data1 sidecar slots.
///
/// A writable `Dataptr` copies into data2, so a write through it leaves the
/// source alone; then a second vector, whose source is unprotected once it
/// is built, survives a collection; then a clone-policy copy, the only root
/// of its sidecar once the original is unprotected, survives one too. No
/// arguments, for the no-arg gctorture sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_altrep_sidecar() {
    use crate::altrep_sidecar_tests::{
        SidecarVector, altrep_cloned_sidecar_ints, altrep_cloned_sidecar_tag, make_sidecar_altrep,
    };
    use miniextendr_api::altrep_traits::{AltInteger, AltVec, Altrep};
    use miniextendr_api::{RNativeType, TryFromSexp};
    unsafe {
        let values = OwnedProtect::new(vec![3_i32, 5, 8].into_sexp());
        let x = OwnedProtect::new(make_sidecar_altrep(values.get()).into_sexp());
        assert!(SidecarVector::dataptr_or_null(x.get()).is_null());
        assert_eq!(SidecarVector::length(x.get()), 3);
        let pointer = SidecarVector::dataptr(x.get(), true).cast::<i32>();
        *pointer.add(1) = 99;
        assert_eq!(SidecarVector::elt(x.get(), 1), 99);
        assert_eq!(i32::elt(values.get(), 1), 5);
        drop(x);
        // This owner now provides the only root for its newly allocated source.
        let x = OwnedProtect::new({
            let values = OwnedProtect::new(vec![11_i32, 13, 17].into_sexp());
            // Pop the source guard before protecting the returned ALTREP;
            // no allocation occurs between returning it and PROTECT.
            make_sidecar_altrep(values.get()).into_sexp()
        });
        miniextendr_api::sys::R_gc();
        assert_eq!(Vec::<i32>::try_from_sexp(x.get()).unwrap(), [11, 13, 17]);
        drop(x);
        drop(values);
        let copy = OwnedProtect::new({
            let original = OwnedProtect::new({
                let tag = OwnedProtect::new(vec!["shared tag"].into_sexp());
                altrep_cloned_sidecar_ints(vec![1, 2], tag.get()).into_sexp()
            });
            miniextendr_api::sys::Rf_duplicate(original.get())
        });
        miniextendr_api::sys::R_gc();
        let tag = altrep_cloned_sidecar_tag(copy.get());
        assert_eq!(Vec::<String>::try_from_sexp(tag).unwrap(), ["shared tag"]);
        assert_eq!(Vec::<i32>::try_from_sexp(copy.get()).unwrap(), [1, 2]);
    }
}

/// Datetime list-columns retain their classes and their nullable cells.
#[cfg(all(feature = "jiff", feature = "time"))]
#[miniextendr(noexport)]
pub fn gc_stress_dataframe_datetime_collections() {
    use crate::dataframe_datetime_tests::{
        df_datetime_batches, df_datetime_collections, df_datetime_collections_roundtrip,
    };

    let frame = df_datetime_collections(true);
    let restored = df_datetime_collections_roundtrip(frame);
    assert_eq!(restored.nrow(), 3);
    assert_eq!(df_datetime_batches().nrow(), 3);
}

/// Scatter optional nested rows and read their dense sub-frames under GC.
#[miniextendr(noexport)]
pub fn gc_stress_dataframe_optional_rows() {
    use crate::dataframe_struct_flatten_test::{
        flat_optional_presence, flat_optional_roundtrip, flat_optional_rows,
    };
    let frame = flat_optional_rows(3, false, true);
    let restored = flat_optional_roundtrip(frame);
    assert_eq!(
        flat_optional_presence(restored),
        [Some(true), None, Some(false)]
    );
}

/// Exercise map-field `Vec<Vec<K>>` / `Vec<Vec<V>>` column codegen under GC pressure.
///
/// Synthesizes realistic `HashMapEvent` and `BTreeMapEvent` rows and drives both
/// the companion's `From` (align) and `into_dataframe_split` (per-variant partition) paths.
/// The generated list must keep each keys column rooted while the
/// corresponding values column is converted.
#[miniextendr(noexport)]
pub fn gc_stress_dataframe_map() {
    // HashMap align path — multiple variants, multiple rows, includes empty map.
    let hm_rows = vec![
        HashMapEvent::Tally {
            label: "a".into(),
            tally: HashMap::from([
                ("x".to_string(), 1i32),
                ("y".to_string(), 2i32),
                ("z".to_string(), 3i32),
            ]),
        },
        HashMapEvent::Empty { label: "b".into() },
        HashMapEvent::Tally {
            label: "c".into(),
            tally: HashMap::new(), // empty map → Some(vec![]) in both columns
        },
        HashMapEvent::Tally {
            label: "d".into(),
            tally: HashMap::from([("p".to_string(), 10i32)]),
        },
        HashMapEvent::Empty { label: "e".into() },
    ];
    let _ = HashMapEventDataFrame::from(hm_rows.clone());
    let _ = hm_rows.into_dataframe_split();

    // BTreeMap align path — same shape, sorted key order exercised.
    let bt_rows = vec![
        BTreeMapEvent::Tally {
            label: "a".into(),
            tally: BTreeMap::from([
                ("z".to_string(), 3i32),
                ("a".to_string(), 1i32),
                ("m".to_string(), 2i32),
            ]),
        },
        BTreeMapEvent::Empty { label: "b".into() },
        BTreeMapEvent::Tally {
            label: "c".into(),
            tally: BTreeMap::new(), // empty map
        },
        BTreeMapEvent::Tally {
            label: "d".into(),
            tally: BTreeMap::from([("q".to_string(), 99i32)]),
        },
        BTreeMapEvent::Empty { label: "e".into() },
    ];
    let _ = BTreeMapEventDataFrame::from(bt_rows.clone());
    let _ = bt_rows.into_dataframe_split();
}

/// Exercise struct-field DataFrameRow flatten + as_list paths under GC pressure.
///
/// Allocates `StructFlattenEvent` and `StructListEvent` rows, calls both
/// the companion's `From` (align) and `into_dataframe_split`, and converts to SEXP,
/// verifying that `ProtectScope` keeps inner column SEXPs live across scatter
/// allocations.  No arguments required — suitable for the fast gctorture sweep.
#[miniextendr(noexport)]
pub fn gc_stress_dataframe_struct() {
    use miniextendr_api::into_r::IntoR as _;

    // Flatten path: struct-typed field expands to prefixed columns.
    let flatten_rows = vec![
        StructFlattenEvent::Located {
            id: 1,
            origin: Point { x: 1.0, y: 2.0 },
        },
        StructFlattenEvent::Other { id: 2 },
        StructFlattenEvent::Located {
            id: 3,
            origin: Point { x: 3.0, y: 4.0 },
        },
        StructFlattenEvent::Other { id: 4 },
    ];
    let _ = StructFlattenEventDataFrame::from(flatten_rows.clone()).into_sexp();
    let _ = flatten_rows.into_dataframe_split().into_sexp();

    // as_list path: struct-typed field kept as opaque list-column.
    let list_rows = vec![
        StructListEvent::Located {
            id: 1,
            origin: Point { x: 1.0, y: 2.0 },
        },
        StructListEvent::Other { id: 2 },
        StructListEvent::Located {
            id: 3,
            origin: Point { x: 5.0, y: 6.0 },
        },
        StructListEvent::Other { id: 4 },
    ];
    let _ = StructListEventDataFrame::from(list_rows.clone()).into_sexp();
    let _ = list_rows.into_dataframe_split().into_sexp();
}

/// Exercise nested-enum field DataFrameRow flatten + as_factor + as_list paths
/// under GC pressure.
///
/// Drives both the companion's `From` (align) and `into_dataframe_split` paths for all
/// three nested-enum field modes. No arguments — suitable for the fast gctorture
/// sweep.
#[miniextendr(noexport)]
pub fn gc_stress_dataframe_nested_enum() {
    use miniextendr_api::into_r::IntoR as _;

    // Flatten path: nested payload-bearing DataFrameRow enum expands to prefixed columns.
    // Uses Status (Ok / Err { code }) so status_variant + status_code columns are exercised.
    let flatten_rows = vec![
        NestedFlattenEvent::Tracked {
            id: 1,
            status: Status::Ok,
        },
        NestedFlattenEvent::Other { id: 2 },
        NestedFlattenEvent::Tracked {
            id: 3,
            status: Status::Err { code: 404 },
        },
        NestedFlattenEvent::Other { id: 4 },
    ];
    let _ = NestedFlattenEventDataFrame::from(flatten_rows.clone()).into_sexp();
    let _ = flatten_rows.into_dataframe_split().into_sexp();

    // as_factor path: unit-only enum field stored as factor column.
    let factor_rows = vec![
        NestedFactorEvent::Move {
            id: 1,
            dir: Direction::North,
        },
        NestedFactorEvent::Stop { id: 2 },
        NestedFactorEvent::Move {
            id: 3,
            dir: Direction::East,
        },
        NestedFactorEvent::Stop { id: 4 },
    ];
    let _ = NestedFactorEventDataFrame::from(factor_rows.clone()).into_sexp();
    let _ = factor_rows.into_dataframe_split().into_sexp();

    // as_list path: enum field kept as opaque list-column.
    let list_rows = vec![
        NestedListEvent::Move {
            id: 1,
            dir: Direction::South,
        },
        NestedListEvent::Stop { id: 2 },
        NestedListEvent::Move {
            id: 3,
            dir: Direction::West,
        },
        NestedListEvent::Stop { id: 4 },
    ];
    let _ = NestedListEventDataFrame::from(list_rows.clone()).into_sexp();
    let _ = list_rows.into_dataframe_split().into_sexp();

    // Status is already exercised via NestedFlattenEvent above.
}

// region: enum DataFrameRow split / align partitions validated in Rust (#1748)
//
// The fixtures above discard their results, so a partition reaped while the
// next one was being built went unnoticed: nothing read its class or
// row.names. These read every partition back while the result is still rooted
// and panic on a mismatch, which the no-arg sweep reports as a failure.

/// Look up the partition `name` of an `into_dataframe_split()` result and check
/// that it is a `data.frame` with `nrow` rows and exactly the columns `cols`.
fn expect_split_partition(
    split: SEXP,
    name: &str,
    nrow: usize,
    cols: &[&str],
) -> miniextendr_api::dataframe::DataFrame {
    assert_eq!(
        split.type_of(),
        SEXPTYPE::VECSXP,
        "split result is not a list"
    );
    let names = split.get_names();
    let idx = (0..split.len() as isize)
        .find(|&i| names.string_elt_str(i) == Some(name))
        .unwrap_or_else(|| panic!("split result has no `{name}` partition"));
    expect_data_frame(split.vector_elt(idx), name, nrow, cols)
}

/// Check that `sexp` is a `data.frame` with `nrow` rows and exactly the columns
/// `cols` (in order); `what` names it in the panic message.
fn expect_data_frame(
    sexp: SEXP,
    what: &str,
    nrow: usize,
    cols: &[&str],
) -> miniextendr_api::dataframe::DataFrame {
    let df = miniextendr_api::dataframe::DataFrame::from_sexp(sexp)
        .unwrap_or_else(|e| panic!("`{what}` is not a data.frame: {e}"));
    assert_eq!(df.nrow(), nrow, "`{what}` has the wrong row count");
    assert_eq!(
        df.names().expect("text column names"),
        cols,
        "`{what}` has the wrong columns"
    );
    df
}

/// Split a multi-variant enum (three named variants, plus a unit-variant enum)
/// and validate every partition under GC pressure (#1748).
///
/// Each partition is built while the earlier ones wait for the outer list, so
/// an unrooted partition is reaped by the next one's allocations and comes back
/// classless or as some other object. Returns the `EventRow` split.
#[miniextendr(noexport)]
pub fn gc_stress_dataframe_split_multi_variant() -> SEXP {
    use crate::dataframe_examples::{EventRow, UnitStatus};

    let rows: Vec<EventRow> = (0..12i64)
        .map(|i| match i % 3 {
            0 => EventRow::Click {
                id: i,
                x: i as f64,
                y: i as f64 * 2.0,
            },
            1 => EventRow::Impression {
                id: i,
                slot: format!("slot_{i}"),
            },
            _ => EventRow::Error {
                id: i,
                code: 400 + i as i32,
                message: format!("error {i}"),
            },
        })
        .collect();
    // SAFETY: R main thread; the result is rooted before anything else allocates.
    let split = unsafe { OwnedProtect::new(rows.into_dataframe_split().into_sexp()) };
    let s = split.get();
    let click = expect_split_partition(s, "click", 4, &["id", "x", "y"]);
    assert_eq!(
        click.column::<Vec<f64>>("x").unwrap(),
        Some(vec![0.0, 3.0, 6.0, 9.0])
    );
    let impression = expect_split_partition(s, "impression", 4, &["id", "slot"]);
    assert_eq!(
        impression.column::<Vec<String>>("slot").unwrap(),
        Some(vec![
            "slot_1".to_string(),
            "slot_4".to_string(),
            "slot_7".to_string(),
            "slot_10".to_string(),
        ])
    );
    let error = expect_split_partition(s, "error", 4, &["id", "code", "message"]);
    assert_eq!(
        error.column::<Vec<i32>>("code").unwrap(),
        Some(vec![402, 405, 408, 411])
    );

    // Unit + named variants: the unit partition is a 0-column frame.
    let unit_rows = vec![
        UnitStatus::Active,
        UnitStatus::Pending { id: 7 },
        UnitStatus::Active,
        UnitStatus::Pending { id: 8 },
        UnitStatus::Active,
    ];
    // SAFETY: as above.
    let unit_split = unsafe { OwnedProtect::new(unit_rows.into_dataframe_split().into_sexp()) };
    expect_split_partition(unit_split.get(), "active", 3, &[]);
    let pending = expect_split_partition(unit_split.get(), "pending", 2, &["id"]);
    assert_eq!(pending.column::<Vec<i32>>("id").unwrap(), Some(vec![7, 8]));
    drop(unit_split);

    s
}

/// Split and align an enum whose `status: Status` field flattens a nested
/// payload enum into `status_variant` / `status_code`, and validate both
/// results under GC pressure (#1748).
///
/// The split partitions go through the nested-companion column path; the
/// aligned frame scatters the inner columns back to the full row count, which
/// allocates once per inner column. Returns the split.
///
/// The row counts are chosen for R's small-vector size classes: the `other`
/// partition's first column (6 integers) is the size of the `tracked` frame
/// (3 columns), so a reaped `tracked` is reused at once and the check sees it.
#[miniextendr(noexport)]
pub fn gc_stress_dataframe_split_nested_flatten() -> SEXP {
    let mut rows = vec![
        NestedFlattenEvent::Tracked {
            id: 0,
            status: Status::Ok,
        },
        NestedFlattenEvent::Tracked {
            id: 1,
            status: Status::Err { code: 401 },
        },
    ];
    rows.extend((2..8i32).map(|id| NestedFlattenEvent::Other { id }));

    // SAFETY: R main thread; each result is rooted before anything else allocates.
    let aligned =
        unsafe { OwnedProtect::new(NestedFlattenEventDataFrame::from(rows.clone()).into_sexp()) };
    let df = expect_data_frame(
        aligned.get(),
        "aligned frame",
        8,
        &["_type", "id", "status_variant", "status_code"],
    );
    let mut variants = vec![Some("Ok".to_string()), Some("Err".to_string())];
    variants.resize(8, None);
    assert_eq!(
        df.column::<Vec<Option<String>>>("status_variant").unwrap(),
        Some(variants)
    );
    let mut codes = vec![None, Some(401)];
    codes.resize(8, None);
    assert_eq!(
        df.column::<Vec<Option<i32>>>("status_code").unwrap(),
        Some(codes)
    );
    drop(aligned);

    // SAFETY: as above.
    let split = unsafe { OwnedProtect::new(rows.into_dataframe_split().into_sexp()) };
    let s = split.get();
    let tracked = expect_split_partition(s, "tracked", 2, &["id", "status_variant", "status_code"]);
    assert_eq!(
        tracked.column::<Vec<String>>("status_variant").unwrap(),
        Some(vec!["Ok".to_string(), "Err".to_string()])
    );
    assert_eq!(
        tracked.column::<Vec<Option<i32>>>("status_code").unwrap(),
        Some(vec![None, Some(401)])
    );
    let other = expect_split_partition(s, "other", 6, &["id"]);
    assert_eq!(
        other.column::<Vec<i32>>("id").unwrap(),
        Some((2..8).collect())
    );
    s
}

/// Check a list-column of `Point`-shaped cells: `Some(v)` must be
/// `list(x = v, y = v + 0.5)` and `None` must be `NULL`.
fn expect_point_cells(col: SEXP, cells: &[Option<f64>], what: &str) {
    assert_eq!(col.type_of(), SEXPTYPE::VECSXP, "{what}: not a list-column");
    assert_eq!(col.len(), cells.len(), "{what}: wrong length");
    for (i, expected) in cells.iter().enumerate() {
        let cell = col.vector_elt(i as isize);
        let Some(v) = *expected else {
            assert!(cell.is_nil(), "{what}[{i}]: expected NULL");
            continue;
        };
        // SAFETY: `cell` is a VECSXP element of a rooted list-column.
        let cell = unsafe { miniextendr_api::list::List::from_raw(cell) };
        assert_eq!(
            cell.get_named::<f64>("x").unwrap(),
            Some(v),
            "{what}[{i}]$x"
        );
        assert_eq!(
            cell.get_named::<f64>("y").unwrap(),
            Some(v + 0.5),
            "{what}[{i}]$y"
        );
    }
}

/// Split and align an enum with a `#[dataframe(as_list)]` struct field and
/// validate every list-column cell under GC pressure (#1748).
///
/// Each cell is its own freshly allocated R list, so the cells built first
/// must stay rooted while the later ones allocate. Returns the split.
#[miniextendr(noexport)]
pub fn gc_stress_dataframe_split_as_list() -> SEXP {
    let located = |i: i32| i % 4 != 3;
    let rows: Vec<StructListEvent> = (0..8i32)
        .map(|i| {
            if located(i) {
                StructListEvent::Located {
                    id: i,
                    origin: Point {
                        x: f64::from(i),
                        y: f64::from(i) + 0.5,
                    },
                }
            } else {
                StructListEvent::Other { id: i }
            }
        })
        .collect();
    let cells: Vec<Option<f64>> = (0..8).map(|i| located(i).then_some(f64::from(i))).collect();

    // SAFETY: R main thread; each result is rooted before anything else allocates.
    let aligned =
        unsafe { OwnedProtect::new(StructListEventDataFrame::from(rows.clone()).into_sexp()) };
    let df = expect_data_frame(
        aligned.get(),
        "aligned frame",
        8,
        &["_type", "id", "origin"],
    );
    expect_point_cells(
        df.column_raw("origin").expect("origin column"),
        &cells,
        "aligned origin",
    );
    drop(aligned);

    // SAFETY: as above.
    let split = unsafe { OwnedProtect::new(rows.into_dataframe_split().into_sexp()) };
    let s = split.get();
    let located_df = expect_split_partition(s, "located", 6, &["id", "origin"]);
    let located_cells: Vec<Option<f64>> = cells.iter().copied().filter(Option::is_some).collect();
    expect_point_cells(
        located_df.column_raw("origin").expect("origin column"),
        &located_cells,
        "split origin",
    );
    expect_split_partition(s, "other", 2, &["id"]);
    s
}

/// Build a struct `DataFrameRow` frame with a `#[dataframe(as_list)]` struct
/// field and validate every list-column cell under GC pressure (#1748).
///
/// The companion holds the struct values; each cell's R list is built only
/// when the frame is assembled, straight into the rooted column. With the
/// `rayon` feature the parallel companion fill is checked too. Returns the
/// sequential frame.
#[miniextendr(noexport)]
pub fn gc_stress_dataframe_struct_as_list() -> SEXP {
    use crate::dataframe_struct_flatten_test::{FlatAsList, FlatPoint};
    use miniextendr_api::IntoDataFrame as _;

    let rows: Vec<FlatAsList> = (0..8i32)
        .map(|id| FlatAsList {
            id,
            origin: FlatPoint {
                x: f64::from(id),
                y: f64::from(id) + 0.5,
            },
        })
        .collect();
    let cells: Vec<Option<f64>> = (0..8).map(|i| Some(f64::from(i))).collect();

    #[cfg(feature = "rayon")]
    {
        let par = rows
            .clone()
            .into_dataframe_par()
            .expect("gc_stress_dataframe_struct_as_list: into_dataframe_par");
        let df = expect_data_frame(par.as_sexp(), "parallel frame", 8, &["id", "origin"]);
        expect_point_cells(
            df.column_raw("origin").expect("origin column"),
            &cells,
            "parallel origin",
        );
    }

    let built = rows
        .into_dataframe()
        .expect("gc_stress_dataframe_struct_as_list: into_dataframe");
    let df = expect_data_frame(built.as_sexp(), "frame", 8, &["id", "origin"]);
    expect_point_cells(
        df.column_raw("origin").expect("origin column"),
        &cells,
        "origin",
    );
    built.into_sexp()
}
// endregion

// region: enum DataFrameRow split held across the caller's allocations (#1750)

/// Hold `into_dataframe_split()` results across the caller's own R
/// allocations before converting them (#1750).
///
/// #1748 roots each partition while the verb builds the next one; this pins
/// the window *after* the verb returns. A multi-variant and a single-variant
/// split are both held while a second frame is built with `into_dataframe()`
/// and a burst of vectors in the partitions' size classes is allocated. Under
/// `gctorture(TRUE)` every allocation is a full GC, so a partition without a
/// root of its own is reaped and its slot handed back out. Every partition is
/// a rooted `DataFrame` inside the returned `DataFrameShape`; the fixture
/// reads them through the held handles, then converts and checks every
/// partition again, and panics on a mismatch. With the pre-#1750 bare `List`
/// return, this fixture failed every `gctorture(TRUE)` iteration.
///
/// Returns `list(split = <EventRow split>, single = <SingleEvent split>,
/// other = <SimplePerson frame>)`. No arguments — suitable for the fast
/// gctorture no-arg fixture sweep.
#[miniextendr(noexport)]
pub fn gc_stress_dataframe_split_held() -> SEXP {
    use crate::dataframe_examples::{EventRow, SimplePerson, SingleEvent};
    use miniextendr_api::{DataFrameShape, IntoDataFrame as _};

    let rows: Vec<EventRow> = (0..12i64)
        .map(|i| match i % 3 {
            0 => EventRow::Click {
                id: i,
                x: i as f64,
                y: i as f64 * 2.0,
            },
            1 => EventRow::Impression {
                id: i,
                slot: format!("slot_{i}"),
            },
            _ => EventRow::Error {
                id: i,
                code: 400 + i as i32,
                message: format!("error {i}"),
            },
        })
        .collect();
    let singles: Vec<SingleEvent> = (0..4i32)
        .map(|i| SingleEvent::Click {
            x: f64::from(i),
            y: f64::from(i) + 0.5,
        })
        .collect();

    let split = rows.into_dataframe_split();
    let single = singles.into_dataframe_split();

    // The caller's own allocations while both results are held: a second
    // frame, then vectors in the size classes of the partition frames (2- and
    // 3-element lists) and their 4-row columns.
    let other = (0..4i32)
        .map(|i| SimplePerson {
            name: format!("p{i}"),
            age: 20 + i,
        })
        .collect::<Vec<_>>()
        .into_dataframe()
        .expect("gc_stress_dataframe_split_held: into_dataframe");
    for i in 0..32i32 {
        let _ = vec![f64::from(i); 4].into_sexp();
        let _ = vec![f64::from(i); 2].into_sexp();
        let _ = vec![i; 4].into_sexp();
        let _ = (0..4)
            .map(|j| Some(format!("churn_{i}_{j}")))
            .collect::<Vec<_>>()
            .into_sexp();
    }

    // Read through the still-held handles first: each partition's own root
    // kept it alive across the burst…
    let DataFrameShape::PerVariantList(parts) = &split else {
        panic!("gc_stress_dataframe_split_held: expected PerVariantList");
    };
    let names: Vec<&str> = parts.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        ["click", "impression", "error"],
        "gc_stress_dataframe_split_held: partition names"
    );
    for (name, df) in parts {
        assert_eq!(
            df.nrow(),
            4,
            "gc_stress_dataframe_split_held: `{name}` row count"
        );
    }
    let DataFrameShape::Bare(single_df) = &single else {
        panic!("gc_stress_dataframe_split_held: expected Bare");
    };
    assert_eq!(
        single_df.names().expect("text column names"),
        ["x", "y"],
        "gc_stress_dataframe_split_held: single-variant columns"
    );

    // …then convert and check the assembled values.
    // SAFETY: R main thread; each converted value is rooted before the next
    // conversion allocates.
    let split = unsafe { OwnedProtect::new(split.into_sexp()) };
    let single = unsafe { OwnedProtect::new(single.into_sexp()) };
    let other = unsafe { OwnedProtect::new(other.into_sexp()) };

    let s = split.get();
    let click = expect_split_partition(s, "click", 4, &["id", "x", "y"]);
    assert_eq!(
        click.column::<Vec<f64>>("x").unwrap(),
        Some(vec![0.0, 3.0, 6.0, 9.0])
    );
    let impression = expect_split_partition(s, "impression", 4, &["id", "slot"]);
    assert_eq!(
        impression.column::<Vec<String>>("slot").unwrap(),
        Some(vec![
            "slot_1".to_string(),
            "slot_4".to_string(),
            "slot_7".to_string(),
            "slot_10".to_string(),
        ])
    );
    let error = expect_split_partition(s, "error", 4, &["id", "code", "message"]);
    assert_eq!(
        error.column::<Vec<i32>>("code").unwrap(),
        Some(vec![402, 405, 408, 411])
    );
    let single_df = expect_data_frame(single.get(), "single-variant split", 4, &["x", "y"]);
    assert_eq!(
        single_df.column::<Vec<f64>>("y").unwrap(),
        Some(vec![0.5, 1.5, 2.5, 3.5])
    );
    expect_data_frame(other.get(), "other frame", 4, &["name", "age"]);

    // SAFETY: split, single and other are all held by OwnedProtect guards.
    unsafe {
        miniextendr_api::list::List::from_raw_pairs(vec![
            ("split", s),
            ("single", single.get()),
            ("other", other.get()),
        ])
    }
    .into_sexp()
}
// endregion

// region: vctrs, serde_json and raw-tagged objects rooted across allocations (#1759, #1760, #1761)
//
// Each constructor below allocates (a class vector, a CHARSXP, an attribute
// value) while the object it is building or decorating is held only in a Rust
// local. These fixtures build several objects per call, root each one as soon
// as it is returned, then read every value back in Rust and panic on a
// mismatch. The input sizes put the object in the same R small-vector size
// class as the allocation inside the window, so a reaped object is handed
// straight back out and the readback sees it.

/// Number of objects of each kind built per fixture call.
#[cfg(any(feature = "vctrs", feature = "serde_json"))]
const GC_ROOTING_ROUNDS: i32 = 4;

/// Read a character vector back as `Option<&str>` per element.
#[cfg(any(feature = "vctrs", feature = "serde_json"))]
fn read_strings(x: SEXP, what: &str) -> Vec<Option<String>> {
    assert_eq!(
        x.type_of(),
        SEXPTYPE::STRSXP,
        "{what}: not a character vector"
    );
    (0..x.xlength())
        .map(|i| x.string_elt_str(i).map(str::to_string))
        .collect()
}

/// Check that `x` is a character vector equal to `expected`.
#[cfg(any(feature = "vctrs", feature = "serde_json"))]
fn expect_strings(x: SEXP, expected: &[&str], what: &str) {
    let expected: Vec<Option<String>> = expected.iter().map(|s| Some(s.to_string())).collect();
    assert_eq!(read_strings(x, what), expected, "{what}");
}

/// Check that `x` is an integer vector equal to `expected`.
#[cfg(any(feature = "vctrs", feature = "serde_json"))]
fn expect_ints(x: SEXP, expected: &[i32], what: &str) {
    assert_eq!(
        x.type_of(),
        SEXPTYPE::INTSXP,
        "{what}: not an integer vector"
    );
    // SAFETY: INTSXP checked above; `x` is reachable from a rooted object.
    assert_eq!(unsafe { x.as_slice::<i32>() }, expected, "{what}");
}

/// Check that `x` is a double vector equal to `expected`.
#[cfg(any(feature = "vctrs", feature = "serde_json"))]
fn expect_doubles(x: SEXP, expected: &[f64], what: &str) {
    assert_eq!(
        x.type_of(),
        SEXPTYPE::REALSXP,
        "{what}: not a double vector"
    );
    // SAFETY: REALSXP checked above; `x` is reachable from a rooted object.
    assert_eq!(unsafe { x.as_slice::<f64>() }, expected, "{what}");
}

/// Check a vctrs record: `class`, field names, and the length of every field.
#[cfg(feature = "vctrs")]
fn expect_rcrd(x: SEXP, class: &[&str], fields: &[&str], len: isize, what: &str) {
    assert_eq!(x.type_of(), SEXPTYPE::VECSXP, "{what}: not a list");
    expect_strings(x.get_class(), class, &format!("{what} class"));
    expect_strings(x.get_names(), fields, &format!("{what} field names"));
    for (i, field) in fields.iter().enumerate() {
        let i = isize::try_from(i).expect("field index fits isize");
        assert_eq!(
            x.vector_elt(i).xlength(),
            len,
            "{what}${field} has the wrong length"
        );
    }
}

/// Build the rpkg `#[derive(Vctrs)]` fixtures (vctr, record and list_of) and
/// validate each result under GC pressure (#1759).
///
/// `new_vctr`, `new_rcrd` and `new_list_of` build the class vector while the
/// object they decorate is held only in a Rust local. The sizes match the
/// class vector's size class: 2 doubles for the 2-element percent class, 6
/// integers per record field for the 3-element record class, and a 4-element
/// list for the 4-element list_of class. Returns the last round's objects.
#[cfg(feature = "vctrs")]
#[miniextendr(noexport)]
pub fn gc_stress_vctrs_constructors() -> SEXP {
    use crate::vctrs_derive_example::{DerivedIntLists, DerivedPercent, DerivedRational};
    use miniextendr_api::gc_protect::ProtectScope;
    use miniextendr_api::vctrs::IntoVctrs as _;

    // SAFETY: R main thread; every result is protected as soon as it returns.
    let scope = unsafe { ProtectScope::new() };
    let mut built = Vec::new();
    for round in 0..GC_ROOTING_ROUNDS {
        let base = f64::from(round);
        let percent = DerivedPercent::new(vec![base + 0.25, base + 0.5])
            .into_vctrs()
            .expect("gc_stress_vctrs_constructors: percent");
        // SAFETY: as above.
        let percent = unsafe { scope.protect_raw(percent) };

        let n: Vec<i32> = (1..=6).map(|i| i + round).collect();
        let d: Vec<i32> = (2..=7).map(|i| i * (round + 1)).collect();
        let rational = DerivedRational::new(n.clone(), d.clone())
            .expect("gc_stress_vctrs_constructors: equal lengths")
            .into_vctrs()
            .expect("gc_stress_vctrs_constructors: rational");
        // SAFETY: as above.
        let rational = unsafe { scope.protect_raw(rational) };

        let lists = vec![
            vec![round],
            vec![round, round + 1],
            Vec::new(),
            vec![round + 2],
        ];
        let int_lists = DerivedIntLists::new(lists.clone())
            .into_vctrs()
            .expect("gc_stress_vctrs_constructors: int_lists");
        // SAFETY: as above.
        let int_lists = unsafe { scope.protect_raw(int_lists) };

        built.push((round, percent, (rational, n, d), (int_lists, lists)));
    }

    for (round, percent, (rational, n, d), (int_lists, lists)) in &built {
        let what = format!("round {round} percent");
        let base = f64::from(*round);
        expect_doubles(*percent, &[base + 0.25, base + 0.5], &what);
        expect_strings(
            percent.get_class(),
            &["derived_percent", "vctrs_vctr"],
            &format!("{what} class"),
        );

        let what = format!("round {round} rational");
        expect_rcrd(
            *rational,
            &["derived_rational", "vctrs_rcrd", "vctrs_vctr"],
            &["n", "d"],
            6,
            &what,
        );
        expect_ints(rational.vector_elt(0), n, &format!("{what}$n"));
        expect_ints(rational.vector_elt(1), d, &format!("{what}$d"));

        let what = format!("round {round} int_lists");
        assert_eq!(int_lists.type_of(), SEXPTYPE::VECSXP, "{what}: not a list");
        expect_strings(
            int_lists.get_class(),
            &["derived_int_lists", "vctrs_list_of", "vctrs_vctr", "list"],
            &format!("{what} class"),
        );
        expect_ints(
            int_lists.get_attr(SEXP::symbol("ptype")),
            &[],
            &format!("{what} ptype"),
        );
        assert_eq!(int_lists.xlength(), 4, "{what} has the wrong length");
        for (i, expected) in lists.iter().enumerate() {
            let i = isize::try_from(i).expect("element index fits isize");
            expect_ints(int_lists.vector_elt(i), expected, &format!("{what}[[{i}]]"));
        }
    }

    let (_, percent, (rational, ..), (int_lists, _)) = built.last().expect("at least one round");
    // SAFETY: scope holds each record in built.
    unsafe {
        miniextendr_api::list::List::from_raw_pairs(vec![
            ("percent", *percent),
            ("rational", *rational),
            ("int_lists", *int_lists),
        ])
    }
    .as_sexp()
}

/// Run all four jiff `*_vec_to_rcrd` helpers and validate each record under
/// GC pressure (#1759).
///
/// Each helper roots its columns but hands `new_rcrd` a fresh field list,
/// which `new_rcrd` must keep alive while it builds the class vector. The
/// time record's 4-field list shares a size class with the 3-element class
/// vector. Returns the last round's records.
#[cfg(all(feature = "jiff", feature = "vctrs"))]
#[miniextendr(noexport)]
pub fn gc_stress_jiff_rcrd() -> SEXP {
    use miniextendr_api::Span;
    use miniextendr_api::gc_protect::ProtectScope;
    use miniextendr_api::jiff::civil;
    use miniextendr_api::jiff_impl::{
        datetime_vec_to_rcrd, span_vec_to_rcrd, time_vec_to_rcrd, zoned_vec_to_rcrd,
    };

    // SAFETY: R main thread; every result is protected as soon as it returns.
    let scope = unsafe { ProtectScope::new() };
    let zones = ["UTC", "Europe/Paris", "America/New_York"];
    let mut built = Vec::new();
    for round in 0..GC_ROOTING_ROUNDS {
        let r = i64::from(round);
        let spans: Vec<Span> = (1..=3i64)
            .map(|i| Span::new().years(i + r).days(i * 2))
            .collect();
        // SAFETY: as above.
        let span = unsafe { scope.protect_raw(span_vec_to_rcrd(&spans)) };

        let zoned: Vec<miniextendr_api::Zoned> = zones
            .iter()
            .map(|tz| {
                Timestamp::new(1_704_067_200 + r * 3_600, 0)
                    .expect("valid timestamp")
                    .in_tz(tz)
                    .expect("known time zone")
            })
            .collect();
        // SAFETY: as above.
        let zoned_rcrd = unsafe { scope.protect_raw(zoned_vec_to_rcrd(&zoned)) };

        let hour = i8::try_from(round).expect("round fits i8");
        let datetimes: Vec<civil::DateTime> = (1..=3i8)
            .map(|day| civil::date(2024, 1, day).at(hour, 30, 0, 0))
            .collect();
        // SAFETY: as above.
        let datetime = unsafe { scope.protect_raw(datetime_vec_to_rcrd(&datetimes)) };

        let times: Vec<civil::Time> = (0..3i8).map(|m| civil::time(hour, m, 15, 0)).collect();
        // SAFETY: as above.
        let time = unsafe { scope.protect_raw(time_vec_to_rcrd(&times)) };

        built.push((round, span, zoned_rcrd, datetime, time));
    }

    for &(round, span, zoned_rcrd, datetime, time) in &built {
        let what = format!("round {round} span");
        expect_rcrd(
            span,
            &["jiff_span", "vctrs_rcrd", "vctrs_vctr"],
            &[
                "years",
                "months",
                "weeks",
                "days",
                "hours",
                "minutes",
                "seconds",
                "milliseconds",
                "microseconds",
                "nanoseconds",
            ],
            3,
            &what,
        );
        expect_ints(
            span.vector_elt(0),
            &[1 + round, 2 + round, 3 + round],
            &format!("{what}$years"),
        );
        expect_ints(span.vector_elt(3), &[2, 4, 6], &format!("{what}$days"));

        let what = format!("round {round} zoned");
        expect_rcrd(
            zoned_rcrd,
            &["jiff_zoned", "vctrs_rcrd", "vctrs_vctr"],
            &["timestamp", "tz"],
            3,
            &what,
        );
        let ts = 1_704_067_200.0 + f64::from(round) * 3_600.0;
        expect_doubles(
            zoned_rcrd.vector_elt(0),
            &[ts; 3],
            &format!("{what}$timestamp"),
        );
        expect_strings(zoned_rcrd.vector_elt(1), &zones, &format!("{what}$tz"));

        let what = format!("round {round} datetime");
        expect_rcrd(
            datetime,
            &["jiff_datetime", "vctrs_rcrd", "vctrs_vctr"],
            &[
                "year",
                "month",
                "day",
                "hour",
                "minute",
                "second",
                "nanosecond",
            ],
            3,
            &what,
        );
        expect_ints(datetime.vector_elt(2), &[1, 2, 3], &format!("{what}$day"));
        expect_ints(datetime.vector_elt(3), &[round; 3], &format!("{what}$hour"));

        let what = format!("round {round} time");
        expect_rcrd(
            time,
            &["jiff_time", "vctrs_rcrd", "vctrs_vctr"],
            &["hour", "minute", "second", "nanosecond"],
            3,
            &what,
        );
        expect_ints(time.vector_elt(0), &[round; 3], &format!("{what}$hour"));
        expect_ints(time.vector_elt(1), &[0, 1, 2], &format!("{what}$minute"));
    }

    let &(_, span, zoned_rcrd, datetime, time) = built.last().expect("at least one round");
    // SAFETY: scope holds each record in built.
    unsafe {
        miniextendr_api::list::List::from_raw_pairs(vec![
            ("span", span),
            ("zoned", zoned_rcrd),
            ("datetime", datetime),
            ("time", time),
        ])
    }
    .as_sexp()
}

/// Convert JSON objects and mixed arrays holding string scalars and validate
/// every string under GC pressure (#1760).
///
/// Each JSON string becomes a 1-element character vector that has to stay
/// alive while its CHARSXP is created. The strings are six bytes, so each
/// CHARSXP shares R's smallest vector size class with that vector, and they
/// are unique per call so `mkChar` allocates instead of finding them cached.
/// Returns the last round's object, mixed array and scalar.
#[cfg(feature = "serde_json")]
#[miniextendr(noexport)]
pub fn gc_stress_json_scalar_strings() -> SEXP {
    use miniextendr_api::gc_protect::ProtectScope;
    use miniextendr_api::serde_impl::{JsonValue, serde_json};
    use std::sync::atomic::{AtomicU32, Ordering};

    static CALLS: AtomicU32 = AtomicU32::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed) % 0x10_0000;
    let text = |slot: i32| {
        let tag = u8::try_from(slot).expect("slot fits u8") + b'a';
        format!("{}{call:05x}", char::from(tag))
    };

    // SAFETY: R main thread; every result is protected as soon as it returns.
    let scope = unsafe { ProtectScope::new() };
    let mut built = Vec::new();
    for round in 0..GC_ROOTING_ROUNDS {
        let slot = |k: i32| text(round * 6 + k);

        let mut map = serde_json::Map::new();
        map.insert("k1".to_string(), JsonValue::from(slot(0)));
        map.insert("k2".to_string(), JsonValue::from(7));
        map.insert("k3".to_string(), JsonValue::from(slot(1)));
        map.insert("k4".to_string(), JsonValue::from(true));
        map.insert(
            "k5".to_string(),
            JsonValue::Array(vec![
                JsonValue::from(slot(2)),
                JsonValue::from(1.5),
                JsonValue::Null,
            ]),
        );
        let object = JsonValue::Object(map).into_sexp();
        // SAFETY: as above.
        let object = unsafe { scope.protect_raw(object) };

        let array = JsonValue::Array(vec![
            JsonValue::from(slot(3)),
            JsonValue::from(2),
            JsonValue::from(false),
            JsonValue::from(slot(4)),
        ])
        .into_sexp();
        // SAFETY: as above.
        let array = unsafe { scope.protect_raw(array) };

        // SAFETY: as above.
        let scalar = unsafe { scope.protect_raw(JsonValue::from(slot(5)).into_sexp()) };

        built.push((round, object, array, scalar));
    }

    for &(round, object, array, scalar) in &built {
        let slot = |k: i32| text(round * 6 + k);
        let what = format!("round {round} object");
        assert_eq!(object.type_of(), SEXPTYPE::VECSXP, "{what}: not a list");
        expect_strings(
            object.get_names(),
            &["k1", "k2", "k3", "k4", "k5"],
            &format!("{what} names"),
        );
        expect_strings(object.vector_elt(0), &[&slot(0)], &format!("{what}$k1"));
        expect_ints(object.vector_elt(1), &[7], &format!("{what}$k2"));
        expect_strings(object.vector_elt(2), &[&slot(1)], &format!("{what}$k3"));
        let k4 = object.vector_elt(3);
        assert_eq!(k4.type_of(), SEXPTYPE::LGLSXP, "{what}$k4: not logical");
        assert_eq!(k4.logical_elt(0), 1, "{what}$k4");
        let k5 = object.vector_elt(4);
        assert_eq!(k5.type_of(), SEXPTYPE::VECSXP, "{what}$k5: not a list");
        assert_eq!(k5.xlength(), 3, "{what}$k5 has the wrong length");
        expect_strings(k5.vector_elt(0), &[&slot(2)], &format!("{what}$k5[[1]]"));
        expect_doubles(k5.vector_elt(1), &[1.5], &format!("{what}$k5[[2]]"));
        assert!(k5.vector_elt(2).is_nil(), "{what}$k5[[3]]: expected NULL");

        let what = format!("round {round} array");
        assert_eq!(array.type_of(), SEXPTYPE::VECSXP, "{what}: not a list");
        assert_eq!(array.xlength(), 4, "{what} has the wrong length");
        expect_strings(array.vector_elt(0), &[&slot(3)], &format!("{what}[[1]]"));
        expect_ints(array.vector_elt(1), &[2], &format!("{what}[[2]]"));
        let flag = array.vector_elt(2);
        assert_eq!(flag.type_of(), SEXPTYPE::LGLSXP, "{what}[[3]]: not logical");
        assert_eq!(flag.logical_elt(0), 0, "{what}[[3]]");
        expect_strings(array.vector_elt(3), &[&slot(4)], &format!("{what}[[4]]"));

        expect_strings(scalar, &[&slot(5)], &format!("round {round} scalar"));
    }

    let &(_, object, array, scalar) = built.last().expect("at least one round");
    // SAFETY: scope holds each value in built.
    unsafe {
        miniextendr_api::list::List::from_raw_pairs(vec![
            ("object", object),
            ("array", array),
            ("scalar", scalar),
        ])
    }
    .as_sexp()
}

/// `N` words of POD payload for the raw-tagged fixture. A named type gives
/// `std::any::type_name` a long name, so the `mx_raw_type` CHARSXP lands in the
/// same size class (33 to 64 bytes) as the tagged raw vector.
#[cfg(feature = "raw_conversions")]
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(transparent)]
pub struct GcStressRawWords<const N: usize>([u64; N]);

// SAFETY: `#[repr(transparent)]` over `[u64; N]`: no padding, and every bit
// pattern (all zeros included) is a valid value.
#[cfg(feature = "raw_conversions")]
unsafe impl<const N: usize> miniextendr_api::raw_conversions::Zeroable for GcStressRawWords<N> {}
// SAFETY: as above; the type is `Copy + 'static`.
#[cfg(feature = "raw_conversions")]
unsafe impl<const N: usize> miniextendr_api::raw_conversions::Pod for GcStressRawWords<N> {}

/// A built tagged raw vector plus what it must decode to.
#[cfg(feature = "raw_conversions")]
struct RawTaggedCheck {
    what: &'static str,
    sexp: SEXP,
    type_name: &'static str,
    elem_size: usize,
    words: Vec<u64>,
    check_round_trip: fn(SEXP, &[u64]),
}

/// Check one tagged raw vector: type, length, header, payload and the
/// `mx_raw_type` attribute; then decode it through `TryFromSexp`.
#[cfg(feature = "raw_conversions")]
fn expect_raw_tagged(check: &RawTaggedCheck, call: u64) {
    use miniextendr_api::raw_conversions::RawHeader;

    let RawTaggedCheck {
        what,
        sexp,
        type_name,
        elem_size,
        ref words,
        check_round_trip,
    } = *check;
    let payload: Vec<u8> = words.iter().flat_map(|w| w.to_ne_bytes()).collect();
    assert_eq!(sexp.type_of(), SEXPTYPE::RAWSXP, "{what}: not a raw vector");
    // SAFETY: RAWSXP checked above; `sexp` is rooted by the caller.
    let bytes = unsafe { sexp.as_slice::<u8>() };
    assert_eq!(
        bytes.len(),
        RawHeader::SIZE + payload.len(),
        "{what} has the wrong length (call {call})"
    );
    let elem_count = payload.len() / elem_size;
    let mut header = Vec::with_capacity(RawHeader::SIZE);
    header.extend_from_slice(&RawHeader::MAGIC);
    header.extend_from_slice(&RawHeader::VERSION.to_ne_bytes());
    header.extend_from_slice(
        &u32::try_from(elem_size)
            .expect("elem_size fits u32")
            .to_ne_bytes(),
    );
    header.extend_from_slice(
        &u32::try_from(elem_count)
            .expect("elem_count fits u32")
            .to_ne_bytes(),
    );
    assert_eq!(&bytes[..RawHeader::SIZE], &header[..], "{what} header");
    assert_eq!(&bytes[RawHeader::SIZE..], &payload[..], "{what} payload");

    let tag = sexp.get_attr(SEXP::symbol("mx_raw_type"));
    assert_eq!(
        tag.type_of(),
        SEXPTYPE::STRSXP,
        "{what} mx_raw_type: not a character vector"
    );
    assert_eq!(tag.xlength(), 1, "{what} mx_raw_type has the wrong length");
    assert_eq!(tag.string_elt_str(0), Some(type_name), "{what} mx_raw_type");
    check_round_trip(sexp, words);
}

/// Convert `RawTagged` and `RawSliceTagged` values and validate every result
/// under GC pressure (#1761).
///
/// The conversion allocates the raw vector, then the type-name CHARSXP and the
/// 1-element character vector for `mx_raw_type`. Each value is a different
/// type, so its type name is not yet cached and `mkChar` allocates, and each
/// raw vector is 40 to 64 bytes, the size class of that CHARSXP. Returns the
/// last tagged vector built.
#[cfg(feature = "raw_conversions")]
#[miniextendr(noexport)]
pub fn gc_stress_raw_tagged() -> SEXP {
    use miniextendr_api::from_r::TryFromSexp;
    use miniextendr_api::gc_protect::ProtectScope;
    use miniextendr_api::raw_conversions::{RawSliceTagged, RawTagged};
    use std::sync::atomic::{AtomicU64, Ordering};

    fn single<const N: usize>(sexp: SEXP, words: &[u64]) {
        let decoded = RawTagged::<GcStressRawWords<N>>::try_from_sexp(sexp)
            .unwrap_or_else(|e| panic!("RawTagged<{N}> did not decode: {e}"));
        assert_eq!(&decoded.0.0[..], words, "RawTagged<{N}> round trip");
    }
    fn slice<const N: usize>(sexp: SEXP, words: &[u64]) {
        let decoded = RawSliceTagged::<GcStressRawWords<N>>::try_from_sexp(sexp)
            .unwrap_or_else(|e| panic!("RawSliceTagged<{N}> did not decode: {e}"));
        let flat: Vec<u64> = decoded.0.iter().flat_map(|w| w.0).collect();
        assert_eq!(flat, words, "RawSliceTagged<{N}> round trip");
    }
    fn words<const N: usize>(seed: u64) -> [u64; N] {
        std::array::from_fn(|i| {
            seed.wrapping_mul(31)
                .wrapping_add(u64::try_from(i).unwrap())
        })
    }

    static CALLS: AtomicU64 = AtomicU64::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);

    // SAFETY: R main thread; every result is protected as soon as it returns.
    let scope = unsafe { ProtectScope::new() };
    let mut checks = Vec::new();
    macro_rules! tagged {
        ($n:literal) => {{
            let value = GcStressRawWords::<$n>(words::<$n>(call + $n));
            // SAFETY: as above.
            let sexp = unsafe { scope.protect_raw(RawTagged(value).into_sexp()) };
            checks.push(RawTaggedCheck {
                what: concat!("RawTagged<GcStressRawWords<", $n, ">>"),
                sexp,
                type_name: std::any::type_name::<GcStressRawWords<$n>>(),
                elem_size: 8 * $n,
                words: value.0.to_vec(),
                check_round_trip: single::<$n>,
            });
        }};
    }
    macro_rules! slice_tagged {
        ($n:literal, $count:literal) => {{
            let values: Vec<GcStressRawWords<$n>> = (0..$count)
                .map(|k: u64| GcStressRawWords::<$n>(words::<$n>(call + 100 * k)))
                .collect();
            let flat: Vec<u64> = values.iter().flat_map(|w| w.0).collect();
            // SAFETY: as above.
            let sexp = unsafe { scope.protect_raw(RawSliceTagged(values).into_sexp()) };
            checks.push(RawTaggedCheck {
                what: concat!("RawSliceTagged<GcStressRawWords<", $n, ">>"),
                sexp,
                type_name: std::any::type_name::<GcStressRawWords<$n>>(),
                elem_size: 8 * $n,
                words: flat,
                check_round_trip: slice::<$n>,
            });
        }};
    }
    // Header (16 bytes) + payload: 40, 48, 56 and 64 bytes for the singles,
    // 48 bytes for both slices.
    tagged!(3);
    tagged!(4);
    tagged!(5);
    tagged!(6);
    slice_tagged!(1, 4);
    slice_tagged!(2, 2);

    for check in &checks {
        expect_raw_tagged(check, call);
    }
    checks.last().expect("at least one value").sexp
}
// endregion

/// Exercise the native-SEXP ALTREP (`NativeSexpIntAltrep`) under GC pressure.
///
/// Constructs an ALTREP-backed integer vector where `data1` is a plain
/// `INTSXP` (no ExternalPtr).  Exercises both element access (via `Elt`) and
/// the dataptr path (`as.integer`) so that any PROTECT-discipline bug around
/// the `data1` allocation would be caught by `gctorture(TRUE)`.
///
/// No arguments — suitable for the fast gctorture no-arg fixture sweep.
#[miniextendr(noexport)]
pub fn gc_stress_native_sexp_altrep() {
    use crate::native_sexp_altrep_fixture::native_sexp_altrep_new;
    use miniextendr_api::prelude::SexpExt as _;

    // Construct a small ALTREP-backed integer vector.
    let values = vec![10i32, 20, 30, 40, 50];
    let sexp = native_sexp_altrep_new(values);

    // Verify that it is indeed ALTREP.
    assert!(
        sexp.is_altrep(),
        "native_sexp_altrep_new should return an ALTREP SEXP"
    );

    // Force element access (exercises the Elt path) via the SexpExt trait.
    let n = sexp.len();
    assert_eq!(n, 5);
    for i in 0..n {
        let v = sexp.integer_elt(i as isize);
        assert_eq!(v, (i as i32 + 1) * 10);
    }

    // Force the Dataptr path (exercises `AltVec::dataptr`).
    let _ptr = unsafe { miniextendr_api::sys::DATAPTR_RO(sexp) };
}

/// Exercise `Rc<[T]>` / `Arc<[T]>` ALTREP duplication under GC pressure.
///
/// A native `Arc<[i32]>` hands out a writable pointer, is written through it and
/// duplicated: the copy must keep the value at duplication time. An
/// `Rc<[String]>` reads one element and has another written through `Set_elt`,
/// leaving a partial cache (empty slots beside cached and written ones) that
/// `Duplicate` copies slot by slot. Each step allocates, so `gctorture(TRUE)`
/// catches a CHARSXP or cache that is not reachable from its vector.
///
/// No arguments — suitable for the fast gctorture no-arg fixture sweep.
#[miniextendr(noexport)]
pub fn gc_stress_shared_slices() {
    use miniextendr_api::altrep_traits::{AltString, AltVec};
    use miniextendr_api::{Altrep, TryFromSexp};
    use std::rc::Rc;
    use std::sync::Arc;

    unsafe {
        let native = OwnedProtect::new(Altrep(Arc::<[i32]>::from([10, 20])).into_sexp());
        let pointer = <Arc<[i32]> as AltVec>::dataptr(native.get(), true).cast::<i32>();
        *pointer = 77;
        let native_copy = OwnedProtect::new(miniextendr_api::sys::Rf_duplicate(native.get()));
        *pointer = 99;
        assert_eq!(
            Vec::<i32>::try_from_sexp(native_copy.get()).unwrap(),
            [77, 20]
        );

        let strings = OwnedProtect::new(
            Altrep(Rc::<[String]>::from([
                "one".into(),
                "two".into(),
                "three".into(),
            ]))
            .into_sexp(),
        );
        let _ = <Rc<[String]> as AltString>::elt(strings.get(), 2);
        <Rc<[String]> as AltString>::set_elt(strings.get(), 0, SEXP::na_string());
        let copy = OwnedProtect::new(miniextendr_api::sys::Rf_duplicate(strings.get()));
        assert!(copy.get().is_altrep());
        assert_eq!(
            Vec::<Option<String>>::try_from_sexp(copy.get()).unwrap(),
            [None, Some("two".into()), Some("three".into())]
        );
    }
}

/// Exercise `Box<str>` / `Rc<str>` / `Arc<str>` conversions under GC pressure.
///
/// Each owner converts a `Vec<Option<_>>` to an ordinary character vector and
/// to a string ALTREP, which then takes an `NA` through `Set_elt`. Reading
/// either back allocates CHARSXPs, so `gctorture(TRUE)` catches one that is
/// not reachable from its vector or the ALTREP element cache.
///
/// No arguments — suitable for the fast gctorture no-arg fixture sweep.
#[miniextendr(noexport)]
pub fn gc_stress_owned_str() {
    use miniextendr_api::altrep_traits::AltString;
    use miniextendr_api::{Altrep, IntoR, OwnedProtect, SEXP, TryFromSexp};
    use std::rc::Rc;
    use std::sync::Arc;

    macro_rules! check {
        ($owner:ident) => {{
            let values = vec![Some($owner::<str>::from("one")), None];
            let ordinary = unsafe { OwnedProtect::new(values.clone().into_sexp()) };
            assert_eq!(
                Vec::<Option<String>>::try_from_sexp(ordinary.get()).unwrap(),
                [Some("one".into()), None]
            );
            let lazy = unsafe { OwnedProtect::new(Altrep(values).into_sexp()) };
            <Vec<Option<$owner<str>>> as AltString>::set_elt(lazy.get(), 0, SEXP::na_string());
            assert_eq!(
                Vec::<Option<String>>::try_from_sexp(lazy.get()).unwrap(),
                [None, None]
            );
        }};
    }
    check!(Box);
    check!(Rc);
    check!(Arc);
}

/// Exercise `JiffZonedVec` ALTREP construction and element access under GC pressure.
///
/// Constructs a single-timezone `JiffZonedVec` with several `America/New_York`
/// timestamps, converts it to an SEXP via `into_sexp`, and forces element access
/// to verify that both the `into_sexp_altrep` allocation and the `set_posixct_tz`
/// PROTECT path are GC-safe.
///
/// No arguments — suitable for the fast gctorture no-arg fixture sweep.
#[cfg(feature = "jiff")]
#[miniextendr(noexport)]
pub fn gc_stress_jiff_zoned_vec() {
    use miniextendr_api::jiff::tz::TimeZone;

    let tz = TimeZone::get("America/New_York").expect("America/New_York must exist");
    let timestamps = [
        Timestamp::new(1_735_689_600, 0).expect("valid timestamp"), // 2025-01-01 UTC
        Timestamp::new(1_750_000_000, 0).expect("valid timestamp"),
        Timestamp::new(1_760_000_000, 0).expect("valid timestamp"),
    ];
    let data: Vec<miniextendr_api::Zoned> = timestamps
        .iter()
        .map(|ts| ts.to_zoned(tz.clone()))
        .collect::<Vec<_>>();
    let vec = JiffZonedVec::new(data).expect("single-tz JiffZonedVec construction");

    // Convert to SEXP (exercises ALTREP allocation + set_posixct_tz PROTECT path).
    let sexp = vec.into_posixct_sexp();

    // Force element access via the ALTREP Elt path.
    use miniextendr_api::prelude::SexpExt as _;
    let n = sexp.len();
    assert_eq!(n, 3);
    for i in 0..n {
        let _v = sexp.real_elt(i as isize);
    }
}

/// Exercise `array_to_sexp` PROTECT discipline for integer, float, and boolean
/// TOML arrays under GC pressure.
///
/// Constructs `TomlValue::Array` values covering the four homogeneous branches
/// of `array_to_sexp` and converts each to SEXP via `IntoR`, verifying that
/// the `OwnedProtect` guards keep each allocation live across the fill loop.
/// No arguments — suitable for the fast gctorture no-arg fixture sweep.
#[cfg(feature = "toml")]
#[miniextendr(noexport)]
pub fn gc_stress_toml_array() {
    use miniextendr_api::into_r::IntoR as _;
    use miniextendr_api::toml_impl::TomlValue;

    // Integer branch (all fit in i32) → INTSXP
    let int_arr = TomlValue::Array(vec![
        TomlValue::Integer(1),
        TomlValue::Integer(2),
        TomlValue::Integer(i64::from(i32::MAX)),
    ]);
    let _ = int_arr.into_sexp();

    // Integer branch (one value exceeds i32 range) → REALSXP fallback
    let big_int_arr = TomlValue::Array(vec![
        TomlValue::Integer(1),
        TomlValue::Integer(i64::from(i32::MAX) + 1),
        TomlValue::Integer(3),
    ]);
    let _ = big_int_arr.into_sexp();

    // Float branch → REALSXP
    let float_arr = TomlValue::Array(vec![
        TomlValue::Float(1.1),
        TomlValue::Float(2.2),
        TomlValue::Float(3.3),
    ]);
    let _ = float_arr.into_sexp();

    // Boolean branch → LGLSXP
    let bool_arr = TomlValue::Array(vec![
        TomlValue::Boolean(true),
        TomlValue::Boolean(false),
        TomlValue::Boolean(true),
    ]);
    let _ = bool_arr.into_sexp();
}

/// Exercise both generated frame layouts and their first name lookups.
#[miniextendr(noexport)]
pub fn gc_stress_static_dataframe() -> SEXP {
    use miniextendr_api::IntoDataFrame;

    #[derive(miniextendr_api::DataFrameRow)]
    struct Sample {
        id: i32,
        label: String,
    }

    #[derive(miniextendr_api::DataFrameRow)]
    struct Expanded {
        id: i32,
        #[dataframe(expand)]
        values: Vec<i32>,
        weight: f64,
    }

    let fixed = vec![Sample {
        id: 7,
        label: "kept".into(),
    }]
    .into_dataframe()
    .unwrap();
    let expanded = vec![Expanded {
        id: 8,
        values: vec![11, 13, 17],
        weight: 0.5,
    }]
    .into_dataframe()
    .unwrap();
    miniextendr_api::list!(fixed = fixed, expanded = expanded).into_sexp()
}

/// Keep fresh inputs and both levels of list metadata alive on first use.
#[miniextendr(noexport)]
pub fn gc_stress_static_lists() -> SEXP {
    use miniextendr_api::list::IntoList;

    #[derive(miniextendr_api::IntoList)]
    #[into_list(class = ["mx_child", "record"])]
    struct Child {
        id: i32,
        label: String,
    }

    let first = vec![3, 5].into_sexp();
    miniextendr_api::list!(
        "α" = first,
        Child {
            id: 7,
            label: "kept".to_owned()
        }
        .into_list(),
        "α" = vec![11, 13],
    )
    .into_sexp()
}

/// Exercise owned named-list construction and all three finishes under GC pressure.
///
/// Holds growing builders, a finished data frame and a classed `BuiltList`
/// across further allocations and collections. No arguments, so the no-arg GC
/// sweep exercises every path.
#[miniextendr(noexport)]
pub fn gc_stress_named_list_builder() -> miniextendr_api::NamedListBuilder {
    use miniextendr_api::NamedListBuilder;

    let mut values = NamedListBuilder::with_capacity(1);
    let mut columns = NamedListBuilder::new();
    for i in 0..12 {
        values.push_sexp(format!("v{i}"), vec![i; 4].into_sexp());
        columns.push(format!("c{i}"), vec![f64::from(i); 3]);
        let _ = vec!["allocation"; 16].into_sexp();
        unsafe { miniextendr_api::sys::R_gc() };
    }
    values.rename(0, "first");
    columns.names_mut()[0] = "first".into();
    let frame = columns.into_data_frame().unwrap();
    let empty = NamedListBuilder::new().into_data_frame().unwrap();
    let mut parts = NamedListBuilder::new();
    parts.push("id", 7i32);
    parts.push("label", "seven");
    let classed = parts
        .into_list()
        .set_class(&["gc_stress_result", "list"])
        .set_attr("note", vec!["kept"; 2]);
    for i in 0..32 {
        let _ = vec![i; 16].into_sexp();
    }
    unsafe { miniextendr_api::sys::R_gc() };

    let mut out = NamedListBuilder::new();
    out.push("values", values);
    out.push("frame", frame);
    out.push("empty", empty);
    out.push("classed", classed);
    unsafe { miniextendr_api::sys::R_gc() };
    out
}

/// Exercise a classed `BuiltList` that R reads (`names()`) while Rust is
/// still building it, then sets an attribute from what R read.
///
/// No arguments, so the no-arg GC sweep exercises the path.
#[miniextendr(noexport)]
pub fn gc_stress_built_list()
-> Result<miniextendr_api::BuiltList, miniextendr_api::expression::REvalError> {
    crate::built_list_tests::built_list_summary((1..=64).map(f64::from).collect())
}

/// Exercise `WorkerPump` with a pump that collects every progress message
/// into a growing R list on R's main thread, so the list is held across the
/// allocations of later ticks.
///
/// No arguments, so the no-arg GC sweep exercises the path.
#[miniextendr(noexport)]
pub fn gc_stress_worker_pump() -> miniextendr_api::NamedListBuilder {
    use miniextendr_api::NamedListBuilder;
    use miniextendr_api::pump::WorkerPump;

    let mut log = NamedListBuilder::new();
    WorkerPump::<i32>::new()
        .channel_capacity(2)
        .run(
            |tx| {
                for i in 0..32 {
                    if tx.send(i).is_err() {
                        break;
                    }
                }
                Ok(())
            },
            |i| {
                log.push(format!("tick{i}"), vec![i; 8]);
                let _ = vec!["allocation"; 16].into_sexp();
            },
        )
        .expect("the worker sends every tick");
    log
}

/// Exercise named lists of data frames under GC pressure.
///
/// Holds both serde-built frames in the preserved list across allocations.
///
/// No arguments — suitable for the fast gctorture no-arg fixture sweep.
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_named_df_list_builder() -> SEXP {
    use miniextendr_api::NamedListBuilder;
    use miniextendr_api::into_r::IntoR as _;
    use miniextendr_api::serde::vec_to_dataframe;

    #[derive(crate::serde::Serialize)]
    #[serde(crate = "crate::serde")]
    struct OkRow {
        id: i32,
        value: f64,
    }

    #[derive(crate::serde::Serialize)]
    #[serde(crate = "crate::serde")]
    struct ErrRow {
        id: i32,
        msg: String,
    }

    let oks: Vec<OkRow> = (0..50)
        .map(|i| OkRow {
            id: i,
            value: f64::from(i) * 1.5,
        })
        .collect();
    let errs: Vec<ErrRow> = (0..20)
        .map(|i| ErrRow {
            id: i,
            msg: format!("err {i}"),
        })
        .collect();

    let mut out = NamedListBuilder::new();
    out.push("results", vec_to_dataframe(&oks).unwrap());
    out.push("error", vec_to_dataframe(&errs).unwrap());
    for i in 0..32 {
        let _ = vec![i; 16].into_sexp();
    }
    unsafe { miniextendr_api::sys::R_gc() };
    out.into_sexp()
}

/// Exercise `DataFrame::group_by` + `GroupedDataFrame::frames` SEXP handling
/// under GC pressure.
///
/// `GroupedDataFrame` holds the source frame's SEXP across the per-group
/// `select_rows` allocations, and each yielded sub-frame is a rooted
/// `DataFrame` (#1247) whose root must hold until the
/// `NamedListBuilder` push takes ownership of the frame — the two
/// SEXP-across-allocations paths this fixture drives. Synthesizes a 60-row frame with a
/// character key (incl. NAs) internally.
///
/// No arguments — suitable for the fast gctorture no-arg fixture sweep.
#[miniextendr(noexport)]
pub fn gc_stress_group_by() -> SEXP {
    use miniextendr_api::{DataFrame, NamedListBuilder};

    let df = DataFrame::builder(60)
        .column::<i32>("v", |chunk, offset| {
            for (i, slot) in chunk.iter_mut().enumerate() {
                *slot = i32::try_from(offset + i).expect("row index exceeds i32");
            }
        })
        .column_str("g", |i| match i % 4 {
            0 => Some("a".to_string()),
            1 => Some("b".to_string()),
            2 => Some("c".to_string()),
            _ => None,
        })
        .build();

    let grouped = df
        .group_by("g")
        .expect("gc_stress_group_by: group_by failed");
    let mut out = NamedListBuilder::with_capacity(grouped.len());
    for (key, sub) in grouped.frames() {
        out.push(key.label(), sub);
    }
    out.into_sexp()
}

/// Exercise `DataFrame::group_by_multi` (composite keys) + `GroupedDataFrame::frames`
/// SEXP handling under GC pressure.
///
/// Same SEXP-across-allocations paths as [`gc_stress_group_by`] — the source
/// frame held across per-group `select_rows`, and each rooted `DataFrame`
/// held until the builder push re-roots it — but keyed by a `GroupKey::Tuple`
/// over two columns (character with NAs × integer), so it drives the
/// composite-key bucketing/ordering path too. Synthesizes a 60-row frame internally.
///
/// No arguments — suitable for the fast gctorture no-arg fixture sweep.
#[miniextendr(noexport)]
pub fn gc_stress_group_by_multi() -> SEXP {
    use miniextendr_api::{DataFrame, NamedListBuilder};

    let df = DataFrame::builder(60)
        .column::<i32>("v", |chunk, offset| {
            for (i, slot) in chunk.iter_mut().enumerate() {
                *slot = i32::try_from(offset + i).expect("row index exceeds i32");
            }
        })
        .column_str("g", |i| match i % 4 {
            0 => Some("a".to_string()),
            1 => Some("b".to_string()),
            2 => Some("c".to_string()),
            _ => None,
        })
        .column::<i32>("k", |chunk, offset| {
            for (i, slot) in chunk.iter_mut().enumerate() {
                *slot = i32::try_from((offset + i) % 3).expect("key fits i32");
            }
        })
        .build();

    let grouped = df
        .group_by_multi(&["g", "k"])
        .expect("gc_stress_group_by_multi: group_by_multi failed");
    let mut out = NamedListBuilder::with_capacity(grouped.len());
    for (key, sub) in grouped.frames() {
        out.push(key.label(), sub);
    }
    out.into_sexp()
}

/// Exercise double group keys (plain, `Date`, `POSIXct`) through
/// `DataFrame::group_by`, `group_by_multi`, `group_by_metadata` and
/// `GroupedDataFrame::frames` under GC pressure.
///
/// Labelling a double key holds a temporary key vector (the column's
/// attributes copied on) across an `as.character()` call — S3 dispatch for
/// the `Date` / `POSIXct` columns — on top of the source-frame and sub-frame
/// roots [`gc_stress_group_by`] covers. The inputs (a plain frame and a
/// hand-built `grouped_df` keyed by a `Date`) are synthesized internally.
///
/// No arguments — suitable for the fast gctorture no-arg fixture sweep.
#[miniextendr(noexport)]
pub fn gc_stress_group_by_double() -> SEXP {
    use miniextendr_api::r_eval_str;
    use miniextendr_api::{DataFrame, NamedListBuilder};

    const INPUT: &str = r#"local({
        x <- rep(c(2.5, -0, 0, NaN, NA, -Inf, 1e5), length.out = 42)
        d <- as.Date("2024-01-01") + rep(c(2, 0, 1, NA), length.out = 42)
        p <- as.POSIXct("2024-01-01 10:30:00", tz = "UTC") + rep(c(0, 3600, 0.5), length.out = 42)
        df <- data.frame(x = x, d = d, p = p, v = seq_len(42))
        keys <- sort(unique(d), na.last = TRUE)
        groups <- data.frame(d = keys)
        groups[[".rows"]] <- lapply(seq_along(keys), function(i) which(d %in% keys[i]))
        attr(groups, ".drop") <- TRUE
        gdf <- df
        attr(gdf, "groups") <- groups
        class(gdf) <- c("grouped_df", "tbl_df", "tbl", "data.frame")
        list(df = df, gdf = gdf)
    })"#;

    // SAFETY: main thread. Protect the list until both frames have their own roots.
    let input = unsafe {
        OwnedProtect::new(
            r_eval_str(INPUT, miniextendr_api::sys::R_BaseEnv)
                .expect("gc_stress_group_by_double: input synthesis failed"),
        )
    };
    let df = DataFrame::from_sexp(input.get().vector_elt(0)).expect("df is a data.frame");
    let gdf = DataFrame::from_sexp(input.get().vector_elt(1)).expect("gdf is a data.frame");

    drop(input);
    let mut out = NamedListBuilder::with_capacity(32);
    let plain = df.group_by("x").expect("group_by(x) failed");
    let dates = df.group_by("d").expect("group_by(d) failed");
    let multi = df
        .group_by_multi(&["p", "x"])
        .expect("group_by_multi(p, x) failed");
    let meta = gdf.group_by_metadata().expect("group_by_metadata failed");
    drop(df);
    drop(gdf);
    // Only the groups retain the two source frames through the allocations below.
    for (key, sub) in plain.frames() {
        out.push(format!("x={}", key.label()), sub);
    }
    for (key, sub) in dates.frames() {
        out.push(format!("d={}", key.label()), sub);
    }
    for (key, sub) in multi.frames() {
        out.push(format!("px={}", key.label()), sub);
    }
    for (key, sub) in meta.frames() {
        out.push(format!("meta={}", key.label()), sub);
    }
    out.into_sexp()
}

/// Convert an R vector to an ALTREP-backed vector by materializing then re-wrapping.
/// Dispatches on `type_of()`: INTSXP, REALSXP, STRSXP.
/// @param x An integer, numeric, or character vector to convert.
#[miniextendr]
pub fn into_sexp_altrep(x: SEXP) -> SEXP {
    let sxp_type = x.type_of();
    match sxp_type {
        SEXPTYPE::INTSXP => {
            let v: Vec<i32> = miniextendr_api::from_r::TryFromSexp::try_from_sexp(x).unwrap();
            v.into_sexp_altrep()
        }
        SEXPTYPE::REALSXP => {
            let v: Vec<f64> = miniextendr_api::from_r::TryFromSexp::try_from_sexp(x).unwrap();
            v.into_sexp_altrep()
        }
        SEXPTYPE::STRSXP => {
            // Use Vec<Option<String>> to preserve NA_character_ values
            let v: Vec<Option<String>> =
                miniextendr_api::from_r::TryFromSexp::try_from_sexp(x).unwrap();
            v.into_sexp_altrep()
        }
        _ => panic!("into_sexp_altrep: unsupported SEXP type {:?}", sxp_type),
    }
}

// region: dataframe_to_vec / with_dataframe_rows GC stress

/// Exercise `dataframe_to_vec` PROTECT discipline under GC pressure.
///
/// Synthesizes 10 rows via `vec_to_dataframe`, then runs `dataframe_to_vec`
/// to reconstruct the original rows. Returns the row count to verify execution.
/// No arguments — suitable for the fast gctorture no-arg sweep.
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_dataframe_to_vec() -> i32 {
    use crate::serde::{Deserialize, Serialize};
    use miniextendr_api::into_r::IntoR as _;
    use miniextendr_api::serde::{dataframe_to_vec, vec_to_dataframe};

    #[derive(Serialize, Deserialize, PartialEq, Debug)]
    #[serde(crate = "crate::serde")]
    struct GcRow {
        id: i32,
        score: f64,
        label: Option<String>,
    }

    let original: Vec<GcRow> = (0i32..10)
        .map(|i| GcRow {
            id: i,
            score: f64::from(i) * 1.1,
            label: if i % 2 == 0 {
                Some(format!("item_{}", i))
            } else {
                None
            },
        })
        .collect();

    let sexp = vec_to_dataframe(&original)
        .expect("gc_stress_dataframe_to_vec: vec_to_dataframe failed")
        .into_sexp();

    let back: Vec<GcRow> =
        dataframe_to_vec(sexp).expect("gc_stress_dataframe_to_vec: dataframe_to_vec failed");

    assert_eq!(back.len(), original.len());
    for (a, b) in original.iter().zip(back.iter()) {
        assert_eq!(a, b);
    }

    back.len() as i32
}

/// Exercise `with_dataframe_rows` PROTECT discipline under GC pressure.
///
/// Synthesizes 10 rows, converts to a data.frame, then uses `with_dataframe_rows`
/// to compute a sum via the scoped callback. Returns the sum to verify execution.
/// No arguments — suitable for the fast gctorture no-arg sweep.
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_with_dataframe_rows() -> f64 {
    use crate::serde::{Deserialize, Serialize};
    use miniextendr_api::into_r::IntoR as _;
    use miniextendr_api::serde::{vec_to_dataframe, with_dataframe_rows};

    #[derive(Serialize, Deserialize)]
    #[serde(crate = "crate::serde")]
    struct GcRow {
        value: f64,
        tag: String,
    }

    let source: Vec<GcRow> = (0i32..10)
        .map(|i| GcRow {
            value: f64::from(i) * 2.0,
            tag: format!("t{}", i),
        })
        .collect();

    let sexp = vec_to_dataframe(&source)
        .expect("gc_stress_with_dataframe_rows: vec_to_dataframe failed")
        .into_sexp();

    with_dataframe_rows(sexp, |rows: &[GcRow]| {
        // Compute a sum and verify tags are valid.
        let sum: f64 = rows.iter().map(|r| r.value).sum();
        for r in rows {
            assert!(
                r.tag.starts_with('t'),
                "tag should start with 't': {}",
                r.tag
            );
        }
        sum
    })
    .expect("gc_stress_with_dataframe_rows: with_dataframe_rows failed")
}

/// Exercise `dataframe_to_vec` nested-struct un-flattening under GC pressure.
///
/// Synthesizes 10 rows of a nested `Person { name, address: Address { city, zip } }`
/// struct via `vec_to_dataframe`, then reconstructs them via `dataframe_to_vec`
/// using the single-underscore prefix-matching path. Returns the row count.
/// No arguments — suitable for the fast gctorture no-arg sweep.
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_dataframe_to_vec_nested() -> i32 {
    use crate::serde::{Deserialize, Serialize};
    use miniextendr_api::into_r::IntoR as _;
    use miniextendr_api::serde::{dataframe_to_vec, vec_to_dataframe};

    #[derive(Serialize, Deserialize, PartialEq, Debug)]
    #[serde(crate = "crate::serde")]
    struct Address {
        city: String,
        zip: String,
    }

    #[derive(Serialize, Deserialize, PartialEq, Debug)]
    #[serde(crate = "crate::serde")]
    struct Person {
        name: String,
        address: Address,
    }

    let original: Vec<Person> = (0i32..10)
        .map(|i| Person {
            name: format!("person_{}", i),
            address: Address {
                city: format!("city_{}", i),
                zip: format!("{:05}", i * 1000),
            },
        })
        .collect();

    let sexp = vec_to_dataframe(&original)
        .expect("gc_stress_dataframe_to_vec_nested: vec_to_dataframe failed")
        .into_sexp();

    let back: Vec<Person> =
        dataframe_to_vec(sexp).expect("gc_stress_dataframe_to_vec_nested: dataframe_to_vec failed");

    assert_eq!(back.len(), original.len());
    for (a, b) in original.iter().zip(back.iter()) {
        assert_eq!(a, b);
    }

    back.len() as i32
}

// endregion

// region: Streaming serialize GC stress

/// Exercise `iter_to_dataframe` PROTECT discipline under GC pressure.
///
/// Synthesizes 50 rows via an iterator and runs them through
/// `iter_to_dataframe`, verifying that the builder's `ProtectPool` keeps every
/// list-column cell live across the fill loop and `assemble_dataframe`. The
/// same rows go through `vec_to_dataframe`, which roots its list-column cells
/// in a pool of its own; both frames' cells are read back.
///
/// No arguments — suitable for the fast gctorture no-arg sweep.
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_iter_to_dataframe() -> SEXP {
    use crate::serde::Serialize;
    use miniextendr_api::into_r::IntoR as _;
    use miniextendr_api::prelude::SexpExt as _;
    use miniextendr_api::serde::{iter_to_dataframe, vec_to_dataframe};

    #[derive(Serialize)]
    #[serde(crate = "crate::serde")]
    struct StreamRow {
        id: i32,
        value: f64,
        label: String,
        flag: Option<i32>,
        // A list column: one R object per row, held until assembly.
        values: Vec<i32>,
    }

    let rows: Vec<StreamRow> = (0i32..50)
        .map(|i| StreamRow {
            id: i,
            value: f64::from(i) * 1.5,
            label: format!("row_{i}"),
            flag: if i % 3 == 0 { None } else { Some(i * 2) },
            values: vec![i, -i],
        })
        .collect();

    let streamed = iter_to_dataframe(rows.iter(), None)
        .expect("gc_stress_iter_to_dataframe: iter_to_dataframe failed");
    let collected =
        vec_to_dataframe(&rows).expect("gc_stress_iter_to_dataframe: vec_to_dataframe failed");

    // Allocation-free readback: a collected cell would read as garbage.
    for frame in [streamed.as_sexp(), collected.as_sexp()] {
        let cells = frame.vector_elt(4);
        for (i, row) in rows.iter().enumerate() {
            let cell = cells.vector_elt(isize::try_from(i).unwrap());
            assert_eq!(
                cell.integer_elt(0),
                row.values[0],
                "list cell collected/garbled"
            );
            assert_eq!(
                cell.integer_elt(1),
                row.values[1],
                "list cell collected/garbled"
            );
        }
    }
    streamed.into_sexp()
}

/// Exercise `dispatch_to_dataframes` PROTECT discipline under GC pressure.
///
/// Synthesises a mixed Result-iterator (every third row is an Err with a
/// distinct payload shape) and runs it through the streaming two-builder
/// path. The returned named-list builder is held across further allocations
/// and a full collection before it is returned to R.
///
/// No arguments — suitable for the fast gctorture no-arg sweep.
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_dispatch_to_dataframes() -> SEXP {
    use crate::serde::Serialize;
    use miniextendr_api::into_r::IntoR as _;
    use miniextendr_api::serde::{DispatchNames, dispatch_to_dataframes};

    #[derive(Serialize)]
    #[serde(crate = "crate::serde")]
    struct OkRow {
        id: i32,
        val: f64,
    }
    #[derive(Serialize)]
    #[serde(crate = "crate::serde")]
    struct ErrRow {
        id: i32,
        reason: String,
    }

    let list = dispatch_to_dataframes(
        (0i32..30).map(|i| {
            if i % 3 == 0 {
                Err(ErrRow {
                    id: i,
                    reason: format!("skip_{i}"),
                })
            } else {
                Ok(OkRow {
                    id: i,
                    val: f64::from(i) * 0.5,
                })
            }
        }),
        Some(30),
        DispatchNames::default(),
    )
    .expect("gc_stress_dispatch_to_dataframes: dispatch_to_dataframes failed");
    for i in 0..32 {
        let _ = vec![i; 16].into_sexp();
    }
    unsafe { miniextendr_api::sys::R_gc() };
    list.into_sexp()
}

// endregion

// region: SerdeRowBuilder with_schema / grow_schema GC stress

/// Exercise [`SerdeRowBuilder::with_schema`] PROTECT discipline under GC
/// pressure. Builds a pre-declared schema, pushes 50 rows including a
/// `None`-bearing optional column, then assembles via `finish()`. Verifies
/// the per-builder `ProtectScope` keeps every protected SEXP live across
/// the fill loop and final assembly.
///
/// No arguments — suitable for the fast gctorture no-arg sweep.
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_builder_with_schema() -> SEXP {
    use crate::serde::Serialize;
    use miniextendr_api::into_r::IntoR as _;
    use miniextendr_api::serde::{SerdeRowBuilder, TypeSpec};

    #[derive(Serialize)]
    #[serde(crate = "crate::serde")]
    struct Row {
        id: i32,
        ratio: f64,
        tag: Option<String>,
    }

    let mut b = SerdeRowBuilder::<Row>::with_schema(
        [
            ("id", TypeSpec::Integer),
            ("ratio", TypeSpec::Real),
            // Optional(Character) keeps the column character-typed even if
            // the first row's `tag` is None.
            ("tag", TypeSpec::Optional(Box::new(TypeSpec::Character))),
        ],
        Some(50),
    );
    for i in 0..50i32 {
        b.push(Row {
            id: i,
            ratio: f64::from(i) * 0.25,
            tag: if i % 3 == 0 {
                None
            } else {
                Some(format!("tag_{i}"))
            },
        })
        .expect("gc_stress_builder_with_schema: push failed");
    }
    let df = b.finish();
    df.into_sexp()
}

/// Exercise [`SerdeRowBuilder::grow_schema`] PROTECT discipline under GC
/// pressure. Pushes 30 heterogeneous `BTreeMap` rows that progressively
/// introduce new keys, forcing the back-fill path to allocate columns and
/// NA-fill prior rows. Verifies the grown columns stay rooted and
/// length-aligned through `finish()`.
///
/// No arguments — suitable for the fast gctorture no-arg sweep.
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_builder_grow_schema() -> SEXP {
    use miniextendr_api::into_r::IntoR as _;
    use miniextendr_api::serde::SerdeRowBuilder;
    use std::collections::BTreeMap;

    let mut b = SerdeRowBuilder::<BTreeMap<String, i32>>::new(None).grow_schema();
    for i in 0..30i32 {
        let mut row: BTreeMap<String, i32> = BTreeMap::new();
        row.insert("base".into(), i);
        // Introduce a fresh key every 5 rows to drive the back-fill path.
        if i % 5 == 0 {
            row.insert(format!("k_{i}"), i * 10);
        }
        // A common second column that appears from row 1 onward.
        if i >= 1 {
            row.insert("common".into(), i + 100);
        }
        b.push(row)
            .expect("gc_stress_builder_grow_schema: push failed");
    }
    let df = b.finish();
    df.into_sexp()
}

/// Exercise [`DataFrame`](miniextendr_api::dataframe::DataFrame)'s GC
/// root (issue #1128): build a frame via [`SerdeRowBuilder::finish`], force a
/// burst of R allocations **while holding the handle**, then read every column
/// back and assert the values survived.
///
/// This is the regression harness the issue names. On pre-#1128 code (`finish`
/// returned a bare, unrooted `DataFrame`) the held frame is reclaimed by the GC
/// during the allocation burst under `gctorture(TRUE)`, and the column reads
/// then panic ("DataFrame always carries a names attribute") or return corrupt
/// values. The owned `DataFrame` handle roots the frame with
/// `R_PreserveObject`, so holding it across allocations is safe and this stays
/// green. (Verified by temporarily dereferencing-then-dropping the handle
/// (`let df = *b.finish()…`), which reproduces the old bare-view crash.)
///
/// No arguments — suitable for the fast gctorture no-arg fixture sweep.
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_built_dataframe() {
    use crate::serde::Serialize;
    use miniextendr_api::into_r::IntoR as _;
    use miniextendr_api::serde::SerdeRowBuilder;

    #[derive(Serialize)]
    #[serde(crate = "crate::serde")]
    struct Row {
        id: i32,
        ratio: f64,
        label: String,
    }

    const N: i32 = 40;
    let mut b = SerdeRowBuilder::<Row>::new(Some(N as usize));
    for i in 0..N {
        b.push(Row {
            id: i,
            ratio: f64::from(i) * 0.5,
            label: format!("row_{i}"),
        })
        .expect("gc_stress_built_dataframe: push failed");
    }
    // The returned handle owns a GC root (`R_PreserveObject`) for the frame.
    let built = b.finish();

    // Force a burst of R allocations while `built` is held. Under gctorture(TRUE)
    // every allocation is a full GC; a bare (unrooted) frame would be reclaimed
    // here — and, once its nodes are reused by these throwaway vectors, the reads
    // below would fault or read garbage. Each churn SEXP is dropped immediately,
    // so only `built`'s root keeps its frame alive.
    for i in 0..64i32 {
        let churn: Vec<f64> = (0..128).map(|j| f64::from(i + j)).collect();
        let _ = churn.into_sexp();
        let more: Vec<Option<String>> = (0..16).map(|j| Some(format!("g{i}_{j}"))).collect();
        let _ = more.into_sexp();
    }

    // Read every column back through the (still-rooted) handle and assert the
    // frame is intact. `column`/`names` route through `named_list()`, whose
    // `.expect("DataFrame always carries a names attribute")` fires if the names
    // attribute was reclaimed.
    assert_eq!(built.nrow(), N as usize, "row count changed under GC");
    assert_eq!(built.ncol(), 3, "column count changed under GC");
    assert_eq!(
        built.names().expect("text column names"),
        vec!["id", "ratio", "label"],
        "names reclaimed under GC"
    );
    // Read the raw column SEXPs back through the (still-rooted) handle and check
    // they survived intact — length, type, and first/last values. `column_raw`
    // routes through `named_list()`, whose `.expect` fires if the names
    // attribute was reclaimed.
    let id_col = built
        .column_raw("id")
        .expect("id column reclaimed under GC");
    assert_eq!(
        id_col.type_of(),
        SEXPTYPE::INTSXP,
        "id column type corrupted"
    );
    let ids: &[i32] = unsafe { id_col.as_slice() };
    assert_eq!(ids.len(), N as usize, "id column length changed under GC");
    assert_eq!(ids[0], 0);
    assert_eq!(ids[(N - 1) as usize], N - 1, "id column values corrupted");
    let label_col = built
        .column_raw("label")
        .expect("label column reclaimed under GC");
    assert_eq!(
        label_col.type_of(),
        SEXPTYPE::STRSXP,
        "label column type corrupted"
    );
    assert_eq!(label_col.xlength() as usize, N as usize);
    assert_eq!(
        label_col.string_elt_str(0),
        Some("row_0"),
        "label[0] corrupted under GC"
    );
}

/// Exercise the #1247 constructor → edit chains: every new-frame editing
/// method (`drop` / `select` / `select_rows` / `prepend_column` /
/// `with_column`) returns an owned, GC-rooted
/// [`DataFrame`](miniextendr_api::dataframe::DataFrame), and the
/// input stays rooted until the next frame is ready.
///
/// This is the exact UAF scenario the issue names: pre-#1247,
/// `create(...).drop("y")` dropped the constructor's temporary handle at the
/// end of the statement (releasing the ORIGINAL frame's root) while the NEW
/// frame from `.drop()` was never rooted — the allocation burst below would
/// reap it under `gctorture(TRUE)`, and the reads would panic ("DataFrame
/// always carries a names attribute") or return corrupt values.
///
/// No arguments — suitable for the fast gctorture no-arg fixture sweep.
#[miniextendr(noexport)]
pub fn gc_stress_dataframe_edit_chain() {
    use miniextendr_api::TryFromSexp;
    use miniextendr_api::dataframe::DataFrame;

    const N: usize = 24;

    // Constructor: a rooted DataFrame with columns x (double),
    // y (double), label (character).
    let build = || -> DataFrame {
        DataFrame::builder(N)
            .column::<f64>("x", |chunk, off| {
                for (i, v) in chunk.iter_mut().enumerate() {
                    *v = (off + i) as f64;
                }
            })
            .column::<f64>("y", |chunk, off| {
                for (i, v) in chunk.iter_mut().enumerate() {
                    *v = (off + i) as f64 * 10.0;
                }
            })
            .column_str("label", |i| Some(format!("row{i}")))
            .build()
    };

    // Force a burst of R allocations. Under gctorture(TRUE) every allocation
    // is a full GC — any unrooted frame produced above is reclaimed here.
    let churn = || {
        for i in 0..32i32 {
            let v: Vec<f64> = (0..64).map(|j| f64::from(i + j)).collect();
            let _ = v.into_sexp();
            let s: Vec<Option<String>> = (0..8).map(|j| Some(format!("c{i}_{j}"))).collect();
            let _ = s.into_sexp();
        }
    };

    // drop: constructor → edit, allocate, then read.
    let dropped = build().drop("y");
    churn();
    assert_eq!(
        dropped.names().expect("text column names"),
        vec!["x", "label"],
        "drop: names corrupted under GC"
    );
    assert_eq!(dropped.nrow(), N, "drop: nrow corrupted under GC");

    // select: reorder + subset.
    let selected = build().select(&["label", "x"]);
    churn();
    assert_eq!(
        selected.names().expect("text column names"),
        vec!["label", "x"],
        "select: names corrupted under GC"
    );

    // Repeat the first even row to exercise character row-name gathering and repair.
    let mut idx: Vec<usize> = (0..N).step_by(2).collect();
    idx.push(0);
    let source = build();
    source
        .as_sexp()
        .set_row_names(source.column_raw("label").expect("label column"));
    let dense = source.select_rows(&idx);
    churn();
    assert_eq!(
        dense.nrow(),
        idx.len(),
        "select_rows: nrow corrupted under GC"
    );
    let xs: Vec<f64> = dense
        .column("x")
        .unwrap()
        .expect("select_rows: x column reclaimed");
    assert_eq!(xs[1], 2.0, "select_rows: values corrupted under GC");
    let names = Vec::<String>::try_from_sexp(dense.as_sexp().get_row_names())
        .expect("select_rows: character row names");
    assert_eq!(names.last().map(String::as_str), Some("row0.1"));

    // with_column (append) → rename → drop, one chain: every
    // intermediate link is a rooted handle.
    // SAFETY: R main thread (this fn builds SEXPs throughout). `with_column`'s
    // caller contract: the column SEXP must stay reachable across the call.
    let newcol = unsafe {
        OwnedProtect::new(
            (0..N)
                .map(|i| i32::try_from(i * 2).expect("index exceeds i32"))
                .collect::<Vec<i32>>()
                .into_sexp(),
        )
    };
    let chained = build()
        .with_column("doubled", *newcol)
        .rename("label", "tag")
        .drop("y");
    drop(newcol);
    churn();
    assert_eq!(
        chained.names().expect("text column names"),
        vec!["x", "tag", "doubled"],
        "with_column/rename/drop chain: names corrupted under GC"
    );
    let doubled: Vec<i32> = chained
        .column("doubled")
        .unwrap()
        .expect("chain: doubled column reclaimed");
    assert_eq!(doubled[3], 6, "chain: appended values corrupted under GC");

    // prepend_column, then strip_prefix.
    // SAFETY: as above — root the column across the call.
    let idcol = unsafe {
        OwnedProtect::new(
            (0..N)
                .map(|i| i32::try_from(i).expect("index exceeds i32"))
                .collect::<Vec<i32>>()
                .into_sexp(),
        )
    };
    let prepended = chained
        .prepend_column("pfx_id", *idcol)
        .strip_prefix("pfx_");
    drop(idcol);
    churn();
    assert_eq!(
        prepended.names().expect("text column names"),
        vec!["id", "x", "tag", "doubled"],
        "prepend_column/strip_prefix: names corrupted under GC"
    );

    // with_column replaces one column in a new rooted frame.
    // SAFETY: as above — root the column across the call.
    let replcol = unsafe {
        OwnedProtect::new(
            (0..N)
                .map(|i| -(f64::from(u32::try_from(i).expect("index exceeds u32"))))
                .collect::<Vec<f64>>()
                .into_sexp(),
        )
    };
    let replaced = prepended.with_column("x", *replcol);
    drop(replcol);
    churn();
    let xs: Vec<f64> = replaced
        .column("x")
        .unwrap()
        .expect("replace: x column reclaimed");
    assert_eq!(xs[2], -2.0, "replace: values corrupted under GC");
    assert_eq!(replaced.nrow(), N, "replace: nrow corrupted under GC");
}

// endregion

// region: BorrowedRows GC stress

/// Exercise `dataframe_to_vec_borrowed` PROTECT discipline under GC pressure.
///
/// Synthesises 10 rows via `vec_to_dataframe`, then deserialises through
/// `dataframe_to_vec_borrowed` and reads back via the `BorrowedRows<'_, T>`
/// handle. Verifies the internal `OwnedProtect` keeps the source SEXP rooted
/// while we read each row.
///
/// No arguments — suitable for the fast gctorture no-arg sweep.
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_borrowed_rows() -> i32 {
    use crate::serde::{Deserialize, Serialize};
    use miniextendr_api::into_r::IntoR as _;
    use miniextendr_api::serde::{BorrowedRows, dataframe_to_vec_borrowed, vec_to_dataframe};

    #[derive(Serialize, Deserialize, PartialEq, Debug)]
    #[serde(crate = "crate::serde")]
    struct Row {
        id: i32,
        score: f64,
        label: Option<String>,
    }

    let original: Vec<Row> = (0i32..10)
        .map(|i| Row {
            id: i,
            score: f64::from(i) * 1.1,
            label: if i % 2 == 0 {
                Some(format!("item_{i}"))
            } else {
                None
            },
        })
        .collect();

    let sexp = vec_to_dataframe(&original)
        .expect("gc_stress_borrowed_rows: vec_to_dataframe failed")
        .into_sexp();

    let bundle: BorrowedRows<'_, Row> =
        dataframe_to_vec_borrowed(sexp).expect("gc_stress_borrowed_rows: deserialise failed");

    assert_eq!(bundle.len(), original.len());
    for (a, b) in original.iter().zip(bundle.iter()) {
        assert_eq!(a, b);
    }

    bundle.len() as i32
}

// endregion

// region: remote DataFrameRow inputs (#2312)

#[miniextendr(noexport)]
pub fn gc_stress_dataframe_remote() -> miniextendr_api::DataFrame {
    #[derive(miniextendr_api::DataFrameRow)]
    #[dataframe(remote = "std::ops::Range<String>")]
    struct Labels {
        #[dataframe(rename = "first.label")]
        start: String,
        end: String,
    }

    let rows = vec![String::from("a")..String::from("z")];
    let borrowed = Labels::from_remote_ref(&rows).unwrap();
    let owned = Labels::from_remote(rows).unwrap();
    assert_eq!(
        borrowed.column::<Vec<String>>("end").unwrap().unwrap(),
        owned.column::<Vec<String>>("end").unwrap().unwrap()
    );
    borrowed
}

// endregion

// region: borrowed DataFrameRow rows → data.frame (#2307)

/// Convert the borrowed-rows samples of every case from `&[Row]` and
/// `&Vec<Row>` (struct and enum rows, `&str` string columns, flattened,
/// factor, map, list and auto-expanded columns), holding every frame across
/// the later conversions' allocations, then read each one back.
///
/// No arguments: suitable for the fast gctorture no-arg sweep.
#[miniextendr(noexport)]
pub fn gc_stress_dataframe_borrowed_rows() -> i32 {
    use crate::dataframe_borrowed_rows_tests::{sample_events, sample_obs};
    use miniextendr_api::dataframe::{DataFrameShape, IntoDataFrame as _};

    let mut splits = Vec::new();
    let mut frames = Vec::new();
    for case in ["full", "na", "empty"] {
        let obs = sample_obs(case);
        let events = sample_events(case);
        splits.push((events.len(), events.as_slice().into_dataframe_split()));
        frames.push(obs.as_slice().into_dataframe().unwrap());
        frames.push((&obs).into_dataframe().unwrap());
        frames.push(events.as_slice().into_dataframe().unwrap());
        frames.push((&events).into_dataframe().unwrap());
    }
    // Read every partition after the source rows have dropped and the
    // other frames have allocated.
    for (n, split) in splits {
        let DataFrameShape::PerVariantList(parts) = split else {
            panic!("expected BorrowedEvent partitions");
        };
        assert_eq!(parts.len(), 4);
        assert_eq!(parts.iter().map(|(_, f)| f.nrow()).sum::<usize>(), n);
    }
    let cells: usize = frames.iter().map(|f| f.nrow() * f.ncol()).sum();
    i32::try_from(cells).unwrap()
}

// endregion

// region: STRSXP-building PROTECT discipline GC stress

/// Exercise the PROTECT discipline of the migrated STRSXP-building / factor
/// paths under GC pressure.
///
/// Drives:
/// - `match_arg::choices_sexp` (via a derived `MatchArg` enum's `IntoR for Vec<T>`),
/// - `match_arg::match_arg_vec_into_sexp` (same path),
/// - `factor::build_factor_with_levels` (via `FactorVec` / `FactorOptionVec`
///   blanket impls — bare `RFactor` enum, no caching),
/// - `named_vector::set_names_on_sexp` (via `NamedVector<HashMap<String, i32>>`).
///
/// Each path allocates a fresh STRSXP and reads/writes elements across
/// allocations that can fire GC — exactly the shape that broke in PR #344's
/// `make_rust_condition_value`. No arguments — suitable for the fast
/// gctorture no-arg fixture sweep.
#[miniextendr(noexport)]
pub fn gc_stress_protect_discipline() {
    use miniextendr_api::NamedVector;
    use miniextendr_api::factor::{FactorOptionVec, FactorVec};
    use miniextendr_api::into_r::IntoR as _;
    use miniextendr_api::match_arg::MatchArg;

    // FactorVec<Color> → build_factor_with_levels exercised on a no-cache path
    // (RFactor blanket through FactorVec).
    let fv: FactorVec<crate::factor_tests::Color> = FactorVec(vec![
        crate::factor_tests::Color::Red,
        crate::factor_tests::Color::Green,
        crate::factor_tests::Color::Blue,
        crate::factor_tests::Color::Red,
    ]);
    let _ = fv.into_sexp();

    // FactorOptionVec<Color> with NA → same path, different indices builder.
    let fov: FactorOptionVec<crate::factor_tests::Color> = FactorOptionVec(vec![
        Some(crate::factor_tests::Color::Red),
        None,
        Some(crate::factor_tests::Color::Green),
        None,
    ]);
    let _ = fov.into_sexp();

    // Vec<Mode>: IntoR (Vec<T: MatchArg>) → match_arg_vec_into_sexp,
    // exercising the STRSXP build loop with the R_BlankString short-circuit
    // path skipped (no empty strings in CHOICES here).
    let _ = miniextendr_api::match_arg::match_arg_vec_into_sexp(vec![
        crate::match_arg_tests::Mode::Fast,
        crate::match_arg_tests::Mode::Safe,
        crate::match_arg_tests::Mode::Debug,
    ]);

    // choices_sexp<Mode> → STRSXP build with the same short-circuit branch.
    let _ = miniextendr_api::match_arg::choices_sexp::<crate::match_arg_tests::Mode>();

    // NamedVector<HashMap<String, i32>> → set_names_on_sexp STRSXP build.
    let mut m = HashMap::new();
    m.insert("alpha".to_string(), 1i32);
    m.insert("beta".to_string(), 2);
    m.insert("gamma".to_string(), 3);
    let _ = NamedVector(m).into_sexp();

    // Empty-key edge case: hits the `R_BlankString` short-circuit in
    // `set_names_on_sexp`.
    let mut m2 = HashMap::new();
    m2.insert(String::new(), 42i32);
    let _ = NamedVector(m2).into_sexp();

    // CHOICES read-back to silence unused-warning on the MatchArg trait import
    // (also a sanity check that the enum type is reachable at compile time).
    let _ = <crate::match_arg_tests::Mode as MatchArg>::CHOICES.len();
}

// endregion

// region: map_to_dataframe / result_to_dataframe / vec_to_dataframe_split helpers (#700, #697, #699)

/// Exercise `map_to_dataframe` under GC pressure.
///
/// Allocates a `BTreeMap<i32, KvValue>`, serialises through the helper,
/// converts to SEXP. Touches the same SEXP-storage code paths as
/// `vec_to_dataframe` (its underlying call) — `gctorture(TRUE)` validates
/// the schema-discovery / column-buffer / character-column protections.
///
/// No arguments — suitable for the fast gctorture no-arg fixture sweep.
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_map_to_dataframe() -> SEXP {
    use miniextendr_api::into_r::IntoR as _;
    use miniextendr_api::serde::map_to_dataframe;
    use std::collections::BTreeMap;

    #[derive(crate::serde::Serialize)]
    #[serde(crate = "crate::serde")]
    struct KvValue {
        score: f64,
        label: String,
    }

    let mut map: BTreeMap<i32, KvValue> = BTreeMap::new();
    for i in 0..40i32 {
        map.insert(
            i,
            KvValue {
                score: f64::from(i) * 1.25,
                label: format!("entry_{i}"),
            },
        );
    }

    map_to_dataframe(&map, "id")
        .expect("gc_stress_map_to_dataframe: map_to_dataframe failed")
        .into_sexp()
}

/// Exercise `result_to_dataframe(Auto)` under GC pressure with mixed Ok/Err
/// rows. Exercises the split path (intermediate `DataFrame` pair +
/// `NamedListBuilder` assembly in `IntoR for DataFrameShape`).
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_result_to_dataframe_auto() -> SEXP {
    use miniextendr_api::into_r::IntoR as _;
    use miniextendr_api::serde::{ResultShape, result_to_dataframe};

    #[derive(crate::serde::Serialize)]
    #[serde(crate = "crate::serde")]
    struct OkRow {
        id: i32,
        value: f64,
    }
    #[derive(crate::serde::Serialize)]
    #[serde(crate = "crate::serde")]
    struct ErrRow {
        id: i32,
        reason: String,
    }

    let rows: Vec<Result<OkRow, ErrRow>> = (0..40i32)
        .map(|i| {
            if i % 3 == 0 {
                Err(ErrRow {
                    id: i,
                    reason: format!("err {i}"),
                })
            } else {
                Ok(OkRow {
                    id: i,
                    value: f64::from(i) * 1.5,
                })
            }
        })
        .collect();

    result_to_dataframe(
        &rows,
        ResultShape::Auto {
            empty_ok_sentinel: (),
        },
    )
    .expect("gc_stress_result_to_dataframe_auto: helper failed")
    .into_sexp()
}

/// Exercise `result_to_dataframe(Collated)` under GC pressure. Union-schema
/// emission goes through the `TaggedVariantRow`/`MapForwarder` path.
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_result_to_dataframe_collated() -> SEXP {
    use miniextendr_api::into_r::IntoR as _;
    use miniextendr_api::serde::{ResultShape, result_to_dataframe};

    #[derive(crate::serde::Serialize)]
    #[serde(crate = "crate::serde")]
    struct OkRow {
        id: i32,
        value: f64,
    }
    #[derive(crate::serde::Serialize)]
    #[serde(crate = "crate::serde")]
    struct ErrRow {
        id: i32,
        reason: String,
    }

    let rows: Vec<Result<OkRow, ErrRow>> = (0..30i32)
        .map(|i| {
            if i % 4 == 0 {
                Err(ErrRow {
                    id: i,
                    reason: format!("err {i}"),
                })
            } else {
                Ok(OkRow {
                    id: i,
                    value: f64::from(i) * 2.0,
                })
            }
        })
        .collect();

    result_to_dataframe::<_, _, ()>(&rows, ResultShape::Collated)
        .expect("gc_stress_result_to_dataframe_collated: helper failed")
        .into_sexp()
}

/// Exercise `result_to_dataframe(Split)` with all-Err input → sentinel
/// path. Validates that the user-supplied sentinel SEXP is rooted while
/// the outer named list is assembled.
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_result_to_dataframe_split_sentinel() -> SEXP {
    use miniextendr_api::into_r::IntoR as _;
    use miniextendr_api::serde::{ResultShape, result_to_dataframe};

    #[derive(crate::serde::Serialize)]
    #[serde(crate = "crate::serde")]
    struct OkRow {
        id: i32,
    }
    #[derive(crate::serde::Serialize)]
    #[serde(crate = "crate::serde")]
    struct ErrRow {
        id: i32,
        reason: String,
    }

    let rows: Vec<Result<OkRow, ErrRow>> = (0..25i32)
        .map(|i| {
            Err(ErrRow {
                id: i,
                reason: format!("err {i}"),
            })
        })
        .collect();

    // Sentinel is a String — ends up as an STRSXP and exercises the
    // protect-around-CHARSXP-allocation path inside DataFrameShape::IntoR.
    result_to_dataframe(
        &rows,
        ResultShape::Split {
            empty_ok_sentinel: String::from("no ok rows"),
        },
    )
    .expect("gc_stress_result_to_dataframe_split_sentinel: helper failed")
    .into_sexp()
}

/// Exercise `vec_to_dataframe_split(PerVariantListWithTag)` under GC
/// pressure. The tag-column prepend allocates a per-partition STRSXP that
/// must be protected through the `prepend_column` VECSXP reshuffle.
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_split_with_tag() -> SEXP {
    use miniextendr_api::into_r::IntoR as _;
    use miniextendr_api::serde::{SplitShape, vec_to_dataframe_split};

    #[derive(crate::serde::Serialize)]
    #[serde(crate = "crate::serde")]
    enum Event {
        Click { x: f64, y: f64 },
        Scroll { delta: f64 },
        KeyPress { code: String },
    }

    let rows: Vec<Event> = (0..30i32)
        .map(|i| match i % 3 {
            0 => Event::Click {
                x: f64::from(i),
                y: f64::from(i) * 2.0,
            },
            1 => Event::Scroll {
                delta: f64::from(i) * -0.5,
            },
            _ => Event::KeyPress {
                code: format!("k{i}"),
            },
        })
        .collect();

    vec_to_dataframe_split(
        &rows,
        SplitShape::PerVariantListWithTag {
            column: "variant".into(),
        },
    )
    .expect("gc_stress_split_with_tag: helper failed")
    .into_sexp()
}

/// Read the grouped Serde shapes while a tag or sentinel may allocate.
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_serde_split_readers() -> bool {
    use miniextendr_api::into_r::IntoR as _;
    use miniextendr_api::serde::{
        ResultShape, SplitShape, dataframe_to_results_split, dataframe_to_vec_split,
        result_to_dataframe, vec_to_dataframe_split,
    };
    #[derive(Debug, PartialEq, crate::serde::Serialize, crate::serde::Deserialize)]
    #[serde(crate = "crate::serde")]
    enum Event {
        Start { label: String },
        End,
    }
    let events = [
        Event::Start {
            label: "ready".into(),
        },
        Event::End,
    ];
    let shape = || SplitShape::PerVariantListWithTag {
        column: "kind".into(),
    };
    let parts = vec_to_dataframe_split(&events, shape()).unwrap();
    let round: Vec<Event> = dataframe_to_vec_split(parts.into_sexp(), shape(), None).unwrap();
    assert_eq!(round, events);

    #[derive(Debug, PartialEq, crate::serde::Serialize, crate::serde::Deserialize)]
    #[serde(crate = "crate::serde")]
    struct Row {
        text: String,
    }
    let rows: [Result<Row, Row>; 1] = [Err(Row {
        text: "error".into(),
    })];
    let split = result_to_dataframe(
        &rows,
        ResultShape::Split {
            empty_ok_sentinel: "empty",
        },
    )
    .unwrap();
    let round: Vec<Result<Row, Row>> =
        dataframe_to_results_split(split.into_sexp(), "empty").unwrap();
    assert_eq!(round, rows);
    true
}

/// Exercise `vec_to_dataframe_split(Collated)` under GC pressure. Drives
/// the `TaggedVariantRow` / `MapForwarder` collation path through the
/// schema-union machinery in `vec_to_dataframe`.
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_split_collated() -> SEXP {
    use miniextendr_api::into_r::IntoR as _;
    use miniextendr_api::serde::{SplitShape, vec_to_dataframe_split};

    #[derive(crate::serde::Serialize)]
    #[serde(crate = "crate::serde")]
    enum Event {
        Click { x: f64, y: f64 },
        Scroll { delta: f64 },
        KeyPress { code: String },
    }

    let rows: Vec<Event> = (0..30i32)
        .map(|i| match i % 3 {
            0 => Event::Click {
                x: f64::from(i),
                y: f64::from(i) * 2.0,
            },
            1 => Event::Scroll {
                delta: f64::from(i) * -0.5,
            },
            _ => Event::KeyPress {
                code: format!("k{i}"),
            },
        })
        .collect();

    vec_to_dataframe_split(
        &rows,
        SplitShape::Collated {
            column: "kind".into(),
        },
    )
    .expect("gc_stress_split_collated: helper failed")
    .into_sexp()
}

/// Hold a `DataFrameShape` across an R-allocation burst before converting —
/// the exact future-caller UAF #1265 closes.
///
/// Pre-#1265 the shape carried bare `DataFrame` views whose producing roots
/// (the split arm's `ProtectScope`, or the `DataFrame` handles deref'd
/// at the `Bare` boundary) released when the helper returned, so the shape
/// was sound only under an implicit "convert immediately, do not allocate in
/// between" contract. Now every leg rides its own root (`DataFrame` /
/// `Preserved`), so this fixture allocates heavily *between* the helper
/// call and the `IntoR` conversion, then validates the converted values.
/// Under `gctorture(TRUE)` every allocation is a full GC — an unrooted
/// partition would be reaped in the burst.
///
/// No arguments — suitable for the fast gctorture no-arg fixture sweep.
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_dataframe_shape_held() {
    use miniextendr_api::dataframe::{DataFrame, DataFrameShape, SplitResults};
    use miniextendr_api::serde::{
        ResultShape, SplitShape, result_to_dataframe, vec_to_dataframe_split,
    };

    #[derive(crate::serde::Serialize)]
    #[serde(crate = "crate::serde")]
    enum Event {
        Click { x: f64, y: f64 },
        Scroll { delta: f64 },
    }
    #[derive(crate::serde::Serialize)]
    #[serde(crate = "crate::serde")]
    struct OkRow {
        id: i32,
        value: f64,
    }
    #[derive(crate::serde::Serialize)]
    #[serde(crate = "crate::serde")]
    struct ErrRow {
        id: i32,
        reason: String,
    }

    let events: Vec<Event> = (0..24i32)
        .map(|i| {
            if i % 2 == 0 {
                Event::Click {
                    x: f64::from(i),
                    y: f64::from(i) * 2.0,
                }
            } else {
                Event::Scroll {
                    delta: f64::from(i) * -0.5,
                }
            }
        })
        .collect();

    // Force a burst of R allocations. Under gctorture(TRUE) every allocation
    // is a full GC — any unrooted frame inside a held shape is reclaimed here.
    let churn = || {
        for i in 0..32i32 {
            let v: Vec<f64> = (0..64).map(|j| f64::from(i + j)).collect();
            let _ = v.into_sexp();
            let s: Vec<Option<String>> = (0..8).map(|j| Some(format!("c{i}_{j}"))).collect();
            let _ = s.into_sexp();
        }
    };

    // PerVariantList (with tag): two partition handles held across the burst.
    {
        let shape = vec_to_dataframe_split(
            &events,
            SplitShape::PerVariantListWithTag {
                column: "variant".into(),
            },
        )
        .expect("shape_held: split failed");
        churn();
        // Read through the still-held handles first…
        let DataFrameShape::PerVariantList(parts) = &shape else {
            panic!("shape_held: expected PerVariantList");
        };
        assert_eq!(parts.len(), 2, "shape_held: partition count");
        for (name, df) in parts {
            assert_eq!(
                df.names()
                    .expect("text column names")
                    .first()
                    .map(String::as_str),
                Some("variant"),
                "shape_held: tag column lost in {name}"
            );
        }
        // …then convert and validate the assembled list.
        // SAFETY: R main thread. Root the converted list across the reads
        // below — `nrow()`/`from_sexp` go through `Rf_getAttrib(row.names)`,
        // which can allocate (compact row.names expand to an ALTREP range).
        let sexp = unsafe { OwnedProtect::new(shape.into_sexp()) };
        assert_eq!(sexp.xlength(), 2, "shape_held: list length");
        let names = sexp.get_names();
        assert_eq!(names.string_elt_str(0), Some("Click"));
        assert_eq!(names.string_elt_str(1), Some("Scroll"));
        let click = DataFrame::from_sexp(sexp.vector_elt(0)).expect("shape_held: Click partition");
        assert_eq!(click.nrow(), 12, "shape_held: Click nrow");
    }

    // Bare (collated): a single frame handle held across the burst.
    {
        let shape = vec_to_dataframe_split(
            &events,
            SplitShape::Collated {
                column: "kind".into(),
            },
        )
        .expect("shape_held: collated failed");
        churn();
        let DataFrameShape::Bare(df) = &shape else {
            panic!("shape_held: expected Bare");
        };
        assert_eq!(df.nrow(), 24, "shape_held: collated nrow");
        assert_eq!(
            df.names()
                .expect("text column names")
                .first()
                .map(String::as_str),
            Some("kind"),
            "shape_held: collated tag column"
        );
    }

    // Split with an Ok partition: both frame handles held across the burst.
    {
        let results: Vec<Result<OkRow, ErrRow>> = (0..20i32)
            .map(|i| {
                if i % 4 == 0 {
                    Err(ErrRow {
                        id: i,
                        reason: format!("err {i}"),
                    })
                } else {
                    Ok(OkRow {
                        id: i,
                        value: f64::from(i) * 1.5,
                    })
                }
            })
            .collect();
        let shape = result_to_dataframe(
            &results,
            ResultShape::Auto {
                empty_ok_sentinel: (),
            },
        )
        .expect("shape_held: result Auto failed");
        churn();
        // SAFETY: as above — root the converted list across the reads.
        let sexp = unsafe { OwnedProtect::new(shape.into_sexp()) };
        assert_eq!(sexp.xlength(), 2, "shape_held: results+error length");
        let ok_df =
            DataFrame::from_sexp(sexp.vector_elt(0)).expect("shape_held: results partition");
        assert_eq!(ok_df.nrow(), 15, "shape_held: Ok nrow");
        let err_df = DataFrame::from_sexp(sexp.vector_elt(1)).expect("shape_held: error partition");
        assert_eq!(err_df.nrow(), 5, "shape_held: Err nrow");
    }

    // Split with the all-Err sentinel: the `Preserved` handle's own root must
    // keep the sentinel STRSXP alive across the burst.
    {
        let all_err: Vec<Result<OkRow, ErrRow>> = (0..10i32)
            .map(|i| {
                Err(ErrRow {
                    id: i,
                    reason: format!("err {i}"),
                })
            })
            .collect();
        let shape = result_to_dataframe(
            &all_err,
            ResultShape::Split {
                empty_ok_sentinel: String::from("no ok rows"),
            },
        )
        .expect("shape_held: result Split failed");
        churn();
        let DataFrameShape::Split {
            results: SplitResults::None(sentinel),
            ..
        } = &shape
        else {
            panic!("shape_held: expected Split with sentinel");
        };
        assert_eq!(
            sentinel.as_sexp().string_elt_str(0),
            Some("no ok rows"),
            "shape_held: sentinel reclaimed"
        );
        // SAFETY: as above — root the converted list across the reads.
        let sexp = unsafe { OwnedProtect::new(shape.into_sexp()) };
        let results_slot = sexp.vector_elt(0);
        assert_eq!(
            results_slot.string_elt_str(0),
            Some("no ok rows"),
            "shape_held: sentinel slot corrupted"
        );
        let err_df =
            DataFrame::from_sexp(sexp.vector_elt(1)).expect("shape_held: all-err partition");
        assert_eq!(err_df.nrow(), 10, "shape_held: all-err nrow");
    }
}

// endregion

// region: factor-label dataframe_to_vec GC stress (issue #689)

/// Read a deferred string and a deferred factor label through the scalar
/// markers. Both inputs can allocate a CHARSXP on element access.
#[miniextendr(noexport)]
pub fn gc_stress_scalar_numeric() {
    use miniextendr_api::{AsInteger, AsNumeric, TryFromSexp};

    for source in [
        "as.character(42L)",
        "structure(2L, levels = as.character(41:44), class = 'factor')",
    ] {
        let value = miniextendr_api::r_str!(source).expect("deferred character input");
        let value = unsafe { OwnedProtect::new(value) };
        assert_eq!(
            AsNumeric::try_from_sexp(value.get()).expect("number").0,
            Some(42.0)
        );
        assert_eq!(
            AsInteger::try_from_sexp(value.get()).expect("integer").0,
            Some(42)
        );
    }
}

/// Hold borrowed strings of an ALTREP character column and of ALTREP factor
/// levels while the other cells of a serde row are read.
///
/// The frame's columns and levels are rooted once per conversion, the strings
/// its ALTREP vectors return once per row (`ChildRoots`). Collecting between
/// reading the strings and comparing them shows a row that lost one.
///
/// No arguments: suitable for the fast gctorture no-arg sweep.
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_serde_lazy_strings() -> i32 {
    use crate::serde::{Deserialize, Deserializer};
    use miniextendr_api::gc_protect::ProtectScope;
    use miniextendr_api::prelude::{IntoR, SEXP, SexpExt};
    use miniextendr_api::serde::dataframe_to_vec;

    struct Row;
    impl<'de> Deserialize<'de> for Row {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            #[derive(Deserialize)]
            #[serde(crate = "crate::serde")]
            struct Cells<'a> {
                text: &'a str,
                label: &'a str,
                id: i32,
            }
            let row = Cells::deserialize(deserializer)?;
            unsafe { miniextendr_api::sys::R_gc() };
            assert_eq!(row.text, format!("text-{}", row.id));
            assert_eq!(row.label, format!("label-{}", row.id));
            Ok(Row)
        }
    }

    let strings = |kind: &str| -> Vec<String> { (1..=8).map(|i| format!("{kind}-{i}")).collect() };
    // SAFETY: an R wrapper calls this on R's main thread, and the scope drops
    // after everything it roots.
    unsafe {
        let scope = ProtectScope::new();
        let text = scope.protect_raw(strings("text").into_sexp_altrep());
        let levels = scope.protect_raw(strings("label").into_sexp_altrep());
        let label = scope.protect_raw((1..=8).collect::<Vec<i32>>().into_sexp_altrep());
        label.set_levels(levels);
        label.set_class(scope.protect_raw("factor".into_sexp()));
        let id = scope.protect_raw((1..=8).collect::<Vec<i32>>().into_sexp());
        let frame = scope.protect_raw(SEXP::alloc_list(3));
        for (i, column) in (0..).zip([text, label, id]) {
            frame.set_vector_elt(i, column);
        }
        frame.set_names(scope.protect_raw(vec!["text", "label", "id"].into_sexp()));
        frame.set_row_names(scope.protect_raw(vec![i32::MIN, -8].into_sexp()));
        frame.set_class(scope.protect_raw("data.frame".into_sexp()));
        let rows: Vec<Row> = dataframe_to_vec(frame).expect("the frame has the row's columns");
        i32::try_from(rows.len()).expect("eight rows")
    }
}

/// Exercise the factor-label path through `dataframe_to_vec` under GC
/// pressure.
///
/// The factor branch in `CellDeserializer::deserialize_str/string/char/any`
/// reads `levels` (via `Rf_getAttrib`) and dereferences `STRING_ELT` on the
/// levels SEXP — a path that crosses a GC barrier. This fixture synthesises
/// a one-column factor data.frame internally, then runs `dataframe_to_vec`
/// to reconstruct `Vec<Row { status: String }>`. The intermediate factor +
/// data.frame SEXPs are protected via `OwnedProtect`; the deserialiser must
/// keep them rooted across the per-row label lookups.
///
/// No arguments — suitable for the fast gctorture no-arg sweep.
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_factor_labels() -> i32 {
    use crate::serde::Deserialize;
    use miniextendr_api::SEXPTYPE;
    use miniextendr_api::factor::{build_factor, build_levels_sexp};
    use miniextendr_api::gc_protect::OwnedProtect;
    use miniextendr_api::prelude::{SEXP, SexpExt};
    use miniextendr_api::serde::dataframe_to_vec;
    use miniextendr_api::sys::Rf_allocVector;

    #[derive(Deserialize, PartialEq, Debug)]
    #[serde(crate = "crate::serde")]
    struct Row {
        status: Option<String>,
    }

    let levels = ["active", "pending", "archived"];
    // Build 30 rows cycling through codes 1..=3 to exercise multiple label
    // hits per call, plus a few NA cells (NA_INTEGER → `status: None`).
    const NA: i32 = i32::MIN; // NA_INTEGER
    let codes: Vec<i32> = (0..30)
        .map(|i| if i % 7 == 0 { NA } else { i % 3 + 1 })
        .collect();

    // SAFETY: all R API calls happen on R's main thread (this fixture is
    // invoked via the #[miniextendr] wrapper), and every transient
    // allocation is protected before the next allocation can run GC.
    let df = unsafe {
        let levels_sexp = build_levels_sexp(&levels);
        let _levels_guard = OwnedProtect::new(levels_sexp);
        let col = build_factor(&codes, levels_sexp);
        let _col_guard = OwnedProtect::new(col);

        let list = Rf_allocVector(SEXPTYPE::VECSXP, 1);
        let _list_guard = OwnedProtect::new(list);
        list.set_vector_elt(0, col);

        let names_sexp = Rf_allocVector(SEXPTYPE::STRSXP, 1);
        let _names_guard = OwnedProtect::new(names_sexp);
        names_sexp.set_string_elt(0, SEXP::charsxp("status"));
        list.set_names(names_sexp);

        let class_sexp = Rf_allocVector(SEXPTYPE::STRSXP, 1);
        let _class_guard = OwnedProtect::new(class_sexp);
        class_sexp.set_string_elt(0, SEXP::charsxp("data.frame"));
        list.set_class(class_sexp);

        let row_names = Rf_allocVector(SEXPTYPE::INTSXP, 2);
        let _rn_guard = OwnedProtect::new(row_names);
        row_names.set_integer_elt(0, i32::MIN);
        row_names.set_integer_elt(1, -i32::try_from(codes.len()).expect("row count fits i32"));
        list.set_row_names(row_names);

        // Hand `list` to dataframe_to_vec while every transient is still
        // protected — the inner guards drop at the end of this block, but
        // by then the only live SEXP we care about (`list`) is unprotected
        // and immediately consumed.
        dataframe_to_vec::<Row>(list).expect("gc_stress_factor_labels: dataframe_to_vec failed")
    };

    assert_eq!(df.len(), codes.len());
    let mut na_count = 0;
    for (i, row) in df.iter().enumerate() {
        match (&row.status, codes[i]) {
            (None, NA) => na_count += 1,
            (Some(label), code) if code != NA => assert!(
                levels.contains(&label.as_str()),
                "unexpected label at row {i}: {label}"
            ),
            other => panic!("row {i} mismatch: {:?} vs code {}", other, codes[i]),
        }
    }
    assert!(na_count > 0, "fixture should exercise NA rows");
    df.len() as i32
}

// endregion

// region: typed_dataframe! (#698)

/// Exercise the `typed_dataframe!`-generated `TryFromSexp` impl under GC
/// pressure.
///
/// Synthesises an R `data.frame` from scratch, drives it through
/// `TheophDf::try_from_sexp`, and then forces every per-column borrowed
/// accessor to read its slice. The accessors call
/// `RNativeType::dataptr_mut` which is the path most likely to surface
/// PROTECT-discipline bugs (each column is allocated then promoted into a
/// generic VECSXP via `from_raw_pairs`, then attribute-tagged into a
/// data.frame).
///
/// No arguments — suitable for the fast gctorture no-arg fixture sweep.
#[miniextendr(noexport)]
pub fn gc_stress_typed_dataframe() {
    use crate::typed_dataframe_tests::TheophDf;
    use miniextendr_api::IntoR as _;
    use miniextendr_api::from_r::TryFromSexp as _;
    use miniextendr_api::gc_protect::ProtectScope;
    use miniextendr_api::list::List;

    // Construct a Theoph-shaped data.frame internally.
    //
    // Each column SEXP must be PROTECTed before `List::from_raw_pairs`
    // takes ownership — the docs say "The input SEXPs should already
    // be protected." Without this, gctorture(TRUE) (and even normal
    // R-devel runs) can reap unprotected column SEXPs while the names
    // STRSXP is being built.
    let nrow = 12usize;
    let subject: Vec<i32> = (0..nrow as i32).collect();
    let weight: Vec<f64> = (0..nrow).map(|i| 60.0 + i as f64).collect();
    let dose: Vec<f64> = vec![320.0; nrow];
    let time: Vec<f64> = (0..nrow).map(|i| i as f64 * 0.5).collect();
    let conc: Vec<f64> = (0..nrow).map(|i| 1.0 + i as f64 * 0.1).collect();

    let scope = unsafe { ProtectScope::new() };
    let subject_sexp = unsafe { scope.protect_raw(subject.into_sexp()) };
    let weight_sexp = unsafe { scope.protect_raw(weight.into_sexp()) };
    let dose_sexp = unsafe { scope.protect_raw(dose.into_sexp()) };
    let time_sexp = unsafe { scope.protect_raw(time.into_sexp()) };
    let conc_sexp = unsafe { scope.protect_raw(conc.into_sexp()) };

    // SAFETY: scope holds every column before the list allocates.
    let list = unsafe {
        List::from_raw_pairs(vec![
            ("subject", subject_sexp),
            ("weight", weight_sexp),
            ("dose", dose_sexp),
            ("time", time_sexp),
            ("conc", conc_sexp),
        ])
    };
    // Root the container: from_raw_pairs' internal guards drop on return, so
    // the fresh VECSXP is unprotected while as_data_frame() allocates its
    // class / row.names attributes and TryFromSexp validates. Without this,
    // gctorture reaps the container and the names attribute reads back nil
    // once the cell is reused ("DataFrame always carries a names attribute").
    unsafe { scope.protect_raw(list.as_sexp()) };
    let df = list
        .as_data_frame()
        .expect("synthetic data.frame promotion should succeed");
    let sexp = df.as_sexp();

    // Drive the validating TryFromSexp path. The result stores per-column
    // SEXPs as plain fields; the surrounding data.frame SEXP is owned by
    // `df` (held alive by `sexp`).
    let theoph = TheophDf::try_from_sexp(sexp).expect("TheophDf validation should succeed");

    // Force every accessor to read its slice — this calls
    // `dataptr_mut` on every column SEXP, exercising any PROTECT
    // problems in storage.
    let subj_sum: i32 = theoph.subject().iter().copied().sum();
    let weight_sum: f64 = theoph.weight().iter().copied().sum();
    let dose_sum: f64 = theoph.dose().iter().copied().sum();
    let time_sum: f64 = theoph.time().iter().copied().sum();
    let conc_sum: f64 = theoph.conc().iter().copied().sum();
    assert_eq!(theoph.nrow(), nrow);
    assert!(subj_sum >= 0);
    assert!(weight_sum > 0.0);
    assert!(dose_sum > 0.0);
    assert!(time_sum >= 0.0);
    assert!(conc_sum > 0.0);

    // Optional column was absent in this fixture.
    assert!(theoph.flag().is_none());

    drop(scope);

    // Now repeat the dance with the optional column populated, so the
    // `Option<SEXP>` storage path is also stressed.
    let subject2: Vec<i32> = (0..nrow as i32).collect();
    let weight2: Vec<f64> = (0..nrow).map(|i| 50.0 + i as f64).collect();
    let dose2: Vec<f64> = vec![160.0; nrow];
    let time2: Vec<f64> = (0..nrow).map(|i| i as f64).collect();
    let conc2: Vec<f64> = (0..nrow).map(|i| 2.0 + i as f64 * 0.25).collect();
    let flag2: Vec<i32> = (0..nrow as i32).map(|i| i % 2).collect();

    let scope2 = unsafe { ProtectScope::new() };
    let subject2_sexp = unsafe { scope2.protect_raw(subject2.into_sexp()) };
    let weight2_sexp = unsafe { scope2.protect_raw(weight2.into_sexp()) };
    let dose2_sexp = unsafe { scope2.protect_raw(dose2.into_sexp()) };
    let time2_sexp = unsafe { scope2.protect_raw(time2.into_sexp()) };
    let conc2_sexp = unsafe { scope2.protect_raw(conc2.into_sexp()) };
    let flag2_sexp = unsafe { scope2.protect_raw(flag2.into_sexp()) };

    // SAFETY: scope2 holds every column before the list allocates.
    let list2 = unsafe {
        List::from_raw_pairs(vec![
            ("subject", subject2_sexp),
            ("weight", weight2_sexp),
            ("dose", dose2_sexp),
            ("time", time2_sexp),
            ("conc", conc2_sexp),
            ("flag", flag2_sexp),
        ])
    };
    // Same rooting as above: the container outlives from_raw_pairs' guards.
    unsafe { scope2.protect_raw(list2.as_sexp()) };
    let df2 = list2
        .as_data_frame()
        .expect("synthetic data.frame promotion should succeed");
    let sexp2 = df2.as_sexp();

    let theoph2 =
        TheophDf::try_from_sexp(sexp2).expect("TheophDf validation should succeed (with flag)");
    let flag_sum: i32 = theoph2
        .flag()
        .expect("flag column should be present")
        .iter()
        .copied()
        .sum();
    assert!(flag_sum >= 0);
}

// endregion

// region: rayon RDataFrameBuilder

/// Exercise `RDataFrameBuilder` parallel column-fill under GC pressure.
///
/// Builds a heterogeneous data.frame (numeric `x`, integer `y`, character
/// `label` with interspersed `NA`) via the parallel builder, across two column
/// shapes:
///
/// 1. A balanced 3-column frame (`x`/`y`/`label`).
/// 2. A **few-long-columns** frame (one numeric + one character, both spanning
///    enough rows to split into many row-range chunks) — the shape the flattened
///    `(column, row-range)` work-list targets, and the one most likely to expose
///    a PROTECT-window bug because the parallel pass touches many disjoint slices
///    of the same column buffers.
///
/// The builder allocates each column SEXP serially, holds them protected across
/// subsequent column / names / row.names / class allocations, and assembles the
/// parent `VECSXP`. This is exactly the SEXP-across-allocation path that needs a
/// gctorture pass. No arguments — suitable for the fast gctorture sweep.
#[cfg(feature = "rayon")]
#[miniextendr(noexport)]
pub fn gc_stress_dataframe_rayon() {
    // Shape 1: balanced 3-column frame.
    build_and_check_rayon_df(200);

    // Shape 2: few-long-columns frame (the flattening target).
    build_and_check_rayon_df_tall(5000);
}

/// Build a 3-column (`f64`/`i32`/`character`) rayon data.frame and assert it.
#[cfg(feature = "rayon")]
fn build_and_check_rayon_df(nrow: usize) {
    use miniextendr_api::gc_protect::ProtectScope;
    use miniextendr_api::rayon_bridge::RDataFrameBuilder;

    let df = RDataFrameBuilder::new(nrow)
        .column::<f64>("x", |chunk: &mut [f64], offset: usize| {
            for (i, slot) in chunk.iter_mut().enumerate() {
                *slot = ((offset + i) as f64).sqrt();
            }
        })
        .column::<i32>("y", |chunk: &mut [i32], offset: usize| {
            for (i, slot) in chunk.iter_mut().enumerate() {
                *slot = (offset + i) as i32 * 3;
            }
        })
        .column_str("label", |i: usize| {
            if i % 7 == 6 {
                None
            } else {
                Some(format!("row_{i}"))
            }
        })
        .build();

    // Force materialization of every column under the same protect scope so any
    // stale/freed column surfaces. The builder leaves `df` unprotected, so
    // protect it before reading.
    let scope = unsafe { ProtectScope::new() };
    let df = unsafe { scope.protect_raw(df.as_sexp()) };
    assert!(df.is_data_frame());
    assert_eq!(df.xlength(), 3);

    let x = df.vector_elt(0);
    let y = df.vector_elt(1);
    let label = df.vector_elt(2);
    assert_eq!(x.xlength() as usize, nrow);
    assert_eq!(y.xlength() as usize, nrow);
    assert_eq!(label.xlength() as usize, nrow);

    let x_slice: &[f64] = unsafe { x.as_slice() };
    let y_slice: &[i32] = unsafe { y.as_slice() };
    let x_sum: f64 = x_slice.iter().copied().sum();
    let y_sum: i32 = y_slice.iter().copied().sum();
    assert!(x_sum > 0.0);
    assert!(y_sum > 0);

    // Touch each CHARSXP, including the NA slots.
    let mut na_count = 0usize;
    for i in 0..nrow as isize {
        if label.string_elt_str(i).is_none() {
            na_count += 1;
        }
    }
    assert!(na_count > 0);

    drop(scope);
}

/// Build a few-long-columns rayon data.frame (one `f64` + one character column,
/// `nrow` rows) and assert it. This shape splits each column into many row-range
/// chunks, exercising the flattened work-list's disjoint-slice writes.
#[cfg(feature = "rayon")]
fn build_and_check_rayon_df_tall(nrow: usize) {
    use miniextendr_api::gc_protect::ProtectScope;
    use miniextendr_api::rayon_bridge::RDataFrameBuilder;

    let df = RDataFrameBuilder::new(nrow)
        .column::<f64>("v", |chunk: &mut [f64], offset: usize| {
            for (i, slot) in chunk.iter_mut().enumerate() {
                *slot = (offset + i) as f64 * 0.5;
            }
        })
        .column_str("s", |i: usize| {
            if i % 11 == 10 {
                None
            } else {
                Some(format!("v_{i}"))
            }
        })
        .build();

    let scope = unsafe { ProtectScope::new() };
    let df = unsafe { scope.protect_raw(df.as_sexp()) };
    assert!(df.is_data_frame());
    assert_eq!(df.xlength(), 2);

    let v = df.vector_elt(0);
    let s = df.vector_elt(1);
    assert_eq!(v.xlength() as usize, nrow);
    assert_eq!(s.xlength() as usize, nrow);

    // Every native slot must equal its index formula — catches any chunk that
    // was skipped or double-written by the flattened scheduler.
    let v_slice: &[f64] = unsafe { v.as_slice() };
    for (i, &val) in v_slice.iter().enumerate() {
        assert_eq!(val, i as f64 * 0.5);
    }

    // Touch every CHARSXP including the NA slots.
    let mut na_count = 0usize;
    for i in 0..nrow as isize {
        if s.string_elt_str(i).is_none() {
            na_count += 1;
        }
    }
    assert!(na_count > 0);

    drop(scope);
}

// endregion

// region: DataFrame::builder serial (non-rayon) GC-stress fixture (#1055)

/// Exercise `DataFrame::builder` on the **non-rayon** (serial) fill path under GC
/// pressure.
///
/// rpkg compiles with `rayon` **off** by default, so this fixture drives the
/// serial fill branch of `RDataFrameBuilder::build` (#1055) — proving the builder
/// surface is reachable and correct without the `rayon` feature. It uses the
/// public `DataFrame::builder(nrow)` entry point (no `rayon_bridge` import), then
/// materializes every column under a single protect scope so any stale/freed
/// column surfaces. The builder allocates each column SEXP serially and holds it
/// protected across the subsequent column / names / row.names / class allocations
/// — the SEXP-across-allocation path that needs a gctorture pass. No arguments —
/// suitable for the fast gctorture sweep.
#[miniextendr(noexport)]
pub fn gc_stress_dataframe_builder_serial() {
    use miniextendr_api::dataframe::DataFrame;
    use miniextendr_api::gc_protect::ProtectScope;

    let nrow = 256usize;
    let df = DataFrame::builder(nrow)
        .column::<f64>("x", |chunk: &mut [f64], offset: usize| {
            for (i, slot) in chunk.iter_mut().enumerate() {
                *slot = (offset + i) as f64;
            }
        })
        .column::<i32>("y", |chunk: &mut [i32], offset: usize| {
            for (i, slot) in chunk.iter_mut().enumerate() {
                *slot = (offset + i) as i32 * 2;
            }
        })
        .column_str("label", |i: usize| {
            if i % 5 == 4 {
                None
            } else {
                Some(format!("row_{i}"))
            }
        })
        .build();

    // The builder leaves `df` unprotected; protect before reading.
    let scope = unsafe { ProtectScope::new() };
    let df = unsafe { scope.protect_raw(df.as_sexp()) };
    assert!(df.is_data_frame());
    assert_eq!(df.xlength(), 3);

    let x = df.vector_elt(0);
    let y = df.vector_elt(1);
    let label = df.vector_elt(2);
    assert_eq!(x.xlength() as usize, nrow);
    assert_eq!(y.xlength() as usize, nrow);
    assert_eq!(label.xlength() as usize, nrow);

    // Serial fill writes the full range once: every slot must match its formula.
    let x_slice: &[f64] = unsafe { x.as_slice() };
    let y_slice: &[i32] = unsafe { y.as_slice() };
    for (i, &val) in x_slice.iter().enumerate() {
        assert_eq!(val, i as f64);
    }
    for (i, &val) in y_slice.iter().enumerate() {
        assert_eq!(val, i as i32 * 2);
    }

    // Touch every CHARSXP, including the NA slots.
    let mut na_count = 0usize;
    for i in 0..nrow as isize {
        if label.string_elt_str(i).is_none() {
            na_count += 1;
        }
    }
    assert!(na_count > 0);

    drop(scope);
}

// endregion

// region: enum reader GC-stress fixtures (#807)
//
// The enum reader allocates sub-frames (via `select` + `strip_prefix` + `select_rows`)
// while holding column SEXPs — a pattern that requires PROTECT discipline across
// the per-column loop. These no-arg fixtures exercise that path under gctorture(TRUE).

/// Exercise the nested-payload enum flatten reader under GC pressure.
///
/// Builds a `RETracked` frame with the writer, holds the df SEXP live, then reads
/// it back with `Vec::<RETracked>::from_dataframe`. The reader calls `select` +
/// `strip_prefix` + `select_rows` + inner reader, each of which may fire GC.
/// No arguments — suitable for the fast gctorture no-arg fixture sweep.
#[miniextendr(noexport)]
pub fn gc_stress_reader_enum_flatten() {
    use crate::dataframe_reader_enum_roundtrip_test::{REStatus, RETracked};
    use miniextendr_api::dataframe::{DataFrame, FromDataFrame, IntoDataFrame};
    use miniextendr_api::into_r::IntoR as _;

    let rows = vec![
        RETracked::Tracked {
            id: 1,
            status: REStatus::Ok,
        },
        RETracked::Tracked {
            id: 2,
            status: REStatus::Err { code: 500 },
        },
        RETracked::Other { id: 3 },
        RETracked::Tracked {
            id: 4,
            status: REStatus::Ok,
        },
    ];
    let df_sexp = rows.into_dataframe().unwrap().into_sexp();
    // Root the writer-produced frame across the read-back. A Rust binding does NOT
    // protect an R SEXP, so under gctorture(TRUE) the sub-frame select/densify
    // allocations would reclaim the parent frame mid-read. In real usage the input
    // frame is an R-rooted call argument; the fixture stands in for that root.
    let _df_guard = unsafe { miniextendr_api::OwnedProtect::new(df_sexp) };
    let frame = DataFrame::from_sexp(df_sexp).unwrap();
    let back: Vec<RETracked> = <Vec<RETracked>>::from_dataframe(&frame).unwrap();
    assert_eq!(back.len(), 4);
}

/// Exercise the as_factor unit-enum reader under GC pressure.
///
/// Builds a `REMove` frame with the writer, holds the df SEXP live, then reads
/// it back with `Vec::<REMove>::from_dataframe`. The reader calls
/// `UnitEnumFactor::read_optional_factor_column` which validates levels and reads INTSXP
/// elements — exercises the factor PROTECT path.
/// No arguments — suitable for the fast gctorture no-arg fixture sweep.
#[miniextendr(noexport)]
pub fn gc_stress_reader_enum_factor() {
    use crate::dataframe_reader_enum_roundtrip_test::{REDir, REMove};
    use miniextendr_api::dataframe::{DataFrame, FromDataFrame, IntoDataFrame};
    use miniextendr_api::into_r::IntoR as _;

    let rows = vec![
        REMove::Move {
            id: 1,
            dir: REDir::East,
        },
        REMove::Stop { id: 2 },
        REMove::Move {
            id: 3,
            dir: REDir::South,
        },
        REMove::Stop { id: 4 },
        REMove::Move {
            id: 5,
            dir: REDir::North,
        },
    ];
    let df_sexp = rows.into_dataframe().unwrap().into_sexp();
    // Root the writer-produced frame across the read-back. A Rust binding does NOT
    // protect an R SEXP, so under gctorture(TRUE) the factor-level allocations in the
    // reader would reclaim the parent frame mid-read. In real usage the input frame is
    // an R-rooted call argument; the fixture stands in for that root.
    let _df_guard = unsafe { miniextendr_api::OwnedProtect::new(df_sexp) };
    let frame = DataFrame::from_sexp(df_sexp).unwrap();
    let back: Vec<REMove> = <Vec<REMove>>::from_dataframe(&frame).unwrap();
    assert_eq!(back.len(), 5);
}

/// Exercise the map-column enum reader under GC pressure.
///
/// Builds a `REMapB` frame with the writer, holds the df SEXP live, then reads it
/// back with `Vec::<REMapB>::from_dataframe`. The reader walks the `tally_keys` /
/// `tally_values` VECSXP list-columns, converting each row's element via
/// `Vec<elem>: TryFromSexp` — exercises the list-column regroup path (NULL rows,
/// empty-map rows, and populated rows all present in the fixture frame).
/// No arguments — suitable for the fast gctorture no-arg fixture sweep.
#[miniextendr(noexport)]
pub fn gc_stress_reader_enum_map() {
    use crate::dataframe_reader_enum_roundtrip_test::REMapB;
    use miniextendr_api::dataframe::{DataFrame, FromDataFrame, IntoDataFrame};
    use miniextendr_api::into_r::IntoR as _;
    use std::collections::BTreeMap;

    let rows = vec![
        REMapB::Tally {
            label: "a".to_string(),
            tally: BTreeMap::from([("x".to_string(), 1i32), ("y".to_string(), 2i32)]),
        },
        REMapB::Empty {
            label: "b".to_string(),
        },
        REMapB::Tally {
            label: "c".to_string(),
            tally: BTreeMap::new(),
        },
        REMapB::Tally {
            label: "d".to_string(),
            tally: BTreeMap::from([("z".to_string(), 9i32)]),
        },
    ];
    let df_sexp = rows.into_dataframe().unwrap().into_sexp();
    // Root the writer-produced frame across the read-back. A Rust binding does NOT
    // protect an R SEXP, so under gctorture(TRUE) a later allocation would reclaim it
    // mid-read. In real usage the input frame is an R-rooted call argument; the fixture
    // stands in for that root.
    let _df_guard = unsafe { miniextendr_api::OwnedProtect::new(df_sexp) };
    let frame = DataFrame::from_sexp(df_sexp).unwrap();
    let back: Vec<REMapB> = <Vec<REMapB>>::from_dataframe(&frame).unwrap();
    assert_eq!(back.len(), 4);
}

// endregion

// region: Arrow RecordBatch materialization (#867)

/// Keep R-backed Arrow buffers reachable while their worker releases await the next call.
#[cfg(feature = "arrow")]
#[miniextendr(noexport)]
pub fn gc_stress_arrow_worker_release() -> Result<(), miniextendr_api::condition::RError> {
    // webR runs without native worker threads.
    #[cfg(not(target_arch = "wasm32"))]
    {
        use miniextendr_api::arrow_impl::alloc_r_backed_buffer;
        let mut buffers = Vec::with_capacity(70);
        for i in 0..70 {
            let len = if i % 2 == 0 { 0 } else { 4 };
            let (buffer, _) = unsafe { alloc_r_backed_buffer::<i32>(len)? };
            buffers.push(buffer);
        }
        std::thread::spawn(move || drop(buffers)).join().unwrap();
        unsafe { miniextendr_api::sys::R_gc() };
        miniextendr_api::unwind_protect::with_r_unwind_protect(SEXP::nil, None);
    }
    Ok(())
}

/// Materialize a `RecordBatch` whose columns are *sliced views* of R-backed
/// Arrow buffers, exercising `RecordBatch::into_sexp` → `arrow_chunks_to_sexp`
/// → the per-array zero-copy SEXP-recovery path under GC pressure.
///
/// Regression fixture for #867. The subquery fixture (now folded into
/// `test_df_sql_query`) segfaulted on the strict
/// glibc Linux runner because DataFusion's contiguous-run filter optimization
/// returns a *slice* of the R-backed input column: `values().as_ptr()` then
/// points into the middle of the R vector, and the speculative recovery probe
/// of the time (which subtracted the SEXPREC header offset from the data
/// pointer, since replaced by the buffer registry) read off into unrelated memory and false-positived as a "recovered SEXP".
/// The crash was heap-layout-dependent — deterministic on the strict runner,
/// silent elsewhere — so a no-arg fixture is the only portable guard.
///
/// This fixture builds R-backed `Int32Array`/`Float64Array` columns, slices
/// them (offset > 0, the exact filter-optimization shape), assembles a
/// `RecordBatch`, and drives the production materialization. It then verifies
/// the resulting data.frame holds the correct values — a false-positive
/// recovery would yield wrong values or corrupt memory rather than copying.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[cfg(feature = "arrow")]
#[miniextendr(noexport)]
pub fn gc_stress_arrow_sliced_recordbatch() {
    use miniextendr_api::arrow_impl::{
        ArrayRef, DataType, Field, Float64Array, Int32Array, RecordBatch, Schema,
    };
    use miniextendr_api::from_r::TryFromSexp;
    use miniextendr_api::into_r::IntoR;
    use miniextendr_api::prelude::SexpExt;
    use std::sync::Arc;

    // Build R-backed Arrow arrays from fresh R vectors, then slice them so the
    // value pointer is advanced into the middle of the R buffer (offset = 2),
    // matching DataFusion's contiguous-run filter output.
    let xi_sexp = vec![1i32, 2, 3, 4, 5].into_sexp();
    let _xi_guard = unsafe { miniextendr_api::OwnedProtect::new(xi_sexp) };
    let xi = Int32Array::try_from_sexp(xi_sexp).expect("int32 from R");

    let yf_sexp = vec![10.0f64, 20.0, 30.0, 40.0, 50.0].into_sexp();
    let _yf_guard = unsafe { miniextendr_api::OwnedProtect::new(yf_sexp) };
    let yf = Float64Array::try_from_sexp(yf_sexp).expect("float64 from R");

    let x_slice = xi.slice(2, 3); // c(3L, 4L, 5L)
    let y_slice = yf.slice(2, 3); // c(30, 40, 50)

    let schema = Arc::new(Schema::new(vec![
        Field::new("x", DataType::Int32, false),
        Field::new("y", DataType::Float64, false),
    ]));
    let cols: Vec<ArrayRef> = vec![Arc::new(x_slice), Arc::new(y_slice)];
    let batch = RecordBatch::try_new(schema, cols).expect("record batch");

    // Drive the production materialization (the path a subquery via
    // test_df_sql_query hits).
    let out = batch.into_sexp();
    let _out_guard = unsafe { miniextendr_api::OwnedProtect::new(out) };

    // Honest check: the data.frame must hold the correct sliced values, proving
    // the materialization copied rather than returning a bogus recovered SEXP.
    let names = out.get_names();
    assert_eq!(names.len(), 2);
    let x_col = out.vector_elt(0);
    let y_col = out.vector_elt(1);
    let xs: &[i32] = unsafe { x_col.as_slice() };
    let ys: &[f64] = unsafe { y_col.as_slice() };
    assert_eq!(xs, [3, 4, 5]);
    assert_eq!(ys, [30.0, 40.0, 50.0]);
}

/// Materialize a one-row `RecordBatch` built the way DataFusion builds a
/// global aggregate's columns: `PrimitiveArray::from_value(v, 1)`, which is a
/// `vec![v; 1]` buffer with offset 0 and exactly `len * size_of::<T>()` bytes of
/// capacity. That shape passed the old buffer-shape gate, so every conversion
/// read the heap bytes in front of the `Vec` as an R vector header; when they
/// looked like one, the data.frame got a bogus SEXP into memory freed with the
/// batch (the "RDataFrame global aggregation" segfault). The column must come
/// back as a fresh copy with the right value.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[cfg(feature = "arrow")]
#[miniextendr(noexport)]
pub fn gc_stress_arrow_from_value_recordbatch() {
    use miniextendr_api::arrow_impl::{
        ArrayRef, DataType, Field, Float64Array, Int32Array, RecordBatch, Schema,
    };
    use miniextendr_api::into_r::IntoR;
    use miniextendr_api::prelude::SexpExt;
    use std::sync::Arc;

    for _ in 0..20 {
        let schema = Arc::new(Schema::new(vec![
            Field::new("avg_y", DataType::Float64, false),
            Field::new("max_x", DataType::Int32, false),
        ]));
        let cols: Vec<ArrayRef> = vec![
            Arc::new(Float64Array::from_value(30.0, 1)),
            Arc::new(Int32Array::from_value(5, 1)),
        ];
        let batch = RecordBatch::try_new(schema, cols).expect("record batch");
        let out = batch.into_sexp();
        let _out_guard = unsafe { miniextendr_api::OwnedProtect::new(out) };
        let avg: &[f64] = unsafe { out.vector_elt(0).as_slice() };
        let max: &[i32] = unsafe { out.vector_elt(1).as_slice() };
        assert_eq!(avg, [30.0]);
        assert_eq!(max, [5]);
    }
}

/// Run a real one-row DataFusion aggregate (SUM, AVG, MAX over R-backed
/// input columns) and materialize the result under GC pressure. This is the
/// end-to-end path of the "RDataFrame global aggregation" segfault: the
/// aggregate's output columns are fresh Rust buffers and must be copied.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[cfg(feature = "datafusion")]
#[miniextendr(noexport)]
pub fn gc_stress_datafusion_global_aggregate() {
    use miniextendr_api::arrow_impl::{
        ArrayRef, Field, Float64Array, Int32Array, RecordBatch, Schema,
    };
    use miniextendr_api::datafusion_impl::RSessionContext;
    use miniextendr_api::from_r::TryFromSexp;
    use miniextendr_api::into_r::IntoR;
    use miniextendr_api::prelude::SexpExt;
    use std::sync::Arc;

    let x = vec![1i32, 2, 3].into_sexp();
    let _x_guard = unsafe { miniextendr_api::OwnedProtect::new(x) };
    let y = vec![10.0f64, 20.0, 30.0].into_sexp();
    let _y_guard = unsafe { miniextendr_api::OwnedProtect::new(y) };
    let x: ArrayRef = Arc::new(Int32Array::try_from_sexp(x).expect("int32 from R"));
    let y: ArrayRef = Arc::new(Float64Array::try_from_sexp(y).expect("float64 from R"));
    let schema = Arc::new(Schema::new(vec![
        Field::new("x", x.data_type().clone(), false),
        Field::new("y", y.data_type().clone(), false),
    ]));
    let context = RSessionContext::new();
    context
        .register_record_batch(
            "t",
            RecordBatch::try_new(schema, vec![x, y]).expect("record batch"),
        )
        .expect("register table");
    let out = context
        .sql_to_record_batch("SELECT SUM(y) AS total, AVG(y) AS avg_y, MAX(x) AS max_x FROM t")
        .expect("aggregate query")
        .into_sexp();
    let _out_guard = unsafe { miniextendr_api::OwnedProtect::new(out) };
    assert_eq!(out.vector_elt(0).real_elt(0), 60.0);
    assert_eq!(out.vector_elt(1).real_elt(0), 20.0);
    assert_eq!(out.vector_elt(2).integer_elt(0), 3);
}

/// Convert a batch whose columns become nested R objects: a list of character
/// vectors, a data frame of a factor and a `POSIXct`, and a list of raw
/// vectors. Each element is allocated while the list or data frame it goes
/// into and the batch's own data frame are held, so those must be protected.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[cfg(feature = "arrow")]
#[miniextendr(noexport)]
pub fn gc_stress_arrow_nested_columns() {
    use miniextendr_api::arrow_impl::arrow_array::{
        BinaryArray, StructArray,
        builder::{LargeListBuilder, StringBuilder},
        types::Int8Type,
    };
    use miniextendr_api::arrow_impl::arrow_buffer::NullBuffer;
    use miniextendr_api::arrow_impl::{
        ArrayRef, DictionaryArray, RecordBatch, TimestampMicrosecondArray,
    };
    use miniextendr_api::expression::{RCall, r_eval_str_global};
    use std::sync::Arc;

    let words: ArrayRef = {
        let mut lists = LargeListBuilder::new(StringBuilder::new());
        lists.append_value([Some("one"), None, Some("three")]);
        lists.append_null();
        lists.append_value([Some("four")]);
        Arc::new(lists.finish())
    };
    let visit: ArrayRef = {
        let arm: DictionaryArray<Int8Type> = ["b", "a", "b"].into_iter().collect();
        let at = TimestampMicrosecondArray::from(vec![1_500_000, 2_000_000, 0]);
        let columns = StructArray::try_from(vec![
            ("arm", Arc::new(arm) as ArrayRef),
            ("at", Arc::new(at.with_timezone("Asia/Tokyo")) as ArrayRef),
        ])
        .expect("two columns of three rows");
        let (fields, columns, _) = columns.into_parts();
        let nulls = NullBuffer::from(vec![true, true, false]);
        Arc::new(StructArray::new(fields, columns, Some(nulls)))
    };
    let blob: ArrayRef = Arc::new(BinaryArray::from(vec![
        Some(&b"\x01\x02"[..]),
        None,
        Some(b""),
    ]));

    let out = RecordBatch::try_from_iter_with_nullable([
        ("words", words, true),
        ("visit", visit, true),
        ("blob", blob, true),
    ])
    .expect("columns of three rows")
    .into_sexp();
    let out = unsafe { OwnedProtect::new(out) };
    let expected = unsafe {
        r_eval_str_global(
            r#"structure(
                list(
                    words = list(c("one", NA, "three"), NULL, "four"),
                    visit = data.frame(
                        arm = factor(c("b", "a", NA), levels = c("b", "a")),
                        at = .POSIXct(c(1.5, 2, NA), tz = "Asia/Tokyo")
                    ),
                    blob = list(as.raw(1:2), NULL, raw())
                ),
                class = "data.frame", row.names = 1:3
            )"#,
        )
    };
    let expected = unsafe { OwnedProtect::new(expected.expect("a valid expression")) };
    let shown = unsafe { RCall::new("deparse").arg(out.get()).eval_base() };
    let shown = unsafe { OwnedProtect::new(shown.expect("deparse() runs")) };
    assert!(
        out.get().is_identical(expected.get()),
        "got {:?}",
        <Vec<String> as miniextendr_api::TryFromSexp>::try_from_sexp(shown.get())
    );
}

/// Fill the columns of one data frame from three batches: strings, a factor
/// whose dictionaries differ, a list of character vectors, and a data frame of
/// a factor and a `POSIXct`. Every column is allocated once and filled while
/// the data frame and the earlier columns are held.
///
/// No arguments, so the fast `gctorture(TRUE)` sweep runs it (#430).
#[cfg(feature = "arrow")]
#[miniextendr(noexport)]
pub fn gc_stress_arrow_batches() {
    use miniextendr_api::arrow_impl::arrow_array::{
        Array, ListArray, StringArray, StructArray,
        builder::{ListBuilder, StringBuilder},
    };
    use miniextendr_api::arrow_impl::{
        ArrayRef, Field, RecordBatch, RecordBatches, StringDictionaryArray,
        TimestampMicrosecondArray,
    };
    use miniextendr_api::expression::r_eval_str_global;
    use std::sync::Arc;

    let batch = |names: Vec<Option<&str>>, seconds: i64| {
        let factor: StringDictionaryArray = names.iter().copied().collect();
        let words: ListArray = {
            let mut lists = ListBuilder::new(StringBuilder::new());
            for name in &names {
                lists.append_option(name.map(|name| [Some(name), None]));
            }
            lists.finish()
        };
        let at = TimestampMicrosecondArray::from(vec![seconds * 1_000_000; names.len()]);
        // `StructArray::try_from` would declare a field nullable only in the
        // batches where it holds a null, so the types would differ.
        let at = at.with_timezone("Asia/Tokyo");
        let fields = vec![
            Field::new("arm", factor.data_type().clone(), true),
            Field::new("at", at.data_type().clone(), true),
        ];
        let columns: Vec<ArrayRef> = vec![Arc::new(factor.clone()), Arc::new(at)];
        let visit = StructArray::new(fields.into(), columns, None);
        RecordBatch::try_from_iter_with_nullable([
            ("name", Arc::new(StringArray::from(names)) as ArrayRef, true),
            ("arm", Arc::new(factor) as ArrayRef, true),
            ("words", Arc::new(words) as ArrayRef, true),
            ("visit", Arc::new(visit) as ArrayRef, true),
        ])
        .expect("columns of one length")
    };
    let first = batch(vec![Some("b"), None], 1);
    let out = RecordBatches::try_new(
        first.schema(),
        [
            first,
            batch(vec![], 2),
            batch(vec![Some("a"), Some("b")], 3),
        ],
    )
    .expect("batches of one schema")
    .into_sexp();
    let out = unsafe { OwnedProtect::new(out) };
    let expected = unsafe {
        r_eval_str_global(
            r#"local({
                arm <- factor(c("b", NA, "a", "b"), levels = c("b", "a"))
                structure(
                    list(
                        name = c("b", NA, "a", "b"),
                        arm = arm,
                        words = list(c("b", NA), NULL, c("a", NA), c("b", NA)),
                        visit = data.frame(arm = arm, at = .POSIXct(c(1, 1, 3, 3), tz = "Asia/Tokyo"))
                    ),
                    class = "data.frame", row.names = 1:4
                )
            })"#,
        )
    };
    let expected = unsafe { OwnedProtect::new(expected.expect("a valid expression")) };
    assert!(out.get().is_identical(expected.get()));
}

/// An R-backed values buffer under a new null mask comes back as a copy with
/// R's NA in the null slots, not as the source vector.
///
/// Arrow kernels can keep a values buffer and swap only the null mask
/// (arrow-select's `nullif` keeps the left array's buffers), so the buffer is
/// still an exact registry hit while its nulls sit over ordinary values.
/// Handing back the source vector there lost the nulls. A source whose NAs
/// already sit under the nulls is still handed back.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[cfg(feature = "arrow")]
#[miniextendr(noexport)]
pub fn gc_stress_arrow_changed_nulls() {
    use miniextendr_api::altrep_traits::{NA_INTEGER, NA_REAL};
    use miniextendr_api::arrow_impl::{Float64Array, Int32Array, UInt8Array, arrow_buffer};
    use miniextendr_api::from_r::TryFromSexp;
    use miniextendr_api::into_r::IntoR;
    use miniextendr_api::prelude::SexpExt;

    let nulls = Some(arrow_buffer::NullBuffer::from(vec![true, false]));

    let source = vec![1.0f64, 2.0].into_sexp();
    let _source_guard = unsafe { miniextendr_api::OwnedProtect::new(source) };
    let array = Float64Array::try_from_sexp(source).expect("float64 from R");
    let out = Float64Array::new(array.values().clone(), nulls.clone()).into_sexp();
    let _out_guard = unsafe { miniextendr_api::OwnedProtect::new(out) };
    assert!(out != source, "Float64Array lost its new nulls");
    assert_eq!(out.real_elt(0), 1.0);
    assert_eq!(out.real_elt(1).to_bits(), NA_REAL.to_bits());
    assert_eq!(source.real_elt(1), 2.0);

    let source = vec![1i32, 2].into_sexp();
    let _source_guard = unsafe { miniextendr_api::OwnedProtect::new(source) };
    let array = Int32Array::try_from_sexp(source).expect("int32 from R");
    let out = Int32Array::new(array.values().clone(), nulls.clone()).into_sexp();
    let _out_guard = unsafe { miniextendr_api::OwnedProtect::new(out) };
    assert!(out != source, "Int32Array lost its new nulls");
    assert_eq!(out.integer_elt(0), 1);
    assert_eq!(out.integer_elt(1), NA_INTEGER);
    assert_eq!(source.integer_elt(1), 2);

    let source = vec![1u8, 2].into_sexp();
    let _source_guard = unsafe { miniextendr_api::OwnedProtect::new(source) };
    let array = UInt8Array::try_from_sexp(source).expect("uint8 from R");
    let out = UInt8Array::new(array.values().clone(), nulls.clone()).into_sexp();
    let _out_guard = unsafe { miniextendr_api::OwnedProtect::new(out) };
    assert!(out != source, "UInt8Array lost its new nulls");
    let copied: &[u8] = unsafe { out.as_slice() };
    assert_eq!(copied, [1, 0]);

    // NA already under the null: the source says what the array says.
    let source = vec![1i32, NA_INTEGER].into_sexp();
    let _source_guard = unsafe { miniextendr_api::OwnedProtect::new(source) };
    let array = Int32Array::try_from_sexp(source).expect("int32 from R");
    let out = Int32Array::new(array.values().clone(), nulls).into_sexp();
    assert!(
        out == source,
        "Int32Array with NA under its null was copied"
    );
}

/// An Arrow buffer over Rust memory whose preceding bytes are an exact copy of
/// a live R vector header is still copied, not "recovered".
///
/// This is the old failure made deterministic: the header of a real one-element
/// INTSXP is copied in front of a four-byte value, and the buffer is given the
/// exact capacity of an R-backed one. Reading the header in front of a data
/// pointer can never tell these bytes from R memory; only knowing where the
/// buffer came from can. The result must be a fresh vector, not the address
/// inside the Rust allocation.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[cfg(feature = "arrow")]
#[miniextendr(noexport)]
pub fn gc_stress_arrow_header_shaped_rust_buffer() {
    use miniextendr_api::arrow_impl::{Int32Array, arrow_buffer};
    use miniextendr_api::into_r::IntoR;
    use miniextendr_api::prelude::SexpExt;
    use std::sync::Arc;

    let real = vec![7i32].into_sexp();
    let _real_guard = unsafe { miniextendr_api::OwnedProtect::new(real) };
    let real_addr = real.0 as usize;
    let header = unsafe { miniextendr_api::sys::DATAPTR_RO(real) } as usize - real_addr;

    // [ copy of the INTSXP header | 4-byte value ], owned by Rust.
    let mut bytes = vec![0u8; header + 4];
    unsafe { std::ptr::copy_nonoverlapping(real_addr as *const u8, bytes.as_mut_ptr(), header) };
    bytes[header..].copy_from_slice(&5i32.to_ne_bytes());
    let bytes = Arc::new(bytes);
    let data = unsafe { std::ptr::NonNull::new_unchecked(bytes.as_ptr().add(header).cast_mut()) };
    let buffer =
        unsafe { arrow_buffer::Buffer::from_custom_allocation(data, 4, Arc::clone(&bytes) as _) };
    let array = Int32Array::new(arrow_buffer::ScalarBuffer::from(buffer), None);

    // Check the address before R ever sees `out` (protecting a pointer into
    // the Rust allocation would hand R garbage).
    let out = array.into_sexp();
    let start = bytes.as_ptr() as usize;
    assert!(
        !(start..start + bytes.len()).contains(&(out.0 as usize)),
        "a Rust buffer came back as a SEXP inside its own allocation"
    );
    let _out_guard = unsafe { miniextendr_api::OwnedProtect::new(out) };
    let values: &[i32] = unsafe { out.as_slice() };
    assert_eq!(values, [5]);
}

/// Drive the R-backed buffer registry's hit and ALTREP paths.
///
/// A standard R vector converted to Arrow twice (two guards over one vector)
/// must come back as the same SEXP after one of the two arrays has dropped.
///
/// Two ALTREP views over one Arrow buffer share a data address. When the
/// registry kept the first view's entry and only counted the second guard,
/// dropping the first view's array left an entry naming a vector nothing
/// preserved any more, and the second view's array "recovered" it. Buffers
/// over ALTREP vectors are never registered, so the second array must come
/// back as a fresh copy.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[cfg(feature = "arrow")]
#[miniextendr(noexport)]
pub fn gc_stress_arrow_registry_roundtrip() {
    use miniextendr_api::IntoRAltrep;
    use miniextendr_api::arrow_impl::{Float64Array, Int32Array, UInt8Array};
    use miniextendr_api::from_r::TryFromSexp;
    use miniextendr_api::into_r::IntoR;
    use miniextendr_api::prelude::SexpExt;

    // Hit: each standard vector comes back as itself.
    let f = vec![1.0f64, 2.0, 3.0].into_sexp();
    let _f_guard = unsafe { miniextendr_api::OwnedProtect::new(f) };
    let first = Float64Array::try_from_sexp(f).expect("float64 from R");
    let second = Float64Array::try_from_sexp(f).expect("float64 from R");
    drop(first);
    assert!(
        second.into_sexp() == f,
        "Float64Array lost its source vector"
    );

    let i = vec![1i32, 2, 3].into_sexp();
    let _i_guard = unsafe { miniextendr_api::OwnedProtect::new(i) };
    let first = Int32Array::try_from_sexp(i).expect("int32 from R");
    let second = Int32Array::try_from_sexp(i).expect("int32 from R");
    drop(first);
    assert!(second.into_sexp() == i, "Int32Array lost its source vector");

    let u = vec![1u8, 2, 3].into_sexp();
    let _u_guard = unsafe { miniextendr_api::OwnedProtect::new(u) };
    let first = UInt8Array::try_from_sexp(u).expect("uint8 from R");
    let second = UInt8Array::try_from_sexp(u).expect("uint8 from R");
    drop(first);
    assert!(second.into_sexp() == u, "UInt8Array lost its source vector");

    // ALTREP: two views over one Arrow buffer, so one data address.
    let values = Float64Array::from(vec![4.0, 5.0, 6.0]);
    let view_a = values.clone().into_sexp_altrep();
    let _a_guard = unsafe { miniextendr_api::OwnedProtect::new(view_a) };
    let view_b = values.into_sexp_altrep();
    let _b_guard = unsafe { miniextendr_api::OwnedProtect::new(view_b) };
    let from_a = Float64Array::try_from_sexp(view_a).expect("float64 from ALTREP");
    let from_b = Float64Array::try_from_sexp(view_b).expect("float64 from ALTREP");
    drop(from_a);
    let out = from_b.into_sexp();
    assert!(
        out != view_a,
        "an array over one ALTREP view came back as another view"
    );
    assert!(
        out != view_b,
        "a buffer over an ALTREP vector was not copied"
    );
    let _out_guard = unsafe { miniextendr_api::OwnedProtect::new(out) };
    let copied: &[f64] = unsafe { out.as_slice() };
    assert_eq!(copied, [4.0, 5.0, 6.0]);
}

// endregion

// region: Cow<[T]> borrowed sub-slice round-trip (#880)

/// Round-trip a `Cow::Borrowed` *sub-slice* of an R-backed vector through
/// `IntoR`, exercising the `Cow<[T]>::into_sexp` copy path under GC pressure.
///
/// Regression guard for #880. A borrowed sub-slice (`&full[2..]`) points into
/// the *middle* of an R vector: `slice.as_ptr()` is offset from the SEXP data
/// start, so the old speculative `try_recover_r_sexp` probe (`data_ptr − header`)
/// would read provenance-free memory off the front of the vector and could
/// false-positive as a "recovered SEXP" — the same class of hazard #867 fixed
/// for Arrow, but for a bare `&[T]` that carries no metadata to gate on. The
/// fix removes the probe and always copies; this fixture proves the copy
/// round-trips the correct sliced values without crashing or returning a bogus
/// SEXP.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_cow_subslice_roundtrip() {
    use miniextendr_api::{ProtectScope, TryFromRoot};
    use std::borrow::Cow;

    // R-backed source vectors. Keep them rooted across the allocations that
    // `.into_sexp()` performs (mirrors a rooted call argument in real usage).
    let scope = unsafe { ProtectScope::new() };
    let f_root = unsafe { scope.protect(vec![1.0f64, 2.0, 3.0, 4.0, 5.0].into_sexp()) };
    let i_root = unsafe { scope.protect(vec![10i32, 20, 30, 40, 50].into_sexp()) };

    // Borrow as root-bound slices (offset 0), then sub-slice into the middle so
    // `as_ptr()` no longer points at the R vector's data start — the exact
    // shape that defeated the old speculative recovery.
    let f_cow: Cow<'_, [f64]> = TryFromRoot::try_from_root(f_root).unwrap();
    let Cow::Borrowed(f_full) = f_cow else {
        unreachable!("rooted Cow<[f64]> conversion must borrow");
    };
    let i_cow: Cow<'_, [i32]> = TryFromRoot::try_from_root(i_root).unwrap();
    let Cow::Borrowed(i_full) = i_cow else {
        unreachable!("rooted Cow<[i32]> conversion must borrow");
    };

    let f_sub: Cow<'_, [f64]> = Cow::Borrowed(&f_full[2..5]); // c(3, 4, 5)
    let i_sub: Cow<'_, [i32]> = Cow::Borrowed(&i_full[1..4]); // c(20L, 30L, 40L)

    let f_out = f_sub.into_sexp();
    let _f_out_guard = unsafe { miniextendr_api::OwnedProtect::new(f_out) };
    let i_out = i_sub.into_sexp();
    let _i_out_guard = unsafe { miniextendr_api::OwnedProtect::new(i_out) };

    // The copy must hold the correct sliced values — a bogus recovered SEXP
    // would surface as wrong values (or corruption) rather than a clean copy.
    let fs: &[f64] = unsafe { f_out.as_slice() };
    let is: &[i32] = unsafe { i_out.as_slice() };
    assert_eq!(fs, [3.0, 4.0, 5.0]);
    assert_eq!(is, [20, 30, 40]);
}

// endregion

// region: RCow<T> round-trip (safe zero-copy — #880)

/// Drive `RCow<T>`'s borrowed (zero-copy) and owned (copy-on-write) `IntoR`
/// paths under GC pressure.
///
/// Companion to `gc_stress_cow_subslice_roundtrip` (#880). `RCow` is the safe
/// zero-copy round-trip type: its borrowed arm carries the source SEXP, so
/// `IntoR` hands that SEXP straight back with no `data_ptr − header` probe. This
/// fixture confirms (a) the borrowed round-trip returns the *same* SEXP, and
/// (b) `to_mut()` forces a fresh, value-correct copy — both without corruption
/// under `gctorture(TRUE)`.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_rcow_roundtrip() {
    use miniextendr_api::ProtectScope;
    use miniextendr_api::RCow;

    let src = vec![1.0f64, 2.0, 3.0, 4.0, 5.0].into_sexp();
    let scope = unsafe { ProtectScope::new() };
    let source = unsafe { scope.protect(src) };

    // Borrowed round-trip must return the *same* SEXP (true zero-copy).
    let borrowed: RCow<'_, f64> = RCow::try_from_root(source).unwrap();
    let back = borrowed.into_sexp();
    assert_eq!(back, src, "borrowed RCow round-trip must be identity");

    // Copy-on-write: mutating forces a fresh, value-correct R vector.
    let mut owned: RCow<'_, f64> = RCow::try_from_root(source).unwrap();
    for v in owned.to_mut() {
        *v += 100.0;
    }
    let out = owned.into_sexp();
    let _out_guard = unsafe { miniextendr_api::OwnedProtect::new(out) };
    assert_ne!(out, src, "mutated RCow must be a fresh SEXP");
    let vals: &[f64] = unsafe { out.as_slice() };
    assert_eq!(vals, [101.0, 102.0, 103.0, 104.0, 105.0]);
}

// endregion

// region: zero-copy &str argument borrow (#664)

/// Production helper for the `&str` zero-copy argument-borrow path (#664).
///
/// On the main-thread default, `#[miniextendr]` lowers a `&str` argument to a
/// *direct* zero-copy borrow over R's CHARSXP pool (no owning-`String` copy).
/// This fn just measures the borrow and echoes it back so the round-trip can be
/// asserted from the GC driver below.
#[miniextendr]
pub fn str_borrow_len(s: &str) -> i32 {
    // Touch the borrow non-trivially so the zero-copy view is actually read.
    s.chars().count() as i32
}

/// Drive the zero-copy `&str` argument borrow under GC pressure (#664).
///
/// `#[miniextendr] fn(s: &str)` now borrows R's CHARSXP data directly instead of
/// copying into a `String` first. The borrow is sound because the argument SEXP
/// is a live wrapper parameter for the whole `with_r_unwind_protect` call, and
/// its lifetime is tied to that scope (storing it past the call is a borrow-check
/// error). This fixture synthesises a STRSXP internally, takes a zero-copy
/// `&str` view over each element exactly as the generated wrapper does, and
/// verifies the bytes survive `gctorture(TRUE)` — a corrupted/freed borrow would
/// surface as wrong contents rather than a clean read.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_str_borrow() {
    let inputs = ["", "ascii", "héllo-wörld", "a longer string with spaces"];

    // Build a STRSXP and root it for the whole stress loop.
    let src = inputs.to_vec().into_sexp();
    let _src_guard = unsafe { miniextendr_api::OwnedProtect::new(src) };

    for _ in 0..64 {
        for (i, expected) in inputs.iter().enumerate() {
            // `string_elt_str` is the same zero-copy primitive the generated
            // `&str` argument path uses: it reads R's CHARSXP pool directly via
            // `R_CHAR` with no allocation. A freed/corrupted borrow under GC would
            // surface as wrong bytes rather than a clean read.
            let borrowed: &str = src.string_elt_str(i as isize).expect("non-NA element");
            assert_eq!(
                borrowed, *expected,
                "zero-copy &str borrow corrupted under GC at index {i}"
            );
        }
    }
}

// endregion

// region: satellite serde bridge (#1069)

/// Keep the readings alive while the event partitions and their list allocate.
#[cfg(feature = "satellite")]
#[miniextendr(noexport)]
pub fn gc_stress_satellite() {
    use crate::satellite_bridge::{satellite_events_split, satellite_readings_df};

    let readings = satellite_readings_df().expect("satellite readings");
    let events = satellite_events_split().expect("satellite events");
    // SAFETY: R main thread. Protect the list before inspecting either result.
    let split = unsafe { OwnedProtect::new(events.into_sexp()) };
    expect_data_frame(
        readings.as_sexp(),
        "readings",
        3,
        &["sensor", "value", "ok", "note"],
    );
    assert_eq!(
        readings.column::<Vec<Option<String>>>("note").unwrap(),
        Some(vec![Some("nominal".into()), None, Some("drift".into())])
    );
    expect_split_partition(split.get(), "Started", 1, &["at"]);
    let measured = expect_split_partition(split.get(), "Measured", 1, &["sensor", "value"]);
    assert_eq!(
        measured.column::<Vec<f64>>("value").unwrap(),
        Some(vec![21.5])
    );
    expect_split_partition(split.get(), "Failed", 1, &["code"]);
}

// endregion

// region: serde RSerializer state machines (#943)

/// Drive every `ser.rs` serializer state machine under GC pressure.
///
/// Each open container keeps its intermediate values in an owned R list
/// while subsequent fields allocate. This fixture exercises
/// `SeqSerializer` (homogeneous + heterogeneous), `MapSerializer`,
/// `StructSerializer`, `TupleVariantSerializer`, `StructVariantSerializer`,
/// and the `make_tagged_list` newtype-variant path in one nested value.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_serde_ser() {
    use crate::serde::Serialize;
    use miniextendr_api::serde::to_r;

    #[derive(Serialize)]
    #[serde(crate = "crate::serde")]
    enum StressEnum {
        Unit,
        Newtype(Vec<i32>),
        Tuple(i32, String, f64),
        Struct { a: Vec<f64>, b: Option<String> },
    }

    #[derive(Serialize)]
    #[serde(crate = "crate::serde")]
    struct StressInner {
        ints: Vec<i32>,
        mixed: (i32, String, bool),
        map: BTreeMap<String, Vec<f64>>,
    }

    #[derive(Serialize)]
    #[serde(crate = "crate::serde")]
    struct StressOuter {
        inner: Vec<StressInner>,
        variants: Vec<StressEnum>,
        label: Option<String>,
    }

    for round in 0..8 {
        let value = StressOuter {
            inner: (0..4)
                .map(|i| StressInner {
                    ints: (0..16).map(|j| i * 100 + j).collect(),
                    mixed: (i, format!("row-{i}-{round}"), i % 2 == 0),
                    map: (0..3)
                        .map(|k| (format!("k{k}"), vec![f64::from(k) * 0.5; 5]))
                        .collect(),
                })
                .collect(),
            variants: vec![
                StressEnum::Unit,
                StressEnum::Newtype((0..8).collect()),
                StressEnum::Tuple(round, format!("tag-{round}"), 2.5),
                StressEnum::Struct {
                    a: vec![1.0, 2.0, 3.0],
                    b: if round % 2 == 0 {
                        Some("present".to_string())
                    } else {
                        None
                    },
                },
            ],
            label: Some(format!("outer-{round}")),
        };

        let sexp = to_r(&value).expect("gc_stress_serde_ser: serialization failed");
        assert_eq!(
            sexp.type_of(),
            SEXPTYPE::VECSXP,
            "gc_stress_serde_ser: expected outer list"
        );
        assert_eq!(
            sexp.xlength(),
            3,
            "gc_stress_serde_ser: outer list must have 3 fields"
        );
        let inner = sexp.vector_elt(0);
        assert_eq!(
            inner.xlength(),
            4,
            "gc_stress_serde_ser: inner list must have 4 rows"
        );
    }
}

/// Check that a container owns its roots when a field serializes another value.
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_serde_container_roots() {
    use crate::serde::{Serialize, Serializer};
    use miniextendr_api::protect_headroom::protect_stack_depth;
    use miniextendr_api::serde::to_r;

    #[derive(Clone, Copy)]
    struct CheckDepth(usize);

    impl Serialize for CheckDepth {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            assert_eq!(protect_stack_depth(), self.0);
            let nested = to_r(&[1_i32, 2]).map_err(crate::serde::ser::Error::custom)?;
            assert_eq!(nested.xlength(), 2);
            assert_eq!(protect_stack_depth(), self.0);
            serializer.serialize_i32(7)
        }
    }

    #[derive(Serialize)]
    #[serde(crate = "crate::serde")]
    struct Fields {
        first: i32,
        next: CheckDepth,
    }

    let check = CheckDepth(protect_stack_depth());
    let record = Fields {
        first: 1,
        next: check,
    };
    let map = BTreeMap::from([("a", check), ("b", check)]);
    let value = (vec![check; 70], map, record);
    let list = to_r(&value).expect("nested serialization should succeed");
    assert_eq!(list.xlength(), 3);
    assert_eq!(list.vector_elt(0).xlength(), 70);
    assert_eq!(list.vector_elt(1).xlength(), 2);
    assert_eq!(list.vector_elt(2).xlength(), 2);
    assert_eq!(protect_stack_depth(), check.0);
}

// endregion

// region: condition data payloads (#346)

/// Exercise `make_rust_condition_value_with_data` under GC pressure.
///
/// The condition-data path builds a fresh VECSXP + names STRSXP and
/// materialises each `RValue` field one at a time,
/// rooting every intermediate into the protected data list before the next
/// allocation — the canonical "SEXP storage across allocations" shape (#430).
/// This fixture drives the production code path directly with thirteen fields:
/// the eight base types (scalar + vector × i32/f64/bool/String) plus the #995
/// richer forms (NA-aware `Option`/`Vec<Option>`, the wide-integer ladder, a
/// `Debug`-stringified value, and a nested named list). It reads every field
/// back to verify integrity. Every third round builds a call-less condition,
/// whose `call` slot is a fresh `FALSE` marker allocated between the class
/// vector and the data list (#1725), and every third a condition with a given
/// call, built there part by part (#1852).
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_condition_data() {
    use miniextendr_api::RValue;
    use miniextendr_api::condition::{ConditionCall, ConditionData};
    use miniextendr_api::error_value::make_rust_condition_value_with_data;

    for round in 0..6 {
        let data: ConditionData = vec![
            ("int".to_string(), RValue::from(round)),
            ("real".to_string(), RValue::from(1.5_f64)),
            ("flag".to_string(), RValue::from(true)),
            ("label".to_string(), RValue::from(format!("round {round}"))),
            ("ints".to_string(), RValue::from(vec![1_i32, 2, 3])),
            ("reals".to_string(), RValue::from(vec![0.5_f64, 2.5])),
            ("flags".to_string(), RValue::from(vec![true, false])),
            (
                "labels".to_string(),
                RValue::from(vec!["a".to_string(), "b".to_string()]),
            ),
            // #995 richer value types, expressed as RValue (#1050): NA-aware
            // scalars/vectors, wide integer (→ double, out of i32 range),
            // Debug-stringify, and a nested named list (which itself allocates a
            // fresh VECSXP + names under GC pressure).
            ("opt_int".to_string(), RValue::from(None::<i32>)),
            (
                "opt_int_vec".to_string(),
                RValue::from(vec![Some(1_i32), None, Some(3)]),
            ),
            ("long".to_string(), RValue::from(5_000_000_000_i64)),
            ("dbg".to_string(), RValue::debug(round..=round + 2)),
            (
                "nested".to_string(),
                RValue::List(vec![
                    (Some("x".to_string()), RValue::from(round)),
                    (Some("y".to_string()), RValue::from(vec![Some(7_i32), None])),
                ]),
            ),
        ];

        let call_choice = match round % 3 {
            0 => ConditionCall::Inherit,
            1 => ConditionCall::None,
            _ => ConditionCall::from(
                miniextendr_api::RCallValue::new("<-")
                    .arg(
                        miniextendr_api::RCallValue::new("$")
                            .arg(miniextendr_api::RCallPart::symbol("x"))
                            .arg(miniextendr_api::RCallPart::symbol("table")),
                    )
                    .arg(
                        miniextendr_api::RCallValue::new("c")
                            .arg(round)
                            .named_arg("n", "two"),
                    ),
            ),
        };
        // SAFETY: gc_stress fixtures run on the R main thread under gctorture.
        let tagged = unsafe {
            make_rust_condition_value_with_data(
                "gc stress condition",
                miniextendr_api::error_value::kind::ERROR,
                &["gc_stress_class".to_string()],
                None,
                Some(data),
                call_choice.clone(),
                None,
            )
        };
        // The returned SEXP is unprotected — root it before the readback
        // (string_elt_str allocates when it translates a Latin-1 string, and
        // the next loop round allocates).
        let _guard = unsafe { miniextendr_api::gc_protect::OwnedProtect::new(tagged) };

        assert_eq!(tagged.len(), 5, "tagged condition value must have 5 slots");
        let call_slot = tagged.vector_elt(3);
        match call_choice {
            ConditionCall::None => {
                assert!(call_slot.is_logical(), "no-call marker must be a logical");
                assert_eq!(call_slot.logical_elt(0), 0, "no-call marker must be FALSE");
            }
            ConditionCall::Inherit => assert!(call_slot.is_nil(), "no call given: NULL"),
            ConditionCall::Given(_) => {
                use miniextendr_api::PairListExt;
                assert!(call_slot.is_language(), "a given call is a call");
                let value = call_slot.cdr().cdr().car();
                assert!(value.is_language(), "its nested call survives");
                assert_eq!(value.cdr().car().integer_elt(0), round);
                assert_eq!(value.cdr().cdr().car().string_elt_str(0), Some("two"));
            }
        }
        let data_list = tagged.vector_elt(4);
        assert_eq!(data_list.len(), 13, "data list must carry all 13 fields");

        // Scalars
        assert_eq!(data_list.vector_elt(0).integer_elt(0), round);
        assert_eq!(data_list.vector_elt(1).real_elt(0), 1.5);
        assert_eq!(data_list.vector_elt(2).logical_elt(0), 1);
        assert_eq!(
            data_list.vector_elt(3).string_elt_str(0),
            Some(format!("round {round}").as_str())
        );
        // Vectors
        let ints = data_list.vector_elt(4);
        assert_eq!(ints.len(), 3);
        assert_eq!(ints.integer_elt(2), 3);
        let reals = data_list.vector_elt(5);
        assert_eq!(reals.real_elt(1), 2.5);
        let flags = data_list.vector_elt(6);
        assert_eq!(flags.logical_elt(0), 1);
        assert_eq!(flags.logical_elt(1), 0);
        let labels = data_list.vector_elt(7);
        assert_eq!(labels.string_elt_str(1), Some("b"));

        // #995 richer value types
        // opt_int (None) → scalar NA_integer_ (== i32::MIN)
        assert_eq!(data_list.vector_elt(8).integer_elt(0), i32::MIN);
        // opt_int_vec → integer(3) with NA in the middle
        let opt_vec = data_list.vector_elt(9);
        assert_eq!(opt_vec.len(), 3);
        assert_eq!(opt_vec.integer_elt(0), 1);
        assert_eq!(opt_vec.integer_elt(1), i32::MIN);
        assert_eq!(opt_vec.integer_elt(2), 3);
        // long (5e9) → REALSXP (out of i32 range)
        assert_eq!(data_list.vector_elt(10).real_elt(0), 5_000_000_000.0);
        // dbg → character(1) of the Debug rendering
        assert_eq!(
            data_list.vector_elt(11).string_elt_str(0),
            Some(format!("{}..={}", round, round + 2).as_str())
        );
        // nested → VECSXP with named children x, y
        let nested = data_list.vector_elt(12);
        assert_eq!(nested.len(), 2);
        assert_eq!(nested.vector_elt(0).integer_elt(0), round);
        let nested_y = nested.vector_elt(1);
        assert_eq!(nested_y.len(), 2);
        assert_eq!(nested_y.integer_elt(0), 7);
        assert_eq!(nested_y.integer_elt(1), i32::MIN);
        let nested_names = nested.get_names();
        assert_eq!(nested_names.string_elt_str(0), Some("x"));
        assert_eq!(nested_names.string_elt_str(1), Some("y"));

        // Names round-trip
        let names = data_list.get_names();
        assert_eq!(names.string_elt_str(0), Some("int"));
        assert_eq!(names.string_elt_str(7), Some("labels"));
        assert_eq!(names.string_elt_str(12), Some("nested"));
    }
}

/// Build an `RCallValue` into a call and read it back under GC pressure
/// (#1852): `RCallValue::into_sexp` allocates every part (symbols, constants,
/// nested calls, the pairlist cells) and roots each before the next one.
/// The call is `pkg::f(x[1, ], n = 2L, label = c("a", NA), g(TRUE, 1.5))`;
/// it is read back with `TryFromSexp` and built again, and both builds must
/// be `identical()`.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_given_call() {
    use miniextendr_api::{OwnedProtect, RCallPart, RCallValue, TryFromSexp};

    let built = RCallValue::with_function(
        RCallValue::new("::")
            .arg(RCallPart::symbol("pkg"))
            .arg(RCallPart::symbol("f"))
            .into(),
    )
    .arg(
        RCallValue::new("[")
            .arg(RCallPart::symbol("x"))
            .arg(1.0)
            .arg(RCallPart::symbol("")),
    )
    .named_arg("n", 2)
    .named_arg("label", vec![Some("a"), None])
    .arg(RCallValue::new("g").arg(true).arg(1.5));
    // SAFETY: gc_stress fixtures run on the R main thread under gctorture.
    unsafe {
        let first = OwnedProtect::new(built.into_sexp());
        let read = RCallValue::try_from_sexp(first.get()).expect("the built call reads back");
        let second = OwnedProtect::new(read.into_sexp());
        assert!(
            bool::from(miniextendr_api::sys::R_compute_identical(
                first.get(),
                second.get(),
                16
            )),
            "a call read back builds the same call"
        );
    }
}

/// Drive the lowered `r!()` call-tree path under GC pressure.
///
/// The lowered path for a call like `r!(c(1L, 2L, 3L))` builds several
/// `SEXP` scalars and a nested `LANGSXP`, protecting each via
/// `ProtectScope::protect_raw` before passing them to `RCall`. This fixture
/// exercises that SEXP-storage sequence under `gctorture(TRUE)` to catch
/// any missing protect.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_r_macro_lowering() {
    // Each r!() call here goes through the lowered RCall path (call-shaped
    // top-level expression). We verify the result to confirm correct
    // evaluation, not just survival.
    let result = miniextendr_api::r!(c(1L, 2L, 3L)).expect("r!(c(1L, 2L, 3L)) should evaluate");
    let len = result.xlength();
    assert_eq!(len, 3, "c(1L, 2L, 3L) should have length 3");

    // Nested call: c(1L, c(2L, 3L)) — exercises nested LANGSXP protection.
    let result2 =
        miniextendr_api::r!(c(1L, c(2L, 3L))).expect("r!(c(1L, c(2L, 3L))) should evaluate");
    assert_eq!(result2.xlength(), 3, "nested c() should have length 3");
    assert_eq!(result2.integer_elt(0), 1);
    assert_eq!(result2.integer_elt(1), 2);
    assert_eq!(result2.integer_elt(2), 3);

    // String args — tests scalar_string_from_str protect.
    let pasted =
        miniextendr_api::r!(paste("gc", "stress")).expect("r!(paste(...)) should evaluate");
    // paste() returns a character(1); check it's non-nil.
    assert!(!pasted.is_nil(), "paste() result must not be nil");

    // Named arg — tests named_arg path.
    let seqed =
        miniextendr_api::r!(seq(1L, 6L, by = 2L)).expect("r!(seq(1L, 6L, by = 2L)) should work");
    assert_eq!(seqed.xlength(), 3, "seq(1,6,by=2) should have length 3");
}

/// Reuse each Rust string across allocations and nested calls on both
/// evaluation paths. Fresh environment expressions must also stay rooted.
#[miniextendr(noexport)]
pub fn gc_stress_r_macro_interp() -> Result<SEXP, miniextendr_api::REvalError> {
    use miniextendr_api::r;

    let text = String::from("rust");
    let suffix = String::from("!");
    let n = r!(env: r!(new.env())?; nchar(#text) + nchar(#suffix) + nchar(#text))?;
    assert_eq!(n.as_integer(), Some(9));

    let text = String::from("rust");
    let suffix = String::from("!");
    r!(env: r!(new.env())?; list(#text, paste0(#text, #suffix), NA_complex_))
}

// endregion

// region: ProtectScope FFI wrapper alloc helpers (#509/#510)

/// Exercise the new `ProtectScope` FFI wrapper methods under GC pressure.
///
/// Chains at least 6 of the new wrappers with intermediate allocations between
/// each call to ensure GC pressure between steps:
///   - `alloc_lang` (LANGSXP node)
///   - `cons` / `lcons` (pairlist / language cons cells)
///   - `lengthgets` (resize a vector)
///   - `alloc_array` (n-dimensional array with protected dims INTSXP)
///   - `mkchar_len_ce` + `mkchar_ce` (CHARSXP with specified encoding)
///
/// Each step forces a fresh allocation, so `gctorture(TRUE)` exercises the
/// protection of each intermediate result. Returns a trivial integer count
/// (the number of operations performed) so the testthat assertion is meaningful.
///
/// No arguments — suitable for the fast gctorture no-arg fixture sweep.
#[miniextendr(noexport)]
pub fn gc_stress_alloc_wrappers() -> i32 {
    use miniextendr_api::SEXPTYPE;
    use miniextendr_api::cetype_t::CE_UTF8;
    use miniextendr_api::gc_protect::ProtectScope;

    unsafe {
        let scope = ProtectScope::new();
        let mut ops = 0i32;

        // 1. alloc_lang — allocate a LANGSXP of length 3
        let _lang = scope.alloc_lang(3);
        ops += 1;

        // 2. cons — allocate a bare LISTSXP cons-cell node
        let _cell = scope.cons(SEXP::nil(), SEXP::nil());
        ops += 1;

        // 3. cons — build a 2-element pairlist from two protected nodes
        let head = scope.cons(SEXP::nil(), SEXP::nil());
        // Intermediate allocation between cons args — exercises GC pressure
        let _gap = scope.alloc_integer(4);
        let tail = scope.cons(SEXP::nil(), SEXP::nil());
        let _pair = scope.cons(head.get(), tail.get());
        ops += 1;

        // 4. lengthgets — resize a real vector (forces a fresh allocation)
        let base_vec = scope.alloc_real(5);
        // Intermediate allocation before lengthgets
        let _gap2 = scope.alloc_integer(2);
        let _resized = scope.lengthgets(base_vec.get(), 10);
        ops += 1;

        // 5. alloc_array — 2×3 integer array; dims INTSXP is built and
        //    protected inside the scope before Rf_allocArray is called
        let _arr = scope.alloc_array(SEXPTYPE::REALSXP, &[2, 3]);
        ops += 1;

        // 6. mkchar_len_ce — CHARSXP from a byte slice with explicit encoding
        let _char1 = scope.mkchar_len_ce(b"hello", CE_UTF8);
        ops += 1;

        // 7. mkchar_ce — CHARSXP from a &str with explicit encoding
        let _char2 = scope.mkchar_ce("world", CE_UTF8);
        ops += 1;

        // 8. alloc_3d_array — 2×3×4 raw array
        let _arr3d = scope.alloc_3d_array(SEXPTYPE::RAWSXP, 2, 3, 4);
        ops += 1;

        // 9. lcons — language cons cell
        let head2 = scope.cons(SEXP::nil(), SEXP::nil());
        let tail2 = scope.cons(SEXP::nil(), SEXP::nil());
        let _lc = scope.lcons(head2.get(), tail2.get());
        ops += 1;

        // 10. xlengthgets — long-vector resize path
        let long_base = scope.alloc_integer(3);
        let _long_resized = scope.xlengthgets(long_base.get(), 6);
        ops += 1;

        ops
    }
}

// endregion

// endregion

// region: Named list GC stress (issue #1030)

/// Interleave three allocating scalar conversions with name construction.
/// Each earlier child must already be reachable through the list.
#[miniextendr(noexport)]
pub fn gc_stress_as_named_list_deferred() {
    use miniextendr_api::prelude::SexpExt as _;
    use miniextendr_api::{NamedList, RValue};

    let n = 24usize;

    let list: NamedList = (0..n)
        .map(|i| {
            let value = match i % 3 {
                0 => RValue::from(format!("v-{i}")),
                1 => RValue::from(i as i32),
                _ => RValue::from(f64::from(i as i32) * 1.5),
            };
            (format!("k-{i}"), value)
        })
        .collect();

    let sexp = list.as_list().as_sexp();
    assert_eq!(sexp.len(), n);
    for i in 0..n {
        let elt = sexp.vector_elt(i as isize);
        match i % 3 {
            0 => {
                let s = elt.string_elt_str(0).expect("string value collected (NA)");
                assert_eq!(s, format!("v-{i}"), "string value collected/garbled");
            }
            1 => {
                assert_eq!(elt.integer_elt(0), i as i32, "int value collected/garbled");
            }
            _ => {
                assert_eq!(
                    elt.real_elt(0),
                    f64::from(i as i32) * 1.5,
                    "real value collected/garbled"
                );
            }
        }
    }
}

// endregion

// region: expression RCall builder (SEXP args held across allocations)

/// Keep a fresh closure and inline arguments alive through pairlist growth,
/// then append a fresh named value after publishing the original call.
/// Returns `paste("alpha", "beta", sep = "-")`, i.e. "alpha-beta".
#[miniextendr(noexport)]
pub fn gc_stress_expression_call() -> Result<SEXP, miniextendr_api::REvalError> {
    use miniextendr_api::PairListExt;
    use miniextendr_api::expression::{RCall, r_eval_str};

    unsafe {
        let fun = r_eval_str("function(...) paste(...)", miniextendr_api::sys::R_BaseEnv)?;
        let call = RCall::from_sexp(fun)
            .arg(SEXP::scalar_string_from_str("alpha"))
            .quoted_arg(SEXP::scalar_string_from_str("beta"));
        let original = OwnedProtect::new(call.build());
        let extended = call.named_arg("sep", SEXP::scalar_string_from_str("-"));
        assert_eq!(original.get().args().count(), 2);
        extended.eval_base()
    }
}

/// Keep the inline values of bound `RCall` arguments alive until each
/// evaluation binds them in its own environment. Returns `match.call()`
/// deparsed, the pasted values, and an R error's call and message.
#[miniextendr(noexport)]
pub fn gc_stress_bound_args() -> Result<Vec<String>, miniextendr_api::REvalError> {
    use miniextendr_api::expression::{RCall, r_eval_str};

    unsafe {
        let env = OwnedProtect::new(r_eval_str(
            r#"local({
                show <- function(a, b, sep) c(deparse(match.call()), paste(a, b, sep = sep))
                fail <- function(a, b) stop("held")
                environment()
            }, new.env(parent = baseenv()))"#,
            miniextendr_api::sys::R_BaseEnv,
        )?);
        let call = RCall::new("show")
            .bound_arg("x", SEXP::scalar_string_from_str("alpha"))
            .bound_arg("y", SEXP::scalar_string_from_str("beta"))
            .named_bound_arg("sep", "s", SEXP::scalar_string_from_str("-"));
        let mut out: Vec<String> = call.eval_as(env.get())?;
        // A second evaluation binds the same values again.
        let again = OwnedProtect::new(call.eval_with_handlers(env.get()));
        out.push(again.get().string_elt_str(1).unwrap_or_default().to_owned());

        let error = RCall::new("fail")
            .bound_arg("x", SEXP::scalar_string_from_str("alpha"))
            .bound_arg("y", SEXP::scalar_string_from_str("beta"))
            .try_eval_with_handlers(env.get())
            .expect_err("fail() raises");
        let error_call = error.call().expect("the error has a call");
        out.push(
            RCall::new("deparse")
                .quoted_arg(error_call)
                .eval_base_as::<String>()?,
        );
        out.push(error.message().to_owned());
        Ok(out)
    }
}

/// Exercise lookups and all call evaluation modes with a fresh environment.
#[miniextendr(noexport)]
pub fn gc_stress_fresh_eval_inputs() -> Result<(), miniextendr_api::REvalError> {
    use miniextendr_api::expression::{RCall, REnv, dollar_extract, r_eval_str};
    use miniextendr_api::{Preserved, ProtectScope, Rboolean, sys};
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_NAME: AtomicUsize = AtomicUsize::new(0);

    // Every invocation hands a different, unrooted environment to the helper.
    let fresh_env = || unsafe {
        let scope = ProtectScope::new();
        let env = scope.new_env(sys::R_BaseEnv, false, 0);
        sys::Rf_defineVar(SEXP::symbol("x"), 12345_i32.into_sexp(), env.get());
        env.get()
    };
    unsafe {
        for inherits in [false, true] {
            let name = format!(
                "mx_gc_missing_{}",
                NEXT_NAME.fetch_add(1, Ordering::Relaxed)
            );
            let key = Preserved::new(fresh_env());
            let weak = Preserved::new(sys::R_MakeWeakRef(
                *key,
                SEXP::nil(),
                SEXP::nil(),
                Rboolean::FALSE,
            ));
            let env = REnv::from_sexp(*key);
            drop(key);
            let found = if inherits {
                env.exists_inherits(&name)
            } else {
                env.exists(&name)
            };
            assert!(!found);
            assert_eq!(sys::R_WeakRefKey(*weak), env.as_sexp());
        }
        let env = REnv::from_sexp(fresh_env());
        assert_eq!(env.parent().unwrap().as_sexp(), sys::R_BaseEnv);
        let call = RCall::new("identity").arg(SEXP::symbol("x"));
        assert_eq!(call.eval(fresh_env())?.as_slice::<i32>(), &[12345]);
        assert_eq!(
            call.eval_with_handlers(fresh_env()).as_slice::<i32>(),
            &[12345]
        );
        assert_eq!(
            call.try_eval_with_handlers(fresh_env())?.as_slice::<i32>(),
            &[12345]
        );
        assert_eq!(
            r_eval_str("x + 1L", fresh_env())?.as_slice::<i32>(),
            &[12346]
        );
        assert_eq!(
            dollar_extract(fresh_env(), "x")?.as_slice::<i32>(),
            &[12345]
        );
    }
    Ok(())
}

/// Read and replace slots on objects that only the S4 helpers can keep alive.
#[miniextendr(noexport)]
pub fn gc_stress_fresh_s4_slots() -> Result<(), miniextendr_api::REvalError> {
    use miniextendr_api::expression::r_eval_str_global;
    use miniextendr_api::s4_helpers::{s4_get_slot, s4_has_slot, s4_with_slot};

    unsafe {
        let object =
            || r_eval_str_global("methods::new('classRepresentation', package = 'original')");
        assert!(s4_has_slot(object()?, "package"));
        assert_eq!(
            s4_get_slot(object()?, "package")?.string_elt_str(0),
            Some("original")
        );
        // Keep the object alive while producing the replacement. Both are fresh
        // when handed to the slot setter.
        let (obj, value) = {
            let obj = OwnedProtect::new(object()?);
            (obj.get(), "updated".into_sexp())
        };
        let updated = s4_with_slot(obj, "package", value)?;
        assert_eq!(
            s4_get_slot(updated, "package")?.string_elt_str(0),
            Some("updated")
        );
    }
    Ok(())
}

/// Evaluate the supplied symbol in freshly allocated lists and environments.
#[miniextendr(noexport)]
pub fn gc_stress_fresh_masks(
    quoted: miniextendr_api::Quoted,
    quo: miniextendr_api::Quosure,
) -> Result<(), miniextendr_api::REvalError> {
    use miniextendr_api::expression::r_eval_str_global;

    unsafe {
        for source in [
            "list(x = 12345L)",
            "rlang::new_data_mask(list2env(list(x = 12345L), parent = emptyenv()))",
        ] {
            let mask = || r_eval_str_global(source);
            assert_eq!(quoted.eval_in(mask()?).as_slice::<i32>(), &[12345]);
            assert_eq!(quoted.try_eval_in(mask()?)?.as_slice::<i32>(), &[12345]);
            assert_eq!(quo.eval_tidy(mask()?).as_slice::<i32>(), &[12345]);
            assert_eq!(quo.try_eval_tidy(mask()?)?.as_slice::<i32>(), &[12345]);
        }
    }
    Ok(())
}

/// Hold an `REvalError` (#1861) across allocations under GC pressure, then
/// read every part of it.
///
/// Catching the error allocates (the `conditionMessage()` and
/// `conditionCall()` calls, the list that roots the condition with its
/// call), and the error then lives across a loop that allocates strings and
/// lists. The condition and the call it computed must stay rooted by the
/// error itself: the fixture keeps no other reference. Returns the message,
/// the classes, the call's function name and the condition's own message
/// field, which read `"held"`, `c("gc_held_error", "error", "condition")`,
/// `"thrower"` and `"held"`.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_eval_error() -> Vec<String> {
    use miniextendr_api::expression::{RCall, r_eval_str};

    // SAFETY: main thread (#[miniextendr] body); `thrower` is rooted while the
    // call is built, and the error roots what it holds.
    let error = unsafe {
        let thrower = OwnedProtect::new(
            r_eval_str(
                r#"function() {
                    stop(errorCondition("held", class = "gc_held_error", call = quote(thrower())))
                }"#,
                miniextendr_api::sys::R_BaseEnv,
            )
            .expect("the closure evaluates"),
        );
        let call = RCall::from_sexp(thrower.get());
        call.eval_base().expect_err("thrower() raises")
    };

    // Allocate while only the error holds the condition and its call.
    for i in 0..50 {
        let text = unsafe { OwnedProtect::new(SEXP::scalar_string_from_str(&format!("x{i}"))) };
        let _list = unsafe { OwnedProtect::new(SEXP::alloc_list(8)) };
        assert!(text.get().string_elt_str(0).is_some());
    }

    let call_name = error.call().map_or_else(
        || "<no call>".to_owned(),
        |call| {
            // SAFETY: `call` is a LANGSXP rooted by `error`.
            let head = unsafe { miniextendr_api::sys::CAR(call) };
            if head.type_of() == SEXPTYPE::SYMSXP {
                head.printname()
                    .r_char_str()
                    .map_or_else(String::new, ToOwned::to_owned)
            } else {
                "<not a symbol>".to_owned()
            }
        },
    );
    let condition_message = error
        .condition()
        .vector_elt(0)
        .string_elt_str(0)
        .unwrap_or_default()
        .to_owned();
    let mut out = vec![error.message().to_owned()];
    out.extend(error.classes().iter().cloned());
    out.push(call_name);
    out.push(condition_message);
    out
}

/// Drive `RCall::try_eval_with_handlers` (#1893) under GC pressure: a value,
/// then an R error held as an `REvalError` across allocations.
///
/// The evaluation holds its slot across R's `tryCatch()` (which allocates),
/// the caught condition across the `conditionMessage()` and `conditionCall()`
/// calls, and the error then lives across a loop that allocates. The
/// erroring call first signals a warning that a handler in the evaluated code
/// muffles, so the warning walks the handler stack through the evaluation's
/// `tryCatch()` and the fixture stays quiet. Returns the value, the message,
/// the classes and the call's function name: `"alpha-beta"`, `"held"`,
/// `"gc_held_error"`, `"error"`, `"condition"`, `"thrower"`.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_try_eval_with_handlers() -> Vec<String> {
    use miniextendr_api::expression::{RCall, r_eval_str};

    // SAFETY: main thread (#[miniextendr] body); `RCall` roots its arguments
    // and the value is read before the next allocation.
    let value = unsafe {
        let value = RCall::new("paste")
            .arg(SEXP::scalar_string_from_str("alpha"))
            .arg(SEXP::scalar_string_from_str("beta"))
            .named_arg("sep", SEXP::scalar_string_from_str("-"))
            .try_eval_with_handlers(miniextendr_api::sys::R_BaseEnv)
            .expect("paste() evaluates");
        value.string_elt_str(0).unwrap_or_default().to_owned()
    };

    // SAFETY: main thread; `thrower` is rooted while the call is built, and
    // the error roots what it holds.
    let error = unsafe {
        let thrower = OwnedProtect::new(
            r_eval_str(
                r#"function() withCallingHandlers({
                    warning("muffled")
                    stop(errorCondition("held", class = "gc_held_error", call = quote(thrower())))
                }, warning = function(w) invokeRestart("muffleWarning"))"#,
                miniextendr_api::sys::R_BaseEnv,
            )
            .expect("the closure evaluates"),
        );
        let call = RCall::from_sexp(thrower.get());
        call.try_eval_with_handlers(miniextendr_api::sys::R_BaseEnv)
            .expect_err("thrower() raises")
    };

    // Allocate while only the error holds the condition and its call.
    for i in 0..50 {
        let text = unsafe { OwnedProtect::new(SEXP::scalar_string_from_str(&format!("x{i}"))) };
        let _list = unsafe { OwnedProtect::new(SEXP::alloc_list(8)) };
        assert!(text.get().string_elt_str(0).is_some());
    }

    let call_name = error.call().map_or_else(
        || "<no call>".to_owned(),
        |call| {
            // SAFETY: `call` is a LANGSXP rooted by `error`.
            let head = unsafe { miniextendr_api::sys::CAR(call) };
            if head.type_of() == SEXPTYPE::SYMSXP {
                head.printname()
                    .r_char_str()
                    .map_or_else(String::new, ToOwned::to_owned)
            } else {
                "<not a symbol>".to_owned()
            }
        },
    );
    let mut out = vec![value, error.message().to_owned()];
    out.extend(error.classes().iter().cloned());
    out.push(call_name);
    out
}

// endregion

// region: RValue (#1050)

/// Stress `RValue`'s recursive `List` build + full SEXP→`RValue` round-trip
/// under GC pressure.
///
/// `RValue::List::into_sexp` builds a `VECSXP` and roots each recursively-built
/// child before the next allocates — the canonical "SEXP storage across
/// allocations" shape (#430). This fixture builds a nested, mixed, NA-bearing
/// tree (named + unnamed slots, every atomic variant, empty vectors, a nested
/// list), converts it to a `SEXP`, then decodes it back with
/// `RValue::try_from_sexp` and asserts the structure survived. The interleaved
/// `charsxp` / `SET_VECTOR_ELT` allocations of the list build exercise the
/// protect discipline; a collected child would surface as a wrong/garbage slot.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_rvalue_roundtrip() {
    use miniextendr_api::from_r::TryFromSexp as _;
    use miniextendr_api::{IntoR, RValue};

    for _round in 0..4 {
        let tree = RValue::List(vec![
            (Some("lgl".into()), RValue::Logical(vec![Some(true), None])),
            (Some("int".into()), RValue::Integer(vec![Some(7), None])),
            (Some("dbl".into()), RValue::Double(vec![1.5, 2.5])),
            (
                Some("chr".into()),
                RValue::Character(vec![Some("hi".into()), None]),
            ),
            (Some("raw".into()), RValue::Raw(vec![1, 2, 3])),
            (Some("nul".into()), RValue::Null),
            (Some("empty".into()), RValue::Integer(vec![])),
            (
                Some("nested".into()),
                RValue::List(vec![
                    (None, RValue::Integer(vec![Some(1)])),
                    (
                        Some("inner".into()),
                        RValue::Character(vec![Some("x".into())]),
                    ),
                ]),
            ),
        ]);

        let sexp = tree.into_sexp();
        let _guard = unsafe { miniextendr_api::gc_protect::OwnedProtect::new(sexp) };

        let decoded = RValue::try_from_sexp(sexp).expect("RValue must round-trip");
        let RValue::List(pairs) = decoded else {
            panic!("expected List, got {decoded:?}");
        };
        assert_eq!(pairs.len(), 8, "top-level list lost slots");
        assert!(matches!(&pairs[0].1, RValue::Logical(v) if v == &[Some(true), None]));
        assert!(matches!(&pairs[1].1, RValue::Integer(v) if v == &[Some(7), None]));
        assert!(matches!(&pairs[3].1, RValue::Character(v) if v == &[Some("hi".into()), None]));
        assert!(matches!(&pairs[4].1, RValue::Raw(v) if v == &[1, 2, 3]));
        assert!(matches!(&pairs[5].1, RValue::Null));
        assert!(matches!(&pairs[6].1, RValue::Integer(v) if v.is_empty()));
        // Nested list: unnamed first slot (None), named second slot.
        let RValue::List(inner) = &pairs[7].1 else {
            panic!("expected nested List, got {:?}", pairs[7].1);
        };
        assert_eq!(inner[0].0, None, "unnamed nested slot lost its None name");
        assert_eq!(inner[1].0.as_deref(), Some("inner"));
    }
}

// endregion

// region: deferred conditions (#1448)

/// Deferred conditions: three typed conditions with `data` fields queued
/// during the call and signalled by `deferred_condition::finish` after the
/// value is built. The value and each tagged condition list are rooted across
/// the `Rf_eval` of the R helper; this drives that path under gctorture.
/// Plain conditions (not warnings) so the sweep stays quiet.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_deferred_conditions() -> Vec<i32> {
    for i in 0..3 {
        miniextendr_api::defer_condition!(
            class = "gc_stress_deferred",
            data = { index = i, label = format!("item {i}") },
            "deferred {i}"
        );
    }
    vec![1, 2, 3]
}

// endregion

/// Exercise serde return conversion at the generated boundary under GC pressure.
#[cfg(feature = "serde")]
#[miniextendr(noexport, serialize)]
pub fn gc_stress_serialized_return() -> crate::serialize_attr_tests::SerializedRecord {
    crate::serialize_attr_tests::serialized_record_attr(41)
}

// region: deferred callback return rooting (#1518)

/// Exercise the ALTREP SEXP-returning sum guard while it signals conditions.
/// No warning output, so this is safe for the automatic no-argument GC sweep.
#[miniextendr(noexport)]
pub fn gc_stress_deferred_guard_result() -> miniextendr_api::SEXP {
    use miniextendr_api::expression::RCall;
    use miniextendr_api::{OwnedProtect, sys};
    unsafe {
        let vector = OwnedProtect::new(crate::deferred_condition_tests::deferred_guard_altrep(0));
        RCall::new("sum")
            .arg(vector.get())
            .eval_with_handlers(sys::R_BaseEnv)
    }
}

// endregion

// region: deferred connection open rooting (#1518)

/// The builder must root its new connection while open() signals conditions.
#[cfg(all(feature = "connections", any(r_4_6, feature = "nonapi")))]
#[miniextendr(noexport)]
pub fn gc_stress_deferred_connection_open() {
    use miniextendr_api::expression::RCall;
    use miniextendr_api::{OwnedProtect, sys};
    unsafe {
        let connection =
            OwnedProtect::new(crate::deferred_condition_tests::deferred_guard_connection());
        RCall::new("close")
            .arg(connection.get())
            .eval_with_handlers(sys::R_BaseEnv);
    }
}

// endregion

// region: AsCharacterVec conversion rooting

/// `AsCharacterVec` must keep the character vector R's conversion produced
/// rooted while it copies the strings out. A double vector without attributes
/// becomes a deferred-string ALTREP whose elements are allocated as they are
/// read; a named integer vector is coerced eagerly; a `Date` and a factor go
/// through an `as.character()` dispatch whose result arrives unprotected.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_as_character() -> Vec<Option<String>> {
    use miniextendr_api::AsCharacterVec;
    use miniextendr_api::from_r::TryFromSexp;

    // Each input is protected as soon as it exists, before the next allocates.
    fn eval(src: &str) -> OwnedProtect {
        let sexp = miniextendr_api::r_str!(src).expect("fixture source evaluates");
        unsafe { OwnedProtect::new(sexp) }
    }
    let doubles: Vec<f64> = (0..50).map(|i| f64::from(i) + 0.5).collect();
    let inputs = [
        unsafe { OwnedProtect::new(doubles.into_sexp()) },
        eval("c(a = 1L, b = NA)"),
        eval(r#"as.Date("2024-01-15") + 0:9"#),
        eval(r#"factor(c("b", NA, "a", "b"))"#),
    ];
    inputs
        .iter()
        .flat_map(|input| {
            AsCharacterVec::try_from_sexp(input.get())
                .expect("atomic input converts")
                .0
        })
        .collect()
}

// endregion

// region: trait View argument rooting

/// Trait whose View method crosses several freshly allocated arguments.
///
/// The View converts each Rust argument to a SEXP before calling through the
/// vtable, so every converted argument must stay rooted while the later ones
/// allocate, and through the shim's conversions back to Rust.
#[miniextendr]
pub trait ViewArgProbe: miniextendr_api::TypedExternal {
    /// Join every argument into one string, so a corrupted argument shows.
    fn join_args(
        self: miniextendr_api::ExternalPtrRef<'_, Self>,
        first: String,
        second: String,
        values: Vec<f64>,
        tags: Vec<String>,
        last: String,
    ) -> String;
}

/// Host type for the trait View argument fixture.
#[derive(miniextendr_api::ExternalPtr)]
pub struct ViewArgHost {
    prefix: String,
    #[r_data]
    keepalive: miniextendr_api::externalptr::Sidecar<SEXP>,
}

#[miniextendr(env, noexport)]
impl ViewArgHost {
    fn new(prefix: String) -> Self {
        Self {
            prefix,
            keepalive: miniextendr_api::externalptr::Sidecar::new(SEXP::nil()),
        }
    }
}

#[miniextendr(env, noexport)]
impl ViewArgProbe for ViewArgHost {
    fn join_args(
        self: miniextendr_api::ExternalPtrRef<'_, Self>,
        first: String,
        second: String,
        values: Vec<f64>,
        tags: Vec<String>,
        last: String,
    ) -> String {
        use miniextendr_api::TryFromSexp;
        assert_eq!(
            Vec::<i32>::try_from_sexp(Self::keepalive(&self)).unwrap(),
            [13, 21, 34]
        );
        format!(
            "{}|{first}|{second}|{values:?}|{tags:?}|{last}",
            self.prefix
        )
    }
}

/// Call a trait method through its View with several allocating arguments.
///
/// The View converts `first`, `second`, `values`, `tags` and `last` to SEXPs
/// one after another; each conversion allocates, so an argument left
/// unrooted by the View is collected under `gctorture(TRUE)` and the shim
/// reads a freed or reused node. The same-size strings make a reused node
/// likely, which turns the use-after-free into a wrong value or a type error.
///
/// The View is also the receiver's only root once it is built. A full
/// collection runs finalizers, which the allocation-triggered collections
/// of `gctorture(TRUE)` do not; without that root it would drop the host,
/// and a weak reference reports this before the View reads the freed host.
///
/// The host's `keepalive` sidecar starts as a pending value, rooted only
/// until it sits in a slot. `mx_wrap` must move it into the receiver's
/// protection list, so it survives the collection through the View's root.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_trait_view_args() -> String {
    use miniextendr_api::gc_protect::ProtectScope;
    use miniextendr_api::{Rboolean, sys};

    // The constructor's temporary roots end before argument conversion. The
    // View must retain its receiver, which in turn must retain its sidecar.
    let (view, weak) = unsafe {
        let scope = ProtectScope::new();
        let source = scope.protect(vec![13_i32, 21, 34].into_sexp()).get();
        let mut host = ViewArgHost::new("host".to_string());
        host.keepalive = miniextendr_api::externalptr::Sidecar::new(source);
        let handle = scope
            .protect(miniextendr_api::trait_abi::ccall::mx_wrap(
                __mx_wrap_ViewArgHost(host),
            ))
            .get();
        let weak = sys::R_MakeWeakRef(handle, SEXP::nil(), SEXP::nil(), Rboolean::FALSE);
        let weak = scope.protect(weak).get();
        (ViewArgProbeView::from_sexp(handle), weak)
    };
    // Nothing allocated since the scope ended.
    let weak = unsafe { OwnedProtect::new(weak) };
    unsafe { sys::R_gc() };
    assert!(
        !unsafe { sys::R_WeakRefKey(weak.get()) }.is_nil(),
        "the trait View lost its receiver root"
    );
    // `join_args` reads the `keepalive` sidecar through its owner receiver.
    let joined = view.join_args(
        "first".to_string(),
        "second".to_string(),
        vec![1.5, 2.5],
        vec!["x".to_string(), "y".to_string()],
        "last".to_string(),
    );
    assert_eq!(
        joined, r#"host|first|second|[1.5, 2.5]|["x", "y"]|last"#,
        "trait View arguments were corrupted"
    );
    joined
}

// endregion

// region: borrowed list alias preflight (#1252)

/// Check nested-list alias rejection while R allocations run under gctorture.
#[miniextendr(noexport)]
pub fn gc_stress_slice_alias_guard() {
    use miniextendr_api::gc_protect::ProtectScope;
    use miniextendr_api::{IntoR, SexpExt};

    unsafe {
        let scope = ProtectScope::new();
        let vector = scope.protect(vec![1_i32, 2, 3].into_sexp()).get();
        let inner = scope.alloc_vecsxp(1).get();
        inner.set_vector_elt(0, vector);
        let outer = scope.alloc_vecsxp(1).get();
        outer.set_vector_elt(0, inner);
        let other = scope.alloc_vecsxp(1).get();
        other.set_vector_elt(0, vector);
        let result = scope
            .protect(super::alias_fixtures::C_miniextendr_alias_nested_lists(
                SEXP::nil(),
                outer,
                other,
            ))
            .get();
        assert!(
            result
                .vector_elt(0)
                .string_elt_str(0)
                .unwrap()
                .contains("aliasing")
        );
        assert_eq!(vector.integer_elt(0), 1);

        // Each ALTREP list access allocates a fresh vector. Exercise the
        // self-pair walk, then reject the first owned input before constructing
        // any borrowed slices from these temporary elements.
        let allocating = scope.protect(super::integer_sequence_list(3)).get();
        let invalid = scope.protect("invalid".into_sexp()).get();
        let result = scope
            .protect(super::alias_fixtures::C_miniextendr_alias_owned_and_list(
                SEXP::nil(),
                invalid,
                allocating,
            ))
            .get();
        assert!(
            result
                .vector_elt(0)
                .string_elt_str(0)
                .unwrap()
                .contains("'a' must be integer")
        );
    }
}

// endregion

// region: tuple field alias preflight (#2014)

/// Check tuple-field alias rejection while R allocations run under gctorture.
#[miniextendr(noexport)]
pub fn gc_stress_tuple_alias_guard() {
    use miniextendr_api::gc_protect::ProtectScope;
    use miniextendr_api::{IntoR, SexpExt};

    unsafe {
        let scope = ProtectScope::new();
        // Each access to the ALTREP list field allocates a fresh vector, so the
        // field walks allocate. The shared field aliases `other`, which rejects
        // the call before any slice is constructed from those temporaries.
        let vector = scope.protect(vec![1_i32, 2, 3].into_sexp()).get();
        let allocating = scope.protect(super::integer_sequence_list(3)).get();
        let pair = scope.alloc_vecsxp(2).get();
        pair.set_vector_elt(0, allocating);
        pair.set_vector_elt(1, vector);
        let result = scope
            .protect(super::alias_fixtures::C_miniextendr_alias_tuple_list_field(
                SEXP::nil(),
                pair,
                vector,
            ))
            .get();
        assert!(
            result
                .vector_elt(0)
                .string_elt_str(0)
                .unwrap()
                .contains("parameters `pair` and `other`")
        );
        assert_eq!(vector.integer_elt(0), 1);

        // Nested tuples: the inner tuples' fields share one scalar.
        let scalar = scope.protect(7_i32.into_sexp()).get();
        let owned = scope.protect(1_i32.into_sexp()).get();
        let first = scope.alloc_vecsxp(2).get();
        first.set_vector_elt(0, owned);
        first.set_vector_elt(1, scalar);
        let second = scope.alloc_vecsxp(1).get();
        second.set_vector_elt(0, scalar);
        let nested = scope.alloc_vecsxp(2).get();
        nested.set_vector_elt(0, first);
        nested.set_vector_elt(1, second);
        let result = scope
            .protect(super::alias_fixtures::C_miniextendr_alias_tuple_nested(
                SEXP::nil(),
                nested,
            ))
            .get();
        assert!(
            result
                .vector_elt(0)
                .string_elt_str(0)
                .unwrap()
                .contains("duplicate elements")
        );
        assert_eq!(scalar.integer_elt(0), 7);
    }
}

// endregion

// region: Factor constructor roots (#1408)

/// Build factors through the raw-levels, one-shot, and cached-levels paths.
///
/// Each call uses new level names for the first two factors, so every level
/// string is a fresh CHARSXP allocation. A fresh R process also exercises the
/// cold factor-class and permanent-level caches.
/// @return Three factors: codes 8, NA for the first; 8, NA, 1, 4, 8 for the others.
#[miniextendr]
pub fn gc_stress_factor_construction() -> SEXP {
    use miniextendr_api::factor::{
        build_factor, build_factor_with_levels, build_levels_sexp, build_levels_sexp_cached,
    };
    use miniextendr_api::gc_protect::ProtectScope;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static INVOCATION: AtomicUsize = AtomicUsize::new(0);
    static CACHED_LEVELS: OnceLock<SEXP> = OnceLock::new();
    let invocation = INVOCATION.fetch_add(1, Ordering::Relaxed);
    let indices = [8, miniextendr_api::altrep_traits::NA_INTEGER, 1, 4, 8];
    unsafe {
        let scope = ProtectScope::new();
        let result = scope.alloc_vecsxp(3);
        for (index, path) in ["raw", "one_shot"].into_iter().enumerate() {
            // Eight pointers use the same R allocation size class as these
            // fresh strings, making a collected container likely to be reused.
            let names = [
                "alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta",
            ]
            .map(|level| format!("miniextendr_factor_1408_{invocation}_{path}_{level}"));
            let names = names.each_ref().map(String::as_str);
            let factor = if path == "raw" {
                let levels = scope.protect(build_levels_sexp(&names));
                // Two integer codes use the same size class as the cold
                // one-element factor-class STRSXP.
                build_factor(&indices[..2], levels.get())
            } else {
                build_factor_with_levels(&indices, &names)
            };
            let factor = scope.protect(factor);
            result.set_vector_elt(
                index.try_into().expect("factor index fits R_xlen_t"),
                factor.get(),
            );
        }
        let levels = *CACHED_LEVELS.get_or_init(|| {
            build_levels_sexp_cached(&[
                "miniextendr_factor_1408_cached_alpha",
                "miniextendr_factor_1408_cached_beta",
                "miniextendr_factor_1408_cached_gamma",
                "miniextendr_factor_1408_cached_delta",
                "miniextendr_factor_1408_cached_epsilon",
                "miniextendr_factor_1408_cached_zeta",
                "miniextendr_factor_1408_cached_eta",
                "miniextendr_factor_1408_cached_theta",
            ])
        });
        let factor = scope.protect(build_factor(&indices, levels));
        result.set_vector_elt(2, factor.get());
        result.get()
    }
}

// endregion

// region: unforced dots (LazyDots, #1892)

/// Drive `LazyDots` (#1892) under GC pressure: the expressions it reads
/// (before R 4.6 `substitute(list(...))` once, kept by `R_PreserveObject`
/// while their elements sit in a `Vec<SEXP>`; from R 4.6 each element from
/// the frame's `...` through R's dots C API, #1898) are held across a loop
/// that allocates, then read, forced and `try_force`d.
///
/// The frame is a closure's own `environment()` whose `...` holds a forwarded
/// element (`first = y`, from the forwarding frame), a promise, an empty
/// element, a call and an element that raises. Returns, in order: the count,
/// the names (`""` for an unnamed element), whether each is empty, each
/// expression (a symbol's name, `call:<head>` for a call, `""` for the empty
/// one), the forced values of `first`, `a` and `..4`, then the `try_force`
/// messages of `bad` and of the empty element.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_lazy_dots() -> Vec<String> {
    use miniextendr_api::LazyDots;
    use miniextendr_api::expression::r_eval_str;

    // SAFETY: main thread (#[miniextendr] body); the frame is rooted for the
    // whole fixture, and it roots every promise in its `...`.
    let frame = unsafe {
        OwnedProtect::new(
            r_eval_str(
                r#"local({
                    x <- 2
                    inner <- function(...) environment()
                    outer <- function(...) {
                        y <- 10
                        inner(first = y, ...)
                    }
                    outer(a = x + 1, , paste0("b", x), bad = stop("held"))
                })"#,
                miniextendr_api::sys::R_BaseEnv,
            )
            .expect("the frame evaluates"),
        )
    };
    let env = frame.get();
    // SAFETY: `env` is a closure frame with `...` bound, rooted by `frame`.
    let rest = unsafe { LazyDots::__mx_from_wrapper_arg(&env) };
    let n = rest.len();
    // Read the expressions once, then allocate while only `rest` roots them.
    let _ = rest.expr(0);
    for i in 0..50 {
        let text = unsafe { OwnedProtect::new(SEXP::scalar_string_from_str(&format!("x{i}"))) };
        let _list = unsafe { OwnedProtect::new(SEXP::alloc_list(8)) };
        assert!(text.get().string_elt_str(0).is_some());
    }

    let symbol_name = |sym: SEXP| {
        sym.printname()
            .r_char_str()
            .map_or_else(String::new, ToOwned::to_owned)
    };
    let joined = |parts: Vec<String>| parts.join(",");
    let mut out = vec![n.to_string()];
    out.push(joined(
        rest.names()
            .into_iter()
            .map(|name| name.unwrap_or_default().to_owned())
            .collect(),
    ));
    out.push(joined(
        (0..n).map(|i| rest.is_missing_arg(i).to_string()).collect(),
    ));
    out.push(joined(
        (0..n)
            .map(|i| {
                let expr = rest.expr(i);
                if expr.type_of() == SEXPTYPE::SYMSXP {
                    symbol_name(expr)
                } else {
                    // SAFETY: a LANGSXP rooted by `rest`.
                    format!(
                        "call:{}",
                        symbol_name(unsafe { miniextendr_api::sys::CAR(expr) })
                    )
                }
            })
            .collect(),
    ));
    // The quosures and their names, while only the scope holds them.
    let scope = unsafe { miniextendr_api::gc_protect::ProtectScope::new() };
    let quosures = rest.enquos(&scope);
    unsafe { miniextendr_api::sys::R_gc() };
    assert_eq!(quosures.len(), n);
    for (i, (name, quosure)) in quosures.iter().enumerate() {
        assert_eq!(*name, rest.names()[i]);
        assert_eq!(quosure.expr().type_of(), rest.expr(i).type_of());
    }
    for i in [0, 1] {
        out.push(rest.force(i).real_elt(0).to_string());
    }
    out.push(
        rest.force(3)
            .string_elt_str(0)
            .unwrap_or_default()
            .to_owned(),
    );
    for i in [4, 2] {
        out.push(match rest.try_force(i) {
            Ok(_) => "<no error>".to_owned(),
            Err(err) => err.message().to_owned(),
        });
    }
    out
}

// Built against R >= 4.6 only, like `LazyDots::state` (#1898).
/// Drive `LazyDots::state` (#1898) under GC pressure: the environments
/// of unforced elements, which R stops reaching once it forces them, are
/// kept by the `LazyDots` value alone.
///
/// The frame's `...` holds `c = w + 1` (written in `fwd`), an `a = z + 1`
/// and a `b = z * 2` forwarded from `make` through `fwd`, and an empty
/// element; `fwd` and `make` have returned, so their frames are reachable
/// only through those promises. Each element's `state` is read, every
/// non-empty one forced (R clears its promise's environment), then the
/// fixture allocates and collects, and evaluates each expression again in
/// the environment `state` reported. Returns, in order: the states before
/// and after forcing, the forced values, and the values evaluated again.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep
/// (#430).
#[cfg(r_4_6)]
#[miniextendr(noexport)]
pub fn gc_stress_lazy_dots_state() -> Vec<String> {
    use miniextendr_api::expression::{eval_with_handlers, r_eval_str};
    use miniextendr_api::{DotState, LazyDots};

    // SAFETY: main thread (#[miniextendr] body); the frame is rooted for
    // the whole fixture, and it roots every promise in its `...`.
    let frame = unsafe {
        OwnedProtect::new(
            r_eval_str(
                r#"local({
                    inner <- function(...) environment()
                    fwd <- function(...) {
                        w <- 5
                        inner(c = w + 1, ...)
                    }
                    make <- function() {
                        z <- 42
                        fwd(a = z + 1, , b = z * 2)
                    }
                    make()
                })"#,
                miniextendr_api::sys::R_BaseEnv,
            )
            .expect("the frame evaluates"),
        )
    };
    let env = frame.get();
    // SAFETY: `env` is a closure frame with `...` bound, rooted by `frame`.
    let rest = unsafe { LazyDots::__mx_from_wrapper_arg(&env) };
    let given = [0, 1, 3];
    let state_name = |state: DotState<'_>| match state {
        DotState::Missing => "missing",
        DotState::Value => "value",
        DotState::Delayed { .. } => "delayed",
        DotState::Forced => "forced",
        _ => "other",
    };
    let states = || {
        (0..rest.len())
            .map(|i| state_name(rest.state(i)))
            .collect::<Vec<_>>()
            .join(",")
    };

    let mut out = vec![states()];
    // Borrowed from `rest`, which roots them.
    let envs: Vec<&SEXP> = given
        .iter()
        .map(|&i| match rest.state(i) {
            DotState::Delayed { env } => env,
            other => panic!("element {i} is {other:?}, not an unforced promise"),
        })
        .collect();
    let forced: Vec<String> = given
        .iter()
        .map(|&i| rest.force(i).real_elt(0).to_string())
        .collect();
    out.push(states());
    // The environments are reachable only through `rest` now.
    for i in 0..50 {
        let text = unsafe { OwnedProtect::new(SEXP::scalar_string_from_str(&format!("x{i}"))) };
        let _list = unsafe { OwnedProtect::new(SEXP::alloc_list(8)) };
        assert!(text.get().string_elt_str(0).is_some());
    }
    unsafe { miniextendr_api::sys::R_gc() };
    out.push(forced.join(","));
    out.push(
        given
            .iter()
            .zip(&envs)
            // SAFETY: as above; each expression is rooted by the frame and
            // each environment by `rest`. The value is read at once.
            .map(|(&i, &&env)| {
                unsafe { eval_with_handlers(rest.expr(i), env) }
                    .real_elt(0)
                    .to_string()
            })
            .collect::<Vec<_>>()
            .join(","),
    );
    out
}

// endregion

// region: ListAccumulator (#1907) and the bounded ProtectScope

/// Push fresh, unrooted SEXPs into a `ListAccumulator` that grows on every
/// push (capacity 1, then doubling), through `push` and `push_named`. Under
/// `gctorture(TRUE)` each growth collects: a value not rooted before the
/// growth would be freed and read back as garbage.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_list_accumulator() -> SEXP {
    use miniextendr_api::ListAccumulator;
    let mut acc = ListAccumulator::named(1);
    for i in 0..12_i32 {
        let n = isize::try_from(i + 1).expect("small length");
        let fresh = unsafe { miniextendr_api::sys::Rf_allocVector(SEXPTYPE::INTSXP, n) };
        if i % 3 == 2 {
            acc.push_named(&format!("v{i}"), fresh);
        } else {
            acc.push(fresh);
        }
    }
    let list = acc.into_list();
    for i in 0..12_isize {
        let elt = list.as_sexp().vector_elt(i);
        assert_eq!(elt.type_of(), SEXPTYPE::INTSXP, "element {i} was collected");
        assert_eq!(elt.xlength(), i + 1, "element {i} was collected");
    }
    list.into_sexp()
}

/// Protect past `ProtectScope::STACK_ROOTS` fresh values through one scope,
/// allocating between them, then build a list from the rooted values (the
/// per-row shape a downstream crate used). Past the first `STACK_ROOTS`, the
/// first value's entry holds a list of it and the later values, which grows
/// twice as they come; under `gctorture(TRUE)` one it lost would be freed and
/// read back as garbage.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_protect_scope_spill() -> SEXP {
    use miniextendr_api::{List, ProtectScope};
    let n = usize::try_from(ProtectScope::STACK_ROOTS).expect("positive") + 200;
    unsafe {
        let scope = ProtectScope::new();
        let values: Vec<SEXP> = (0..n)
            .map(|i| {
                let i = i32::try_from(i).expect("small index");
                let value = scope.protect_raw(vec![i, -i].into_sexp());
                let _garbage = miniextendr_api::sys::Rf_allocVector(SEXPTYPE::INTSXP, 8);
                value
            })
            .collect();
        assert_eq!(scope.count(), ProtectScope::STACK_ROOTS);
        for (i, value) in (0..).zip(&values) {
            assert_eq!(value.as_slice::<i32>(), [i, -i], "value {i} was collected");
        }
        List::from_raw_values(values).as_sexp()
    }
}

// region: Preserved (#1999) and REnv bindings (#1997)

/// A Rust value that keeps R objects the way a fitted model keeps its data:
/// [`Preserved`](miniextendr_api::Preserved) fields of a struct that lives in
/// an `ExternalPtr`, released when R's finalizer drops the struct.
#[derive(miniextendr_api::ExternalPtr)]
pub struct GcStressKeptFrame {
    frame: miniextendr_api::Preserved,
    columns: Vec<miniextendr_api::Preserved>,
}

/// Hold R objects in `Preserved` handles across R allocations: a data frame
/// R built and six vectors, cloned, partly dropped out of order, then moved
/// into an `ExternalPtr` and read back through it. Under `gctorture(TRUE)`
/// every allocation collects, so an object no handle roots is freed before
/// the read-back.
///
/// Returns `list(frame, sums, kept)`: the frame (a clone handed back through
/// `IntoR`), the column sums read through the pointer (`40, 32, 24, 16, 8, 0`),
/// and the pointer itself, whose finalizer releases the struct's handles.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_preserved() -> miniextendr_api::NamedListBuilder {
    use miniextendr_api::expression::r_eval_str_global;
    use miniextendr_api::{ExternalPtr, NamedListBuilder, Preserved};

    let churn = || {
        for i in 0..32i32 {
            let _ = vec![i; 64].into_sexp();
            let _ = vec![format!("s{i}"); 4].into_sexp();
        }
    };

    let frame = Preserved::new(
        unsafe { r_eval_str_global("data.frame(id = 1:5, label = letters[1:5])") }
            .expect("data.frame() evaluates"),
    );
    let mut columns: Vec<Preserved> = (0..6).map(|i| Preserved::new(vec![i; 8])).collect();
    churn();
    // The struct gets its own entries; the originals drop in another order.
    let kept = GcStressKeptFrame {
        frame: frame.clone(),
        columns: columns.iter().rev().cloned().collect(),
    };
    columns.swap(1, 4);
    drop(columns);
    drop(frame);
    let kept = ExternalPtr::new(kept);
    churn();

    let value = kept.borrow();
    let sums: Vec<i32> = value
        .columns
        .iter()
        .map(|column| unsafe { column.as_slice::<i32>() }.iter().sum())
        .collect();
    let frame = value.frame.clone();
    drop(value);
    let mut out = NamedListBuilder::new();
    out.push("frame", frame);
    out.push("sums", sums);
    out.push("kept", kept);
    churn();
    out
}

/// Bind fresh, unrooted values with `REnv::define` in a new environment and
/// read them back with `REnv::get` / `get_inherits`, under allocation
/// pressure: `define` must root each value while it allocates.
///
/// Returns the child environment, whose `v0` … `v7` hold `rep(i, 16)`; its
/// parent holds `shared = "parent"`.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_env_bindings() -> SEXP {
    use miniextendr_api::ProtectScope;
    use miniextendr_api::expression::REnv;

    unsafe {
        let scope = ProtectScope::new();
        let parent = scope.new_env(REnv::base().as_sexp(), true, 4);
        let child = scope.new_env(parent.get(), true, 8);
        let parent_env = REnv::from_sexp(parent.get());
        let child_env = REnv::from_sexp(child.get());
        parent_env.define("shared", "parent".into_sexp());
        for i in 0..8i32 {
            child_env.define(&format!("v{i}"), vec![i; 16].into_sexp());
            let _ = vec![i; 64].into_sexp();
        }
        for i in 0..8i32 {
            let value = child_env.get(&format!("v{i}")).expect("bound above");
            assert_eq!(value.as_slice::<i32>(), &[i; 16], "v{i} was collected");
        }
        assert!(child_env.get("shared").is_none());
        let shared = child_env
            .get_inherits("shared")
            .expect("bound in the parent");
        assert_eq!(shared.string_elt_str(0), Some("parent"));
        child.get()
    }
}

// endregion

/// Exercise tuple rows, optional NULL rows, and nested allocations under GC.
#[miniextendr(noexport)]
pub fn gc_stress_tuple_containers() -> Vec<Option<(i32, String, Vec<i32>)>> {
    (0..16)
        .map(|index| {
            if index % 4 == 0 {
                None
            } else {
                Some((index, format!("row-{index}"), vec![index, index + 1]))
            }
        })
        .collect()
}

// region: owned character views (#1427)

/// Rooted string owners survive local source guards and arbitrary drop order.
/// @noRd
#[miniextendr(noexport)]
pub fn gc_stress_protected_strvec() {
    use miniextendr_api::{OwnedProtect, ProtectedStrVec, TryFromSexp};
    let make = |text: String| {
        let source = unsafe { OwnedProtect::new(vec![text].into_sexp()) };
        ProtectedStrVec::try_from_sexp(source.get()).unwrap()
    };
    let first = make("first".into());
    let second = make("surviving character owner".into());
    drop(first);
    for i in 0..32 {
        let transient = make(format!("transient {i}"));
        assert_eq!(
            second.as_strvec().get_str(0),
            Some("surviving character owner")
        );
        drop(transient);
    }
}

// endregion

// region: rooted iterator list cache (#2054)

type GcListSource = std::iter::Map<std::ops::Range<i32>, fn(i32) -> SEXP>;

fn gc_list_element(i: i32) -> SEXP {
    if i == 2 {
        SEXP::nil()
    } else {
        vec![i, i + 10].into_sexp()
    }
}

#[derive(Clone, miniextendr_api::AltrepList)]
#[altrep(manual, serialize, duplicate = "clone", class = "GcRootedIteratorList")]
struct GcRootedIteratorList(miniextendr_api::altrep_data::IterListData<GcListSource>);

impl miniextendr_api::altrep_data::AltrepLen for GcRootedIteratorList {
    fn altrep_len(&self) -> usize {
        miniextendr_api::altrep_data::AltrepLen::altrep_len(&self.0)
    }
}

impl miniextendr_api::altrep_data::AltListData for GcRootedIteratorList {
    fn elt(&self, i: usize) -> SEXP {
        miniextendr_api::altrep_data::AltListData::elt(&self.0, i)
    }
}

impl miniextendr_api::altrep_data::AltrepSerialize for GcRootedIteratorList {
    fn serialized_state(&self) -> SEXP {
        miniextendr_api::altrep_data::AltrepSerialize::serialized_state(&self.0)
    }
    fn unserialize(state: SEXP) -> Option<Self> {
        <miniextendr_api::altrep_data::IterListData<GcListSource> as miniextendr_api::altrep_data::AltrepSerialize>::unserialize(state).map(Self)
    }
}

/// Keep allocating iterator elements through reads, duplication and restoration.
/// @noRd
#[miniextendr(noexport)]
pub fn gc_stress_altrep_list_iterator() -> SEXP {
    use miniextendr_api::altrep_data::{AltrepSerialize, IterListData};
    use miniextendr_api::altrep_traits::Altrep;

    unsafe {
        let source = (0..8).map(gc_list_element as fn(i32) -> SEXP);
        let original = OwnedProtect::new(
            GcRootedIteratorList(IterListData::from_exact_iter(source)).into_sexp(),
        );
        assert_eq!(original.get().vector_elt(3).integer_elt(0), 3);
        let copy = OwnedProtect::new(<GcRootedIteratorList as Altrep>::duplicate(
            original.get(),
            true,
        ));
        assert_eq!(copy.get().vector_elt(7).integer_elt(0), 7);
        let state = OwnedProtect::new(<GcRootedIteratorList as Altrep>::serialized_state(
            original.get(),
        ));
        let restored = OwnedProtect::new(
            <GcRootedIteratorList as AltrepSerialize>::unserialize(state.get())
                .unwrap()
                .into_sexp(),
        );
        for list in [original.get(), copy.get(), restored.get()] {
            for i in 0..8 {
                if i == 2 {
                    assert!(list.vector_elt(i).is_nil());
                } else {
                    let value = list.vector_elt(i);
                    assert_eq!(value.integer_elt(0), i32::try_from(i).unwrap());
                    assert_eq!(value.integer_elt(1), i32::try_from(i).unwrap() + 10);
                }
            }
        }
        state.get()
    }
}

/// Write into derive lists, through R's `SET_VECTOR_ELT` (GC off) and through
/// the class's own `set_elt` (GC on): an allocating list, an iterator cache,
/// and a clone of the cache taken after its first write.
/// @noRd
#[miniextendr(noexport)]
pub fn gc_stress_altrep_list_writes() -> SEXP {
    use miniextendr_api::altrep_data::IterListData;
    use miniextendr_api::altrep_traits::{AltList, Altrep};

    unsafe {
        // Each element of this list is a new vector on every read, so its
        // first write allocates all of them while it fills data2.
        let sequence = OwnedProtect::new(crate::integer_sequence_list(6));
        <crate::IntegerSequenceListData as AltList>::set_elt(
            sequence.get(),
            2,
            vec![99_i32].into_sexp(),
        );
        sequence.get().set_vector_elt(4, "four".into_sexp());

        let source = (0..8).map(gc_list_element as fn(i32) -> SEXP);
        let cache = OwnedProtect::new(
            GcRootedIteratorList(IterListData::from_exact_iter(source)).into_sexp(),
        );
        <GcRootedIteratorList as AltList>::set_elt(cache.get(), 1, "written".into_sexp());
        let copy = OwnedProtect::new(<GcRootedIteratorList as Altrep>::duplicate(
            cache.get(),
            true,
        ));
        copy.get().set_vector_elt(0, vec![-1_i32].into_sexp());

        let out = OwnedProtect::new(SEXP::alloc_list(3));
        out.get().set_vector_elt(0, sequence.get());
        out.get().set_vector_elt(1, cache.get());
        out.get().set_vector_elt(2, copy.get());
        out.get()
    }
}

// endregion

// region: rooted borrows of transient ALTREP elements (#1427)

/// An ALTREP list whose `Elt` builds a fresh vector on every call and keeps none.
#[derive(miniextendr_api::AltrepList)]
#[altrep(manual, class = "GcTransientBorrowList")]
struct GcTransientBorrowList;

impl miniextendr_api::altrep_data::AltrepLen for GcTransientBorrowList {
    fn altrep_len(&self) -> usize {
        8
    }
}

impl miniextendr_api::altrep_data::AltListData for GcTransientBorrowList {
    fn elt(&self, index: usize) -> SEXP {
        let index = i32::try_from(index).unwrap();
        vec![index; 3].into_sexp()
    }
}

/// Prepare a map of Either values whose ALTREP list never caches its
/// children. The second pass and the conversion must reuse each rooted child.
#[cfg(feature = "either")]
#[miniextendr(noexport)]
pub fn gc_stress_either_map() {
    use miniextendr_api::{ProtectScope, TryFromSexp};
    unsafe {
        let scope = ProtectScope::new();
        let list = scope.protect(GcTransientBorrowList.into_sexp());
        let extra = scope.protect(2_i32.into_sexp());
        let result = scope.protect(super::either_borrow_tests::C_miniextendr_either_borrow_map(
            SEXP::nil(),
            list.get(),
            extra.get(),
        ));
        // Each of the eight rows initially contains its index three times.
        assert_eq!(i32::try_from_sexp(result.get()).unwrap(), 3 * 28 + 8 * 2);
    }
}

/// Retain ALTREP list elements before a later element allocation can collect them.
#[miniextendr(noexport)]
pub fn gc_stress_rooted_list_borrows() {
    use miniextendr_api::{ProtectScope, TryFromRoot, TryFromSexp};
    let scope = unsafe { ProtectScope::new() };
    let root = unsafe { scope.protect(GcTransientBorrowList.into_sexp()) };
    let values: Vec<&[i32]> = Vec::try_from_root(root).unwrap();
    let _allocation = unsafe { OwnedProtect::new(vec![0_i32; 32].into_sexp()) };
    for (index, value) in values.iter().enumerate() {
        assert_eq!(*value, [i32::try_from(index).unwrap(); 3]);
    }

    // Both arguments read the same list. Each Elt returns a new vector,
    // so the retained mutable and shared inputs are disjoint.
    let result = unsafe {
        scope.protect(
            super::alias_fixtures::C_miniextendr_alias_list_mut_list_shared(
                SEXP::nil(),
                root.get(),
                root.get(),
            ),
        )
    };
    // Eight rows of three entries, incrementing only the first argument.
    assert_eq!(
        i32::try_from_sexp(result.get()).unwrap(),
        2 * 3 * 28 + 8 * 3
    );
}

// endregion

// region: uncached ALTSTRING borrows (#2086)

/// Exercise third-party ALTSTRING behavior: each Elt returns a fresh CHARSXP
/// without retaining it in data2 or any other R-traced storage.
#[derive(miniextendr_api::AltrepString)]
#[altrep(manual, no_lowlevel, class = "GcTransientBorrowString")]
pub(crate) struct GcTransientBorrowString;

impl miniextendr_api::altrep_traits::Altrep for GcTransientBorrowString {
    fn length(_: SEXP) -> miniextendr_api::R_xlen_t {
        1
    }
}
impl miniextendr_api::altrep_traits::AltVec for GcTransientBorrowString {}
impl miniextendr_api::altrep_traits::AltString for GcTransientBorrowString {
    fn elt(_: SEXP, _: miniextendr_api::R_xlen_t) -> SEXP {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        SEXP::charsxp(&format!("borrowed-{next:08}-{}", "x".repeat(300)))
    }
}
miniextendr_api::impl_inferbase_string!(GcTransientBorrowString);

/// Retain lazy ALTSTRING elements through scalar and vector borrows and GC.
#[miniextendr(noexport)]
pub fn gc_stress_uncached_string_borrows() {
    use miniextendr_api::{ProtectScope, ProtectedStrVec, StrVec, TryFromRoot};
    use std::borrow::Cow;
    let scope = unsafe { ProtectScope::new() };
    let root = unsafe { scope.protect(GcTransientBorrowString.into_sexp()) };
    assert!(crate::rooted_view_tests::rooted_uncached_strings_check(
        <&str>::try_from_root(root).unwrap(),
        Option::<&str>::try_from_root(root).unwrap(),
        Cow::<str>::try_from_root(root).unwrap(),
        Option::<Cow<str>>::try_from_root(root).unwrap(),
        StrVec::try_from_root(root).unwrap(),
        unsafe { ProtectedStrVec::new(root.get()) },
    ));
}

// endregion

/// Keep the destination rooted while a lazy column allocates its elements.
/// @noRd
#[miniextendr(noexport)]
pub fn gc_stress_dataframe_lazy_columns() {
    use miniextendr_api::{NamedListBuilder, convert::scatter_column};

    let mut columns = NamedListBuilder::new();
    columns.push("items", GcTransientBorrowList);
    let frame = columns.into_data_frame().unwrap();
    let subset = frame.select_rows(&[7, 0, 7]);
    // SAFETY: the live frame and subset root the integer list columns,
    // and all source and destination positions are in bounds.
    unsafe {
        let items = subset.column_raw("items").unwrap();
        for (i, expected) in [(0, 7), (1, 0), (2, 7)] {
            assert_eq!(items.vector_elt(i).as_slice::<i32>(), &[expected; 3]);
        }

        let source = frame.column_raw("items").unwrap();
        let scattered = OwnedProtect::new(scatter_column(source, &[2, 0], 4));
        assert_eq!(scattered.vector_elt(0).as_slice::<i32>(), &[1; 3]);
        assert!(scattered.vector_elt(1).is_nil());
        assert_eq!(scattered.vector_elt(2).as_slice::<i32>(), &[0; 3]);

        let text = OwnedProtect::new(GcTransientBorrowString.into_sexp());
        let strings = OwnedProtect::new(scatter_column(*text, &[1], 2));
        assert_eq!(strings.string_elt(0), SEXP::na_string());
        assert_ne!(strings.string_elt(1), SEXP::na_string());
    }
}

/// Keep struct factor columns alive across later columns and nested subframes.
#[miniextendr(noexport)]
pub fn gc_stress_struct_factor() {
    use crate::dataframe_struct_factor_test::{df_struct_factor, df_struct_factor_roundtrip};
    use miniextendr_api::SexpExt;

    for shape in ["named", "tuple", "nested", "expanded", "tagged", "enum"] {
        let frame = df_struct_factor(shape, false);
        let column = match shape {
            "named" | "tuple" => "stage",
            "enum" => "step_stage",
            _ => "level",
        };
        assert!(frame.column_raw(column).unwrap().is_factor());
        if matches!(shape, "named" | "nested" | "expanded" | "enum") {
            let back = df_struct_factor_roundtrip(frame.as_sexp(), shape).unwrap();
            assert!(back.column_raw(column).unwrap().is_factor());
            assert_eq!(back.nrow(), 3);
        }
    }
}

// region: pending Sidecar values are rooted (#2216)

/// A host whose `Sidecar<SEXP>` holds a fresh list.
#[derive(miniextendr_api::ExternalPtr)]
pub struct SidecarPendingHost {
    #[r_data]
    items: miniextendr_api::externalptr::Sidecar<SEXP>,
    #[r_data]
    tag: miniextendr_api::externalptr::Sidecar<i32>,
}

/// A fresh `list()` of 4 integer vectors, each `rep(tag, 8)`. Rooted only
/// while it is built: the caller gets it unprotected.
fn pending_list(tag: i32) -> SEXP {
    // SAFETY: on R's main thread (a `#[miniextendr]` fn).
    unsafe {
        let scope = miniextendr_api::gc_protect::ProtectScope::new();
        let list = scope.alloc_vecsxp(4).get();
        for i in 0..4 {
            list.set_vector_elt(i, vec![tag; 8].into_sexp());
        }
        list
    }
}

/// Allocates lists of `pending_list`'s shape, holding `-1`: under
/// `gctorture(TRUE)` a collected pending list's nodes are reused by them, so
/// a read of the pending value finds `-1` instead of its tag.
fn churn_pending_shapes() {
    for _ in 0..8 {
        let _garbage = pending_list(-1);
    }
}

/// Panics unless `list` is `pending_list(tag)`'s value.
fn check_pending_list(list: SEXP, tag: i32, path: &str) {
    use miniextendr_api::TryFromSexp;
    assert_eq!(
        list.type_of(),
        SEXPTYPE::VECSXP,
        "{path}: the pending list was collected (the slot holds another object)"
    );
    assert_eq!(list.len(), 4, "{path}: the pending list was collected");
    for i in 0..4 {
        let values = Vec::<i32>::try_from_sexp(list.vector_elt(i))
            .unwrap_or_else(|e| panic!("{path}: the pending list was collected: {e}"));
        assert_eq!(
            values, [tag; 8],
            "{path}: the pending list was collected and its nodes reused"
        );
    }
}

/// Bulk field reads keep the new list alive after its owner goes away.
#[miniextendr(noexport)]
pub fn gc_stress_sidecar_list() {
    use miniextendr_api::externalptr::{ExternalPtr, Sidecar, SidecarReceiver};

    let ptr = ExternalPtr::new(SidecarPendingHost {
        items: Sidecar::new(SEXP::nil()),
        tag: Sidecar::new(41),
    });
    ptr.borrow_mut().items = Sidecar::new(pending_list(42));
    // SAFETY: the owner roots its pointer through the synchronous read.
    let out = unsafe {
        let receiver = SidecarReceiver::<SidecarPendingHost>::resolve(ptr.as_sexp());
        OwnedProtect::new(receiver.get_all(&[0, 1]))
    };
    drop(ptr);
    churn_pending_shapes();
    check_pending_list(out.vector_elt(0), 42, "as.list");
    assert_eq!(out.vector_elt(1).integer_elt(0), 41);
}

/// Builds `SidecarPendingHost`s whose `Sidecar<SEXP>` holds a fresh list,
/// churns the GC, wraps them and reads the list back. Each pending list is
/// reachable only through its `Sidecar` until it sits in a slot:
/// `ExternalPtr::new` allocates the protection list and the pointer before
/// writing it. No arguments — picked up by the fast `gctorture(TRUE)` no-arg
/// sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_sidecar_pending() {
    use miniextendr_api::externalptr::{ExternalPtr, Sidecar};

    for tag in 1..=2 {
        let host = SidecarPendingHost {
            items: Sidecar::new(pending_list(tag)),
            tag: Sidecar::new(tag),
        };
        churn_pending_shapes();
        let ptr = ExternalPtr::new(host);
        churn_pending_shapes();
        check_pending_list(SidecarPendingHost::items(&ptr), tag, "construction");
        assert_eq!(SidecarPendingHost::tag(&ptr), tag);
    }
}

// endregion

// region: explicit borrowed conversions (#2110)

/// Drive `#[miniextendr(coerce)]` parameters through their generated C entry
/// points: shared references rooted for the call (across a collection in
/// `converted_refs_strings`), a mutable one updated in place, and the alias
/// check refusing one vector passed as both.
#[miniextendr(noexport)]
pub fn gc_stress_converted_references() {
    use crate::converted_reference_tests::{
        C_miniextendr_converted_refs_alias_pair, C_miniextendr_converted_refs_describe,
        C_miniextendr_converted_refs_strings,
    };
    use miniextendr_api::ProtectScope;

    unsafe {
        let scope = ProtectScope::new();
        let values = scope.protect(vec![2_i32, 3, 5].into_sexp()).get();
        let label = scope.protect("sum".into_sexp()).get();
        let described = scope
            .protect(C_miniextendr_converted_refs_describe(
                SEXP::nil(),
                values,
                label,
            ))
            .get();
        assert_eq!(described.string_elt_str(0), Some("sum:10"));

        let strings = scope
            .protect(C_miniextendr_converted_refs_strings(
                SEXP::nil(),
                label,
                label,
                label,
            ))
            .get();
        assert_eq!(strings.string_elt_str(0), Some("sum:sum:sum"));

        let write = scope.protect(vec![1_i32, 1, 1].into_sexp()).get();
        let total = scope
            .protect(C_miniextendr_converted_refs_alias_pair(
                SEXP::nil(),
                values,
                write,
            ))
            .get();
        assert_eq!(total.integer_elt(0), 16);
        assert_eq!(write.integer_elt(0), 2);

        let refused = scope
            .protect(C_miniextendr_converted_refs_alias_pair(
                SEXP::nil(),
                values,
                values,
            ))
            .get();
        assert!(
            refused
                .vector_elt(0)
                .string_elt_str(0)
                .unwrap()
                .contains("aliasing")
        );
        assert_eq!(values.integer_elt(0), 2);
    }
}

// endregion

// region: a serde type's saved value (#2186)

/// `x` serialized and read back. Each value is rooted before the next call
/// allocates.
#[cfg(feature = "serde")]
fn reload_value(x: SEXP) -> OwnedProtect {
    use miniextendr_api::expression::RCall;
    // SAFETY: on R's main thread.
    unsafe {
        let bytes = OwnedProtect::new(
            RCall::new("serialize")
                .arg(x)
                .arg(SEXP::nil())
                .eval_base()
                .expect("serialize"),
        );
        let back = RCall::new("unserialize")
            .arg(bytes.get())
            .eval_base()
            .expect("unserialize");
        // The protect stack is LIFO: release `bytes` before protecting the
        // result (unprotecting allocates nothing).
        drop(bytes);
        OwnedProtect::new(back)
    }
}

/// Registered snapshot from a blanket impl (#2243). Save it again before
/// the first access, then save an attached and mutated value.
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_registered_snapshot() {
    use miniextendr_api::TryFromSexp;
    use miniextendr_api::externalptr::ExternalPtr;

    let ptr = crate::registered_snapshot_tests::registered_floats();
    let back = reload_value(ptr.as_sexp());
    drop(ptr);
    let back = reload_value(back.get());
    let attached = ExternalPtr::<Vec<f64>>::try_from_sexp(back.get()).expect("attached");
    assert_eq!(*attached.borrow(), [2.5, 3.5]);
    attached.borrow_mut().push(4.5);
    let again = reload_value(back.get());
    let again = ExternalPtr::<Vec<f64>>::try_from_sexp(again.get()).expect("saved again");
    assert_eq!(*again.borrow(), [2.5, 3.5, 4.5]);
}

/// Saves `SavedR6` values with a sidecar value and reads them back: the
/// carrier encodes the value during `serialize()`, decodes it into a holder
/// during `unserialize()` (with the skipped `Sidecar`'s pending default),
/// and the first access lays out a new protection list and attaches the
/// value. Saves the attached value again, and a value read back but not yet
/// attached; then refuses a `SavedPositive` whose save does not decode,
/// building the refusal and its parent. No arguments — picked up by the fast
/// `gctorture(TRUE)` no-arg sweep (#430).
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_saved_value() {
    use crate::saved_value_tests::{SavedPositive, SavedR6};
    use miniextendr_api::TryFromSexp;
    use miniextendr_api::condition::{RConditionData, catch_condition};
    use miniextendr_api::externalptr::ExternalPtr;

    for n in 1..=2 {
        let mut ptr = ExternalPtr::new(SavedR6::new(n));
        SavedR6::set_tags(&mut ptr, vec![format!("tag{n}"); 4]);
        let back = reload_value(ptr.as_sexp());
        drop(ptr);
        churn_pending_shapes();
        // Saved again before any access: the carrier writes what it read.
        let back = reload_value(back.get());
        let attached = ExternalPtr::<SavedR6>::try_from_sexp(back.get()).expect("attached");
        churn_pending_shapes();
        assert_eq!(attached.borrow().n, n);
        assert_eq!(SavedR6::tags(&attached), vec![format!("tag{n}"); 4]);
        attached.borrow_mut().n += 10;
        let again = reload_value(back.get());
        let again = ExternalPtr::<SavedR6>::try_from_sexp(again.get()).expect("attached");
        assert_eq!(again.borrow().n, n + 10);
        assert_eq!(SavedR6::tags(&again), vec![format!("tag{n}"); 4]);
    }

    // The consumer gets a live trait owner only after a successful decode.
    // Repeated access must reuse that allocation, or repeat the refusal.
    for n in [2, -1] {
        // SAFETY: each owner stays rooted while mx_get can allocate.
        unsafe {
            let ptr = OwnedProtect::new(crate::saved_value_tests::erased_positive(n));
            let back = reload_value(ptr.get());
            let back = reload_value(back.get());
            let first = miniextendr_api::trait_abi::ccall::mx_get(back.get());
            assert_eq!(first.is_null(), n < 0);
            assert_eq!(miniextendr_api::trait_abi::ccall::mx_get(back.get()), first);
            let again = reload_value(back.get());
            assert_eq!(
                miniextendr_api::trait_abi::ccall::mx_get(again.get()).is_null(),
                n < 0
            );
        }
    }

    let refused = reload_value(ExternalPtr::new(SavedPositive::new(-1)).as_sexp());
    churn_pending_shapes();
    let refusal =
        catch_condition(|| ExternalPtr::<SavedPositive>::try_from_sexp(refused.get()).is_ok())
            .expect_err("a save that does not decode is refused");
    assert!(
        refusal
            .class()
            .iter()
            .any(|c| c == "miniextendr_restored_no_value"),
        "{refusal:?}"
    );

    // A native R error raised by the decoder stays reachable until first use.
    let hook = crate::saved_value_tests::saved_decode_hook(SEXP::symbol("stop"));
    let back = reload_value(hook.as_sexp());
    drop(hook);
    churn_pending_shapes();
    let refusal = catch_condition(|| {
        ExternalPtr::<crate::saved_value_tests::SavedDecodeHook>::try_from_sexp(back.get()).is_ok()
    })
    .expect_err("an R error while decoding is kept for first use");
    assert!(
        refusal
            .class()
            .iter()
            .any(|c| c == "miniextendr_restored_no_value")
    );
}

/// Saves a `SavedShapes` and a `SavedFloats` and reads them back: the exact
/// encoding builds its R list in one pass, each part set into its parent as
/// soon as it is made, and the decoder walks it (#2256). Saves the value
/// again before and after it is attached. No arguments — picked up by the
/// fast `gctorture(TRUE)` no-arg sweep (#430).
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_saved_shapes() {
    use crate::saved_value_tests::{SavedFloats, SavedShapes};
    use miniextendr_api::TryFromSexp;
    use miniextendr_api::externalptr::ExternalPtr;

    let back = reload_value(ExternalPtr::new(SavedShapes::new()).as_sexp());
    churn_pending_shapes();
    // Saved again before any access: the carrier writes what it read.
    let back = reload_value(back.get());
    let shapes = ExternalPtr::<SavedShapes>::try_from_sexp(back.get()).expect("attached");
    churn_pending_shapes();
    assert_eq!(shapes.borrow().mismatches(), Vec::<String>::new());
    let again = reload_value(back.get());
    let again = ExternalPtr::<SavedShapes>::try_from_sexp(again.get()).expect("attached");
    assert_eq!(again.borrow().mismatches(), Vec::<String>::new());

    let floats = reload_value(ExternalPtr::new(SavedFloats::new(1000)).as_sexp());
    churn_pending_shapes();
    let floats = ExternalPtr::<SavedFloats>::try_from_sexp(floats.get()).expect("attached");
    assert!(floats.borrow().holds(1000));
}

/// Saves a `SavedHolder`, whose value holds a data frame and a `SavedEnv`
/// through `serde::RObject`, and reads it back: the exact encoding writes
/// each object into the save, and the decoder buffers the ones inside an
/// internally tagged enum by token (#2256). Saves the value again before and
/// after it is attached. No arguments — picked up by the fast
/// `gctorture(TRUE)` no-arg sweep (#430).
#[cfg(feature = "serde")]
#[miniextendr(noexport)]
pub fn gc_stress_saved_robject() {
    use crate::saved_value_tests::{SavedEnv, SavedHolder};
    use miniextendr_api::TryFromSexp;
    use miniextendr_api::expression::RCall;
    use miniextendr_api::externalptr::ExternalPtr;
    use miniextendr_api::serde::RObject;

    // SAFETY: on R's main thread; rooted before anything allocates.
    let frame = RObject::new(
        unsafe {
            RCall::new("data.frame")
                .named_value("x", vec![1i32, 2, 3])
                .eval_base()
        }
        .expect("data.frame"),
    );
    let inner = ExternalPtr::new(SavedEnv::new(7, "inner".to_owned()));
    let holder = ExternalPtr::new(SavedHolder::new(frame.as_sexp(), inner.as_sexp()));
    drop(inner);
    let back = reload_value(holder.as_sexp());
    drop(holder);
    churn_pending_shapes();
    // Saved again before any access: the carrier writes what it read.
    let back = reload_value(back.get());
    // `SavedHolder` holds `RObject`s, so it is `!Send` and not a
    // `TryFromSexp` `ExternalPtr`; `wrap_sexp` attaches the value too.
    // SAFETY: on R's main thread; `back` roots the pointer.
    let holder = unsafe { ExternalPtr::<SavedHolder>::wrap_sexp(back.get()) }.expect("attached");
    churn_pending_shapes();
    let check = |holder: &SavedHolder| {
        // A data frame of one column, in each place the value holds it.
        for data in [holder.data(), holder.step_object(0), holder.source_object()] {
            assert_eq!(data.type_of(), SEXPTYPE::VECSXP);
            assert_eq!(data.len(), 1);
        }
        // One `SavedEnv`: the save shares an external pointer.
        assert_eq!(holder.step_object(1), holder.inner());
        assert!(holder.step_object(2).is_nil());
        let inner = ExternalPtr::<SavedEnv>::try_from_sexp(holder.inner()).expect("attached");
        assert_eq!(inner.borrow().value(), 7);
    };
    check(&holder.borrow());
    drop(holder);
    let again = reload_value(back.get());
    // SAFETY: as above.
    let again = unsafe { ExternalPtr::<SavedHolder>::wrap_sexp(again.get()) }.expect("attached");
    churn_pending_shapes();
    check(&again.borrow());
}

// endregion

/// `RArray::new` under GC pressure: the payload stays rooted while `set_dims`
/// allocates the `dim` vector and while `init` runs, and the elements `init`
/// leaves alone are `NA`.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_rarray_new() -> SEXP {
    let matrix = unsafe {
        miniextendr_api::RMatrix::<f64>::new([4, 3], |slice| {
            for (i, v) in slice.iter_mut().take(8).enumerate() {
                *v = f64::from(u32::try_from(i).expect("index fits u32"));
            }
        })
    };
    matrix.into_sexp()
}

/// A caught R error raised as R's own object (`Err(REvalError)`) under GC
/// pressure: the `Err` arm builds the tagged value, then copies R's condition
/// without the `tryCatch()` frame's call (`Rf_shallow_duplicate` allocates)
/// while it holds the tagged list. A `stop("gc")` at the top of the source
/// gets that call. Returns the condition the tagged value carries: a
/// `simpleError` with message `gc` and a `NULL` call.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_reval_error_object() -> SEXP {
    use miniextendr_api::condition::into_r_err_parts;
    use miniextendr_api::error_value::result_err_condition_value;
    use miniextendr_api::expression::r_eval_str_global;

    // SAFETY: R's main thread, inside this call's boundary; `e` roots R's
    // condition until the tagged value holds its copy.
    unsafe {
        let e = r_eval_str_global(r#"stop("gc")"#).expect_err("stop() raises");
        let value = OwnedProtect::new(result_err_condition_value(into_r_err_parts(&e), None));
        let cond = value.get().vector_elt(0);
        assert!(
            cond.inherits_class(c"simpleError"),
            "the tagged value carries R's condition"
        );
        assert!(
            cond != e.condition(),
            "a copy without the tryCatch() frame's call"
        );
        cond
    }
}

/// Build and read the private call-name marker on a method's missing return.
#[miniextendr(noexport)]
pub fn gc_stress_method_none() -> bool {
    // SAFETY: this wrapper is on R's main thread. Root the returned condition
    // while interning the attribute name.
    let value = unsafe {
        OwnedProtect::new(miniextendr_api::error_value::method_none_condition_value(
            "missing",
            SEXP::nil(),
        ))
    };
    value
        .get()
        .get_attr(SEXP::symbol(".mx_method_none"))
        .logical_elt(0)
        == 1
}

/// Build the tagged value of an error whose cause (a condition Rust built,
/// with its own call) has the condition R raised as its cause, and read it
/// back as a trait-ABI View does. Returns R's condition as the nested tagged
/// value holds it.
///
/// Every cause's tagged value is built before the value that holds it and
/// protected until then; the read-back keeps R's object while the next one
/// allocates.
///
/// No arguments — picked up by the fast `gctorture(TRUE)` no-arg sweep (#430).
#[miniextendr(noexport)]
pub fn gc_stress_condition_parent() -> SEXP {
    use miniextendr_api::condition::{ConditionCall, ConditionParent, RCondition};
    use miniextendr_api::error_value::rust_condition_value;
    use miniextendr_api::expression::r_eval_str_global;
    use miniextendr_api::{RCallPart, RCallValue};

    // SAFETY: R's main thread, inside the call's boundary.
    let r_cause = unsafe {
        r_eval_str_global("stop(errorCondition('gc cause', class = 'mx_gc_cause', row = 3L))")
    }
    .expect_err("stop() raises");
    let cause = RCondition {
        message: "gc rust cause".into(),
        class: vec!["mx_gc_rust_cause".into()],
        call: RCallValue::new("gc_call")
            .arg(RCallPart::symbol("x"))
            .into(),
        ..Default::default()
    }
    .with_parent(r_cause);
    let cond = RCondition {
        message: "gc top".into(),
        ..Default::default()
    }
    .with_parent(cause);
    // SAFETY: R's main thread, inside this call's boundary.
    unsafe {
        let value = OwnedProtect::new(rust_condition_value(cond, None));
        let back = RCondition::from_tagged_sexp(value.get()).expect("a tagged value");
        let Some(ConditionParent::Rust(cause)) = back.parent else {
            panic!("expected the Rust cause, got {:?}", back.parent);
        };
        assert!(
            matches!(cause.call, ConditionCall::Given(_)),
            "{:?}",
            cause.call
        );
        let Some(ConditionParent::R(object)) = cause.parent else {
            panic!("expected R's condition, got {:?}", cause.parent);
        };
        assert_eq!(object.classes(), ["mx_gc_cause", "error", "condition"]);
        assert_eq!(object.message(), "gc cause");
        // Each cause is the only data field of the value that holds it.
        let rust_cause = value.get().vector_elt(4).vector_elt(0);
        rust_cause.vector_elt(4).vector_elt(0).vector_elt(0)
    }
}

/// Keep a supplied condition and its cached message through a trait View.
#[miniextendr(noexport)]
pub fn gc_stress_supplied_parent() {
    use miniextendr_api::condition::{ConditionParent, RCondition, RConditionObject};
    use miniextendr_api::error_value::rust_condition_value;
    use miniextendr_api::expression::r_eval_str_global;

    // SAFETY: R's main thread, inside this call's boundary. The constructor
    // roots the fresh input immediately. Only the clone survives to tagging.
    unsafe {
        let object = r_eval_str_global("errorCondition('original', token = new.env())").unwrap();
        let cause = RConditionObject::from_sexp_with_message(object, "cached").unwrap();
        let cond = RCondition::default().with_parent(cause.clone());
        drop(cause);
        let value = OwnedProtect::new(rust_condition_value(cond, None));
        let tagged_parent = value.get().vector_elt(4).vector_elt(0);
        assert_eq!(tagged_parent.vector_elt(0), object);
        let back = RCondition::from_tagged_sexp(value.get()).expect("tagged value");
        let Some(ConditionParent::R(parent)) = back.parent else {
            panic!("expected an R parent");
        };
        assert_eq!(parent.message(), "cached");
        assert_eq!(parent.classes(), ["error", "condition"]);
    }
}

/// Keep the original R error through a trait View and the next tagged value.
#[miniextendr(noexport)]
pub fn gc_stress_trait_r_condition() -> SEXP {
    use miniextendr_api::condition::catch_condition;
    use miniextendr_api::error_value::rust_condition_value;
    use miniextendr_api::expression::r_eval_str_global;

    // SAFETY: R's main thread inside a guarded call. Protect the function
    // through the View call, then the rebuilt tag through the element read.
    unsafe {
        let f = OwnedProtect::new(
            r_eval_str_global(
                "function() stop(errorCondition('gc trait', class = 'mx_gc_trait', row = 3L))",
            )
            .expect("function expression"),
        );
        let condition =
            catch_condition(|| crate::trait_r_condition_tests::trait_view_calls_r(f.get(), false))
                .expect_err("the trait method's return conversion failed");
        let value = OwnedProtect::new(rust_condition_value(condition, None));
        value.get().vector_elt(0)
    }
}

/// Materialise a failed row's tagged condition and its parent with their own calls.
#[miniextendr(noexport)]
pub fn gc_stress_batched_condition_call() {
    use miniextendr_api::condition::into_r_err_parts;
    use miniextendr_api::{OwnedProtect, RCallValue, SexpExt};
    let error =
        crate::given_call_condition_tests::given_call_batched(RCallValue::new("element"), 1)
            .expect_err("the second field refuses");
    // SAFETY: this fixture runs in R's main-thread .Call frame.
    unsafe {
        let tagged = OwnedProtect::new(miniextendr_api::error_value::result_err_condition_value(
            into_r_err_parts(&error),
            None,
        ));
        let element = tagged
            .get()
            .vector_elt(4)
            .vector_elt(0)
            .vector_elt(0)
            .vector_elt(1);
        assert!(element.vector_elt(3).is_language());
        assert!(
            element
                .vector_elt(4)
                .vector_elt(0)
                .vector_elt(3)
                .is_language()
        );
    }
}

// region: progress bar connection roots (#2049)

/// Return a live bar to R and borrow it again across allocations.
#[cfg(feature = "connections")]
#[miniextendr(noexport)]
pub fn gc_stress_progress_roots() -> Result<(), String> {
    use miniextendr_api::connection::RNullConnection;
    use miniextendr_api::expression::RCall;
    use miniextendr_api::txt_progress_bar::RTxtProgressBar;
    use miniextendr_api::{Preserved, TryFromSexp};

    let con = RNullConnection::new();
    let bar = RTxtProgressBar::builder(0.0, 1.0).file(con.sexp()).build();
    let returned = Preserved::new(bar);
    let borrowed = RTxtProgressBar::try_from_sexp(returned.as_sexp()).map_err(|e| e.to_string())?;
    borrowed.set(1.0)?;
    borrowed.close()?;
    // The returned bar belongs to R. Close it before its output connection.
    unsafe { RCall::new("close").arg(returned.as_sexp()).eval_base() }
        .map(|_| ())
        .map_err(|e| e.to_string())
}

// endregion

/// Drop the original handle before collecting and accessing both projections.
#[miniextendr(noexport)]
pub fn gc_stress_owner_projection() -> SEXP {
    use crate::owner_projection_tests::{projection_book, projection_chapter, projection_scores};
    let book = projection_book();
    let chapter = projection_chapter(book.same_object());
    let scores = unsafe { OwnedProtect::new(projection_scores(book).into_sexp()) };
    unsafe { miniextendr_api::sys::R_gc() };
    assert_eq!(
        crate::owner_projection_tests::projection_name(&chapter),
        "old"
    );
    scores.get()
}

/// Keep two mapped layers alive only through the outer ALTREP. Re-enter R
/// while the inner reader borrows the source owner, then materialize a copy.
#[miniextendr(noexport)]
pub fn gc_stress_rvector_map() {
    use miniextendr_api::{RNativeType, RObject, RString, RVector, TryFromSexp};
    let factor = RObject::try_from_sexp(
        miniextendr_api::r_str!(
            "structure(c(2L, NA_integer_), levels=as.character(41:44), class='factor')"
        )
        .unwrap(),
    )
    .unwrap();
    let labels = factor.parse_integer().unwrap();
    drop(factor);
    unsafe { miniextendr_api::sys::R_gc() };
    assert_eq!(labels.try_copy(..).unwrap(), [Some(42), None]);

    // Neither provider retains the child. Collect inside the closure, after
    // both the source handle and the element callback are gone.
    let numbers = RVector::<RObject>::try_from_sexp(GcTransientBorrowList.into_sexp())
        .unwrap()
        .try_map(|child| {
            unsafe { miniextendr_api::sys::R_gc() };
            child.vector::<i32>()?.get(2)
        });
    let labels = RVector::<RString>::try_from_sexp(GcTransientBorrowString.into_sexp())
        .unwrap()
        .map(|s| {
            unsafe { miniextendr_api::sys::R_gc() };
            s.starts_with("borrowed-")
        });
    assert_eq!(numbers.get(7).unwrap(), 7);
    assert!(labels.get(0).unwrap());

    let input = (0..4).collect::<RVector<_>>();
    let projected = {
        let names = unsafe { OwnedProtect::new(vec!["a", "b", "c", "d"].into_sexp()) };
        input.as_sexp().set_names(names.get());
        let odds = input.project(|i| i.rev().step_by(2)).unwrap();
        odds.project(|i| i.rev()).unwrap()
    };
    let doubles = input.map(|v| {
        unsafe { miniextendr_api::sys::R_gc() };
        f64::from(v) * 2.0
    });
    let result = doubles.map(|v| v + 1.0);
    drop(input);
    drop(doubles);
    unsafe { miniextendr_api::sys::R_gc() };
    assert_eq!(Vec::try_from(&projected).unwrap(), [1, 3]);
    let names = projected.as_sexp().get_names();
    assert!(names.is_altrep());
    assert_eq!(names.string_elt(1), SEXP::charsxp("d"));
    assert_eq!(result.get(3).unwrap(), 7.0);
    assert_eq!(result.try_copy(1..3).unwrap(), [3.0, 5.0]);
    unsafe {
        let values = f64::dataptr_mut(result.as_sexp());
        *values = 11.0;
        miniextendr_api::sys::R_gc();
    }
    assert_eq!(Vec::try_from(&result).unwrap(), [11.0, 3.0, 5.0, 7.0]);
}

/// Force collections from both inputs and the combining closure, including
/// after the original handles and the first result have gone away.
#[miniextendr(noexport)]
pub fn gc_stress_rvector_zip() {
    use miniextendr_api::{RMatrix, RNativeType};
    let x = RMatrix::from_fn([2, 2], |[i, _]| i32::try_from(i).unwrap()).unwrap();
    let y = RMatrix::from_fn([2, 2], |[_, j]| if j == 0 { 0.5 } else { 1.5 }).unwrap();
    let sum = x
        .map(|v| {
            unsafe { miniextendr_api::sys::R_gc() };
            v
        })
        .zip_map(
            &y.map(|v| {
                unsafe { miniextendr_api::sys::R_gc() };
                v
            }),
            |a, b| {
                unsafe { miniextendr_api::sys::R_gc() };
                f64::from(a) + b
            },
        )
        .unwrap();
    let joined = sum.values().chain(&y.values().map(|v| v + 1.0)).unwrap();
    let result = sum.map(|v| 2.0 * v);
    drop((x, y, sum));
    unsafe { miniextendr_api::sys::R_gc() };
    assert_eq!(joined.try_copy(3..5).unwrap(), [2.5, 1.5]);
    assert_eq!(result.get([1, 1]).unwrap(), 5.0);
    assert_eq!(
        Vec::try_from(result.values()).unwrap(),
        [1.0, 3.0, 3.0, 5.0]
    );
    unsafe {
        *f64::dataptr_mut(result.as_sexp()) = 13.0;
        miniextendr_api::sys::R_gc();
    }
    assert_eq!(result.get([0, 0]).unwrap(), 13.0);
}

/// The selected list child must survive independent of the parent and of
/// the first clone of the vector handle, including during ALTREP reads.
#[miniextendr(noexport)]
pub fn gc_stress_rvector() {
    use miniextendr_api::{Altrep, RObject, RVector, TryFromSexp};
    // Nested construction allocates while the outer result is only partly
    // initialized. Neither vector is backed by a Rust staging buffer.
    let generated = RVector::from_results((0usize..8).map(|i| {
        let inner = RVector::try_from_iter(std::iter::once(i32::try_from(i).unwrap()))?;
        unsafe { miniextendr_api::sys::R_gc() };
        inner.get(0)
    }))
    .unwrap();
    assert_eq!(Vec::try_from(&generated).unwrap(), [0, 1, 2, 3, 4, 5, 6, 7]);

    let raw = miniextendr_api::list!(vec![31_i32, 32]).into_sexp();
    let parent = RVector::<RObject>::try_from_sexp(raw).unwrap();
    let child = parent.get(0).unwrap().vector::<i32>().unwrap();
    let last = child.clone();
    drop(child);
    drop(parent);
    unsafe { miniextendr_api::sys::R_gc() };
    assert_eq!(Vec::try_from(&last).unwrap(), [31, 32]);

    // Forward a rooted input through a lazy map. Neither the original call
    // nor the map keeps the selected child alive after the last read.
    let selected = {
        let map = std::collections::BTreeMap::from([(String::from("child"), last)]);
        let parent = RVector::<RObject>::try_from_sexp(Altrep(map).into_sexp()).unwrap();
        unsafe { miniextendr_api::sys::R_gc() };
        parent.get(0).unwrap()
    };
    unsafe { miniextendr_api::sys::R_gc() };
    assert_eq!(
        Vec::try_from(selected.vector::<i32>().unwrap()).unwrap(),
        [31, 32]
    );

    // A provider that keeps none of the elements it hands out.
    let lazy = RVector::<RObject>::try_from_sexp(GcTransientBorrowList.into_sexp()).unwrap();
    let children = Vec::try_from(&lazy).unwrap();
    drop(lazy);
    for (index, child) in children.iter().enumerate() {
        let child = child.vector::<i32>().unwrap();
        assert_eq!(
            Vec::try_from(&child).unwrap(),
            [i32::try_from(index).unwrap(); 3]
        );
    }
    let text = RVector::<Option<String>>::try_from_sexp(GcTransientBorrowString.into_sexp());
    let text = Vec::try_from(text.unwrap()).unwrap();
    assert!(text[0].as_deref().unwrap().starts_with("borrowed-"));

    // The handle is the only root of a fresh provider across its reads.
    let values = vec![1.5_f64; 600];
    let original = values.as_ptr();
    let vector = RVector::<f64>::try_from_sexp(Altrep(values).into_sexp()).unwrap();
    vector
        .try_with_slice(|s| {
            unsafe { miniextendr_api::sys::R_gc() };
            assert_eq!(s.as_ptr(), original);
            assert_eq!(s, [1.5; 600]);
        })
        .unwrap();
    vector.as_sexp().set_real_elt(0, 2.5);
    vector
        .try_with_slice(|s| {
            unsafe { miniextendr_api::sys::R_gc() };
            assert_ne!(s.as_ptr(), original);
            assert_eq!(s[0], 2.5);
        })
        .unwrap();
    let vector =
        RVector::<Option<f64>>::try_from_sexp(Altrep(vec![1.5_f64; 600]).into_sexp()).unwrap();
    assert_eq!(vector.try_copy(300..302).unwrap(), [Some(1.5); 2]);
}

/// Read, edit, copy and drop lazy collections with a collection between the
/// steps: the children R has read stay alive through the list, and a child
/// stays alive without it.
#[miniextendr(noexport)]
pub fn gc_stress_altrep_collections() -> SEXP {
    use crate::altrep_collection_tests::{
        Suit, altrep_large_list, altrep_named_counts, altrep_prices, altrep_suits,
    };

    let collect = || unsafe { miniextendr_api::sys::R_gc() };
    let names = ["pear", "fig"].map(String::from).to_vec();
    unsafe {
        // The last page has one slot; reading it must not force the middle page.
        {
            let pages = OwnedProtect::new(altrep_large_list(1025).into_sexp_altrep());
            assert!(pages.get().is_altrep());
            let last = pages.get().vector_elt(1024);
            collect();
            pages.get().set_vector_elt(0, last);
            collect();
            assert_eq!(pages.get().vector_elt(0), last);
            assert_eq!(pages.get().vector_elt(1024), last);
        }
        let list = OwnedProtect::new(altrep_large_list(12).into_sexp_altrep());
        assert!(list.get().is_altrep());
        collect();
        let first = list.get().vector_elt(0);
        collect();
        assert_eq!(list.get().vector_elt(0), first);
        assert!(list.get().vector_elt(9).is_nil());
        let edited = OwnedProtect::new(names.clone().into_sexp());
        list.get().set_vector_elt(1, edited.get());
        collect();
        let copy = OwnedProtect::new(miniextendr_api::sys::Rf_duplicate(list.get()));

        // The child outlives the only list that has it.
        let child = {
            let list = OwnedProtect::new(altrep_large_list(3).into_sexp_altrep());
            assert!(list.get().is_altrep());
            list.get().vector_elt(2)
        };
        let child = OwnedProtect::new(child);
        collect();

        let counts = OwnedProtect::new(altrep_named_counts(3).into_sexp_altrep());
        assert!(counts.get().is_altrep());
        let prices = OwnedProtect::new(altrep_prices(names, vec![1.5, 2.5]).into_sexp());
        let suits = altrep_suits(vec![Suit::Spades, Suit::Clubs]).into_sexp();
        let suits = OwnedProtect::new(suits);
        collect();
        miniextendr_api::List::from_raw_values(vec![
            list.get(),
            copy.get(),
            child.get(),
            counts.get(),
            prices.get(),
            suits.get(),
        ])
        .into_sexp()
    }
}

/// Keep a lazy column after releasing the frame and every other column.
#[miniextendr(noexport)]
pub fn gc_stress_altrep_row_frame() -> SEXP {
    let labels = crate::altrep_collection_tests::altrep_row_frame(false)
        .column::<miniextendr_api::RVector<Option<String>>>("label")
        .unwrap()
        .unwrap();
    unsafe { miniextendr_api::sys::R_gc() };
    assert_eq!(labels.get(0).unwrap().as_deref(), Some("first"));
    labels.into_sexp()
}

/// Retain a factor after the derived frame and its other columns disappear.
/// @noRd
#[miniextendr(noexport)]
pub fn gc_stress_lazy_readings() -> SEXP {
    let (quality, snapshot) = {
        use miniextendr_api::IntoLazy;
        let frame = crate::lazy_tests::test_lazy_readings(2)
            .into_lazy()
            .unwrap();
        let values = frame
            .column::<miniextendr_api::RVector<f64>>("pair_1")
            .unwrap()
            .unwrap();
        let snapshot = values.try_copy_to_r(..).unwrap();
        (
            miniextendr_api::Preserved::new(frame.column_raw("quality").unwrap()),
            snapshot,
        )
    };
    unsafe { miniextendr_api::sys::R_gc() };
    assert_eq!(snapshot.get(1).unwrap(), 1.0);
    quality.as_sexp()
}

/// Collect during generation and after the original shaped handle drops.
#[miniextendr(noexport)]
pub fn gc_stress_rarray_generate() -> miniextendr_api::RArray3D<i32> {
    let cube = miniextendr_api::RArray3D::from_fn([2, 3, 2], |[i, j, k]| {
        // SAFETY: this no-arg fixture runs on R's main thread.
        unsafe { miniextendr_api::sys::R_gc() };
        i32::try_from(i + 10 * j + 100 * k).unwrap()
    })
    .unwrap();
    let values = cube.values().clone();
    drop(cube);
    unsafe { miniextendr_api::sys::R_gc() };
    values.array().unwrap()
}

/// R traces both nullable sources and the widened intermediate through GC.
#[miniextendr(noexport)]
pub fn gc_stress_nullable_map() {
    use miniextendr_api::RVector;
    let x = [1, 2, 3].into_iter().collect::<RVector<_>>();
    let widened = x.map(|v| (v != 2).then_some(i32::MIN));
    let mask = x.map(|v| (v != 3).then_some(true));
    let result = mask
        .zip_map(&widened, |m, n| {
            unsafe { miniextendr_api::sys::R_gc() };
            m.and(n)
        })
        .unwrap();
    drop((x, widened, mask));
    unsafe { miniextendr_api::sys::R_gc() };
    assert_eq!(result.get(0).unwrap(), Some(i32::MIN));
    assert_eq!(
        Vec::try_from(&result).unwrap(),
        [Some(i32::MIN), None, None]
    );
}

/// Filter once, then read selected columns after dropping the original frame.
/// @noRd
#[miniextendr(noexport)]
pub fn gc_stress_row_selection() {
    use miniextendr_api::{NamedListBuilder, RObject, RVector};
    let mut columns = NamedListBuilder::new();
    columns.push("id", (0..8).collect::<Vec<i32>>());
    columns.push(
        "label",
        miniextendr_api::Altrep((0..8).map(|i| format!("row{i}")).collect::<Vec<_>>()),
    );
    columns.push("items", GcTransientBorrowList);
    let frame = columns.into_data_frame().unwrap();
    let selected = frame.filter_rows("id", |v: &i32| v % 2 == 1).unwrap();
    drop(frame);
    let ids: RVector<i32> = selected.column("id").unwrap().unwrap();
    let labels: RVector<String> = selected.column("label").unwrap().unwrap();
    let items: RVector<RObject> = selected.column("items").unwrap().unwrap();
    drop(selected);
    unsafe { miniextendr_api::sys::R_gc() };
    assert_eq!(Vec::try_from(&ids).unwrap(), [1, 3, 5, 7]);
    assert_eq!(
        Vec::try_from(&labels).unwrap(),
        ["row1", "row3", "row5", "row7"]
    );
    assert_eq!(
        Vec::try_from(items.get(2).unwrap().vector::<i32>().unwrap()).unwrap(),
        [5; 3]
    );
}

/// The package threshold applies to the actual return type under Option.
#[miniextendr(noexport)]
pub fn gc_stress_native_return() -> Option<Vec<i32>> {
    Some((0..32_768).collect())
}

/// The scratch Vec, Box and final output all span R allocations.
///
/// The Rust version is checked inside the function, not on it. webR links the
/// wasm build against a registry written by the native build, whose compiler
/// can be newer, so an exported function has to exist under both.
#[miniextendr(noexport)]
pub fn gc_stress_r_workspace() -> Result<miniextendr_api::RVector<i32>, miniextendr_api::SexpError>
{
    use miniextendr_api::{RVector, SexpError};

    #[rustversion::since(1.100)]
    fn fill() -> Result<RVector<i32>, SexpError> {
        miniextendr_api::RAllocator::scope(1024, |a| {
            let mut v = Vec::new_in(a);
            for i in 1..=64 {
                v.push(i);
            }
            let bias = Box::new_in(3, a);
            RVector::from_push(v.len(), |out| {
                for i in v {
                    out.push(i + *bias);
                    let _guard = unsafe { OwnedProtect::new(i.into_sexp()) };
                }
            })
        })?
    }

    #[rustversion::before(1.100)]
    fn fill() -> Result<RVector<i32>, SexpError> {
        let mut value = 3;
        RVector::try_from_iter((0usize..64).map(|_| {
            value += 1;
            value
        }))
    }

    fill()
}

/// Same input and arithmetic as stem_scale; build the result with pushes
/// (from its index before Rust 1.100, see `gc_stress_r_workspace`).
#[miniextendr(noexport)]
pub fn workspace_scale(
    values: Vec<f64>,
    factor: f64,
) -> Result<miniextendr_api::RVector<f64>, miniextendr_api::SexpError> {
    use miniextendr_api::{RVector, SexpError};

    #[rustversion::since(1.100)]
    fn scale(values: Vec<f64>, factor: f64) -> Result<RVector<f64>, SexpError> {
        RVector::from_push(values.len(), |out| {
            for value in values {
                out.push(value * factor);
            }
        })
    }

    #[rustversion::before(1.100)]
    fn scale(values: Vec<f64>, factor: f64) -> Result<RVector<f64>, SexpError> {
        RVector::try_from_iter(values.into_iter().map(|value| value * factor))
    }

    scale(values, factor)
}

/// Each iterator step can allocate and collect, even during a direct fill.
#[miniextendr(noexport)]
pub fn gc_stress_rvector_collect()
-> Result<miniextendr_api::RVector<i32>, miniextendr_api::SexpError> {
    use miniextendr_api::RVector;
    let x = RVector::from_results((0..16).map(|i| {
        let slot: RVector<_> = std::iter::once(i).collect();
        unsafe { miniextendr_api::sys::R_gc() };
        slot.get(0)
    }))?;
    RVector::from_results(x.iter().filter(|v| !matches!(v, Ok(i) if i % 2 != 0)))
}

/// Same input and arithmetic as stem_scale; collect the mapped iterator.
#[miniextendr(noexport)]
pub fn collect_scale(
    values: Vec<f64>,
    factor: f64,
) -> Result<miniextendr_api::RVector<f64>, miniextendr_api::SexpError> {
    miniextendr_api::RVector::try_from_iter(values.into_iter().map(|value| value * factor))
}

/// Detach the payload before scaling; R aliases retain the original value.
#[miniextendr(noexport)]
pub fn detached_scale(
    mut values: miniextendr_api::RVector<f64>,
    factor: f64,
) -> Result<miniextendr_api::RVector<f64>, miniextendr_api::SexpError> {
    for value in values.make_mut()?.iter_mut() {
        *value *= factor;
    }
    Ok(values)
}

/// The same boxed input as box_slice_option_f64_roundtrip, writing directly to R.
#[miniextendr(noexport)]
pub fn collect_optional_doubles(x: Box<[Option<f64>]>) -> miniextendr_api::RVector<Option<f64>> {
    x.into_vec().into_iter().collect()
}

/// Keep character and list children alive while the collector grows.
#[miniextendr(noexport)]
pub fn gc_stress_rvector_children()
-> Result<miniextendr_api::RVector<miniextendr_api::RObject>, miniextendr_api::SexpError> {
    use crate::factor_tests::Color;
    use miniextendr_api::{RObject, RVector, TryFromSexp};
    let strings: RVector<_> = (0..20)
        .filter(|i| i % 2 == 0)
        .map(|i| {
            unsafe { miniextendr_api::sys::R_gc() };
            (i != 8).then(|| format!("é{i}"))
        })
        .collect();
    let factor: RVector<_> = [Some(Color::Green), None, Some(Color::Red)]
        .into_iter()
        .collect();
    let ints: RVector<_> = [None, Some(i32::MIN), Some(3)].into_iter().collect();
    let flags: RVector<_> = [Some(false), None, Some(true)].into_iter().collect();
    RVector::from_results(
        [
            strings.as_sexp(),
            factor.as_sexp(),
            ints.as_sexp(),
            flags.as_sexp(),
        ]
        .into_iter()
        .map(|x| {
            unsafe { miniextendr_api::sys::R_gc() };
            RObject::try_from_sexp(x)
        }),
    )
}

/// Keep both sets of list children reachable through allocating text edits.
#[miniextendr(noexport)]
pub fn gc_stress_rvector_update()
-> Result<miniextendr_api::RVector<miniextendr_api::RObject>, miniextendr_api::SexpError> {
    use miniextendr_api::{RObject, RVector, TryFromSexp};
    let mut list = RVector::from_results((0usize..4).map(|i| {
        let text = RVector::try_from_iter([Some(format!("é{i}")), None])?;
        RObject::try_from_sexp(text.as_sexp())
    }))?;
    list.try_update(|child| {
        let mut text = child.vector::<Option<String>>()?;
        text.update(|value| {
            unsafe { miniextendr_api::sys::R_gc() };
            value.map(|s| s.to_uppercase())
        })?;
        RObject::try_from_sexp(text.as_sexp())
    })?;
    Ok(list)
}

/// Retain character elements after dropping their source, then collect them in reverse.
#[miniextendr(noexport)]
pub fn gc_stress_rstring()
-> Result<miniextendr_api::RVector<miniextendr_api::RString>, miniextendr_api::SexpError> {
    use miniextendr_api::{RString, RVector};
    let source = RVector::from_results((0usize..32).map(|i| RString::new(format!("é{i}"))))?;
    let strings = Vec::try_from(&source)?;
    drop(source);
    unsafe { miniextendr_api::sys::R_gc() };
    RVector::try_from_iter(strings.into_iter().rev())
}

/// Nested list and text scans must survive R allocation and GC in the visitor.
#[miniextendr(noexport)]
pub fn gc_stress_scoped_reads() -> Result<usize, miniextendr_api::SexpError> {
    use miniextendr_api::{RObject, RString, RVector, TryFromSexp};
    let list = RVector::from_results((0usize..3).map(|i| {
        let names = RVector::try_from_iter([Some(format!("hé{i}")), None])?;
        RObject::try_from_sexp(names.as_sexp())
    }))?;
    let mut count = 0;
    list.try_for_each(|child| {
        unsafe { miniextendr_api::sys::R_gc() };
        let names = RVector::<Option<RString>>::try_from_sexp(child.get())?;
        names.try_for_each(|s| {
            unsafe { miniextendr_api::sys::R_gc() };
            count += usize::from(s.is_some_and(|s| s.starts_with("hé")));
            Ok(())
        })
    })?;
    Ok(count)
}

/// Keep the current list child and text live through reentrant GC during edits.
#[miniextendr(noexport)]
pub fn gc_stress_scoped_edits()
-> Result<miniextendr_api::RVector<miniextendr_api::RObject>, miniextendr_api::SexpError> {
    use miniextendr_api::{RObject, RVector, TryFromSexp};
    let mut list = RVector::from_results((0usize..4).map(|i| {
        let text = RVector::try_from_iter([Some(format!(" é{i} ")), None])?;
        RObject::try_from_sexp(text.as_sexp())
    }))?;
    let mut keep = false;
    list.try_update_with(|child| {
        unsafe { miniextendr_api::sys::R_gc() };
        keep = !keep;
        if keep {
            return Ok(None);
        }
        let mut text = RVector::<Option<String>>::try_from_sexp(child.get())?;
        text.try_update_with(|s| {
            unsafe { miniextendr_api::sys::R_gc() };
            Ok(s.map(|s| s.trim().into()))
        })?;
        RObject::try_from_sexp(text.as_sexp()).map(Some)
    })?;
    Ok(list)
}

/// The iterator survives GC inside next(), then only a fused consumer roots it.
#[miniextendr(noexport)]
pub fn gc_stress_rvector_lazy() {
    use miniextendr_api::RVector;
    struct Positions;
    impl miniextendr_api::IndexedSource for Positions {
        type Item = i32;
        fn len(&self) -> usize {
            4
        }
        fn get(&self, i: usize) -> i32 {
            unsafe { miniextendr_api::sys::R_gc() };
            i32::try_from(i).unwrap()
        }
    }
    let indexed = RVector::indexed(Positions).unwrap().map(|v| v + 1);
    unsafe { miniextendr_api::sys::R_gc() };
    assert_eq!(indexed.get(3).unwrap(), 4);
    assert_eq!(indexed.try_copy(0..3).unwrap(), [1, 2, 3]);
    let x = RVector::lazy((1..5).inspect(|_| unsafe { miniextendr_api::sys::R_gc() })).unwrap();
    let y = x.map(|i| i * 2);
    assert_eq!(x.get(1).unwrap(), 2);
    drop(x);
    unsafe { miniextendr_api::sys::R_gc() };
    assert_eq!(y.try_copy(1..4).unwrap(), [4, 6, 8]);
}

/// Grow the caches under collection, and retain old children only through R.
#[miniextendr(noexport)]
pub fn gc_stress_rvector_lazy_children() {
    use miniextendr_api::{RObject, RVector, TryFromSexp};
    struct Rows;
    impl miniextendr_api::IndexedSource for Rows {
        type Item = RObject;
        fn len(&self) -> usize {
            20
        }
        fn get(&self, i: usize) -> RObject {
            unsafe { miniextendr_api::sys::R_gc() };
            RObject::try_from_sexp(i32::try_from(i).unwrap().into_sexp()).unwrap()
        }
    }
    let rows = RVector::indexed(Rows).unwrap();
    let first = rows.get(19).unwrap().as_sexp();
    for i in 0..10 {
        assert_eq!(
            rows.get(i)
                .unwrap()
                .vector::<i32>()
                .unwrap()
                .get(0)
                .unwrap(),
            i32::try_from(i).unwrap()
        );
    }
    unsafe { miniextendr_api::sys::R_gc() };
    let last = rows.get(19).unwrap();
    assert_eq!(last.as_sexp(), first);
    drop(rows);
    unsafe { miniextendr_api::sys::R_gc() };
    assert_eq!(last.vector::<i32>().unwrap().get(0).unwrap(), 19);
    let strings = RVector::lazy((0..20).map(|i| format!("label{i}"))).unwrap();
    let objects = RVector::try_lazy((0..20).map(|i| {
        unsafe { miniextendr_api::sys::R_gc() };
        RObject::try_from_sexp(i.into_sexp())
    }))
    .unwrap();
    for i in [0, 8, 18, 1] {
        assert_eq!(strings.get(i).unwrap(), format!("label{i}"));
        let child = objects.get(i).unwrap();
        assert_eq!(
            child.vector::<i32>().unwrap().get(0).unwrap(),
            i32::try_from(i).unwrap()
        );
    }
}

#[miniextendr(noexport)]
pub fn gc_stress_rvector_coercion()
-> Result<miniextendr_api::RVector<Option<i32>>, miniextendr_api::SexpError> {
    use miniextendr_api::{RVector, from_r::TryFromSexpCoerced};
    let x: RVector<_> = [Some(f64::from(i32::MIN)), None, Some(11.0)]
        .into_iter()
        .collect();
    let narrowed = RVector::<Option<i32>>::try_from_sexp_coerced(x.as_sexp())?;
    drop(x);
    unsafe { miniextendr_api::sys::R_gc() };
    Ok(narrowed)
}
