//! `with_protect_headroom`: code that takes one protect-stack entry per
//! element overflows on a few thousand elements under it, and the stack comes
//! back as it was.
//!
//! This binary's R starts with `--max-ppsize=10000`, the smallest stack R
//! accepts, so the size the harness finds can be checked against the option.

#[path = "common/r_test_utils.rs"]
mod r_test_utils;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::c_void;
use std::os::raw::c_int;
use std::panic::{AssertUnwindSafe, catch_unwind};

use miniextendr_api::dataframe::{DataFrame, DataFrameShape, IntoDataFrame, IntoDataFrameSplit};
use miniextendr_api::expression::{RCall, eval_with_handlers, r_eval_str_global};
use miniextendr_api::from_r::TryFromSexp;
use miniextendr_api::into_r::IntoR;
use miniextendr_api::prelude::SexpExt as _;
use miniextendr_api::protect_headroom::{
    protect_stack_depth, protect_stack_size, with_protect_headroom,
};
use miniextendr_api::rcall_value::RCallValue;
use miniextendr_api::rvalue::RValue;
use miniextendr_api::unwind_protect::with_r_unwind_protect_or_raise;
use miniextendr_api::{
    Altrep, BuiltList, DataFrameRow, IntoList, List, NamedList, NamedListBuilder, OwnedProtect,
    Preserved, SEXP, sys,
};

// region: R setup and error capture

/// This binary's R stack size, R's floor for `--max-ppsize`.
const PPSIZE: usize = 10_000;

/// Run `f` on the R thread of this binary, whose R starts with
/// `--max-ppsize=10000`.
fn with_r<T, F>(f: F) -> T
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    r_test_utils::with_r_thread_args(&["--max-ppsize=10000"], f)
}

unsafe extern "C-unwind" {
    fn R_tryCatchError(
        body: unsafe extern "C-unwind" fn(*mut c_void) -> SEXP,
        bdata: *mut c_void,
        handler: unsafe extern "C-unwind" fn(SEXP, *mut c_void) -> SEXP,
        hdata: *mut c_void,
    ) -> SEXP;
}

/// Run `f` as a `#[miniextendr]` function body runs (in
/// `with_r_unwind_protect_or_raise`, which resumes R errors and raises
/// panics), under R's `tryCatch(error = )`: `f`'s value, or the class vector
/// of the R error it raised.
fn catch_r_error<T, F: FnOnce() -> T>(f: F) -> Result<T, Vec<String>> {
    struct Call<F, T> {
        f: Option<F>,
        value: Option<T>,
        classes: Option<Vec<String>>,
    }

    /// Called from C; holds nothing to drop when R's error jumps out of it.
    unsafe extern "C-unwind" fn body<F: FnOnce() -> T, T>(data: *mut c_void) -> SEXP {
        let call = data.cast::<Call<F, T>>();
        let f = unsafe { (*call).f.take() }.expect("body runs once");
        let value = with_r_unwind_protect_or_raise(f, None);
        unsafe { (*call).value = Some(value) };
        SEXP::nil()
    }

    unsafe extern "C-unwind" fn handler<F, T>(cond: SEXP, data: *mut c_void) -> SEXP {
        let call = data.cast::<Call<F, T>>();
        let classes = Vec::<String>::try_from_sexp(cond.get_class()).unwrap_or_default();
        unsafe { (*call).classes = Some(classes) };
        SEXP::nil()
    }

    let mut call = Call {
        f: Some(f),
        value: None,
        classes: None,
    };
    let data = (&raw mut call).cast();
    unsafe { R_tryCatchError(body::<F, T>, data, handler::<F, T>, data) };
    match call.classes {
        Some(classes) => Err(classes),
        None => Ok(call.value.expect("the body returned")),
    }
}

/// The class vector of R's protect-stack overflow error.
fn overflow_classes() -> Vec<String> {
    [
        "protectStackOverflowError",
        "stackOverflowError",
        "error",
        "condition",
    ]
    .map(String::from)
    .to_vec()
}

/// The deliberately faulty pattern: one protect-stack entry per element,
/// popped at the end. It holds nothing to drop, so R's overflow error jumping
/// out of the loop skips nothing.
fn protect_each(n: usize) -> usize {
    unsafe {
        for i in 0..n {
            sys::Rf_protect(sys::Rf_ScalarInteger(c_int::try_from(i).unwrap()));
        }
        sys::Rf_unprotect(c_int::try_from(n).unwrap());
    }
    n
}

// endregion

// region: The harness

#[test]
fn the_size_found_is_max_ppsize() {
    with_r(|| {
        // R's own counter, non-API: read here only, in a test binary.
        unsafe extern "C" {
            static R_PPStackSize: c_int;
        }
        let size = protect_stack_size();
        eprintln!("protect_stack_size() = {size}");
        assert_eq!(size, PPSIZE);
        assert_eq!(size, usize::try_from(unsafe { R_PPStackSize }).unwrap());
        // Found once: the second call reads the stored value.
        assert_eq!(protect_stack_size(), PPSIZE);
    });
}

#[test]
fn the_closure_sees_exactly_the_free_entries_asked_for() {
    with_r(|| {
        let before = protect_stack_depth();
        let inside = with_protect_headroom(1_000, protect_stack_depth);
        eprintln!("depth before = {before}, inside with_protect_headroom(1000) = {inside}");
        assert_eq!(inside, PPSIZE - 1_000);
        assert_eq!(protect_stack_depth(), before);
    });
}

#[test]
fn less_headroom_than_asked_for_pushes_nothing() {
    with_r(|| {
        let before = protect_stack_depth();
        let inside = with_protect_headroom(PPSIZE, protect_stack_depth);
        assert_eq!(inside, before);
        assert_eq!(protect_stack_depth(), before);
    });
}

#[test]
fn per_element_protection_overflows_under_the_harness() {
    with_r(|| {
        let result = catch_r_error(|| with_protect_headroom(1_000, || protect_each(2_000)));
        eprintln!("protect_each(2000) under with_protect_headroom(1000): {result:?}");
        assert_eq!(result, Err(overflow_classes()));
    });
}

