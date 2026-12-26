//! Eager and ALTREP collection returns must agree on order, names and type.
#![expect(clippy::linkedlist, reason = "every standard collection is under test")]

use crate::r_test_utils;
use miniextendr_api::expression::{RCall, r_eval_str};
use miniextendr_api::{
    Altrep, IntoR, IntoRAltrep, List, MatchArg, NamedVector, OwnedProtect, RFactor, RObject,
    RVector, SEXP, SexpExt, TryFromSexp, sys,
};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, HashSet, LinkedList, VecDeque};
use std::rc::Rc;

/// The names are lazy, and no key has become an R string.
unsafe fn assert_names_unread(x: SEXP) {
    let names = x.get_names();
    assert!(names.is_altrep());
    assert!(unsafe { names.altrep_data2_raw() }.is_nil());
}

/// Evaluate R code that sees `x`; it checks itself with `stopifnot()`.
unsafe fn check_in_r(x: SEXP, code: &str) {
    unsafe {
        let env = OwnedProtect::new(RCall::new("new.env").eval_base().unwrap());
        sys::Rf_defineVar(sys::Rf_install(c"x".as_ptr()), x, env.get());
        r_eval_str(code, env.get()).unwrap();
    }
}

fn compare<X: IntoR + IntoRAltrep + Clone>(values: X, named: bool) {
    unsafe {
        let eager = OwnedProtect::new(values.clone().into_sexp());
        let x = OwnedProtect::new(values.into_sexp_altrep());
        assert!(x.get().is_altrep());
        if named {
            assert_names_unread(x.get());
        }
        let env = OwnedProtect::new(RCall::new("new.env").eval_base().unwrap());
        sys::Rf_defineVar(sys::Rf_install(c"x".as_ptr()), x.get(), env.get());
        sys::Rf_defineVar(
            sys::Rf_install(c"expected".as_ptr()),
            eager.get(),
            env.get(),
        );
        r_eval_str("stopifnot(identical(x, expected)); alias <- x
            if(length(x)) {
              x[rev(seq_along(x))] <- x
              expected2 <- expected; expected2[rev(seq_along(expected2))] <- expected2
              stopifnot(identical(alias,expected), identical(x,expected2))
              if(!is.null(names(x))) { names(x)[1] <- 'new'; stopifnot(identical(names(alias),names(expected))) }
            }
            gc(); stopifnot(identical(unserialize(serialize(x,NULL)), x))",env.get()).unwrap();
    }
}

#[test]
fn sequences_and_sets_preserve_traversal_order() {
    r_test_utils::with_r_thread(|| {
        compare(BinaryHeap::from([5_i32, 99, -12, 7, 9]), false);
        compare(LinkedList::from([Some(true), None, Some(false)]), false);
        compare(LinkedList::from([true, false, true]), false);
        compare(BTreeSet::from([5_i32, 2, 9]), false);
        compare(HashSet::from([String::from("b"), String::from("a")]), false);
        compare(BTreeSet::from([false, true]), false);
        compare(VecDeque::from([Some(i32::MIN), None, Some(3)]), false);
        compare(HashSet::<i32>::new(), false);
        let mut ring = VecDeque::with_capacity(4);
        ring.extend(["a", "b", "c", "d"].map(String::from));
        ring.rotate_left(2);
        assert!(!ring.as_slices().1.is_empty());
        compare(ring, false);
    });
}

#[test]
fn lazy_names_and_values_keep_the_same_order() {
    r_test_utils::with_r_thread(|| {
        let map = BTreeMap::from([
            ("gamma".to_string(), 1_i32),
            ("alpha".to_string(), 3),
            ("beta".to_string(), 2),
        ]);
        compare(NamedVector(map.clone()), true);
        compare(map, true);
        let map: HashMap<_, _> = (0..35).map(|i| (format!("key-{i}"), i + 1)).collect();
        compare(NamedVector(map.clone()), true);
        compare(map, true);
        compare(BTreeMap::<String, String>::new(), true);
        compare(NamedVector(HashMap::<String, i32>::new()), true);
    });
}

#[test]
fn rooted_inputs_stay_lazy_in_maps_and_survive_parent_collection() {
    r_test_utils::with_r_thread(|| unsafe {
        let selected = {
            let source = Altrep(VecDeque::from([Some(i32::MIN), None, Some(3)])).into_sexp();
            let input = RVector::<Option<i32>>::try_from_sexp(source).unwrap();
            let map = BTreeMap::from([("numbers".to_owned(), input)]);
            let list = OwnedProtect::new(Altrep(map).into_sexp());
            sys::R_gc();
            assert!(list.get().altrep_data2_raw().is_nil());
            assert_names_unread(list.get());
            let parent = RVector::<RObject>::try_from_sexp(list.get()).unwrap();
            let child = parent.get(0).unwrap();
            assert_eq!(child.clone().into_sexp(), source);
            let selected = child.vector::<Option<i32>>().unwrap();
            assert_eq!(selected.get(0).unwrap(), Some(i32::MIN));
            // Replacing a child must not invalidate an earlier selection.
            list.get().set_vector_elt(0, SEXP::nil());
            assert!(parent.get(0).unwrap().is_null());
            selected
        };
        sys::R_gc();
        assert_eq!(
            Vec::try_from(&selected).unwrap(),
            [Some(i32::MIN), None, Some(3)]
        );
    });
}

#[test]
fn a_rooted_list_round_trip_preserves_r_edits_and_lazy_names() {
    r_test_utils::with_r_thread(|| unsafe {
        let child = RObject::try_from_sexp(Altrep(vec![1_i32, 2]).into_sexp()).unwrap();
        let null = RObject::try_from_sexp(SEXP::nil()).unwrap();
        let map = BTreeMap::from([("a".to_owned(), child), ("b".to_owned(), null)]);
        let list = OwnedProtect::new(Altrep(map).into_sexp());
        sys::R_gc();
        assert!(list.get().altrep_data2_raw().is_nil());
        let parent = RVector::<RObject>::try_from_sexp(list.get()).unwrap();
        assert!(parent.get(1).unwrap().is_null());
        assert_names_unread(list.get());
        let child = parent.get(0).unwrap().vector::<i32>().unwrap();
        list.get().vector_elt(0).set_integer_elt(1, 42);
        assert_eq!(child.get(1).unwrap(), 42);
        check_in_r(
            parent.into_sexp(),
            "stopifnot(identical(x, list(a = c(1L,42L), b = NULL)))
            alias <- x; x[[1]][1] <- 99L; names(x)[2] <- 'changed'
            gc(); stopifnot(identical(alias, list(a = c(1L,42L), b = NULL)),
                identical(unserialize(serialize(x, NULL)), list(a = c(99L,42L), changed = NULL)))",
        );
    });
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, RFactor)]
enum Grade {
    High,
    Low,
}
#[derive(MatchArg)]
enum Choice {
    Left,
    Right,
}

