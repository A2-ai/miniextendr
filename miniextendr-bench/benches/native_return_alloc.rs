//! Extra Rust allocations when handing an already-built Vec to R. Input
//! allocation, R heap and stack space aren't part of the allocation count.
//! `just bench --bench native_return_alloc -- --sample-count 7 --sample-size 1`
use miniextendr_api::{IntoR, SexpExt};

#[global_allocator]
static ALLOC: divan::AllocProfiler = divan::AllocProfiler::system();

fn main() {
    miniextendr_bench::init();
    // Register the class outside the measured operation.
    assert!(vec![1.0_f64].__mx_return(1).unwrap().is_altrep());
    divan::main();
}

const SIZES: &[usize] = &[16_383, 16_384, 1_000_000];

#[divan::bench(args = SIZES)]
fn eager(bencher: divan::Bencher, n: usize) {
    bencher
        .with_inputs(|| vec![1.0_f64; n])
        .bench_local_values(IntoR::into_sexp);
}

#[divan::bench(args = SIZES)]
fn by_size(bencher: divan::Bencher, n: usize) {
    bencher
        .with_inputs(|| vec![1.0_f64; n])
        .bench_local_values(|x| x.__mx_return(131_072).unwrap());
}

/// Generate the payload inside the measured operation, unlike the handoff above.
#[rustversion::since(1.100)]
#[divan::bench(args = SIZES)]
fn generate_push(n: usize) {
    let result = miniextendr_api::RVector::<f64>::from_push(n, |v| {
        for i in 0..n {
            v.push(f64::from(u32::try_from(i).unwrap()));
        }
    })
    .unwrap();
    divan::black_box(result);
}

#[divan::bench(args = SIZES)]
fn generate_fn(n: usize) {
    divan::black_box(
        (0..n)
            .map(|i| f64::from(u32::try_from(i).unwrap()))
            .collect::<miniextendr_api::RVector<f64>>(),
    );
}

#[divan::bench(args = SIZES)]
fn generate_eager(n: usize) {
    let mut v = Vec::with_capacity(n);
    for i in 0..n {
        v.push(f64::from(u32::try_from(i).unwrap()));
    }
    divan::black_box(v.into_sexp());
}

#[divan::bench(args = SIZES)]
fn generate_collect(n: usize) {
    let x = (0..n)
        .map(|i| f64::from(u32::try_from(i).unwrap()))
        .collect::<miniextendr_api::RVector<_>>();
    divan::black_box(x);
}

/// Same upper bound (one million) but very different output sizes.
#[divan::bench(args = [2_usize, 1000])]
fn generate_filtered(stride: usize) {
    let x = (0..1_000_000_usize)
        .filter(|i| i % stride == 0)
        .map(|i| f64::from(u32::try_from(i).unwrap()))
        .collect::<miniextendr_api::RVector<_>>();
    divan::black_box(x);
}

#[divan::bench(args = SIZES)]
fn collect_nullable(n: usize) {
    let values = (0..n).map(|i| (i % 10 != 0).then(|| f64::from(u32::try_from(i).unwrap())));
    divan::black_box(values.collect::<miniextendr_api::RVector<_>>());
}

#[divan::bench(args = SIZES)]
fn generate_nullable_eager(n: usize) {
    let values = (0..n).map(|i| (i % 10 != 0).then(|| f64::from(u32::try_from(i).unwrap())));
    divan::black_box(values.collect::<Vec<_>>().into_sexp());
}
