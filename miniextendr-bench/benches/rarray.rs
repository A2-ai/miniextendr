//! Benchmarks for `miniextendr-api/src/rarray.rs`.
//!
//! Measures common access patterns on protected REAL matrices:
//! - whole-buffer iteration via `as_slice`
//! - element access via `get`
//! - column-wise access via `column`
//! - copying via `Vec::try_from`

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
    let vec = Vec::try_from(mat.values()).unwrap();
    divan::black_box(vec.len());
}

/// A Rust-owned ALTREP vector that is not a lazy map.
fn owned_altrep(n: usize) -> miniextendr_api::RVector<f64> {
    use miniextendr_api::IntoR;
    let sexp = miniextendr_api::Altrep(vec![1.0_f64; n]).into_sexp();
    miniextendr_api::RVector::try_from_sexp(sexp).unwrap()
}

/// Run `f` inside a wrapper's guard, like a function called from R. Outside
/// one, every guarded read sets up R's `tryCatch`, which takes 10 times longer.
fn in_wrapper(f: impl FnOnce()) {
    miniextendr_api::unwind_protect::with_r_unwind_protect(
        || {
            f();
            miniextendr_api::SEXP::nil()
        },
        None,
    );
}

/// Edit every element of an ALTREP vector.
#[divan::bench(args = [1usize, 1000], sample_size = 20)]
fn altrep_edit(bencher: divan::Bencher, n: usize) {
    in_wrapper(|| {
        let v = owned_altrep(n);
        bencher.bench_local(|| {
            let mut v = v.clone();
            v.try_update(|x| Ok(x + 1.0)).unwrap();
            v
        });
    });
}

/// Decode an ALTREP vector into optional values.
#[divan::bench(args = [1usize, 100_000], sample_size = 20)]
fn altrep_decode(bencher: divan::Bencher, n: usize) {
    in_wrapper(|| {
        let v = owned_altrep(n);
        let v = miniextendr_api::RVector::<Option<f64>>::try_from_sexp(v.as_sexp()).unwrap();
        bencher.bench_local(|| Vec::try_from(divan::black_box(&v)).unwrap());
    });
}

/// Read one element through a chain of lazy steps.
#[divan::bench(args = [1usize, 10], sample_size = 1000)]
fn lazy_steps_get(bencher: divan::Bencher, steps: usize) {
    let mut v = (0..1000)
        .map(|_| 1.0_f64)
        .collect::<miniextendr_api::RVector<_>>();
    for _ in 0..steps {
        v = v.map(|x| x + 1.0);
    }
    bencher.bench_local(|| divan::black_box(&v).get(500).unwrap());
}

/// Decode whole blocks through an existing chain. Zero steps measures the fold alone.
#[divan::bench(args = [0usize, 1, 4])]
fn lazy_steps_fold(bencher: divan::Bencher, steps: usize) {
    in_wrapper(|| {
        let mut v = (0..262_144)
            .map(|_| 1.0_f64)
            .collect::<miniextendr_api::RVector<_>>();
        for _ in 0..steps {
            v = v.map(|x| x + 1.0);
        }
        bencher.bench_local(|| {
            divan::black_box(&v)
                .try_fold(0.0, |sum, x| Ok(sum + x))
                .unwrap()
        });
    });
}

// Same values, predicate and positive subtotal. The positive half is either
// contiguous or interleaved with negatives. Construct the lazy chain once.
fn signed_chain(alternating: bool) -> miniextendr_api::RVector<f64> {
    let x = (0..131_072)
        .map(|i| {
            let rank = if alternating { i / 2 } else { i % 65_536 };
            let positive = if alternating { i % 2 == 0 } else { i < 65_536 };
            f64::from(if positive { rank + 1 } else { -rank - 1 })
        })
        .collect::<miniextendr_api::RVector<_>>();
    x.map(|v| v + 1.0)
        .map(|v| v * 2.0)
        .map(|v| v / 2.0)
        .map(|v| v - 1.0)
}

#[divan::bench(args = [false, true], sample_size = 1)]
fn positive_sum_filtered(bencher: divan::Bencher, alternating: bool) {
    in_wrapper(|| {
        let x = signed_chain(alternating);
        bencher.bench_local(|| {
            divan::black_box(&x)
                .filter(|v| *v > 0.0)
                .unwrap()
                .try_fold(0.0, |sum, v| Ok(sum + v))
                .unwrap()
        });
    });
}

#[divan::bench(args = [false, true], sample_size = 1)]
fn positive_sum_direct(bencher: divan::Bencher, alternating: bool) {
    in_wrapper(|| {
        let x = signed_chain(alternating);
        bencher.bench_local(|| {
            divan::black_box(&x)
                .try_fold(0.0, |sum, v| Ok(if v > 0.0 { sum + v } else { sum }))
                .unwrap()
        });
    });
}

// Compare the same dot product, including creation of the temporary lazy map
// but not input construction. Keep the two columns distinct.
fn dot_inputs(n: usize) -> (miniextendr_api::RVector<f64>, miniextendr_api::RVector<f64>) {
    ((0..n).map(|_| 2.0).collect(), (0..n).map(|_| 3.0).collect())
}

#[divan::bench(args = [16usize, 16_384, 1_048_576])]
fn dot_zip_iter(bencher: divan::Bencher, n: usize) {
    in_wrapper(|| {
        let (x, y) = dot_inputs(n);
        bencher.bench_local(|| {
            x.iter()
                .zip(&y)
                .try_fold(0.0, |s, (a, b)| {
                    Ok::<_, miniextendr_api::SexpError>(s + a? * b?)
                })
                .unwrap()
        });
    });
}

#[divan::bench(args = [16usize, 16_384, 1_048_576])]
fn dot_zip_map(bencher: divan::Bencher, n: usize) {
    in_wrapper(|| {
        let (x, y) = dot_inputs(n);
        bencher.bench_local(|| {
            x.zip_map(&y, |a, b| a * b)
                .unwrap()
                .try_fold(0.0, |s, product| Ok(s + product))
                .unwrap()
        });
    });
}

#[divan::bench(args = [16usize, 16_384, 1_048_576])]
fn dot_zip_fold(bencher: divan::Bencher, n: usize) {
    in_wrapper(|| {
        let (x, y) = dot_inputs(n);
        bencher.bench_local(|| x.try_zip_fold(&y, 0.0, |s, a, b| Ok(s + a * b)).unwrap());
    });
}
