//! Advanced ALTREP benchmarks: guard modes, materialization, string/complex,
//! and zero-allocation (constant-value) ALTREP.
//!
//! Extends the basic altrep.rs with deeper coverage of ALTREP performance
//! characteristics. Guard mode benchmarks use constant-value ALTREP to isolate
//! guard overhead from data-access patterns.

use miniextendr_api::IntoR;
use miniextendr_api::altrep_data::{
    AltComplexData, AltIntegerData, AltRealData, AltStringData, AltrepDataptr, AltrepLen,
};
use miniextendr_api::sys;
use miniextendr_api::{R_xlen_t, Rcomplex, SexpExt};
use miniextendr_bench::raw_ffi;

const SIZE_INDICES: &[usize] = &[0, 2, 4];

// region: Guard mode types: constant-value integer ALTREP with different guard modes. (Using constant elt isolates guard overhead from data access cost.)

#[derive(miniextendr_api::AltrepInteger)]
#[altrep(len = "len", elt = "value", class = "BenchGuardDefault")]
pub struct GuardDefaultData {
    value: i32,
    len: usize,
}

#[derive(miniextendr_api::AltrepInteger)]
#[altrep(len = "len", elt = "value", r#unsafe, class = "BenchGuardUnsafe")]
pub struct GuardUnsafeData {
    value: i32,
    len: usize,
}

#[derive(miniextendr_api::AltrepInteger)]
#[altrep(len = "len", elt = "value", r_unwind, class = "BenchGuardRUnwind")]
pub struct GuardRUnwindData {
    value: i32,
    len: usize,
}
// endregion

// region: Zero-allocation real ALTREP (constant value, no backing Vec).

#[derive(miniextendr_api::AltrepReal)]
#[altrep(len = "len", elt = "value", class = "BenchConstantReal")]
pub struct ConstantRealData {
    value: f64,
    len: usize,
}
// endregion

// region: Vec-backed ALTREP types (named-field struct pattern, default guard).

#[derive(miniextendr_api::AltrepInteger)]
#[altrep(class = "BenchIntVec", manual, dataptr)]
pub struct BenchIntVec {
    data: Vec<i32>,
}

impl AltrepLen for BenchIntVec {
    fn altrep_len(&self) -> usize {
        self.data.len()
    }
}

impl AltIntegerData for BenchIntVec {
    fn elt(&self, i: usize) -> i32 {
        self.data[i]
    }

    fn as_slice(&self) -> Option<&[i32]> {
        Some(&self.data)
    }
}

impl AltrepDataptr<i32> for BenchIntVec {
    fn dataptr(&mut self, _writable: bool) -> Option<*mut i32> {
        Some(self.data.as_mut_ptr())
    }

    fn dataptr_or_null(&self) -> Option<*const i32> {
        Some(self.data.as_ptr())
    }
}

#[derive(miniextendr_api::AltrepReal)]
#[altrep(class = "BenchRealVec", manual, dataptr)]
pub struct BenchRealVec {
    data: Vec<f64>,
}

impl AltrepLen for BenchRealVec {
    fn altrep_len(&self) -> usize {
        self.data.len()
    }
}

impl AltRealData for BenchRealVec {
    fn elt(&self, i: usize) -> f64 {
        self.data[i]
    }

    fn as_slice(&self) -> Option<&[f64]> {
        Some(&self.data)
    }
}

impl AltrepDataptr<f64> for BenchRealVec {
    fn dataptr(&mut self, _writable: bool) -> Option<*mut f64> {
        Some(self.data.as_mut_ptr())
    }

    fn dataptr_or_null(&self) -> Option<*const f64> {
        Some(self.data.as_ptr())
    }
}

#[derive(miniextendr_api::AltrepString)]
#[altrep(class = "BenchString", manual)]
pub struct BenchString {
    data: Vec<Option<String>>,
}

impl AltrepLen for BenchString {
    fn altrep_len(&self) -> usize {
        self.data.len()
    }
}