#[test]
fn enum_storage_does_not_need_clone() {
    r_test_utils::with_r_thread(|| unsafe {
        let x =
            OwnedProtect::new(Altrep(VecDeque::from([Choice::Right, Choice::Left])).into_sexp());
        assert!(x.get().is_altrep());
        assert_eq!(
            Vec::<String>::try_from_sexp(x.get()).unwrap(),
            ["Right", "Left"]
        );
        let y = OwnedProtect::new(Altrep(BTreeSet::from([Grade::Low, Grade::High])).into_sexp());
        assert_eq!(
            Vec::<Grade>::try_from_sexp(y.get()).unwrap(),
            [Grade::High, Grade::Low]
        );
    });
}

#[test]
fn custom_hashers_need_no_bound() {
    type Hasher = std::hash::BuildHasherDefault<std::hash::DefaultHasher>;
    r_test_utils::with_r_thread(|| {
        let set: HashSet<i32, Hasher> = (0..80).collect();
        compare(set, false);
        let map: HashMap<String, Vec<f64>, Hasher> = (0..80)
            .map(|i| (format!("key-{i}"), vec![f64::from(i); 3]))
            .collect();
        compare(map, true);
        let map: HashMap<String, i32, Hasher> = (0..80).map(|i| (format!("key-{i}"), i)).collect();
        compare(NamedVector(map), true);
    });
}

#[cfg(feature = "indexmap")]
#[test]
fn index_map_keeps_insertion_order() {
    use miniextendr_api::indexmap_impl::IndexMap;
    r_test_utils::with_r_thread(|| unsafe {
        let map: IndexMap<_, _> = ["w", "a", "m"]
            .map(String::from)
            .into_iter()
            .zip(1..)
            .collect();
        compare::<IndexMap<String, i32>>(map.clone(), true);
        compare(NamedVector(map.clone()), true);
        let x = OwnedProtect::new(Altrep(map).into_sexp());
        check_in_r(
            x.get(),
            "stopifnot(identical(x, list(w = 1L, a = 2L, m = 3L)))",
        );
    });
}

#[test]
fn nested_and_empty_children_match_the_eager_list() {
    r_test_utils::with_r_thread(|| {
        let inner = BTreeMap::from([("k".to_string(), vec!["v".to_string()])]);
        compare(
            BTreeMap::from([
                ("full".to_string(), Some(inner)),
                ("none".to_string(), None),
            ]),
            true,
        );
        compare(
            BTreeMap::from([("pair".to_string(), (1_i32, "two".to_string()))]),
            true,
        );
    });
}

/// Counts its conversions; owns its data.
struct Counted(i32, Rc<Cell<usize>>);
impl IntoR for Counted {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = true;
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        self.1.set(self.1.get() + 1);
        Ok(match self.0 {
            // R's NULL is a value, not "not converted yet".
            0 => SEXP::nil(),
            i => vec![i, i].into_sexp(),
        })
    }
}

