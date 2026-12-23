# R-backed collections and native output

On Rust 1.100 and later, `RAllocator::scope` lends a bounded R allocation to
standard Rust collections. `RVector::from_push` fills an ordinary R vector
using `Vec` methods. Neither replaces your program's global allocator.

## Choose storage by what you have

- Already have a Rust `Vec`? Use `Altrep(values)` to keep the allocation or
  ordinary `IntoR` to copy. See [return policies](TYPE_CONVERSIONS.md).
- Know the output length and can compute a value by index? Use
  `RVector::from_fn`. This also works before Rust 1.100.
- Know the output length but have a push-based algorithm? Use
  `RVector::from_push`. It writes into the final R slots.
- Need temporary `Vec` or `Box` storage charged to R during a computation?
  Use `RAllocator::scope` if you can bound the number of bytes, including
  alignment padding. For unbounded workloads use standard Rust collections.

## Push into final storage

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RVector, SexpError};

fn differences(input: &[f64]) -> Result<RVector<f64>, SexpError> {
    RVector::from_push(input.len().saturating_sub(1), |out| {
        for pair in input.windows(2) {
            out.push(pair[1] - pair[0]);
        }
    })
}
```

The writer starts with length zero and capacity equal to the requested
length. It runs once, even for zero length. Pushing exactly that many values
requires no extra payload allocation or final copy. The result is rooted
before the writer starts and published only after the length check. It uses
ordinary R storage, not ALTREP. The element must be a native R slot type,
such as `f64`, `i32`, `RLogical`, `Rcomplex` or `u8`.

A short or long result returns `SexpError::Length`. If the writer outgrows
its initial capacity, `Vec` can temporarily use system memory. A writer that
then truncates to the requested length copies the initialized values back.
This prevents an ordinary off-by-one push from exhausting a fixed allocator.

## Scoped scratch space

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RAllocator, SexpError};

fn example() -> Result<i32, SexpError> {
    RAllocator::scope(1024, |a| {
        let mut v = Vec::new_in(a);
        v.extend(1..=64);
        let offset = Box::new_in(3, a);
        v.iter().sum::<i32>() + *offset
    })
}
```

One private raw R vector backs the workspace. Space is allocated in order.
The last block can grow in place; growing an earlier block needs room for
the replacement while the original still exists. Freeing the last block
rewinds the cursor to its start. Gaps and alignment padding may remain
until the scope ends. Zero-sized allocations consume no space.

**A workspace has a hard byte limit.** If the input can exceed it, use
`try_reserve` or `try_reserve_exact` before writing. Failed growth leaves
the original collection intact. Infallible operations such as `push` at
capacity and `Box::new_in` can abort the process on allocation failure.
R can collect the backing vector after the scope, not after each drop.
Rust runs the element destructors as usual. The workspace is not an R root
for pointers stored in its bytes: use rooted handles for R objects.

The scope runs on R's main thread. The allocator and its collections cannot
escape the closure or move to a worker. You can return independent values,
including a rooted `RVector` made with `from_push`. R sees the size of the
backing vector, not each allocation made within it or allocations inside
elements (for example a `String`'s own buffer).

## Why not the global allocator?

The older `RAllocator: GlobalAlloc` interface is available on earlier
compilers for explicit low-level calls. It uses a separate preserved raw
vector per block, with alignment padding and a header containing its SEXP.
Do not install it as `#[global_allocator]`: allocations can happen before
R starts, after shutdown, or on other threads. A thread-check panic or R
allocation error must not unwind through an allocator method. An outer
`R_UnwindProtect` cannot make intermediate Rust frames safe.

The scoped allocator instead allocates and roots its R storage **before**
handing out an allocator. Allocation, growth and deallocation never call R.
No R-internal allocator hooks, additional finalizers or external byte counters
are required. See [GC protection](GC_PROTECT.md).
