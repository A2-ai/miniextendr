//! Tests for protect stack limit (`--max-ppsize`) behavior.
//!
//! This test initializes R with a small protect stack (10000 entries) to verify that:
//! 1. `ReprotectSlot` doesn't grow the protect stack on repeated `set()` calls
//! 2. Safe container insertion methods work correctly under constrained stack
//! 3. A `ProtectScope` and the framework's own list, call and serde builders
//!    hold a bounded number of entries however many elements they root
//!
//! **Important**: This test has its own R initialization with `--max-ppsize=10000`,
//! so it cannot share the `r_test_utils` module used by other tests.
//!
//! Run with:
//! ```sh
//! cargo test --manifest-path=miniextendr-api/Cargo.toml --features serde --test ppsize_limit
//! ```

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{OnceLock, mpsc};

use miniextendr_api::convert::AsNamedList;
use miniextendr_api::expression::RCall;
use miniextendr_api::gc_protect::ProtectScope;
use miniextendr_api::list::{List, ListBuilder};
use miniextendr_api::prelude::SexpExt;
use miniextendr_api::strvec::StrVecBuilder;
use miniextendr_api::sys::Rf_allocVector;
use miniextendr_api::thread::RThreadBuilder;
use miniextendr_api::{IntoR, RValue, SEXP, SEXPTYPE};

// region: R initialization with small ppsize

/// Small protect stack size for testing.
/// R's default is 50000. We use 10000 to verify bounded patterns while
/// staying above R's minimum threshold.
const MAX_PPSIZE: &str = "--max-ppsize=10000";

/// Twice `MAX_PPSIZE`: a construction that takes one protect entry per element
/// overflows the stack at this length.
const PAST_LIMIT: usize = 20_000;
const PAST_LIMIT_ISIZE: isize = 20_000;

type Job = Box<dyn FnOnce() + Send + 'static>;

static R_THREAD: OnceLock<mpsc::SyncSender<Job>> = OnceLock::new();

fn initialize_r_with_small_ppsize() {
    unsafe {
        let _engine = miniextendr_engine::REngine::build()
            .with_args(&["R", "--quiet", "--vanilla", MAX_PPSIZE])
            .init()
            .expect("Failed to initialize R with small ppsize");

        miniextendr_api::backtrace::miniextendr_panic_hook();
        miniextendr_api::miniextendr_runtime_init();
        disable_r_stack_checking();

        assert!(
            miniextendr_engine::r_initialized_sentinel(),
            "Rf_initialize_R did not set C stack sentinels"
        );
    }
}

fn disable_r_stack_checking() {
    #[cfg(feature = "nonapi")]
    {
        miniextendr_api::thread::disable_stack_checking_permanently();
    }

    #[cfg(not(feature = "nonapi"))]
    unsafe {
        unsafe extern "C" {
            static mut R_CStackLimit: usize;
        }
        R_CStackLimit = usize::MAX;
    }
}

fn with_r_thread<T, F>(f: F) -> T
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let sender = R_THREAD.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel(16);
        RThreadBuilder::new()
            .name("r-ppsize-test".to_string())
            .stack_size(16 * 1024 * 1024)
            .spawn(move || {
                initialize_r_with_small_ppsize();
                rx.into_iter().for_each(|job: Job| job());
            })
            .expect("Failed to spawn R test thread");
        tx
    });

    let (result_tx, result_rx) = mpsc::sync_channel(1);
    let job: Job = Box::new(move || {
        let result = catch_unwind(AssertUnwindSafe(f));
        let _ = result_tx.send(result);
    });

    sender.send(job).expect("R test thread stopped");
    match result_rx
        .recv()
        .expect("R test thread dropped the response")
    {
        Ok(value) => value,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}
// endregion

// region: Tests