fn counted(n: i32) -> (BTreeMap<String, Counted>, Rc<Cell<usize>>) {
    let conversions = Rc::new(Cell::new(0));
    let map = (0..n)
        .map(|i| (format!("key-{i:03}"), Counted(i, conversions.clone())))
        .collect();
    (map, conversions)
}

#[test]
fn a_child_converts_once_when_r_reads_it() {
    r_test_utils::with_r_thread(|| unsafe {
        let (map, conversions) = counted(100);
        let x = OwnedProtect::new(Altrep(map).into_sexp());
        assert_eq!(x.get().len(), 100);
        assert_eq!(conversions.get(), 0);
        assert_names_unread(x.get());

        let first = x.get().vector_elt(99);
        assert_eq!(conversions.get(), 1);
        sys::R_gc();
        assert_eq!(x.get().vector_elt(99), first);
        assert_eq!(Vec::<i32>::try_from_sexp(first).unwrap(), [99, 99]);

        for _ in 0..2 {
            assert!(x.get().vector_elt(0).is_nil());
            assert_eq!(conversions.get(), 2);
        }
        assert_names_unread(x.get());

        // R asks for the list's own pointer only to read all of it.
        let children = sys::DATAPTR_RO(x.get()).cast::<SEXP>();
        assert_eq!(conversions.get(), 100);
        assert_eq!(*children.add(99), first);
    });
}

#[test]
fn an_edit_converts_no_other_child_and_drops_the_old_value() {
    r_test_utils::with_r_thread(|| unsafe {
        let (map, conversions) = counted(8);
        assert_eq!(Rc::strong_count(&conversions), 9);
        let x = OwnedProtect::new(Altrep(map).into_sexp());
        let edited = OwnedProtect::new("edited".into_sexp());
        x.get().set_vector_elt(3, edited.get());
        assert_eq!((conversions.get(), Rc::strong_count(&conversions)), (0, 8));
        sys::R_gc();
        assert_eq!(x.get().vector_elt(3), edited.get());
        assert_eq!(
            Vec::<i32>::try_from_sexp(x.get().vector_elt(4)).unwrap(),
            [4, 4]
        );
        assert_eq!(conversions.get(), 1);
    });
}

#[test]
fn a_child_outlives_its_list_and_unread_values_drop_with_it() {
    r_test_utils::with_r_thread(|| unsafe {
        let (map, conversions) = counted(8);
        let child = {
            let x = OwnedProtect::new(Altrep(map).into_sexp());
            x.get().vector_elt(5)
        };
        let child = OwnedProtect::new(child);
        sys::R_gc();
        assert_eq!(Vec::<i32>::try_from_sexp(child.get()).unwrap(), [5, 5]);
        assert_eq!((conversions.get(), Rc::strong_count(&conversions)), (1, 1));
    });
}

