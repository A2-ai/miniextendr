//! The same consumer reads ordinary vectors and lazy sources (#2391).
use crate::r_test_utils;
use miniextendr_api::altrep_traits::{AltInteger, AltVec, Altrep as AltrepLength};
use miniextendr_api::expression::{RCall, r_eval_str, r_eval_str_global};
use miniextendr_api::{
    Altrep, DataFrame, IndexedSource, IntoR, OwnedProtect, R_xlen_t, RLogical, RMatrix,
    RNativeType, RObject, RVector, RVectorElement, Rcomplex, SEXP, SexpError, SexpExt, TryFromSexp,
    sys,
};
use std::fmt::Debug;

#[test]
fn borrowed_readers_check_storage_now_and_values_only_on_demand() {
    r_test_utils::with_r_thread(|| {
        let reads = std::rc::Rc::new(std::cell::Cell::new(0));
        let calls = reads.clone();
        let x = RVector::try_from(0..100_000).unwrap().map(move |n: i32| {
            calls.set(calls.get() + 1);
            match n {
                0 => 0.5,
                1 => f64::from(i32::MIN),
                2 => miniextendr_api::altrep_traits::NA_REAL,
                _ => f64::from(n),
            }
        });
        assert!(RVector::<i32>::try_from(&x).is_err());
        let view = RVector::<Option<i32>>::try_from(&x).unwrap();
        assert_eq!(view.as_sexp(), x.as_sexp());
        assert_eq!(view.len(), x.len());
        assert_eq!(reads.get(), 0);
        drop(x);
        unsafe { sys::R_gc() };
        assert_eq!(view.get(99_999).unwrap(), Some(99_999));
        assert_eq!(reads.get(), 1);
        assert!(view.get(0).is_err());
        assert_eq!(view.try_copy(1..3).unwrap(), [Some(i32::MIN), None]);
        assert!(unsafe { sys::DATAPTR_OR_NULL(view.as_sexp()) }.is_null());
    });
}

#[test]
fn debug_describes_lazy_vectors_without_asking_the_provider() {
    use std::{cell::Cell, ops::Range, rc::Rc};

    // Counts every provider call, the length included.
    struct Counted(Rc<Cell<usize>>);
    impl Counted {
        fn hit(&self) {
            self.0.set(self.0.get() + 1);
        }
    }
    impl IndexedSource for Counted {
        type Item = f64;
        fn len(&self) -> usize {
            self.hit();
            1_000_000
        }
        fn get(&self, _: usize) -> f64 {
            self.hit();
            0.5
        }
        fn region(&self, range: Range<usize>) -> impl Iterator<Item = f64> + '_ {
            self.hit();
            range.map(|_| 0.5)
        }
    }

    // Deliberately not `Debug`.
    #[derive(miniextendr_api::MatchArg)]
    enum Mode {
        Fast,
    }
    #[derive(Debug)]
    struct Columns {
        dose: RVector<f64>,
        mode: RVector<Mode>,
        extra: RObject,
    }

    r_test_utils::with_r_thread(|| {
        let calls = Rc::new(Cell::new(0));
        let dose = RVector::indexed(Counted(calls.clone())).unwrap();
        let columns = Columns {
            extra: dose.clone().into(),
            dose,
            mode: RVector::try_from_sexp(r("c('Fast', 'Fast')").get()).unwrap(),
        };
        let x = columns.dose.as_sexp();
        let y = columns.mode.as_sexp();
        assert_eq!(columns.extra.as_sexp(), x);

        calls.set(0);
        let text = format!("{columns:?}");
        assert_eq!(calls.get(), 0);
        assert!(unsafe { sys::DATAPTR_OR_NULL(x) }.is_null());
        assert_eq!(
            text,
            format!(
                "Columns {{ \
                 dose: RVector {{ type: REALSXP, len: 1000000, altrep: true, sexp: {x:?} }}, \
                 mode: RVector {{ type: STRSXP, len: 2, altrep: false, sexp: {y:?} }}, \
                 extra: RObject {{ type: REALSXP, altrep: true, sexp: {x:?} }} }}"
            )
        );

        // The counter does see a read.
        assert_eq!(columns.dose.get(999_999).unwrap(), 0.5);
        assert!(calls.get() > 0);
        assert!(matches!(columns.mode.get(0).unwrap(), Mode::Fast));
    });
}

#[test]
fn borrowed_array_reader_keeps_dimensions_and_detaches_on_edit() {
    r_test_utils::with_r_thread(|| {
        let x = RMatrix::<i32>::try_from_sexp(
            r("matrix(c(NA_integer_,2:6),2,dimnames=list(c('x','y'),NULL))").get(),
        )
        .unwrap();
        let mut view = RMatrix::<Option<i32>>::try_from(&x).unwrap();
        assert!(RMatrix::<f64>::try_from(&x).is_err());
        assert_eq!(view.as_sexp(), x.as_sexp());
        assert_eq!(view.dims(), [2, 3]);
        assert_eq!(view.get([0, 0]).unwrap(), None);
        view.update(|n| Some(n.unwrap_or(42))).unwrap();
        assert_ne!(view.as_sexp(), x.as_sexp());
        assert_eq!(view.get([0, 0]).unwrap(), Some(42));
        assert_eq!(x.get([0, 0]).unwrap(), i32::MIN);
        let original = view.as_sexp();
        let object = RObject::from(view);
        assert_eq!(object.as_sexp(), original);
        let restored: RMatrix<Option<i32>> = object.vector().unwrap().array().unwrap();
        drop(object);
        unsafe { sys::R_gc() };
        assert_eq!(restored.get([0, 0]).unwrap(), Some(42));
        assert_eq!(
            restored
                .as_sexp()
                .get_dimnames()
                .vector_elt(0)
                .string_elt(1),
            SEXP::charsxp("y")
        );
    });
}

#[test]
fn streaming_owners_keep_scalar_cache_and_direct_bulk_reads() {
    use miniextendr_api::{StreamingIntData, StreamingRealData};
    use std::{cell::RefCell, rc::Rc};
    r_test_utils::with_r_thread(|| {
        let reads = Rc::new(RefCell::new(Vec::new()));
        let calls = reads.clone();
        let stream = StreamingIntData::from_regions(1_000_000, 64, move |start, dst| {
            calls.borrow_mut().push((start, dst.len()));
            for (i, slot) in dst.iter_mut().enumerate() {
                *slot = i32::try_from(start + i).unwrap();
            }
            dst.len()
        });
        let x = RVector::try_from(stream).unwrap();
        assert!(reads.borrow().is_empty());
        assert_eq!(x.get(999_999).unwrap(), 999_999);
        assert_eq!(x.get(999_998).unwrap(), 999_998);
        assert_eq!(*reads.borrow(), [(999_936, 64)]);
        let expected = (7..520).collect::<Vec<i32>>();
        assert_eq!(x.try_copy(7..520).unwrap(), expected);
        assert_eq!(reads.borrow()[1..], [(7, 513)]);
        assert_eq!(x.map(f64::from).get(999_997).unwrap(), 999_997.0);
        assert_eq!(reads.borrow().len(), 2);
        assert!(unsafe { sys::DATAPTR_OR_NULL(x.as_sexp()) }.is_null());
        let fixed = StreamingRealData::new(10, 4, |start, dst| {
            dst[0] = f64::from(u32::try_from(start).unwrap());
            1
        });
        let y = RVector::try_from(fixed).unwrap();
        let nullable = RVector::<Option<f64>>::try_from(&y).unwrap();
        assert_eq!(nullable.get(3).unwrap(), None);
        assert_eq!(
            nullable.try_copy(3..9).unwrap(),
            [None, Some(4.0), None, None, None, Some(8.0)]
        );
        assert!(unsafe { sys::DATAPTR_OR_NULL(y.as_sexp()) }.is_null());
        let oversized = StreamingIntData::new(usize::MAX, 1, |_, _| unreachable!());
        assert!(RVector::try_from(oversized).is_err());
    });
}

#[test]
fn adapted_positions_keep_the_remaining_stride_and_reject_only_visible_overflow() {
    r_test_utils::with_r_thread(|| unsafe {
        let mut positions = (0usize..100).rev().skip(3).step_by(4).take(20);
        assert_eq!(positions.next(), Some(96));
        assert_eq!(positions.next_back(), Some(20));
        let expected = positions.clone().collect::<Vec<_>>();
        let v = RVector::try_from(positions).unwrap();
        assert_eq!(v.get(v.len() - 1).unwrap(), expected[expected.len() - 1]);
        assert_eq!(v.try_copy(2..7).unwrap(), expected[2..7]);
        assert_eq!(Vec::try_from(&v).unwrap(), expected);
        assert!(sys::DATAPTR_OR_NULL(v.as_sexp()).is_null());
        let max = usize::try_from(i32::MAX).unwrap();
        assert!(RVector::try_from((0..max + 2).rev()).is_err());
        assert!(RVector::try_from((0..max + 2).step_by(1)).is_err());
        let v = RVector::try_from((max - 1..max + 2).take(2)).unwrap();
        assert_eq!(Vec::try_from(&v).unwrap(), [max - 1, max]);
        #[cfg(target_pointer_width = "64")]
        {
            let v = RVector::try_from((0..max + 2).rev().skip(1)).unwrap();
            assert_eq!(v.get(0).unwrap(), max);
            assert_eq!(v.get(max).unwrap(), 0);
            assert!(sys::DATAPTR_OR_NULL(v.as_sexp()).is_null());
        }
        assert!(
            RVector::try_from((max..max + 2).skip(2))
                .unwrap()
                .is_empty()
        );
    });
}

#[test]
fn integer_owners_use_remaining_items_even_after_exhaustion() {
    r_test_utils::with_r_thread(|| unsafe {
        macro_rules! check {
            ($($t:ty),+) => {$(
                let mut values: std::ops::RangeInclusive<$t> = 0..=5;
                assert_eq!(values.next(), Some(0));
                assert_eq!(values.next_back(), Some(5));
                let v: RVector<$t> = RVector::try_from(values.clone()).unwrap();
                assert_eq!(Vec::try_from(&v).unwrap(), [1,2,3,4]);
                assert!(sys::DATAPTR_OR_NULL(v.as_sexp()).is_null());
                assert_eq!(values.nth(3), Some(4));
                assert!(RVector::try_from(values).unwrap().is_empty());
                let positions: std::ops::Range<$t> = 0..5;
                let v: RVector<$t> = RVector::try_from(positions).unwrap();
                assert_eq!(Vec::try_from(&v).unwrap(), [0,1,2,3,4]);
            )+};
        }
        check!(i8, i16, i32, i64, isize, u8, u16, u32, u64, usize);
    });
}

#[test]
fn inclusive_range_owners_check_last_value_without_incrementing_in_source_type() {
    r_test_utils::with_r_thread(|| {
        let raw = RVector::try_from(0u8..=u8::MAX).unwrap();
        assert_eq!(raw.as_sexp().type_of(), miniextendr_api::SEXPTYPE::RAWSXP);
        assert_eq!(
            Vec::try_from(&raw).unwrap(),
            (0u8..=u8::MAX).collect::<Vec<_>>()
        );
        let hi = i32::MAX;
        let v = RVector::try_from(hi - 1..=hi).unwrap();
        assert_eq!(Vec::try_from(&v).unwrap(), [hi - 1, hi]);
        let min = i32::MIN;
        assert_eq!(RVector::try_from(min..=min).unwrap().get(0).unwrap(), min);
        assert!(RVector::try_from(i64::from(min)..=0).is_err());
        assert!(RVector::try_from(u64::MAX..=u64::MAX).is_err());
        assert!(RVector::try_from(0..=usize::MAX).is_err());
        assert!(
            RVector::try_from(usize::MAX..usize::MAX)
                .unwrap()
                .is_empty()
        );
        let stop = usize::try_from(hi).unwrap() + 1;
        assert_eq!(
            Vec::try_from(RVector::try_from(stop - 2..stop).unwrap()).unwrap(),
            [stop - 2, stop - 1]
        );
        assert!(RVector::try_from(stop - 2..=stop).is_err());
    });
}

#[test]
fn range_owners_keep_remaining_endpoints_and_infer_the_reader() {
    r_test_utils::with_r_thread(|| unsafe {
        let mut range = -2..100_001;
        assert_eq!(range.nth(1), Some(-1));
        assert_eq!(range.next_back(), Some(100_000));
        let x = RVector::try_from(range).unwrap();
        assert_eq!(x.len(), 100_000);
        assert_eq!(x.try_copy(99_998..).unwrap(), [99_998, 99_999]);
        let native = RVector::try_from(i32::MIN..i32::MIN + 2).unwrap();
        assert_eq!(native.get(0).unwrap(), i32::MIN);
        let hi = i64::from(i32::MAX);
        let wide = RVector::try_from(hi - 1..hi + 1).unwrap();
        assert_eq!(Vec::try_from(&wide).unwrap(), [hi - 1, hi]);
        let real = RVector::try_from(-0.25..2.0).unwrap();
        assert_eq!(Vec::try_from(&real).unwrap(), [-0.25, 0.75, 1.75]);
        for value in [
            x.as_sexp(),
            native.as_sexp(),
            wide.as_sexp(),
            real.as_sexp(),
        ] {
            assert!(sys::DATAPTR_OR_NULL(value).is_null());
        }
    });
}

#[test]
fn checked_range_owners_refuse_unreadable_values_before_exposure() {
    r_test_utils::with_r_thread(|| {
        let hi = i64::from(i32::MAX);
        for invalid in [hi..hi + 2, -hi - 1..-hi + 1, i64::MIN..i64::MAX] {
            assert!(RVector::try_from(invalid).is_err());
        }
        assert!(RVector::try_from(i64::MAX..i64::MAX).unwrap().is_empty());
        let nullable = RVector::<Option<i32>>::try_from(Altrep(hi..hi + 2)).unwrap();
        assert_eq!(Vec::try_from(&nullable).unwrap(), [Some(i32::MAX), None]);
        for end in [f64::INFINITY, f64::MAX, 2.0_f64.powi(52) + 1.0] {
            assert!(RVector::try_from(0.0..end).is_err());
        }
    });
}

#[test]
fn collection_owners_keep_their_allocation_and_ring_layout() {
    use std::collections::{BinaryHeap, VecDeque};
    r_test_utils::with_r_thread(|| unsafe {
        let values = vec![6, 2, 8, 1];
        let ptr = values.as_ptr();
        let x = RVector::try_from(values).unwrap();
        assert_eq!(x.get(2).unwrap(), 8);
        assert_eq!(sys::DATAPTR_OR_NULL(x.as_sexp()), ptr.cast());
        let heap = BinaryHeap::from(vec![6, 2, 8, 1]);
        let ptr = heap.as_slice().as_ptr();
        let x = RVector::try_from(heap).unwrap();
        assert_eq!(x.get(0).unwrap(), 8);
        assert_eq!(sys::DATAPTR_OR_NULL(x.as_sexp()), ptr.cast());
        let mut ring = VecDeque::from([0, 1, 2, 3, 4, 5, 6, 7]);
        ring.rotate_left(2);
        assert!(!ring.as_slices().1.is_empty());
        let x = RVector::try_from(ring).unwrap();
        assert_eq!(x.try_copy(4..8).unwrap(), [6, 7, 0, 1]);
        assert!(sys::DATAPTR_OR_NULL(x.as_sexp()).is_null());
        let nullable = VecDeque::from([Some(i32::MIN), None, Some(3)]);
        let x = RVector::try_from(nullable).unwrap();
        assert_eq!(Vec::try_from(&x).unwrap(), [Some(i32::MIN), None, Some(3)]);
    });
}

#[test]
fn collection_owners_retain_order_names_and_reader_checks() {
    use miniextendr_api::NamedVector;
    use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, LinkedList};
    r_test_utils::with_r_thread(|| {
        let set = HashSet::from([9, 7, 1]);
        let order = set.iter().copied().collect::<Vec<_>>();
        assert_eq!(
            Vec::try_from(RVector::try_from(set).unwrap()).unwrap(),
            order
        );
        let x = RVector::try_from(BTreeSet::from([9, 7, 1])).unwrap();
        assert_eq!(Vec::try_from(&x).unwrap(), [1, 7, 9]);
        let x = RVector::try_from(LinkedList::from([9, 7, 1])).unwrap();
        assert_eq!(Vec::try_from(&x).unwrap(), [9, 7, 1]);
        let values = BTreeMap::from([("b".to_string(), 2), ("a".to_string(), 1)]);
        let x = RVector::try_from(values.clone()).unwrap();
        assert_eq!(
            x.get(1).unwrap().vector::<i32>().unwrap().get(0).unwrap(),
            2
        );
        assert_eq!(x.as_sexp().get_names().string_elt(1), SEXP::charsxp("b"));
        let x = RVector::try_from(NamedVector(values)).unwrap();
        assert_eq!(Vec::try_from(&x).unwrap(), [1, 2]);
        assert_eq!(x.as_sexp().get_names().string_elt(0), SEXP::charsxp("a"));
        let x = RVector::try_from(HashMap::from([("x".to_string(), 3)])).unwrap();
        assert_eq!(
            x.get(0).unwrap().vector::<i32>().unwrap().get(0).unwrap(),
            3
        );
        let x: RVector<i32> = vec![3, 4].try_into().unwrap();
        assert_eq!(Vec::try_from(&x).unwrap(), [3, 4]);
        assert!(RVector::<String>::try_from(Altrep(vec![1, 2])).is_err());
    });
}

#[test]
fn shared_and_fixed_size_owners_keep_their_reader() {
    use std::{borrow::Cow, rc::Rc, sync::Arc};
    r_test_utils::with_r_thread(|| {
        let rc = Rc::<[i32]>::from([2, 4, 8]);
        let arc = Arc::<[i32]>::from([2, 4, 8]);
        let owners = [
            RVector::try_from(rc.clone()).unwrap(),
            RVector::try_from(arc.clone()).unwrap(),
            RVector::try_from(Box::<[i32]>::from([2, 4, 8])).unwrap(),
            RVector::try_from(Cow::Borrowed(&[2, 4, 8][..])).unwrap(),
            RVector::try_from([2, 4, 8]).unwrap(),
        ];
        // A shared owner lends to Rust but doesn't expose writable storage to R.
        for (x, ptr) in owners.iter().zip([rc.as_ptr(), arc.as_ptr()]) {
            assert_eq!(x.try_with_slice(|s| s.as_ptr()).unwrap(), ptr);
            assert!(unsafe { sys::DATAPTR_OR_NULL(x.as_sexp()) }.is_null());
        }
        drop((rc, arc));
        for owner in owners {
            assert!(owner.is_altrep());
            assert_eq!(Vec::try_from(&owner).unwrap(), [2, 4, 8]);
        }
    });
}

#[cfg(feature = "indexmap")]
#[test]
fn indexed_map_owner_retains_insertion_order() {
    r_test_utils::with_r_thread(|| {
        let entries = indexmap::IndexMap::from([("z".to_owned(), 4), ("a".to_owned(), 5)]);
        let x = RVector::try_from(entries).unwrap();
        assert_eq!(x.as_sexp().get_names().string_elt(0), SEXP::charsxp("z"));
        assert_eq!(
            x.get(1).unwrap().vector::<i32>().unwrap().get(0).unwrap(),
            5
        );
    });
}

// region: One reader, every source

/// Every accessor must read `expected` from `x`, and give `x` itself back.
fn reads<T: RVectorElement + Clone + PartialEq + Debug>(x: SEXP, expected: &[T]) {
    let v = RVector::<T>::try_from_sexp(x).unwrap();
    let n = expected.len();
    assert_eq!(v.len(), n);
    assert_eq!(v.is_empty(), n == 0);
    assert_eq!(v.is_altrep(), x.is_altrep());
    assert_eq!(v.iter().collect::<Result<Vec<_>, _>>().unwrap(), expected);
    let mut reversed = v.iter().rev().collect::<Result<Vec<_>, _>>().unwrap();
    reversed.reverse();
    assert_eq!(reversed, expected);
    assert_eq!(Vec::try_from(&v).unwrap(), expected);
    v.try_with_slice(|values| assert_eq!(values, expected))
        .unwrap();
    for (start, end) in [(0, 0), (n, n), (n / 3, n), (n / 3, n - n / 4)] {
        assert_eq!(v.try_copy(start..end).unwrap(), expected[start..end]);
    }
    for (start, end) in [(0, n + 1), (n + 1, n + 1), (1, 0), (usize::MAX, 0)] {
        assert!(v.try_copy(start..end).is_err(), "{start}..{end}");
    }
    assert!(v.get(n).is_err());
    assert!(v.get(usize::MAX).is_err());
    assert_eq!(v.clone().into_sexp(), x);
}

fn native_reads<T: RNativeType + RVectorElement + PartialEq + Debug>(x: SEXP, expected: &[T]) {
    reads(x, expected);
    let mut seen = Vec::new();
    let v = RVector::<T>::try_from_sexp(x).unwrap();
    v.try_for_each_region(|block| {
        assert!((1..=256).contains(&block.len()));
        seen.extend_from_slice(block);
        Ok(())
    })
    .unwrap();
    assert_eq!(seen, expected);
}

/// `x` with one more attribute. R wraps a vector this long rather than copy it.
fn wrapped(x: SEXP) -> OwnedProtect {
    let y = unsafe {
        let call = RCall::new("structure").arg(x).named_value("tag", "a");
        OwnedProtect::new(call.eval(sys::R_BaseEnv).unwrap())
    };
    assert!(y.get().is_altrep());
    y
}

fn r(code: &str) -> OwnedProtect {
    unsafe { OwnedProtect::new(r_eval_str_global(code).unwrap()) }
}

#[test]
fn every_native_family_reads_the_same_from_every_source() {
    r_test_utils::with_r_thread(|| {
        macro_rules! check {
            ($t:ty, $element:expr) => {{
                let values: Vec<$t> = (0..600).map($element).collect();
                let exact: RVector<_> = values.iter().copied().collect();
                let filtered =
                    RVector::try_from_iter(values.iter().copied().filter(|_| true)).unwrap();
                for collected in [&exact, &filtered] {
                    assert!(!collected.is_altrep());
                    native_reads::<$t>(collected.as_sexp(), &values);
                }
                let mut calls = 0;
                let direct = (0..values.len())
                    .map(|i| {
                        assert_eq!(i, calls);
                        calls += 1;
                        values[i]
                    })
                    .collect::<RVector<$t>>();
                assert_eq!(calls, values.len());
                assert!(!direct.is_altrep());
                native_reads::<$t>(direct.as_sexp(), &values);
                let mapped = direct.map(std::convert::identity);
                assert!(mapped.is_altrep());
                native_reads::<$t>(mapped.as_sexp(), &values);
                let subset = mapped.select(&[599, 3, 0, 3]).unwrap();
                native_reads::<$t>(
                    subset.as_sexp(),
                    &[values[599], values[3], values[0], values[3]],
                );
                let paired = mapped.zip_map(&direct, |_, right| right).unwrap();
                native_reads::<$t>(paired.as_sexp(), &values);
                let empty = std::iter::empty().collect::<RVector<$t>>();
                native_reads::<$t>(empty.map(std::convert::identity).as_sexp(), &[]);
                native_reads::<$t>(empty.as_sexp(), &[]);
                let ordinary = unsafe { OwnedProtect::new(values.clone().into_sexp()) };
                assert!(!ordinary.get().is_altrep());
                let lazy = unsafe { OwnedProtect::new(Altrep(values.clone()).into_sexp()) };
                assert!(lazy.get().is_altrep());
                for x in [&ordinary, &lazy] {
                    let wrapped = wrapped(x.get());
                    for x in [x.get(), wrapped.get()] {
                        native_reads::<$t>(x, &values);
                    }
                }
                let empty = unsafe { OwnedProtect::new(Vec::<$t>::new().into_sexp()) };
                native_reads::<$t>(empty.get(), &[]);
                let empty = unsafe { OwnedProtect::new(Altrep(Vec::<$t>::new()).into_sexp()) };
                native_reads::<$t>(empty.get(), &[]);
            }};
        }
        check!(i32, |i| if i % 7 == 0 { i32::MIN } else { i });
        check!(f64, |i| f64::from(i) / 4.0);
        check!(RLogical, |i| [
            RLogical::TRUE,
            RLogical::NA,
            RLogical::FALSE
        ][i % 3]);
        check!(u8, |i: i32| u8::try_from(i % 256).unwrap());
        check!(Rcomplex, |i| Rcomplex {
            r: f64::from(i),
            i: -f64::from(i),
        });

        let ints: Vec<i32> = (1..=600).collect();
        native_reads::<i32>(r("1:600").get(), &ints);
        let doubles: Vec<f64> = (1..=600).map(f64::from).collect();
        native_reads::<f64>(r("as.double(1:600)").get(), &doubles);
        assert!(r("as.double(1:600)").get().is_altrep());
    });
}

#[test]
fn indexed_coordinates_start_anywhere_and_carry_across_planes() {
    use miniextendr_api::RArray3D;
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| {
        let count = Rc::new(Cell::new(0));
        let calls = count.clone();
        let cube = RArray3D::indexed_fn([3, 1, 200], move |[i, j, k]| {
            calls.set(calls.get() + 1);
            i32::try_from(i + 10 * j + 100 * k).unwrap()
        })
        .unwrap();
        assert_eq!(count.get(), 0);
        assert_eq!(cube.get([2, 0, 199]).unwrap(), 19902);
        assert_eq!(count.replace(0), 1);
        let eager = RArray3D::from_fn([3, 1, 200], |[i, j, k]| {
            i32::try_from(i + 10 * j + 100 * k).unwrap()
        })
        .unwrap();
        assert_eq!(
            cube.values().try_copy(5..518).unwrap(),
            eager.values().try_copy(5..518).unwrap()
        );
        assert_eq!(count.replace(0), 513);
        assert_eq!(cube.values().array::<3>().unwrap().dims(), [3, 1, 200]);
        assert!(unsafe { sys::DATAPTR_OR_NULL(cube.as_sexp()) }.is_null());
        let mut copy = cube.clone();
        copy.make_mut().unwrap()[2] = 1000;
        assert_eq!(copy.get([2, 0, 0]).unwrap(), 1000);
        assert_eq!(cube.get([2, 0, 0]).unwrap(), 2);
    });
}

#[test]
fn indexed_shapes_validate_before_reads_and_report_absolute_cell_failures() {
    use miniextendr_api::RArray;
    r_test_utils::with_r_thread(|| {
        assert!(RVector::<u8>::indexed_fn(usize::MAX, |_| unreachable!()).is_err());
        assert!(RArray::<i32, 0>::indexed_fn([], |_| unreachable!()).is_err());
        assert!(RMatrix::<u8>::indexed_fn([0, usize::MAX], |_| unreachable!()).is_err());
        assert!(RMatrix::<u8>::indexed_fn([1 << 28; 2], |_| unreachable!()).is_err());
        let empty = RMatrix::<String>::indexed_fn([3, 0], |_| unreachable!()).unwrap();
        assert!(empty.values().try_copy(..).unwrap().is_empty());
        assert_eq!(empty.dims(), [3, 0]);
        let m = RMatrix::try_indexed_fn([2, 4], |[i, j]| match (i, j) {
            (1, 1) | (0, 2) => Err("bad cell"),
            _ => Ok(Some(i == j)),
        })
        .unwrap();
        assert_eq!(m.get([1, 3]).unwrap(), Some(false));
        for _ in 0..2 {
            let msg = m.values().try_copy(2..7).unwrap_err().to_string();
            assert!(msg.contains("4, 5") && msg.contains("bad cell"), "{msg}");
        }
        assert_eq!(m.get([0, 0]).unwrap(), Some(true));
        let text = RMatrix::indexed_fn([3, 2], |[i, j]| format!("{i}:{j}")).unwrap();
        assert_eq!(text.get([2, 1]).unwrap(), "2:1");
    });
}

#[test]
fn try_indexed_reads_sparse_positions_and_batches_absolute_errors() {
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| {
        let count = Rc::new(Cell::new(0));
        let calls = count.clone();
        let x = RVector::try_indexed_fn(1_000_000, move |i: usize| {
            calls.set(calls.get() + 1);
            match i {
                279 | 280 => Err("boundary"),
                515 => Err("later"),
                _ => Ok(i32::try_from(i).unwrap()),
            }
        })
        .unwrap();
        assert_eq!(count.get(), 0);
        assert_eq!(x.get(999_999).unwrap(), 999_999);
        assert_eq!(count.replace(0), 1);
        for _ in 0..2 {
            let msg = x.get(279).unwrap_err().to_string();
            assert!(
                msg.contains("element 280") && msg.contains("boundary"),
                "{msg}"
            );
        }
        assert_eq!(count.replace(0), 2);
        for msg in [
            x.try_copy(24..540).unwrap_err().to_string(),
            x.try_copy_to_r(24..540).err().unwrap().to_string(),
        ] {
            assert!(
                msg.contains("280, 281") && msg.contains("later") && msg.contains("516"),
                "{msg}"
            );
        }
        assert_eq!(count.get(), 2 * 516);
        assert_eq!(x.try_copy(281..284).unwrap(), [281, 282, 283]);
        assert!(unsafe { sys::DATAPTR_OR_NULL(x.as_sexp()) }.is_null());
    });
}

#[test]
fn try_indexed_honors_borrowed_regions_and_nullable_encoding() {
    struct Values([Result<Option<i32>, &'static str>; 5]);
    impl IndexedSource for Values {
        type Item = Result<Option<i32>, &'static str>;
        fn len(&self) -> usize {
            self.0.len()
        }
        fn get(&self, i: usize) -> Self::Item {
            self.0[i]
        }
        fn region(&self, range: std::ops::Range<usize>) -> impl Iterator<Item = Self::Item> + '_ {
            self.0[range].iter().copied()
        }
    }
    r_test_utils::with_r_thread(|| {
        let x = RVector::try_indexed(Values([
            Err("first"),
            Ok(None),
            Ok(Some(i32::MIN)),
            Ok(Some(3)),
            Err("last"),
        ]))
        .unwrap();
        let msg = x.try_fold(0, |n, _| Ok(n + 1)).unwrap_err().to_string();
        assert!(msg.contains("first") && msg.contains("last"), "{msg}");
        assert_eq!(x.try_copy(1..4).unwrap(), [None, Some(i32::MIN), Some(3)]);
        assert_eq!(x.get(2).unwrap(), Some(i32::MIN));
    });
}

#[test]
fn try_indexed_retries_failed_children_but_retains_successes() {
    use std::{cell::RefCell, rc::Rc};
    r_test_utils::with_r_thread(|| unsafe {
        let log = Rc::new(RefCell::new(Vec::new()));
        let reads = log.clone();
        let x = RVector::try_indexed_fn(100, move |i: usize| {
            reads.borrow_mut().push(i);
            match i {
                2 => Err("bad label"),
                3 => Ok(None),
                _ => Ok(Some(i.to_string())),
            }
        })
        .unwrap();
        let y = RVector::<Option<String>>::try_from_sexp(sys::Rf_duplicate(x.as_sexp())).unwrap();
        for v in [&x, &y] {
            assert!(v.get(2).unwrap_err().to_string().contains("bad label"));
            assert_eq!(v.get(3).unwrap(), None);
            assert_eq!(v.get(99).unwrap().as_deref(), Some("99"));
        }
        assert_eq!(*log.borrow(), [2, 3, 99, 2]);
        let rows = RVector::try_indexed_fn(4, |i| {
            if i == 1 {
                Err("bad row")
            } else {
                Ok(RObject::try_from_sexp(42.into_sexp()).unwrap())
            }
        })
        .unwrap();
        let child = rows.get(3).unwrap();
        assert!(
            rows.get(1)
                .is_err_and(|e| e.to_string().contains("element 2"))
        );
        sys::R_gc();
        assert_eq!(rows.get(3).unwrap().as_sexp(), child.as_sexp());
    });
}

#[test]
fn indexed_text_reads_sparse_positions_and_retries_encoding_errors() {
    use std::{cell::RefCell, rc::Rc};
    r_test_utils::with_r_thread(|| unsafe {
        let reads = Rc::new(RefCell::new(Vec::new()));
        let seen = reads.clone();
        let x = RVector::indexed_fn(1_000_000, move |i| {
            seen.borrow_mut().push(i);
            match i {
                7 => Some("invalid\0label".to_owned()),
                23 => None,
                _ => Some(format!("α{i}")),
            }
        })
        .unwrap();
        assert_eq!(x.iter().count(), 1_000_000);
        assert!(reads.borrow().is_empty());
        assert_eq!(
            x.iter().last().unwrap().unwrap().as_deref(),
            Some("α999999")
        );
        let y = RVector::<Option<String>>::try_from_sexp(sys::Rf_duplicate(x.as_sexp())).unwrap();
        for v in [&x, &y] {
            assert_eq!(v.get(23).unwrap(), None);
            let msg = v.get(7).unwrap_err().to_string();
            assert!(
                msg.contains("element 8") && msg.contains("embedded NUL"),
                "{msg}"
            );
            assert_eq!(v.get(999_999).unwrap().as_deref(), Some("α999999"));
            assert!(sys::DATAPTR_OR_NULL(v.as_sexp()).is_null());
        }
        let view = y.select(&[999_999, 23, 2, 2]).unwrap();
        drop((x, y));
        sys::R_gc();
        assert_eq!(
            Vec::try_from(&view).unwrap(),
            [
                Some("α999999".into()),
                None,
                Some("α2".into()),
                Some("α2".into())
            ]
        );
        assert_eq!(*reads.borrow(), [999_999, 23, 7, 7, 2]);
    });
}

#[test]
fn indexed_rstrings_preserve_charsxp_and_duplicate_edits_are_private() {
    use miniextendr_api::RString;
    r_test_utils::with_r_thread(|| unsafe {
        let x = RVector::indexed_fn(20, |i| RString::new(format!("tag{i}")).unwrap()).unwrap();
        let tag = x.get(19).unwrap();
        let copy = RVector::<RString>::try_from_sexp(sys::Rf_duplicate(x.as_sexp())).unwrap();
        assert_eq!(tag.as_charsxp(), copy.as_sexp().string_elt(19));
        copy.as_sexp().set_string_elt(19, SEXP::charsxp("edit"));
        sys::R_gc();
        assert_eq!(&*copy.get(19).unwrap(), "edit");
        assert_eq!(x.as_sexp().string_elt(19), tag.as_charsxp());
        let labels =
            RVector::indexed_fn(3, |i| (i != 1).then(|| RString::new("α").unwrap())).unwrap();
        assert_eq!(labels.get(1).unwrap(), None);
        assert_eq!(
            labels.get(0).unwrap().unwrap().as_charsxp(),
            labels.as_sexp().string_elt(0)
        );
        let empty = RVector::indexed_fn(0, |_| String::new()).unwrap();
        assert!(Vec::try_from(&empty).unwrap().is_empty());
    });
}

#[test]
fn indexed_list_children_survive_cache_growth_gc_and_replacement() {
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| unsafe {
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        let x = RVector::indexed_fn(67, move |i: usize| {
            count.set(count.get() + 1);
            RObject::try_from_sexp(if i == 41 {
                SEXP::nil()
            } else {
                i32::try_from(i).unwrap().into_sexp()
            })
            .unwrap()
        })
        .unwrap();
        let copy = RVector::<RObject>::try_from_sexp(sys::Rf_duplicate(x.as_sexp())).unwrap();
        assert_eq!(
            x.get(0).unwrap().vector::<i32>().unwrap().get(0).unwrap(),
            0
        );
        let ptr = x.get(66).unwrap().as_sexp();
        assert!(x.get(41).unwrap().as_sexp().is_nil());
        assert!(copy.get(41).unwrap().as_sexp().is_nil());
        assert_eq!(calls.get(), 3);
        for i in (0..67).step_by(2) {
            assert_eq!(
                copy.get(i)
                    .unwrap()
                    .vector::<i32>()
                    .unwrap()
                    .get(0)
                    .unwrap(),
                i32::try_from(i).unwrap()
            );
        }
        assert_eq!(calls.get(), 35);
        sys::R_gc();
        assert_eq!(copy.get(66).unwrap().as_sexp(), ptr);
        assert!(sys::DATAPTR_OR_NULL(copy.as_sexp()).is_null());
        copy.as_sexp().set_vector_elt(66, SEXP::nil());
        assert!(copy.get(66).unwrap().as_sexp().is_nil());
        assert_eq!(calls.get(), 67);
        assert_eq!(Rc::strong_count(&calls), 1);
        let last = x.get(66).unwrap();
        assert_eq!(last.as_sexp(), ptr);
        drop((x, copy));
        sys::R_gc();
        assert_eq!(last.vector::<i32>().unwrap().get(0).unwrap(), 66);
    });
}