impl AltStringData for BenchString {
    fn elt(&self, i: usize) -> Option<&str> {
        self.data[i].as_deref()
    }
}

#[derive(miniextendr_api::AltrepComplex)]
#[altrep(class = "BenchComplex", manual, dataptr)]
pub struct BenchComplex {
    data: Vec<Rcomplex>,
}

impl AltrepLen for BenchComplex {
    fn altrep_len(&self) -> usize {
        self.data.len()
    }
}

impl AltComplexData for BenchComplex {
    fn elt(&self, i: usize) -> Rcomplex {
        self.data[i]
    }

    fn as_slice(&self) -> Option<&[Rcomplex]> {
        Some(&self.data)
    }
}

impl AltrepDataptr<Rcomplex> for BenchComplex {
    fn dataptr(&mut self, _writable: bool) -> Option<*mut Rcomplex> {
        Some(self.data.as_mut_ptr())
    }

    fn dataptr_or_null(&self) -> Option<*const Rcomplex> {
        Some(self.data.as_ptr())
    }
}

fn main() {
    miniextendr_bench::init();
    divan::main();
}
// endregion

// region: Group 1: Guard mode comparison (full scan to amortize creation cost)

mod guard_modes {
    use super::*;

    /// Default guard (catch_unwind) — full scan via INTEGER_ELT.
    #[divan::bench(args = SIZE_INDICES)]
    fn default_guard(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let data = GuardDefaultData { value: 42, len };
        let sexp = data.into_sexp();
        let mut sum = 0i64;
        for i in 0..len {
            sum += sexp.integer_elt(i as R_xlen_t) as i64;
        }
        divan::black_box(sum);
    }

    /// Unsafe guard (no protection, fastest path) — full scan via INTEGER_ELT.
    #[divan::bench(args = SIZE_INDICES)]
    fn unsafe_guard(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let data = GuardUnsafeData { value: 42, len };
        let sexp = data.into_sexp();
        let mut sum = 0i64;
        for i in 0..len {
            sum += sexp.integer_elt(i as R_xlen_t) as i64;
        }
        divan::black_box(sum);
    }

    /// R-unwind guard (with_r_unwind_protect, catches R longjmps) — full scan.
    #[divan::bench(args = SIZE_INDICES)]
    fn r_unwind_guard(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let data = GuardRUnwindData { value: 42, len };
        let sexp = data.into_sexp();
        let mut sum = 0i64;
        for i in 0..len {
            sum += sexp.integer_elt(i as R_xlen_t) as i64;
        }
        divan::black_box(sum);
    }

    /// Plain INTSXP full scan via INTEGER_ELT (baseline, no ALTREP dispatch).
    #[divan::bench(args = SIZE_INDICES)]
    fn plain_intsxp(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let sexp = miniextendr_bench::fixtures().int_vec(size_idx);
        let mut sum = 0i64;
        for i in 0..len {
            sum += sexp.integer_elt(i as R_xlen_t) as i64;
        }
        divan::black_box(sum);
    }
}
// endregion

// region: Group 2: Access patterns (Vec-backed integer ALTREP vs plain INTSXP)

mod materialization {
    use super::*;

    /// DATAPTR_RO on Vec-backed ALTREP (pointer extraction, no copy).
    #[divan::bench(args = SIZE_INDICES)]
    fn altrep_dataptr_ro(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let data: Vec<i32> = (0..len as i32).collect();
        let sexp = (BenchIntVec { data }).into_sexp();
        unsafe {
            divan::black_box(sys::DATAPTR_RO(sexp));
        }
    }

    /// Full scan via elt (no materialization, per-element dispatch).
    #[divan::bench(args = SIZE_INDICES)]
    fn altrep_full_scan_elt(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let data: Vec<i32> = (0..len as i32).collect();
        let sexp = (BenchIntVec { data }).into_sexp();
        let mut sum: i64 = 0;
        for i in 0..len {
            sum += sexp.integer_elt(i as R_xlen_t) as i64;
        }
        divan::black_box(sum);
    }

