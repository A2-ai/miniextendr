//! Rayon integration for parallel computation with R interop.
//!
//! This module provides seamless Rayon integration by leveraging miniextendr's
//! existing type system (`IntoR`, `RNativeType`, `TryCoerce`).
//!
//! # Design Philosophy
//!
//! **Rust computation: Parallel on Rayon threads (normal 2MB stacks)**
//! **R API calls: Serial on R's main thread (before/after parallel work)**
//!
//! Uses existing infrastructure:
//! - `IntoR` trait for R conversion
//! - `RNativeType` trait for type → SEXPTYPE mapping
//! - `with_r_thread` for the main-thread check
//!
//! # Quick Start
//!
//! ```ignore
//! use miniextendr_api::miniextendr;
//! use miniextendr_api::rayon_bridge::rayon::prelude::*;
//!
//! #[miniextendr]
//! fn parallel_sqrt(x: &[f64]) -> Vec<f64> {
//!     // Pure Rust parallel computation - no R calls inside!
//!     x.par_iter().map(|&v| v.sqrt()).collect()
//! }
//! ```
//!
//! # Architecture
//!
//! ```text
//! ┌───────────────────────────────────────────────────────────┐
//! │                    R Main Thread                          │
//! │  .Call("my_func") → miniextendr entry point               │
//! │  1. Setup: with_r_vec() allocates R vectors               │
//! │  2. Parallel: spawn Rayon work                            │
//! │  3. Cleanup: convert results to R                         │
//! └─────────────────────────┬─────────────────────────────────┘
//!                           ↓
//! ┌───────────────────────────────────────────────────────────┐
//! │              Rayon Thread Pool (2MB stacks)               │
//! │   Thread 1    Thread 2    Thread 3    Thread N            │
//! │      ↓           ↓           ↓           ↓                │
//! │   Compute    Compute    Compute    Compute                │
//! │   ⚠️  PURE RUST ONLY - NO R API CALLS ⚠️                  │
//! └───────────────────────────────────────────────────────────┘
//! ```
//!
//! # Chunk-Based Parallel Fill
//!
//! The `with_r_*` functions handle parallelism internally. Your closure receives
//! a **chunk** (mutable slice) and its **offset** (starting index). The framework
//! splits the data and dispatches chunks to Rayon threads automatically.
//!
//! ```ignore
//! // Fill a vector: closure receives (chunk, offset)
//! with_r_vec(1000, |chunk: &mut [f64], offset: usize| {
//!     for (i, slot) in chunk.iter_mut().enumerate() {
//!         *slot = ((offset + i) as f64).sqrt();
//!     }
//! });
//!
//! // Even simpler: element-wise map
//! with_r_vec_map(1000, |i: usize| (i as f64).sqrt());
//!
//! // Matrix: closure receives (column, col_idx)
//! with_r_matrix(100, 50, |col: &mut [f64], col_idx: usize| {
//!     for (row, slot) in col.iter_mut().enumerate() {
//!         *slot = (row + col_idx * 1000) as f64;
//!     }
//! });
//! ```
//!
//! **Chunk boundaries are deterministic** for a given vector length and thread count.
//! This makes parallel RNG reproducible — seed per-chunk from `offset`:
//!
//! ```ignore
//! use miniextendr_api::rand::{RngExt, SeedableRng, rngs::StdRng};
//!
//! with_r_vec(len, |chunk, offset| {
//!     let offset = u64::try_from(offset).expect("R vector offset fits u64");
//!     let mut rng = StdRng::seed_from_u64(base_seed.wrapping_add(offset));
//!     for slot in chunk { *slot = rng.random(); }
//! });
//! ```
//!
//! **Safety**: The R vector is PROTECTED for the entire duration of parallel writes.
//! GC cannot collect the protected vector, so the slice remains valid.
//!
//! **Critical**: The closure **must contain only pure Rust code**. Do not call any
//! R APIs from Rayon threads - they will panic.
//!
//! # CRITICAL: No R API Calls from Rayon Threads
//!
//! **R API calls from Rayon threads will panic.** R's C API may only be called
//! on R's main thread, and `with_r_thread` checks for it: there is no route
//! from a Rayon pool thread to the main thread.
//!
//! ## Broken Patterns (will panic)
//!
//! ```ignore
//! // PANIC: Rayon threads cannot call R APIs
//! data.par_iter().map(|x| {
//!     unsafe { sys::Rf_ScalarReal(*x) }  // PANICS! with_r_thread not available
//! }).collect()
//!
//! // PANIC: into_sexp() checks for R's main thread and fails on Rayon threads
//! data.par_iter().map(|x| {
//!     x.into_sexp()  // PANICS! with_r_thread not available
//! }).collect()
//! ```
//!
//! ## Efficient Patterns
//!
//! ```ignore
//! // FAST: Pure Rust parallel computation, single R conversion after
//! let results: Vec<f64> = data.par_iter().map(|x| x.sqrt()).collect();
//! results.into_sexp()  // One R call at the end
//!
//! // FAST: Chunk-based parallel fill (framework handles par_chunks_mut)
//! with_r_vec(data.len(), |chunk: &mut [f64], offset| {
//!     for (i, slot) in chunk.iter_mut().enumerate() {
//!         *slot = data[offset + i].sqrt();
//!     }
//! })
//!
//! // FAST: Element-wise parallel map
//! with_r_vec_map(data.len(), |i| data[i].sqrt())
//!
//! // FAST: Use reduce::* for parallel reductions
//! rayon_bridge::reduce::sum(&data)
//! ```
//!
//! ## Special Case: `_unchecked` FFI Functions
//!
//! The `*_unchecked` variants bypass the main-thread check and **must** be called
//! from the R main thread. Calling them from Rayon threads is undefined behavior.
//!
//! ```ignore
//! // UNSAFE: _unchecked variants don't check for the main thread
//! data.par_iter().map(|x| {
//!     unsafe { SEXP::scalar_real_unchecked(*x) }  // UB! No check
//! }).collect()
//! ```
//!
//! # RNG in Parallel Code
//!
//! R's RNG is one global state on R's main thread. Its draws are methods on
//! `RngGuard`, and `RRng` (with the `rand` feature) borrows a guard; both are
//! `!Send` and `!Sync`, so a Rayon closure that draws from them does not
//! compile. For parallel RNG, use chunk-based seeding for reproducibility:
//!
//! ```ignore
//! use miniextendr_api::rand::{RngExt, SeedableRng, rngs::StdRng};
//!
//! // REPRODUCIBLE: Each chunk gets a deterministic seed from its offset
//! with_r_vec(len, |chunk, offset| {
//!     let offset = u64::try_from(offset).expect("R vector offset fits u64");
//!     let mut rng = StdRng::seed_from_u64(base_seed.wrapping_add(offset));
//!     for slot in chunk {
//!         *slot = rng.random();
//!     }
//! });
//!
//! // DOES NOT COMPILE: the guard is `!Sync`, so the closure is not `Send`
//! with_rng(|guard| {
//!     with_r_vec(len, |chunk, _| {
//!         for slot in chunk { *slot = guard.unif_rand(); }
//!     })
//! });
//! ```
//!
//! # Summary
//!
//! | Pattern | Safety | Performance |
//! |---------|--------|-------------|
//! | Pure Rust in `par_iter`, R at end | Safe | Fast |
//! | `with_r_vec` + parallel fill | Safe | Fast |
//! | R FFI (any) in `par_iter` | **Panic** | N/A |
//! | R FFI `_unchecked` in `par_iter` | **UB** | N/A |
//!
//! # APIs That CANNOT Be Called from Rayon Threads
//!
//! The following will **panic** or cause **undefined behavior** if called from
//! inside `par_iter`, `par_chunks`, or any Rayon parallel context:
//!
//! - **Any `ffi::*` function** (both checked and unchecked variants)
//! - **`with_r_thread()`** - panics off R's main thread
//! - **`with_r_vec()`**, **`with_r_matrix()`**, etc. - these use `with_r_thread` internally
//! - **`.into_sexp()`** on any type - checks for R's main thread, fails on Rayon threads
//! - **R's RNG functions** (`sys::unif_rand` etc.) - call R APIs internally
//!   (`RngGuard` and `RRng` are `!Send`, so their draws don't compile there)
//! - **`TryFromSexp::try_from_sexp()`** - may call R for error messages
//!
//! **The golden rule**: Inside Rayon parallel code, use only pure Rust operations
//! on primitive types (`i32`, `f64`, `bool`, etc.) and standard Rust collections.