#[test]
fn indexed_children_roundtrip_sparse_and_dense_positions() {
    r_test_utils::with_r_thread(|| unsafe {
        for n in [1, 8, 9, 65] {
            let x = RVector::indexed_fn(n, |i| format!("α{i}")).unwrap();
            for i in [0, n - 1, n / 2] {
                assert_eq!(x.get(i).unwrap(), format!("α{i}"));
            }
            let saved = crate::roundtrip(&OwnedProtect::new(x.as_sexp()));
            assert_eq!(
                Vec::try_from(RVector::<String>::try_from_sexp(saved.get()).unwrap()).unwrap(),
                (0..n).map(|i| format!("α{i}")).collect::<Vec<_>>()
            );
        }
    });
}

#[test]
fn indexed_source_defaults_read_only_requested_positions() {
    use std::{cell::Cell, rc::Rc};
    struct Doubles(Rc<Cell<usize>>);
    impl IndexedSource for Doubles {
        type Item = i32;
        fn len(&self) -> usize {
            1_000_000
        }
        fn get(&self, i: usize) -> i32 {
            self.0.set(self.0.get() + 1);
            2 * i32::try_from(i).unwrap()
        }
    }
    r_test_utils::with_r_thread(|| unsafe {
        let reads = Rc::new(Cell::new(0));
        let x = RVector::indexed(Doubles(reads.clone())).unwrap();
        assert_eq!(x.len(), 1_000_000);
        assert_eq!(x.iter().count(), x.len());
        assert!(x.get(x.len()).is_err());
        assert_eq!(reads.get(), 0);
        assert_eq!(x.iter().next_back().unwrap().unwrap(), 1_999_998);
        assert_eq!(x.get(999_999).unwrap(), 1_999_998);
        assert_eq!(reads.replace(0), 2);
        let block = x.try_copy(123_456..123_969).unwrap();
        assert_eq!(block, (123_456..123_969).map(|i| 2 * i).collect::<Vec<_>>());
        assert_eq!(reads.replace(0), 513);
        let y = x
            .project(|i| i.rev().step_by(2).take(4))
            .unwrap()
            .map(f64::from);
        assert!(sys::DATAPTR_OR_NULL(x.as_sexp()).is_null());
        drop(x);
        sys::R_gc();
        assert_eq!(y.try_fold(0.0, |sum, v| Ok(sum + v)).unwrap(), 7_999_968.0);
        assert_eq!(reads.get(), 4);
        drop(y);
        for _ in 0..5 {
            sys::R_gc();
        }
        assert_eq!(Rc::strong_count(&reads), 1);
    });
}

#[test]
fn indexed_region_override_uses_absolute_ranges_and_borrows_the_owner() {
    use std::{cell::RefCell, ops::Range, rc::Rc};
    struct Page {
        values: Vec<i32>,
        regions: Rc<RefCell<Vec<Range<usize>>>>,
    }
    impl IndexedSource for Page {
        type Item = i32;
        fn len(&self) -> usize {
            self.values.len()
        }
        fn get(&self, i: usize) -> i32 {
            self.values[i]
        }
        fn region(&self, range: Range<usize>) -> impl Iterator<Item = i32> + '_ {
            self.regions.borrow_mut().push(range.clone());
            self.values[range].iter().copied()
        }
    }
    r_test_utils::with_r_thread(|| unsafe {
        let regions = Rc::new(RefCell::new(Vec::new()));
        let x = RVector::indexed(Page {
            values: (0..1_000).collect(),
            regions: regions.clone(),
        })
        .unwrap();
        assert_eq!(x.get(11).unwrap(), 11);
        assert!(x.try_copy(7..7).unwrap().is_empty());
        assert!(regions.borrow().is_empty());
        let copy = x.try_copy_to_r(101..701).unwrap();
        assert_eq!(
            Vec::try_from(&copy).unwrap(),
            (101..701).collect::<Vec<_>>()
        );
        assert_eq!(regions.borrow_mut().pop(), Some(101..701));
        assert!(regions.borrow().is_empty());
        let descending = x.select(&(100..300).rev().collect::<Vec<_>>()).unwrap();
        assert_eq!(
            descending.try_copy(10..110).unwrap(),
            (190..290).rev().collect::<Vec<_>>()
        );
        assert_eq!(regions.borrow_mut().pop(), Some(190..290));
        assert!(regions.borrow().is_empty());
        let dup = RVector::<i32>::try_from_sexp(sys::Rf_duplicate(x.as_sexp())).unwrap();
        let dependent = dup.map(|v| v + 1);
        *i32::dataptr_mut(dup.as_sexp()).add(11) = 77;
        sys::R_gc();
        assert_eq!(dependent.get(11).unwrap(), 78);
        assert_eq!(x.get(11).unwrap(), 11);
        assert!(sys::DATAPTR_OR_NULL(x.as_sexp()).is_null());
    });
}

#[test]
fn indexed_sources_check_lengths_and_keep_present_minimum_distinct_from_na() {
    struct Maybe(usize);
    impl IndexedSource for Maybe {
        type Item = Option<i32>;
        fn len(&self) -> usize {
            self.0
        }
        fn get(&self, i: usize) -> Self::Item {
            [Some(i32::MIN), None, Some(12)][i]
        }
    }
    r_test_utils::with_r_thread(|| {
        assert!(Maybe(0).is_empty());
        assert!(
            Vec::try_from(RVector::indexed(Maybe(0)).unwrap())
                .unwrap()
                .is_empty()
        );
        assert!(RVector::indexed(Maybe(usize::MAX)).is_err());
        let v = RVector::indexed(Maybe(3)).unwrap();
        assert_eq!(v.as_sexp().type_of(), miniextendr_api::SEXPTYPE::REALSXP);
        assert_eq!(Vec::try_from(&v).unwrap(), [Some(i32::MIN), None, Some(12)]);
        assert_eq!(
            Vec::try_from(v.map(|item| item.is_some())).unwrap(),
            [true, false, true]
        );
    });
}

#[test]
fn indexed_region_rejects_wrong_counts_and_allows_later_reads() {
    struct Wrong(usize);
    impl IndexedSource for Wrong {
        type Item = u8;
        fn len(&self) -> usize {
            10
        }
        fn get(&self, _: usize) -> u8 {
            42
        }
        fn region(&self, _: std::ops::Range<usize>) -> impl Iterator<Item = u8> + '_ {
            std::iter::repeat_n(42, self.0)
        }
    }
    r_test_utils::with_r_thread(|| {
        for (n, expected) in [(2, "ended before element 6"), (4, "returned extra values")] {
            let x = RVector::indexed(Wrong(n)).unwrap();
            let error = x.try_copy(3..6).unwrap_err().to_string();
            assert!(error.contains(expected), "{error}");
            assert_eq!(x.get(6).unwrap(), 42);
        }
    });
}

#[test]
fn a_panicking_position_does_not_end_the_reads_of_an_indexed_source() {
    fn check<T: miniextendr_api::rvector::LazyElement>(make: impl Fn(usize) -> T + Copy + 'static) {
        let x = RVector::indexed_fn(4, move |i| {
            assert_ne!(i, 2, "no value here");
            make(i)
        })
        .unwrap();
        assert!(x.get(0).is_ok());
        for _ in 0..2 {
            let error = x.get(2).err().unwrap().to_string();
            assert!(error.contains("no value here"), "{error}");
        }
        assert!(x.get(0).is_ok());
        assert!(x.get(3).is_ok());
    }
    r_test_utils::with_r_thread(|| {
        check(|i| f64::from(u32::try_from(i).unwrap()));
        check(|i| i.to_string());
        check(|i| RObject::try_from_sexp(i32::try_from(i).unwrap().into_sexp()).unwrap());
    });
}

#[test]
fn chained_maps_read_only_requested_elements_and_trace_their_sources() {
    r_test_utils::with_r_thread(|| unsafe {
        use std::{cell::Cell, rc::Rc};
        let count = Rc::new(Cell::new(0));
        let input = r("1:1000000");
        let first = RVector::<i32>::try_from_sexp(input.get()).unwrap().map({
            let calls = count.clone();
            move |value| {
                calls.set(calls.get() + 1);
                f64::from(value) * 2.0
            }
        });
        let second = first.map(|x| x + 1.0);
        assert_eq!(count.get(), 0);
        assert_eq!(second.get(999_999).unwrap(), 2_000_001.0);
        assert_eq!(count.get(), 1);
        let block = second.try_copy(123..723).unwrap();
        assert_eq!(block.len(), 600);
        assert_eq!((block[0], block[599]), (249.0, 1447.0));
        assert_eq!(count.get(), 601);
        for x in [input.get(), first.as_sexp(), second.as_sexp()] {
            assert!(sys::DATAPTR_OR_NULL(x).is_null());
        }
        drop(first);
        drop(input);
        sys::R_gc();
        assert_eq!(second.get(0).unwrap(), 3.0);
        assert_eq!(count.get(), 602);
        drop(second);
        // Finalization can release the preceding layer only on the next GC.
        for _ in 0..4 {
            sys::R_gc();
        }
        assert_eq!(Rc::strong_count(&count), 1);
    });
}

#[test]
fn try_map_reads_only_the_requested_position_and_replays_failures() {
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| unsafe {
        let count = Rc::new(Cell::new(0));
        let calls = count.clone();
        let input = RVector::<i32>::try_from_sexp(r("1:1000000").get()).unwrap();
        let checked = input.try_map(move |i| {
            calls.set(calls.get() + 1);
            if i == 2 {
                Err("bad input")
            } else {
                Ok(f64::from(i))
            }
        });
        let result = checked.map(|v| v > 0.0).map(i32::from);
        assert_eq!(count.get(), 0);
        drop(input);
        drop(checked);
        sys::R_gc();
        assert_eq!(result.get(999_999).unwrap(), 1);
        assert_eq!(count.get(), 1);
        for _ in 0..2 {
            let message = result.get(1).unwrap_err().to_string();
            assert!(
                message.contains("bad input") && message.contains("element 2"),
                "{message}"
            );
        }
        assert_eq!(count.get(), 3);
        assert_eq!(result.get(0).unwrap(), 1);
        assert!(sys::DATAPTR_OR_NULL(result.as_sexp()).is_null());
    });
}

#[test]
fn try_map_batches_decoding_and_closure_errors_at_absolute_positions() {
    r_test_utils::with_r_thread(|| {
        let input =
            RVector::<Option<i32>>::try_from_sexp(r("c(1, 2, 1.5, -4, NA, -6, 7)").get()).unwrap();
        let result = input.try_map(|v| match v {
            Some(n) if n < 0 => Err("negative"),
            other => Ok(other.map(f64::from)),
        });
        let message = result.try_copy(2..7).unwrap_err().to_string();
        for expected in ["precision loss (element 3)", "negative (elements 4, 6)"] {
            assert!(message.contains(expected), "{message}");
        }
        assert_eq!(result.get(4).unwrap(), None);
        assert_eq!(result.get(6).unwrap(), Some(7.0));
        let errors = RVector::<i32>::try_from_sexp(r("1:700").get())
            .unwrap()
            .try_map(|n| {
                if n == 280 || n == 281 {
                    Err("bad boundary")
                } else {
                    Ok(f64::from(n))
                }
            });
        for message in [
            errors.try_copy(24..540).unwrap_err().to_string(),
            errors.try_copy_to_r(24..540).err().unwrap().to_string(),
        ] {
            assert!(
                message.contains("bad boundary (elements 280, 281)"),
                "{message}"
            );
        }
        assert_eq!(errors.get(281).unwrap(), 282.0);
    });
}

#[test]
fn try_map_honors_a_materialized_intermediate_across_type_changes() {
    r_test_utils::with_r_thread(|| unsafe {
        let input = RVector::<i32>::try_from_sexp(r("1:3").get()).unwrap();
        let middle = input.map(f64::from);
        let result = middle.try_map(|v| if v < 0.0 { Err("edited") } else { Ok(v > 1.0) });
        assert!(result.get(1).unwrap());
        let writer = f64::dataptr_mut(middle.as_sexp());
        *writer.add(1) = -2.0;
        assert!(result.get(1).unwrap_err().to_string().contains("edited"));
        *writer.add(1) = 0.0;
        assert!(!result.get(1).unwrap());
        assert_eq!(result.try_copy(0..3).unwrap(), [false, false, true]);
        assert_eq!(input.get(1).unwrap(), 2);
    });
}

#[test]
fn array_try_map_preserves_dimnames_and_column_major_error_positions() {
    r_test_utils::with_r_thread(|| {
        let a = RMatrix::<i32>::try_from_sexp(
            r("matrix(1:6, 2, dimnames = list(c('x','y'), NULL))").get(),
        )
        .unwrap();
        let out = a.try_map(|i| {
            if i == 4 {
                Err("bad cell")
            } else {
                Ok(f64::from(i))
            }
        });
        assert_eq!(out.dims(), [2, 3]);
        assert!(
            RCall::from_cstr(c"identical")
                .arg(out.as_sexp().get_dimnames())
                .arg(a.as_sexp().get_dimnames())
                .eval_base_as::<bool>()
                .unwrap()
        );
        assert_eq!(out.get([0, 2]).unwrap(), 5.0);
        let message = out.get([1, 1]).unwrap_err().to_string();
        assert!(
            message.contains("element 4") && message.contains("bad cell"),
            "{message}"
        );
    });
}

#[test]
fn try_map_r_can_catch_an_error_and_read_the_same_chain_again() {
    r_test_utils::with_r_thread(|| unsafe {
        let env = r("new.env()");
        let mapped = RVector::<i32>::try_from_sexp(r("1:4").get())
            .unwrap()
            .map(f64::from)
            .try_map(|v| {
                if v == 2.0 {
                    Err("invalid reading")
                } else {
                    Ok(v > 2.0)
                }
            })
            .map(i32::from);
        sys::Rf_defineVar(sys::Rf_install(c"x".as_ptr()), mapped.as_sexp(), env.get());
        drop(mapped);
        let ok = OwnedProtect::new(
            r_eval_str(
                "gc(); first <- tryCatch(x[[2]], error = conditionMessage); gc();
             second <- tryCatch(x[[2]], error = conditionMessage);
             identical(first, second) && grepl('invalid reading', first) &&
             grepl('element 2', first) && identical(x[[4]], 1L) && identical(x[[1]], 0L)",
                env.get(),
            )
            .unwrap(),
        );
        assert!(bool::try_from_sexp(ok.get()).unwrap());
    });
}

#[test]
fn try_zip_map_batches_both_inputs_and_closure_across_blocks() {
    r_test_utils::with_r_thread(|| {
        let x = RVector::<Option<i32>>::try_from_sexp(
            r("replace(as.double(1:700), c(280, 281), 1.5)").get(),
        )
        .unwrap();
        let y = RVector::<Option<i32>>::try_from_sexp(
            r("replace(as.double(1:700), c(280, 539), 2.5)").get(),
        )
        .unwrap();
        let output = x
            .try_zip_map(&y, |a, b| match (a, b) {
                (Some(25 | 540), _) => Err("rejected pair"),
                (Some(i), Some(j)) => Ok(i + j),
                _ => Ok(0),
            })
            .unwrap();
        for message in [
            output.try_copy(24..540).unwrap_err().to_string(),
            output.try_copy_to_r(24..540).err().unwrap().to_string(),
        ] {
            for reason in [
                "left input: precision loss (elements 280, 281)",
                "right input: precision loss (elements 280, 539)",
                "rejected pair (elements 25, 540)",
            ] {
                assert!(message.contains(reason), "{message}");
            }
        }
        assert_eq!(output.get(281).unwrap(), 564);
        let plain = x
            .zip_map(&y, |a, b| a.unwrap_or_default() + b.unwrap_or_default())
            .unwrap();
        let message = plain.try_copy(24..540).unwrap_err().to_string();
        assert!(
            message.contains("elements 280, 281") && message.contains("elements 280, 539"),
            "{message}"
        );
    });
}

#[test]
fn zip_map_switches_between_clean_and_rejected_blocks_without_replay() {
    use std::{cell::RefCell, rc::Rc};
    r_test_utils::with_r_thread(|| {
        // Request 3..518: clean block, producer failures, then three clean slots.
        // A successful producer can still return a fractional or missing value.
        let x = RVector::try_indexed_fn(520, |i| match i {
            259 | 514 => Err("unavailable"),
            258 | 516 => Ok(1.5),
            260 | 515 => Ok(miniextendr_api::altrep_traits::NA_REAL),
            _ => Ok(1.0),
        })
        .unwrap();
        let x = RVector::<Option<i32>>::try_from(&x).unwrap();
        let y = (0..520).collect::<RVector<i32>>();
        let calls = Rc::new(RefCell::new(Vec::new()));
        let out = x
            .zip_map(&y, {
                let calls = calls.clone();
                move |value, i| {
                    calls.borrow_mut().push((i, value));
                    i
                }
            })
            .unwrap();
        let msg = out.try_copy(3..518).unwrap_err().to_string();
        for reason in [
            "left input: precision loss (elements 259, 517)",
            "left input: unavailable (elements 260, 515)",
        ] {
            assert!(msg.contains(reason), "{msg}");
        }
        let expected = (3..518)
            .filter(|&i| !matches!(i, 258 | 259 | 514 | 516))
            .map(|i| (i, (!matches!(i, 260 | 515)).then_some(1)))
            .collect::<Vec<_>>();
        assert_eq!(*calls.borrow(), expected);
    });
}

#[test]
fn try_zip_map_reads_a_broadcast_scalar_once_per_request_on_either_side() {
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| {
        let reads = Rc::new(Cell::new(0));
        let scalar = std::iter::once(42).collect::<RVector<_>>().map({
            let reads = reads.clone();
            move |v| {
                reads.set(reads.get() + 1);
                v
            }
        });
        let x = RVector::<i32>::try_from_sexp(r("1:700").get()).unwrap();
        let diff = |a: i32, b: i32| if a == b { Err("equal") } else { Ok(a - b) };
        let left = scalar.try_zip_map(&x, diff).unwrap();
        let right = x.try_zip_map(&scalar, diff).unwrap();
        assert_eq!(reads.get(), 0);
        assert_eq!(left.try_copy(100..700).unwrap()[599], -658);
        assert_eq!(right.try_copy(100..700).unwrap()[599], 658);
        assert_eq!(reads.get(), 2);
        for out in [left, right] {
            let msg = out.get(41).unwrap_err().to_string();
            assert!(msg.contains("equal (element 42)"), "{msg}");
        }
        assert_eq!(reads.get(), 4);
        let bad = RVector::<Option<i32>>::try_from_sexp(r("1.5").get()).unwrap();
        let out = x
            .try_zip_map(&bad, |_, _| -> Result<i32, &str> {
                panic!("invalid input reached closure")
            })
            .unwrap();
        let msg = out.try_copy(15..17).unwrap_err().to_string();
        assert!(
            msg.contains("right input: precision loss (elements 16, 17)"),
            "{msg}"
        );
    });
}

#[test]
fn array_try_zip_map_checks_shape_before_reads_and_keeps_left_labels() {
    r_test_utils::with_r_thread(|| {
        let x = RMatrix::<i32>::try_from_sexp(
            r("matrix(1:6, 2, dimnames = list(c('x','y'), NULL))").get(),
        )
        .unwrap();
        let wrong = RMatrix::from_fn([3, 2], |_| 1)
            .unwrap()
            .map(|_| -> i32 { panic!("shape mismatch must not read") });
        let ratio = |a: i32, b: i32| {
            if b == 0 {
                Err("zero divisor")
            } else {
                Ok(f64::from(a) / f64::from(b))
            }
        };
        assert!(x.try_zip_map(&wrong, ratio).is_err());
        let y = RMatrix::from_fn([2, 3], |ij| if ij == [1, 1] { 0 } else { 2 }).unwrap();
        let result = x.try_zip_map(&y, ratio).unwrap();
        assert_eq!(result.dims(), [2, 3]);
        assert!(
            RCall::from_cstr(c"identical")
                .arg(result.as_sexp().get_dimnames())
                .arg(x.as_sexp().get_dimnames())
                .eval_base_as::<bool>()
                .unwrap()
        );
        let msg = result.get([1, 1]).unwrap_err().to_string();
        assert!(msg.contains("zero divisor (element 4)"), "{msg}");
        assert_eq!(result.get([0, 2]).unwrap(), 2.5);
    });
}

#[test]
fn try_zip_map_r_replays_bad_pairs_after_gc_and_preserves_na() {
    r_test_utils::with_r_thread(|| unsafe {
        let env = r("new.env()");
        let x = RVector::<Option<f64>>::try_from_sexp(r("c(2, 4, NA, 12)").get()).unwrap();
        let y = RVector::<Option<f64>>::try_from_sexp(r("c(2, 0, 1, 3)").get()).unwrap();
        let result = x
            .try_zip_map(&y, |a, b| match a.zip(b) {
                Some((_, 0.0)) => Err("zero divisor"),
                pair => Ok(pair.map(|(a, b)| a / b)),
            })
            .unwrap();
        sys::Rf_defineVar(sys::Rf_install(c"z".as_ptr()), result.as_sexp(), env.get());
        drop((x, y, result));
        let ok = OwnedProtect::new(
            r_eval_str(
                "gc(); first <- tryCatch(z[[2]], error = conditionMessage); gc();
             second <- tryCatch(z[[2]], error = conditionMessage);
             identical(first, second) && grepl('zero divisor', first) &&
             grepl('element 2', first) && identical(z[[3]], NA_real_) &&
             identical(z[[1]], 1) && identical(z[[4]], 4)",
                env.get(),
            )
            .unwrap(),
        );
        assert!(bool::try_from_sexp(ok.get()).unwrap());
    });
}

#[test]
fn indexed_chain_only_reads_the_requested_intersections() {
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| unsafe {
        let reads = Rc::new(Cell::new([0usize; 2]));
        let input = |side: usize| {
            let calls = reads.clone();
            (0..700).collect::<RVector<_>>().map(move |v| {
                let mut n = calls.get();
                n[side] += 1;
                calls.set(n);
                if side == 0 { v } else { -v }
            })
        };
        let left = input(0);
        let right = input(1);
        let joined = left.chain(&right).unwrap();
        assert_eq!(joined.len(), 1400);
        assert_eq!(reads.get(), [0, 0]);
        assert_eq!(joined.iter().nth(1399).unwrap().unwrap(), -699);
        assert_eq!(reads.replace([0, 0]), [0, 1]);
        assert_eq!(joined.try_copy(698..703).unwrap(), [698, 699, 0, -1, -2]);
        assert_eq!(reads.replace([0, 0]), [2, 3]);
        let block = joined.try_copy_to_r(400..1000).unwrap();
        assert_eq!(reads.replace([0, 0]), [300, 300]);
        assert_eq!(block.get(0).unwrap(), 400);
        assert_eq!(block.get(599).unwrap(), -299);
        for v in [&left, &right, &joined] {
            assert!(sys::DATAPTR_OR_NULL(v.as_sexp()).is_null());
        }
        let copy = RVector::<i32>::try_from_sexp(sys::Rf_duplicate(joined.as_sexp())).unwrap();
        drop((left, right, joined));
        sys::R_gc();
        assert_eq!(copy.get(700).unwrap(), 0);
        assert_eq!(reads.get(), [0, 1]);
    });
}

#[test]
fn indexed_chain_decodes_mixed_integer_storage_and_batches_absolute_errors() {
    r_test_utils::with_r_thread(|| {
        let ints = RVector::<Option<i32>>::try_from_sexp(r("c(a=1L,b=NA_integer_)").get()).unwrap();
        let doubles =
            RVector::<Option<i32>>::try_from_sexp(r("c(-2147483648, NA_real_, 5)").get()).unwrap();
        let joined = ints.chain(&doubles).unwrap();
        assert_eq!(
            Vec::try_from(&joined).unwrap(),
            [Some(1), None, Some(i32::MIN), None, Some(5)]
        );
        assert_eq!(
            joined.as_sexp().type_of(),
            miniextendr_api::SEXPTYPE::REALSXP
        );
        let bad = RVector::<Option<i32>>::try_from_sexp(r("c(2.5, 1, 1.5)").get()).unwrap();
        let result = bad.chain(&bad).unwrap().map(|n| n.unwrap_or_default());
        for error in [
            result.try_copy(1..5).unwrap_err(),
            result.try_copy_to_r(1..5).err().unwrap(),
        ] {
            let message = error.to_string();
            assert!(
                message.contains("precision loss (elements 3, 4)"),
                "{message}"
            );
        }
        assert_eq!(result.get(4).unwrap(), 1);
    });
}

#[test]
fn indexed_chain_skips_one_pass_prefixes_and_respects_later_writes() {
    r_test_utils::with_r_thread(|| unsafe {
        let left =
            RVector::<i32>::lazy_prefix(std::iter::from_fn(|| panic!("unused prefix")), 100_000)
                .unwrap();
        let right = (0..3).collect::<RVector<_>>().map(|n| n + 1);
        let joined = left.chain(&right).unwrap();
        assert_eq!(joined.try_copy(100_000..).unwrap(), [1, 2, 3]);
        *i32::dataptr_mut(right.as_sexp()) = 42;
        assert_eq!(joined.get(100_000).unwrap(), 42);
        let empty = std::iter::empty().collect::<RVector<i32>>();
        assert!(empty.chain(&empty).unwrap().is_empty());
        for result in [empty.chain(&right).unwrap(), right.chain(&empty).unwrap()] {
            assert_eq!(Vec::try_from(&result).unwrap(), [42, 2, 3]);
        }
        let repeated = right.chain(&right).unwrap();
        *i32::dataptr_mut(repeated.as_sexp()) = 9;
        assert_eq!(Vec::try_from(&repeated).unwrap(), [9, 2, 3, 42, 2, 3]);
        assert_eq!(right.get(0).unwrap(), 42);
    });
}

#[test]
fn indexed_chain_rejects_an_oversized_result_before_reading() {
    r_test_utils::with_r_thread(|| {
        let max = if usize::BITS > 32 {
            1u64 << 52
        } else {
            2_147_483_647
        };
        let x =
            RVector::lazy_prefix(std::iter::repeat(1i32), usize::try_from(max).unwrap()).unwrap();
        let one = std::iter::once(1i32).collect::<RVector<_>>();
        assert!(x.chain(&one).is_err());
    });
}

#[test]
fn repeated_self_pairs_read_each_requested_position_once() {
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| unsafe {
        let reads = Rc::new(Cell::new(0));
        let mut x = RVector::<i32>::try_from_sexp(r("1:1000").get())
            .unwrap()
            .map({
                let reads = reads.clone();
                move |v| {
                    reads.set(reads.get() + 1);
                    v
                }
            });
        for _ in 0..12 {
            x = x.zip_map(&x.clone(), |a, b| a + b).unwrap();
        }
        let result = x
            .try_zip_map(&x, |a, b| {
                if a == 4096 {
                    Err("first")
                } else {
                    Ok(f64::from(a + b))
                }
            })
            .unwrap();
        drop(x);
        sys::R_gc();
        assert_eq!(reads.get(), 0);
        assert_eq!(result.get(999).unwrap(), 8_192_000.0);
        assert_eq!(reads.replace(0), 1);
        let block = result.try_copy(19..619).unwrap();
        assert_eq!(reads.replace(0), 600);
        assert_eq!(block[0], 20.0 * 8192.0);
        assert_eq!(block[599], 619.0 * 8192.0);
        for _ in 0..2 {
            assert!(
                result
                    .get(0)
                    .unwrap_err()
                    .to_string()
                    .contains("first (element 1)")
            );
            assert_eq!(reads.replace(0), 1);
        }
        assert!(sys::DATAPTR_OR_NULL(result.as_sexp()).is_null());
    });
}

#[test]
fn shared_zip_preserves_both_diagnostics_and_distinct_slot_interpretations() {
    use miniextendr_api::IsNA;
    r_test_utils::with_r_thread(|| unsafe {
        let raw = RVector::<f64>::try_from_sexp(r("c(2, 1.5, NA_real_)").get())
            .unwrap()
            .map(std::convert::identity);
        let x = RVector::<Option<i32>>::try_from(&raw).unwrap();
        let same = x.zip_map(&x, |a, b| a.zip(b).map(|(i, j)| i + j)).unwrap();
        let mixed = raw.zip_map(&x, |a, b| a.is_na() && b.is_none()).unwrap();
        let msg = same.get(1).unwrap_err().to_string();
        for side in ["left", "right"] {
            assert!(
                msg.contains(&format!("{side} input: precision loss (element 2)")),
                "{msg}"
            );
        }
        let msg = mixed.get(1).unwrap_err().to_string();
        assert!(
            msg.contains("right input: precision loss (element 2)"),
            "{msg}"
        );
        assert!(!msg.contains("left input"), "{msg}");
        assert!(mixed.get(2).unwrap());
        assert_eq!(same.get(2).unwrap(), None);
        assert_eq!(same.get(0).unwrap(), Some(4));
        // Force and edit the shared input after both pairs were constructed.
        *f64::dataptr_mut(raw.as_sexp()) = 7.0;
        assert_eq!(same.get(0).unwrap(), Some(14));
    });
}

#[test]
fn zip_maps_read_only_requested_pairs_and_retain_both_sources() {
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| unsafe {
        let count = Rc::new(Cell::new((0, 0)));
        let left = RVector::<i32>::try_from_sexp(r("1:1000000").get())
            .unwrap()
            .map({
                let calls = count.clone();
                move |v| {
                    let (l, r) = calls.get();
                    calls.set((l + 1, r));
                    v
                }
            });
        let right = RVector::<f64>::try_from_sexp(r("as.double(1:1000000)").get())
            .unwrap()
            .map({
                let calls = count.clone();
                move |v| {
                    let (l, r) = calls.get();
                    calls.set((l, r + 1));
                    v * 0.5
                }
            });
        let short = [1; 2].into_iter().collect::<RVector<_>>();
        assert!(left.zip_map(&short, |a, b| a + b).is_err());
        let mapped = left.zip_map(&right, |a, b| f64::from(a) - b).unwrap();
        assert_eq!(count.get(), (0, 0));
        assert_eq!(mapped.get(999_999).unwrap(), 500_000.0);
        assert_eq!(count.get(), (1, 1));
        let values = mapped.try_copy(123..723).unwrap();
        assert_eq!(
            values,
            (124..=723).map(|i| f64::from(i) / 2.0).collect::<Vec<_>>()
        );
        assert_eq!(count.get(), (601, 601));
        for x in [left.as_sexp(), right.as_sexp(), mapped.as_sexp()] {
            assert!(sys::DATAPTR_OR_NULL(x).is_null());
        }
        drop((left, right));
        sys::R_gc();
        let duplicate = RVector::<f64>::try_from_sexp(sys::Rf_duplicate(mapped.as_sexp())).unwrap();
        assert!(duplicate.is_altrep());
        drop(mapped);
        sys::R_gc();
        assert_eq!(duplicate.get(1).unwrap(), 1.0);
        assert_eq!(count.get(), (602, 602));
        drop(duplicate);
        for _ in 0..5 {
            sys::R_gc();
        }
        assert_eq!(Rc::strong_count(&count), 1);
    });
}