    /// Full scan via DATAPTR (pointer extraction + pointer scan).
    #[divan::bench(args = SIZE_INDICES)]
    fn altrep_full_scan_dataptr(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let data: Vec<i32> = (0..len as i32).collect();
        let sexp = (BenchIntVec { data }).into_sexp();
        unsafe {
            let ptr = sys::DATAPTR_RO(sexp).cast::<i32>();
            let mut sum: i64 = 0;
            for i in 0..len {
                sum += *ptr.add(i) as i64;
            }
            divan::black_box(sum);
        }
    }

    /// Plain INTSXP full scan via pointer (baseline).
    #[divan::bench(args = SIZE_INDICES)]
    fn plain_full_scan(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let sexp = miniextendr_bench::fixtures().int_vec(size_idx);
        unsafe {
            let ptr = raw_ffi::INTEGER(sexp);
            let mut sum: i64 = 0;
            for i in 0..len {
                sum += *ptr.add(i) as i64;
            }
            divan::black_box(sum);
        }
    }

    /// Plain INTSXP DATAPTR_RO (direct data pointer, no dispatch).
    #[divan::bench(args = SIZE_INDICES)]
    fn plain_dataptr_ro(size_idx: usize) {
        let sexp = miniextendr_bench::fixtures().int_vec(size_idx);
        unsafe {
            divan::black_box(sys::DATAPTR_RO(sexp));
        }
    }
}
// endregion

// region: Group 3: String ALTREP

mod string_altrep {
    use super::*;

    /// String ALTREP creation (wraps Vec<Option<String>> in ExternalPtr).
    #[divan::bench(args = SIZE_INDICES)]
    fn create(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let data: Vec<Option<String>> = (0..len).map(|i| Some(format!("str_{i}"))).collect();
        divan::black_box((BenchString { data }).into_sexp());
    }

    /// String ALTREP elt access (returns CHARSXP, converts from Rust String).
    #[divan::bench(args = SIZE_INDICES)]
    fn elt(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let data: Vec<Option<String>> = (0..len).map(|i| Some(format!("str_{i}"))).collect();
        let sexp = (BenchString { data }).into_sexp();
        unsafe {
            divan::black_box(raw_ffi::STRING_ELT(sexp, 0));
        }
    }

    /// String ALTREP elt access with 10% NA density.
    #[divan::bench(args = SIZE_INDICES)]
    fn elt_with_na(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let data: Vec<Option<String>> = (0..len)
            .map(|i| {
                if i % 10 == 0 {
                    None
                } else {
                    Some(format!("str_{i}"))
                }
            })
            .collect();
        let sexp = (BenchString { data }).into_sexp();
        unsafe {
            divan::black_box(raw_ffi::STRING_ELT(sexp, (len - 1) as isize));
        }
    }

    /// Scan the same number of slots cold and cached. Constructing the Rust
    /// strings and priming the cache are outside the timed section (#2864).
    #[divan::bench(args = [false, true], sample_size = 1)]
    fn scan(bencher: divan::Bencher, cached: bool) {
        const N: isize = 4096;
        bencher
            .with_inputs(|| unsafe {
                let data = (0..N).map(|i| Some(format!("name-{i:09}"))).collect();
                let x = miniextendr_api::OwnedProtect::new(BenchString { data }.into_sexp());
                if cached {
                    for i in 0..N {
                        raw_ffi::STRING_ELT(x.get(), i);
                    }
                }
                x
            })
            .bench_local_refs(|x| {
                for i in 0..N {
                    divan::black_box(unsafe { raw_ffi::STRING_ELT(x.get(), i) });
                }
            });
    }

