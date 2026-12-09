//! Thread pool sizing, CRAN compliance, and cgroup-aware defaults for the
//! rayon bridge.
//!
//! # Precedence
//!
//! ```text
//! effective_threads() =
//!   MINIEXTENDR_NUM_THREADS env        (explicit user/admin override)
//!   else RAYON_NUM_THREADS env         (rayon convention, respected as-is)
//!   else RAYON_RS_NUM_CPUS env         (rayon's deprecated fallback, still honored)
//!   else if _R_CHECK_LIMIT_CORES_ is truthy → min(2, available_parallelism())
//!   else available_parallelism()       (cgroup-quota aware already, Rust >=1.61)
//! ```
//!
//! # Divergence from rayon-core
//!
//! The two `RAYON_*` vars are parsed *exactly* as `rayon-core` parses them
//! (`usize::from_str`, no whitespace trim) so "respected as-is" is literally
//! true — a value rayon would reject, we reject too. Two deliberate exceptions:
//!
//! - **Zero is treated as unset, not "use the default".** rayon-core reads
//!   `RAYON_NUM_THREADS=0` as an explicit request for its default (all cores)
//!   and short-circuits. We instead fall through to the `_R_CHECK_LIMIT_CORES_`
//!   cap and `available_parallelism()`, so a stray `0` can never bypass CRAN's
//!   core limit.
//! - **`MINIEXTENDR_NUM_THREADS` (our own var) is lenient:** surrounding
//!   whitespace is trimmed before parsing. The `RAYON_*` vars are not — they
//!   match rayon byte-for-byte.
//!
//! `ensure_pool` builds the global rayon pool exactly once, sized by
//! `effective_threads`. If a global pool already exists (built by user
//! code before any miniextendr call), it wins — `ensure_pool` does nothing.
//!
//! See `docs/RAYON.md` ("Controlling parallelism from R") for the full
//! design and a decision guide comparing this to R-level parallelism
//! (future/mirai).

use std::error::Error as _;
use std::sync::OnceLock;

static POOL_INIT: OnceLock<Result<(), rayon::ThreadPoolBuildError>> = OnceLock::new();

/// Resolve the thread count `ensure_pool` will use, per the precedence
/// table above.
pub fn effective_threads() -> usize {
    resolve(
        std::env::var("MINIEXTENDR_NUM_THREADS").ok().as_deref(),
        std::env::var("RAYON_NUM_THREADS").ok().as_deref(),
        std::env::var("RAYON_RS_NUM_CPUS").ok().as_deref(),
        std::env::var("_R_CHECK_LIMIT_CORES_").ok().as_deref(),
        std::thread::available_parallelism()
            .map(std::num::NonZeroUsize::get)
            .unwrap_or(1),
    )
}

/// Pure resolution logic, factored out of [`effective_threads`] so it's
/// testable without mutating real process environment variables (which
/// would race across parallel `#[test]` fns). See the module-level
/// "Divergence from rayon-core" note for the parse semantics.
fn resolve(
    mx_num_threads: Option<&str>,
    rayon_num_threads: Option<&str>,
    rayon_rs_num_cpus: Option<&str>,
    r_check_limit_cores: Option<&str>,
    available: usize,
) -> usize {
    // Our own override — lenient (surrounding whitespace trimmed).
    if let Some(n) = parse_positive(mx_num_threads) {
        return n;
    }
    // rayon's own convention: RAYON_NUM_THREADS, then the deprecated
    // RAYON_RS_NUM_CPUS fallback, parsed byte-for-byte as rayon-core does.
    if let Some(n) = parse_rayon(rayon_num_threads).or_else(|| parse_rayon(rayon_rs_num_cpus)) {
        return n;
    }
    if is_truthy(r_check_limit_cores) {
        available.min(2)
    } else {
        available
    }
}

/// Lenient positive-integer parse for our own `MINIEXTENDR_NUM_THREADS`:
/// trims surrounding whitespace, rejects zero and non-numeric input.
fn parse_positive(v: Option<&str>) -> Option<usize> {
    v.and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|&n| n > 0)
}

/// Parse a `RAYON_*` var exactly as `rayon-core` does (`usize::from_str`, no
/// trim), keeping only positive values. Zero and unparseable input yield
/// `None` so the resolver falls through — see the module "Divergence" note on
/// why we do *not* mirror rayon's "0 = use the default" short-circuit.
fn parse_rayon(v: Option<&str>) -> Option<usize> {
    v.and_then(|v| v.parse::<usize>().ok()).filter(|&n| n > 0)
}

/// `_R_CHECK_LIMIT_CORES_` truthiness. R sets it to `"TRUE"` under
/// `--as-cran`. Unset defaults to not-limited; otherwise
/// [`crate::env_flag::parse_bool`] decides, and any *unrecognized* value
/// (e.g. garbage) fails safe toward limiting — under a CRAN check we would
/// rather cap cores than not.
fn is_truthy(v: Option<&str>) -> bool {
    match v {
        None => false,
        Some(v) => crate::env_flag::parse_bool(v).unwrap_or(true),
    }
}

/// Build the global rayon pool, sized by [`effective_threads`], the first
/// time any rayon entry point runs. If a global pool already exists (user
/// code called `ThreadPoolBuilder::build_global()` first), leave it alone —
/// explicit user configuration always wins.
///
/// Idempotent and cheap — safe to call at the top of every rayon-backed
/// function.
///
/// # Panics
///
/// Panics with the underlying I/O error if miniextendr cannot start the workers.
pub fn ensure_pool() {
    let result = POOL_INIT.get_or_init(|| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(effective_threads())
            .build_global()
    });
    // With the default spawn handler a sourced error is the worker startup
    // error. An external global initialization also prevents a second build.
    if let Err(error) = result
        && error.source().is_some()
    {
        panic!("miniextendr: could not initialize the global rayon pool: {error}");
    }
}

/// Whether miniextendr has locked in the global pool configuration.
/// Rayon also locks it after an external initialization attempt. It does
/// not expose whether that external attempt started its workers.
pub fn pool_is_built() -> bool {
    POOL_INIT.get().is_some_and(|result| match result {
        Ok(()) => true,
        Err(error) => error.source().is_none(),
    })
}

/// Build the global rayon pool with exactly `n` threads, immediately.
///
/// Errors if a pool already exists: rayon's global pool cannot be resized
/// once created, so a post-hoc call would otherwise silently no-op. Building
/// eagerly is the only exact probe rayon exposes, and it detects pools built
/// outside miniextendr too (a user `ThreadPoolBuilder::build_global()`, or a
/// raw rayon call that lazily created the default pool) — a stashed-count
/// design can't, and would return `Ok` for a setting that never takes effect.
pub fn set_threads(n: usize) -> Result<(), String> {
    if n == 0 {
        return Err("miniextendr: thread count must be positive".to_string());
    }
    let mut started_here = false;
    let result = POOL_INIT.get_or_init(|| {
        started_here = true;
        rayon::ThreadPoolBuilder::new()
            .num_threads(n)
            .build_global()
    });
    match result {
        Ok(()) if started_here => Ok(()),
        Ok(()) => Err(
            "miniextendr: the rayon thread pool is already built and cannot be resized. \
            Restart R and set the thread count before the first parallel operation."
                .into(),
        ),
        Err(error) => Err(format!(
            "miniextendr: could not configure the global rayon pool: {error}"
        )),
    }
}

#[cfg(test)]
mod tests;