#[test]
fn non_native_integer_reads_do_not_widen_a_missing_slot_to_a_number() {
    r_test_utils::with_r_thread(|| {
        let x = r("c(1L, NA_integer_, 3L, NA_integer_)");
        let wide = RVector::<i64>::try_from_sexp(x.get()).unwrap();
        assert_eq!(wide.get(0).unwrap(), 1);
        assert!(matches!(wide.get(1), Err(SexpError::Na(_))));
        let eager = Vec::<i64>::try_from_sexp(x.get()).unwrap_err();
        assert_eq!(
            Vec::try_from(&wide).unwrap_err().r_reason(false),
            eager.r_reason(false)
        );
        assert_eq!(
            wide.try_copy(2..).unwrap_err().r_reason(false),
            "NA is not allowed (element 4)"
        );
        assert_eq!(
            Vec::<Option<i64>>::try_from_sexp(x.get()).unwrap(),
            [Some(1), None, Some(3), None]
        );
        assert_eq!(
            RVector::<i32>::try_from_sexp(x.get())
                .unwrap()
                .get(1)
                .unwrap(),
            i32::R_NA
        );
        assert_eq!(
            i64::try_from_sexp(r("-2147483648").get()).unwrap(),
            -2147483648
        );
    });
}

#[test]
fn numeric_inputs_decode_mapped_storage_without_requesting_a_pointer() {
    use miniextendr_api::from_r::TryFromSexpCoerced;
    r_test_utils::with_r_thread(|| unsafe {
        let source = RVector::<i32>::try_from_sexp(r("1:600").get()).unwrap();
        let ints = source.map(|i| match i {
            256 | 514 => i32::R_NA,
            257 => -1,
            _ => i,
        });
        let x = ints.as_sexp();
        let eager = Vec::<u32>::try_from_sexp(x).unwrap_err().r_reason(false);
        assert!(eager.contains("elements 256, 514"), "{eager}");
        assert!(eager.contains("element 257"), "{eager}");
        let rooted = RVector::<u32>::try_from_sexp(x).unwrap();
        assert_eq!(Vec::try_from(&rooted).unwrap_err().r_reason(false), eager);
        assert_eq!(
            Vec::<Option<i64>>::try_from_sexp(x).unwrap()[255..258],
            [None, Some(-1), Some(258)]
        );
        let real = source.map(|i| if i == 257 { f64::R_NA } else { f64::from(i) });
        assert_eq!(
            Vec::<Option<i16>>::try_from_sexp(real.as_sexp()).unwrap()[255..258],
            [Some(256), None, Some(258)]
        );
        assert_eq!(
            Vec::<i32>::try_from_sexp_coerced(real.as_sexp()).unwrap()[256],
            i32::R_NA
        );
        let raw = source.map(|i| i.to_le_bytes()[0]);
        assert_eq!(
            Vec::<u16>::try_from_sexp(raw.as_sexp()).unwrap()[255..258],
            [0, 1, 2]
        );
        assert_eq!(
            Vec::<Option<u8>>::try_from_sexp(raw.as_sexp()).unwrap()[255],
            Some(0)
        );
        let logical = source.map(|i| (i != 257).then_some(i % 2 == 0));
        let x = logical.as_sexp();
        assert_eq!(
            Vec::<Option<bool>>::try_from_sexp(x).unwrap()[255..258],
            [Some(true), None, Some(true)]
        );
        assert_eq!(Vec::<Option<i16>>::try_from_sexp(x).unwrap()[256], None);
        assert_eq!(
            Vec::<bool>::try_from_sexp(x).unwrap_err().r_reason(false),
            "NA is not allowed (element 257)"
        );
        let flags = source.map(|i| if i == 257 { 2 } else { i % 2 });
        assert!(
            Vec::<bool>::try_from_sexp_coerced(flags.as_sexp())
                .unwrap_err()
                .r_reason(false)
                .contains("element 257")
        );
        for v in [
            ints.as_sexp(),
            real.as_sexp(),
            raw.as_sexp(),
            logical.as_sexp(),
            flags.as_sexp(),
            source.as_sexp(),
        ] {
            assert!(sys::DATAPTR_OR_NULL(v).is_null());
        }
        let f = r("factor('a')");
        assert!(Vec::<i64>::try_from_sexp(f.get()).is_err());
        assert!(Option::<i64>::try_from_sexp(f.get()).is_err());
    });
}

#[test]
fn eager_nullable_inputs_keep_their_type_contract_without_forcing_a_mapped_buffer() {
    use miniextendr_api::from_r::TryFromSexpCoerced;
    r_test_utils::with_r_thread(|| unsafe {
        let input = RVector::<i32>::try_from_sexp(r("1:600").get()).unwrap();
        let ints = input.map(|v| if v == 257 { i32::R_NA } else { v });
        let wide = input.map(|v| match v {
            256 => Some(i32::MIN),
            257 => None,
            _ => Some(v),
        });
        let x = wide.as_sexp();
        assert!(Vec::<Option<i32>>::try_from_sexp(x).is_err());
        assert!(Vec::<Option<i32>>::try_from_sexp(r("c(1,2)").get()).is_err());
        assert_eq!(
            Vec::<Option<i32>>::try_from_sexp(ints.as_sexp()).unwrap()[255..258],
            [Some(256), None, Some(258)]
        );
        assert_eq!(
            Vec::<Option<f64>>::try_from_sexp(x).unwrap()[255..258],
            [Some(f64::from(i32::MIN)), None, Some(258.0)]
        );
        let coerced = Vec::<Option<i32>>::try_from_sexp_coerced(x).unwrap();
        assert_eq!(coerced[255..258], [Some(i32::MIN), None, Some(258)]);
        assert_eq!(coerced, Vec::try_from(&wide).unwrap());
        for source in [x, ints.as_sexp(), input.as_sexp()] {
            assert!(sys::DATAPTR_OR_NULL(source).is_null());
        }
    });
}

#[test]
fn nullable_maps_do_not_scan_to_choose_storage_or_decode_unrequested_slots() {
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| unsafe {
        let count = Rc::new(Cell::new(0));
        let input = RVector::<Option<i32>>::try_from_sexp(r("1:1000000").get()).unwrap();
        let widened = input.map({
            let calls = count.clone();
            move |v| {
                calls.set(calls.get() + 1);
                match v {
                    Some(500) => None,
                    Some(501) => Some(i32::MIN),
                    other => other,
                }
            }
        });
        let ones = RVector::<Option<f64>>::try_from_sexp(r("1").get()).unwrap();
        let out = widened
            .zip_map(&ones, |a, b| a.zip(b).map(|(i, n)| f64::from(i) + n))
            .unwrap();
        assert_eq!(count.get(), 0);
        assert_eq!(out.get(999_999).unwrap(), Some(1_000_001.0));
        assert_eq!(count.get(), 1);
        let values = out.try_copy(123..723).unwrap();
        assert_eq!(values.len(), 600);
        assert_eq!(values[499 - 123], None);
        assert_eq!(values[500 - 123], Some(f64::from(i32::MIN) + 1.0));
        assert_eq!(count.get(), 601);
        for x in [input.as_sexp(), widened.as_sexp(), out.as_sexp()] {
            assert!(sys::DATAPTR_OR_NULL(x).is_null());
        }
    });
}

#[test]
fn nullable_logical_and_complex_maps_use_the_same_decoders_for_slots_and_regions() {
    r_test_utils::with_r_thread(|| {
        let x = RVector::<Option<bool>>::try_from_sexp(r("c(TRUE,NA,FALSE)").get()).unwrap();
        let logical = x.map(|v| v.map(RLogical::from));
        reads(
            logical.as_sexp(),
            &[Some(RLogical::TRUE), None, Some(RLogical::FALSE)],
        );
        let flags = logical.map(|v| v.map(|l| l == RLogical::TRUE));
        reads(flags.as_sexp(), &[Some(true), None, Some(false)]);
        let z = RVector::<Option<Rcomplex>>::try_from_sexp(r("c(1+2i, NA_complex_, 3+4i)").get())
            .unwrap();
        let masked = z
            .zip_map(&flags, |v, flag| v.filter(|_| flag == Some(true)))
            .unwrap();
        reads(
            masked.as_sexp(),
            &[Some(Rcomplex { r: 1.0, i: 2.0 }), None, None],
        );
    });
}

#[test]
fn nullable_real_maps_distinguish_missing_from_nan_in_both_operands() {
    r_test_utils::with_r_thread(|| {
        let a =
            RMatrix::<Option<f64>>::try_from_sexp(r("matrix(c(NA, NaN, 4, 9), 2)").get()).unwrap();
        let b =
            RMatrix::<Option<i32>>::try_from_sexp(r("matrix(c(1L, 2L, NA, 4L), 2)").get()).unwrap();
        let out = a
            .zip_map(&b, |v, n| v.zip(n).map(|(v, n)| v + f64::from(n)))
            .unwrap();
        assert_eq!(out.get([0, 0]).unwrap(), None);
        assert!(out.get([1, 0]).unwrap().unwrap().is_nan());
        let values = Vec::try_from(out.values()).unwrap();
        assert_eq!(values[0], None);
        assert!(values[1].unwrap().is_nan());
        assert_eq!(&values[2..], &[None, Some(13.0)]);
    });
}

#[test]
fn scalar_broadcast_reads_once_per_region_in_either_position() {
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| {
        let calls = Rc::new(Cell::new(0));
        let scalar = std::iter::once(42).collect::<RVector<_>>().map({
            let calls = calls.clone();
            move |x| {
                calls.set(calls.get() + 1);
                x
            }
        });
        let x = RVector::<i32>::try_from_sexp(r("1:600").get()).unwrap();
        let empty = std::iter::empty().collect::<RVector<i32>>();
        assert!(scalar.zip_map(&empty, |a, b| a + b).unwrap().is_empty());
        assert!(
            Vec::try_from(empty.zip_map(&scalar, |a, b| a + b).unwrap())
                .unwrap()
                .is_empty()
        );
        assert!(empty.zip_map(&x, |a, b| a + b).is_err());
        let left = scalar.zip_map(&x, |a, b| a - b).unwrap();
        let right = x.zip_map(&scalar, |a, b| a - b).unwrap();
        assert_eq!(calls.get(), 0);
        assert_eq!(left.get(599).unwrap(), -558);
        assert_eq!(right.get(599).unwrap(), 558);
        assert_eq!(left.try_copy(2..7).unwrap(), [39, 38, 37, 36, 35]);
        assert_eq!(right.try_copy(2..7).unwrap(), [-39, -38, -37, -36, -35]);
        assert_eq!(calls.get(), 4);
        assert_eq!(
            scalar
                .zip_map(&scalar, |a, b| a + b)
                .unwrap()
                .get(0)
                .unwrap(),
            84
        );
    });
}

#[test]
fn array_maps_preserve_rank_and_reject_flat_length_matches_before_reads() {
    r_test_utils::with_r_thread(|| {
        let cube = Altrep(1..13).with_dim::<i32, 3>([2, 2, 3]).unwrap();
        let other = Altrep(1..13)
            .with_dim::<i32, 3>([3, 2, 2])
            .unwrap()
            .map(|_| -> i32 { panic!("shape mismatch must not read") });
        assert!(cube.zip_map(&other, |a, b| a + b).is_err());
        let scaled = cube.map(|i| f64::from(i) * 2.0);
        let out = scaled.zip_map(&cube, |a, b| a + f64::from(b)).unwrap();
        assert_eq!(out.dims(), [2, 2, 3]);
        assert_eq!(out.get([0, 1, 1]).unwrap(), 21.0);
        assert!(out.values().is_altrep());
        let bare = RVector::<i32>::try_from_sexp(r("c(a = 1L, b = 2L)").get()).unwrap();
        let rank_one = bare.array::<1>().unwrap().map(|i| -i);
        assert!(rank_one.as_sexp().get_dim().is_nil());
        assert_eq!(rank_one.as_sexp().get_names(), bare.as_sexp().get_names());
        assert_eq!(rank_one.get([1]).unwrap(), -2);
        let explicit =
            RVector::<i32>::try_from_sexp(r("array(1:2, 2L, dimnames = list(c('x', 'y')))").get())
                .unwrap()
                .array::<1>()
                .unwrap();
        let paired = explicit.zip_map(&rank_one, |a, b| a + b).unwrap();
        assert!(!paired.as_sexp().get_dim().is_nil());
        assert_eq!(paired.as_sexp().get_names(), explicit.as_sexp().get_names());
        assert_eq!(Vec::try_from(paired.values()).unwrap(), [0, 0]);
    });
}

#[test]
fn chains_switch_to_a_middle_layers_buffer_even_after_composition() {
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| unsafe {
        let reads = Rc::new(Cell::new(0));
        let x = RVector::<f64>::try_from_sexp(r("as.double(1:600)").get()).unwrap();
        let mid = x.map({
            let calls = reads.clone();
            move |v| {
                calls.set(calls.get() + 1);
                v * 2.0
            }
        });
        let plus = mid.map(|v| v + 1.0);
        let diff = plus.zip_map(&mid, |a, b| a - b).unwrap().map(|v| v * v);
        let alias = RVector::<f64>::try_from_sexp(sys::Rf_duplicate(mid.as_sexp())).unwrap();
        let independent = alias.map(|v| v + 1.0);
        assert_eq!(diff.try_copy(1..599).unwrap(), vec![1.0; 598]);
        assert_eq!(reads.get(), 1196);
        assert!(sys::DATAPTR_OR_NULL(mid.as_sexp()).is_null());
        assert!(sys::DATAPTR_OR_NULL(plus.as_sexp()).is_null());
        let ptr = f64::dataptr_mut(mid.as_sexp());
        *ptr.add(300) = 80.0;
        let count = reads.get();
        assert_eq!(plus.get(300).unwrap(), 81.0);
        assert_eq!(plus.try_copy(299..302).unwrap(), [601.0, 81.0, 605.0]);
        let other = f64::dataptr_mut(plus.as_sexp());
        *other.add(300) = 83.0;
        sys::R_gc();
        assert_eq!(diff.get(300).unwrap(), 9.0);
        *ptr.add(300) = 78.0;
        assert_eq!(diff.try_copy(299..302).unwrap(), [1.0, 25.0, 1.0]);
        assert_eq!(reads.get(), count);
        assert_eq!(independent.get(300).unwrap(), 603.0);
    });
}

#[test]
fn chains_decode_the_intermediate_r_representation_before_the_next_transform() {
    r_test_utils::with_r_thread(|| {
        let x = RVector::<f64>::try_from_sexp(r("c(1, NA, NaN, 4)").get()).unwrap();
        let first = x.map(Some);
        let out = first.map(|slot| slot.unwrap_or(-1.0));
        let values = Vec::try_from(&out).unwrap();
        assert_eq!(values[1], -1.0);
        assert!(values[2].is_nan());
        assert_eq!(out.get(1).unwrap(), -1.0);
        let flags = x.map(|v| (!v.is_nan()).then_some(v > 1.0));
        let invert = flags.map(|v| v.map(|flag| !flag));
        reads(invert.as_sexp(), &[Some(true), None, None, Some(false)]);
        let z = x.map(|n| Rcomplex { r: n, i: 0.0 }).map(|z| z.r);
        assert!(z.get(2).unwrap().is_nan());
        assert_eq!(z.try_copy(3..4).unwrap(), [4.0]);
    });
}

#[test]
fn mapped_writable_buffer_is_private_and_authoritative() {
    r_test_utils::with_r_thread(|| unsafe {
        let source = RVector::<i32>::try_from_sexp(r("1:3").get()).unwrap();
        let first = source.map(|x| x + 1);
        let duplicate = RVector::<i32>::try_from_sexp(sys::Rf_duplicate(first.as_sexp())).unwrap();
        assert!(duplicate.is_altrep());
        assert!(sys::DATAPTR_OR_NULL(first.as_sexp()).is_null());
        let writer = i32::dataptr_mut(duplicate.as_sexp());
        *writer.add(1) = 77;
        sys::R_gc();
        assert_eq!(duplicate.get(1).unwrap(), 77);
        assert_eq!(Vec::try_from(duplicate.map(|x| x - 1)).unwrap(), [1, 76, 3]);
        assert_eq!(Vec::try_from(&first).unwrap(), [2, 3, 4]);
        assert_eq!(Vec::try_from(&source).unwrap(), [1, 2, 3]);
    });
}

#[test]
fn collection_uses_hints_only_for_storage_and_stops_at_first_none() {
    struct Hinted<I>(I, usize);
    impl<I: Iterator> Iterator for Hinted<I> {
        type Item = I::Item;
        fn size_hint(&self) -> (usize, Option<usize>) {
            (self.1, Some(self.1))
        }
        fn next(&mut self) -> Option<Self::Item> {
            self.0.next()
        }
    }
    r_test_utils::with_r_thread(|| {
        for hint in [0, 1, 3, 5] {
            let mut input = [Some(1), Some(i32::MIN), Some(3), None, Some(99)].into_iter();
            let iter = std::iter::from_fn(|| input.next().flatten());
            let v: RVector<i32> = Hinted(iter, hint).collect();
            assert_eq!(input.next(), Some(Some(99)));
            unsafe { sys::R_gc() };
            assert_eq!(Vec::try_from(&v).unwrap(), [1, i32::MIN, 3]);
        }
        for hint in [0, 1, 3, 7] {
            let strings = [Some(String::from("é")), None, Some(String::new())];
            let v: RVector<_> = Hinted(strings.clone().into_iter(), hint).collect();
            assert_eq!(Vec::try_from(&v).unwrap(), strings);
        }
        for values in [
            vec![],
            vec![None, Some(0)],
            vec![None, Some(i32::MAX), None],
            vec![Some(i32::MIN), None, Some(i32::MIN), Some(1)],
        ] {
            let expected = unsafe { OwnedProtect::new(values.clone().into_sexp()) };
            for hint in [0, 1, values.len(), 7] {
                let mut reads = 0;
                let v: RVector<_> = Hinted(values.iter().copied(), hint)
                    .inspect(|_| {
                        reads += 1;
                        unsafe { sys::R_gc() };
                    })
                    .collect();
                assert_eq!(reads, values.len());
                assert!(v.as_sexp().is_identical(expected.get()));
                assert_eq!(Vec::try_from(&v).unwrap(), values);
            }
        }
        let empty: RVector<i32> = std::iter::empty().collect();
        assert!(empty.is_empty());
        assert!((0..10).filter(|_| false).collect::<RVector<_>>().is_empty());
        let bits = [f64::R_NA, f64::NAN, -0.0, f64::INFINITY];
        for hint in [1, 4, 10] {
            let v = RVector::try_from_iter(Hinted(bits.into_iter(), hint)).unwrap();
            for (i, slot) in bits.iter().enumerate() {
                assert_eq!(v.get(i).unwrap().to_bits(), slot.to_bits());
            }
        }
    });
}

#[test]
fn collecting_nullable_integers_matches_eager_values_without_replaying() {
    r_test_utils::with_r_thread(|| {
        for period in [1, 2, 3, 17, 513, 8_192] {
            let values: Vec<_> = (0..4096)
                .map(|i| match i {
                    4095 => Some(i32::MIN),
                    _ if i % period == 0 || i % period == 1 => Some(i32::MIN),
                    _ if i % 4 == 0 => None,
                    _ => Some(i),
                })
                .collect();
            let expected = unsafe { OwnedProtect::new(values.clone().into_sexp()) };
            let mut reads = 0;
            let result: RVector<_> = values
                .into_iter()
                .filter(|_| true)
                .inspect(|_| reads += 1)
                .collect();
            assert_eq!(reads, 4096);
            assert!(result.as_sexp().is_identical(expected.get()));
        }
    });
}

#[test]
fn collecting_results_reports_every_output_position_without_replaying() {
    r_test_utils::with_r_thread(|| {
        let mut calls = 0;
        let selected = (0..1200).filter(|i| i % 2 == 0).map(|i| {
            calls += 1;
            match i {
                0 | 510 | 512 | 1198 => Err(SexpError::from("invalid slot")),
                _ => Ok(i),
            }
        });
        let Err(SexpError::Elements { index, .. }) = RVector::from_results(selected) else {
            panic!("expected a batched error, not a partial vector")
        };
        assert_eq!(calls, 600);
        assert_eq!(index, [1, 256, 257, 600]);
        let result = RVector::from_results([
            Err(SexpError::from("invalid slot")),
            Ok(Some(i32::MIN)),
            Ok(None),
            Err(SexpError::from("invalid slot")),
        ]);
        assert!(matches!(result, Err(SexpError::Elements { index, .. }) if index == [1, 4]));
        let x: RVector<i32> = (0..32).collect();
        let mapped = x.map(|i| i * 2);
        let y = RVector::from_results(mapped.iter().rev()).unwrap();
        assert!(unsafe { sys::DATAPTR_OR_NULL(mapped.as_sexp()) }.is_null());
        assert_eq!(y.get(0).unwrap(), 62);
        assert_eq!(y.get(31).unwrap(), 0);
    });
}

#[test]
fn generation_preserves_missing_bits_identity_and_all_error_indices() {
    r_test_utils::with_r_thread(|| {
        let expected = [f64::R_NA, f64::NAN, -0.0, f64::INFINITY];
        let values = expected.iter().copied().collect::<RVector<_>>();
        let raw = values.as_sexp();
        assert_eq!(values.clone().into_sexp(), raw);
        unsafe { sys::R_gc() };
        for (i, value) in expected.iter().enumerate() {
            assert_eq!(values.get(i).unwrap().to_bits(), value.to_bits());
        }
        let source = RVector::<Option<f64>>::try_from_sexp(raw).unwrap();
        assert_eq!(source.get(0).unwrap(), None);
        assert!(source.get(1).unwrap().unwrap().is_nan());

        let mut calls = 0;
        let result = RVector::from_results((0usize..30).map(|i| {
            calls += 1;
            if i % 2 == 0 {
                Err(SexpError::from("even index"))
            } else {
                Ok(1_i32)
            }
        }));
        assert_eq!(calls, 30);
        let Err(SexpError::Elements { index, .. }) = result else {
            panic!("expected a batched error, not a partial vector")
        };
        assert_eq!(index, (1..=30).step_by(2).collect::<Vec<_>>());
        let empty = RVector::<u8>::from_results(std::iter::empty()).unwrap();
        assert!(empty.is_empty());
        assert!(RVector::<u8>::try_from_iter((0..usize::MAX).map(|_| unreachable!())).is_err());
        let too_many = usize::try_from(isize::MAX).unwrap() / size_of::<Rcomplex>() + 1;
        assert!(RVector::<Rcomplex>::try_from_iter((0..too_many).map(|_| unreachable!())).is_err());
    });
}

#[test]
fn strings_and_lists_read_the_same_from_every_source() {
    r_test_utils::with_r_thread(|| {
        let text: Vec<String> = (1..=600).map(|i| i.to_string()).collect();
        let deferred = r("as.character(1:600)");
        assert!(deferred.get().is_altrep());
        let ordinary = unsafe { OwnedProtect::new(text.clone().into_sexp()) };
        for x in [&deferred, &ordinary] {
            reads(x.get(), &text);
            reads(wrapped(x.get()).get(), &text);
        }
        reads::<String>(r("character()").get(), &[]);
        let optional: Vec<_> = vec![Some("\u{3b1}".to_owned()), None, Some(String::new())];
        reads(r("c('\\u03b1', NA, '')").get(), &optional);

        let items = r("lapply(1:100, function(i) c(i, i))");
        for x in [items.get(), wrapped(items.get()).get()] {
            let v = RVector::<RObject>::try_from_sexp(x).unwrap();
            assert_eq!(v.len(), 100);
            for (i, item) in v.iter().enumerate() {
                let i = i32::try_from(i + 1).unwrap();
                let item = item.unwrap().vector::<i32>().unwrap();
                assert_eq!(Vec::try_from(&item).unwrap(), [i, i]);
            }
        }
        assert!(
            RVector::<RObject>::try_from_sexp(r("list()").get())
                .unwrap()
                .is_empty()
        );
    });
}

#[test]
fn deque_segments_are_lent_until_a_writable_pointer_is_exposed() {
    use std::collections::VecDeque;
    r_test_utils::with_r_thread(|| unsafe {
        let values = VecDeque::from([0, 1, 2, 3]);
        let start = values.as_slices().0.as_ptr();
        let x = RVector::try_from(values).unwrap();
        assert_eq!(x.try_with_slice(|part| part.as_ptr()).unwrap(), start);
        let mut ring = VecDeque::from([0, 1, 2, 3, 4, 5, 6, 7]);
        ring.rotate_left(2);
        let (a, b) = ring.as_slices();
        let addresses = (a.as_ptr(), b.as_ptr());
        let x = RVector::try_from(ring).unwrap();
        x.try_with_slices(|front, back| {
            assert_eq!((front.as_ptr(), back.as_ptr()), addresses);
            // A mutable request would call make_contiguous under these slices.
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    <VecDeque<i32> as AltVec>::dataptr(x.as_sexp(), true)
                }))
                .is_err()
            );
            sys::R_gc();
            assert_eq!(
                x.try_with_slices(|f, b| (f.as_ptr(), b.as_ptr())).unwrap(),
                addresses
            );
            assert_eq!(front, &[2, 3, 4, 5, 6, 7]);
            assert_eq!(back, &[0, 1]);
        })
        .unwrap();
        x.try_with_slice(|v| assert_eq!(v, &[2, 3, 4, 5, 6, 7, 0, 1]))
            .unwrap();
        assert!(sys::DATAPTR_OR_NULL(x.as_sexp()).is_null());
        let writer = i32::dataptr_mut(x.as_sexp());
        x.try_with_slices(|front, back| {
            assert_ne!(front.as_ptr(), writer.cast_const());
            assert!(back.is_empty());
            *writer = 42;
            assert_eq!(front[0], 2);
        })
        .unwrap();
        assert_eq!(x.try_with_slices(|front, _| front[0]).unwrap(), 42);
    });
}

#[test]
fn nullable_integer_ring_keeps_both_parts_and_respects_edits() {
    use std::collections::VecDeque;
    r_test_utils::with_r_thread(|| {
        for present in [7, i32::MIN] {
            let mut ring = VecDeque::from([Some(present), None, Some(3), Some(4)]);
            ring.rotate_left(2);
            let (a, b) = ring.as_slices();
            let addresses = (a.as_ptr(), b.as_ptr());
            let x = RVector::try_from(ring).unwrap();
            x.try_with_slices(|front, back| {
                assert_eq!((front.as_ptr(), back.as_ptr()), addresses);
                assert_eq!(front, &[Some(3), Some(4)]);
                assert_eq!(back, &[Some(present), None]);
            })
            .unwrap();
            assert_eq!(x.try_copy(1..4).unwrap(), [Some(4), Some(present), None]);
            if present == i32::MIN {
                x.as_sexp().set_real_elt(2, 6.0);
            } else {
                x.as_sexp().set_integer_elt(2, 6);
            }
            x.try_with_slices(|front, back| {
                assert!(back.is_empty());
                assert_eq!(front, &[Some(3), Some(4), Some(6), None]);
            })
            .unwrap();
        }
    });
}

#[test]
fn scoped_native_reads_borrow_until_a_writer_can_outlive_the_read() {
    r_test_utils::with_r_thread(|| unsafe {
        let values = vec![3, 7, 11];
        let original = values.as_ptr();
        let v = RVector::<i32>::try_from_sexp(Altrep(values).into_sexp()).unwrap();
        let x = v.as_sexp();
        assert_eq!(sys::DATAPTR_RO(x).cast::<i32>(), original);
        v.try_with_slice(|s| {
            assert_eq!(s.as_ptr(), original);
            sys::R_gc();
            assert_eq!(
                v.try_with_slice(|nested| nested.as_ptr()).unwrap(),
                original
            );
            assert_eq!(s, [3, 7, 11]);
        })
        .unwrap();
        // Asking for a writable pointer is enough. An edit may follow much later.
        let writer = i32::dataptr_mut(x);
        assert_eq!(writer.cast_const(), original);
        v.try_with_slice(|s| {
            assert_ne!(s.as_ptr(), original);
            *writer = 99;
            assert_eq!(s[0], 3);
        })
        .unwrap();
        assert_eq!(v.try_with_slice(|s| s[0]).unwrap(), 99);
        assert_eq!(i32::dataptr_mut(x), writer);

        let plain = RVector::<i32>::try_from_sexp(vec![1, 2].into_sexp()).unwrap();
        plain
            .try_with_slice(|s| {
                plain.as_sexp().set_integer_elt(0, 12);
                assert_eq!(s[0], 1);
            })
            .unwrap();
        assert_eq!(plain.get(0).unwrap(), 12);
    });
}

#[test]
fn scoped_read_conflicts_are_checked_and_unwinding_releases_the_owner() {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    r_test_utils::with_r_thread(|| unsafe {
        let v = RVector::<i32>::try_from_sexp(Altrep(vec![10, 20]).into_sexp()).unwrap();
        let x = v.as_sexp();
        let owner = miniextendr_api::altrep_data1_as::<Vec<i32>>(x).unwrap();
        {
            let _write = owner.borrow_mut();
            let error = v.try_with_slice(|_| unreachable!()).unwrap_err();
            assert!(error.to_string().contains("borrowed mutably"));
        }
        v.try_with_slice(|s| {
            // Same write request as R's trampoline, caught at the Rust boundary.
            assert!(
                catch_unwind(AssertUnwindSafe(|| <Vec<i32> as AltVec>::dataptr(x, true))).is_err()
            );
            assert_eq!(s, [10, 20]);
        })
        .unwrap();
        assert!(
            catch_unwind(AssertUnwindSafe(|| v.try_with_slice(|_| panic!("visitor")))).is_err()
        );
        owner.borrow_mut()[0] = 30;
        assert_eq!(v.try_with_slice(|s| s[0]).unwrap(), 30);
    });
}

#[test]
fn typed_owners_lend_without_materializing_or_detaching() {
    r_test_utils::with_r_thread(|| unsafe {
        let boxed = vec![1.25, 2.5].into_boxed_slice();
        let ptr = boxed.as_ptr();
        let v = RVector::<f64>::try_from_sexp(Altrep(boxed).into_sexp()).unwrap();
        assert_eq!(v.try_with_slice(|s| s.as_ptr()).unwrap(), ptr);
        let owner = std::rc::Rc::<[i32]>::from([5, 9]);
        let v = RVector::<i32>::try_from_sexp(Altrep(owner.clone()).into_sexp()).unwrap();
        assert_eq!(v.try_with_slice(|s| s.as_ptr()).unwrap(), owner.as_ptr());
        assert!(sys::DATAPTR_OR_NULL(v.as_sexp()).is_null());
        v.as_sexp().set_integer_elt(0, 11);
        assert_eq!(v.try_with_slice(|s| s[0]).unwrap(), 11);
        assert_eq!(owner[0], 5);
        let bytes = std::sync::Arc::<[u8]>::from([3, 4]);
        let v = RVector::<u8>::try_from_sexp(Altrep(bytes.clone()).into_sexp()).unwrap();
        assert_eq!(v.try_with_slice(|s| s.as_ptr()).unwrap(), bytes.as_ptr());
        assert!(sys::DATAPTR_OR_NULL(v.as_sexp()).is_null());

        let labels = vec![String::from("before"), String::from("other")];
        let original = labels.as_ptr();
        let v = RVector::<String>::try_from_sexp(Altrep(labels).into_sexp()).unwrap();
        v.try_with_slice(|s| {
            assert_eq!(s.as_ptr(), original);
            assert!(v.as_sexp().altrep_data2_raw().is_nil());
            v.as_sexp().set_string_elt(0, SEXP::charsxp("after"));
            assert_eq!(s[0], "before");
        })
        .unwrap();
        v.try_with_slice(|s| assert_eq!(s, ["after", "other"]))
            .unwrap();
        v.as_sexp().set_string_elt(0, SEXP::na_string());
        assert!(v.try_with_slice(|_| unreachable!()).is_err());
    });
}

#[test]
fn nullable_slices_observe_r_semantics_in_both_integer_representations() {
    r_test_utils::with_r_thread(|| {
        for present in [42, i32::MIN] {
            let values = vec![Some(present), None];
            let original = values.as_ptr();
            let v = RVector::<Option<i32>>::try_from_sexp(Altrep(values).into_sexp()).unwrap();
            v.try_with_slice(|s| {
                assert_eq!(s.as_ptr(), original);
                assert_eq!(s, [Some(present), None]);
            })
            .unwrap();
            if present == i32::MIN {
                v.as_sexp().set_real_elt(0, 4.0);
            } else {
                v.as_sexp().set_integer_elt(0, 4);
            }
            v.try_with_slice(|s| assert_eq!(s, [Some(4), None]))
                .unwrap();
        }
        let values = vec![Some(f64::R_NA), Some(f64::NAN), None];
        let v = RVector::<Option<f64>>::try_from_sexp(Altrep(values).into_sexp()).unwrap();
        v.try_with_slice(|s| {
            assert_eq!(s[0], None);
            assert!(s[1].unwrap().is_nan());
            assert_eq!(s[2], None);
        })
        .unwrap();
    });
}

