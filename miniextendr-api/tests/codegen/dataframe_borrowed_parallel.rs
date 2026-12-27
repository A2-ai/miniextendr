//! Owned and borrowed rows should use Rayon only for the Rust fill.
#![cfg(feature = "rayon")]

use crate::r_test_utils;

use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

use miniextendr_api::{DataFrameRow, IntoDataFrame, IntoList};

// A skipped field drops wherever the row is consumed. Equal columns alone
// would not tell us if the derive always selected the sequential fallback.
#[derive(Default)]
struct WorkerDrop;

static WORKER_DROPS: AtomicUsize = AtomicUsize::new(0);

impl Drop for WorkerDrop {
    fn drop(&mut self) {
        if miniextendr_api::rayon_bridge::rayon::current_thread_index().is_some() {
            WORKER_DROPS.fetch_add(1, Ordering::Relaxed);
        }
    }
}

#[derive(DataFrameRow)]
struct Owned {
    id: i32,
    #[dataframe(skip)]
    probe: WorkerDrop,
}

#[derive(DataFrameRow)]
struct Local {
    id: i32,
    #[dataframe(skip)]
    probe: std::rc::Rc<WorkerDrop>,
}

#[test]
fn owned_rows_use_workers_only_when_send() {
    use miniextendr_api::dataframe::ColumnarFrame;
    let rows = (0..256)
        .map(|id| Owned {
            id,
            probe: WorkerDrop,
        })
        .collect();
    let columns = OwnedDataFrame::from_rows_par(rows);
    assert_eq!(columns.id, (0..256).collect::<Vec<_>>());
    assert_eq!(WORKER_DROPS.swap(0, Ordering::Relaxed), 256);

    let columns = LocalDataFrame::from_rows_par(vec![Local {
        id: 42,
        probe: std::rc::Rc::new(WorkerDrop),
    }]);
    assert_eq!(columns.id, [42]);
    assert_eq!(WORKER_DROPS.load(Ordering::Relaxed), 0);
}

static WORKER_CLONES: AtomicUsize = AtomicUsize::new(0);

#[derive(Default, IntoList)]
struct Marker {
    value: i32,
}

impl Clone for Marker {
    fn clone(&self) -> Self {
        if miniextendr_api::rayon_bridge::rayon::current_thread_index().is_some() {
            WORKER_CLONES.fetch_add(1, Ordering::Relaxed);
        }
        Self { value: self.value }
    }
}

#[derive(DataFrameRow)]
struct Sample {
    id: i32,
    // The owner cannot be sent, but a shared reference is safe.
    #[dataframe(skip)]
    guard: std::marker::PhantomData<std::sync::MutexGuard<'static, ()>>,
    #[dataframe(as_list)]
    marker: Marker,
}

#[derive(DataFrameRow)]
enum Event {
    Sample {
        #[dataframe(as_list)]
        marker: Marker,
    },
    Missing,
}

#[derive(DataFrameRow)]
struct MainThread {
    #[dataframe(skip)]
    cache: Cell<i32>,
    #[dataframe(as_list)]
    marker: Marker,
}

#[derive(Clone, IntoList)]
struct NoDefault {
    value: i32,
}

#[derive(DataFrameRow)]
struct NoPlaceholder {
    #[dataframe(as_list)]
    marker: Marker,
    #[dataframe(as_list)]
    required: NoDefault,
}

#[test]
fn workers_fill_each_eligible_cell_once_and_fall_back_for_non_sync_rows() {
    r_test_utils::with_r_thread(|| {
        let rows: Vec<_> = (0..4096)
            .map(|id| Sample {
                id,
                guard: std::marker::PhantomData,
                marker: Marker { value: id },
            })
            .collect();
        let serial = rows.as_slice().into_dataframe().unwrap();
        assert_eq!(WORKER_CLONES.load(Ordering::Relaxed), 0);
        let parallel = rows.as_slice().into_dataframe_par().unwrap();
        assert_eq!(WORKER_CLONES.swap(0, Ordering::Relaxed), rows.len());
        assert_eq!(
            parallel.column::<Vec<i32>>("id").unwrap().unwrap(),
            serial.column::<Vec<i32>>("id").unwrap().unwrap()
        );

        let events = vec![
            Event::Missing,
            Event::Sample {
                marker: Marker { value: 1 },
            },
        ];
        let frame = (&events).into_dataframe_par().unwrap();
        assert_eq!(frame.nrow(), events.len());
        assert_eq!(WORKER_CLONES.swap(0, Ordering::Relaxed), 1);

        let local = vec![MainThread {
            cache: Cell::new(42),
            marker: Marker { value: 1 },
        }];
        let frame = (&local).into_dataframe_par().unwrap();
        assert_eq!(frame.nrow(), 1);
        assert_eq!(local[0].cache.get(), 42);
        assert_eq!(WORKER_CLONES.load(Ordering::Relaxed), 0);

        let rows = [NoPlaceholder {
            marker: Marker { value: 1 },
            required: NoDefault { value: 2 },
        }];
        let frame = rows.as_slice().into_dataframe_par().unwrap();
        assert_eq!(frame.nrow(), 1);
        assert_eq!(WORKER_CLONES.load(Ordering::Relaxed), 0);
    });
}

static LIVE: AtomicUsize = AtomicUsize::new(0);

#[derive(IntoList)]
struct Counted {
    value: i32,
}

impl Counted {
    fn new(value: i32) -> Self {
        LIVE.fetch_add(1, Ordering::Relaxed);
        Self { value }
    }
}

impl Default for Counted {
    fn default() -> Self {
        Self::new(-1)
    }
}

impl Clone for Counted {
    fn clone(&self) -> Self {
        assert_ne!(self.value, 37, "fail one cell");
        Self::new(self.value)
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, Ordering::Relaxed);
    }
}

#[derive(DataFrameRow)]
struct Fallible {
    #[dataframe(as_list)]
    cell: Counted,
}

#[test]
fn panicking_fill_drops_written_cells_and_placeholders() {
    r_test_utils::with_r_thread(|| {
        let rows: Vec<_> = (0..256)
            .map(|id| Fallible {
                cell: Counted::new(id),
            })
            .collect();
        let failure = std::panic::catch_unwind(|| rows.as_slice().into_dataframe_par());
        assert!(failure.is_err());
        assert_eq!(LIVE.load(Ordering::Relaxed), rows.len());
        drop(rows);
        assert_eq!(LIVE.load(Ordering::Relaxed), 0);
    });
}

#[derive(DataFrameRow)]
#[dataframe(tag = "category")]
struct Tagged<'a> {
    text: &'a str,
    owned: String,
    slice: &'a [i32],
    #[dataframe(expand)]
    values: Vec<i32>,
}

#[test]
fn a_tag_and_borrowed_cells_do_not_extend_the_source_lifetime() {
    r_test_utils::with_r_thread(|| {
        let result = {
            let text = String::from("from user");
            let numbers = vec![1, 2];
            let rows = [Tagged {
                text: &text,
                owned: String::from("owned"),
                slice: &numbers,
                values: vec![3],
            }];
            rows.as_slice().into_dataframe_par().unwrap()
        };
        assert_eq!(
            result.column::<Vec<String>>("category").unwrap().unwrap(),
            ["Tagged"]
        );
        assert_eq!(
            result.column::<Vec<String>>("text").unwrap().unwrap(),
            ["from user"]
        );
        assert_eq!(
            result.column::<Vec<String>>("owned").unwrap().unwrap(),
            ["owned"]
        );
        assert_eq!(result.column::<Vec<i32>>("values_1").unwrap().unwrap(), [3]);
    });
}
