//! Rust allocator traffic for constructing a filtered view. No input creation,
//! R heap, or stack storage is counted. Time uninstrumented calls separately.
//! `just bench --bench filter_alloc -- --sample-count 7 --sample-size 1`
use miniextendr_api::RVector;

#[global_allocator]
static ALLOC: divan::AllocProfiler = divan::AllocProfiler::system();

fn main() {
    miniextendr_bench::init();
    divan::main();
}

#[divan::bench(args = [1, 2, 10, 1000])]
fn every_nth(bencher: divan::Bencher, step: i32) {
    let input = RVector::from_fn(1_000_000, |i| i32::try_from(i).unwrap()).unwrap();
    let keep = |v: &i32| v % step == 0;
    // Register the ALTREP class outside the measured operation.
    let expected = 1 + 999_999 / usize::try_from(step).unwrap();
    assert_eq!(input.filter(keep).unwrap().len(), expected);
    bencher.bench_local(|| input.filter(keep).unwrap().len());
}