/// R's own region accessor asks a wrapper for a buffer first, and since
/// R 4.6.2 the wrapper then duplicates the vector it shares.
#[test]
fn bulk_reads_leave_a_wrapped_compact_vector_compact() {
    r_test_utils::with_r_thread(|| unsafe {
        let x = r("structure(seq_len(100000L), tag = 'a')");
        let x = x.get();
        assert!(x.is_altrep());
        let compact = sys::R_altrep_data1(x);
        let v = RVector::<i32>::try_from_sexp(x).unwrap();
        assert_eq!(v.get(99_999).unwrap(), 100_000);
        assert_eq!(v.try_copy(50_000..50_002).unwrap(), [50_001, 50_002]);
        let small = v.try_copy_to_r(50_000..=50_001).unwrap();
        assert_eq!(Vec::try_from(&small).unwrap(), [50_001, 50_002]);
        let mut total = 0_i64;
        v.try_for_each_region(|block| {
            total += block.iter().copied().map(i64::from).sum::<i64>();
            Ok(())
        })
        .unwrap();
        assert_eq!(total, 5_000_050_000);
        assert_eq!(Vec::try_from(&v).unwrap().len(), 100_000);
        assert_eq!(v.try_with_slice(|s| s[99_999]).unwrap(), 100_000);
        let matrix = r("structure(seq_len(100000L), dim = c(50000L, 2L))");
        let column = RMatrix::<i32>::try_from_sexp(matrix.get())
            .unwrap()
            .column(1)
            .unwrap()
            .try_copy_to_r()
            .unwrap();
        assert_eq!(column.as_sexp().integer_elt(0), 50_001);
        for wrapper in [x, matrix.get()] {
            let inside = sys::R_altrep_data1(wrapper);
            assert!(inside.is_altrep() && sys::INTEGER_OR_NULL(inside).is_null());
        }
        assert_eq!(sys::R_altrep_data1(x), compact);
    });
}

// endregion

// region: Missing and invalid elements

#[test]
fn a_missing_element_a_nan_and_null_are_three_things() {
    r_test_utils::with_r_thread(|| {
        let x = r("c(NA, NaN, 1)");
        let v = RVector::<Option<f64>>::try_from_sexp(x.get()).unwrap();
        for values in [
            Vec::try_from(&v).unwrap(),
            v.iter().collect::<Result<_, _>>().unwrap(),
        ] {
            assert_eq!(values[0], None);
            assert!(values[1].unwrap().is_nan());
            assert_eq!(values[2], Some(1.0));
        }
        reads(
            r("c(NA, TRUE, FALSE)").get(),
            &[None, Some(true), Some(false)],
        );
        type Optional = Option<RVector<Option<f64>>>;
        assert!(Optional::try_from_sexp(SEXP::nil()).unwrap().is_none());
        assert_eq!(Optional::try_from_sexp(x.get()).unwrap().unwrap().len(), 3);
        assert!(RVector::<f64>::try_from_sexp(SEXP::nil()).is_err());
        let list = RVector::<RObject>::try_from_sexp(r("list(NULL, NA)").get()).unwrap();
        assert!(list.get(0).unwrap().is_null());
        assert!(!list.get(1).unwrap().is_null());
    });
}

#[test]
fn range_destinations_share_bounds_but_not_storage_or_attributes() {
    use std::ops::Bound::{Excluded, Unbounded};
    r_test_utils::with_r_thread(|| {
        let x = r("structure(c(1L, 2L, 3L, NA_integer_), dim=c(2L,2L), tag='source')");
        let v = RVector::<i32>::try_from_sexp(x.get()).unwrap();
        let all = v.try_copy_to_r(..).unwrap();
        assert!(all.as_sexp().get_dim().is_nil());
        assert_ne!(all.as_sexp(), v.as_sexp());
        assert_eq!(all.try_copy(..).unwrap(), [1, 2, 3, i32::MIN]);
        assert_eq!(v.try_copy(..=1).unwrap(), [1, 2]);
        assert_eq!(v.try_copy((Excluded(1), Unbounded)).unwrap(), [3, i32::MIN]);
        assert_eq!(
            Vec::try_from(v.try_copy_to_r(2..).unwrap()).unwrap(),
            [3, i32::MIN]
        );
        assert!(v.try_copy_to_r(4..).unwrap().is_empty());
        assert!(v.try_copy_to_r(..=usize::MAX).is_err());
        assert!(v.try_copy((Excluded(usize::MAX), Unbounded)).is_err());
        assert!(v.try_copy_to_r(..5).is_err());
        assert!(v.try_copy_to_r(v.len()..1).is_err());
        let decoded = RVector::<i8>::try_from_sexp(x.get()).unwrap();
        assert_eq!(decoded.try_copy(..3).unwrap(), [1, 2, 3]);
        assert!(decoded.try_copy(..).is_err());
    });
}

#[test]
fn a_range_reports_every_invalid_position_as_r_numbers_it() {
    r_test_utils::with_r_thread(|| {
        let x = r("c(NA, TRUE, NA, FALSE, NA)");
        let flags = RVector::<bool>::try_from_sexp(x.get()).unwrap();
        // One bad element does not stop a read of another.
        assert!(flags.get(1).unwrap());
        assert!(flags.get(2).is_err());
        assert_eq!(flags.try_copy(3..4).unwrap(), [false]);
        let message = flags.try_copy(1..5).unwrap_err().to_string();
        assert!(message.contains("elements 3, 5"), "{message}");

        let x = r("c('a', NA, 'b', NA)");
        let text = RVector::<String>::try_from_sexp(x.get()).unwrap();
        let message = Vec::try_from(&text).unwrap_err().to_string();
        assert!(message.contains("elements 2, 4"), "{message}");
    });
}

/// `Option<i32>` also reads a double vector: R has no integer for
/// `i32::MIN`, so an optional integer column holding it widens (#2722).
#[test]
fn optional_integers_read_the_widened_minimum() {
    r_test_utils::with_r_thread(|| {
        let expected = [Some(i32::MIN), None, Some(i32::MAX), Some(-1)];
        reads(r("c(-2147483648, NA, 2147483647, -1)").get(), &expected);
        reads(r("c(NA, 2147483647L)").get(), &[None, Some(i32::MAX)]);
        let lazy = Altrep(vec![-2_147_483_648.0, f64::R_NA]).into_sexp();
        reads(lazy, &[Some(i32::MIN), None]);

        let x = r("c(1, 1.5, 2147483648, NaN, -2147483649, Inf)");
        let v = RVector::<Option<i32>>::try_from_sexp(x.get()).unwrap();
        assert_eq!(v.get(0).unwrap(), Some(1));
        for i in 1..6 {
            assert!(v.get(i).is_err(), "{i}");
        }
        let message = Vec::try_from(&v).unwrap_err().to_string();
        for position in 2..=6 {
            assert!(message.contains(&position.to_string()), "{message}");
        }
        // Positions count from the start of the vector, not of a block.
        let mut values = vec![1.0; 700];
        (values[299], values[599]) = (0.5, f64::NAN);
        let x = unsafe { OwnedProtect::new(Altrep(values).into_sexp()) };
        let v = RVector::<Option<i32>>::try_from_sexp(x.get()).unwrap();
        for (range, positions) in [
            (0..700, [true; 2]),
            (290..310, [true, false]),
            (598..700, [false, true]),
        ] {
            let message = v.try_copy(range).unwrap_err().to_string();
            let named = ["element 300", "element 600"].map(|position| message.contains(position));
            assert_eq!(named, positions, "{message}");
        }
        assert_eq!(v.try_copy(300..599).unwrap(), vec![Some(1); 299]);
        assert!(RVector::<Option<i32>>::try_from_sexp(r("'1'").get()).is_err());
        assert!(RVector::<i32>::try_from_sexp(r("1").get()).is_err());
        assert!(RVector::<Option<i32>>::try_from_sexp(r("factor('a')").get()).is_err());
    });
}

/// What Rust returns lazily, the same element type reads back.
#[test]
fn lazy_optional_output_round_trips() {
    r_test_utils::with_r_thread(|| {
        macro_rules! check {
            ($($values:expr),+ $(,)?) => {$({
                let values = $values;
                let x = unsafe { OwnedProtect::new(Altrep(values.clone()).into_sexp()) };
                assert!(x.get().is_altrep());
                reads(x.get(), &values);
            })+};
        }
        check!(
            vec![Some(1_i32), None, Some(i32::MAX)],
            // No R integer holds this one, so the vector is a double.
            vec![Some(i32::MIN), None, Some(7)],
            vec![Some(1.5_f64), None, Some(-0.0)],
            vec![Some(true), None, Some(false)],
            vec![Some("a".to_owned()), None, Some(String::new())],
        );
    });
}

// endregion

// region: Providers

#[test]
fn bounded_scan_can_reenter_r_or_stop_early() {
    r_test_utils::with_r_thread(|| {
        let x = Altrep((0_i32..600).collect::<Vec<_>>()).into_sexp();
        let v = RVector::<i32>::try_from_sexp(x).unwrap();
        let mut seen = Vec::new();
        v.try_for_each_region(|chunk| {
            unsafe { sys::R_gc() };
            assert_eq!(chunk[0], v.get(seen.len())?);
            seen.extend_from_slice(chunk);
            Ok(())
        })
        .unwrap();
        assert_eq!(seen, (0..600).collect::<Vec<_>>());
        let mut visited = 0;
        assert!(
            v.try_for_each_region(|chunk| {
                visited += chunk.len();
                Err(SexpError::InvalidValue("stop".into()))
            })
            .is_err()
        );
        assert!(visited > 0 && visited < v.len());
    });
}

#[test]
fn zip_fold_reads_only_the_two_columns_in_blocks_and_stops_on_reducer_error() {
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| {
        let reads = Rc::new([Cell::new(0), Cell::new(0)]);
        let [x, y] = [0, 1].map(|j| {
            let reads = reads.clone();
            RVector::indexed_fn(600, move |i| {
                reads[j].set(reads[j].get() + 1);
                i32::try_from(i + j).unwrap()
            })
            .unwrap()
        });
        let mut visited = Vec::new();
        let err = x
            .try_zip_fold(&y, (), |(), a, b| {
                visited.push((a, b));
                if a == 2 {
                    Err(SexpError::InvalidValue("stop".into()))
                } else {
                    Ok(())
                }
            })
            .unwrap_err();
        assert!(err.to_string().contains("stop"));
        assert_eq!(visited, [(0, 1), (1, 2), (2, 3)]);
        assert_eq!(reads.each_ref().map(|n| n.replace(0)), [256, 256]);
        let squares = x
            .try_zip_fold(&x.clone(), 0, |acc, a, b| Ok(acc + a * b))
            .unwrap();
        assert_eq!(squares, (0..600).map(|i| i * i).sum::<i32>());
        assert_eq!(reads.each_ref().map(Cell::get), [600, 0]);
        assert!(unsafe { sys::DATAPTR_OR_NULL(x.as_sexp()).is_null() });
    });
}

#[test]
fn zip_fold_checks_shape_first_and_broadcasts_once_across_blocks() {
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| {
        let reads = Rc::new(Cell::new(0));
        let counted = |n| {
            let reads = reads.clone();
            RVector::indexed_fn(n, move |_| {
                reads.set(reads.get() + 1);
                2.0
            })
            .unwrap()
        };
        let scalar = counted(1);
        let empty = counted(0);
        assert_eq!(
            empty
                .try_zip_fold(&scalar, 7, |_, _, _| unreachable!())
                .unwrap(),
            7
        );
        assert!(
            counted(2)
                .try_zip_fold(&counted(3), (), |_, _, _| unreachable!())
                .is_err()
        );
        assert_eq!(reads.get(), 0);
        let x = RVector::<Option<i32>>::try_from_sexp(r("c(1:256, NA_integer_, 258:513)").get())
            .unwrap();
        let diff = |mut out: Vec<_>, a: Option<i32>, b: f64| {
            out.push(a.map(|a| f64::from(a) - b));
            Ok(out)
        };
        let xs = x.try_zip_fold(&scalar, Vec::new(), diff).unwrap();
        let ys = scalar
            .try_zip_fold(&x, Vec::new(), |v, b, a| diff(v, a, b))
            .unwrap();
        assert_eq!(reads.get(), 2);
        assert_eq!(xs, ys);
        assert_eq!(xs.len(), 513);
        assert_eq!(&xs[255..258], &[Some(254.), None, Some(256.)]);
        assert_eq!(xs[512], Some(511.));
    });
}

#[test]
fn zip_fold_batches_both_sides_without_resuming_or_replaying_failed_blocks() {
    r_test_utils::with_r_thread(|| {
        let left = RVector::try_indexed_fn(600, |i| {
            if i == 280 || i == 515 {
                Err("invalid left")
            } else {
                Ok(3_i32)
            }
        })
        .unwrap();
        let right = RVector::<Option<i32>>::try_from_sexp(
            r("replace(as.double(1:600), c(281, 600), 0.5)").get(),
        )
        .unwrap();
        let mut calls = 0;
        let msg = left
            .try_zip_fold(&right, (), |(), _, _| {
                calls += 1;
                Ok(())
            })
            .unwrap_err()
            .to_string();
        assert_eq!(calls, 256);
        for reason in [
            "left input: invalid left (elements 281, 516)",
            "right input: precision loss (elements 281, 600)",
        ] {
            assert!(msg.contains(reason), "{msg}");
        }
        let bad = RVector::<Option<i32>>::try_from_sexp(r("0.5").get()).unwrap();
        let msg = bad
            .try_zip_fold(
                &(0..2).collect::<RVector<i32>>(),
                (),
                |_, _, _| unreachable!(),
            )
            .unwrap_err()
            .to_string();
        assert!(
            msg.contains("left input: precision loss (elements 1, 2)"),
            "{msg}"
        );
    });
}

#[test]
fn zip_fold_reports_a_failed_scalar_at_every_position_with_one_read() {
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| {
        let reads = Rc::new(Cell::new(0));
        let scalar = RVector::try_indexed_fn(1, {
            let reads = reads.clone();
            move |_| {
                reads.set(reads.get() + 1);
                Err::<i32, _>("missing rate")
            }
        })
        .unwrap();
        let x = (0..513).collect::<RVector<i32>>();
        let err = x
            .try_zip_fold(&scalar, (), |_, _, _| unreachable!())
            .unwrap_err();
        assert_eq!(reads.get(), 1);
        assert!(err.to_string().contains("right input: missing rate"));
        let SexpError::Elements { index, .. } = err else {
            panic!("expected batched positions")
        };
        assert_eq!(index, (1..=513).collect::<Vec<_>>());
    });
}

#[test]
fn zip_fold_distinguishes_decoders_and_reads_published_storage() {
    r_test_utils::with_r_thread(|| {
        let x = RVector::<i32>::try_from_sexp(r("c(1L, NA_integer_, 3L)").get()).unwrap();
        let y = RVector::<Option<i32>>::try_from(&x).unwrap();
        assert_eq!(x.as_sexp(), y.as_sexp());
        let mut seen = Vec::new();
        x.try_zip_fold(&y, (), |(), a, b| {
            seen.push((a, b));
            Ok(())
        })
        .unwrap();
        assert_eq!(seen, [(1, Some(1)), (i32::MIN, None), (3, Some(3))]);
        let xs = (0..513).collect::<RVector<_>>().map(|_| 1.0);
        let ys = (0..513).collect::<RVector<_>>().map(|_| 2.0);
        let mut calls = 0;
        let dot = xs
            .try_zip_fold(&ys, 0.0, |acc, a, b| {
                if calls == 0 {
                    // The first block is private. The next one must observe R's edits.
                    unsafe {
                        let ptr = f64::dataptr_mut(ys.as_sexp());
                        *ptr.add(1) = 8.0;
                        *ptr.add(256) = 9.0;
                        sys::R_gc();
                    }
                }
                calls += 1;
                Ok(acc + a * b)
            })
            .unwrap();
        assert_eq!(dot, 513.0 * 2.0 + 7.0);
        assert_eq!(calls, 513);
        assert_eq!(ys.get(1).unwrap(), 8.0);
    });
}

#[test]
fn fold_moves_the_accumulator_and_decodes_nullable_storage_in_order() {
    r_test_utils::with_r_thread(|| {
        let empty = std::iter::empty().collect::<RVector<i32>>();
        assert_eq!(empty.try_fold(42, |_, _| unreachable!()).unwrap(), 42);
        let ints = RVector::<Option<i32>>::try_from_sexp(r("c(1:256, NA_integer_, 258:513)").get())
            .unwrap();
        let expected = Vec::try_from(&ints).unwrap();
        let widened = ints.map(|x| x.or(Some(i32::MIN)));
        for (input, missing) in [(&ints, None), (&widened, Some(i32::MIN))] {
            let out = input
                .try_fold(Vec::new(), |mut acc, v| {
                    if acc.len() == 256 {
                        unsafe { sys::R_gc() };
                        assert_eq!(v, input.get(256)?);
                    }
                    acc.push(v);
                    Ok(acc)
                })
                .unwrap();
            assert_eq!(out.len(), 513);
            assert_eq!(&out[..256], &expected[..256]);
            assert_eq!(&out[257..], &expected[257..]);
            assert_eq!(out[256], missing);
        }
        assert!(unsafe { sys::DATAPTR_OR_NULL(widened.as_sexp()).is_null() });
    });
}

#[test]
fn decoded_blocks_collect_producer_and_conversion_errors_without_replay() {
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| {
        let reads = Rc::new(Cell::new(0));
        let x = RVector::try_indexed_fn(801, {
            let reads = reads.clone();
            move |i| {
                reads.set(reads.get() + 1);
                match i {
                    1 | 260 | 261 | 519 | 799 => Err("unavailable"),
                    20 | 600 => Ok(200),
                    _ => Ok(1),
                }
            }
        })
        .unwrap();
        let optional = RVector::<Option<i32>>::try_from(&x).unwrap();
        let narrow = RVector::<i8>::try_from(&x).unwrap();
        let msg = optional.try_copy(5..700).unwrap_err().to_string();
        assert!(
            msg.contains("unavailable (elements 261, 262, 520)"),
            "{msg}"
        );
        assert_eq!(reads.replace(0), 695);
        let msg = narrow.try_copy(5..700).unwrap_err().to_string();
        assert!(
            msg.contains("unavailable (elements 261, 262, 520)"),
            "{msg}"
        );
        assert!(msg.contains("21, 601"), "{msg}");
        assert_eq!(reads.replace(0), 695);
        let mut visited = 0;
        let msg = optional
            .filter(|v| {
                assert!(v.is_some());
                visited += 1;
                true
            })
            .err()
            .unwrap()
            .to_string();
        assert!(msg.contains("elements 2, 261, 262, 520, 800"), "{msg}");
        assert_eq!(visited, 796);
        assert_eq!(reads.get(), 801);
        assert_eq!(optional.get(20).unwrap(), Some(200));
        assert!(unsafe { sys::DATAPTR_OR_NULL(x.as_sexp()) }.is_null());
    });
}

#[test]
fn fold_reports_later_producer_errors_but_never_visits_a_failed_block() {
    r_test_utils::with_r_thread(|| {
        let x = RVector::try_indexed_fn(900, |i| match i {
            270 | 816 => Err("unavailable"),
            512 => Ok(0.5),
            _ => Ok(1.0),
        })
        .unwrap();
        let values = RVector::<Option<i32>>::try_from(&x).unwrap();
        let mut visited = 0;
        let msg = values
            .try_fold(Vec::new(), |mut acc, v| {
                visited += 1;
                acc.push(v);
                Ok(acc)
            })
            .unwrap_err()
            .to_string();
        assert_eq!(visited, 256);
        assert!(
            msg.contains("elements 271, 817") && msg.contains("513"),
            "{msg}"
        );
        assert_eq!(values.get(898).unwrap(), Some(1));
    });
}

#[test]
fn fold_collects_invalid_slots_without_resuming_the_reducer() {
    r_test_utils::with_r_thread(|| {
        let data = r("replace(as.double(1:514), c(256L, 257L, 513L), 1.5)");
        let x = RVector::<Option<i32>>::try_from_sexp(data.get()).unwrap();
        let mut calls = 0;
        let err = x
            .try_fold((), |(), _| {
                calls += 1;
                Ok(())
            })
            .unwrap_err()
            .to_string();
        assert_eq!(calls, 255);
        assert!(err.contains("elements 256, 257, 513"), "{err}");
    });
}

#[test]
fn fold_stops_after_the_current_block_but_iterator_stops_at_one_element() {
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| {
        let reads = Rc::new(Cell::new(0));
        let x = RVector::<i32>::try_from_sexp(r("1:600").get())
            .unwrap()
            .map({
                let reads = reads.clone();
                move |i| {
                    reads.set(reads.get() + 1);
                    i
                }
            });
        let mut visited = Vec::new();
        let mut fold = |(), i| {
            visited.push(i);
            if i == 3 {
                Err(SexpError::InvalidValue("stop".into()))
            } else {
                Ok(())
            }
        };
        assert!(x.try_fold((), &mut fold).is_err());
        assert_eq!(reads.replace(0), 256);
        assert!(x.iter().try_fold((), |(), v| fold((), v?)).is_err());
        assert_eq!(reads.get(), 3);
        assert_eq!(visited, [1, 2, 3, 1, 2, 3]);
        assert!(unsafe { sys::DATAPTR_OR_NULL(x.as_sexp()).is_null() });
    });
}

#[test]
fn reduce_projected_maps_in_r_and_rust_without_requesting_a_pointer() {
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| unsafe {
        let reads = Rc::new(Cell::new(0));
        let source = (0..1200).collect::<RVector<_>>().map({
            let reads = reads.clone();
            move |i| {
                reads.set(reads.get() + 1);
                f64::from(i)
            }
        });
        let selected = source.project(|i| i.rev().step_by(2)).unwrap();
        let x = selected.map(|v| v + 1.0);
        let expected = 600.0 * 601.0;
        assert_eq!(x.try_fold(0.0, |sum, v| Ok(sum + v)).unwrap(), expected);
        assert_eq!(reads.replace(0), 600);
        for (op, value) in [("sum", expected), ("min", 2.0), ("max", 1200.0)] {
            let result = RCall::new(op)
                .arg(x.as_sexp())
                .eval_base_as::<f64>()
                .unwrap();
            assert_eq!(result, value);
            assert_eq!(reads.replace(0), 600);
        }
        assert!(
            !RCall::new("anyNA")
                .arg(x.as_sexp())
                .eval_base_as::<bool>()
                .unwrap()
        );
        assert_eq!(reads.get(), 600);
        for v in [&source, &selected, &x] {
            assert!(sys::DATAPTR_OR_NULL(v.as_sexp()).is_null());
        }
    });
}

/// Claims to have filled more slots than it was asked for.
#[derive(miniextendr_api::AltrepInteger)]
#[altrep(manual, no_lowlevel, class = "OversizedRegions")]
struct OversizedRegions;

impl AltrepLength for OversizedRegions {
    fn length(_: SEXP) -> R_xlen_t {
        10
    }
}
impl AltVec for OversizedRegions {}
impl AltInteger for OversizedRegions {
    const HAS_ELT: bool = true;
    fn elt(_: SEXP, i: R_xlen_t) -> i32 {
        i32::try_from(i).unwrap()
    }
    const HAS_GET_REGION: bool = true;
    fn get_region(_: SEXP, _: R_xlen_t, n: R_xlen_t, _: &mut [i32]) -> R_xlen_t {
        n + 1
    }
}
miniextendr_api::impl_inferbase_integer!(OversizedRegions);

#[test]
fn a_provider_that_claims_too_much_is_refused() {
    r_test_utils::with_r_thread(|| {
        let x = unsafe { OwnedProtect::new(OversizedRegions.into_sexp()) };
        let v = RVector::<i32>::try_from_sexp(x.get()).unwrap();
        assert_eq!(v.get(9).unwrap(), 9);
        // Decoded elements are copied by region too, not one read each.
        let optional = RVector::<Option<i32>>::try_from_sexp(x.get()).unwrap();
        assert_eq!(optional.get(9).unwrap(), Some(9));
        for message in [
            optional
                .try_fold((), |(), _| unreachable!())
                .unwrap_err()
                .to_string(),
            Vec::try_from(&optional).unwrap_err().to_string(),
            v.try_copy(0..4).unwrap_err().to_string(),
            v.try_copy_to_r(..4).err().unwrap().to_string(),
            v.try_for_each_region(|_| Ok(())).unwrap_err().to_string(),
            Vec::try_from(&v).unwrap_err().to_string(),
            v.try_with_slice(|_| unreachable!())
                .unwrap_err()
                .to_string(),
        ] {
            assert!(message.contains("values for a request of"), "{message}");
        }
    });
}

/// A provider may hand out a fresh object at every read and keep none of them.
#[test]
fn uncached_children_outlive_their_list() {
    r_test_utils::with_r_thread(|| {
        let v = RVector::<RObject>::try_from_sexp(crate::rooted_lists::TransientList.into_sexp())
            .unwrap();
        let children = Vec::try_from(&v).unwrap();
        let first = v.get(0).unwrap().vector::<i32>().unwrap();
        drop(v);
        for _ in 0..3 {
            unsafe { sys::R_gc() };
            for _ in 0..1_000 {
                vec![-1_i32, -1].into_sexp();
            }
        }
        assert_eq!(Vec::try_from(&first).unwrap(), [0, 10]);
        for (i, child) in children.iter().enumerate() {
            let i = i32::try_from(i).unwrap();
            let child = child.vector::<i32>().unwrap();
            assert_eq!(Vec::try_from(&child).unwrap(), [i, i + 10]);
        }

        let x = unsafe { OwnedProtect::new(crate::rooted_strings::TransientStrings.into_sexp()) };
        let text = RVector::<String>::try_from_sexp(x.get()).unwrap();
        assert!(text.get(0).unwrap().starts_with("borrowed-"));
        assert_eq!(Vec::try_from(&text).unwrap().len(), 1);
    });
}

// endregion

// region: Shape is independent of storage

#[test]
fn indexed_source_iteration_borrows_and_skips_without_r() {
    struct Counted<'a>(&'a std::cell::Cell<usize>);
    impl IndexedSource for Counted<'_> {
        type Item = usize;
        fn len(&self) -> usize {
            1_000_000
        }
        fn get(&self, i: usize) -> usize {
            self.0.set(self.0.get() + 1);
            i
        }
    }
    let calls = std::cell::Cell::new(0);
    let source = Counted(&calls);
    let mut it = source.iter();
    assert_eq!(it.clone().count(), source.len());
    assert_eq!(it.clone().nth(usize::MAX), None);
    assert_eq!(calls.get(), 0);
    assert_eq!(it.clone().last(), Some(999_999));
    assert_eq!(it.nth(999_990), Some(999_990));
    assert_eq!(it.nth_back(5), Some(999_994));
    assert_eq!(it.len(), 3);
    assert_eq!(calls.get(), 3);
    assert_eq!(it.rev().collect::<Vec<_>>(), [999_993, 999_992, 999_991]);
    assert_eq!(calls.get(), 6);
}

#[test]
fn rows_and_columns_skip_without_reading_and_keep_empty_axes() {
    r_test_utils::with_r_thread(|| {
        let reads = std::rc::Rc::new(std::cell::Cell::new(0));
        let calls = reads.clone();
        let m = RMatrix::indexed_fn([1_000_000, 3], move |[r, c]| {
            calls.set(calls.get() + 1);
            i32::try_from(r + c).unwrap()
        })
        .unwrap();
        let mut rows = m.rows();
        assert_eq!(rows.clone().count(), 1_000_000);
        assert!(rows.clone().nth(usize::MAX).is_none());
        let last = rows.nth(999_999).unwrap();
        let mut columns = m.columns();
        let right = columns.next_back().unwrap();
        assert_eq!(columns.len(), 2);
        assert_eq!(reads.get(), 0);
        assert_eq!(last.get(2).unwrap(), 1_000_001);
        assert_eq!(right.get(999_999).unwrap(), 1_000_001);
        assert_eq!(reads.get(), 2);
        assert!(rows.next().is_none() && rows.next_back().is_none());
        for shape in [[0, 0], [3, 0], [0, 3]] {
            let m = RMatrix::<i32>::indexed_fn(shape, |_| unreachable!()).unwrap();
            assert_eq!(m.rows().len(), shape[0]);
            assert_eq!(m.columns().len(), shape[1]);
            assert!(m.rows().chain(m.columns()).all(|axis| axis.is_empty()));
        }
    });
}

#[test]
fn rooted_matrix_axes_read_only_selected_cells_and_detach_on_edit() {
    r_test_utils::with_r_thread(|| {
        let reads = std::rc::Rc::new(std::cell::Cell::new(0));
        let calls = reads.clone();
        let m = RMatrix::indexed_fn([7, 600], move |[r, c]| {
            calls.set(calls.get() + 1);
            i32::try_from(r + 7 * c).unwrap()
        })
        .unwrap();
        let row: RVector<_> = m.row(3).unwrap().into();
        let mut col = RVector::from(m.column(599).unwrap());
        assert_eq!(reads.get(), 0);
        assert!(row.is_altrep() && col.is_altrep());
        drop(m);
        unsafe { sys::R_gc() };
        assert_eq!(row.get(599).unwrap(), 4196);
        assert_eq!(reads.replace(0), 1);
        let expected: Vec<_> = (23..536).map(|i| 3 + i * 7).collect();
        assert_eq!(row.try_copy(23..536).unwrap(), expected);
        assert_eq!(reads.replace(0), 513);
        assert_eq!(
            Vec::try_from(&col).unwrap(),
            (4193..4200).collect::<Vec<_>>()
        );
        assert_eq!(reads.get(), 7);
        for v in [&row, &col] {
            assert!(unsafe { sys::DATAPTR_OR_NULL(v.as_sexp()) }.is_null());
            assert!(v.as_sexp().get_dim().is_nil());
            assert!(v.as_sexp().get_names().is_nil());
        }
        col.update(|x| x + 1).unwrap();
        assert_eq!(col.get(3).unwrap(), 4197);
        assert_eq!(row.get(599).unwrap(), 4196);
    });
}

#[test]
fn rooted_matrix_axes_take_the_varying_labels_even_when_both_strides_are_one() {
    r_test_utils::with_r_thread(|| {
        let m = RMatrix::<Option<String>>::try_from_sexp(
            r("matrix(c('a', NA_character_), 1, dimnames=list('r', c('x','y')))").get(),
        )
        .unwrap();
        let row = RVector::from(m.row(0).unwrap());
        let col = RVector::from(m.column(1).unwrap());
        drop(m);
        unsafe { sys::R_gc() };
        assert_eq!(row.as_sexp().get_names().string_elt(1), SEXP::charsxp("y"));
        assert!(col.as_sexp().get_names().is_nil()); // two possible labels
        let unnamed =
            RMatrix::<i32>::try_from_sexp(r("matrix(1L,1,1,dimnames=list(NULL,NULL))").get())
                .unwrap();
        assert!(
            RVector::from(unnamed.row(0).unwrap())
                .as_sexp()
                .get_names()
                .is_nil()
        );
        for (labels, expected) in [("NULL,c('a','b')", "b"), ("'r',NULL", "r")] {
            let code = format!("matrix(1:2,1,dimnames=list({labels}))");
            let m = RMatrix::<i32>::try_from_sexp(r(&code).get()).unwrap();
            let singleton = RVector::from(m.column(1).unwrap());
            assert_eq!(
                singleton.as_sexp().get_names().string_elt(0),
                SEXP::charsxp(expected)
            );
        }
        assert_eq!(Vec::try_from(&row).unwrap(), [Some("a".into()), None]);
        assert_eq!(col.get(0).unwrap(), None);
        let m =
            RMatrix::<i32>::try_from_sexp(r("matrix(1:4,2,dimnames=list(c('a','b'),NULL))").get())
                .unwrap();
        assert!(
            RVector::from(m.row(1).unwrap())
                .as_sexp()
                .get_names()
                .is_nil()
        );
        assert_eq!(
            RVector::from(m.column(0).unwrap())
                .as_sexp()
                .get_names()
                .string_elt(1),
            SEXP::charsxp("b")
        );
    });
}

#[test]
fn rooted_matrix_axes_preserve_widening_empty_shapes_and_child_identity() {
    r_test_utils::with_r_thread(|| {
        for shape in [[0, 3], [3, 0]] {
            let m = RMatrix::<i32>::indexed_fn(shape, |_| unreachable!()).unwrap();
            let axis = if shape[0] == 0 { m.column(2) } else { m.row(2) }.unwrap();
            assert!(RVector::from(axis).is_empty());
        }
        let m: RMatrix<Option<i32>> = Altrep(vec![None, Some(0), Some(i32::MIN), None])
            .with_dim([2, 2])
            .unwrap();
        assert_eq!(
            Vec::try_from(RVector::from(m.row(0).unwrap())).unwrap(),
            [None, Some(i32::MIN)]
        );
        let m = RMatrix::<RObject>::try_from_sexp(r("matrix(list(1L,NULL,3L,new.env()),2)").get())
            .unwrap();
        let row = RVector::from(m.row(1).unwrap());
        let col = RVector::from(m.column(1).unwrap());
        drop(m);
        unsafe { sys::R_gc() };
        assert!(row.get(0).unwrap().is_null());
        assert_eq!(row.get(1).unwrap().as_sexp(), col.get(1).unwrap().as_sexp());
    });
}