/// Test that ReprotectSlot can handle many iterations without growing the stack.
///
/// With `--max-ppsize=10000`, naively protecting 20000 values without unprotecting
/// would overflow. ReprotectSlot reuses a single slot, so this should work.
#[test]
fn reprotect_slot_no_overflow() {
    with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let initial_count = scope.count();

        // Create a reprotect slot
        let slot = scope.protect_with_index(Rf_allocVector(SEXPTYPE::INTSXP, 1));

        // Count should be 1 (the slot itself)
        assert_eq!(scope.count(), initial_count + 1);

        // Now do 20000 iterations - more than the 10000-slot stack
        // If ReprotectSlot were growing the stack, this would overflow
        for i in 0..20000 {
            let new_vec = Rf_allocVector(SEXPTYPE::INTSXP, (i % 100 + 1) as isize);
            slot.set(new_vec);
        }

        // Count should still be 1
        assert_eq!(
            scope.count(),
            initial_count + 1,
            "ReprotectSlot should not grow protect stack"
        );

        // Verify the slot contains a valid vector
        let len = slot.get().xlength();
        assert_eq!(len, 100, "slot should contain final vector");
    });
}

/// One scope protects twice the stack's worth of values: it takes
/// `STACK_ROOTS` entries, the first of which ends up holding a list of the
/// first value and the rest, and every value survives the collections in
/// between.
#[test]
fn protect_scope_is_bounded() {
    with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let values: Vec<SEXP> = (0..PAST_LIMIT)
            .map(|i| {
                let value = scope.protect_raw(i32::try_from(i).unwrap().into_sexp());
                // Garbage between the values, collected below.
                let _ = Rf_allocVector(SEXPTYPE::INTSXP, 16);
                value
            })
            .collect();
        assert_eq!(scope.count(), ProtectScope::STACK_ROOTS);
        miniextendr_api::sys::R_gc();
        let _ = Rf_allocVector(SEXPTYPE::INTSXP, PAST_LIMIT_ISIZE);
        for (i, value) in values.iter().enumerate() {
            assert_eq!(value.as_slice::<i32>(), [i32::try_from(i).unwrap()]);
        }
    });
}

/// The per-row shape a downstream crate used: protect each row's value
/// through a scope, then assemble the list from the rooted values.
#[test]
fn per_row_scope_protect_past_limit() {
    with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let rows: Vec<SEXP> = (0..PAST_LIMIT)
            .map(|i| scope.protect_raw(vec![i32::try_from(i).unwrap(), 0].into_sexp()))
            .collect();
        let list = scope.protect_raw(List::from_raw_values(rows).as_sexp());
        assert_eq!(list.xlength(), PAST_LIMIT_ISIZE);
        assert_eq!(
            list.vector_elt(PAST_LIMIT_ISIZE - 1).as_slice::<i32>()[0],
            19_999
        );
    });
}

/// `from_values` / `from_pairs` over lazy iterators: each element is built
/// from several allocations and goes into the list as it is made.
#[test]
fn from_iterator_past_limit() {
    with_r_thread(|| {
        let rows = List::from_values((0..PAST_LIMIT).map(|i| {
            let i = i32::try_from(i).unwrap();
            List::from_pairs([("id", vec![i]), ("twice", vec![2 * i])])
        }));
        let rows = miniextendr_api::Preserved::new(rows);
        assert_eq!(rows.xlength(), PAST_LIMIT_ISIZE);
        let last = rows.vector_elt(PAST_LIMIT_ISIZE - 1);
        assert_eq!(unsafe { last.vector_elt(1).as_slice::<i32>() }, [39_998]);

        let named =
            List::from_pairs((0..PAST_LIMIT).map(|i| (format!("k{i}"), i32::try_from(i).unwrap())));
        assert_eq!(named.as_sexp().xlength(), PAST_LIMIT_ISIZE);
    });
}
/// Test ListBuilder with constrained protect stack.
///
/// The builder protects only the list. A child that goes into it straight after
/// its allocation, with nothing allocating in between, needs no protection of
/// its own: the protected list roots it from then on. So the stack holds one
/// entry however many children there are.
#[test]
fn list_builder_bounded_stack() {
    with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let initial_count = scope.count();

        let n = PAST_LIMIT_ISIZE;
        let builder = ListBuilder::new(&scope, PAST_LIMIT);

        for i in 0..n {
            builder.set(i, SEXP::scalar_integer(i32::try_from(i).unwrap()));
        }

        assert_eq!(
            scope.count(),
            initial_count + 1,
            "ListBuilder holds one protect entry, for the list"
        );
        assert_eq!(builder.len(), n);
    });
}