    /// Full pointer requests with a cold, partially read or published cache.
    /// Construction and priming are not part of the measurement.
    #[divan::bench(args = [0, 50, 100], sample_size = 1)]
    fn force_materialize(bencher: divan::Bencher, percent: usize) {
        bencher
            .with_inputs(|| unsafe {
                let data = (0..4096).map(|i| Some(format!("name-{i:09}"))).collect();
                let x = miniextendr_api::OwnedProtect::new(BenchString { data }.into_sexp());
                if percent == 100 {
                    sys::DATAPTR_RO(x.get());
                } else if percent == 50 {
                    for i in (0..4096).step_by(2) {
                        raw_ffi::STRING_ELT(x.get(), i);
                    }
                }
                x
            })
            .bench_local_refs(|x| {
                divan::black_box(unsafe { sys::DATAPTR_RO(x.get()) });
            });
    }

    /// Plain STRSXP elt access (baseline).
    #[divan::bench(args = SIZE_INDICES)]
    fn plain_strsxp_elt(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let strings: Vec<String> = (0..len).map(|i| format!("str_{i}")).collect();
        let sexp = strings.into_sexp();
        unsafe {
            divan::black_box(raw_ffi::STRING_ELT(sexp, 0));
        }
    }
}
// endregion

// region: Group 4: Complex ALTREP

mod complex_altrep {
    use super::*;

    /// Complex ALTREP elt access (unit circle values).
    #[divan::bench(args = SIZE_INDICES)]
    fn elt(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let data: Vec<Rcomplex> = (0..len)
            .map(|i| {
                let theta = 2.0 * std::f64::consts::PI * (i as f64) / (len as f64);
                Rcomplex {
                    r: theta.cos(),
                    i: theta.sin(),
                }
            })
            .collect();
        let sexp = (BenchComplex { data }).into_sexp();
        divan::black_box(sexp.complex_elt(0));
    }

    /// Complex ALTREP DATAPTR_RO (pointer extraction, no copy).
    #[divan::bench(args = SIZE_INDICES)]
    fn dataptr(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let data: Vec<Rcomplex> = (0..len)
            .map(|i| Rcomplex {
                r: i as f64,
                i: 0.0,
            })
            .collect();
        let sexp = (BenchComplex { data }).into_sexp();
        unsafe {
            divan::black_box(sys::DATAPTR_RO(sexp));
        }
    }

    /// Complex ALTREP full scan via COMPLEX_ELT (per-element dispatch).
    #[divan::bench(args = SIZE_INDICES)]
    fn full_scan_elt(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let data: Vec<Rcomplex> = (0..len)
            .map(|i| Rcomplex {
                r: i as f64,
                i: 0.0,
            })
            .collect();
        let sexp = (BenchComplex { data }).into_sexp();
        let mut sum_r = 0.0f64;
        for i in 0..len {
            sum_r += sexp.complex_elt(i as R_xlen_t).r;
        }
        divan::black_box(sum_r);
    }
}
// endregion

// region: Group 5: Zero-allocation ALTREP (constant value, no backing Vec)

mod zero_alloc {
    use super::*;

    /// Constant-value ALTREP creation (no Vec, just 2 fields).
    #[divan::bench(args = SIZE_INDICES)]
    fn create_constant(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let data = ConstantRealData { value: 1.0, len };
        divan::black_box(data.into_sexp());
    }

    /// Vec-backed real ALTREP creation (allocates Vec<f64>).
    #[divan::bench(args = SIZE_INDICES)]
    fn create_vec_backed(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let data: Vec<f64> = (0..len).map(|i| i as f64).collect();
        divan::black_box((BenchRealVec { data }).into_sexp());
    }

    /// Plain REALSXP creation (baseline).
    #[divan::bench(args = SIZE_INDICES)]
    fn create_plain(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let data: Vec<f64> = (0..len).map(|i| i as f64).collect();
        divan::black_box(data.into_sexp());
    }