#[test]
fn per_element_protection_fits_without_the_harness() {
    with_r(|| {
        let result = catch_r_error(|| protect_each(2_000));
        eprintln!("protect_each(2000) without the harness: {result:?}");
        assert_eq!(result, Ok(2_000));
    });
}

#[test]
fn a_caught_overflow_leaves_the_stack_as_it_was() {
    with_r(|| {
        let before = protect_stack_depth();
        let result = catch_r_error(|| with_protect_headroom(1_000, || protect_each(2_000)));
        assert_eq!(result, Err(overflow_classes()));
        let after = protect_stack_depth();
        eprintln!("depth before the caught overflow = {before}, after = {after}");
        assert_eq!(after, before);
        // The limit is back from R's red zone, and the next calls work.
        assert_eq!(
            catch_r_error(|| with_protect_headroom(1_000, || protect_each(500))),
            Ok(500)
        );
        assert_eq!(catch_r_error(|| protect_each(2_000)), Ok(2_000));
        assert_eq!(
            catch_r_error(|| with_protect_headroom(1_000, protect_stack_depth)),
            Ok(PPSIZE - 1_000)
        );
        assert_eq!(protect_stack_depth(), before);
    });
}

#[test]
fn a_panic_leaves_the_stack_as_it_was() {
    with_r(|| {
        let before = protect_stack_depth();
        let panicked = catch_unwind(AssertUnwindSafe(|| {
            with_protect_headroom(1_000, || panic!("boom"));
        }));
        assert!(panicked.is_err());
        assert_eq!(protect_stack_depth(), before);
    });
}

#[test]
fn an_r_error_from_evaluated_code_reaches_the_caller_unchanged() {
    with_r(|| {
        let before = protect_stack_depth();
        let call = Preserved::new(
            r_eval_str_global("quote(stop(errorCondition('boom', class = 'headroom_test')))")
                .unwrap(),
        );
        // The error leaves `eval_with_handlers` as a Rust unwind, passes the
        // harness, and `with_r_unwind_protect_or_raise` resumes it.
        let result = catch_r_error(|| {
            with_protect_headroom(1_000, || unsafe {
                eval_with_handlers(call.as_sexp(), sys::R_GlobalEnv)
            })
        });
        assert_eq!(
            result.map(|_| ()),
            Err(["headroom_test", "error", "condition"]
                .map(String::from)
                .to_vec())
        );
        assert_eq!(protect_stack_depth(), before);
    });
}

// endregion

// region: Builders of one container from n inputs

#[test]
fn projected_fields_share_row_ownership_without_protecting_every_column() {
    with_r(|| {
        let rows = std::rc::Rc::new(vec![(42_i32,)]);
        let frame = with_protect_headroom(1_000, || {
            let mut columns = miniextendr_api::NamedListBuilder::new();
            for i in 0..5_000 {
                columns.push_field(format!("x{i}"), &rows, |row| &row.0);
            }
            columns.into_data_frame().unwrap()
        });
        assert_eq!((frame.nrow(), frame.ncol()), (1, 5_000));
        assert_eq!(frame.column::<Vec<i32>>("x4999").unwrap().unwrap(), [42]);
        let plain = with_protect_headroom(1_000, || frame.detach().unwrap());
        assert_eq!((plain.nrow(), plain.ncol()), (1, 5_000));
    });
}

/// Elements per input: five times what 1 000 free entries hold.
const N: usize = 5_000;

/// `f()` with 1 000 protect-stack entries free; fails the test with the R
/// error's classes if it raises one. `f` returns plain Rust data, so nothing
/// it built needs a root once the harness returns.
fn under_headroom<T>(f: impl FnOnce() -> T) -> T {
    let before = protect_stack_depth();
    let value = catch_r_error(|| with_protect_headroom(1_000, f))
        .unwrap_or_else(|classes| panic!("raised an R error under the harness: {classes:?}"));
    assert_eq!(protect_stack_depth(), before);
    value
}

fn ints() -> Vec<i32> {
    (0..i32::try_from(N).unwrap()).collect()
}

fn named_ints() -> Vec<(String, i32)> {
    ints().into_iter().map(|i| (format!("n{i}"), i)).collect()
}

#[test]
fn duplicating_and_flattening_string_pages_uses_constant_protect_headroom() {
    with_r(|| unsafe {
        let values =
            std::rc::Rc::<[String]>::from((0..N).map(|i| i.to_string()).collect::<Vec<_>>());
        let x = OwnedProtect::new(Altrep(values).into_sexp());
        under_headroom(|| {
            for i in (0..x.get().xlength()).step_by(2) {
                assert!(!x.get().string_elt(i).is_null_ptr());
            }
            let y = OwnedProtect::new(sys::Rf_duplicate(x.get()));
            assert!(y.get().is_altrep());
            assert!(!sys::DATAPTR_RO(y.get()).is_null());
            assert_eq!(y.get().string_elt_str(4999), Some("4999"));
            assert_eq!(x.get().string_elt_str(4998), Some("4998"));
        });
    });
}

#[test]
fn collecting_strings_uses_constant_protect_headroom() {
    with_r(|| {
        let last = under_headroom(|| {
            let v: miniextendr_api::RVector<_> =
                (0..N).filter(|_| true).map(|i| i.to_string()).collect();
            v.get(N - 1).unwrap()
        });
        assert_eq!(last, "4999");
    });
}

#[test]
fn collecting_nullable_integers_widens_under_constant_headroom() {
    with_r(|| {
        let values = under_headroom(|| {
            (0..N)
                .map(|i| (i % 2 == 0).then_some(i32::MIN))
                .collect::<miniextendr_api::RVector<_>>()
        });
        assert_eq!(values.get(N - 2).unwrap(), Some(i32::MIN));
        assert_eq!(values.get(N - 1).unwrap(), None);
    });
}