/// Test StrVecBuilder with constrained protect stack.
///
/// StrVecBuilder uses internal protect/unprotect for each string element,
/// keeping stack usage constant (1 for the vector itself).
#[test]
fn strvec_builder_constant_stack() {
    with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let initial_count = scope.count();

        // Build a string vector with 80 elements
        // Each set_str internally protects/unprotects, so stack stays at 1
        let builder = StrVecBuilder::new(&scope, 80);

        for i in 0..80 {
            builder.set_str(i, "test");
        }

        // Stack should only have the string vector itself
        assert_eq!(
            scope.count(),
            initial_count + 1,
            "StrVecBuilder::set_str should have constant stack usage"
        );

        let _ = builder.into_sexp();
    });
}

/// Test List::set_elt with constrained protect stack.
///
/// The safe `set_elt` method protects/unprotects each child during insertion,
/// keeping stack usage constant.
#[test]
fn list_set_elt_constant_stack() {
    with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let initial_count = scope.count();

        // Create a list protected by the scope
        let list = List::from_raw(scope.protect_raw(Rf_allocVector(SEXPTYPE::VECSXP, 80)));

        // Use set_elt which internally protects/unprotects
        for i in 0..80 {
            let child = SEXP::scalar_integer(i as i32);
            list.set_elt(i, child);
        }

        // Stack should only have the list itself
        assert_eq!(
            scope.count(),
            initial_count + 1,
            "List::set_elt should have constant stack usage"
        );
    });
}

/// Combined test: build nested lists under tight stack constraint.
///
/// This exercises a realistic workload where nested structures are built
/// using the bounded patterns: a `ReprotectSlot` reused for every inner list.
#[test]
fn nested_list_under_constraint() {
    with_r_thread(|| unsafe {
        let scope = ProtectScope::new();

        // A list of 20000 lists of 10 elements each, twice the 10000-entry
        // stack: one slot per inner list would overflow it.
        let outer = ListBuilder::new(&scope, PAST_LIMIT);
        // One slot holds whichever inner list is being filled.
        let slot = scope.protect_with_index(SEXP::nil());
        let after_slot = scope.count();

        for i in 0..PAST_LIMIT_ISIZE {
            slot.set(Rf_allocVector(SEXPTYPE::VECSXP, 10));

            // Fill the inner list using set_elt (constant stack per element)
            let inner = List::from_raw(slot.get());
            for j in 0..10 {
                inner.set_elt(j, SEXP::scalar_integer(i32::try_from(i * 10 + j).unwrap()));
            }

            // The outer list roots it from here; the slot moves on.
            outer.set(i, slot.get());
        }

        assert_eq!(
            scope.count(),
            after_slot,
            "Nested list construction should be bounded"
        );

        let _ = outer.into_sexp();
    });
}

// endregion

// region: Conversions past the stack limit
//
// Each conversion below builds a container of `PAST_LIMIT` elements, twice the
// stack. One protect entry per element overflows it (R raises "protect():
// protection stack overflow"); the conversions allocate the container first and
// insert each element as it is made, root the elements off the stack, or
// protect them through a scope, which holds at most 64 entries.

#[test]
fn as_named_list_vec_past_limit() {
    with_r_thread(|| {
        let pairs: Vec<(String, i32)> = (0..PAST_LIMIT)
            .map(|i| (format!("k{i}"), i32::try_from(i).unwrap()))
            .collect();
        let sexp = AsNamedList(pairs).into_sexp();
        assert_eq!(sexp.xlength(), PAST_LIMIT_ISIZE);
    });
}