const _: () = {
    assert!(!<Vec<List> as IntoR>::OUTLIVES_CALL);
    assert!(!<Option<(i32, SEXP)> as IntoR>::OUTLIVES_CALL);
    assert!(!<&'static [i32] as IntoR>::OUTLIVES_CALL);
    assert!(!<&'static str as IntoR>::OUTLIVES_CALL);
    assert!(<Option<(i32, Vec<String>)> as IntoR>::OUTLIVES_CALL);
};

fn compare_child<V: IntoR + Clone + 'static>(value: V) {
    compare(
        BTreeMap::from([("a".to_string(), value.clone()), ("b".into(), value)]),
        true,
    );
}

#[test]
fn owned_wrappers_convert_when_read() {
    use miniextendr_api::{
        AsCharacter, AsIntegerVec, AsNumeric, FactorOptionVec, FactorVec, NamedVec,
    };
    #[derive(Clone, Copy, RFactor)]
    enum Mode {
        Fast,
        Slow,
    }
    r_test_utils::with_r_thread(|| {
        // A `NamedVector` can hold borrowed names, so it converts at once.
        const _: () =
            assert!(!<NamedVector<BTreeMap<String, Option<i32>>> as IntoR>::OUTLIVES_CALL);
        compare_child(NamedVec::new(
            vec![1.5, 2.5],
            Some(vec!["x".into(), "y".into()]),
        ));
        compare_child(FactorVec(vec![Mode::Slow, Mode::Fast]));
        compare_child(FactorOptionVec(vec![Some(Mode::Fast), None]));
        compare_child(AsCharacter(Some("x".into())));
        compare_child(AsIntegerVec(vec![Some(1), None]));
        compare_child(AsNumeric(Some(0.5)));
    });
}

#[cfg(feature = "ndarray")]
#[test]
fn owned_ndarrays_convert_when_read() {
    use ndarray::{ArcArray1, ArrayView1, arr0, array};
    const _: () = assert!(!<ArrayView1<'static, f64> as IntoR>::OUTLIVES_CALL);
    const _: () = assert!(!<ArrayView1<'static, String> as IntoR>::OUTLIVES_CALL);
    r_test_utils::with_r_thread(|| {
        compare_child(arr0(1_i32));
        compare_child(array![[1.0, 2.0], [3.0, 4.0]]);
        compare_child(array![[1_i32, 2], [3, 4]].into_dyn());
        compare_child(ArcArray1::from(vec![1.0, 2.0]));
        compare_child(array![Some("x".to_string()), None]);
    });
}

#[cfg(feature = "nalgebra")]
#[test]
fn owned_nalgebra_types_convert_when_read() {
    use nalgebra::{DMatrix, DVector, SMatrix};
    r_test_utils::with_r_thread(|| {
        compare_child(DVector::from_vec(vec![1.0, 2.0]));
        compare_child(DMatrix::from_vec(1, 2, vec![1_i32, 2]));
        compare_child(Some(SMatrix::<f64, 2, 1>::new(1.0, 2.0)));
    });
}

#[cfg(all(feature = "serde_json", feature = "toml"))]
#[test]
fn owned_documents_convert_when_read() {
    use miniextendr_api::serde::AsJson;
    const _: () = assert!(!<AsJson<&'static str> as IntoR>::OUTLIVES_CALL);
    r_test_utils::with_r_thread(|| {
        let json = serde_json::json!({"a": [1, null], "b": "x"});
        compare_child(json.clone());
        compare_child(vec![Some(json), None]);
        compare_child(toml::Value::Array(vec![1_i64.into(), 2_i64.into()]));
    });
}

#[cfg(all(
    feature = "bitflags",
    feature = "bitvec",
    feature = "bytes",
    feature = "either",
    feature = "jiff",
    feature = "raw_conversions",
    feature = "tinyvec"
))]
#[test]
fn owned_values_of_the_other_crates_convert_when_read() {
    use either::Either;
    use miniextendr_api::{RBitVec, RFlags, Raw, RawSliceTagged};
    bitflags::bitflags! {
        #[derive(Clone, Copy, Debug, PartialEq)]
        struct Access: i32 { const READ = 1; const WRITE = 2; }
    }
    const _: () = assert!(!<bytes::Bytes as IntoR>::OUTLIVES_CALL);
    const _: () = assert!(!<Either<i32, SEXP> as IntoR>::OUTLIVES_CALL);
    r_test_utils::with_r_thread(|| {
        compare_child(RFlags::new(Access::READ | Access::WRITE));
        compare_child(RBitVec::from_iter([true, false]));
        compare_child(bytes::BytesMut::from(&b"ab"[..]));
        compare_child(Either::<i32, String>::Right("x".into()));
        compare_child(Raw(258_u16));
        compare_child(RawSliceTagged(vec![1_u32, 2]));
        let zoned: jiff::Zoned = "2026-12-25T10:00:00+01:00[Europe/Copenhagen]"
            .parse()
            .unwrap();
        compare_child(vec![Some(zoned), None]);
        compare_child(tinyvec::ArrayVec::<[i32; 4]>::from_iter([1, 2]));
    });
}

#[test]
fn a_failed_conversion_raises_the_eager_condition_on_every_read() {
    use miniextendr_api::condition::RError;
    use miniextendr_api::panic_telemetry::{clear_panic_telemetry_hook, set_panic_telemetry_hook};
    #[derive(Clone)]
    struct Fails(bool);
    impl IntoR for Fails {
        type Error = RError;
        const OUTLIVES_CALL: bool = true;
        fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
            if self.0 {
                return Err(RError::new("no such level").class("pkg_error_level"));
            }
            Ok(7_i32.into_sexp())
        }
    }
    r_test_utils::with_r_thread(|| unsafe {
        let map = BTreeMap::from([
            ("bad".to_string(), Fails(true)),
            ("ok".into(), Fails(false)),
        ]);
        let error = map.clone().try_into_sexp().unwrap_err();
        let expected = OwnedProtect::new(error.to_string().into_sexp());
        let x = OwnedProtect::new(Altrep(map).into_sexp());
        x.get().set_attr(SEXP::symbol("expected"), expected.get());
        let reports = Rc::new(Cell::new(0));
        let seen = reports.clone();
        set_panic_telemetry_hook(move |_| seen.set(seen.get() + 1));
        check_in_r(
            x.get(),
            "read <- function() tryCatch(x[[1]], error = identity)
             first <- read(); gc(); second <- read()
             stopifnot(
               inherits(first, 'pkg_error_level'), inherits(second, 'pkg_error_level'),
               identical(conditionMessage(first), attr(x, 'expected')),
               identical(conditionMessage(second), attr(x, 'expected')),
               identical(first$kind, 'result_err'), identical(second$kind, 'result_err'),
               identical(first$errors[[1]]$key, 'bad'), identical(second$errors[[1]]$key, 'bad'),
               inherits(second$errors[[1]]$condition, 'pkg_error_level'),
               identical(x[[2]], 7L)
             )",
        );
        clear_panic_telemetry_hook();
        assert_eq!(reports.get(), 0);
        // A flat cache with an error is incomplete until the failed child is replaced.
        assert!(sys::DATAPTR_OR_NULL(x.get()).is_null());
        // Unlike R's `[[<-`, the direct setter never reads the old child.
        let replacement = OwnedProtect::new(0_i32.into_sexp());
        x.get().set_vector_elt(0, replacement.get());
        assert!(!sys::DATAPTR_OR_NULL(x.get()).is_null());
        sys::R_gc();
        check_in_r(
            x.get(),
            "stopifnot(identical(x[[1]], 0L), identical(x[[2]], 7L))",
        );
    });
}