use crate::IntoR;
use crate::with_r_thread;
use crate::{RNativeType, SEXP, SexpExt};

#[cfg(feature = "rayon")]
pub use rayon;

#[cfg(feature = "rayon")]
use rayon::prelude::*;

// region: Chunk-based parallel fill

/// Pre-allocate an R vector, fill chunks in parallel, return the SEXP.
///
/// The closure `f(chunk, offset)` is called in parallel for each chunk:
/// - `chunk`: mutable slice to fill; every element starts as `NA` (`0` for raw)
/// - `offset`: starting index of this chunk in the overall vector
///
/// The framework handles splitting and parallel dispatch via Rayon's
/// `par_chunks_mut`. **Chunk boundaries are deterministic** for a given
/// vector length and thread count, making parallel RNG reproducible.
///
/// # Type Mapping
///
/// `T` must implement [`RNativeType`]:
/// - `f64` → `REALSXP`
/// - `i32` → `INTSXP`
/// - `RLogical` → `LGLSXP`
/// - `u8` → `RAWSXP`
/// - `Rcomplex` → `CPLXSXP`
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::rand::{RngExt, SeedableRng, rngs::StdRng};
///
/// // Fill with sqrt(index) — framework handles parallelism
/// with_r_vec(1000, |chunk: &mut [f64], offset: usize| {
///     for (i, slot) in chunk.iter_mut().enumerate() {
///         *slot = ((offset + i) as f64).sqrt();
///     }
/// });
///
/// // Reproducible parallel RNG (seed from offset)
/// with_r_vec(1000, |chunk: &mut [f64], offset| {
///     let offset = u64::try_from(offset).expect("R vector offset fits u64");
///     let mut rng = StdRng::seed_from_u64(42_u64.wrapping_add(offset));
///     for slot in chunk { *slot = rng.random(); }
/// });
/// ```
///
/// # Protection
///
/// The vector is PROTECTED during parallel writes. After return, UNPROTECT
/// is called and the SEXP becomes the caller's responsibility.
#[cfg(feature = "rayon")]
pub fn with_r_vec<T, F>(len: usize, f: F) -> SEXP
where
    T: RNativeType + Send + Sync,
    F: Fn(&mut [T], usize) + Send + Sync,
{
    let r_len =
        crate::R_xlen_t::try_from(len).expect("with_r_vec: length exceeds R_xlen_t maximum");

    super::parallel::ensure_pool();

    // Allocate and protect on the R main thread; the vector stays protected
    // until the fill is done.
    let sexp = with_r_thread(move || unsafe {
        crate::OwnedProtect::new(crate::sys::Rf_allocVector_unchecked(T::SEXP_TYPE, r_len))
    });
    // The payload is uninitialized: write-only slots until each worker has
    // given its chunk a value.
    let slots = unsafe {
        std::slice::from_raw_parts_mut(
            T::dataptr_mut(sexp.get()).cast::<std::mem::MaybeUninit<T>>(),
            len,
        )
    };

    if len > 0 {
        let chunk_size = std::cmp::max(1, len / (rayon::current_num_threads() * 4));
        slots
            .par_chunks_mut(chunk_size)
            .enumerate()
            .for_each(|(chunk_idx, chunk)| {
                // `f` may read its chunk, so it starts as `NA`.
                for slot in chunk.iter_mut() {
                    slot.write(T::R_NA);
                }
                // SAFETY: every element of the chunk was just written.
                let chunk = unsafe {
                    std::slice::from_raw_parts_mut(chunk.as_mut_ptr().cast::<T>(), chunk.len())
                };
                f(chunk, chunk_idx * chunk_size);
            });
    }

    sexp.get()
}

/// Pre-allocate an R vector, fill element-wise in parallel, return the SEXP.
///
/// Like [`with_r_vec`] for the common case where each element depends only on
/// its index. Each element is written once, with no `NA` pass first.
///
/// # Example
///
/// ```ignore
/// // Fill with sqrt(index)
/// with_r_vec_map(1000, |i: usize| (i as f64).sqrt());
/// ```
#[cfg(feature = "rayon")]
pub fn with_r_vec_map<T, F>(len: usize, f: F) -> SEXP
where
    T: RNativeType + Send + Sync,
    F: Fn(usize) -> T + Send + Sync,
{
    let r_len =
        crate::R_xlen_t::try_from(len).expect("with_r_vec_map: length exceeds R_xlen_t maximum");
    super::parallel::ensure_pool();
    let sexp = with_r_thread(move || unsafe {
        crate::OwnedProtect::new(crate::sys::Rf_allocVector_unchecked(T::SEXP_TYPE, r_len))
    });
    // Every slot is written below, so the uninitialized payload needs no
    // prefill.
    let slots = unsafe {
        std::slice::from_raw_parts_mut(
            T::dataptr_mut(sexp.get()).cast::<std::mem::MaybeUninit<T>>(),
            len,
        )
    };
    slots.par_iter_mut().enumerate().for_each(|(i, slot)| {
        slot.write(f(i));
    });
    sexp.get()
}

