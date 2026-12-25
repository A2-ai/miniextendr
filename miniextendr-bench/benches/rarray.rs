//! Benchmarks for `miniextendr-api/src/rarray.rs`.
//!
//! Measures common access patterns on protected REAL matrices:
//! - whole-buffer iteration via `as_slice`
//! - element access via `get`
//! - column-wise access via `column`
//! - copying via `try_to_vec`

use miniextendr_api::{RMatrix, TryFromSexp};

fn main() {
    miniextendr_bench::init();
    divan::main();
}

#[inline(always)]
fn fixtures() -> miniextendr_bench::Fixtures {
    miniextendr_bench::fixtures()
}

#[divan::bench(args = [0usize, 1])]
fn rmatrix_sum_as_slice(size_idx: usize) {
    let sexp = fixtures().real_matrix(size_idx);
    let mat = RMatrix::<f64>::try_from_sexp(sexp).unwrap();
    let sum: f64 = unsafe { mat.as_slice() }.iter().copied().sum();
    divan::black_box(sum);
}

#[divan::bench(args = [0usize, 1])]
fn rmatrix_sum_get(size_idx: usize) {
    let sexp = fixtures().real_matrix(size_idx);
    let mat = RMatrix::<f64>::try_from_sexp(sexp).unwrap();
    {
        let nrow = mat.nrow();
        let ncol = mat.ncol();
        let mut sum = 0.0f64;
        for col in 0..ncol {
            for row in 0..nrow {
                sum += mat.get([row, col]).unwrap();
            }
        }
        divan::black_box(sum);
    }
}

#[divan::bench(args = [0usize, 1])]
fn rmatrix_sum_by_column_slices(size_idx: usize) {
    let sexp = fixtures().real_matrix(size_idx);
    let mat = RMatrix::<f64>::try_from_sexp(sexp).unwrap();
    {
        let ncol = mat.ncol();
        let mut sum = 0.0f64;
        for col in 0..ncol {
            mat.column(col)
                .unwrap()
                .try_for_each_region(|block| {
                    sum += block.iter().sum::<f64>();
                    Ok(())
                })
                .unwrap();
        }
        divan::black_box(sum);
    }
}

#[divan::bench(args = [0usize, 1])]
fn rmatrix_to_vec(size_idx: usize) {
    let sexp = fixtures().real_matrix(size_idx);
    let mat = RMatrix::<f64>::try_from_sexp(sexp).unwrap();
    let vec = mat.values().try_to_vec().unwrap();
    divan::black_box(vec.len());
}

/// Read one element through a chain of lazy steps.
#[divan::bench(args = [1usize, 10], sample_size = 1000)]
fn lazy_steps_get(bencher: divan::Bencher, steps: usize) {
    let mut v = miniextendr_api::RVector::from_fn(1000, |_| 1.0_f64).unwrap();
    for _ in 0..steps {
        v = v.map(|x| x + 1.0);
    }
    bencher.bench_local(|| divan::black_box(&v).get(500).unwrap());
}