#[test]
fn a_conversion_may_read_its_own_list() {
    /// Reads child `1` of the list it is in, found through `list`.
    struct Reads(i32, Rc<Cell<Option<SEXP>>>);
    impl IntoR for Reads {
        type Error = std::convert::Infallible;
        const OUTLIVES_CALL: bool = true;
        fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
            unsafe { sys::R_gc() };
            Ok(match (self.0, self.1.get()) {
                (0, _) => 10_i32.into_sexp(),
                (1, Some(list)) => list.vector_elt(0),
                (_, list) => list.unwrap().vector_elt(2),
            })
        }
    }
    r_test_utils::with_r_thread(|| unsafe {
        let list = Rc::new(Cell::new(None));
        let map: BTreeMap<_, _> = (0..3)
            .map(|i| (i.to_string(), Reads(i, list.clone())))
            .collect();
        let x = OwnedProtect::new(Altrep(map).into_sexp());
        list.set(Some(x.get()));
        check_in_r(
            x.get(),
            "stopifnot(identical(x[[2]], 10L), identical(x[[1]], 10L))
             loop <- function() tryCatch(x[[3]], error = conditionMessage)
             stopifnot(grepl('element 3 of this list is not available', loop()),
                       grepl('element 3 of this list is not available', loop()))",
        );
    });
}