    /// Constant ALTREP elt access.
    #[divan::bench(args = SIZE_INDICES)]
    fn constant_elt(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let data = ConstantRealData { value: 1.0, len };
        let sexp = data.into_sexp();
        divan::black_box(sexp.real_elt(0));
    }

    /// Vec-backed ALTREP elt access.
    #[divan::bench(args = SIZE_INDICES)]
    fn vec_backed_elt(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let data: Vec<f64> = (0..len).map(|i| i as f64).collect();
        let sexp = (BenchRealVec { data }).into_sexp();
        divan::black_box(sexp.real_elt(0));
    }

    /// Constant ALTREP full scan (no backing allocation, returns stored field).
    #[divan::bench(args = SIZE_INDICES)]
    fn constant_full_scan(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let data = ConstantRealData { value: 1.0, len };
        let sexp = data.into_sexp();
        let mut sum = 0.0f64;
        for i in 0..len {
            sum += sexp.real_elt(i as R_xlen_t);
        }
        divan::black_box(sum);
    }

    /// Vec-backed ALTREP full scan.
    #[divan::bench(args = SIZE_INDICES)]
    fn vec_backed_full_scan(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let data: Vec<f64> = (0..len).map(|i| i as f64).collect();
        let sexp = (BenchRealVec { data }).into_sexp();
        let mut sum = 0.0f64;
        for i in 0..len {
            sum += sexp.real_elt(i as R_xlen_t);
        }
        divan::black_box(sum);
    }

    /// Plain REALSXP full scan via pointer (baseline).
    #[divan::bench(args = SIZE_INDICES)]
    fn plain_full_scan(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let sexp = miniextendr_bench::fixtures().real_vec(size_idx);
        unsafe {
            let ptr = raw_ffi::REAL(sexp);
            let mut sum = 0.0f64;
            for i in 0..len {
                sum += *ptr.add(i);
            }
            divan::black_box(sum);
        }
    }
}
// endregion

// region: Group 6: ALTREP creation cost comparison

mod creation {
    use super::*;

    /// Vec-backed integer ALTREP creation (wraps Vec<i32> in ExternalPtr).
    #[divan::bench(args = SIZE_INDICES)]
    fn altrep_int(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let data: Vec<i32> = (0..len as i32).collect();
        divan::black_box((BenchIntVec { data }).into_sexp());
    }

    /// Plain INTSXP creation via into_sexp (baseline).
    #[divan::bench(args = SIZE_INDICES)]
    fn plain_int(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let data: Vec<i32> = (0..len as i32).collect();
        divan::black_box(data.into_sexp());
    }

    /// String ALTREP creation (wraps Vec<Option<String>> in ExternalPtr).
    #[divan::bench(args = SIZE_INDICES)]
    fn altrep_string(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let data: Vec<Option<String>> = (0..len).map(|i| Some(format!("s{i}"))).collect();
        divan::black_box((BenchString { data }).into_sexp());
    }

    /// Plain STRSXP creation via into_sexp (baseline).
    #[divan::bench(args = SIZE_INDICES)]
    fn plain_string(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let data: Vec<String> = (0..len).map(|i| format!("s{i}")).collect();
        divan::black_box(data.into_sexp());
    }

    /// Complex ALTREP creation (wraps Vec<Rcomplex> in ExternalPtr).
    #[divan::bench(args = SIZE_INDICES)]
    fn altrep_complex(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let data: Vec<Rcomplex> = (0..len)
            .map(|i| Rcomplex {
                r: i as f64,
                i: 0.0,
            })
            .collect();
        divan::black_box((BenchComplex { data }).into_sexp());
    }

    /// Zero-allocation constant ALTREP — cost should be O(1) regardless of len.
    #[divan::bench(args = SIZE_INDICES)]
    fn constant_real(size_idx: usize) {
        let len = miniextendr_bench::SIZES[size_idx];
        let data = ConstantRealData { value: 1.0, len };
        divan::black_box(data.into_sexp());
    }
}
// endregion