#[test]
fn as_named_list_array_past_limit() {
    with_r_thread(|| {
        let pairs: Box<[(String, i32); PAST_LIMIT]> = (0..PAST_LIMIT)
            .map(|i| (format!("k{i}"), i32::try_from(i).unwrap()))
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        let sexp = AsNamedList(*pairs).into_sexp();
        assert_eq!(sexp.xlength(), PAST_LIMIT_ISIZE);
    });
}

#[test]
fn as_named_list_slice_past_limit() {
    with_r_thread(|| {
        let pairs: Vec<(String, i32)> = (0..PAST_LIMIT)
            .map(|i| (format!("k{i}"), i32::try_from(i).unwrap()))
            .collect();
        let sexp = AsNamedList(pairs.as_slice()).into_sexp();
        assert_eq!(sexp.xlength(), PAST_LIMIT_ISIZE);
    });
}

#[test]
fn rvalue_list_past_limit() {
    with_r_thread(|| {
        let unnamed = RValue::List(
            (0..PAST_LIMIT)
                .map(|i| (None, RValue::Integer(vec![Some(i32::try_from(i).unwrap())])))
                .collect(),
        );
        assert_eq!(unnamed.into_sexp().xlength(), PAST_LIMIT_ISIZE);

        let named = RValue::List(
            (0..PAST_LIMIT)
                .map(|i| {
                    (
                        Some(format!("k{i}")),
                        RValue::Integer(vec![Some(i32::try_from(i).unwrap())]),
                    )
                })
                .collect(),
        );
        assert_eq!(named.into_sexp().xlength(), PAST_LIMIT_ISIZE);
    });
}

#[test]
fn rcall_build_past_limit() {
    with_r_thread(|| unsafe {
        let call = (0..PAST_LIMIT).fold(RCall::new("c"), |call, i| {
            call.arg_value(i32::try_from(i).unwrap())
        });
        // The function plus one cell per argument.
        assert_eq!(call.build().xlength(), PAST_LIMIT_ISIZE + 1);
    });
}

#[derive(miniextendr_api::DataFrameRow)]
struct WideRow {
    id: i32,
    #[dataframe(expand)]
    values: Vec<i32>,
}

#[derive(miniextendr_api::DataFrameRow)]
#[dataframe(align, tag = "kind")]
enum WideEvent {
    Values {
        #[dataframe(expand)]
        values: Vec<i32>,
    },
    Empty,
}

/// An auto-expanded field makes one column per element of the longest row
/// (#2452); the derive roots each through its scope, which stays bounded.
#[test]
fn dataframe_row_auto_expand_past_limit() {
    use miniextendr_api::dataframe::IntoDataFrame;
    with_r_thread(|| {
        let wide: Vec<i32> = (0..PAST_LIMIT).map(|i| i32::try_from(i).unwrap()).collect();
        let frame = vec![WideRow {
            id: 1,
            values: wide.clone(),
        }]
        .into_dataframe()
        .unwrap();
        assert_eq!(frame.as_sexp().xlength(), PAST_LIMIT_ISIZE + 1);

        let frame = vec![WideEvent::Values { values: wide }, WideEvent::Empty]
            .into_dataframe()
            .unwrap();
        // The tag column plus one per element.
        assert_eq!(frame.as_sexp().xlength(), PAST_LIMIT_ISIZE + 1);
    });
}