#[derive(Altrep)]
struct SequenceRing(VecDeque<String>);
#[derive(Altrep)]
struct PriorityQueue(BinaryHeap<i32>);
#[derive(Altrep)]
struct BorrowedCow(std::borrow::Cow<'static, [i32]>);
#[derive(Altrep)]
struct TreeGrade(BTreeSet<Grade>);
#[derive(Altrep)]
struct HashLabels(HashSet<String>);
#[derive(Altrep)]
struct ColumnMap(BTreeMap<String, Grade>);
#[derive(miniextendr_api::AltrepReal)]
struct QueueDouble(VecDeque<i32>);
#[derive(miniextendr_api::AltrepReal)]
struct ListDouble(LinkedList<i32>);
#[derive(Altrep)]
struct LazyIndex<T>(LinkedList<T>);
#[derive(miniextendr_api::AltrepString)]
struct TagLabels(BTreeSet<Tag>);
#[derive(miniextendr_api::AltrepLogical)]
#[altrep(field = "flags", class = "NamedFlags")]
struct NamedFlags {
    _order: Vec<i32>,
    flags: BTreeMap<String, Flag>,
}

// The element type comes from the macro's caller, the struct from the macro.
macro_rules! element_from_caller {
    ($element:ty) => {
        #[derive(miniextendr_api::AltrepString)]
        struct MacroSet(BTreeSet<$element>);
        #[derive(miniextendr_api::AltrepString)]
        struct MacroVec(Vec<$element>);
        #[derive(miniextendr_api::AltrepReal)]
        struct MacroCounts(BTreeMap<String, i32>);
    };
}
element_from_caller!(Tag);

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Tag(u8, &'static str);
impl AsRef<str> for Tag {
    fn as_ref(&self) -> &str {
        self.1
    }
}
#[derive(Clone)]
struct Flag(u8);
impl miniextendr_api::Coerce<miniextendr_api::Rboolean> for Flag {
    fn coerce(self) -> miniextendr_api::Rboolean {
        if self.0 > 0 {
            miniextendr_api::Rboolean::TRUE
        } else {
            miniextendr_api::Rboolean::FALSE
        }
    }
}

#[test]
fn family_derives_walk_sets_and_maps() {
    r_test_utils::with_r_thread(|| unsafe {
        let tags = TagLabels(BTreeSet::from([Tag(2, "low"), Tag(1, "high")]));
        let x = OwnedProtect::new(tags.into_sexp());
        check_in_r(x.get(), "stopifnot(identical(x, c('high', 'low')))");
        let set = MacroSet(BTreeSet::from([Tag(2, "low"), Tag(1, "high")]));
        let x = OwnedProtect::new(set.into_sexp());
        check_in_r(x.get(), "stopifnot(identical(x, c('high', 'low')))");
        let x = OwnedProtect::new(MacroVec(vec![Tag(2, "low")]).into_sexp());
        check_in_r(x.get(), "stopifnot(identical(x, 'low'))");
        let counts = MacroCounts(BTreeMap::from([("n".to_string(), 3)]));
        let x = OwnedProtect::new(counts.into_sexp());
        check_in_r(x.get(), "stopifnot(identical(x, c(n = 3)))");

        let flags = NamedFlags {
            _order: vec![2, 1],
            flags: BTreeMap::from([("on".to_string(), Flag(3)), ("off".to_string(), Flag(0))]),
        };
        let x = OwnedProtect::new(flags.into_sexp());
        assert_names_unread(x.get());
        check_in_r(
            x.get(),
            "stopifnot(identical(x, c(off = FALSE, on = TRUE)))
             y <- x; names(y)[2] <- 'new'; y[1] <- NA
             stopifnot(identical(x, c(off = FALSE, on = TRUE)), identical(y, c(off = NA, new = TRUE)),
                       identical(unserialize(serialize(x, NULL)), x))",
        );
        let flags = NamedFlagsRef::try_from_sexp(x.get()).unwrap();
        assert_eq!(flags.borrow()._order, [2, 1]);
    });
}

#[test]
fn derived_fields_keep_the_source_and_preserve_order() {
    r_test_utils::with_r_thread(|| unsafe {
        let source = SequenceRing(VecDeque::from(["abc".to_string(), "xyz".to_string()]));
        let x = OwnedProtect::new(source.into_sexp());
        assert_eq!(
            Vec::<String>::try_from_sexp(x.get()).unwrap(),
            ["abc", "xyz"]
        );
        let heap = BinaryHeap::from([1, 5, 2, 9]);
        let expected = heap.as_slice().to_vec();
        let x = OwnedProtect::new(PriorityQueue(heap).into_sexp());
        assert!(sys::DATAPTR_OR_NULL(x.get()).is_null());
        assert_eq!(Vec::<i32>::try_from_sexp(x.get()).unwrap(), expected);
        x.get().set_integer_elt(0, -3);
        assert_eq!(
            PriorityQueueRef::try_from_sexp(x.get())
                .unwrap()
                .borrow()
                .0
                .as_slice(),
            expected
        );
        let x = OwnedProtect::new(BorrowedCow(std::borrow::Cow::Borrowed(&[7, 9])).into_sexp());
        assert_eq!(x.get().integer_elt(1), 9);
        let x = OwnedProtect::new(TreeGrade(BTreeSet::from([Grade::Low, Grade::High])).into_sexp());
        assert_eq!(
            Vec::<Grade>::try_from_sexp(x.get()).unwrap(),
            [Grade::High, Grade::Low]
        );
        assert_eq!(
            TreeGradeRef::try_from_sexp(x.get())
                .unwrap()
                .borrow()
                .0
                .len(),
            2
        );
        let labels = HashSet::from(["z".to_string(), "alpha".to_string()]);
        let expected: Vec<_> = labels.iter().cloned().collect();
        let x = OwnedProtect::new(HashLabels(labels).into_sexp());
        assert_eq!(Vec::<String>::try_from_sexp(x.get()).unwrap(), expected);
        let x = OwnedProtect::new(
            ColumnMap(BTreeMap::from([
                ("z".into(), Grade::Low),
                ("a".into(), Grade::High),
            ]))
            .into_sexp(),
        );
        assert_names_unread(x.get());
        assert_eq!(
            Vec::<String>::try_from_sexp(x.get().get_names()).unwrap(),
            ["a", "z"]
        );
        assert_eq!(
            Vec::<Grade>::try_from_sexp(x.get()).unwrap(),
            [Grade::High, Grade::Low]
        );
        let x = OwnedProtect::new(QueueDouble(VecDeque::from([7, 13])).into_sexp());
        assert_eq!(x.get().real_elt(1), 13.0);
        let x = OwnedProtect::new(ListDouble(LinkedList::from([5, 12])).into_sexp());
        assert_eq!(x.get().real_elt(1), 12.0);
    });
}

#[test]
fn node_fields_index_once_on_first_access_not_length() {
    use miniextendr_api::altrep_data::{AltrepElement, family};
    struct Counted(i32, Rc<Cell<usize>>);
    // SAFETY: conversion only, no direct data pointer.
    unsafe impl AltrepElement for Counted {
        type Family = family::Integer;
        fn altrep_value(&self) -> i32 {
            self.1.set(self.1.get() + 1);
            self.0
        }
    }
    r_test_utils::with_r_thread(|| unsafe {
        let count = Rc::new(Cell::new(0));
        let x = OwnedProtect::new(
            LazyIndex((0..1000).map(|i| Counted(i, count.clone())).collect()).into_sexp(),
        );
        assert_eq!(x.get().len(), 1000);
        assert_eq!(count.get(), 0);
        assert_eq!(x.get().integer_elt(999), 999);
        assert_eq!(count.get(), 1000);
        sys::R_gc();
        let y = OwnedProtect::new(sys::Rf_duplicate(x.get()));
        assert_eq!(y.get().integer_elt(112), 112);
        y.get().set_integer_elt(112, 0);
        assert_eq!(x.get().integer_elt(112), 112);
        assert_eq!(count.get(), 1000);
    });
}

#[test]
fn a_lazy_vector_waits_in_a_lazy_list() {
    r_test_utils::with_r_thread(|| unsafe {
        let map = BTreeMap::from([("a".to_string(), Altrep(vec![1.5, 2.5]))]);
        let x = OwnedProtect::new(Altrep(map).into_sexp());
        assert!(x.get().is_altrep());
        sys::R_gc();
        let child = x.get().vector_elt(0);
        assert!(child.is_altrep());
        assert_eq!(Vec::<f64>::try_from_sexp(child).unwrap(), [1.5, 2.5]);
    });
}

/// Writes its own slot while the conversion is in flight. Success and
/// failure both have to leave that replacement in the R cache.
struct Edits(Rc<Cell<Option<SEXP>>>, isize, bool);
impl IntoR for Edits {
    type Error = miniextendr_api::condition::RError;
    const OUTLIVES_CALL: bool = true;
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        let Self(list, index, fail) = self;
        let replacement = unsafe {
            OwnedProtect::new(match (fail, index) {
                (false, _) => "edited".into_sexp(),
                (true, 0) => 123_i32.into_sexp(),
                (true, _) => SEXP::nil(),
            })
        };
        list.get().unwrap().set_vector_elt(index, replacement.get());
        if fail {
            Err(Self::Error::new("bad old value").class("pkg_error_old"))
        } else {
            Ok("converted".into_sexp())
        }
    }
}

#[test]
fn an_edit_made_while_a_child_converts_is_kept() {
    r_test_utils::with_r_thread(|| unsafe {
        let list = Rc::new(Cell::new(None));
        let map = BTreeMap::from([("a".to_string(), Edits(list.clone(), 0, false))]);
        let x = OwnedProtect::new(Altrep(map).into_sexp());
        list.set(Some(x.get()));
        let child = x.get().vector_elt(0);
        assert_eq!(String::try_from_sexp(child).unwrap(), "edited");
        assert_eq!(x.get().vector_elt(0), child);
    });
}

#[test]
fn a_conversion_error_cannot_replace_a_reentrant_edit() {
    r_test_utils::with_r_thread(|| unsafe {
        let list = Rc::new(Cell::new(None));
        let x = OwnedProtect::new(
            Altrep(BTreeMap::from([
                ("a".to_owned(), Edits(list.clone(), 0, true)),
                ("b".to_owned(), Edits(list.clone(), 1, true)),
            ]))
            .into_sexp(),
        );
        list.set(Some(x.get()));
        check_in_r(
            x.get(),
            "for(i in 1:2) {
            e <- tryCatch(x[[i]], pkg_error_old = identity)
            stopifnot(identical(e$kind, 'result_err'), identical(e$errors[[1]]$key, names(x)[i]))
            gc()
        }
        stopifnot(identical(x[[1]], 123L), is.null(x[[2]]),
                  identical(unserialize(serialize(x, NULL)), list(a = 123L, b = NULL)))",
        );
    });
}