#[test]
fn checked_altrep_handles_use_constant_protect_headroom() {
    with_r(|| {
        under_headroom(|| {
            let mut handles: Vec<_> = (0..N)
                .map(|i| {
                    let value = i32::try_from(i).unwrap();
                    miniextendr_api::AltrepSexp::try_from(Altrep(vec![value])).unwrap()
                })
                .collect();
            // Release alternate roots, then read the surviving objects after GC.
            handles.retain(|x| x.as_sexp().integer_elt(0) % 2 == 1);
            unsafe { sys::R_gc() };
            assert_eq!(handles.len(), N / 2);
            for (i, x) in handles.iter().enumerate() {
                assert_eq!(
                    x.as_sexp().integer_elt(0),
                    i32::try_from(2 * i + 1).unwrap()
                );
            }
        });
    });
}

#[test]
fn direct_native_generation_uses_constant_protect_headroom() {
    with_r(|| {
        let last = under_headroom(|| {
            let v = (0..N)
                .map(|i| i32::try_from(i).unwrap())
                .collect::<miniextendr_api::RVector<_>>();
            v.get(N - 1).unwrap()
        });
        assert_eq!(last, 4_999);
    });
}

#[test]
fn chained_native_maps_use_constant_protect_headroom() {
    with_r(|| {
        let input =
            miniextendr_api::RVector::<i32>::try_from_sexp(Altrep(ints()).into_sexp()).unwrap();
        let mapped = input.map(f64::from).map(|v| v + 1.0);
        let copy = under_headroom(|| {
            mapped
                .zip_map(&input, |a, b| a + f64::from(b))
                .unwrap()
                .try_copy_to_r(..)
                .unwrap()
        });
        assert_eq!(copy.len(), N);
        assert_eq!(
            copy.get(N - 1).unwrap(),
            2.0 * f64::from(input.get(N - 1).unwrap()) + 1.0
        );
    });
}

#[test]
fn indexed_children_use_constant_protect_headroom() {
    with_r(|| {
        let x = miniextendr_api::RVector::indexed_fn(N, |i| format!("label{i}")).unwrap();
        let lengths = x.map(|s| i32::try_from(s.len()).unwrap());
        let copy = under_headroom(|| lengths.try_copy_to_r(..).unwrap());
        assert_eq!(copy.get(N - 1).unwrap(), 9);
        assert_eq!(x.get(N - 1).unwrap(), "label4999");
        under_headroom(|| unsafe {
            assert!(!miniextendr_api::sys::DATAPTR_RO(x.as_sexp()).is_null())
        });
        assert_eq!(x.get(4).unwrap(), "label4");
    });
}

#[test]
fn indexed_source_uses_constant_protect_headroom() {
    with_r(|| {
        let copy = under_headroom(|| {
            miniextendr_api::RVector::indexed_fn(N, |i| i32::try_from(i).unwrap())
                .unwrap()
                .try_copy_to_r(..)
                .unwrap()
        });
        assert_eq!(copy.len(), N);
        assert_eq!(copy.get(N - 1).unwrap(), 4_999);
    });
}

#[test]
fn indexed_chain_copies_across_the_join_with_constant_headroom() {
    with_r(|| {
        let x = miniextendr_api::RVector::<i32>::try_from_sexp(Altrep(ints()).into_sexp()).unwrap();
        let y = x.map(|n| -n);
        let copy = under_headroom(|| x.chain(&y).unwrap().try_copy_to_r(..).unwrap());
        assert_eq!(copy.len(), 2 * N);
        assert_eq!(copy.get(N - 1).unwrap(), x.get(N - 1).unwrap());
        assert_eq!(copy.get(N + 1).unwrap(), -x.get(1).unwrap());
    });
}

#[test]
fn detached_native_range_uses_constant_protect_headroom() {
    with_r(|| {
        let input =
            miniextendr_api::RVector::<i32>::try_from_sexp(Altrep(ints()).into_sexp()).unwrap();
        let copy = under_headroom(|| input.try_copy_to_r(..).unwrap());
        assert_eq!(copy.len(), N);
        assert_eq!(copy.get(N - 1).unwrap(), input.get(N - 1).unwrap());
    });
}

#[test]
fn generated_matrix_uses_constant_protect_headroom() {
    with_r(|| {
        let last = under_headroom(|| {
            let m = miniextendr_api::RMatrix::from_fn([100, 50], |[row, col]| {
                i32::try_from(row + 100 * col).unwrap()
            })
            .unwrap();
            m.get([99, 49]).unwrap()
        });
        assert_eq!(last, 4_999);
    });
}

#[test]
fn sidecar_list() {
    use miniextendr_api::externalptr::{ExternalPtr, Sidecar, SidecarReceiver};

    #[derive(miniextendr_api::ExternalPtr)]
    struct Host {
        #[r_data]
        item: Sidecar<i32>,
    }

    with_r(|| {
        let ptr = ExternalPtr::new(Host {
            item: Sidecar::new(42),
        });
        // Repeat a slot to exercise N output writes without generating N
        // accessors. The owner and index list are built outside the harness.
        let indices = vec![0; N];
        let count = under_headroom(|| {
            let receiver = unsafe { SidecarReceiver::<Host>::resolve(ptr.as_sexp()) };
            let list = receiver.get_all(&indices);
            assert_eq!(list.vector_elt(list.xlength() - 1).integer_elt(0), 42);
            list.len()
        });
        assert_eq!(count, N);
    });
}

#[test]
fn list_from_values() {
    with_r(|| {
        let values = ints();
        assert_eq!(
            under_headroom(|| values.into_iter().collect::<BuiltList>().len()),
            N as isize
        );
    });
}

#[test]
fn list_from_pairs() {
    with_r(|| {
        let pairs = named_ints();
        assert_eq!(
            under_headroom(|| pairs.into_iter().collect::<NamedList>().len()),
            N as isize
        );
    });
}