#[test]
fn strided_copies_group_producer_and_decode_errors_at_flat_positions() {
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| {
        let reads = Rc::new(Cell::new(0));
        let source = RMatrix::try_indexed_fn([3, 600], {
            let calls = reads.clone();
            move |[r, j]| {
                calls.set(calls.get() + 1);
                assert_eq!(r, 1, "read a skipped cell");
                match j {
                    3 | 257 | 501 | 599 => Err("bad cell"),
                    256 => Ok(300i32),
                    _ => Ok(9),
                }
            }
        })
        .unwrap();
        let nullable = RMatrix::<Option<i32>>::try_from_sexp(source.as_sexp()).unwrap();
        let narrow = RMatrix::<i8>::try_from_sexp(source.as_sexp()).unwrap();
        let row = source.row(1).unwrap();
        for err in [
            Vec::try_from(&row).unwrap_err(),
            row.try_copy_to_r().err().unwrap(),
            Vec::try_from(nullable.row(1).unwrap()).unwrap_err(),
        ] {
            assert_eq!(err.to_string(), "bad cell (elements 11, 773, 1505, 1799)");
            let SexpError::Elements { index, .. } = err else {
                panic!("expected flat positions")
            };
            assert_eq!(index, [11, 773, 1505, 1799]);
        }
        assert_eq!(reads.replace(0), 1800);
        let err = Vec::try_from(narrow.row(1).unwrap()).unwrap_err();
        let SexpError::Elements { index, .. } = err else {
            panic!("expected flat positions")
        };
        assert_eq!(index, [11, 770, 773, 1505, 1799]);
        assert_eq!(reads.get(), 600);
        assert_eq!(row.get(256).unwrap(), 300);
        assert!(unsafe { sys::DATAPTR_OR_NULL(source.as_sexp()) }.is_null());
    });
}

#[test]
fn strided_copies_keep_missing_values_distinct_and_respect_edited_buffers() {
    r_test_utils::with_r_thread(|| {
        let values = RMatrix::indexed_fn([3, 4], |[i, j]| {
            if i != 2 {
                Some(3)
            } else {
                [None, Some(i32::MIN), Some(4), None][j]
            }
        })
        .unwrap();
        assert_eq!(
            Vec::try_from(values.row(2).unwrap()).unwrap(),
            [None, Some(i32::MIN), Some(4), None]
        );
        let m = RMatrix::indexed_fn([3, 4], |[i, j]| i32::try_from(3 * j + i).unwrap()).unwrap();
        let row = m.row(1).unwrap();
        let independent = row.try_copy_to_r().unwrap();
        assert!(!independent.as_sexp().is_altrep());
        assert!(unsafe { sys::DATAPTR_OR_NULL(m.as_sexp()) }.is_null());
        unsafe { sys::SET_INTEGER_ELT(m.as_sexp(), 4, 4444) };
        assert_eq!(Vec::try_from(&independent).unwrap(), [1, 4, 7, 10]);
        assert_eq!(Vec::try_from(&row).unwrap(), [1, 4444, 7, 10]);
        assert_eq!(
            Vec::try_from(row.try_copy_to_r().unwrap()).unwrap(),
            [1, 4444, 7, 10]
        );
    });
}

#[test]
fn matrix_selection_skips_positions_before_reading_cells() {
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| {
        let reads = Rc::new(Cell::new(0));
        let calls = reads.clone();
        let m = RMatrix::from_fn([7, 7], |[r, c]| i32::try_from(r + 7 * c).unwrap())
            .unwrap()
            .try_map(move |v| {
                calls.set(calls.get() + 1);
                if v == 16 { Err("bad cell") } else { Ok(v) }
            });
        for (axis, start, step) in [(m.row(2).unwrap(), 2, 7), (m.column(2).unwrap(), 14, 1)] {
            assert_eq!(axis.iter().count(), 7);
            assert!(axis.iter().nth(usize::MAX).is_none());
            assert!(axis.iter().nth_back(7).is_none());
            assert_eq!(reads.get(), 0);
            assert_eq!(axis.iter().last().unwrap().unwrap(), start + 6 * step);
            assert_eq!(reads.replace(0), 1);
            let mut cells = (&axis).into_iter();
            assert_eq!(cells.nth_back(1).unwrap().unwrap(), start + 5 * step);
            assert_eq!(cells.nth(3).unwrap().unwrap(), start + 3 * step);
            assert_eq!(cells.len(), 1);
            assert_eq!(cells.clone().count(), 1);
            assert_eq!(reads.get(), 2);
            assert_eq!(cells.next().unwrap().unwrap(), start + 4 * step);
            assert!(cells.next_back().is_none());
            assert_eq!(reads.replace(0), 3);
            let mut cells = axis.into_iter();
            let err = cells.nth(2).unwrap().unwrap_err();
            assert!(err.to_string().contains("bad cell"), "{err}");
            assert_eq!(cells.next().unwrap().unwrap(), start + 3 * step);
            assert_eq!(reads.replace(0), 2);
        }
        let mut cells = m.row(1).unwrap().iter();
        assert_eq!(cells.position(|v| v.unwrap() == 15), Some(2));
        assert_eq!(reads.replace(0), 3);
        assert_eq!(cells.rposition(|v| v.unwrap() == 36), Some(2));
        assert_eq!(reads.get(), 2);
        assert!(unsafe { sys::DATAPTR_OR_NULL(m.as_sexp()).is_null() });
    });
}

#[test]
fn matrix_selection_iteration_covers_empty_and_singleton_axes() {
    r_test_utils::with_r_thread(|| {
        for [nr, nc] in [[0, 4], [4, 0], [1, 5], [5, 1], [1, 1], [3, 5], [5, 3]] {
            let m =
                RMatrix::from_fn([nr, nc], |[r, c]| i32::try_from(r + nr * c).unwrap()).unwrap();
            for i in 0..nr {
                let row = m.row(i).unwrap();
                assert_eq!(row.iter().len(), nc);
                let values = row
                    .into_iter()
                    .rev()
                    .collect::<Result<Vec<_>, _>>()
                    .unwrap();
                assert_eq!(
                    values,
                    (0..nc)
                        .rev()
                        .map(|j| i32::try_from(i + nr * j).unwrap())
                        .collect::<Vec<_>>()
                );
            }
            for j in 0..nc {
                let col = m.column(j).unwrap();
                assert_eq!(col.iter().len(), nr);
                let mut values = Vec::new();
                for cell in &col {
                    values.push(cell.unwrap());
                }
                assert_eq!(values, Vec::try_from(&col).unwrap());
            }
        }
    });
}

#[test]
fn newtype_rows_and_columns_share_the_native_reader() {
    #[repr(transparent)]
    #[derive(Debug, Clone, Copy, PartialEq, RNativeType)]
    struct Id(i32);
    r_test_utils::with_r_thread(|| unsafe {
        let ids = (0..3).map(Id).collect::<RVector<_>>();
        assert_eq!(Vec::try_from(&ids).unwrap(), [Id(0), Id(1), Id(2)]);
        assert_eq!(i32::elt(ids.as_sexp(), 2), 2);
        let shaped = RMatrix::try_from_fn([1, 3], |[_, j]| ids.get(j)).unwrap();
        assert_eq!(shaped.get([0, 2]).unwrap(), Id(2));
        assert!(ids.as_sexp().get_dim().is_nil());
        let m: RMatrix<Id> = Altrep(1..13).with_dim([3, 4]).unwrap();
        assert_eq!(m.get([1, 2]).unwrap(), Id(8));
        assert_eq!(
            Vec::try_from(m.row(2).unwrap()).unwrap(),
            [Id(3), Id(6), Id(9), Id(12)]
        );
        assert_eq!(
            Vec::try_from(m.column(1).unwrap()).unwrap(),
            [Id(4), Id(5), Id(6)]
        );
        assert_eq!(
            m.column(2)
                .unwrap()
                .try_copy_to_r()
                .unwrap()
                .get(2)
                .unwrap(),
            Id(9)
        );
        assert!(Id::dataptr_or_null(m.as_sexp()).is_null());
        let m = RMatrix::<Id>::try_from_sexp(m.as_sexp()).unwrap();
        assert_eq!(m.values().get(0).unwrap(), Id(1));
        assert!(
            RMatrix::<Id>::try_from_sexp(r("structure(factor('a'),dim=c(1L,1L))").get()).is_err()
        );
    });
}

#[test]
fn generated_arrays_follow_r_order_and_retain_shape_through_frames() {
    use miniextendr_api::{DataFrame, RArray1D, RArray3D};
    r_test_utils::with_r_thread(|| {
        let mut coords = Vec::new();
        let cube = RArray3D::from_fn([2, 1, 3], |[i, j, k]| {
            coords.push([i, j, k]);
            i32::try_from(i + 10 * j + 100 * k).unwrap()
        })
        .unwrap();
        assert_eq!(
            coords,
            [
                [0, 0, 0],
                [1, 0, 0],
                [0, 0, 1],
                [1, 0, 1],
                [0, 0, 2],
                [1, 0, 2]
            ]
        );
        assert_eq!(
            Vec::try_from(cube.values()).unwrap(),
            [0, 1, 100, 101, 200, 201]
        );
        assert_eq!(cube.get([1, 0, 2]).unwrap(), 201);
        let one = RArray1D::from_fn([1], |_| 5_u8).unwrap();
        assert!(!one.as_sexp().get_dim().is_nil());
        assert_eq!(one.get([0]).unwrap(), 5);

        let m = RMatrix::from_fn([2, 3], |[i, j]| i32::try_from(i + 10 * j).unwrap()).unwrap();
        let raw = m.as_sexp();
        assert!(!m.values().is_altrep());
        assert_eq!(m.clone().into_sexp(), raw);
        let frame = DataFrame::builder(2).build().with_column("grid", m);
        let grid = frame.column::<RMatrix<i32>>("grid").unwrap().unwrap();
        drop(frame);
        unsafe { sys::R_gc() };
        assert_eq!(grid.as_sexp(), raw);
        assert_eq!(grid.dims(), [2, 3]);
        assert_eq!(Vec::try_from(grid.row(1).unwrap()).unwrap(), [1, 11, 21]);
    });
}

#[test]
fn generated_shapes_validate_before_visiting_and_batch_in_linear_order() {
    use miniextendr_api::RArray;
    r_test_utils::with_r_thread(|| {
        for dims in [[0, 3], [3, 0], [0, 0]] {
            let empty = RMatrix::<f64>::from_fn(dims, |_| unreachable!()).unwrap();
            assert_eq!(empty.values().array::<2>().unwrap().dims(), dims);
            assert!(empty.is_empty());
        }
        assert!(RArray::<i32, 0>::from_fn([], |_| unreachable!()).is_err());
        assert!(RMatrix::<u8>::from_fn([0, usize::MAX], |_| unreachable!()).is_err());
        assert!(RArray::<i32, 3>::from_fn([1 << 30; 3], |_| unreachable!()).is_err());
        assert!(RMatrix::<u8>::from_fn([1 << 28; 2], |_| unreachable!()).is_err());
        let mut visits = 0;
        let error = RMatrix::try_from_fn([2, 3], |[row, col]| {
            visits += 1;
            if row == 1 || col == 2 {
                Err(SexpError::from("bad cell"))
            } else {
                Ok(0.0)
            }
        })
        .unwrap_err();
        assert_eq!(visits, 6);
        let SexpError::Elements { index, .. } = error else {
            panic!("expected all cell failures")
        };
        assert_eq!(index, [2, 4, 5, 6]);
    });
}

#[test]
fn rooted_labels_keep_lazy_axis_and_missing_strings_after_gc() {
    r_test_utils::with_r_thread(|| {
        let reads = std::rc::Rc::new(std::cell::Cell::new(0));
        let labels = {
            let calls = reads.clone();
            let labels = RVector::indexed_fn(10_000, move |i| {
                calls.set(calls.get() + 1);
                (i != 1).then(|| format!("label-{i}"))
            })
            .unwrap();
            let cube =
                miniextendr_api::RArray3D::<i32>::indexed_fn([1, 2, 10_000], |_| unreachable!())
                    .unwrap();
            let axes = miniextendr_api::list!(SEXP::nil(), SEXP::nil(), labels.as_sexp());
            cube.as_sexp().set_dimnames(axes.as_sexp());
            assert!(cube.axis_names(usize::MAX).is_err());
            assert!(cube.axis_names(1).unwrap().is_none());
            cube.axis_names(2).unwrap().unwrap()
        };
        unsafe { sys::R_gc() };
        assert_eq!(reads.get(), 0);
        assert_eq!(labels.get(9_999).unwrap().as_deref(), Some("label-9999"));
        assert_eq!(reads.get(), 1);
        assert!(labels.get(1).unwrap().is_none());
        assert_eq!(reads.get(), 2);
    });
}

#[test]
fn vector_names_and_rank_one_labels_share_the_original_strings() {
    use miniextendr_api::RArray1D;
    r_test_utils::with_r_thread(|| {
        let x = RVector::<i32>::try_from(0..3).unwrap();
        assert!(x.names().unwrap().is_none());
        let labels = [Some(""), None, Some("β")]
            .into_iter()
            .map(|s| s.map(str::to_owned))
            .collect::<RVector<_>>();
        x.as_sexp().set_names(labels.as_sexp());
        let a = RArray1D::<i32>::try_from_sexp(x.as_sexp()).unwrap();
        assert!(a.axis_names(1).is_err());
        let names = x.names().unwrap().unwrap();
        let axis = a.axis_names(0).unwrap().unwrap();
        assert_eq!(names.as_sexp(), axis.as_sexp());
        assert_eq!(names.get(0).unwrap().as_deref(), Some(""));
        assert!(names.get(1).unwrap().is_none());
        assert_eq!(names.get(2).unwrap().as_deref(), Some("β"));
    });
}

#[test]
fn named_outputs_are_arrays_without_copying_storage() {
    use miniextendr_api::RArray3D;
    r_test_utils::with_r_thread(|| unsafe {
        let m: RMatrix<i32> = Altrep(1..7)
            .with_dimnames([2, 3], [None, Some(&["a", "b", "c"])])
            .unwrap();
        sys::R_gc();
        assert_eq!(m.dims(), [2, 3]);
        assert!(m.axis_names(0).unwrap().is_none());
        assert_eq!(
            Vec::try_from(RVector::<String>::try_from(&m.axis_names(1).unwrap().unwrap()).unwrap())
                .unwrap(),
            ["a", "b", "c"]
        );
        assert_eq!(
            m.row(0)
                .unwrap()
                .iter()
                .rev()
                .collect::<Result<Vec<_>, _>>()
                .unwrap(),
            [5, 3, 1]
        );
        assert!(m.values().is_altrep());
        assert!(sys::INTEGER_OR_NULL(m.as_sexp()).is_null());
        let shape = RMatrix::<i32>::try_from_sexp(m.as_sexp()).unwrap();
        assert_eq!(shape.values().as_sexp(), m.as_sexp());
        let cube: RArray3D<i32> = Altrep(0..24).with_dim([2, 3, 4]).unwrap();
        assert_eq!(cube.get([1, 2, 2]).unwrap(), 17);
        assert!(cube.get([1, 3, 2]).is_err());
        let empty: RMatrix<i32> = Altrep(Vec::<i32>::new()).with_dim([0, 5]).unwrap();
        assert_eq!(empty.column(4).unwrap().try_copy_to_r().unwrap().len(), 0);
        assert!(empty.row(0).is_err());
        let wide: RMatrix<Option<i32>> =
            Altrep(vec![None, Some(i32::MIN)]).with_dim([1, 2]).unwrap();
        assert_eq!(
            Vec::try_from(wide.row(0).unwrap()).unwrap(),
            [None, Some(i32::MIN)]
        );
        let text: RMatrix<Option<String>> = Altrep(vec![Some("z".to_owned()), None])
            .with_dim([1, 2])
            .unwrap();
        assert_eq!(text.get([0, 0]).unwrap().as_deref(), Some("z"));
        assert_eq!(text.get([0, 1]).unwrap(), None);
        let list =
            RMatrix::<RObject>::try_from_sexp(r("matrix(list(1L,2L,3L,NULL),2)").get()).unwrap();
        let row = Vec::try_from(list.row(1).unwrap()).unwrap();
        drop(list);
        sys::R_gc();
        assert_eq!(row[0].vector::<i32>().unwrap().get(0).unwrap(), 2);
        assert!(row[1].is_null());
    });
}

#[test]
fn shapes_and_labels_fail_before_publication() {
    use miniextendr_api::RArray;
    r_test_utils::with_r_thread(|| {
        assert!(Altrep(1..7).with_dim::<i32, 0>([]).is_err());
        assert!(Altrep(1..7).with_dim::<i32, 2>([2, 4]).is_err());
        assert!(
            Altrep(Vec::<i32>::new())
                .with_dim::<i32, 2>([usize::MAX, 0])
                .is_err()
        );
        let invalid: Result<RArray<i32, 3>, _> = Altrep(1..7).with_dim([1 << 30; 3]);
        assert!(invalid.is_err());
        let invalid: Result<RMatrix<i32>, _> =
            Altrep(1..7).with_dimnames([2, 3], [Some(&["x"]), Some(&["y"])]);
        let SexpError::Elements { index, .. } = invalid.unwrap_err() else {
            panic!("expected errors on both axes")
        };
        assert_eq!(index, [1, 2]);
        let wide: RMatrix<i64> = Altrep(1..7).with_dim([2, 3]).unwrap();
        assert_eq!(Vec::try_from(wide.column(2).unwrap()).unwrap(), [5_i64, 6]);
        let m = RMatrix::<i8>::try_from_sexp(r("matrix(c(1L,300L,2L,-300L),2)").get()).unwrap();
        assert_eq!(Vec::try_from(m.row(0).unwrap()).unwrap(), [1, 2]);
        let SexpError::Elements { index, .. } = Vec::try_from(m.row(1).unwrap()).unwrap_err()
        else {
            panic!("expected all bad cells")
        };
        assert_eq!(index, [2, 4]);
    });
}
// endregion

// region: Indexed reads and filtering
#[test]
fn projection_reads_only_requested_positions_after_source_drop() {
    use std::{cell::RefCell, rc::Rc};
    r_test_utils::with_r_thread(|| {
        let reads = Rc::new(RefCell::new(Vec::new()));
        let calls = reads.clone();
        let x = RVector::<i32>::try_from_sexp(r("1:1000000").get())
            .unwrap()
            .map(move |i| {
                calls.borrow_mut().push(i);
                i
            });
        let n = 1000;
        let view = x.project(|i| i.rev().step_by(2).take(n)).unwrap();
        assert_eq!(view.len(), n);
        assert!(x.project(|_| (0..1_000_001).rev()).is_err());
        assert!(x.project(|_| 1_000_000..1_000_001).is_err());
        assert!(reads.borrow().is_empty());
        drop(x);
        unsafe { sys::R_gc() };
        assert_eq!(view.get(999).unwrap(), 998_002);
        assert_eq!(view.try_copy(1..4).unwrap(), [999_998, 999_996, 999_994]);
        assert_eq!(*reads.borrow(), [998_002, 999_998, 999_996, 999_994]);
        assert!(unsafe { sys::DATAPTR_OR_NULL(view.as_sexp()) }.is_null());

        let input =
            RVector::try_lazy([Ok(0), Err("skip"), Ok(2), Err("skip"), Ok(4)].into_iter()).unwrap();
        let evens = input.project(|i| i.step_by(2).rev()).unwrap();
        assert_eq!(Vec::try_from(&evens).unwrap(), [4, 2, 0]);
        assert!(input.get(1).is_err());
    });
}

#[test]
fn contiguous_selection_reports_the_whole_failed_source_region() {
    r_test_utils::with_r_thread(|| {
        let x = RVector::try_from(0..600).unwrap().try_map(|v| {
            if matches!(v, 3 | 401 | 590 | 591) {
                Err("refused")
            } else {
                Ok(v)
            }
        });
        for (y, first) in [
            (x.project(|i| i).unwrap(), 0),
            (x.select(&(0..600).rev().collect::<Vec<_>>()).unwrap(), 599),
        ] {
            let e = y.try_copy(1..599).unwrap_err().to_string();
            assert!(e.contains("4, 402, 591, 592"), "{e}");
            assert_eq!(y.get(0).unwrap(), first);
        }
    });
}

#[test]
fn shared_pair_failure_does_not_duplicate_the_cause_at_each_layer() {
    r_test_utils::with_r_thread(|| {
        let mut x =
            RVector::try_indexed_fn(2, |i| if i == 0 { Err("bad") } else { Ok(1) }).unwrap();
        for depth in 1..=12 {
            x = x.zip_map(&x, |a, b| a + b).unwrap();
            let msg = x.get(0).unwrap_err().to_string();
            assert_eq!(msg.matches("bad").count(), 2, "depth {depth}");
            assert!(msg.contains("left input: bad") && msg.contains("right input: bad"));
            assert_eq!(x.get(1).unwrap(), 1 << depth);
        }
    });
}

#[test]
fn composed_map_skips_rejected_slots_not_valid_na_or_reordered_neighbors() {
    use std::{cell::RefCell, rc::Rc};
    r_test_utils::with_r_thread(|| {
        let source = RVector::try_indexed_fn(12, |i| match i {
            2 | 9 => Err("rejected"),
            5 => Ok(i32::MIN),
            _ => Ok(i32::try_from(i).unwrap()),
        })
        .unwrap();
        for (positions, rejected, expected) in [
            (vec![8, 9, 5, 2, 0, 9, 1], "2, 4, 6", vec![None, Some(0)]),
            (
                (0..12).rev().collect(),
                "3, 10",
                vec![
                    Some(10),
                    Some(8),
                    Some(7),
                    Some(6),
                    None,
                    Some(4),
                    Some(3),
                    Some(1),
                ],
            ),
        ] {
            let calls = Rc::new(RefCell::new(Vec::new()));
            let selected = source.select(&positions).unwrap();
            let view = RVector::<Option<i32>>::try_from(&selected).unwrap();
            let seen = calls.clone();
            let mapped = view.map(move |v| {
                seen.borrow_mut().push(v);
                v.unwrap_or(-1)
            });
            let end = positions.len() - 1;
            let msg = mapped.try_copy(1..end).unwrap_err().to_string();
            assert!(
                msg.contains(&format!("rejected (elements {rejected})")),
                "{msg}"
            );
            assert_eq!(*calls.borrow(), expected);
            assert_eq!(mapped.get(1).is_err(), positions[1] == 9);
            assert_eq!(
                mapped.get(end).unwrap(),
                i32::try_from(positions[end]).unwrap()
            );
        }
    });
}

#[test]
fn composed_producers_batch_both_inputs_and_both_sides_of_a_chain() {
    r_test_utils::with_r_thread(|| {
        let x = RVector::try_indexed_fn(700, |i| match i {
            3 | 401 | 590 | 591 => Err("refused"),
            _ => Ok(i32::try_from(i).unwrap()),
        })
        .unwrap();
        let y = RVector::try_lazy((0..700).map(|i| match i {
            3 | 501 => Err("missing"),
            _ => Ok(i),
        }))
        .unwrap();
        let mapped = x.try_map(|v| {
            if v == 280 {
                Err("middle")
            } else {
                Ok(f64::from(v))
            }
        });
        let pair = x
            .try_zip_map(&y, |a, b| if a == 280 { Err("middle") } else { Ok(a + b) })
            .unwrap();
        let chain = x.chain(&y).unwrap();
        for msg in [
            mapped.try_copy(1..600).unwrap_err().to_string(),
            mapped.try_copy_to_r(1..600).err().unwrap().to_string(),
        ] {
            assert!(
                msg.contains("refused (elements 4, 402, 591, 592)")
                    && msg.contains("middle (element 281)"),
                "{msg}"
            );
        }
        let msg = pair.try_copy(1..600).unwrap_err().to_string();
        for reason in [
            "left input: refused (elements 4, 402, 591, 592)",
            "right input: missing (elements 4, 502)",
            "middle (element 281)",
        ] {
            assert!(msg.contains(reason), "{msg}");
        }
        let msg = pair
            .map(f64::from)
            .try_copy(1..600)
            .unwrap_err()
            .to_string();
        assert!(
            msg.contains("left input: refused; right input: missing (element 4)"),
            "{msg}"
        );
        let msg = chain.try_copy(1..1300).unwrap_err().to_string();
        assert!(
            msg.contains("refused (elements 4, 402, 591, 592)")
                && msg.contains("missing (elements 704, 1202)"),
            "{msg}"
        );
        assert_eq!(pair.get(600).unwrap(), 1200);
        assert_eq!(chain.get(704).unwrap(), 4);
        let scalar = RVector::try_indexed_fn(1, |_| Err::<i32, _>("scalar")).unwrap();
        let msg = x
            .zip_map(&scalar, |_, _| -> i32 { unreachable!() })
            .unwrap()
            .try_copy(400..403)
            .unwrap_err()
            .to_string();
        assert!(
            msg.contains("left input: refused (element 402)")
                && msg.contains("right input: scalar (elements 401, 402, 403)"),
            "{msg}"
        );
    });
}

#[test]
fn scattered_maps_observe_an_intermediate_published_during_the_read() {
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| {
        let source = (0..8).collect::<RVector<i32>>();
        let middle = source.map(|v| f64::from(v) + 1.0);
        let edited = Rc::new(Cell::new(false));
        let out = middle.map(|v| v * 2.0).map({
            // The input stays rooted by the map chain, not the capture.
            let x = middle.as_sexp();
            let edited = edited.clone();
            move |v| {
                if !edited.replace(true) {
                    unsafe {
                        let ptr = f64::dataptr_mut(x);
                        *ptr.add(2) = 101.0;
                        *ptr.add(5) = 303.0;
                        sys::R_gc();
                    }
                }
                v + 1.0
            }
        });
        let selected = out.select(&[5, 2, 5, 6, 0]).unwrap();
        assert!(!edited.get());
        drop((source, middle, out));
        assert_eq!(selected.try_copy(..).unwrap(), [13., 203., 607., 15., 3.]);
        assert_eq!(selected.try_copy(..).unwrap(), [607., 203., 607., 15., 3.]);
    });
}

#[test]
fn scattered_maps_preserve_typed_slots_callback_order_and_errors() {
    use std::{cell::RefCell, rc::Rc};
    r_test_utils::with_r_thread(|| {
        let reads = Rc::new(RefCell::new(Vec::new()));
        let x = RVector::try_indexed_fn(9, {
            let reads = reads.clone();
            move |i| {
                reads.borrow_mut().push(i);
                match i {
                    1 => Err("unselected"),
                    2 => Err("bad source"),
                    4 => Ok(None),
                    7 => Ok(Some(i32::MIN)),
                    _ => Ok(Some(10)),
                }
            }
        })
        .unwrap();
        let y = x
            .try_map(|v| match v {
                Some(i32::MIN) => Err("bad map"),
                _ => Ok(v.map(f64::from)),
            })
            .map(|v| v.unwrap_or(-1.0));
        let good = y.select(&[4, 0, 4]).unwrap();
        assert_eq!(good.try_copy(..).unwrap(), [-1., 10., -1.]);
        assert_eq!(reads.take(), [4, 0, 4]);
        let selected = y.select(&[7, 2, 4, 5, 2]).unwrap();
        for (error, indices) in [
            (selected.try_copy(..).unwrap_err(), "3, 3"),
            (selected.try_fold(0., |s, v| Ok(s + v)).unwrap_err(), "2, 5"),
        ] {
            let msg = error.to_string();
            assert!(
                msg.contains("bad map") && msg.contains("bad source") && msg.contains(indices),
                "{msg}"
            );
            assert!(!msg.contains("unselected"));
        }
        assert_eq!(reads.take(), [7, 2, 4, 5, 2, 7, 2, 4, 5, 2]);
    });
}

#[test]
fn scattered_maps_preserve_inner_zip_diagnostics() {
    r_test_utils::with_r_thread(|| {
        let values = || {
            RVector::try_indexed_fn(5, |i| match i {
                2 => Err("unselected"),
                3 => Err("refused"),
                _ => Ok(10),
            })
            .unwrap()
        };
        let x = values();
        let other = values();
        for (rhs, expected) in [
            (&x, "refused"),
            (&other, "left input: refused; right input: refused"),
        ] {
            let sums = x.zip_map(rhs, |a, b| a + b).unwrap().map(f64::from);
            let selected = sums.select(&[3, 0, 3]).unwrap();
            let err = selected.try_fold(0., |s, v| Ok(s + v)).unwrap_err();
            assert_eq!(err.to_string(), format!("{expected} (elements 1, 3)"));
            assert_eq!(selected.get(1).unwrap(), 20.0);
        }
    });
}

#[test]
fn scattered_reads_batch_selected_failures_across_runs_only() {
    use std::{cell::RefCell, rc::Rc};
    r_test_utils::with_r_thread(|| {
        let reads = Rc::new(RefCell::new(Vec::new()));
        let calls = reads.clone();
        let input = RVector::try_from(0..600).unwrap().try_map(move |v| {
            calls.borrow_mut().push(v);
            match v {
                3 | 401 | 590 | 591 => Err("refused"),
                580 => Err("skipped"),
                _ => Ok(v),
            }
        });
        for (positions, expected) in [
            ((1..600).step_by(2).collect::<Vec<_>>(), "4, 402, 592"),
            (
                (0..600).filter(|i| i % 3 != 1).collect(),
                "4, 402, 591, 592",
            ),
            ((0..600).filter(|&i| i != 580).collect(), "4, 402, 591, 592"),
            (vec![401, 3, 590, 401, 0, 591], "402, 4, 591, 402, 592"),
        ] {
            let y = input.select(&positions).unwrap();
            let requested: Vec<_> = positions
                .into_iter()
                .map(|i| i32::try_from(i).unwrap())
                .collect();
            for to_r in [false, true] {
                reads.borrow_mut().clear();
                let error = if to_r {
                    y.try_copy_to_r(..).err().unwrap()
                } else {
                    y.try_copy(..).unwrap_err()
                };
                let msg = error.to_string();
                assert!(
                    msg.contains(&format!("refused (elements {expected})")),
                    "{msg}"
                );
                assert!(!msg.contains("skipped"));
                assert_eq!(*reads.borrow(), requested);
                assert!(unsafe { sys::DATAPTR_OR_NULL(y.as_sexp()) }.is_null());
            }
        }
        assert_eq!(input.get(0).unwrap(), 0);
    });
}

#[test]
fn nested_selections_batch_indexed_and_cached_source_errors() {
    r_test_utils::with_r_thread(|| {
        let value = |i| match i {
            1 | 5 | 7 => Err("bad"),
            3 => Err("skipped"),
            _ => Ok(i32::try_from(i).unwrap()),
        };
        for x in [
            RVector::try_indexed_fn(8, value).unwrap(),
            RVector::try_lazy((0..8).map(value)).unwrap(),
        ] {
            let y = x
                .select(&[7, 0, 1, 3, 5, 6])
                .unwrap()
                .select(&[0, 2, 4, 5])
                .unwrap();
            drop(x);
            unsafe { sys::R_gc() };
            for _ in 0..2 {
                let msg = y.try_copy(..).unwrap_err().to_string();
                assert!(msg.contains("bad (elements 8, 2, 6)"), "{msg}");
                assert!(!msg.contains("skipped"));
                assert_eq!(y.get(3).unwrap(), 6);
            }
        }
    });
}

#[test]
fn projection_matches_standard_adapters_at_both_ends_and_across_blocks() {
    r_test_utils::with_r_thread(|| {
        let values = RVector::<i32>::try_from_sexp(r("1:1201").get()).unwrap();
        let eager: RVector<_> = (1..=1201).collect();
        for x in [values.map(|i| i), eager] {
            for size in [0, 1, 2, 255, 256, 257, 599, 1201] {
                for step in [1, 2, 3, 10, 257, usize::MAX] {
                    let positions = |i: std::ops::Range<usize>| {
                        i.take(size).rev().step_by(step).skip(1).take(1050)
                    };
                    let expected: Vec<_> = positions(0..x.len())
                        .map(|i| i32::try_from(i + 1).unwrap())
                        .collect();
                    let y = x.project(positions).unwrap();
                    assert_eq!(Vec::try_from(&y).unwrap(), expected);
                    if expected.len() > 5 {
                        assert_eq!(
                            y.try_copy(3..expected.len() - 1).unwrap(),
                            expected[3..expected.len() - 1]
                        );
                    }
                }
            }
            assert_eq!(
                Vec::try_from(x.project(|i| i.rev().step_by(usize::MAX)).unwrap()).unwrap(),
                [1201]
            );
            assert!(x.project(|i| i.skip(usize::MAX)).unwrap().is_empty());
            let y = x
                .project(|i| i.skip(2).step_by(3).take(5).rev().step_by(2).rev())
                .unwrap();
            assert_eq!(Vec::try_from(&y).unwrap(), [3, 9, 15]);
        }
    });
}