/// Transform an input slice into a new R vector, element-wise in parallel.
///
/// Allocates an output R vector of the same length as `input`, then fills it
/// in parallel using chunk-based dispatch. Each element `output[i] = f(&input[i])`.
///
/// This is the parallel equivalent of `input.iter().map(f).collect::<Vec<U>>()`,
/// but writes directly into R memory (zero intermediate allocation).
///
/// # Example
///
/// ```ignore
/// // Parallel sqrt of an R numeric vector
/// fn parallel_sqrt(x: &[f64]) -> SEXP {
///     par_map(x, |&v| v.sqrt())
/// }
///
/// // Type conversion: i32 → f64
/// fn int_to_double(x: &[i32]) -> SEXP {
///     par_map(x, |&v| v as f64)
/// }
/// ```
#[cfg(feature = "rayon")]
pub fn par_map<T, U, F>(input: &[T], f: F) -> SEXP
where
    T: Send + Sync,
    U: RNativeType + Send + Sync,
    F: Fn(&T) -> U + Send + Sync,
{
    let r_len =
        crate::R_xlen_t::try_from(input.len()).expect("par_map: length exceeds R_xlen_t maximum");
    super::parallel::ensure_pool();
    let sexp = with_r_thread(move || unsafe {
        crate::OwnedProtect::new(crate::sys::Rf_allocVector_unchecked(U::SEXP_TYPE, r_len))
    });
    // Every slot is written below, so the uninitialized payload needs no
    // prefill.
    let slots = unsafe {
        std::slice::from_raw_parts_mut(
            U::dataptr_mut(sexp.get()).cast::<std::mem::MaybeUninit<U>>(),
            input.len(),
        )
    };
    slots.par_iter_mut().enumerate().for_each(|(i, slot)| {
        slot.write(f(&input[i]));
    });
    sexp.get()
}

/// Two-input element-wise parallel map into a new R vector.
///
/// Like [`par_map`] but zips two input slices: `output[i] = f(&a[i], &b[i])`.
///
/// # Panics
///
/// Panics if `a.len() != b.len()`.
///
/// # Example
///
/// ```ignore
/// // Parallel element-wise addition
/// fn vec_add(a: &[f64], b: &[f64]) -> SEXP {
///     par_map2(a, b, |&x, &y| x + y)
/// }
///
/// // Weighted transform
/// fn weighted_sqrt(values: &[f64], weights: &[f64]) -> SEXP {
///     par_map2(values, weights, |&v, &w| v.sqrt() * w)
/// }
/// ```
#[cfg(feature = "rayon")]
pub fn par_map2<T, U, V, F>(a: &[T], b: &[U], f: F) -> SEXP
where
    T: Send + Sync,
    U: Send + Sync,
    V: RNativeType + Send + Sync,
    F: Fn(&T, &U) -> V + Send + Sync,
{
    assert_eq!(
        a.len(),
        b.len(),
        "par_map2: input slices must have equal length ({} vs {})",
        a.len(),
        b.len()
    );
    let r_len =
        crate::R_xlen_t::try_from(a.len()).expect("par_map2: length exceeds R_xlen_t maximum");
    super::parallel::ensure_pool();
    let sexp = with_r_thread(move || unsafe {
        crate::OwnedProtect::new(crate::sys::Rf_allocVector_unchecked(V::SEXP_TYPE, r_len))
    });
    // Every slot is written below, so the uninitialized payload needs no
    // prefill.
    let slots = unsafe {
        std::slice::from_raw_parts_mut(
            V::dataptr_mut(sexp.get()).cast::<std::mem::MaybeUninit<V>>(),
            a.len(),
        )
    };
    slots.par_iter_mut().enumerate().for_each(|(i, slot)| {
        slot.write(f(&a[i], &b[i]));
    });
    sexp.get()
}

/// Three-input element-wise parallel map into a new R vector.
///
/// Like [`par_map2`] but zips three input slices: `output[i] = f(&a[i], &b[i], &c[i])`.
///
/// # Panics
///
/// Panics if the three slices have different lengths.
///
/// # Example
///
/// ```ignore
/// // Fused multiply-add: a * b + c
/// fn fma(a: &[f64], b: &[f64], c: &[f64]) -> SEXP {
///     par_map3(a, b, c, |&x, &y, &z| x * y + z)
/// }
/// ```
#[cfg(feature = "rayon")]
pub fn par_map3<A, B, C, V, F>(a: &[A], b: &[B], c: &[C], f: F) -> SEXP
where
    A: Send + Sync,
    B: Send + Sync,
    C: Send + Sync,
    V: RNativeType + Send + Sync,
    F: Fn(&A, &B, &C) -> V + Send + Sync,
{
    assert!(
        a.len() == b.len() && b.len() == c.len(),
        "par_map3: input slices must have equal length ({}, {}, {})",
        a.len(),
        b.len(),
        c.len()
    );
    let r_len =
        crate::R_xlen_t::try_from(a.len()).expect("par_map3: length exceeds R_xlen_t maximum");
    super::parallel::ensure_pool();
    let sexp = with_r_thread(move || unsafe {
        crate::OwnedProtect::new(crate::sys::Rf_allocVector_unchecked(V::SEXP_TYPE, r_len))
    });
    // Every slot is written below, so the uninitialized payload needs no
    // prefill.
    let slots = unsafe {
        std::slice::from_raw_parts_mut(
            V::dataptr_mut(sexp.get()).cast::<std::mem::MaybeUninit<V>>(),
            a.len(),
        )
    };
    slots.par_iter_mut().enumerate().for_each(|(i, slot)| {
        slot.write(f(&a[i], &b[i], &c[i]));
    });
    sexp.get()
}