#[test]
fn generated_list_inserts_each_child_directly() {
    use miniextendr_api::list::StaticStrings;

    static NAMES: StaticStrings = StaticStrings::new(&["value"; N]);
    with_r(|| {
        let values = ints();
        under_headroom(|| {
            let builder = BuiltList::generated(N, Some(values[0].into_sexp()));
            for (i, value) in values.into_iter().enumerate().skip(1) {
                builder
                    .as_sexp()
                    .set_vector_elt(isize::try_from(i).unwrap(), value.into_sexp());
            }
            let list = builder.finish_generated(Some(&NAMES), None);
            assert_eq!(list.len(), isize::try_from(N).unwrap());
            assert_eq!(list.as_sexp().get_names().len(), N);
            assert_eq!(
                list.get_index::<i32>(list.len() - 1).unwrap(),
                Some(i32::try_from(N - 1).unwrap())
            );
        });
    });
}

#[test]
fn list_entries_can_extend_an_outer_scope_in_order() {
    with_r(|| {
        under_headroom(|| {
            let outer = unsafe { miniextendr_api::ProtectScope::new() };
            let depth = protect_stack_depth();
            let __mx_builder = 41;
            let mut visits = Vec::new();
            let kept;
            let first = vec![3, 5].into_sexp();
            let list = miniextendr_api::list!(
                first = {
                    visits.push(1);
                    first
                },
                {
                    assert_eq!(protect_stack_depth(), depth);
                    visits.push(2);
                    kept = unsafe { outer.scalar_integer(__mx_builder) };
                    7
                },
                third = {
                    visits.push(3);
                    __mx_builder + 1
                },
            );
            let held = Preserved::new(list);
            assert_eq!(visits, [1, 2, 3]);
            assert_eq!(protect_stack_depth(), depth + 1);
            unsafe { sys::R_gc() };
            assert_eq!(kept.get().as_integer(), Some(41));
            assert_eq!(
                Vec::<i32>::try_from_sexp(held.vector_elt(0)).unwrap(),
                [3, 5]
            );
            assert_eq!(held.vector_elt(2).as_integer(), Some(42));
        });
    });
}

#[test]
fn list_from_raw_values_and_pairs() {
    with_r(|| {
        // The inputs are the elements of a list rooted outside the harness.
        let source = ints().into_iter().collect::<BuiltList>();
        let values: Vec<SEXP> = (0..N as isize)
            .map(|i| source.as_sexp().vector_elt(i))
            .collect();
        let pairs: Vec<(String, SEXP)> = values
            .iter()
            .enumerate()
            .map(|(i, value)| (format!("n{i}"), *value))
            .collect();
        assert_eq!(
            // SAFETY: source keeps every input rooted across the call.
            under_headroom(|| unsafe { List::from_raw_values(values) }.len()),
            N as isize
        );
        assert_eq!(
            // SAFETY: source keeps every input rooted across the call.
            under_headroom(|| unsafe { List::from_raw_pairs(pairs) }.len()),
            N as isize
        );
    });
}

#[test]
fn into_list_for_vec_sets_and_maps() {
    with_r(|| {
        let vec = ints();
        let hash_set: HashSet<i32> = ints().into_iter().collect();
        let btree_set: BTreeSet<i32> = ints().into_iter().collect();
        let hash_map: HashMap<String, i32> = named_ints().into_iter().collect();
        let btree_map: BTreeMap<String, i32> = named_ints().into_iter().collect();
        assert_eq!(under_headroom(|| vec.into_list().len()), N as isize);
        assert_eq!(under_headroom(|| hash_set.into_list().len()), N as isize);
        assert_eq!(under_headroom(|| btree_set.into_list().len()), N as isize);
        assert_eq!(under_headroom(|| hash_map.into_list().len()), N as isize);
        assert_eq!(under_headroom(|| btree_map.into_list().len()), N as isize);
    });
}

#[test]
fn repeated_strings_keep_their_contents_with_bounded_protection() {
    with_r(|| {
        let run = "répété";
        let values = vec![run; N];
        let optional: Vec<_> = (0..N)
            .map(|i| match i % 7 {
                0 | 1 => None,
                2 | 3 => Some(String::new()),
                4 | 5 => Some(run.to_owned()),
                _ => Some(format!("unique-{i}")),
            })
            .collect();
        for unchecked in [false, true] {
            let input = values.clone();
            let output = under_headroom(|| {
                Preserved::new(if unchecked {
                    unsafe { input.into_sexp_unchecked() }
                } else {
                    input.into_sexp()
                })
            });
            let input = optional.clone();
            let other = under_headroom(|| {
                Preserved::new(if unchecked {
                    unsafe { input.into_sexp_unchecked() }
                } else {
                    input.into_sexp()
                })
            });
            unsafe { sys::R_gc() };
            assert_eq!(
                Vec::<String>::try_from_sexp(output.as_sexp()).unwrap(),
                values
            );
            assert_eq!(
                Vec::<Option<String>>::try_from_sexp(other.as_sexp()).unwrap(),
                optional
            );
        }
    });
}

#[test]
fn into_r_for_collections() {
    with_r(|| {
        let strings: Vec<String> = ints().iter().map(i32::to_string).collect();
        let optional: Vec<Option<String>> = strings.iter().cloned().map(Some).collect();
        let nested: Vec<Vec<i32>> = ints().into_iter().map(|i| vec![i, i]).collect();
        let tuples: Vec<(i32, String)> = ints().into_iter().map(|i| (i, i.to_string())).collect();
        let map_of_vecs: HashMap<String, Vec<i32>> = named_ints()
            .into_iter()
            .map(|(k, v)| (k, vec![v]))
            .collect();
        assert_eq!(under_headroom(|| strings.into_sexp().xlength()), N as isize);
        assert_eq!(
            under_headroom(|| optional.into_sexp().xlength()),
            N as isize
        );
        assert_eq!(under_headroom(|| nested.into_sexp().xlength()), N as isize);
        assert_eq!(under_headroom(|| tuples.into_sexp().xlength()), N as isize);
        assert_eq!(
            under_headroom(|| map_of_vecs.into_sexp().xlength()),
            N as isize
        );
    });
}