/// `DataFrame::builder()` stores each column in the frame's list as it is
/// allocated, native and character alike, so a frame wider than the stack
/// builds (#2465).
#[test]
fn dataframe_builder_past_limit() {
    use miniextendr_api::dataframe::DataFrame;
    with_r_thread(|| unsafe {
        let frame = (0..PAST_LIMIT)
            .fold(DataFrame::builder(2), |builder, j| {
                if j % 2 == 0 {
                    builder.column::<i32>(format!("c{j}"), move |chunk, _| {
                        chunk.fill(i32::try_from(j).unwrap());
                    })
                } else {
                    builder.column_str(format!("c{j}"), move |row| Some(format!("{j}:{row}")))
                }
            })
            .build();
        assert_eq!(frame.ncol(), PAST_LIMIT);
        miniextendr_api::sys::R_gc();
        let last = frame.as_sexp().vector_elt(PAST_LIMIT_ISIZE - 1);
        assert_eq!(
            last.string_elt_str(1),
            Some(format!("{}:1", PAST_LIMIT - 1)).as_deref()
        );
        let first = frame.as_sexp().vector_elt(0);
        assert_eq!(first.as_slice::<i32>(), [0, 0]);
    });
}

#[cfg(feature = "serde")]
mod serde_past_limit {
    use super::*;
    use miniextendr_api::serde::{RSerializer, SerdeRowBuilder, vec_to_dataframe};
    use std::collections::BTreeMap;

    /// A sequence whose elements are not scalars becomes a list.
    #[test]
    fn sequence_past_limit() {
        with_r_thread(|| {
            let rows: Vec<Vec<i32>> = (0..PAST_LIMIT)
                .map(|i| vec![i32::try_from(i).unwrap(), 0])
                .collect();
            let sexp = RSerializer::to_sexp(&rows).unwrap();
            assert_eq!(sexp.type_of(), SEXPTYPE::VECSXP);
            assert_eq!(sexp.xlength(), PAST_LIMIT_ISIZE);
        });
    }

    /// Scalar elements are rooted one by one too, until `end` coalesces them
    /// into an atomic vector.
    #[test]
    fn scalar_sequence_past_limit() {
        with_r_thread(|| {
            let values: Vec<i32> = (0..PAST_LIMIT).map(|i| i32::try_from(i).unwrap()).collect();
            let sexp = RSerializer::to_sexp(&values).unwrap();
            assert_eq!(sexp.type_of(), SEXPTYPE::INTSXP);
            assert_eq!(sexp.xlength(), PAST_LIMIT_ISIZE);
        });
    }

    #[test]
    fn map_past_limit() {
        with_r_thread(|| {
            let map: BTreeMap<String, Vec<i32>> = (0..PAST_LIMIT)
                .map(|i| (format!("k{i:05}"), vec![i32::try_from(i).unwrap(), 0]))
                .collect();
            let sexp = RSerializer::to_sexp(&map).unwrap();
            assert_eq!(sexp.xlength(), PAST_LIMIT_ISIZE);
        });
    }

    #[derive(serde::Serialize)]
    struct Row {
        id: i32,
        values: Vec<i32>,
    }

    /// `values` is a list column: one R object per row.
    #[test]
    fn dataframe_list_column_past_limit() {
        with_r_thread(|| {
            let rows: Vec<Row> = (0..PAST_LIMIT)
                .map(|i| Row {
                    id: i32::try_from(i).unwrap(),
                    values: vec![i32::try_from(i).unwrap(), 0],
                })
                .collect();
            let frame = vec_to_dataframe(&rows).unwrap();
            let values = frame.as_sexp().vector_elt(1);
            assert_eq!(values.type_of(), SEXPTYPE::VECSXP);
            assert_eq!(values.xlength(), PAST_LIMIT_ISIZE);
        });
    }

    /// The streaming builder holds the list column's cells between pushes.
    #[test]
    fn row_builder_list_column_past_limit() {
        with_r_thread(|| {
            let mut builder = SerdeRowBuilder::<Row>::new(Some(PAST_LIMIT));
            for i in 0..PAST_LIMIT {
                let i = i32::try_from(i).unwrap();
                builder
                    .push(Row {
                        id: i,
                        values: vec![i, 0],
                    })
                    .unwrap();
            }
            let frame = builder.finish();
            let values = frame.as_sexp().vector_elt(1);
            assert_eq!(values.type_of(), SEXPTYPE::VECSXP);
            assert_eq!(values.xlength(), PAST_LIMIT_ISIZE);
        });
    }
}
// endregion
