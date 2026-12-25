//! Compile-time verification that AltrepExtract is implemented for key types.
//!
//! AltrepExtract has a blanket impl for all T: TypedExternal. This test ensures
//! that the blanket impl correctly covers the standard container types that users
//! would store in ALTREP data1 slots.

use miniextendr_api::altrep_data::AltrepExtract;

fn assert_altrep_extract<T: AltrepExtract>() {}

#[test]
fn altrep_extract_implemented_for_vec_types() {
    assert_altrep_extract::<Vec<i32>>();
    assert_altrep_extract::<Vec<f64>>();
    assert_altrep_extract::<Vec<u8>>();
    assert_altrep_extract::<Vec<bool>>();
    assert_altrep_extract::<Vec<String>>();
    assert_altrep_extract::<Vec<Option<String>>>();
    assert_altrep_extract::<Vec<Option<i32>>>();
    assert_altrep_extract::<Vec<Option<f64>>>();
}

#[test]
fn altrep_extract_implemented_for_box_slice_types() {
    assert_altrep_extract::<Box<[i32]>>();
    assert_altrep_extract::<Box<[f64]>>();
    assert_altrep_extract::<Box<[u8]>>();
    assert_altrep_extract::<Box<[bool]>>();
    assert_altrep_extract::<Box<[String]>>();
}

#[test]
fn altrep_extract_implemented_for_array_types() {
    assert_altrep_extract::<[i32; 5]>();
    assert_altrep_extract::<[f64; 10]>();
    assert_altrep_extract::<[u8; 3]>();
    assert_altrep_extract::<[bool; 1]>();
    assert_altrep_extract::<[String; 2]>();
}

#[test]
fn altrep_extract_implemented_for_static_slices() {
    assert_altrep_extract::<&'static [i32]>();
    assert_altrep_extract::<&'static [f64]>();
    assert_altrep_extract::<&'static [u8]>();
    assert_altrep_extract::<&'static [bool]>();
}

#[test]
fn altrep_extract_implemented_for_range_types() {
    assert_altrep_extract::<std::ops::Range<i32>>();
    assert_altrep_extract::<std::ops::Range<i64>>();
    assert_altrep_extract::<std::ops::Range<f64>>();
}

#[test]
fn altrep_extract_implemented_for_primitives() {
    // Scalars also implement TypedExternal, so AltrepExtract works
    assert_altrep_extract::<i32>();
    assert_altrep_extract::<f64>();
    assert_altrep_extract::<u8>();
    assert_altrep_extract::<bool>();
    assert_altrep_extract::<String>();
}

// region: Custom AltrepExtract (non-TypedExternal) — compile-time proof

/// A type that does NOT implement TypedExternal, but manually implements AltrepExtract.
/// This proves the trait is usable for custom storage strategies (e.g., storing data
/// directly in R SEXPs rather than via ExternalPtr).
struct CustomStorageData {
    #[allow(dead_code)]
    values: Vec<i32>,
}

/// Manual AltrepExtract: the type extracts itself from an ALTREP SEXP without ExternalPtr.
/// This is a compile-time test only — runtime testing requires a full ALTREP registration
/// path that bypasses ExternalPtr, which is future work.
impl AltrepExtract for CustomStorageData {
    unsafe fn with_altrep_data<R>(x: miniextendr_api::SEXP, _read: impl FnOnce(&Self) -> R) -> R {
        // In a real implementation, this would extract data from the SEXP directly
        // (e.g., from an INTSXP stored in data1). For compile-time testing, we just
        // prove the trait is implementable.
        let _ = x;
        panic!("compile-time only — not callable without R runtime")
    }

    unsafe fn with_altrep_data_mut<R>(
        x: miniextendr_api::SEXP,
        _edit: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let _ = x;
        panic!("compile-time only — not callable without R runtime")
    }
}

#[test]
fn custom_altrep_extract_compiles() {
    // Proves AltrepExtract is implementable without TypedExternal
    assert_altrep_extract::<CustomStorageData>();
}

// endregion

// region: Reader callbacks borrow their own data1, including across nested R calls
use miniextendr_api::altrep_data::{AltIntegerData, AltListData, AltrepLen, AltrepRead};
use miniextendr_api::externalptr::Sidecar;
use miniextendr_api::{IntoR, OwnedProtect, SEXP, SexpExt, sys};

#[derive(miniextendr_api::AltrepInteger)]
#[altrep(reader = ShiftReader)]
struct Shift {
    offset: i32,
    #[r_data(ref)]
    input: Sidecar<SEXP>,
}

impl AltrepLen for ShiftReader<'_> {
    fn altrep_len(&self) -> usize {
        Shift::input(&self.owner).len()
    }
}

impl AltIntegerData for ShiftReader<'_> {
    fn elt(&self, i: usize) -> i32 {
        let source = Shift::input(&self.owner);
        let value = source.integer_elt(i.try_into().unwrap());
        assert_eq!(Shift::input(&self.owner), source);
        value + self.owner.offset
    }

    fn sum(&self, _: bool) -> Option<i64> {
        Some((0..self.altrep_len()).map(|i| i64::from(self.elt(i))).sum())
    }
}