/// A list whose children wait for a read.
#[test]
fn lazy_named_lists() {
    with_r(|| {
        let waiting: BTreeMap<String, Vec<i32>> = named_ints()
            .into_iter()
            .map(|(name, value)| (name, vec![value]))
            .collect();
        let untouched = waiting.clone();
        let count = under_headroom(|| unsafe {
            let list = OwnedProtect::new(Altrep(untouched).into_sexp());
            // Materializing a list before any element read must root every child
            // in the list itself, not consume one protection slot per child.
            let data = sys::DATAPTR_RO(list.get()).cast::<SEXP>();
            std::slice::from_raw_parts(data, N)
                .iter()
                .filter(|x| x.len() == 1)
                .count()
        });
        assert_eq!(count, N);
        let read = under_headroom(|| {
            let list = unsafe { OwnedProtect::new(Altrep(waiting).into_sexp()) };
            let last = list.get().vector_elt(N.cast_signed() - 1);
            let count = (0..N.cast_signed())
                .filter(|&i| list.get().vector_elt(i).len() == 1)
                .count();
            let data = unsafe { sys::DATAPTR_RO(list.get()).cast::<SEXP>() };
            assert_eq!(unsafe { *data.add(N - 1) }, last);
            count
        });
        assert_eq!(read, N);
    });
}

#[test]
fn collect_borrowed_pairs() {
    with_r(|| {
        let pairs = named_ints();
        assert_eq!(
            under_headroom(|| pairs.iter().collect::<NamedList>().len()),
            N as isize
        );
    });
}

#[test]
fn rvalue_list() {
    with_r(|| {
        let value = RValue::List(
            ints()
                .into_iter()
                .map(|i| (None, RValue::Integer(vec![Some(i)])))
                .collect(),
        );
        assert_eq!(under_headroom(|| value.into_sexp().xlength()), N as isize);
    });
}

#[test]
fn named_list_builder() {
    with_r(|| {
        let pairs = named_ints();
        let len = under_headroom(|| {
            let mut builder = NamedListBuilder::new();
            for (name, value) in pairs {
                builder.push(name, value);
            }
            let mut copy = NamedListBuilder::from(*builder.into_list());
            copy.set("one more", 1);
            copy.into_list().len()
        });
        assert_eq!(len, N as isize + 1);
    });
}

#[test]
fn rcall_build() {
    with_r(|| {
        let values = ints();
        let lengths = under_headroom(|| {
            let call = values
                .into_iter()
                .fold(RCall::new("list"), |call, value| call.arg_value(value));
            let original = Preserved::new(call.build());
            // Copying the published spine on append must stay flat too.
            let extended = call.named_value("extra", 42);
            // So must evaluating it, every argument reachable only from it.
            unsafe { sys::R_gc() };
            let value = extended.eval_base().unwrap();
            (
                original.xlength(),
                extended.build().xlength(),
                value.xlength(),
            )
        });
        // Lengths of calls include the function.
        assert_eq!(lengths, (N as isize + 1, N as isize + 2, N as isize + 1));
    });
}

#[test]
fn rcall_bound_args() {
    with_r(|| {
        let values: Vec<(String, i32)> = ints()
            .into_iter()
            .map(|i| (format!("mx_bound_{i}"), i))
            .collect();
        let len = under_headroom(|| {
            values
                .iter()
                .fold(RCall::new("list"), |call, (name, value)| {
                    call.bound_arg(name, value.into_sexp())
                })
                .eval_base()
                .unwrap()
                .xlength()
        });
        assert_eq!(len, N as isize);
    });
}

#[test]
fn rcall_value_build() {
    with_r(|| {
        let call = ints()
            .into_iter()
            .fold(RCallValue::new("list"), |call, value| call.arg(value));
        assert_eq!(
            under_headroom(|| call.into_sexp().xlength()),
            N as isize + 1
        );
    });
}

#[derive(Clone, DataFrameRow)]
struct Row {
    id: i32,
    label: String,
}

#[derive(Clone, DataFrameRow)]
#[dataframe(align, tag = "kind")]
enum Event {
    Start { id: i32 },
    Stop { id: i32, reason: String },
}

#[derive(Clone, DataFrameRow)]
struct Wide {
    id: i32,
    #[dataframe(expand)]
    values: Vec<i32>,
}

#[test]
fn expanded_reader_roots_one_column_at_a_time() {
    use miniextendr_api::dataframe::FromDataFrame;
    with_r(|| {
        let frame = vec![Wide {
            id: 7,
            values: ints(),
        }]
        .into_dataframe()
        .unwrap();
        let rows = under_headroom(|| Vec::<Wide>::from_dataframe(&frame).unwrap());
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, 7);
        assert_eq!(rows[0].values, ints());
    });
}

#[test]
fn expanded_only_reader_shares_headroom_between_fields() {
    use miniextendr_api::dataframe::FromDataFrame;
    #[derive(Debug, PartialEq, DataFrameRow)]
    struct Bands {
        #[dataframe(expand)]
        low: Vec<i32>,
        #[dataframe(expand)]
        high: Vec<i32>,
    }

    with_r(|| {
        let bands = || Bands {
            low: ints(),
            high: ints().into_iter().rev().collect(),
        };
        let frame = vec![bands()].into_dataframe().unwrap();
        let rows = under_headroom(|| Vec::<Bands>::from_dataframe(&frame).unwrap());
        assert_eq!(rows, [bands()]);
    });
}

#[test]
fn dataframe_row_derive() {
    with_r(|| {
        let rows: Vec<Row> = ints()
            .into_iter()
            .map(|id| Row {
                id,
                label: id.to_string(),
            })
            .collect();
        let events: Vec<Event> = ints()
            .into_iter()
            .map(|id| {
                if id % 2 == 0 {
                    Event::Start { id }
                } else {
                    Event::Stop {
                        id,
                        reason: id.to_string(),
                    }
                }
            })
            .collect();
        let split = under_headroom(|| events.as_slice().into_dataframe_split());
        let DataFrameShape::PerVariantList(parts) = split else {
            panic!("expected Start and Stop partitions");
        };
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].1.nrow(), N / 2);
        assert_eq!(parts[1].1.nrow(), N / 2);
        assert_eq!(under_headroom(|| rows.into_dataframe().unwrap().nrow()), N);
        assert_eq!(
            under_headroom(|| events.into_dataframe().unwrap().nrow()),
            N
        );
    });
}