/// Pre-allocate an R matrix, fill columns in parallel, return the SEXP.
///
/// The closure `f(column, col_idx)` is called in parallel for each column:
/// - `column`: mutable slice of length `nrow` (one column); every element
///   starts as `NA` (`0` for raw)
/// - `col_idx`: column index (0-based)
///
/// R matrices are column-major, so each column is a contiguous slice.
///
/// # Example
///
/// ```ignore
/// // Create a 100x50 matrix, fill by column
/// with_r_matrix(100, 50, |col: &mut [f64], col_idx: usize| {
///     for (row, slot) in col.iter_mut().enumerate() {
///         *slot = (row + col_idx * 1000) as f64;
///     }
/// });
/// ```
///
/// # Protection
///
/// The matrix is PROTECTED during parallel writes. After return, UNPROTECT
/// is called and the SEXP becomes the caller's responsibility.
#[cfg(feature = "rayon")]
pub fn with_r_matrix<T, F>(nrow: usize, ncol: usize, f: F) -> SEXP
where
    T: RNativeType + Send + Sync,
    F: Fn(&mut [T], usize) + Send + Sync,
{
    // Validate dimensions fit in i32 (R uses int for matrix dims)
    assert!(
        nrow <= i32::MAX as usize,
        "with_r_matrix: nrow {} exceeds i32 maximum",
        nrow
    );
    assert!(
        ncol <= i32::MAX as usize,
        "with_r_matrix: ncol {} exceeds i32 maximum",
        ncol
    );

    // Checked multiply for total length
    let len = nrow
        .checked_mul(ncol)
        .expect("with_r_matrix: nrow * ncol overflow");

    crate::R_xlen_t::try_from(len).expect("with_r_matrix: total length exceeds R_xlen_t maximum");

    super::parallel::ensure_pool();

    // Allocate and protect on the R main thread, and get the data pointer;
    // the matrix stays protected until the fill is done
    // SAFETY: `nrow`/`ncol <= i32::MAX` asserted above, so these narrowing
    // casts cannot truncate.
    #[allow(clippy::cast_possible_truncation)]
    let (nrow_i32, ncol_i32) = (nrow as i32, ncol as i32);
    let sexp = with_r_thread(move || unsafe {
        crate::OwnedProtect::new(crate::sys::Rf_allocMatrix_unchecked(
            T::SEXP_TYPE,
            nrow_i32,
            ncol_i32,
        ))
    });
    // The payload is uninitialized: write-only slots until each worker has
    // given its column a value.
    let slots = unsafe {
        std::slice::from_raw_parts_mut(
            T::dataptr_mut(sexp.get()).cast::<std::mem::MaybeUninit<T>>(),
            len,
        )
    };

    if nrow > 0 && ncol > 0 {
        slots
            .par_chunks_mut(nrow)
            .enumerate()
            .for_each(|(col_idx, col)| {
                // `f` may read its column, so it starts as `NA`.
                for slot in col.iter_mut() {
                    slot.write(T::R_NA);
                }
                // SAFETY: every element of the column was just written.
                let col = unsafe {
                    std::slice::from_raw_parts_mut(col.as_mut_ptr().cast::<T>(), col.len())
                };
                f(col, col_idx);
            });
    }

    sexp.get()
}

/// Pre-allocate an N-dimensional R array, fill slabs in parallel, return the SEXP.
///
/// The closure `f(slab, slab_idx)` is called in parallel for each slab:
/// - `slab`: mutable slice of one slab (product of all dims except the last);
///   every element starts as `NA` (`0` for raw)
/// - `slab_idx`: slab index along the last dimension (0-based)
///
/// For dims `[d0, d1, ..., dN]`, each slab has `d0 * d1 * ... * d(N-1)` elements
/// and there are `dN` slabs total. A one-dimensional array has one element
/// per slab. An empty array keeps its dimensions and skips the fill callback.
///
/// # Example
///
/// ```ignore
/// // Create a 2x3x4 array, 4 slabs of 6 elements each
/// with_r_array([2, 3, 4], |slab: &mut [f64], slab_idx: usize| {
///     for (i, val) in slab.iter_mut().enumerate() {
///         *val = (slab_idx * 100 + i) as f64;
///     }
/// });
/// ```
///
/// # Protection
///
/// The array is PROTECTED during parallel writes. After return, UNPROTECT
/// is called and the SEXP becomes the caller's responsibility.
#[cfg(feature = "rayon")]
pub fn with_r_array<T, const NDIM: usize, F>(dims: [usize; NDIM], f: F) -> SEXP
where
    T: RNativeType + Send + Sync,
    F: Fn(&mut [T], usize) + Send + Sync,
{
    // Validate each dimension fits in i32 (R uses int for dim attribute)
    for (i, &d) in dims.iter().enumerate() {
        assert!(
            d <= i32::MAX as usize,
            "with_r_array: dims[{}] = {} exceeds i32 maximum",
            i,
            d
        );
    }

    let &slab_count = dims
        .last()
        .expect("with_r_array requires at least one dimension");
    // A zero extent makes the whole array empty even when earlier extents
    // alone would overflow.
    let total_len = if dims.contains(&0) {
        0
    } else {
        dims.iter()
            .try_fold(1usize, |acc, &d| acc.checked_mul(d))
            .expect("with_r_array: dimension product overflow")
    };

    let r_len = crate::R_xlen_t::try_from(total_len)
        .expect("with_r_array: total length exceeds R_xlen_t maximum");

    super::parallel::ensure_pool();

    // Allocate, protect and set dims on the R main thread, and get the data
    // pointer; the array stays protected until the fill is done
    let sexp = with_r_thread(move || unsafe {
        let sexp =
            crate::OwnedProtect::new(crate::sys::Rf_allocVector_unchecked(T::SEXP_TYPE, r_len));

        let (dim_sexp, dim_s) = crate::into_r::alloc_r_vector_unchecked::<i32>(NDIM);
        crate::sys::Rf_protect_unchecked(dim_sexp);

        for (slot, &d) in dim_s.iter_mut().zip(dims.iter()) {
            slot.write(i32::try_from(d).expect("dimension exceeds i32"));
        }

        sexp.set_attr_unchecked(SEXP::dim_symbol(), dim_sexp);
        crate::sys::Rf_unprotect_unchecked(1); // unprotect dim_sexp, sexp stays protected
        sexp
    });
    if total_len == 0 {
        return sexp.get();
    }

    // The payload is uninitialized: write-only slots until each worker has
    // given its slab a value.
    let slots = unsafe {
        std::slice::from_raw_parts_mut(
            T::dataptr_mut(sexp.get()).cast::<std::mem::MaybeUninit<T>>(),
            total_len,
        )
    };

    let slab_size = total_len / slab_count;
    slots
        .par_chunks_mut(slab_size)
        .enumerate()
        .for_each(|(slab_idx, slab)| {
            // `f` may read its slab, so it starts as `NA`.
            for slot in slab.iter_mut() {
                slot.write(T::R_NA);
            }
            // SAFETY: every element of the slab was just written.
            let slab = unsafe {
                std::slice::from_raw_parts_mut(slab.as_mut_ptr().cast::<T>(), slab.len())
            };
            f(slab, slab_idx);
        });
    sexp.get()
}