#[test]
fn sparse_map_children_keep_identity_when_r_requests_a_pointer() {
    r_test_utils::with_r_thread(|| unsafe {
        let (map, conversions) = counted(1537);
        let x = OwnedProtect::new(Altrep(map).into_sexp());
        let last = x.get().vector_elt(1536);
        sys::R_gc();
        let cache = x.get().altrep_data2_raw();
        assert_eq!(cache.len(), 4);
        assert!(cache.vector_elt(0).is_nil());
        assert_eq!(cache.vector_elt(3).len(), 1);
        x.get().set_vector_elt(511, last);
        x.get().set_vector_elt(512, SEXP::nil());
        assert!(x.get().vector_elt(0).is_nil());
        assert!(cache.vector_elt(2).is_nil());
        assert_eq!(conversions.get(), 2);
        sys::R_gc();
        let ptr = sys::DATAPTR_RO(x.get()).cast::<SEXP>();
        sys::R_gc();
        assert_eq!(conversions.get(), 1535);
        assert_eq!(*ptr.add(1536), last);
        assert_eq!(*ptr.add(511), last);
        assert!((*ptr.add(512)).is_nil());
        assert!((*ptr).is_nil());
        x.get().set_vector_elt(1024, last);
        assert_eq!(*ptr.add(1024), last);
        assert_eq!(sys::DATAPTR_RO(x.get()).cast::<SEXP>(), ptr);
        assert_eq!(conversions.get(), 1535);
        assert_names_unread(x.get());
    });
}