#[test]
fn derived_list_columns_store_each_cell_before_building_the_next() {
    #[derive(Clone, IntoList)]
    struct Point {
        x: i32,
    }

    #[derive(Clone, DataFrameRow)]
    #[dataframe(align, tag = "kind")]
    enum Sample {
        Located {
            #[dataframe(as_list)]
            point: Point,
        },
        Other {
            id: i32,
        },
    }

    with_r(|| {
        let rows: Vec<_> = ints()
            .into_iter()
            .map(|x| {
                if x % 2 == 0 {
                    Sample::Located { point: Point { x } }
                } else {
                    Sample::Other { id: x }
                }
            })
            .collect();
        let aligned = under_headroom(|| rows.as_slice().into_dataframe().unwrap());
        let DataFrameShape::PerVariantList(parts) = under_headroom(|| rows.into_dataframe_split())
        else {
            panic!("expected one frame per variant");
        };
        let cells = aligned.column::<List>("point").unwrap().unwrap();
        let split = parts[0].1.column::<List>("point").unwrap().unwrap();
        let n = isize::try_from(N).unwrap();
        assert_eq!(cells.len(), n);
        assert_eq!(split.len(), n / 2);
        for (i, end) in [(0, 0), (n / 2 - 1, n - 2)] {
            assert_eq!(cells.get(end + 1), Some(SEXP::nil()));
            for point in [cells.get(end), split.get(i)] {
                let point = List::try_from_sexp(point.unwrap()).unwrap();
                assert_eq!(
                    i32::try_from_sexp(point.get(0).unwrap()).unwrap(),
                    i32::try_from(end).unwrap()
                );
            }
        }
    });
}

#[test]
fn remote_rows_use_constant_headroom() {
    #[derive(DataFrameRow)]
    #[dataframe(remote = "std::ops::Range<String>")]
    struct Labels {
        start: String,
        end: String,
    }

    with_r(|| {
        let rows: Vec<_> = ints()
            .into_iter()
            .map(|id| id.to_string()..(id + 1).to_string())
            .collect();
        let borrowed = under_headroom(|| Labels::from_remote_ref(&rows).unwrap());
        let owned = under_headroom(|| {
            rows.into_iter()
                .collect::<LabelsDataFrame>()
                .into_dataframe()
                .unwrap()
        });
        for frame in [borrowed, owned] {
            assert_eq!(frame.nrow(), N);
            assert_eq!(
                frame.column::<Vec<String>>("end").unwrap().unwrap()[N - 1],
                N.to_string()
            );
        }
    });
}

#[derive(DataFrameRow)]
struct BorrowedMaps {
    event: Option<Event>,
    named: HashMap<String, String>,
    numbers: BTreeMap<i32, String>,
}

#[test]
fn borrowed_maps_and_nested_rows_use_constant_headroom() {
    with_r(|| {
        let frame = {
            let rows: Vec<_> = ints()
                .into_iter()
                .map(|id| BorrowedMaps {
                    event: (id % 2 == 0).then(|| Event::Stop {
                        id,
                        reason: id.to_string(),
                    }),
                    named: HashMap::from([("name".to_owned(), id.to_string())]),
                    numbers: BTreeMap::from([(id, id.to_string())]),
                })
                .collect();
            #[cfg(feature = "rayon")]
            {
                let parallel = under_headroom(|| rows.as_slice().into_dataframe_par().unwrap());
                assert_eq!(parallel.nrow(), N);
                assert_eq!(
                    parallel
                        .column::<Vec<Option<String>>>("event_reason")
                        .unwrap()
                        .unwrap()
                        .iter()
                        .flatten()
                        .count(),
                    N / 2
                );
            }
            under_headroom(|| rows.as_slice().into_dataframe().unwrap())
        };
        assert_eq!(frame.nrow(), N);
        let reason = frame
            .column::<Vec<Option<String>>>("event_reason")
            .unwrap()
            .unwrap();
        assert_eq!(reason.iter().flatten().count(), N / 2);
    });
}

#[test]
fn wide_nested_columns_stream_under_constant_headroom() {
    use miniextendr_api::dataframe::FromDataFrame;

    #[derive(DataFrameRow)]
    struct Parent {
        dense: Wide,
        #[dataframe(flatten)]
        sparse: Option<Wide>,
    }

    with_r(|| {
        let values = ints();
        let wide = Wide {
            id: 7,
            values: values.clone(),
        };
        let rows = vec![
            Parent {
                dense: wide.clone(),
                sparse: None,
            },
            Parent {
                dense: wide.clone(),
                sparse: Some(wide),
            },
        ];
        for frame in [
            under_headroom(|| rows.as_slice().into_dataframe().unwrap()),
            under_headroom(|| rows.into_dataframe().unwrap()),
        ] {
            assert_eq!(frame.ncol(), 2 * (N + 1));
            assert_eq!(frame.nrow(), 2);
            let read = under_headroom(|| Vec::<Parent>::from_dataframe(&frame).unwrap());
            assert_eq!(read.len(), 2);
            assert_eq!(read[0].dense.values, values);
            assert_eq!(read[1].dense.values, values);
            assert!(read[0].sparse.is_none());
            assert_eq!(read[1].sparse.as_ref().unwrap().values, values);
            for i in [0, N - 1] {
                let name = format!("values_{}", i + 1);
                assert_eq!(
                    frame
                        .column::<Vec<i32>>(&format!("dense_{name}"))
                        .unwrap()
                        .unwrap(),
                    [values[i], values[i]]
                );
                assert_eq!(
                    frame.column::<Vec<Option<i32>>>(&name).unwrap().unwrap(),
                    [None, Some(values[i])]
                );
            }
        }
    });
}