#[test]
fn reader_pins_the_original_owner_until_return_and_reselects_on_next_call() {
    use miniextendr_api::altrep_traits::AltInteger;
    crate::r_test_utils::with_r_thread(|| unsafe {
        let vector = |offset, input| {
            Shift {
                offset,
                input: Sidecar::new(input),
            }
            .into_sexp()
        };
        let outer = OwnedProtect::new(vector(10, vector(1, vec![1_i32, 2].into_sexp())));
        let x = outer.get();
        sys::R_gc();
        assert_eq!(x.integer_elt(1), 13);
        let mut region = [0; 2];
        assert_eq!(Shift::get_region(x, 0, 2, &mut region), 2);
        assert_eq!(region, [12, 13]);
        assert_eq!(Shift::sum(x, false).integer_elt(0), 25);
        assert!(sys::INTEGER_OR_NULL(x).is_null());
        let replacement = OwnedProtect::new(vector(20, vec![3_i32, 4].into_sexp()));
        Shift::with_reader(x, |reader| {
            x.set_altrep_data1(replacement.get().altrep_data1_raw());
            sys::R_gc();
            assert_eq!(x.integer_elt(0), 23);
            assert_eq!(reader.elt(0), 12);
        });
        assert_eq!(x.integer_elt(1), 24);
        let failed = std::panic::catch_unwind(|| Shift::with_reader(x, |_| panic!("reader")));
        assert!(failed.is_err());
        Shift::with_altrep_data_mut(x, |data| data.offset = 30);
        assert_eq!(x.integer_elt(1), 34);
    });
}

#[derive(miniextendr_api::AltrepList)]
#[altrep(reader = ChildrenReader)]
struct Children {
    #[r_data(ref)]
    list: Sidecar<SEXP>,
}

impl AltrepLen for ChildrenReader<'_> {
    fn altrep_len(&self) -> usize {
        Children::list(&self.owner).len()
    }
}

impl AltListData for ChildrenReader<'_> {
    fn elt(&self, i: usize) -> SEXP {
        Children::list(&self.owner).vector_elt(i.try_into().unwrap())
    }
}

#[test]
fn uncached_list_readers_retain_children_and_respect_the_first_write() {
    use miniextendr_api::altrep_traits::AltList;
    crate::r_test_utils::with_r_thread(|| unsafe {
        let x = OwnedProtect::new({
            let list = OwnedProtect::new(SEXP::alloc_list(2));
            list.get().set_vector_elt(0, vec![5_i32].into_sexp());
            list.get().set_vector_elt(1, vec![9_i32].into_sexp());
            Children {
                list: Sidecar::new(list.get()),
            }
            .into_sexp()
        });
        let x = x.get();
        let child = x.vector_elt(0);
        sys::R_gc();
        assert_eq!(x.vector_elt(0), child);
        assert!(x.altrep_data2_raw().is_nil());
        Children::set_elt(x, 0, SEXP::nil());
        sys::R_gc();
        assert!(x.vector_elt(0).is_nil());
        assert_eq!(x.vector_elt(1).integer_elt(0), 9);
        Children::with_reader(x, |reader| assert_eq!(reader.elt(0), child));
    });
}
// endregion

#[derive(miniextendr_api::AltrepString)]
#[altrep(reader = LabelReader)]
struct Labels {
    names: Vec<String>,
    #[r_data(ref)]
    indices: Sidecar<SEXP>,
}

impl AltrepLen for LabelReader<'_> {
    fn altrep_len(&self) -> usize {
        Labels::indices(&self.owner).len()
    }
}

impl miniextendr_api::altrep_data::AltStringData for LabelReader<'_> {
    fn elt(&self, i: usize) -> Option<&str> {
        let index = Labels::indices(&self.owner).integer_elt(i.try_into().unwrap());
        self.owner
            .names
            .get(usize::try_from(index).ok()?)
            .map(String::as_str)
    }
}

#[test]
fn string_reader_resolves_sidecar_indices_for_sparse_and_bulk_reads() {
    use miniextendr_api::altrep_traits::AltVec;
    crate::r_test_utils::with_r_thread(|| unsafe {
        let mut indices = vec![1_i32; 4096];
        indices[1] = i32::MIN;
        indices[4095] = 0;
        let x = OwnedProtect::new(
            Labels {
                names: vec!["last".into(), "first".into()],
                indices: Sidecar::new(indices.into_sexp()),
            }
            .into_sexp(),
        );
        let first = x.get().string_elt(0);
        assert_eq!(x.get().string_elt_str(0), Some("first"));
        sys::R_gc();
        let ptr = Labels::dataptr(x.get(), false).cast::<SEXP>();
        assert_eq!(*ptr, first);
        assert_eq!(*ptr.add(1), SEXP::na_string());
        assert_eq!(x.get().string_elt_str(4095), Some("last"));
    });
}