#[test]
fn a_non_forcing_list_pointer_requires_every_child_in_one_flat_buffer() {
    r_test_utils::with_r_thread(|| unsafe {
        for size in [1, 512, 513, 1025] {
            let (map, conversions) = counted(size);
            let x = OwnedProtect::new(Altrep(map).into_sexp());
            let n = isize::try_from(size).unwrap();
            assert!(sys::DATAPTR_OR_NULL(x.get()).is_null());
            assert!(x.get().altrep_data2_raw().is_nil());
            for i in 1..n {
                assert_eq!(x.get().vector_elt(i).len(), 2);
                x.get().set_vector_elt(i, SEXP::nil());
                assert!(sys::DATAPTR_OR_NULL(x.get()).is_null());
            }
            // Resolve the final outstanding child with a setter, not a read.
            x.get().set_vector_elt(0, SEXP::nil());
            assert_eq!(conversions.get(), usize::try_from(n - 1).unwrap());
            let before = sys::DATAPTR_OR_NULL(x.get());
            assert_eq!(before.is_null(), n > 512);
            sys::R_gc();
            assert_eq!(x.get().xlength(), n);
            assert!(x.get().vector_elt(n - 1).is_nil());
            let flat = sys::DATAPTR_RO(x.get());
            if !before.is_null() {
                assert_eq!(flat, before);
            }
            assert_eq!(flat, sys::DATAPTR_OR_NULL(x.get()));
            let child = OwnedProtect::new(42_i32.into_sexp());
            x.get().set_vector_elt(0, child.get());
            assert_eq!(*flat.cast::<SEXP>(), child.get());
            assert_eq!(sys::DATAPTR_RO(x.get()), flat);
            assert_eq!(conversions.get(), usize::try_from(n - 1).unwrap());
        }
    });
}

#[test]
fn a_map_pointer_collects_cached_and_new_failures_before_exposing_any_buffer() {
    use miniextendr_api::condition::RError;
    struct Value(usize, Rc<Cell<usize>>);
    impl IntoR for Value {
        type Error = RError;
        const OUTLIVES_CALL: bool = true;
        fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
            self.1.set(self.1.get() + 1);
            match self.0 {
                0..10 | 511 => Err(RError::new("bad level").class("pkg_error_level")),
                512 => Err(RError::new("bad key").class("pkg_error_key")),
                _ => Ok(SEXP::nil()),
            }
        }
    }

    // Let R catch a failed pointer request without jumping over any Rust guards.
    unsafe extern "C-unwind" fn force(x: SEXP) -> SEXP {
        unsafe { sys::DATAPTR_RO(x) };
        SEXP::nil()
    }
    r_test_utils::with_r_thread(|| unsafe {
        let count = Rc::new(Cell::new(0));
        let map = (0..514)
            .map(|i| (format!("k{i:03}"), Value(i, count.clone())))
            .collect::<BTreeMap<_, _>>();
        let x = OwnedProtect::new(Altrep(map).into_sexp());
        let address = OwnedProtect::new(sys::R_MakeExternalPtrFn(
            Some(std::mem::transmute::<
                unsafe extern "C-unwind" fn(SEXP) -> SEXP,
                unsafe extern "C-unwind" fn() -> *mut std::ffi::c_void,
            >(force)),
            sys::Rf_install(c"native symbol".as_ptr()),
            SEXP::nil(),
        ));
        x.get()
            .set_attr(SEXP::symbol("force_address"), address.get());
        check_in_r(
            x.get(),
            "e <- tryCatch(x[[512]], pkg_error_level = identity)
            stopifnot(identical(e$errors[[1]]$key, 'k511'), length(e$errors) == 1L)",
        );
        assert_eq!(count.get(), 1);
        check_in_r(
            x.get(),
            "for (i in 1:2) {
            gc()
            e <- tryCatch(.Call(attr(x, 'force_address'), x), error = identity)
            pos <- c(1:10, 512L, 513L)
            stopifnot(identical(e$kind, 'result_err'), !inherits(e, 'pkg_error_level'),
                identical(vapply(e$errors, `[[`, integer(1), 'index'), pos),
                identical(vapply(e$errors, `[[`, character(1), 'key'), names(x)[pos]),
                inherits(e$errors[[11]]$condition, 'pkg_error_level'),
                inherits(e$errors[[12]]$condition, 'pkg_error_key'), is.null(x[[514]]))
        }",
        );
        assert_eq!(count.get(), 514);
        assert!(sys::DATAPTR_OR_NULL(x.get()).is_null());
        x.get().set_vector_elt(512, SEXP::nil());
        check_in_r(
            x.get(),
            "e <- tryCatch(.Call(attr(x, 'force_address'), x), pkg_error_level = identity)
            stopifnot(length(e$errors) == 11L)",
        );
        for i in (0..10).chain([511]) {
            x.get().set_vector_elt(i, SEXP::nil());
        }
        assert!(!sys::DATAPTR_RO(x.get()).is_null());
        assert_eq!(count.get(), 514);
    });
}