#[test]
fn dataframe_row_derive_auto_expand() {
    with_r(|| {
        // One row whose vector expands into N columns.
        let rows = vec![Wide {
            id: 1,
            values: ints(),
        }];
        assert_eq!(
            under_headroom(|| rows.into_dataframe().unwrap().ncol()),
            N + 1
        );
    });
}

#[test]
fn dataframe_builder_rows() {
    with_r(|| {
        let len = under_headroom(|| {
            DataFrame::builder(N)
                .column::<i32>("x", |chunk, offset| {
                    for (i, v) in chunk.iter_mut().enumerate() {
                        *v = i32::try_from(offset + i).unwrap();
                    }
                })
                .column_str("label", |i| Some(i.to_string()))
                .build()
                .nrow()
        });
        assert_eq!(len, N);
    });
}

#[test]
fn typed_columns_project_a_wide_frame_under_headroom() {
    #[::miniextendr_api::miniextendr(dataframe(columns))]
    struct Edges {
        pub last: ::miniextendr_api::RVector<i32>,
        pub first: ::miniextendr_api::RVector<i32>,
        pub absent: ::core::option::Option<::miniextendr_api::RVector<String>>,
    }
    with_r(|| {
        let mut columns = NamedListBuilder::with_capacity(N);
        columns.push("first", 1_i32);
        for i in 1..N - 1 {
            columns.push(format!("col{i}"), 0_i32);
        }
        columns.push("last", 2_i32);
        let frame = columns.into_data_frame().unwrap();
        let shape = under_headroom(|| {
            let edges = Edges::try_from(&frame).unwrap();
            assert_eq!(edges.last.get(0).unwrap(), 2);
            let output = edges.into_dataframe().unwrap();
            (output.nrow(), output.ncol())
        });
        assert_eq!(shape, (1, 2));
    });
}

#[test]
fn reordering_a_wide_frame_shares_the_original_columns_under_headroom() {
    with_r(|| {
        let mut columns = NamedListBuilder::with_capacity(N);
        for i in 0..N {
            columns.push(format!("c{i}"), i32::try_from(i).unwrap());
        }
        let frame = columns.into_data_frame().unwrap();
        let names = frame.names().unwrap();
        let reverse: Vec<_> = names.iter().rev().map(String::as_str).collect();
        let selected = under_headroom(|| frame.select(&reverse));
        assert_eq!(selected.names().unwrap(), reverse);
        let n = frame.as_sexp().xlength();
        for i in 0..n {
            assert_eq!(
                selected.as_sexp().vector_elt(i),
                frame.as_sexp().vector_elt(n - 1 - i)
            );
        }
        let dropped = under_headroom(|| selected.drop("c1"));
        assert_eq!(dropped.ncol(), N - 1);
        assert_eq!(dropped.column_index::<i32>(N - 2).unwrap(), Some(0));
    });
}

#[test]
fn dataframe_builder_columns() {
    with_r(|| {
        let ncol = under_headroom(|| {
            (0..N)
                .fold(DataFrame::builder(2), |builder, j| {
                    builder.column::<i32>(format!("c{j}"), |chunk, _| chunk.fill(1))
                })
                .build()
                .ncol()
        });
        assert_eq!(ncol, N);
    });
}

#[cfg(feature = "serde")]
mod serde_paths {
    use super::*;
    use miniextendr_api::serde::{Exact, RSerializer, vec_to_dataframe};
    use serde::Serialize;

    #[derive(Serialize)]
    struct Point {
        x: i32,
        label: String,
    }

    #[derive(Serialize)]
    struct WithList {
        id: i32,
        values: Vec<i32>,
    }

    fn points() -> Vec<Point> {
        ints()
            .into_iter()
            .map(|x| Point {
                x,
                label: x.to_string(),
            })
            .collect()
    }

    #[test]
    fn serde_sequence_of_structs() {
        with_r(|| {
            let rows = points();
            let len = under_headroom(|| RSerializer::to_sexp(&rows).unwrap().xlength());
            assert_eq!(len, N as isize);
        });
    }

    #[test]
    fn serde_sequence_of_scalars() {
        with_r(|| {
            let scalars = ints();
            assert_eq!(
                under_headroom(|| RSerializer::to_sexp(&scalars).unwrap().xlength()),
                N as isize
            );
        });
    }

    #[test]
    fn serde_sequence_of_vecs() {
        with_r(|| {
            let nested: Vec<Vec<i32>> = ints().into_iter().map(|i| vec![i, i]).collect();
            assert_eq!(
                under_headroom(|| RSerializer::to_sexp(&nested).unwrap().xlength()),
                N as isize
            );
        });
    }

    #[test]
    fn serde_map() {
        with_r(|| {
            let map: BTreeMap<String, i32> = named_ints().into_iter().collect();
            let len = under_headroom(|| RSerializer::to_sexp(&map).unwrap().xlength());
            assert_eq!(len, N as isize);
        });
    }

    #[test]
    fn serde_exact_map() {
        with_r(|| {
            let map: BTreeMap<(i32, i32), i128> = ints()
                .into_iter()
                .map(|i| ((i, i), i128::MAX - i128::from(i)))
                .collect();
            let encoded = Preserved::new(under_headroom(|| {
                Exact(&map).try_into_sexp().expect("encodes")
            }));
            let back = under_headroom(|| {
                Exact::<BTreeMap<(i32, i32), i128>>::try_from_sexp(encoded.as_sexp())
                    .expect("decodes")
            });
            assert_eq!(back.0, map);
        });
    }

    #[test]
    fn serde_vec_to_dataframe() {
        with_r(|| {
            let rows = points();
            assert_eq!(
                under_headroom(|| vec_to_dataframe(&rows).unwrap().nrow()),
                N
            );
        });
    }