#[test]
fn projection_composes_until_an_intermediate_has_its_own_buffer() {
    r_test_utils::with_r_thread(|| unsafe {
        let source = RVector::<i32>::try_from_sexp(r("1:17").get()).unwrap();
        let first = source.project(|i| i.step_by(2)).unwrap();
        let second = first.project(|i| i.rev().skip(1)).unwrap();
        let last = second.project(|i| i.step_by(3).rev()).unwrap();
        // Force and edit *after* composition. The existing views should
        // refer directly to the original, not inspect these private copies.
        *i32::dataptr_mut(first.as_sexp()).add(7) = 80;
        *i32::dataptr_mut(second.as_sexp()) = 90;
        assert_eq!(Vec::try_from(&last).unwrap(), [3, 9, 15]);
        // Projecting an already edited view must see the private buffer.
        assert_eq!(
            first.project(|i| i.rev().skip(1)).unwrap().get(0).unwrap(),
            80
        );
        assert_eq!(second.project(|i| i.take(1)).unwrap().get(0).unwrap(), 90);
        let irregular = source.select(&[7, 3, 7, 0]).unwrap();
        assert_eq!(
            Vec::try_from(irregular.project(|i| i.rev()).unwrap()).unwrap(),
            [1, 8, 4, 8]
        );
        let singleton = last.project(|i| i.rev().step_by(usize::MAX)).unwrap();
        assert_eq!(singleton.get(0).unwrap(), 15);
        assert!(singleton.project(|i| i.take(0)).unwrap().is_empty());
    });
}

#[test]
fn projection_composes_text_names_and_lists_across_gc() {
    r_test_utils::with_r_thread(|| unsafe {
        let text =
            RVector::<String>::try_from_sexp(r("c(a='A', b='B', c='C', d='D')").get()).unwrap();
        let list = RVector::<RObject>::try_from_sexp(r("list(1L, NULL, 3L, 4L)").get()).unwrap();
        let a = text.project(|i| i.rev()).unwrap();
        let b = list.project(|i| i.rev()).unwrap();
        let names = a.as_sexp().get_names();
        assert!(names.is_altrep());
        let letters = a.project(|i| i.step_by(2)).unwrap();
        let values = b.project(|i| i.step_by(2)).unwrap();
        a.as_sexp().set_string_elt(0, SEXP::charsxp("edit"));
        names.set_string_elt(0, SEXP::charsxp("edited"));
        b.as_sexp().set_vector_elt(0, SEXP::nil());
        let changed = a.project(|i| i.take(1)).unwrap();
        let missing = b.project(|i| i.take(1)).unwrap();
        drop((text, list, a, b));
        sys::R_gc();
        assert_eq!(Vec::try_from(&letters).unwrap(), ["D", "B"]);
        assert_eq!(
            Vec::<String>::try_from_sexp(letters.as_sexp().get_names()).unwrap(),
            ["d", "b"]
        );
        assert_eq!(values.get(0).unwrap().as_sexp().integer_elt(0), 4);
        assert!(values.get(1).unwrap().as_sexp().is_nil());
        assert_eq!(changed.get(0).unwrap(), "edit");
        assert_eq!(
            Vec::<String>::try_from_sexp(changed.as_sexp().get_names()).unwrap(),
            ["edited"]
        );
        assert!(missing.get(0).unwrap().as_sexp().is_nil());
    });
}

#[test]
fn projection_preserves_frame_axes_and_repairs_only_repeated_rows() {
    r_test_utils::with_r_thread(|| unsafe {
        let input = r(
            "local({d <- data.frame(id=1:9, row.names=letters[1:9]); d$m <- matrix(1:27, 9, dimnames=list(rownames(d),LETTERS[1:3])); d$s <- matrix(letters[1:18],9); d})",
        );
        let frame = DataFrame::from_sexp(input.get()).unwrap();
        let a = frame.project_rows(|i| i.rev().step_by(2)).unwrap();
        let b = a.project_rows(|i| i.rev().skip(1).step_by(2)).unwrap();
        assert!(b.as_sexp().get_row_names().is_altrep());
        assert!(
            b.as_sexp()
                .vector_elt(1)
                .get_dimnames()
                .vector_elt(0)
                .is_altrep()
        );
        let expected = frame.select_rows(&[2, 6]);
        let flat = RVector::<i32>::try_from_sexp(a.as_sexp().vector_elt(1)).unwrap();
        // The middle two slots straddle a column boundary: this is not a
        // simple stride over the original matrix's flat storage.
        let crossing = flat.project(|i| i.skip(3).take(4)).unwrap();
        drop((flat, a));
        sys::R_gc();
        assert_eq!(Vec::try_from(&crossing).unwrap(), [3, 1, 18, 16]);
        assert!(
            RCall::from_cstr(c"identical")
                .arg(b.as_sexp())
                .arg(expected.as_sexp())
                .eval_base_as::<bool>()
                .unwrap()
        );
        let repeated = b.select_rows(&[1, 0, 1]);
        assert_eq!(
            Vec::<String>::try_from_sexp(repeated.as_sexp().get_row_names()).unwrap(),
            ["g", "c", "g.1"]
        );
    });
}

#[test]
fn projection_of_frame_rows_matches_explicit_selection_across_dimensions() {
    r_test_utils::with_r_thread(|| unsafe {
        let frame = r(
            "local({ d <- data.frame(id = 1:601, row.names = paste0('r', 1:601))
            d$m <- matrix(1:1202, 601, dimnames = list(rownames(d), c('a', 'b')))
            d$inner <- data.frame(name = as.character(1:601)); d })",
        );
        let frame = DataFrame::from_sexp(frame.get()).unwrap();
        assert!(frame.project_rows(|_| (0..602).rev()).is_err());
        for step in [1, 2, 5] {
            let positions = |i: std::ops::Range<usize>| i.rev().skip(1).step_by(step).take(513);
            let view = frame.project_rows(positions).unwrap();
            let explicit = frame.select_rows(&positions(0..601).collect::<Vec<_>>());
            sys::R_gc();
            assert!(
                RCall::from_cstr(c"identical")
                    .arg(view.as_sexp())
                    .arg(explicit.as_sexp())
                    .eval_base_as::<bool>()
                    .unwrap()
            );
        }
        assert_eq!(frame.project_rows(|i| i.take(0)).unwrap().nrow(), 0);
    });
}

#[test]
fn projection_keeps_factor_levels_names_and_pointer_children() {
    #[derive(Debug, PartialEq, miniextendr_api::RFactor)]
    enum Shade {
        Light,
        Dark,
    }
    r_test_utils::with_r_thread(|| {
        let factor: RVector<_> = [Shade::Light, Shade::Dark, Shade::Light]
            .into_iter()
            .collect();
        let selected = factor.project(|i| i.step_by(2)).unwrap();
        assert!(selected.as_sexp().is_factor());
        assert_eq!(
            Vec::try_from(&selected).unwrap(),
            [Shade::Light, Shade::Light]
        );
        assert_eq!(selected.as_sexp().get_levels().len(), 2);
        let labels =
            RVector::<Option<String>>::try_from_sexp(r("c(a='α', b='b', c=NA_character_)").get())
                .unwrap()
                .project(|i| i.rev().step_by(2))
                .unwrap();
        let children = RVector::<RObject>::try_from_sexp(r("list(NULL, 2L, 3L)").get())
            .unwrap()
            .project(|i| i.rev().step_by(2))
            .unwrap();
        unsafe { sys::R_gc() };
        assert_eq!(Vec::try_from(&labels).unwrap(), [None, Some("α".into())]);
        assert_eq!(
            Vec::try_from(RVector::<String>::try_from_sexp(labels.as_sexp().get_names()).unwrap())
                .unwrap(),
            ["c", "a"]
        );
        assert_eq!(
            children
                .get(0)
                .unwrap()
                .vector::<i32>()
                .unwrap()
                .get(0)
                .unwrap(),
            3
        );
        assert!(children.get(1).unwrap().is_null());
    });
}

#[test]
fn selection_visits_requested_positions_and_keeps_native_storage() {
    r_test_utils::with_r_thread(|| {
        use std::{cell::Cell, rc::Rc};
        let calls = Rc::new(Cell::new(0));
        let src = RVector::<i32>::try_from_sexp(r("1:2000").get())
            .unwrap()
            .map({
                let calls = calls.clone();
                move |x| {
                    calls.set(calls.get() + 1);
                    x
                }
            });
        let err = src.select(&[2000, 0, 2001]).err().unwrap().to_string();
        assert!(err.contains("2000") && err.contains("2001"), "{err}");
        let idx: Vec<_> = (300..900).chain([1099, 0, 1099]).collect();
        let view = src.select(&idx).unwrap();
        assert_eq!(calls.get(), 0);
        drop(src);
        assert_eq!(view.try_copy(600..).unwrap(), [1100, 1, 1100]);
        assert_eq!(calls.get(), 3);
        assert_eq!(
            view.map(|v| v * 2).try_copy(..600).unwrap(),
            (301..901).map(|x| x * 2).collect::<Vec<_>>()
        );
        assert_eq!(calls.get(), 603);
        let calls_before = calls.get();
        let mut visits = 0;
        let filtered = view
            .filter(|v| {
                visits += 1;
                *v >= 900
            })
            .unwrap();
        assert_eq!(visits, 603);
        assert_eq!(calls.get() - calls_before, 603);
        assert_eq!(Vec::try_from(&filtered).unwrap(), [900, 1100, 1100]);
        assert_eq!(calls.get() - calls_before, 606);
        let ints =
            RVector::<Option<i32>>::try_from_sexp(r("c(NA_integer_, 3L, 4L)").get()).unwrap();
        let selected = ints.filter(|v| *v != Some(3)).unwrap();
        assert_eq!(
            selected.as_sexp().type_of(),
            miniextendr_api::SEXPTYPE::INTSXP
        );
        assert_eq!(Vec::try_from(&selected).unwrap(), [None, Some(4)]);
        let wide =
            RVector::<Option<i32>>::try_from_sexp(r("c(NA_real_, -2147483648, 0)").get()).unwrap();
        assert_eq!(
            Vec::try_from(wide.filter(|v| *v != Some(0)).unwrap()).unwrap(),
            [None, Some(i32::MIN)]
        );
        let invalid =
            RVector::<Option<i32>>::try_from_sexp(r("c(1.5, rep(0, 300), 2.5)").get()).unwrap();
        let err = invalid.filter(|_| true).err().unwrap().to_string();
        assert!(err.contains("302") && err.contains('1'), "{err}");
    });
}

/// Whether `x`, an element of it or a label of it is ALTREP.
fn holds_altrep(x: SEXP) -> bool {
    let labels = [c"names", c"dimnames", c"row.names"].map(|name| {
        // SAFETY: a symbol, on R's thread.
        x.get_attr(unsafe { sys::Rf_install(name.as_ptr()) })
    });
    x.is_altrep()
        || (x.type_of() == miniextendr_api::SEXPTYPE::VECSXP
            && (0..x.xlength()).any(|i| holds_altrep(x.vector_elt(i))))
        || labels.into_iter().any(|label| {
            matches!(
                label.type_of(),
                miniextendr_api::SEXPTYPE::STRSXP | miniextendr_api::SEXPTYPE::VECSXP
            ) && holds_altrep(label)
        })
}

#[test]
fn a_detached_frame_equals_the_selection_and_holds_no_view() {
    r_test_utils::with_r_thread(|| {
        let frame = DataFrame::try_from_sexp(
            r("local({
                 n <- 300L
                 x <- data.frame(i = 1:n + 0L, d = c(NA, NaN, seq_len(n - 2L) / 2),
                   l = rep(c(TRUE, NA, FALSE), 100), s = rep(c('a', NA, '\u{e5}'), 100),
                   f = factor(rep(c('u', NA, 'v'), 100)), row.names = paste0('r', 1:n))
                 x$z <- complex(real = 1:n, imaginary = 1)
                 x$r <- as.raw(1:n %% 256)
                 x$v <- rep(list(1L, NULL, c(a = 'x')), 100)
                 x$m <- matrix(1:(2 * n), n, dimnames = list(paste0('m', 1:n), c('a', 'b')))
                 x$t <- as.POSIXct(1:n, tz = 'UTC')
                 x$named <- setNames(as.numeric(1:n), paste0('n', 1:n))
                 x$nested <- data.frame(p = 1:n * 2L, q = letters[1:n %% 26 + 1])
                 attr(x, 'note') <- 'kept'
                 x
               })")
            .get(),
        )
        .unwrap();
        for idx in [
            vec![0, 1, 7, 299],
            (10..200).collect(),
            vec![5, 0, 5],
            vec![],
        ] {
            let view = frame.select_rows(&idx);
            let plain = view.detach().unwrap();
            assert!(!holds_altrep(plain.as_sexp()), "{} rows", idx.len());
            let same = RCall::new("identical")
                .arg(view.as_sexp())
                .arg(plain.as_sexp())
                .eval_base()
                .unwrap();
            assert_eq!(same.as_logical(), Some(true), "{} rows", idx.len());
        }
        // Nothing lazy: the same object.
        let plain = frame.select_rows(&[1, 2]).detach().unwrap();
        assert_eq!(plain.detach().unwrap().as_sexp(), plain.as_sexp());
    });
}

#[test]
fn detaching_lets_the_source_go_and_reports_a_failed_element() {
    r_test_utils::with_r_thread(|| {
        let owner = std::rc::Rc::new(());
        let held = owner.clone();
        let lazy = RVector::try_from(0..10).unwrap().map(move |x: i32| {
            let _held = &held;
            f64::from(x)
        });
        let plain = lazy.select(&[1, 2, 7]).unwrap().detach().unwrap();
        drop(lazy);
        unsafe { sys::R_gc() };
        assert_eq!(std::rc::Rc::strong_count(&owner), 1);
        assert_eq!(Vec::try_from(&plain).unwrap(), [1.0, 2.0, 7.0]);

        let failing = RVector::try_from(0..10).unwrap().try_map(|x: i32| {
            if x == 3 {
                Err("three")
            } else {
                Ok(f64::from(x))
            }
        });
        let error = failing.detach().err().unwrap().to_string();
        assert!(error.contains("three"), "{error}");
    });
}

/// The iterator reads ordinary storage directly: the values, missing and refused
/// ones included, are those of `get`, and an edit between two steps is seen.
#[test]
fn iterating_ordinary_storage_agrees_with_get() {
    fn agree<T: RVectorElement + Debug>(code: &str) {
        let x = RVector::<T>::try_from_sexp(r(code).get()).unwrap();
        let show = |v: Result<T, SexpError>| match v {
            Ok(v) => format!("{v:?}"),
            Err(e) => format!("error: {e}"),
        };
        let one_by_one: Vec<_> = (0..x.len()).map(|i| show(x.get(i))).collect();
        assert_eq!(x.iter().map(show).collect::<Vec<_>>(), one_by_one, "{code}");
        let mut back: Vec<_> = x.iter().rev().map(show).collect();
        back.reverse();
        assert_eq!(back, one_by_one, "{code}");
        assert_eq!(
            x.clone().into_iter().map(show).collect::<Vec<_>>(),
            one_by_one
        );
        assert_eq!(x.iter().nth(1).map(show).as_ref(), one_by_one.get(1));
    }
    r_test_utils::with_r_thread(|| {
        let (int, real) = ("c(1L, NA, -3L)", "c(1, NA, NaN, Inf)");
        agree::<i32>(int);
        agree::<Option<i32>>(int);
        agree::<Option<i32>>("c(1, NA, 2.5, 3e9)");
        agree::<i64>(int);
        agree::<u16>("c(1L, NA, -3L, 70000L)");
        agree::<f64>(real);
        agree::<Option<f64>>(real);
        agree::<f32>(real);
        agree::<RLogical>("c(TRUE, NA, FALSE)");
        agree::<bool>("c(TRUE, NA, FALSE)");
        agree::<Option<bool>>("c(TRUE, NA, FALSE)");
        agree::<u8>("as.raw(1:3)");
        agree::<Option<String>>("c('a', NA, 'b')");
        agree::<f64>("numeric()");
        agree::<i32>("1:5");

        let source = r("c(1, 2, 3)");
        let x = RVector::<f64>::try_from_sexp(source.get()).unwrap();
        let mut values = x.iter();
        assert_eq!(values.next().unwrap().unwrap(), 1.0);
        // SAFETY: ordinary double storage, with no Rust borrow of it.
        unsafe { *f64::dataptr_mut(source.get()).add(1) = 20.0 };
        assert_eq!(values.next().unwrap().unwrap(), 20.0);
    });
}

#[test]
fn selecting_from_a_time_series_gives_a_plain_vector() {
    r_test_utils::with_r_thread(|| unsafe {
        let x = OwnedProtect::new(r_eval_str_global("ts(c(-1, 2, 3, -4))").unwrap());
        let v = RVector::<f64>::try_from_sexp(x.get()).unwrap();
        for y in [v.filter(|v| *v > 0.0).unwrap(), v.select(&[1, 2]).unwrap()] {
            assert_eq!(Vec::try_from(&y).unwrap(), [2.0, 3.0]);
            assert!(!y.as_sexp().has_attributes());
        }
        assert!(!v.select(&[]).unwrap().as_sexp().has_attributes());

        // Other classes stay, and so does a matrix column's shape.
        let df = OwnedProtect::new(
            r_eval_str_global(
                "local({ df <- data.frame(id = 1:4)
                   df$own <- structure(ts(1:4), class = c('own', 'ts'))
                   df$mat <- ts(matrix(1:8, 4)); df })",
            )
            .unwrap(),
        );
        let df = DataFrame::from_sexp(df.get()).unwrap().select_rows(&[1, 2]);
        let env = OwnedProtect::new(r_eval_str_global("new.env()").unwrap());
        sys::Rf_defineVar(sys::Rf_install(c"df".as_ptr()), df.as_sexp(), env.get());
        let same = OwnedProtect::new(
            r_eval_str(
                "identical(df$own, structure(2:3, class = 'own')) &&
                   identical(unname(df$mat), matrix(c(2:3, 6:7), 2)) &&
                   !inherits(df$mat, 'ts') && is.null(attr(df$mat, 'tsp'))",
                env.get(),
            )
            .unwrap(),
        );
        assert!(bool::try_from_sexp(same.get()).unwrap());
    });
}

#[test]
fn frame_selection_stops_at_the_first_match_for_every_requested_name() {
    r_test_utils::with_r_thread(|| {
        use std::{cell::Cell, rc::Rc};
        let reads = Rc::new(Cell::new(0));
        let calls = reads.clone();
        let frame =
            DataFrame::try_from_sexp(r("data.frame(a=1L,b=2L,c=3L,d=4L,e=5L)").get()).unwrap();
        let names = RVector::indexed_fn(5, move |i| {
            calls.set(calls.get() + 1);
            ["x", "x", "y", "z", "spare"][i].to_owned()
        })
        .unwrap();
        frame.as_sexp().set_names(names.as_sexp());
        drop(names);
        assert_eq!(frame.select(&[]).ncol(), 0);
        assert_eq!(reads.get(), 0);
        let selected = frame.select(&["y", "x", "x"]);
        assert_eq!(reads.get(), 3);
        assert_eq!(selected.names().unwrap(), ["y", "x", "x"]);
        for (to, from) in [(0, 2), (1, 0), (2, 0)] {
            assert_eq!(
                selected.as_sexp().vector_elt(to),
                frame.as_sexp().vector_elt(from)
            );
        }
        drop(frame);
        unsafe { sys::R_gc() };
        assert_eq!(selected.column_index::<i32>(2).unwrap(), Some(1));
    });
}

#[test]
fn mixed_reader_shares_one_lazy_scan_across_expansion_bases() {
    use miniextendr_api::{DataFrameRow, FromDataFrame};
    use std::{cell::Cell, rc::Rc};

    #[derive(Debug, PartialEq, DataFrameRow)]
    struct Mixed {
        id: i32,
        #[dataframe(expand, rename = "v_2")]
        second: Vec<i32>,
        #[dataframe(expand)]
        v: Vec<i32>,
        end: i32,
    }

    r_test_utils::with_r_thread(|| {
        let reads = Rc::new(Cell::new(0));
        let frame = |expr| {
            let calls = reads.clone();
            let frame = DataFrame::try_from_sexp(r(expr).get()).unwrap();
            let names = RVector::indexed_fn(9, move |i| {
                calls.set(calls.get() + 1);
                [
                    "v_2_1", "v_2", "id", "v_1", "end", "v_2_1", "v_2_3", "v_2_02", "unused",
                ][i]
                    .to_owned()
            })
            .unwrap();
            frame.as_sexp().set_names(names.as_sexp());
            frame
        };
        let bad = frame("data.frame(a=10L,b=2L,c='bad',d=1L,e=8L,f=90L,g=30L,h=20L,i=0L)");
        let err = Vec::<Mixed>::from_dataframe(&bad).unwrap_err();
        assert!(
            err.to_string()
                .contains("column `id` could not be converted"),
            "{err}"
        );
        assert_eq!(reads.replace(0), 3);

        let input = "data.frame(a=10L,b=2L,c=7L,d=1L,e=8L,f=90L,g=30L,h=20L,i=0L)";
        let expected = [Mixed {
            id: 7,
            second: vec![10],
            v: vec![1, 2],
            end: 8,
        }];
        assert_eq!(
            Vec::<Mixed>::from_dataframe(&frame(input)).unwrap(),
            expected
        );
        assert_eq!(reads.replace(0), 9);
        #[cfg(feature = "rayon")]
        {
            assert_eq!(
                Vec::<Mixed>::from_dataframe_par(&frame(input)).unwrap(),
                expected
            );
            assert_eq!(reads.get(), 9);
        }
    });
}

#[test]
fn derived_reader_stops_on_conversion_failure_and_keeps_first_match() {
    use miniextendr_api::{DataFrameRow, FromDataFrame};
    use std::{cell::Cell, rc::Rc};

    #[derive(Debug, PartialEq, DataFrameRow)]
    struct Record {
        id: i32,
        pair: [i32; 2],
    }

    r_test_utils::with_r_thread(|| {
        let reads = Rc::new(Cell::new(0));
        let frame = |expr| {
            let calls = reads.clone();
            let frame = DataFrame::try_from_sexp(r(expr).get()).unwrap();
            let names = RVector::indexed_fn(5, move |i| {
                calls.set(calls.get() + 1);
                ["pair_2", "pair_2", "id", "pair_1", "unused"][i].to_owned()
            })
            .unwrap();
            frame.as_sexp().set_names(names.as_sexp());
            frame
        };
        let bad = frame("data.frame(a=2L,b=99L,c='wrong',d=1L,e=0L)");
        let err = Vec::<Record>::from_dataframe(&bad).unwrap_err();
        assert!(
            err.to_string()
                .contains("column `id` could not be converted"),
            "{err}"
        );
        assert_eq!(reads.replace(0), 3);

        let good = frame("data.frame(a=2L,b=99L,c=7L,d=1L,e=0L)");
        let expected = [Record {
            id: 7,
            pair: [1, 2],
        }];
        assert_eq!(Vec::<Record>::from_dataframe(&good).unwrap(), expected);
        assert_eq!(reads.get(), 4);
        #[cfg(feature = "rayon")]
        assert_eq!(Vec::<Record>::from_dataframe_par(&good).unwrap(), expected);
    });
}

#[test]
fn nested_projection_keeps_lazy_suffixes_and_first_matches_after_gc() {
    r_test_utils::with_r_thread(|| {
        let frame = DataFrame::try_from_sexp(r("data.frame(a=1L,b=2L,c=3L,d=4L)").get()).unwrap();
        let reads = std::rc::Rc::new(std::cell::Cell::new(0));
        let calls = reads.clone();
        let names = RVector::indexed_fn(4, move |i| {
            calls.set(calls.get() + 1);
            ["part_café", "part_way_x", "part_café", "part_value"][i].to_owned()
        })
        .unwrap();
        frame.as_sexp().set_names(names.as_sexp());
        drop(names);
        let child = {
            let project = frame.nested_frames([("part_way_", None), ("part_", None)]);
            assert_eq!(reads.get(), 0);
            let narrow = project(0).unwrap();
            assert_eq!(narrow.names().unwrap(), ["x"]);
            assert_eq!(narrow.column::<i32>("x").unwrap(), Some(2));
            assert_eq!(reads.get(), 4);
            unsafe { sys::R_gc() };
            let wide = project(1).unwrap();
            assert_eq!(reads.get(), 4);
            wide
        };
        drop(frame);
        unsafe { sys::R_gc() };
        assert_eq!(child.names().unwrap(), ["café", "way_x", "café", "value"]);
        for (i, expected) in [1, 2, 1, 4].into_iter().enumerate() {
            assert_eq!(child.column_index::<i32>(i).unwrap(), Some(expected));
        }
    });
}

#[test]
fn selection_shares_positions_with_lazy_names_after_gc() {
    r_test_utils::with_r_thread(|| {
        use std::{cell::Cell, rc::Rc};
        let reads = Rc::new(Cell::new(0));
        let (repeated, dense, sparse) = {
            let calls = reads.clone();
            let names = RVector::indexed_fn(4099, move |i| {
                calls.set(calls.get() + 1);
                (i != 2).then(|| format!("n{i}"))
            })
            .unwrap();
            let x = RVector::try_from(0..4099).unwrap();
            x.as_sexp().set_names(names.as_sexp());
            let repeated = x.select(&[4098, 2, 4098, 0]).unwrap();
            let dense = x.filter(|i| i % 2 == 0).unwrap();
            let sparse = x.filter(|i| *i == 1 || *i == 4097).unwrap();
            assert_eq!(dense.get(2049).unwrap(), 4098);
            (
                repeated.names().unwrap().unwrap(),
                dense.names().unwrap().unwrap(),
                sparse.names().unwrap().unwrap(),
            )
        };
        unsafe { sys::R_gc() };
        assert_eq!(reads.get(), 0);
        assert_eq!(dense.get(2049).unwrap().as_deref(), Some("n4098"));
        assert_eq!(reads.get(), 1);
        assert_eq!(repeated.get(0).unwrap(), repeated.get(2).unwrap());
        assert_eq!(reads.get(), 1);
        assert!(repeated.get(1).unwrap().is_none());
        assert_eq!(sparse.get(1).unwrap().as_deref(), Some("n4097"));
        assert_eq!(reads.get(), 3);
    });
}

#[test]
fn frame_filter_defers_row_labels_but_repeated_rows_repair_them() {
    r_test_utils::with_r_thread(|| {
        use std::{cell::Cell, rc::Rc};
        let reads = Rc::new(Cell::new(0));
        let calls = reads.clone();
        let frame =
            miniextendr_api::DataFrame::try_from_sexp(r("data.frame(id = 1:1000)").get()).unwrap();
        let labels = RVector::indexed_fn(1000, move |i| {
            calls.set(calls.get() + 1);
            format!("row{i}")
        })
        .unwrap();
        frame.as_sexp().set_row_names(labels.as_sexp());
        drop(labels);
        let dense = frame.filter_rows("id", |v: &i32| v % 5 == 0).unwrap();
        // A sparse filter uses the same index list as arbitrary selections.
        let sparse = dense
            .filter_rows("id", |v: &i32| *v == 5 || *v == 995)
            .unwrap();
        let names = RVector::<String>::try_from_sexp(sparse.as_sexp().get_row_names()).unwrap();
        assert_eq!(reads.get(), 0);
        let repeated = dense.select_rows(&[0, 0]);
        let repaired =
            RVector::<String>::try_from_sexp(repeated.as_sexp().get_row_names()).unwrap();
        drop((frame, dense, sparse, repeated));
        unsafe { sys::R_gc() };
        assert_eq!(repaired.get(1).unwrap(), "row4.1");
        assert_eq!(reads.get(), 1);
        assert_eq!(names.get(1).unwrap(), "row994");
        assert_eq!(reads.get(), 2);
    });
}

#[test]
fn filtering_a_frame_scans_only_the_key_and_retains_only_selected_sources() {
    r_test_utils::with_r_thread(|| {
        use miniextendr_api::NamedListBuilder;
        use std::{cell::Cell, rc::Rc};
        let key = Rc::new(Cell::new(0));
        let other = Rc::new(Cell::new(0));
        let frame = {
            let mut columns = NamedListBuilder::new();
            let x = RVector::<i32>::try_from_sexp(r("1:1000").get()).unwrap();
            for (name, count) in [("key", key.clone()), ("other", other.clone())] {
                columns.push(
                    name,
                    x.map(move |v| {
                        count.set(count.get() + 1);
                        v
                    }),
                );
            }
            columns.into_data_frame().unwrap()
        };
        let selected = frame.filter_rows("key", |v: &i32| v % 5 == 0).unwrap();
        assert_eq!(selected.nrow(), 200);
        assert_eq!(key.get(), 1000);
        assert_eq!(other.get(), 0);
        let col: RVector<i32> = selected.column("other").unwrap().unwrap();
        drop(frame);
        drop(selected);
        unsafe { sys::R_gc() };
        assert_eq!(col.get(199).unwrap(), 1000);
        assert_eq!(other.get(), 1);
        assert_eq!(key.get(), 1000);
        assert_eq!(col.try_copy(..3).unwrap(), [5, 10, 15]);
        assert_eq!(other.get(), 4);
    });
}

#[test]
fn regular_positions_keep_their_order_when_the_step_breaks() {
    r_test_utils::with_r_thread(|| {
        let x = RVector::try_from(0..4099).unwrap();
        for indices in [
            &[7, 5, 3, 1][..],
            &[7, 5, 3, 5],
            &[1, 3, 1],
            &[1, 1, 1],
            &[3, 1, 1],
            &[1, 4, 7, 11],
        ] {
            let selected = x.select(indices).unwrap();
            assert!(
                Vec::try_from(&selected)
                    .unwrap()
                    .into_iter()
                    .map(|v| usize::try_from(v).unwrap())
                    .eq(indices.iter().copied())
            );
        }
        // Both sparse and bitmap fallbacks after a non-unit regular prefix.
        for step in [2, 513] {
            for extra in [false, true] {
                let mut visits = 0;
                let filtered = x
                    .filter(|i| {
                        visits += 1;
                        i % step == 1 || (extra && *i == 4098)
                    })
                    .unwrap();
                assert_eq!(visits, 4099);
                let expected = (0..4099).filter(|i| i % step == 1 || (extra && *i == 4098));
                assert!(Vec::try_from(&filtered).unwrap().into_iter().eq(expected));
            }
        }
    });
}

#[test]
fn filter_seeks_across_words_empty_pages_and_a_partial_last_page() {
    r_test_utils::with_r_thread(|| {
        let n = 4099;
        let v = (0..n).collect::<RVector<_>>();
        let predicates: [fn(i32) -> bool; 5] = [
            |i| i % 2 == 0,
            |i| (512..1024).contains(&i) || (i >= 3072 && i % 3 != 1),
            |i| i != 4050,
            |i| i % 1024 == 0,
            |i| (64..2048).contains(&i),
        ];
        for keep in predicates {
            let mut calls = 0;
            let result = v
                .filter(|&i| {
                    calls += 1;
                    keep(i)
                })
                .unwrap();
            assert_eq!(calls, n);
            let expected: Vec<_> = (0..n).filter(|&i| keep(i)).collect();
            assert_eq!(result.len(), expected.len());
            assert_eq!(result.try_copy(..).unwrap(), expected);
            for i in [0, 1, 31, 32, 63, 64, 255, 256, 511, 512, expected.len() - 1] {
                if i < expected.len() {
                    assert_eq!(result.get(i).unwrap(), expected[i]);
                    let end = (i + 601).min(expected.len());
                    assert_eq!(result.try_copy(i..end).unwrap(), &expected[i..end]);
                }
            }
        }
    });
}

#[test]
fn conditional_fold_reads_indexed_values_once_while_a_filter_keeps_positions() {
    use std::{cell::RefCell, rc::Rc};
    r_test_utils::with_r_thread(|| {
        let reads = Rc::new(RefCell::new(Vec::new()));
        let x = RVector::indexed_fn(513, {
            let reads = reads.clone();
            move |i| {
                reads.borrow_mut().push(i);
                match i {
                    1 => f64::R_NA,
                    3 => f64::NAN,
                    _ if i.is_multiple_of(2) => 1.0,
                    _ => -1.0,
                }
            }
        })
        .unwrap();
        let total = x
            .try_fold(0.0, |sum, v| Ok(if v > 0.0 { sum + v } else { sum }))
            .unwrap();
        assert_eq!(total, 257.0);
        assert!(reads.take().into_iter().eq(0..513));

        let mut tested = 0;
        let positives = x
            .filter(|v| {
                tested += 1;
                *v > 0.0
            })
            .unwrap();
        assert!(reads.take().into_iter().eq(0..513));
        assert_eq!(
            positives.try_fold(0.0, |sum, v| Ok(sum + v)).unwrap(),
            total
        );
        assert!(reads.take().into_iter().eq((0..513).step_by(2)));
        assert_eq!(tested, 513);
    });
}

#[test]
fn selected_map_reads_only_kept_values_and_observes_late_materialization() {
    r_test_utils::with_r_thread(|| {
        use std::{cell::Cell, rc::Rc};
        let visits = Rc::new(Cell::new(0));
        let src = RVector::<i32>::try_from_sexp(r("1:4099").get())
            .unwrap()
            .map({
                let visits = visits.clone();
                move |v| {
                    visits.set(visits.get() + 1);
                    v
                }
            });
        let selected = src.filter(|v| v % 3 != 0).unwrap().map(|v| v * 2);
        assert_eq!(visits.replace(0), 4099);
        let expected: Vec<_> = (1..=4099)
            .filter(|v| v % 3 != 0)
            .skip(321)
            .take(1000)
            .map(|v| v * 2)
            .collect();
        assert_eq!(selected.try_copy(321..1321).unwrap(), expected);
        assert_eq!(visits.get(), 1000);
        // Force and edit a kept slot after constructing the selection. The
        // predicate must not run again, even if the new value fails it.
        unsafe { *i32::dataptr_mut(src.as_sexp()) = 6 };
        visits.set(0);
        assert_eq!(selected.try_copy(..4).unwrap(), [12, 4, 8, 10]);
        assert_eq!(visits.get(), 0);
    });
}
// endregion