/// Pre-allocate an R matrix and return it as [`RMatrix<T>`][crate::rarray::RMatrix].
///
/// This is like [`with_r_matrix`] but returns a typed wrapper instead of raw SEXP.
///
/// # Example
///
/// ```ignore
/// let matrix: RMatrix<f64> = new_r_matrix(3, 4, |col, col_idx| {
///     for (row, slot) in col.iter_mut().enumerate() {
///         *slot = (row + col_idx * 10) as f64;
///     }
/// });
/// ```
#[cfg(feature = "rayon")]
pub fn new_r_matrix<T, F>(nrow: usize, ncol: usize, f: F) -> crate::rarray::RMatrix<T>
where
    T: RNativeType + Send + Sync,
    F: Fn(&mut [T], usize) + Send + Sync,
{
    let sexp = with_r_matrix(nrow, ncol, f);
    // Safety: we just allocated this with correct type and dims
    unsafe { crate::rarray::RMatrix::from_allocated(sexp, [nrow, ncol]) }
}

/// Pre-allocate an N-dimensional R array and return it as [`RArray<T, NDIM>`][crate::rarray::RArray].
///
/// This is like [`with_r_array`] but returns a typed wrapper instead of raw SEXP.
///
/// # Example
///
/// ```ignore
/// let array: RArray<f64, 3> = new_r_array([2, 3, 4], |slab, slab_idx| {
///     for (i, slot) in slab.iter_mut().enumerate() {
///         *slot = (slab_idx * 100 + i) as f64;
///     }
/// });
/// ```
#[cfg(feature = "rayon")]
pub fn new_r_array<T, const NDIM: usize, F>(
    dims: [usize; NDIM],
    f: F,
) -> crate::rarray::RArray<T, NDIM>
where
    T: RNativeType + Send + Sync,
    F: Fn(&mut [T], usize) + Send + Sync,
{
    let sexp = with_r_array(dims, f);
    // Safety: we just allocated this with correct type and dims
    unsafe { crate::rarray::RArray::from_allocated(sexp, dims) }
}

// endregion

// region: RDataFrameBuilder (relocated to crate::dataframe_builder, #1055)

// `RDataFrameBuilder` and its helper types moved to the ungated
// `crate::dataframe_builder` module so `DataFrame::builder` is available without
// the `rayon` feature (the parallel fill pass is the only rayon-specific part,
// now gated inside `build`). Re-exported here so the documented
// `crate::rayon_bridge::RDataFrameBuilder` path still resolves under `rayon`.
pub use crate::dataframe_builder::RDataFrameBuilder;

// endregion

// region: Parallel reduction

/// Parallel reduction operations.
///
/// These functions perform parallel computation and convert to R scalars.
#[cfg(feature = "rayon")]
pub mod reduce {
    use super::*;

    /// Parallel sum → R scalar (f64).
    pub fn sum(slice: &[f64]) -> SEXP {
        super::super::parallel::ensure_pool();
        let total: f64 = slice.par_iter().sum();
        with_r_thread(move || total.into_sexp())
    }

    /// Parallel sum → R scalar (i32).
    pub fn sum_int(slice: &[i32]) -> SEXP {
        super::super::parallel::ensure_pool();
        let total: i32 = slice.par_iter().sum();
        with_r_thread(move || total.into_sexp())
    }

    /// Parallel minimum.
    pub fn min(slice: &[f64]) -> SEXP {
        super::super::parallel::ensure_pool();
        let min_val = slice
            .par_iter()
            .copied()
            .reduce(|| f64::INFINITY, |a, b| a.min(b));
        with_r_thread(move || min_val.into_sexp())
    }

    /// Parallel maximum.
    pub fn max(slice: &[f64]) -> SEXP {
        super::super::parallel::ensure_pool();
        let max_val = slice
            .par_iter()
            .copied()
            .reduce(|| f64::NEG_INFINITY, |a, b| a.max(b));
        with_r_thread(move || max_val.into_sexp())
    }

    /// Parallel mean.
    pub fn mean(slice: &[f64]) -> SEXP {
        super::super::parallel::ensure_pool();
        if slice.is_empty() {
            return with_r_thread(|| f64::NAN.into_sexp());
        }

        let (sum, count) = slice
            .par_iter()
            .fold(|| (0.0_f64, 0_usize), |(s, c), &x| (s + x, c + 1))
            .reduce(|| (0.0, 0), |(s1, c1), (s2, c2)| (s1 + s2, c1 + c2));

        let mean_val = sum / count as f64;
        with_r_thread(move || mean_val.into_sexp())
    }
}

// endregion

// region: Performance utilities

#[cfg(feature = "rayon")]
pub mod perf {
    /// Get number of threads in Rayon pool.
    pub fn num_threads() -> usize {
        rayon::current_num_threads()
    }

    /// Check if in a Rayon thread.
    pub fn in_rayon_thread() -> bool {
        rayon::current_thread_index().is_some()
    }

    /// Get thread index.
    pub fn thread_index() -> Option<usize> {
        rayon::current_thread_index()
    }
}

// endregion

// region: Adapter Traits

/// Adapter trait for exposing parallel iteration operations to R.
///
/// Implement the trait for a Rust collection. A function or inherent
/// method exported to R can call its parallel operations.
///
/// # Design
///
/// The trait is designed around non-consuming parallel operations:
/// - Aggregations (sum, min, max, mean, count)
/// - Predicates (any, all, find)
/// - Transformations that return new collections (map, filter)
///
/// # Interior Mutability
///
/// The iterator borrows the collection through `&self`. Parallel workers
/// operate on its Rust data.
///
/// # Example
///
/// ```
/// use miniextendr_api::rayon_bridge::RParallelIterator;
/// use rayon::prelude::*;
///
/// struct ParallelData(Vec<f64>);
///
/// impl RParallelIterator for ParallelData {
///     type Item = f64;
///
///     fn par_iter(&self) -> impl ParallelIterator<Item = f64> + '_ {
///         self.0.par_iter().copied()
///     }
/// }
///
/// assert_eq!(ParallelData(vec![1.0, 2.0]).par_sum(), 3.0);
/// ```
#[cfg(feature = "rayon")]
pub trait RParallelIterator {
    /// The element type produced by the parallel iterator.
    type Item: Send + Sync + Copy;