    #[test]
    fn serde_vec_to_dataframe_list_column() {
        with_r(|| {
            let rows: Vec<WithList> = ints()
                .into_iter()
                .map(|id| WithList {
                    id,
                    values: vec![id, id],
                })
                .collect();
            assert_eq!(
                under_headroom(|| vec_to_dataframe(&rows).unwrap().nrow()),
                N
            );
        });
    }
}

// endregion

#[test]
fn array_dimnames_have_constant_protect_depth() {
    with_r(|| {
        let rows: Vec<_> = (0..5_000).map(|i| format!("row {i}")).collect();
        let matrix: miniextendr_api::RMatrix<i32> = with_protect_headroom(1_000, || {
            Altrep(0..5_000)
                .with_dimnames([5_000, 1], [Some(rows.as_slice()), None])
                .unwrap()
        });
        assert_eq!(matrix.get([4_999, 0]).unwrap(), 4_999);
        let labels = with_protect_headroom(1_000, || matrix.axis_names(0).unwrap().unwrap());
        drop(matrix);
        assert_eq!(
            Vec::try_from(miniextendr_api::RVector::<String>::try_from(&labels).unwrap()).unwrap(),
            rows
        );
    });
}

#[test]
fn updating_character_values_uses_constant_protect_headroom() {
    with_r(|| {
        let mut input = (0..N)
            .map(|i| i.to_string())
            .collect::<miniextendr_api::RVector<_>>();
        under_headroom(|| {
            input
                .update(|mut s| {
                    s.push('!');
                    s
                })
                .unwrap()
        });
        assert_eq!(input.get(N - 1).unwrap(), "4999!");
    });
}

#[test]
fn rooted_strings_grow_the_pool_not_the_protect_stack() {
    use miniextendr_api::{RString, RVector};
    with_r(|| {
        let input = (0..N).map(|i| i.to_string()).collect::<RVector<_>>();
        let source = RVector::<RString>::try_from_sexp(input.as_sexp()).unwrap();
        drop(input);
        let out = under_headroom(move || {
            let values = Vec::try_from(&source).unwrap();
            drop(source);
            unsafe { sys::R_gc() };
            RVector::try_from_iter(values.into_iter().rev()).unwrap()
        });
        assert_eq!(&*out.get(0).unwrap(), "4999");
        assert_eq!(&*out.get(N - 1).unwrap(), "0");
    });
}

#[test]
fn scoped_scans_reuse_one_slot_and_release_it_on_early_return() {
    use miniextendr_api::{RObject, RVector};
    with_r(|| {
        let text = (0..N).map(|i| Some(i.to_string())).collect::<RVector<_>>();
        let items =
            RVector::from_results((0..N).map(|_| RObject::try_from_sexp(SEXP::nil()))).unwrap();
        under_headroom(|| {
            let before = protect_stack_depth();
            let mut n = 0;
            text.try_for_each(|s| {
                assert_eq!(protect_stack_depth(), before + 1);
                assert_eq!(s.unwrap(), n.to_string());
                n += 1;
                Ok(())
            })
            .unwrap();
            assert_eq!(n, N);
            assert_eq!(protect_stack_depth(), before);
            items
                .try_for_each(|child| {
                    assert!(child.get().is_nil());
                    assert_eq!(protect_stack_depth(), before + 1);
                    Ok(())
                })
                .unwrap();
            assert!(items.try_for_each(|_| Err("done".into())).is_err());
            assert_eq!(protect_stack_depth(), before);
        });
    });
}

#[test]
fn scoped_edits_use_bounded_headroom_for_both_pointer_vectors() {
    use miniextendr_api::{RObject, RVector};
    with_r(|| {
        let mut text = (0..N).map(|i| format!(" {i}")).collect::<RVector<_>>();
        let mut items =
            RVector::from_results((0..N).map(|_| RObject::try_from_sexp(SEXP::nil()))).unwrap();
        under_headroom(|| {
            let before = protect_stack_depth();
            text.try_update_with(|s| Ok(s.trim().into())).unwrap();
            items.try_update_with(|_| Ok(None)).unwrap();
            assert_eq!(protect_stack_depth(), before);
        });
        assert_eq!(text.get(N - 1).unwrap(), (N - 1).to_string());
        assert!(items.get(N - 1).unwrap().is_null());
    });
}

#[test]
fn one_pass_iterator_uses_constant_protect_headroom() {
    with_r(|| {
        let last = under_headroom(|| {
            let x =
                miniextendr_api::RVector::lazy((0..N).map(|i| i32::try_from(i).unwrap())).unwrap();
            Vec::try_from(x.map(|i| i + 1)).unwrap()[N - 1]
        });
        assert_eq!(last, 5000);
    });
}

#[test]
fn lazy_pipeline_pointer_caches_use_constant_headroom() {
    use miniextendr_api::{RObject, RVector};
    with_r(|| {
        under_headroom(|| {
            let s = RVector::lazy((0..N).map(|i| i.to_string())).unwrap();
            let v = RVector::try_lazy(
                (0..N).map(|i| RObject::try_from_sexp(i32::try_from(i).unwrap().into_sexp())),
            )
            .unwrap();
            for i in [0, 8, 17, N - 1, 1] {
                assert_eq!(s.get(i).unwrap(), i.to_string());
                assert_eq!(
                    v.get(i).unwrap().vector::<i32>().unwrap().get(0).unwrap(),
                    i32::try_from(i).unwrap()
                );
            }
        })
    });
}

#[test]
fn lazy_parse_constant_headroom() {
    use miniextendr_api::{RObject, RVector};
    with_r(|| {
        let labels = RVector::indexed_fn(N, |i| i.to_string()).unwrap();
        let source = RObject::from(labels);
        let parsed = source.parse_integer().unwrap();
        drop(source);
        let values = under_headroom(|| parsed.try_copy(..).unwrap());
        assert_eq!(values[N - 1], Some(4_999));
        let native = RVector::<i32>::try_from(&parsed).unwrap();
        let copy = under_headroom(|| native.try_copy_to_r(..).unwrap());
        assert_eq!(copy.get(N - 1).unwrap(), 4_999);
    });
}