#[test]
fn native_return_policy_transfers_the_original_allocation_only_at_the_boundary() {
    r_test_utils::with_r_thread(|| unsafe {
        macro_rules! transfer {
            ($value:expr) => {{
                let values = vec![$value; 8];
                let bytes = std::mem::size_of_val(values.as_slice());
                assert!(!values.clone().__mx_return(bytes + 1).unwrap().is_altrep());
                assert!(!values.clone().into_sexp().is_altrep());
                let original = values.as_ptr();
                let result = OwnedProtect::new(values.__mx_return(bytes).unwrap());
                assert!(result.get().is_altrep());
                sys::R_gc();
                assert_eq!(sys::DATAPTR_RO(result.get()), original.cast());
            }};
        }
        transfer!(i32::MIN);
        transfer!(f64::NAN);
        transfer!(RLogical::NA);
        transfer!(Rcomplex { r: -0.0, i: 1.0 });
        transfer!(0xff_u8);

        let mut workspace = Vec::with_capacity(65);
        workspace.resize(32, 7_i32);
        assert!(!workspace.__mx_return(128).unwrap().is_altrep());
        assert!(!vec![true; 12].__mx_return(1).unwrap().is_altrep());
        assert!(![1_i32, 2].as_slice().__mx_return(1).unwrap().is_altrep());
        assert!(!vec![Some(i32::MIN)].__mx_return(1).unwrap().is_altrep());
        assert!(None::<Vec<i32>>.__mx_return(1).unwrap().is_nil());
        let values = vec![3.0_f64; 16].into_boxed_slice();
        let ptr = values.as_ptr();
        let wrapped = Ok::<_, String>(miniextendr_api::Nullable(Some(values)));
        let result = OwnedProtect::new(wrapped.__mx_return(128).unwrap());
        assert!(result.get().is_altrep());
        let v = RVector::<f64>::try_from_sexp(result.get()).unwrap();
        assert_eq!(v.try_with_slice(|s| s.as_ptr()).unwrap(), ptr);
    });
}

#[test]
fn native_edits_detach_from_rust_and_r_aliases_including_dependent_maps() {
    r_test_utils::with_r_thread(|| {
        let source = r("structure(c(1L, 2L, 3L), names=c('x','y','z'), class='tagged', unit='g')");
        let original = source.get();
        let mut x = RVector::<i32>::try_from_sexp(original).unwrap();
        // There is no other Rust handle, but R still sees the input.
        for value in x.make_mut().unwrap().iter_mut() {
            *value *= 2;
        }
        assert_ne!(original, x.as_sexp());
        assert_eq!(original.integer_elt(1), 2);
        assert_eq!(x.as_sexp().get_names().string_elt(1), SEXP::charsxp("y"));
        assert!(x.as_sexp().is_object());
        assert_eq!(
            x.as_sexp().get_class().string_elt(0),
            SEXP::charsxp("tagged")
        );
        let before = x.clone();
        let mapped = x.map(|n| n + 1);
        let mut edited = mapped.clone();
        let downstream = edited.map(|n| n * 10);
        edited.make_mut().unwrap().reverse();
        x.make_mut().unwrap()[0] = 77;
        unsafe { sys::R_gc() };
        assert!(unsafe { sys::DATAPTR_OR_NULL(mapped.as_sexp()).is_null() });
        assert!(!edited.is_altrep());
        assert_eq!(Vec::try_from(&edited).unwrap(), [7, 5, 3]);
        assert_eq!(Vec::try_from(&before).unwrap(), [2, 4, 6]);
        assert_eq!(Vec::try_from(&downstream).unwrap(), [30, 50, 70]);
        assert_eq!(Vec::try_from(&x).unwrap(), [77, 4, 6]);
        assert!(
            RVector::<u8>::try_from_iter([])
                .unwrap()
                .make_mut()
                .unwrap()
                .is_empty()
        );
        let m = r("matrix(1:6, 2, dimnames=list(c('a','b'),NULL))");
        let mut matrix = RMatrix::<i32>::try_from_sexp(m.get()).unwrap();
        matrix.make_mut().unwrap()[3] = 17;
        assert_eq!(matrix.get([1, 1]).unwrap(), 17);
        assert_eq!(m.get().integer_elt(3), 4);
        assert_eq!(matrix.as_sexp().get_dim().integer_elt(0), 2);
        assert_eq!(
            matrix.as_sexp().get_dimnames().vector_elt(0).string_elt(1),
            SEXP::charsxp("b")
        );
    });
}

#[test]
fn typed_collection_preserves_missingness_factor_levels_and_children() {
    #[derive(Debug, PartialEq, miniextendr_api::RFactor)]
    enum Shade {
        Light,
        Dark,
        Unused,
    }
    #[derive(Debug, PartialEq, miniextendr_api::MatchArg)]
    enum Mode {
        First,
        Last,
    }
    r_test_utils::with_r_thread(|| {
        let b: RVector<_> = [true, false].into_iter().collect();
        assert_eq!(Vec::try_from(&b).unwrap(), [true, false]);
        let nullable = RMatrix::from_fn([2, 1], |[i, _]| (i == 0).then_some(true)).unwrap();
        assert_eq!(nullable.get([1, 0]).unwrap(), None);
        let ints = RVector::try_from_iter([None, Some(i32::MIN), Some(i32::MAX)]).unwrap();
        assert_eq!(
            Vec::try_from(&ints).unwrap(),
            [None, Some(i32::MIN), Some(i32::MAX)]
        );
        let real: RVector<_> = [None, Some(f64::NAN), Some(-0.0)]
            .into_iter()
            .filter(|_| true)
            .collect();
        assert_eq!(real.get(0).unwrap(), None);
        assert!(real.get(1).unwrap().unwrap().is_nan());
        assert!(real.get(2).unwrap().unwrap().is_sign_negative());
        let factor: RVector<_> = [Some(Shade::Dark), None].into_iter().collect();
        assert!(factor.as_sexp().is_factor());
        assert_eq!(factor.as_sexp().get_levels().len(), 3);
        assert_eq!(Vec::try_from(&factor).unwrap(), [Some(Shade::Dark), None]);
        assert!(RVector::<i32>::try_from(&factor).is_err());
        let required = RVector::<Shade>::try_from(&factor).unwrap();
        assert_eq!(required.get(0).unwrap(), Shade::Dark);
        assert!(required.get(1).is_err());
        let empty = RVector::<Shade>::try_from_iter([]).unwrap();
        assert_eq!(empty.as_sexp().get_levels().len(), 3);
        let choices: RVector<_> = [Mode::First, Mode::Last].into_iter().collect();
        assert!(!choices.as_sexp().is_factor());
        assert_eq!(Vec::try_from(&choices).unwrap(), [Mode::First, Mode::Last]);
        let list: RVector<_> = (0..21)
            .filter(|_| true)
            .map(|i| RObject::from(std::iter::once(i).collect::<RVector<_>>()))
            .collect();
        let child = list.get(20).unwrap();
        drop(list);
        unsafe { sys::R_gc() };
        assert_eq!(child.vector::<i32>().unwrap().get(0).unwrap(), 20);
    });
}

#[test]
fn typed_collection_batches_generator_and_encoding_errors_in_output_order() {
    r_test_utils::with_r_thread(|| {
        let result = RVector::from_results((0..600).map(|i| match i {
            0 | 256 => Ok(String::from("a\0b")),
            255 | 599 => Err(SexpError::from("unavailable")),
            _ => Ok(format!("row {i}")),
        }));
        let Err(SexpError::Elements { index, .. }) = result else {
            panic!("expected text errors")
        };
        assert_eq!(index, [1, 256, 257, 600]);
        let Err(SexpError::Elements { index, .. }) =
            RVector::try_from_iter([i64::MAX, 0, i64::from(i32::MIN)])
        else {
            panic!("expected integer errors")
        };
        assert_eq!(index, [1, 3]);
    });
}

#[test]
fn updates_batch_read_edit_and_encoding_errors_before_replacing_the_handle() {
    r_test_utils::with_r_thread(|| {
        let input = r("c('ok', NA_character_, 'reject', 'nul', 'last')");
        let mut words = RVector::<String>::try_from_sexp(input.get()).unwrap();
        let mut seen = Vec::new();
        let result = words.try_update(|word| {
            seen.push(word.clone());
            match word.as_str() {
                "reject" => Err("rejected".into()),
                "nul" => Ok("bad\0text".into()),
                _ => Ok(word.to_uppercase()),
            }
        });
        let Err(SexpError::Elements { index, .. }) = result else {
            panic!("expected a single diagnostic")
        };
        assert_eq!(index, [2, 3, 4]);
        assert_eq!(seen, ["ok", "reject", "nul", "last"]);
        assert_eq!(words.as_sexp(), input.get());
        assert_eq!(words.get(0).unwrap(), "ok");
        assert_eq!(words.get(4).unwrap(), "last");

        let mut numbers = RVector::try_from_iter([1_i64, 2, 3]).unwrap();
        let original = numbers.clone();
        assert!(
            numbers
                .update(|n| if n == 3 { i64::MAX } else { n + 1 })
                .is_err()
        );
        assert_eq!(numbers.as_sexp(), original.as_sexp());
        assert_eq!(Vec::try_from(&numbers).unwrap(), [1, 2, 3]);
    });
}

#[test]
fn update_detaches_lazy_values_and_keeps_column_major_order_when_widening() {
    r_test_utils::with_r_thread(|| {
        let source = RVector::try_from_iter([Some(true), None, Some(false)]).unwrap();
        let mut flags = source.map(std::convert::identity);
        let original = flags.clone();
        let dependent = flags.map(std::convert::identity);
        flags.update(|v| v.map(|b| !b)).unwrap();
        assert!(!flags.is_altrep());
        assert_eq!(
            Vec::try_from(&flags).unwrap(),
            [Some(false), None, Some(true)]
        );
        assert_eq!(
            Vec::try_from(&dependent).unwrap(),
            [Some(true), None, Some(false)]
        );
        assert!(unsafe { sys::DATAPTR_OR_NULL(original.as_sexp()).is_null() });

        let input =
            r("matrix(c(1L, NA_integer_, 3L, 4L), 2, dimnames=list(c('a','b'),c('x','y')))");
        let mut m = RMatrix::<Option<i32>>::try_from_sexp(input.get()).unwrap();
        let mut seen = Vec::new();
        m.try_update(|v| {
            seen.push(v);
            Ok(v.map(|n| if n == 3 { i32::MIN } else { n }))
        })
        .unwrap();
        assert_eq!(seen, [Some(1), None, Some(3), Some(4)]);
        assert_eq!(m.get([1, 0]).unwrap(), None);
        assert_eq!(m.get([0, 1]).unwrap(), Some(i32::MIN));
        assert_eq!(m.as_sexp().get_dim().integer_elt(1), 2);
        assert_eq!(
            m.as_sexp().get_dimnames().vector_elt(1).string_elt(0),
            SEXP::charsxp("x")
        );
        assert_eq!(input.get().integer_elt(2), 3);
        let axis = r("array(1:2, 2, dimnames=list(day=c('Mon','Tue')))");
        let mut widened = RVector::<Option<i32>>::try_from_sexp(axis.get()).unwrap();
        widened.update(std::convert::identity).unwrap();
        let labels = widened.as_sexp().get_dimnames();
        assert_eq!(labels.get_names().string_elt(0), SEXP::charsxp("day"));
        assert_eq!(labels.vector_elt(0).string_elt(1), SEXP::charsxp("Tue"));
        let mut empty = RMatrix::<String>::from_fn([2, 0], |_| unreachable!()).unwrap();
        empty.update(|_| unreachable!()).unwrap();
        assert_eq!(empty.as_sexp().get_dim().integer_elt(1), 0);
    });
}

#[test]
fn nullable_integer_updates_keep_double_storage_and_every_attribute() {
    r_test_utils::with_r_thread(|| {
        // The edit's values must not decide whether a `Date` stays one.
        for (value, expected) in [
            (Some(3), "3"),
            (Some(i32::MIN), "-2147483648"),
            (None, "NA"),
        ] {
            let x = r("structure(c(a = 1, b = NA, c = 20000), class = 'Date', note = 'kept')");
            let expected = r(&format!(
                "structure(c(a = {expected}, b = NA, c = 20000), class = 'Date', note = 'kept')"
            ));
            let mut days = RVector::<Option<i32>>::try_from_sexp(x.get()).unwrap();
            days.update(|day| if day == Some(1) { value } else { day })
                .unwrap();
            assert!(days.as_sexp().is_identical(expected.get()), "{value:?}");
        }
        // The same through lazy storage, which is always double here.
        let mut lazy = RVector::<i32>::try_from_sexp(r("1:3").get())
            .unwrap()
            .map(Some);
        lazy.update(|v| v).unwrap();
        assert!(lazy.as_sexp().is_identical(r("c(1, 2, 3)").get()));
        // Integers widen only for a present minimum.
        let x = r("structure(c(1L, NA), class = 'Date')");
        let mut days = RVector::<Option<i32>>::try_from_sexp(x.get()).unwrap();
        days.update(|day| day.map(|day| day + 1)).unwrap();
        let expected = r("structure(c(2L, NA), class = 'Date')");
        assert!(days.as_sexp().is_identical(expected.get()));
        days.update(|day| day.map(|_| i32::MIN)).unwrap();
        assert!(days.as_sexp().is_identical(r("c(-2147483648, NA)").get()));
    });
}

#[test]
fn updates_keep_declared_factor_levels_but_never_tag_character_labels_as_factors() {
    #[derive(Debug, PartialEq, miniextendr_api::RFactor)]
    enum Shade {
        Light,
        Dark,
        Unused,
    }
    #[derive(Debug, PartialEq, miniextendr_api::MatchArg)]
    enum Choice {
        Light,
        Dark,
    }
    r_test_utils::with_r_thread(|| {
        let input = r(
            "structure(ordered(c('Light', NA), levels=c('Light','Dark','Unused')), names=c('a','b'))",
        );
        let mut shades = RVector::<Option<Shade>>::try_from_sexp(input.get()).unwrap();
        shades.update(|v| v.map(|_| Shade::Dark)).unwrap();
        assert!(shades.as_sexp().inherits_class(c"ordered"));
        assert_eq!(shades.as_sexp().get_levels().len(), 3);
        assert_eq!(Vec::try_from(&shades).unwrap(), [Some(Shade::Dark), None]);
        let mut choices = RVector::<Option<Choice>>::try_from_sexp(input.get()).unwrap();
        choices.update(|v| v.map(|_| Choice::Dark)).unwrap();
        let out = choices.as_sexp();
        assert!(out.get_class().is_nil());
        assert!(out.get_levels().is_nil());
        assert_eq!(out.get_names().string_elt(0), SEXP::charsxp("a"));
        assert_eq!(out.string_elt(0), SEXP::charsxp("Dark"));
        assert!(out.string_elt(1).is_na_string());
        assert_eq!(input.get().integer_elt(0), 1);
    });
}

#[test]
fn update_does_not_replace_data_frame_columns_as_unchecked_list_elements() {
    r_test_utils::with_r_thread(|| {
        let input = r("data.frame(x = 1:3)");
        let mut columns = RVector::<RObject>::try_from_sexp(input.get()).unwrap();
        assert!(columns.update(|_| unreachable!()).is_err());
        assert_eq!(columns.as_sexp(), input.get());
    });
}

#[test]
fn updates_batch_producer_failures_once_without_reading_ahead() {
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| {
        let reads = Rc::new(Cell::new(0));
        let source = RVector::try_indexed_fn(514, {
            let calls = reads.clone();
            move |i| {
                calls.set(calls.get() + 1);
                match i {
                    0 | 256 | 513 => Err("unavailable"),
                    255 => Ok(300i32),
                    512 => Ok(42),
                    _ => Ok(1),
                }
            }
        })
        .unwrap();
        let mut nullable = RVector::<Option<i32>>::try_from(&source).unwrap();
        let mut calls = 0;
        let e = nullable
            .update(|v| {
                calls += 1;
                assert_eq!(reads.get(), calls + if calls <= 255 { 1 } else { 2 });
                v
            })
            .unwrap_err();
        assert_eq!(e.to_string(), "unavailable (elements 1, 257, 514)");
        assert_eq!(calls, 511);
        assert_eq!(reads.replace(0), 514);
        assert_eq!(nullable.as_sexp(), source.as_sexp());
        let mut narrow = RVector::<i8>::try_from(&source).unwrap();
        calls = 0;
        let e = narrow
            .try_update(|v| {
                calls += 1;
                if v == 42 {
                    Err("reserved".into())
                } else {
                    Ok(v)
                }
            })
            .unwrap_err();
        assert!(e.to_string().contains("unavailable (elements 1, 257, 514)"));
        let SexpError::Elements { index, .. } = e else {
            panic!("expected a batch")
        };
        assert_eq!(index, [1, 256, 257, 513, 514]);
        assert_eq!(reads.get(), 514);
        assert_eq!(calls, 510);
        assert_eq!(narrow.as_sexp(), source.as_sexp());
        assert!(unsafe { sys::DATAPTR_OR_NULL(source.as_sexp()) }.is_null());
    });
}

#[test]
fn updates_see_buffers_published_between_edits() {
    r_test_utils::with_r_thread(|| {
        let mut x = RVector::indexed_fn(4, |i| i32::try_from(i).unwrap()).unwrap();
        let alias = x.clone();
        x.update(|n| {
            if n == 0 {
                unsafe { sys::SET_INTEGER_ELT(alias.as_sexp(), 1, 99) };
            }
            n + 1
        })
        .unwrap();
        assert_eq!(Vec::try_from(&x).unwrap(), [1, 100, 3, 4]);
        assert_eq!(Vec::try_from(&alias).unwrap(), [0, 99, 2, 3]);
        assert_ne!(x.as_sexp(), alias.as_sexp());
    });
}

#[test]
fn updates_across_blocks_batch_invalid_input_and_edit_errors() {
    r_test_utils::with_r_thread(|| {
        let source = (0..514)
            .map(|i| match i {
                255 | 512 => 0.5,
                _ => f64::from(i),
            })
            .collect::<RVector<f64>>();
        let mut values = RVector::<Option<i32>>::try_from(&source).unwrap();
        let mut visits = 0;
        let result = values.try_update(|v| {
            visits += 1;
            match v {
                Some(256 | 513) => Err("unavailable".into()),
                _ => Ok(None),
            }
        });
        let Err(SexpError::Elements { index, .. }) = result else {
            panic!("expected errors across blocks")
        };
        assert_eq!(index, [256, 257, 513, 514]);
        assert_eq!(visits, 512);
        assert_eq!(values.as_sexp(), source.as_sexp());
        assert_eq!(values.get(511).unwrap(), Some(511));
        let mut ordinary = (0..514)
            .map(|i| Some(f64::from(i)))
            .collect::<RVector<Option<f64>>>();
        ordinary
            .update(|v| {
                if v == Some(255.0) {
                    unsafe { sys::R_gc() };
                }
                v.map(|n| n + 1.0)
            })
            .unwrap();
        assert_eq!(ordinary.get(256).unwrap(), Some(257.0));
        assert_eq!(ordinary.get(513).unwrap(), Some(514.0));
    });
}

#[test]
fn rooted_text_compares_by_text_but_returns_the_original_encoding() {
    use miniextendr_api::RString;
    r_test_utils::with_r_thread(|| {
        let input = r("iconv('caf\\u00e9', from='UTF-8', to='latin1', mark=TRUE)");
        let ch = input.get().string_elt(0);
        let latin = RString::try_from_sexp(input.get()).unwrap();
        assert_eq!(latin.as_charsxp(), ch);
        assert_eq!(latin, RString::new("café").unwrap());
        let held = latin.clone();
        drop(input);
        drop(latin);
        unsafe { sys::R_gc() };
        assert_eq!(&*held, "café");
        let out = unsafe { OwnedProtect::new(held.into_sexp()) };
        assert_eq!(out.get().string_elt(0), ch);
        let missing = r("c('a', NA_character_, '')");
        reads(
            missing.get(),
            &[
                Some(RString::new("a").unwrap()),
                None,
                Some(RString::new("").unwrap()),
            ],
        );
        let v = RVector::<RString>::try_from_sexp(missing.get()).unwrap();
        assert!(v.get(1).is_err());
        assert!(RString::new("a\0b").is_err());
    });
}

#[test]
fn rooted_text_update_reuses_unchanged_slots_and_rolls_back_bad_edits() {
    use miniextendr_api::RString;
    r_test_utils::with_r_thread(|| {
        let original = r("c('one', ' two ', 'three')");
        let mut v = RVector::<RString>::try_from_sexp(original.get()).unwrap();
        let alias = v.clone();
        let err = v
            .try_update(|s| {
                if s.starts_with(' ') {
                    Ok(s)
                } else {
                    RString::new("\0")
                }
            })
            .unwrap_err();
        assert!(err.to_string().contains("1, 3"), "{err}");
        assert_eq!(v.as_sexp(), alias.as_sexp());
        v.try_update(|s| {
            if s.starts_with(' ') {
                RString::new(s.trim())
            } else {
                Ok(s)
            }
        })
        .unwrap();
        assert_ne!(v.as_sexp(), alias.as_sexp());
        for i in [0, 2] {
            assert_eq!(v.as_sexp().string_elt(i), alias.as_sexp().string_elt(i));
        }
        assert_eq!(&*v.get(1).unwrap(), "two");
        assert_eq!(&*alias.get(1).unwrap(), " two ");
    });
}

#[test]
fn scoped_visits_decode_only_the_requested_prefix_and_release_on_exit() {
    use miniextendr_api::{RString, TryFromRoot};
    r_test_utils::with_r_thread(|| {
        let input =
            r("c(iconv('caf\\u00e9', from='UTF-8', to='latin1', mark=TRUE), '', NA_character_)");
        let text = RVector::<Option<RString>>::try_from_sexp(input.get()).unwrap();
        let mut seen = Vec::new();
        text.try_for_each(|s| {
            unsafe { sys::R_gc() };
            seen.push(s.map(str::to_owned));
            Ok(())
        })
        .unwrap();
        assert_eq!(seen, [Some("café".to_owned()), Some(String::new()), None]);
        let required = RVector::<String>::try_from_sexp(input.get()).unwrap();
        let mut n = 0;
        let err = required
            .try_for_each(|_| {
                n += 1;
                Err("stop now".into())
            })
            .unwrap_err();
        assert_eq!(n, 1);
        assert!(err.to_string().contains("stop now"));
        assert!(
            required
                .try_for_each(|_| Ok(()))
                .unwrap_err()
                .to_string()
                .contains("NA")
        );
        let children =
            RVector::<RObject>::try_from_sexp(crate::rooted_lists::TransientList.into_sexp())
                .unwrap();
        let mut i = 0;
        children
            .try_for_each(|child| {
                let pair = <&[i32]>::try_from_root(child)?;
                unsafe { sys::R_gc() };
                assert_eq!(pair, &[i, i + 10]);
                i += 1;
                Ok(())
            })
            .unwrap();
        assert_eq!(i, 4);
    });
}

#[test]
fn scoped_edits_reuse_whole_text_but_encode_substrings_literals_and_owned_text() {
    use miniextendr_api::RString;
    r_test_utils::with_r_thread(|| {
        let input = r(
            "matrix(c(iconv('caf\\u00e9', from='UTF-8', to='latin1', mark=TRUE), 'prefix', 'cat', ' new ', 'drop', NA_character_), nrow=2)",
        );
        let mut matrix = RMatrix::<Option<RString>>::try_from_sexp(input.get()).unwrap();
        matrix
            .try_update_with(|s| {
                Ok(match s {
                    Some("prefix") => s.map(|s| s[..3].into()),
                    Some("cat") => Some("dog".into()),
                    Some(" new ") => Some("NEW".to_owned().into()),
                    Some("drop") => None,
                    None => Some("".into()),
                    other => other.map(Into::into),
                })
            })
            .unwrap();
        let dst = matrix.as_sexp();
        assert_ne!(dst, input.get());
        assert_eq!(dst.string_elt(0), input.get().string_elt(0));
        assert_eq!(dst.get_dim(), input.get().get_dim());
        let text = RVector::<Option<String>>::try_from_sexp(dst).unwrap();
        assert_eq!(
            Vec::try_from(&text).unwrap(),
            [
                Some("café"),
                Some("pre"),
                Some("dog"),
                Some("NEW"),
                None,
                Some("")
            ]
            .map(|s| s.map(str::to_owned))
        );
        assert!(input.get().string_elt(5).is_na_string());
    });
}

#[test]
fn scoped_edit_batches_failures_without_publishing_a_partial_result() {
    r_test_utils::with_r_thread(|| {
        let input = r("c('ok', NA_character_, 'reject', 'nul', 'last')");
        let mut words = RVector::<String>::try_from_sexp(input.get()).unwrap();
        let mut seen = Vec::new();
        let err = words
            .try_update_with(|s| {
                seen.push(s.to_owned());
                match s {
                    "reject" => Err("rejected".into()),
                    "nul" => Ok("bad\0text".into()),
                    _ => Ok(s.to_uppercase().into()),
                }
            })
            .unwrap_err();
        let SexpError::Elements { index, .. } = err else {
            panic!("expected a single diagnostic")
        };
        assert_eq!(index, [2, 3, 4]);
        assert_eq!(seen, ["ok", "reject", "nul", "last"]);
        assert_eq!(words.as_sexp(), input.get());
        assert_eq!(words.get(0).unwrap(), "ok");
    });
}

#[test]
fn scoped_edits_keep_uncached_children_alive_and_distinguish_null_from_keep() {
    use miniextendr_api::{RString, TryFromRoot};
    r_test_utils::with_r_thread(|| {
        let mut text =
            RVector::<RString>::try_from_sexp(crate::rooted_strings::TransientStrings.into_sexp())
                .unwrap();
        let mut observed = String::new();
        text.try_update_with(|s| {
            observed.push_str(s);
            unsafe { sys::R_gc() };
            Ok(s.into())
        })
        .unwrap();
        assert_eq!(&*text.get(0).unwrap(), observed);
        let mut items =
            RVector::<RObject>::try_from_sexp(crate::rooted_lists::TransientList.into_sexp())
                .unwrap();
        let alias = items.clone();
        items
            .try_update_with(|child| {
                let pair = <&[i32]>::try_from_root(child)?;
                unsafe { sys::R_gc() };
                match pair[0] {
                    0 => RObject::try_from_sexp(SEXP::nil()).map(Some),
                    2 => RObject::try_from_sexp(42_i32.into_sexp()).map(Some),
                    _ => Ok(None),
                }
            })
            .unwrap();
        unsafe { sys::R_gc() };
        assert!(items.get(0).unwrap().is_null());
        assert!(!alias.get(0).unwrap().is_null());
        for (i, expected) in [(1, vec![1, 11]), (2, vec![42]), (3, vec![3, 13])] {
            assert_eq!(
                Vec::try_from(items.get(i).unwrap().vector::<i32>().unwrap()).unwrap(),
                expected
            );
        }
        let original = items.clone();
        let result = items.try_update_with(|child| {
            if child.get().is_nil() {
                Ok(None)
            } else {
                Err("bad child".into())
            }
        });
        let Err(SexpError::Elements { index, .. }) = result else {
            panic!("expected batched list errors")
        };
        assert_eq!(index, [2, 3, 4]);
        assert_eq!(items.as_sexp(), original.as_sexp());
    });
}

#[test]
fn one_pass_iterator_shares_a_prefix_not_writable_storage() {
    r_test_utils::with_r_thread(|| unsafe {
        use std::{cell::Cell, rc::Rc};
        let count = Rc::new(Cell::new(0));
        let calls = count.clone();
        // Neither the source nor the captured environment needs Clone.
        struct Cursor(i32);
        let mut next = Cursor(0);
        let source = RVector::lazy((0..600).inspect(move |&i| {
            let Cursor(expected) = &mut next;
            assert_eq!(i, *expected);
            *expected += 1;
            calls.set(calls.get() + 1);
        }))
        .unwrap();
        let duplicate = RVector::<i32>::try_from_sexp(sys::Rf_duplicate(source.as_sexp())).unwrap();
        let fused = source.map(|i| i * 2);
        assert!(source.is_altrep() && duplicate.is_altrep());
        assert_eq!(source.len(), 600);
        assert_eq!(count.get(), 0);
        assert_eq!(source.get(42).unwrap(), 42);
        assert_eq!(count.get(), 43);
        assert_eq!(duplicate.try_copy(13..16).unwrap(), [13, 14, 15]);
        assert_eq!(count.get(), 43);
        assert_eq!(
            fused.try_copy(41..299).unwrap(),
            (41..299).map(|i| i * 2).collect::<Vec<_>>()
        );
        assert_eq!(count.get(), 299);
        assert!(sys::DATAPTR_OR_NULL(source.as_sexp()).is_null());
        *i32::dataptr_mut(duplicate.as_sexp()).add(42) = -1;
        assert_eq!(count.get(), 600);
        sys::R_gc();
        assert_eq!(source.get(42).unwrap(), 42);
        assert_eq!(duplicate.get(42).unwrap(), -1);
        assert_eq!(fused.get(42).unwrap(), 84);
        assert_eq!(source.get(599).unwrap(), 599);
        assert_eq!(count.get(), 600);
    });
}

#[test]
fn iterator_prefix_stops_at_the_boundary_or_first_none() {
    r_test_utils::with_r_thread(|| {
        let never = || -> Option<i32> { panic!("should not probe the source") };
        assert!(RVector::lazy_prefix(std::iter::from_fn(never), usize::MAX).is_err());
        let empty = RVector::lazy_prefix(std::iter::from_fn(never), 0).unwrap();
        assert!(Vec::try_from(&empty).unwrap().is_empty());
        let exact = RVector::lazy_prefix(
            (1..).filter(|i| i % 2 == 0).inspect(|&i| assert!(i <= 8)),
            4,
        )
        .unwrap();
        assert_eq!(Vec::try_from(&exact).unwrap(), [2, 4, 6, 8]);
        let mut step = 0;
        let short = RVector::lazy_prefix(
            std::iter::from_fn(move || {
                step += 1;
                (step != 3).then_some(step)
            }),
            5,
        )
        .unwrap();
        assert!(short.get(4).is_err());
        assert!(short.try_copy(0..5).is_err());
        assert!(short.get(2).is_err());
        assert_eq!(short.try_copy(0..2).unwrap(), [1, 2]);
    });
}

#[test]
fn panicking_iterator_is_never_retried() {
    r_test_utils::with_r_thread(|| {
        use std::{cell::Cell, rc::Rc};
        let count = Rc::new(Cell::new(0));
        let calls = count.clone();
        let x = RVector::lazy((0..4).inspect(move |&i| {
            calls.set(calls.get() + 1);
            assert_ne!(i, 1, "lost item");
        }))
        .unwrap();
        assert!(x.get(2).is_err());
        assert!(x.get(1).is_err());
        assert_eq!(count.get(), 2);
    });
}

#[test]
fn registered_iterators_reuse_all_map_encodings() {
    r_test_utils::with_r_thread(|| {
        macro_rules! check {
            ($data:expr) => {{
                let items = $data;
                let x = RVector::lazy(items.into_iter()).unwrap();
                assert!(x.is_altrep());
                reads(x.as_sexp(), &items);
            }};
        }
        check!([0_u8, 255]);
        check!([1.5, 2.5]);
        check!([false, true]);
        check!([RLogical::FALSE, RLogical::NA]);
        check!([Rcomplex { r: 1.0, i: 2.0 }]);
        check!([Some(Rcomplex { r: 1.0, i: 2.0 }), None]);
        check!([Some(5.5), None]);
        check!([Some(true), None, Some(false)]);
        check!([Some(RLogical::TRUE), None]);
        check!([Some(i32::MIN), None, Some(i32::MAX)]);
        let flags = RVector::lazy([true, false].into_iter()).unwrap();
        assert_eq!(Vec::try_from(flags.map(|v| !v)).unwrap(), [false, true]);
    });
}

#[test]
fn vector_iterators_skip_unrequested_indices_and_share_only_the_root() {
    use std::{cell::RefCell, rc::Rc};
    fn check_traits<
        I: DoubleEndedIterator + ExactSizeIterator + std::iter::FusedIterator + Clone,
    >(
        _: &I,
    ) {
    }
    r_test_utils::with_r_thread(|| {
        let reads = Rc::new(RefCell::new(Vec::new()));
        let calls = reads.clone();
        let x = RVector::<i32>::try_from_sexp(r("1:1000000").get())
            .unwrap()
            .map(move |i| {
                calls.borrow_mut().push(i);
                i
            });
        let mut borrowed = (&x).into_iter();
        check_traits(&borrowed);
        assert_eq!(borrowed.nth(999_990).unwrap().unwrap(), 999_991);
        assert_eq!(borrowed.nth_back(2).unwrap().unwrap(), 999_998);
        assert_eq!(borrowed.size_hint(), (6, Some(6)));
        assert_eq!(borrowed.clone().count(), 6);
        assert!(borrowed.nth(usize::MAX).is_none());
        assert!(borrowed.next_back().is_none());
        assert_eq!(*reads.borrow(), [999_991, 999_998]);
        let mut owned = x.into_iter();
        check_traits(&owned);
        unsafe { sys::R_gc() };
        let mut other = owned.clone();
        assert_eq!(owned.next_back().unwrap().unwrap(), 1_000_000);
        assert_eq!(other.next().unwrap().unwrap(), 1);
        assert_eq!(owned.len(), 999_999);
        assert_eq!(Iterator::last(owned).unwrap().unwrap(), 999_999);
        assert_eq!(*reads.borrow(), [999_991, 999_998, 1_000_000, 1, 999_999]);
    });
}