    /// Returns a parallel iterator over the elements.
    ///
    /// Implementations should return an iterator that yields `Self::Item` values.
    fn par_iter(&self) -> impl rayon::iter::ParallelIterator<Item = Self::Item> + '_;

    /// Returns the number of elements, if known.
    ///
    /// Default implementation returns -1 (unknown).
    fn par_len(&self) -> i32 {
        -1
    }

    /// Computes the parallel sum of f64 elements.
    ///
    /// Default implementation requires `Self::Item` to be convertible to f64.
    fn par_sum(&self) -> f64
    where
        Self::Item: Into<f64>,
    {
        par_iter_ready(self).map(|x| x.into()).sum()
    }

    /// Computes the parallel sum of i32 elements.
    fn par_sum_int(&self) -> i32
    where
        Self::Item: Into<i32>,
    {
        par_iter_ready(self).map(|x| x.into()).sum()
    }

    /// Computes the parallel sum of i64 elements (returned as f64 for R).
    fn par_sum_i64(&self) -> f64
    where
        Self::Item: Into<i64>,
    {
        par_iter_ready(self).map(|x| x.into()).sum::<i64>() as f64
    }

    /// Computes the parallel mean of f64 elements.
    fn par_mean(&self) -> f64
    where
        Self::Item: Into<f64>,
    {
        let (sum, count) = par_iter_ready(self)
            .map(|x| (x.into(), 1usize))
            .reduce(|| (0.0, 0), |(s1, c1), (s2, c2)| (s1 + s2, c1 + c2));

        if count == 0 {
            f64::NAN
        } else {
            sum / count as f64
        }
    }

    /// Finds the parallel minimum.
    fn par_min(&self) -> Option<Self::Item>
    where
        Self::Item: Ord,
    {
        par_iter_ready(self).min()
    }

    /// Finds the parallel maximum.
    fn par_max(&self) -> Option<Self::Item>
    where
        Self::Item: Ord,
    {
        par_iter_ready(self).max()
    }

    /// Finds the parallel minimum f64 (handles NaN).
    fn par_min_f64(&self) -> f64
    where
        Self::Item: Into<f64>,
    {
        par_iter_ready(self)
            .map(|x| x.into())
            .reduce(|| f64::INFINITY, |a, b| a.min(b))
    }

    /// Finds the parallel maximum f64 (handles NaN).
    fn par_max_f64(&self) -> f64
    where
        Self::Item: Into<f64>,
    {
        par_iter_ready(self)
            .map(|x| x.into())
            .reduce(|| f64::NEG_INFINITY, |a, b| a.max(b))
    }

    /// Counts the number of elements in parallel.
    ///
    /// The count is returned to R as an `int`; collections larger than
    /// `i32::MAX` saturate rather than silently wrapping.
    fn par_count(&self) -> i32 {
        i32::try_from(par_iter_ready(self).count()).unwrap_or(i32::MAX)
    }

    /// Computes the parallel product of f64 elements.
    fn par_product(&self) -> f64
    where
        Self::Item: Into<f64>,
    {
        par_iter_ready(self).map(|x| x.into()).product()
    }

    /// Returns true if any element satisfies the predicate (greater than threshold).
    fn par_any_gt(&self, threshold: f64) -> bool
    where
        Self::Item: Into<f64>,
    {
        par_iter_ready(self).any(|x| x.into() > threshold)
    }

    /// Returns true if all elements satisfy the predicate (greater than threshold).
    fn par_all_gt(&self, threshold: f64) -> bool
    where
        Self::Item: Into<f64>,
    {
        par_iter_ready(self).all(|x| x.into() > threshold)
    }

    /// Returns true if any element satisfies the predicate (less than threshold).
    fn par_any_lt(&self, threshold: f64) -> bool
    where
        Self::Item: Into<f64>,
    {
        par_iter_ready(self).any(|x| x.into() < threshold)
    }

    /// Returns true if all elements satisfy the predicate (less than threshold).
    fn par_all_lt(&self, threshold: f64) -> bool
    where
        Self::Item: Into<f64>,
    {
        par_iter_ready(self).all(|x| x.into() < threshold)
    }

    /// Counts elements greater than threshold.
    fn par_count_gt(&self, threshold: f64) -> i32
    where
        Self::Item: Into<f64>,
    {
        i32::try_from(
            par_iter_ready(self)
                .filter(|&x| x.into() > threshold)
                .count(),
        )
        .unwrap_or(i32::MAX)
    }

    /// Counts elements less than threshold.
    fn par_count_lt(&self, threshold: f64) -> i32
    where
        Self::Item: Into<f64>,
    {
        i32::try_from(
            par_iter_ready(self)
                .filter(|&x| x.into() < threshold)
                .count(),
        )
        .unwrap_or(i32::MAX)
    }

    /// Counts elements equal to value (within epsilon for floats).
    fn par_count_eq(&self, value: f64, epsilon: f64) -> i32
    where
        Self::Item: Into<f64>,
    {
        i32::try_from(
            par_iter_ready(self)
                .filter(|&x| (x.into() - value).abs() <= epsilon)
                .count(),
        )
        .unwrap_or(i32::MAX)
    }

    /// Computes variance in parallel.
    fn par_variance(&self) -> f64
    where
        Self::Item: Into<f64>,
    {
        let mean = self.par_mean();
        if mean.is_nan() {
            return f64::NAN;
        }

        let (sum_sq_diff, count) = par_iter_ready(self)
            .map(|x| {
                let diff = x.into() - mean;
                (diff * diff, 1usize)
            })
            .reduce(|| (0.0, 0), |(s1, c1), (s2, c2)| (s1 + s2, c1 + c2));

        if count <= 1 {
            f64::NAN
        } else {
            sum_sq_diff / (count - 1) as f64 // Bessel's correction
        }
    }

    /// Computes standard deviation in parallel.
    fn par_std_dev(&self) -> f64
    where
        Self::Item: Into<f64>,
    {
        self.par_variance().sqrt()
    }

    /// Collects elements greater than threshold into a `Vec<f64>`.
    fn par_filter_gt(&self, threshold: f64) -> Vec<f64>
    where
        Self::Item: Into<f64>,
    {
        par_iter_ready(self)
            .filter(|&x| x.into() > threshold)
            .map(|x| x.into())
            .collect()
    }

