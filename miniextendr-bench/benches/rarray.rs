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

/// What a matrix argument costs before anything reads it.
#[divan::bench(sample_size = 1000)]
fn rmatrix_admit(bencher: divan::Bencher) {
    let sexp = fixtures().real_matrix(0);
    bencher.bench_local(|| RMatrix::<f64>::try_from_sexp(divan::black_box(sexp)).unwrap());
}

/// A second handle on an argument that is already rooted.
#[divan::bench(sample_size = 1000)]
fn rmatrix_clone(bencher: divan::Bencher) {
    let mat = RMatrix::<f64>::try_from_sexp(fixtures().real_matrix(0)).unwrap();
    bencher.bench_local(|| divan::black_box(&mat).clone());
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