#[test]
fn vector_iteration_keeps_non_clone_items_and_errors_as_values() {
    #[derive(Debug, PartialEq, miniextendr_api::RFactor)]
    enum Shade {
        Light,
        Dark,
    }
    r_test_utils::with_r_thread(|| {
        let x: RVector<_> = [Shade::Light, Shade::Dark].into_iter().collect();
        let mut seen = Vec::new();
        for shade in &x {
            seen.push(shade.unwrap());
        }
        assert_eq!(seen, [Shade::Light, Shade::Dark]);
        let cycle = x.into_iter().cycle().take(3);
        let y = RVector::from_results(cycle).unwrap();
        assert_eq!(
            Vec::try_from(&y).unwrap(),
            [Shade::Light, Shade::Dark, Shade::Light]
        );
        let input = r("c(TRUE, NA, FALSE)");
        let mut items = RVector::<bool>::try_from_sexp(input.get())
            .unwrap()
            .into_iter();
        assert!(items.next().unwrap().unwrap());
        assert!(items.next().unwrap().is_err());
        assert!(!items.next().unwrap().unwrap());
        assert!(items.next().is_none());
    });
}

#[test]
fn lazy_pipeline_arrays_bound_and_reuse_the_flat_cursor() {
    r_test_utils::with_r_thread(|| {
        let x = RMatrix::lazy([2, 3], (0..).inspect(|&i| assert!(i < 6))).unwrap();
        assert_eq!(x.get([0, 2]).unwrap(), 4);
        assert_eq!(
            (&x).into_iter()
                .rev()
                .collect::<Result<Vec<_>, _>>()
                .unwrap(),
            [5, 4, 3, 2, 1, 0]
        );
        assert_eq!(
            x.into_iter().collect::<Result<Vec<_>, _>>().unwrap(),
            [0, 1, 2, 3, 4, 5]
        );
        let empty =
            RMatrix::<i32>::lazy([0, 3], std::iter::from_fn(|| panic!("empty source read")))
                .unwrap();
        assert_eq!(empty.iter().len(), 0);
        assert!(RMatrix::lazy([usize::MAX, 2], 0..).is_err());
        let m =
            RMatrix::try_lazy([2, 2], [Ok(1), Err("bad cell"), Ok(3), Ok(4)].into_iter()).unwrap();
        assert_eq!(m.get([1, 1]).unwrap(), 4);
        assert!(m.get([1, 0]).unwrap_err().to_string().contains("bad cell"));
    });
}

#[test]
fn lazy_pipeline_caches_errors_and_skips_them_outside_the_requested_range() {
    r_test_utils::with_r_thread(|| {
        let x = RVector::try_lazy((0..6).map(|i| match i {
            1 => Err("first failure"),
            4 => Err("last failure"),
            _ => Ok(i),
        }))
        .unwrap();
        assert_eq!(x.get(5).unwrap(), 5);
        assert_eq!(x.try_copy(2..4).unwrap(), [2, 3]);
        for _ in 0..2 {
            let msg = x.try_copy(0..6).unwrap_err().to_string();
            assert!(
                msg.contains("first failure") && msg.contains("last failure"),
                "{msg}"
            );
        }
        assert_eq!(x.get(0).unwrap(), 0);
    });
}

#[test]
fn lazy_pipeline_text_growth_and_duplicates_never_replay() {
    r_test_utils::with_r_thread(|| unsafe {
        use std::{cell::Cell, rc::Rc};
        let count = Rc::new(Cell::new(0));
        let seen = count.clone();
        let v = RVector::lazy(
            (0..50)
                .inspect(move |_| seen.set(seen.get() + 1))
                .map(|i| (i != 1).then(|| format!("α{i}"))),
        )
        .unwrap();
        assert_eq!(count.get(), 0);
        let copy =
            RVector::<Option<String>>::try_from_sexp(sys::Rf_duplicate(v.as_sexp())).unwrap();
        assert_eq!(copy.get(1).unwrap(), None);
        assert_eq!(count.get(), 2);
        let original = v.as_sexp().string_elt(0);
        assert_eq!(v.get(30).unwrap().as_deref(), Some("α30"));
        sys::R_gc();
        assert_eq!(copy.as_sexp().string_elt(0), original);
        assert_eq!(count.get(), 31);
        copy.as_sexp().set_string_elt(0, SEXP::charsxp("edit"));
        assert_eq!(v.get(0).unwrap().as_deref(), Some("α0"));
        assert_eq!(copy.get(0).unwrap().as_deref(), Some("edit"));
        assert_eq!(count.get(), 50);
    });
}

#[test]
fn lazy_pipeline_character_failures_are_distinct_from_na() {
    r_test_utils::with_r_thread(|| {
        let v = RVector::try_lazy_prefix(
            [
                Err("failed label"),
                Ok(Some("a\0b".to_owned())),
                Ok(None),
                Ok(Some("ok".to_owned())),
            ]
            .into_iter(),
            5,
        )
        .unwrap();
        assert_eq!(v.get(3).unwrap().as_deref(), Some("ok"));
        assert!(v.get(0).unwrap_err().to_string().contains("failed label"));
        assert!(v.get(1).unwrap_err().to_string().contains("embedded NUL"));
        assert!(v.get(4).is_err());
        assert_eq!(v.get(2).unwrap(), None);
        let t =
            RVector::lazy((0..4).map(|i| miniextendr_api::RString::new(i.to_string()).unwrap()))
                .unwrap();
        let s = t.get(2).unwrap();
        assert_eq!(s.as_charsxp(), t.as_sexp().string_elt(2));
    });
}

#[test]
fn lazy_pipeline_lists_trace_children_after_growth_and_source_drop() {
    r_test_utils::with_r_thread(|| unsafe {
        let v = RVector::try_lazy(
            (0..32)
                .map(|i| RObject::try_from_sexp(if i == 1 { SEXP::nil() } else { i.into_sexp() })),
        )
        .unwrap();
        let copy = RVector::<RObject>::try_from_sexp(sys::Rf_duplicate(v.as_sexp())).unwrap();
        let first = v.get(0).unwrap().as_sexp();
        assert!(v.get(1).unwrap().as_sexp().is_nil());
        assert_eq!(
            v.get(18).unwrap().vector::<i32>().unwrap().get(0).unwrap(),
            18
        );
        drop(v);
        sys::R_gc();
        assert_eq!(copy.get(0).unwrap().as_sexp(), first);
        assert_eq!(
            copy.get(0)
                .unwrap()
                .vector::<i32>()
                .unwrap()
                .get(0)
                .unwrap(),
            0
        );
    });
}

#[test]
fn lazy_pipeline_partial_pointer_sources_roundtrip_through_r() {
    r_test_utils::with_r_thread(|| unsafe {
        let labels =
            RMatrix::lazy([2, 10], (0..).map(|i| (i != 1).then(|| format!("α{i}")))).unwrap();
        let x = OwnedProtect::new(labels.as_sexp());
        assert_eq!(labels.get([1, 0]).unwrap(), None);
        let saved = crate::roundtrip(&x);
        let decoded = RMatrix::<Option<String>>::try_from_sexp(saved.get()).unwrap();
        assert_eq!(decoded.get([1, 0]).unwrap(), None);
        assert_eq!(decoded.get([0, 9]).unwrap().as_deref(), Some("α18"));
        drop(saved);
        drop(x);
        let list = RVector::try_lazy(
            (0..20)
                .map(|i| RObject::try_from_sexp(if i == 1 { SEXP::nil() } else { i.into_sexp() })),
        )
        .unwrap();
        let x = OwnedProtect::new(list.as_sexp());
        assert!(list.get(1).unwrap().as_sexp().is_nil());
        let saved = crate::roundtrip(&x);
        let decoded = RVector::<RObject>::try_from_sexp(saved.get()).unwrap();
        assert!(decoded.get(1).unwrap().as_sexp().is_nil());
        assert_eq!(
            decoded
                .get(19)
                .unwrap()
                .vector::<i32>()
                .unwrap()
                .get(0)
                .unwrap(),
            19
        );
    });
}

#[test]
fn generated_child_batches_group_errors_at_selected_positions_only() {
    r_test_utils::with_r_thread(|| {
        macro_rules! check { ($ty:ty, $value:expr) => {{
            for indexed in [true, false] {
                let calls = std::rc::Rc::new(std::cell::Cell::new(0));
                let reads = calls.clone();
                let make = move |i| {
                    reads.set(reads.get()+1);
                    if matches!(i,2|5) {Err("element 9: bad child")} else { Ok($value) }
                };
                let x = if indexed {
                    RVector::<$ty>::try_indexed_fn(6, make).unwrap()
                } else {
                    RVector::<$ty>::try_lazy((0..6).map(make)).unwrap()
                };
                let mut v = x.select(&[5, 0, 2, 5, 1]).unwrap();
                let old = v.as_sexp();
                drop(x);
                let mut edits = 0;
                for e in [v.try_copy(..).err().unwrap(), v.update(|value| { edits+=1; value }).unwrap_err(), v.try_update_with(|_| {edits+=1; Ok(None)}).unwrap_err()] {
                    assert_eq!(e.to_string(), "element 9: bad child (elements 1, 3, 4)");
                    assert!(matches!(e, SexpError::Elements {index,..} if index == [1,3,4]));
                }
                assert_eq!(edits,4);
                assert_eq!(calls.get(), if indexed {11} else {6});
                assert_eq!(v.as_sexp(),old);
                assert!(unsafe {sys::DATAPTR_OR_NULL(old)}.is_null());
                assert!(v.get(0).err().unwrap().to_string().contains("element 6: element 9: bad child"));
                assert!(v.try_for_each(|_| unreachable!()).unwrap_err().to_string().contains("element 6:"));
                assert!(v.get(1).is_ok());
            }
        }}; }
        check!(Option<String>, None);
        check!(RObject, RObject::try_from_sexp(SEXP::nil()).unwrap());
    });
}

#[test]
fn generated_choice_and_retained_string_views_share_child_errors() {
    #[derive(Debug, PartialEq, miniextendr_api::MatchArg)]
    enum Choice {
        Light,
    }
    r_test_utils::with_r_thread(|| {
        let x = RVector::try_indexed_fn(520, |i| {
            if matches!(i, 2 | 256 | 519) {
                Err("bad label")
            } else {
                Ok("Light".to_owned())
            }
        })
        .unwrap();
        let mut choices = RVector::<Choice>::try_from(&x).unwrap();
        let mut retained = RVector::<miniextendr_api::RString>::try_from(&x).unwrap();
        for e in [
            Vec::try_from(&choices).unwrap_err(),
            choices.update(|v| v).unwrap_err(),
            Vec::try_from(&retained).err().unwrap(),
            retained.try_update_with(|s| Ok(s.into())).unwrap_err(),
        ] {
            assert_eq!(e.to_string(), "bad label (elements 3, 257, 520)");
        }
        assert_eq!(choices.get(0).unwrap(), Choice::Light);
    });
}

#[test]
fn indexed_children_reuse_regular_and_scattered_slots_after_retries() {
    use std::{cell::RefCell, rc::Rc};
    r_test_utils::with_r_thread(|| unsafe {
        let seen = Rc::new(RefCell::new([0; 257]));
        let calls = seen.clone();
        let x = RVector::try_indexed_fn(257, move |i| {
            let mut reads = calls.borrow_mut();
            reads[i] += 1;
            if i % 7 == 0 && reads[i] == 1 {
                return Err("retry");
            }
            Ok((i % 5 != 0).then(|| i.to_string()))
        })
        .unwrap();
        let dup = RVector::<Option<String>>::try_from_sexp(sys::Rf_duplicate(x.as_sexp())).unwrap();
        for i in (0..8)
            .chain((8..257).rev().step_by(4))
            .chain((8..257).step_by(5))
            .chain((0..257).map(|i| (i * 37) % 257))
            .chain((0..257).rev())
        {
            if i % 7 == 0 && seen.borrow()[i] == 0 {
                assert!(x.get(i).is_err());
            }
            let expected = (i % 5 != 0).then(|| i.to_string());
            assert_eq!(dup.get(i).unwrap(), expected);
            assert_eq!(x.get(i).unwrap(), expected);
        }
        drop(x);
        sys::R_gc();
        for (i, label) in Vec::try_from(&dup).unwrap().into_iter().enumerate() {
            assert_eq!(label, (i % 5 != 0).then(|| i.to_string()));
            assert_eq!(seen.borrow()[i], 1 + usize::from(i % 7 == 0));
        }
        assert!(sys::DATAPTR_OR_NULL(dup.as_sexp()).is_null());
    });
}

#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, RNativeType)]
struct NativeId(i32);

#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, RNativeType)]
struct Labeled<T: RNativeType> {
    value: T,
}

#[test]
fn nested_native_views_collect_failures_across_blocks_without_editing_bad_slots() {
    r_test_utils::with_r_thread(|| {
        let source = RVector::try_indexed_fn(520, |i| match i {
            2 | 256 | 519 => Err("bad id"),
            1 => Ok(i32::MIN),
            _ => Ok(i32::try_from(i).unwrap()),
        })
        .unwrap();
        let mut ids = RVector::<Labeled<NativeId>>::try_from(&source).unwrap();
        let expected = "bad id (elements 3, 257, 520)";
        let mut edited = Vec::new();
        let error = ids
            .update(|id| {
                edited.push(id.value.0);
                id
            })
            .unwrap_err();
        assert_eq!(error.to_string(), expected);
        assert_eq!(ids.as_sexp(), source.as_sexp());
        assert_eq!(edited.len(), 517);
        assert_eq!(&edited[..3], &[0, i32::MIN, 3]);
        let mut calls = 0;
        let err = ids
            .filter(|_| {
                calls += 1;
                true
            })
            .err()
            .unwrap();
        assert_eq!(err.to_string(), expected);
        assert_eq!(calls, 517);
        let err = ids
            .try_fold((), |(), _| panic!("failed block reached reducer"))
            .unwrap_err();
        assert_eq!(err.to_string(), expected);
        let mapped = ids.map(|id| id.value.0);
        assert_eq!(Vec::try_from(&mapped).unwrap_err().to_string(), expected);
        assert_eq!(mapped.get(1).unwrap(), i32::MIN);
        assert!(unsafe { sys::DATAPTR_OR_NULL(source.as_sexp()) }.is_null());
    });
}

#[test]
fn nested_native_rows_report_only_selected_positions_and_respect_published_buffers() {
    r_test_utils::with_r_thread(|| {
        let matrix = RMatrix::try_indexed_fn([3, 520], |[r, j]| match (r, j) {
            (1, 3 | 256 | 519) => Err("bad id"),
            (1, _) => Ok(9i32),
            _ => panic!("gap read"),
        })
        .unwrap();
        let ids = RMatrix::<Labeled<NativeId>>::try_from(&matrix).unwrap();
        let row = ids.row(1).unwrap();
        let expected = "bad id (elements 11, 770, 1559)";
        assert_eq!(Vec::try_from(&row).unwrap_err().to_string(), expected);
        assert_eq!(row.try_copy_to_r().err().unwrap().to_string(), expected);
        assert!(unsafe { sys::DATAPTR_OR_NULL(matrix.as_sexp()) }.is_null());

        let matrix =
            RMatrix::indexed_fn([2, 4], |[r, j]| i32::try_from(2 * j + r).unwrap()).unwrap();
        let ids = RMatrix::<Labeled<NativeId>>::try_from(&matrix).unwrap();
        let row = ids.row(1).unwrap();
        assert_eq!(Vec::try_from(&row).unwrap()[2].value.0, 5);
        unsafe { sys::SET_INTEGER_ELT(matrix.as_sexp(), 5, 42) };
        assert_eq!(row.try_copy_to_r().unwrap().get(2).unwrap().value.0, 42);
        let mut ids = ids.values().clone();
        ids.update(|x| Labeled {
            value: NativeId(x.value.0 + 1),
        })
        .unwrap();
        assert_eq!(ids.get(5).unwrap().value.0, 43);
        assert_eq!(matrix.get([1, 2]).unwrap(), 42);
    });
}

#[test]
fn native_newtypes_are_lazy_inputs_and_outputs_of_the_same_physical_family() {
    fn identity<T: miniextendr_api::rvector::MapElement>(x: &RVector<T>) -> RVector<T> {
        x.map(std::convert::identity)
    }
    fn check<T: RNativeType + RVectorElement + PartialEq + Debug>(value: T) {
        let wrapped = Labeled {
            value: Labeled { value },
        };
        let indexed = RVector::indexed_fn(3, move |_| wrapped).unwrap();
        let lazy = RVector::lazy([wrapped; 2].into_iter()).unwrap();
        let both = identity(&indexed).chain(&lazy).unwrap();
        drop(indexed);
        drop(lazy);
        unsafe { sys::R_gc() };
        assert_eq!(both.as_sexp().type_of(), T::SEXP_TYPE);
        assert_eq!(both.get(4).unwrap(), wrapped);
        assert_eq!(Vec::try_from(&both).unwrap(), [wrapped; 5]);
        let native = RVector::<T>::try_from(&both).unwrap();
        assert_eq!(Vec::try_from(&native).unwrap(), [value; 5]);
        assert!(unsafe { sys::DATAPTR_OR_NULL(both.as_sexp()) }.is_null());
    }
    r_test_utils::with_r_thread(|| {
        check(i32::MIN);
        check(0.125_f64);
        check(RLogical::NA);
        check(u8::MAX);
        check(Rcomplex { r: 4.0, i: -2.0 });
        let real = RVector::indexed_fn(2, |i| Labeled {
            value: if i == 0 { f64::R_NA } else { f64::NAN },
        })
        .unwrap();
        let plain = RVector::<Option<f64>>::try_from(&identity(&real)).unwrap();
        assert_eq!(plain.get(0).unwrap(), None);
        assert!(plain.get(1).unwrap().unwrap().is_nan());
    });
}

#[test]
fn wrapped_output_composes_across_types_and_keeps_failures_lazy() {
    r_test_utils::with_r_thread(|| {
        let calls = std::rc::Rc::new(std::cell::Cell::new(0));
        let reads = calls.clone();
        let ids = RVector::try_indexed_fn(520, move |i| {
            reads.set(reads.get() + 1);
            match i {
                2 | 256 | 519 => Err("bad id"),
                _ => Ok(NativeId(i32::try_from(i).unwrap())),
            }
        })
        .unwrap();
        let halves = ids.map(|id| Labeled {
            value: f64::from(id.0) * 0.5,
        });
        let sum = halves
            .zip_map(&halves, |a, b| Labeled {
                value: a.value + b.value,
            })
            .unwrap();
        drop(halves);
        drop(ids);
        unsafe { sys::R_gc() };
        assert_eq!(calls.get(), 0);
        assert_eq!(sum.get(518).unwrap().value, 518.0);
        assert_eq!(calls.replace(0), 1);
        let message = Vec::try_from(&sum).unwrap_err().to_string();
        for side in ["left", "right"] {
            assert!(
                message.contains(&format!("{side} input: bad id (elements 3, 257, 520)")),
                "{message}"
            );
        }
        assert_eq!(calls.get(), 520);
        assert_eq!(sum.get(0).unwrap().value, 0.0);
        assert!(unsafe { sys::DATAPTR_OR_NULL(sum.as_sexp()) }.is_null());
    });
}

#[test]
fn rust_reads_return_slot_errors_without_reporting_provider_panics() {
    use miniextendr_api::panic_telemetry::{
        PanicSource, clear_panic_telemetry_hook, set_panic_telemetry_hook,
    };
    r_test_utils::with_r_thread(|| {
        let ids = RVector::try_indexed_fn(520, |i| match i {
            2 | 256 | 519 => Err("bad id"),
            _ => Ok(NativeId(7)),
        })
        .unwrap();
        let plain = RVector::<i32>::try_from(&ids).unwrap();
        let nullable = RVector::<Option<i32>>::try_from(&ids).unwrap();
        let narrow = RVector::<i8>::try_from(&ids).unwrap();
        let selected = ids.select(&[519, 3, 2, 2]).unwrap();
        let reports = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let seen = reports.clone();
        set_panic_telemetry_hook(move |event| {
            seen.borrow_mut()
                .push((event.source, event.message.to_owned()))
        });
        let single = [
            ids.get(2).unwrap_err(),
            plain.get(2).unwrap_err(),
            nullable.get(2).unwrap_err(),
            narrow.iter().nth(2).unwrap().unwrap_err(),
            ids.try_for_each_region(|_| panic!("failed region must not reach the visitor"))
                .unwrap_err(),
        ];
        let copied = Vec::try_from(&ids).unwrap_err();
        let detached = ids.try_copy_to_r(..).err().unwrap();
        let reordered = Vec::try_from(&selected).unwrap_err();
        let before = reports.borrow().len();
        let broken = RVector::indexed_fn(2, |i| {
            assert_ne!(i, 1, "provider panic");
            17i32
        })
        .unwrap();
        let panic = Vec::try_from(&broken).unwrap_err();
        clear_panic_telemetry_hook();
        for error in single {
            assert_eq!(error.to_string(), "bad id (element 3)");
        }
        for error in [copied, detached] {
            assert_eq!(error.to_string(), "bad id (elements 3, 257, 520)");
        }
        assert_eq!(reordered.to_string(), "bad id (elements 520, 3, 3)");
        assert_eq!(before, 0, "{:?}", reports.borrow());
        assert!(panic.to_string().contains("provider panic"));
        let reports = reports.borrow();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].0, PanicSource::Altrep);
        assert!(reports[0].1.contains("provider panic"));
        assert_eq!(broken.get(0).unwrap(), 17);
        assert_eq!(ids.get(0).unwrap(), NativeId(7));
        assert!(unsafe { sys::DATAPTR_OR_NULL(ids.as_sexp()) }.is_null());
    });
}

#[test]
fn returned_altrep_errors_are_not_panics_in_r_or_rust() {
    use miniextendr_api::panic_telemetry::{clear_panic_telemetry_hook, set_panic_telemetry_hook};
    r_test_utils::with_r_thread(|| unsafe {
        let env = r("new.env()");
        let numbers =
            RVector::try_indexed_fn(5, |i| if i == 3 { Err("bad id") } else { Ok(7i32) }).unwrap();
        let labels = RVector::try_indexed_fn(5, |i| {
            if i == 3 {
                Err("bad id")
            } else {
                Ok("seven".to_owned())
            }
        })
        .unwrap();
        let rows = RVector::try_lazy((0..5).map(|i| {
            if i == 3 {
                Err("bad id")
            } else {
                Ok(RObject::try_from_sexp(r("new.env()").get()).unwrap())
            }
        }))
        .unwrap();
        let broken = RVector::indexed_fn(2, |i| {
            assert_ne!(i, 1, "provider panic");
            8i32
        })
        .unwrap();
        let numbers = numbers.select(&[3, 1, 3]).unwrap();
        let labels = labels.select(&[3, 1, 3]).unwrap();
        let rows = rows.select(&[3, 1, 3]).unwrap();
        for (name, value) in [
            (c"n", numbers.as_sexp()),
            (c"s", labels.as_sexp()),
            (c"x", rows.as_sexp()),
            (c"broken", broken.as_sexp()),
        ] {
            sys::Rf_defineVar(sys::Rf_install(name.as_ptr()), value, env.get());
        }
        let reports = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let seen = reports.clone();
        set_panic_telemetry_hook(move |event| seen.borrow_mut().push(event.message.to_owned()));
        let text = labels.get(0).err().unwrap();
        let child = rows.get(2).err().unwrap();
        drop((numbers, labels, rows, broken));
        let result = r_eval_str(
            r#"
            caught <- function(value) tryCatch(value, rust_error = identity)
            row <- x[[2]]
            for (i in c(1L, 3L)) {
                gc()
                for (e in list(caught(n[[i]]), caught(sum(n)), caught(s[[i]]), caught(x[[i]])))
                    stopifnot(identical(e$kind, 'result_err'), grepl('bad id', conditionMessage(e)))
                stopifnot(identical(x[[2]], row), identical(s[[2]], 'seven'), identical(n[[2]], 7L))
            }
            identical(caught(broken[[2]])$kind, 'panic') && identical(broken[[1]], 8L)
        "#,
            env.get(),
        );
        clear_panic_telemetry_hook();
        let ok = OwnedProtect::new(result.unwrap());
        assert!(bool::try_from_sexp(ok.get()).unwrap());
        assert_eq!(text.to_string(), "element 4: bad id");
        assert_eq!(child.to_string(), "element 4: bad id");
        let reports = reports.borrow();
        assert_eq!(reports.len(), 1, "{reports:?}");
        assert!(reports[0].contains("provider panic"));
    });
}

#[test]
fn coerced_vectors_keep_the_source_lazy_but_return_converted_values() {
    use miniextendr_api::from_r::TryFromSexpCoerced;
    r_test_utils::with_r_thread(|| {
        let reads = std::rc::Rc::new(std::cell::Cell::new(0));
        let calls = reads.clone();
        let source = RVector::<i32>::try_from(0..600).unwrap().map(move |n| {
            calls.set(calls.get() + 1);
            match n {
                0 | 256 | 599 => 0.25,
                1 => f64::from(i32::MIN),
                2 => f64::R_NA,
                _ => f64::from(n),
            }
        });
        let x = source.as_sexp();
        let converted = RVector::<Option<i32>>::try_from_sexp_coerced(x).unwrap();
        assert_ne!(converted.as_sexp(), x);
        assert_eq!(
            RVector::<Option<f64>>::try_from_sexp_coerced(x)
                .unwrap()
                .as_sexp(),
            x
        );
        assert_eq!(reads.get(), 0);
        drop(source);
        unsafe { sys::R_gc() };
        assert_eq!(converted.get(598).unwrap(), Some(598));
        assert_eq!(reads.replace(0), 1);
        let err = converted.try_copy(0..600).unwrap_err().r_reason(false);
        assert!(err.contains("elements 1, 257, 600"), "{err}");
        assert_eq!(reads.get(), 600);
        assert_eq!(converted.try_copy(1..3).unwrap(), [Some(i32::MIN), None]);
        for sexp in [x, converted.as_sexp()] {
            assert!(unsafe { sys::DATAPTR_OR_NULL(sexp) }.is_null());
        }
    });
}

#[test]
fn coerced_vectors_match_eager_numeric_and_logical_values() {
    use miniextendr_api::from_r::TryFromSexpCoerced;
    r_test_utils::with_r_thread(|| {
        for code in [
            "1:4",
            "c(1, NA_real_)",
            "c(TRUE,NA,FALSE)",
            "as.raw(c(1,255))",
            "integer()",
            "matrix(1:4,2)",
            "c(name=1)",
        ] {
            let input = r(code);
            let x = input.get();
            let ints = RVector::<i32>::try_from_sexp_coerced(x).unwrap();
            assert_eq!(
                ints.try_copy(0..ints.len()).unwrap(),
                Vec::<i32>::try_from_sexp_coerced(x).unwrap()
            );
            let reals = RVector::<Option<f64>>::try_from_sexp_coerced(x).unwrap();
            assert_eq!(
                reals.try_copy(0..reals.len()).unwrap(),
                Vec::<Option<f64>>::try_from_sexp_coerced(x).unwrap()
            );
            assert!(!ints.as_sexp().has_attributes());
            assert!(!reals.as_sexp().has_attributes());
        }
        for code in ["c(1L,NA_integer_,0L)", "c(TRUE,NA,FALSE)"] {
            let input = r(code);
            let x = input.get();
            let flags = RVector::<Option<bool>>::try_from_sexp_coerced(x).unwrap();
            assert_eq!(
                flags.try_copy(0..3).unwrap(),
                [Some(true), None, Some(false)]
            );
            let required = RVector::<bool>::try_from_sexp_coerced(x).unwrap();
            assert!(required.get(1).is_err());
            assert!(!required.get(2).unwrap());
        }
        let invalid = r("c(NaN, Inf, 1.5, -2147483648, NA_real_)");
        let ints = RVector::<i32>::try_from_sexp_coerced(invalid.get()).unwrap();
        for i in 0..4 {
            assert!(ints.get(i).is_err());
        }
        assert_eq!(ints.get(4).unwrap(), i32::R_NA);
        for code in ["factor('1')", "'1'", "NULL"] {
            let input = r(code);
            assert!(RVector::<Option<f64>>::try_from_sexp_coerced(input.get()).is_err());
            assert!(RVector::<i32>::try_from_sexp_coerced(input.get()).is_err());
            assert!(RVector::<bool>::try_from_sexp_coerced(input.get()).is_err());
        }
    });
}

#[test]
fn too_many_lazy_steps_are_an_error_not_a_crash() {
    r_test_utils::with_r_thread(|| {
        let ones = |n| (0..n).map(|_| 1.0_f64).collect::<RVector<_>>();
        type Step<'a> = &'a dyn Fn(RVector<f64>) -> RVector<f64>;
        let steps: [Step; 4] = [
            &|v| v.map(|x| x),
            &|v| v.chain(&ones(1)).unwrap(),
            &|v| v.zip_map(&ones(1), |a, _| a).unwrap(),
            // A change of slot type goes back through R at every step.
            &|v| {
                v.map(Some)
                    .map(|x: Option<f64>| x.is_some())
                    .map(|x| f64::from(u8::from(x)))
            },
        ];
        for step in steps {
            let mut v = ones(300);
            for _ in 0..100 {
                v = step(v);
            }
            let shallow = v.clone();
            for _ in 100..6_000 {
                v = step(v);
            }
            for error in [v.get(0).unwrap_err(), Vec::try_from(&v).unwrap_err()] {
                let error = error.to_string();
                assert!(error.contains("too many lazy steps"), "{error}");
            }
            // The refusal leaves nothing behind, and a copy starts over.
            assert_eq!(shallow.get(0).unwrap(), 1.0);
            let copy = shallow.try_copy_to_r(..).unwrap();
            assert_eq!(step(copy).get(299).unwrap(), 1.0);
        }
    });
}

#[test]
fn unary_map_reads_only_requested_children_and_batches_both_failures() {
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| unsafe {
        let reads = Rc::new(Cell::new(0));
        let calls = Rc::new(Cell::new(0));
        let count = reads.clone();
        let text = RVector::<String>::try_indexed_fn(1_000_000, move |i| {
            count.set(count.get() + 1);
            match i {
                5 => Err("unavailable"),
                256 => Ok("bad".to_owned()),
                _ => Ok(i.to_string()),
            }
        })
        .unwrap();
        let count = calls.clone();
        let mapped = text.try_map(move |s| {
            count.set(count.get() + 1);
            s.parse::<f64>().map_err(|_| "non-numeric")
        });
        drop(text);
        sys::R_gc();
        assert_eq!((reads.get(), calls.get()), (0, 0));
        assert_eq!(mapped.get(999_999).unwrap(), 999_999.);
        assert_eq!((reads.get(), calls.get()), (1, 1));
        assert!(sys::DATAPTR_OR_NULL(mapped.as_sexp()).is_null());
        let msg = mapped.try_copy(0..520).unwrap_err().to_string();
        for expected in ["unavailable", "element 6", "non-numeric", "element 257"] {
            assert!(msg.contains(expected), "{msg}");
        }
        assert_eq!((reads.get(), calls.get()), (521, 520));
        assert_eq!(mapped.get(0).unwrap(), 0.);
    });
}

#[test]
fn unary_map_keeps_text_and_list_children_rooted() {
    use miniextendr_api::RString;
    r_test_utils::with_r_thread(|| unsafe {
        let labels =
            RMatrix::indexed_fn([2, 2], |[i, j]| (i == j).then(|| format!("{i}{j}"))).unwrap();
        let parsed = labels.try_map(|s| s.map(|s| s.parse::<f64>()).transpose());
        assert_eq!(parsed.dims(), [2, 2]);
        assert_eq!(
            parsed.values().try_copy(..).unwrap(),
            [Some(0.), None, None, Some(11.)]
        );

        let strings =
            RVector::<RString>::try_from_sexp(r_eval_str_global("as.character(1:1000)").unwrap())
                .unwrap();
        let lengths = strings.map(|s| i32::try_from(s.len()).unwrap());
        drop(strings);
        let maybe = RVector::<Option<RString>>::try_from_sexp(
            r_eval_str_global("c(NA_character_, '', 'λ')").unwrap(),
        )
        .unwrap();
        let blanks = maybe.map(|s| s.map(|v| v.is_empty()));
        drop(maybe);
        let rows = RVector::indexed_fn(3, |i| {
            RObject::try_from_sexp(i32::try_from(i).unwrap().into_sexp()).unwrap()
        })
        .unwrap();
        let cells = rows.try_map(|row| {
            sys::R_gc();
            row.vector::<i32>()?.get(0)
        });
        drop(rows);
        sys::R_gc();
        r_eval_str_global("gctorture(TRUE)").unwrap();
        assert_eq!(lengths.get(999).unwrap(), 4);
        assert_eq!(
            blanks.try_copy(..).unwrap(),
            [None, Some(true), Some(false)]
        );
        assert_eq!(cells.try_copy(..).unwrap(), [0, 1, 2]);
        r_eval_str_global("gctorture(FALSE)").unwrap();
    });
}