    /// Collects elements less than threshold into a `Vec<f64>`.
    fn par_filter_lt(&self, threshold: f64) -> Vec<f64>
    where
        Self::Item: Into<f64>,
    {
        par_iter_ready(self)
            .filter(|&x| x.into() < threshold)
            .map(|x| x.into())
            .collect()
    }

    /// Applies a scalar operation and collects results (multiply by factor).
    fn par_scale(&self, factor: f64) -> Vec<f64>
    where
        Self::Item: Into<f64>,
    {
        par_iter_ready(self).map(|x| x.into() * factor).collect()
    }

    /// Applies offset and collects results (add offset).
    fn par_offset(&self, offset: f64) -> Vec<f64>
    where
        Self::Item: Into<f64>,
    {
        par_iter_ready(self).map(|x| x.into() + offset).collect()
    }

    /// Clamps values to range and collects results.
    fn par_clamp(&self, min: f64, max: f64) -> Vec<f64>
    where
        Self::Item: Into<f64>,
    {
        par_iter_ready(self)
            .map(|x| x.into().clamp(min, max))
            .collect()
    }

    /// Applies absolute value and collects results.
    fn par_abs(&self) -> Vec<f64>
    where
        Self::Item: Into<f64>,
    {
        par_iter_ready(self).map(|x| x.into().abs()).collect()
    }

    /// Applies square root and collects results.
    fn par_sqrt(&self) -> Vec<f64>
    where
        Self::Item: Into<f64>,
    {
        par_iter_ready(self).map(|x| x.into().sqrt()).collect()
    }

    /// Applies power and collects results.
    fn par_pow(&self, exp: f64) -> Vec<f64>
    where
        Self::Item: Into<f64>,
    {
        par_iter_ready(self).map(|x| x.into().powf(exp)).collect()
    }

    /// Applies natural log and collects results.
    fn par_ln(&self) -> Vec<f64>
    where
        Self::Item: Into<f64>,
    {
        par_iter_ready(self).map(|x| x.into().ln()).collect()
    }

    /// Applies exp and collects results.
    fn par_exp(&self) -> Vec<f64>
    where
        Self::Item: Into<f64>,
    {
        par_iter_ready(self).map(|x| x.into().exp()).collect()
    }
}

/// Size the rayon pool per `docs/RAYON.md`'s precedence table, then hand back
/// the source's parallel iterator. Module-private free fn — deliberately *not*
/// an overridable [`RParallelIterator`] method — so this single choke point
/// (the `ensure_pool()` call that keeps every default aggregation below
/// CRAN-core-limit compliant) cannot be bypassed by a downstream trait impl.
#[cfg(feature = "rayon")]
fn par_iter_ready<T>(source: &T) -> impl rayon::iter::ParallelIterator<Item = T::Item> + '_
where
    T: RParallelIterator + ?Sized,
{
    super::parallel::ensure_pool();
    source.par_iter()
}

/// Adapter trait for parallel collection extension.
///
/// This trait provides a way to extend collections in parallel, useful for
/// building up large collections from multiple sources efficiently.
///
/// # Interior Mutability
///
/// The trait accepts `&self`, so a mutable collection needs interior mutability.
///
/// # Example
///
/// ```
/// use miniextendr_api::rayon_bridge::RParallelExtend;
/// use rayon::prelude::*;
/// use std::sync::Mutex;
///
/// struct ParallelBuffer(Mutex<Vec<f64>>);
///
/// impl RParallelExtend<f64> for ParallelBuffer {
///     fn par_extend(&self, items: Vec<f64>) {
///         self.0.lock().unwrap().par_extend(items);
///     }
/// }
///
/// let buffer = ParallelBuffer(Mutex::new(Vec::new()));
/// buffer.par_extend_from_slice(&[1.0, 2.0]);
/// assert_eq!(buffer.0.into_inner().unwrap(), [1.0, 2.0]);
/// ```
#[cfg(feature = "rayon")]
pub trait RParallelExtend<T: Send> {
    /// Extends the collection with items from a Vec in parallel.
    fn par_extend(&self, items: Vec<T>);

    /// Extends the collection with items from a slice (clones items).
    fn par_extend_from_slice(&self, items: &[T])
    where
        T: Clone + Sync,
    {
        self.par_extend(items.to_vec());
    }

    /// Returns the current length of the collection.
    ///
    /// Default implementation returns -1 (unknown).
    fn par_len(&self) -> i32 {
        -1
    }

    /// Returns true if the collection is empty.
    fn par_is_empty(&self) -> bool {
        self.par_len() == 0
    }

    /// Clears the collection.
    ///
    /// Default implementation does nothing.
    fn par_clear(&self) {}

    /// Reserves capacity for at least `additional` more elements.
    ///
    /// Default implementation does nothing.
    fn par_reserve(&self, _additional: i32) {}
}

// endregion

// region: ColumnWriter for parallel DataFrame fill

/// Send+Sync wrapper for scatter-writing into pre-allocated Vec columns.
///
/// Used by the `DataFrameRow` derive macro. Not intended for direct use.
///
/// # Safety contract
///
/// - Backing Vec must have `len == n` with every element initialized (the
///   derive fills it with `Default` placeholders, or `None`); each write drops
///   the placeholder it replaces.
/// - Every index in `0..n` must be written exactly once before the Vec is read.
/// - No two threads may write to the same index.
#[doc(hidden)]
pub struct ColumnWriter<T> {
    ptr: *mut T,
    len: usize,
}

unsafe impl<T: Send> Send for ColumnWriter<T> {}
unsafe impl<T: Send> Sync for ColumnWriter<T> {}

impl<T> ColumnWriter<T> {
    /// Create a new writer for a Vec whose elements are all initialized.
    ///
    /// # Safety
    /// Vec must have `len` already set. Caller must write all indices before reading.
    #[inline]
    pub unsafe fn new(vec: &mut Vec<T>) -> Self {
        Self {
            ptr: vec.as_mut_ptr(),
            len: vec.len(),
        }
    }

    /// Reserve one destination so the borrowed row fill can use the same
    /// `push` statements as the sequential fill.
    ///
    /// # Safety
    /// The caller must meet [`Self::write`]'s requirements for the slot's
    /// entire lifetime, including exclusive access to this index.
    #[inline]
    pub unsafe fn slot(&self, index: usize) -> ColumnSlot<'_, T> {
        ColumnSlot(self, index)
    }

    /// Replace the value at index, dropping the one there. Each index must be
    /// written by exactly one thread.
    ///
    /// # Safety
    /// - `index` must be in bounds (`< len`).
    /// - No two threads may call this with the same `index`.
    #[inline]
    pub unsafe fn write(&self, index: usize, value: T) {
        debug_assert!(
            index < self.len,
            "ColumnWriter: index {index} out of bounds"
        );
        unsafe {
            *self.ptr.add(index) = value;
        }
    }
}

