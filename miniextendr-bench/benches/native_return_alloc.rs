//! Extra Rust allocations when handing an already-built Vec to R. Input
//! allocation, R heap and stack space aren't part of the allocation count.
//! `just bench --bench native_return_alloc -- --sample-count 7 --sample-size 1`
use miniextendr_api::{IntoR, SexpExt};

#[global_allocator]
static ALLOC: divan::AllocProfiler = divan::AllocProfiler::system();

fn main() {
    miniextendr_bench::init();
    // Register the class outside the measured operation.
    assert!(
        vec![1.0_f64]
            .__mx_return(1, Some(usize::MAX))
            .unwrap()
            .is_altrep()
    );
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
        .bench_local_values(|x| x.__mx_return(131_072, Some(usize::MAX)).unwrap());
}