/// The unique destination for one cell of a borrowed row.
#[doc(hidden)]
pub struct ColumnSlot<'a, T>(&'a ColumnWriter<T>, usize);

impl<T> ColumnSlot<'_, T> {
    #[inline]
    pub fn push(self, value: T) {
        // SAFETY: slot() reserved this index. Consuming self prevents reuse.
        unsafe { self.0.write(self.1, value) }
    }
}

// endregion

// region: Standard rayon trait extensions

/// Extension trait for collecting indexed parallel iterators directly into R memory.
///
/// This is the primary bridge between Rayon's parallel computation and R's data
/// structures. It extends every `IndexedParallelIterator` with a `.collect_r()`
/// method that writes directly into pre-allocated R memory — zero intermediate
/// allocation.
///
/// Most parallel iterator chains are indexed (known length):
/// - `slice.par_iter().map(...)` — indexed
/// - `(0..n).into_par_iter().map(...)` — indexed
/// - `vec.into_par_iter().map(...)` — indexed
/// - `.enumerate()`, `.zip()`, `.take()`, `.skip()` — indexed
///
/// For non-indexed iterators (`.filter()`, `.flat_map()`), use
/// [`par_collect_sexp()`] which collects via an intermediate `Vec<T>`.
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::rayon_bridge::{rayon::prelude::*, ParCollectR};
///
/// #[miniextendr]
/// fn parallel_sqrt(x: &[f64]) -> SEXP {
///     // Zero-copy: writes sqrt values directly into R memory
///     x.par_iter().map(|&v| v.sqrt()).collect_r()
/// }
/// ```
///
/// # Thread Safety
///
/// `.collect_r()` must be called on R's main thread, NOT from inside a Rayon
/// parallel context. The R vector allocation uses `with_r_thread()`, which
/// panics on any other thread.
#[cfg(feature = "rayon")]
pub trait ParCollectR: rayon::iter::IndexedParallelIterator + Sized {
    /// Collect this indexed parallel iterator directly into an R SEXP vector.
    ///
    /// Allocates the R vector on the main thread, then fills it in parallel
    /// using Rayon's `zip` (each output slot is paired with an iterator item).
    /// Zero intermediate allocation.
    ///
    /// # Panics
    ///
    /// If the iterator gives fewer items than its `len()` said.
    fn collect_r(self) -> SEXP
    where
        Self::Item: RNativeType + Send + Sync,
    {
        super::parallel::ensure_pool();
        let len = self.len();
        let r_len =
            crate::R_xlen_t::try_from(len).expect("collect_r: length exceeds R_xlen_t maximum");

        // Allocate and protect on the R main thread; the vector stays
        // protected until the fill is done.
        let sexp = with_r_thread(move || unsafe {
            crate::OwnedProtect::new(crate::sys::Rf_allocVector_unchecked(
                Self::Item::SEXP_TYPE,
                r_len,
            ))
        });
        // The payload is uninitialized: write-only slots, each paired with one
        // item (zero intermediate allocation).
        let slots = unsafe {
            std::slice::from_raw_parts_mut(
                Self::Item::dataptr_mut(sexp.get()).cast::<std::mem::MaybeUninit<Self::Item>>(),
                len,
            )
        };
        // `len()` belongs to a safe trait and may be wrong. Each slot is in at
        // most one pair, so `len` pairs means every slot has a value.
        let written = slots
            .par_iter_mut()
            .zip(self)
            .map(|(slot, item)| {
                slot.write(item);
            })
            .count();
        assert_eq!(
            written, len,
            "collect_r: the iterator gave {written} items but its len() was {len}"
        );

        sexp.get()
    }
}

// Blanket implementation: every IndexedParallelIterator gets .collect_r()
#[cfg(feature = "rayon")]
impl<T: rayon::iter::IndexedParallelIterator> ParCollectR for T {}

/// `FromParallelIterator` implementation for `SEXP`.
///
/// Enables standard `.collect()` syntax when the return type is `SEXP`:
///
/// ```ignore
/// #[miniextendr]
/// fn parallel_sqrt(x: &[f64]) -> SEXP {
///     x.par_iter().map(|&v| v.sqrt()).collect()
/// }
/// ```
///
/// The return type `SEXP` drives type inference so `.collect()` works without
/// a turbofish. Call it on R's main thread, not inside a Rayon closure.
///
/// # Performance
///
/// This collects to an intermediate `Vec<T>` then converts to R. For zero-copy
/// performance on indexed iterators, use [`.collect_r()`][ParCollectR::collect_r]
/// instead.
#[cfg(feature = "rayon")]
impl<T> rayon::iter::FromParallelIterator<T> for SEXP
where
    T: Send + crate::IntoR + 'static,
    Vec<T>: crate::IntoR,
{
    fn from_par_iter<I>(pi: I) -> Self
    where
        I: rayon::iter::IntoParallelIterator<Item = T>,
    {
        super::parallel::ensure_pool();
        let vec: Vec<T> = pi.into_par_iter().collect();
        with_r_thread(|| vec.into_sexp())
    }
}

/// Collect a non-indexed parallel iterator into an R vector (SEXP).
///
/// For iterators that lose their index (`.filter()`, `.flat_map()`, `.par_bridge()`),
/// this function collects to an intermediate `Vec<T>` then converts to R.
///
/// For indexed iterators (the common case), prefer [`ParCollectR::collect_r()`]
/// which writes directly into R memory with zero intermediate allocation.
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::rayon_bridge;
///
/// // filter() loses index — must use par_collect_sexp
/// let sexp = rayon_bridge::par_collect_sexp(
///     data.par_iter().filter(|&&x| x > 0.0).copied()
/// );
/// ```
#[cfg(feature = "rayon")]
pub fn par_collect_sexp<T, I>(iter: I) -> SEXP
where
    T: Send + IntoR + 'static,
    Vec<T>: IntoR,
    I: rayon::iter::IntoParallelIterator<Item = T>,
{
    super::parallel::ensure_pool();
    let vec: Vec<T> = iter.into_par_iter().collect();
    with_r_thread(|| vec.into_sexp())
}

// endregion

#[cfg(all(test, feature = "rayon"))]
mod tests;
