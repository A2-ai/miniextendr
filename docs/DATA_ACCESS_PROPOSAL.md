# Proposal for type-directed access to R data

This draft proposes a breaking change to the miniextendr call boundary. Receiving an R object would preserve its representation. The function's Rust signature and the operations it performs would determine when mx reads elements, borrows storage, allocates a destination, or makes data available to workers.

## What the draft already implements

An export taking `RMatrix<f64>` can inspect shape, read a cell with `get_rc(row, col)`, or call `copy_column_to_r(col)` to return an ordinary, unnamed double vector independent of its parent. These are low-level Rust accessors on the existing unrooted matrix view. The caller keeps the matrix rooted on R’s main thread. The exported test functions use R’s one-based convention and convert to zero-based Rust indices. A plain scalar `i32` now asks an eligible R object for a single integer element and preserves the existing missing-value error. The generated entry already delegates these typed arguments to Rust conversion traits. This increment uses that extension point without adding a proc-macro attribute. A bare `SEXP` parameter still requests mx’s existing eager materialization. [Matrix API](RARRAY.md) · [Scalar conversions](TYPE_CONVERSIONS.md)

On the same 64-bit macOS host and R 4.6.1, two builds using the same generated R entry points produced the following results. The baseline is commit `c0563e5ec`. The profiler sums events above 16 KiB; the entry and the GC roots can still allocate smaller objects.

| Operation on a fresh compact double matrix | Baseline | Integrated draft |
|---|---:|---:|
| Dimensions of a 4,096 × 256 matrix | 8,388,656 B, expanded source | 0 B above threshold, source stayed compact |
| One column from that matrix | 8,421,472 B, expanded source | 32,816 B, source stayed compact |
| Dimensions of a 2 × 1,500,000,000 matrix under a 512 MiB R vector-heap cap | R vector memory limit error | Returned both dimensions, the length, the last cell and both end columns within the cap |

The ordinary 4,096-element column cost 32,816 B above threshold on both builds. In a separate lifetime check, an owner reachable through the source matrix finalized while the extracted values remained readable. Returning an independent column was already possible; selective copying adds the ability to do it without forcing the parent. Reproduce the cap, allocation profile and lifetime checks in the worktree R library with `Rscript tests/perf/selective-matrix.R`. [Regression script](../tests/perf/selective-matrix.R)

The follow-up matrix design gives the proposed Rust call sites, the initialization and ownership rules, runnable experiments on three R versions, and a suggested scope for each dedicated change. [Matrix design and experiments](MATRIX_ACCESS_DESIGN.md)

## The proposed API

Consider three exports. All names below describe the proposed API.

```rust
#[miniextendr]
fn first_flag(x: RVector<RLogical>) -> RResult<RLogical> {
    x.get(0)
}

#[miniextendr]
fn second_column(x: RMatrix<f64>) -> RResult<RVector<f64>> {
    x.column(1)?.try_copy_to_r()
}

#[miniextendr]
fn duplicate_column(x: Vec<f64>) -> RResult<RMatrix<f64>> {
    RMatrix::from_fn_parallel([x.len(), 2], |[row, _col]| x[row])
}
```

The first function reads one element, even when the logical vector has ALTREP storage. The second uses zero-based Rust indexing. It allocates a plain R vector of column values, fills it directly, and lets the matrix go when the call ends. The third explicitly asks for independent Rust data. Its workers read that data and fill the final R matrix. All three can use the existing `.Call` ABI.

| Author asks for | Contract |
|---|---|
| `RObject`, `RVector<T>`, `RMatrix<T>` | Admit the requested kind and shape, keep the object reachable, and leave its payload lazy. Ordinary and ALTREP values share one consumer type. An independently owned handle carries its root and can hide the call lifetime. |
| A single `i32` | Require one present integer, exclude factors, and read it with `INTEGER_ELT`. `TRUE` requires an explicit logical conversion such as `Coerced<i32, bool>`. A proposed `RInteger` preserves the NA slot. |
| `&[T]` | Require exact native representation and a stable contiguous borrow. Fail if satisfying that borrow would require expansion, coercion, or copying. The scope limits R reentry and aliases for the lifetime of the slice. |
| `Vec<f64>` | Allocate the Rust destination once for the known length. Dispatch ordinary doubles to a bulk copy. Widen integers in a separate loop, mapping integer NA to real NA. For a lazy source, fill the destination by regions on R's thread. |
| `row(i)`, `column(j)`, or selected frame fields | Return checked views over the requested data. Iteration, region visits, folds and explicit owned extraction operate on that selection. A view retains its parent as long as needed. |
| A fresh numeric result | Allocate the final R payload on the main thread. Give workers disjoint unpublished slots. A safe total constructor writes a value for every slot before returning the rooted result. |

Separate the integer-container decision from approval of this proposal. Today's `Vec<i32>` preserves the sentinel, `NonNa<Vec<i32>>` requests input validation, and `Vec<Option<i32>>` decodes missing slots into Rust values. A transparent `RInteger` can give the native-copy path a missing-aware element type. At the native decoder, `Vec<i32>` and `&[i32]` select integer storage, which can expose factor codes. A generated R guard can reject that same factor. Scalar admission now excludes factors at the native entry as well. Changing the meaning of plain `Vec<i32>` or the encoding of a returned `i32::MIN` deserves its own explicit decision. [Current conversions](TYPE_CONVERSIONS.md) · [Current coercion rules](COERCE.md)

## How the names communicate cost

The Rust API Guidelines use `as_` for cheap borrows, `to_` for conversions that may do work, and `into_` for consuming conversions whose cost varies. mx can be more specific where allocating or calling R changes the behavior a package author observes. Name the operation and document which errors it returns. [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/naming.html#c-conv) · [Blessed.rs crate directory](https://blessed.rs/crates)

| Storage and failure contract | Rust precedent | Consequence for mx |
|---|---|---|
| Reuse storage, always succeed for the admitted type | `TransparentWrapper::wrap_slice` reborrows a slice through a transparent newtype. `Box<[T]>::into_vec` transfers an owned allocation. [bytemuck](https://docs.rs/bytemuck/latest/bytemuck/trait.TransparentWrapper.html#method.wrap_slice) · [std](https://doc.rust-lang.org/std/primitive.slice.html#method.into_vec) | A prepared native slice can be reborrowed. A private matrix can transfer its root and storage with `freeze()`. Neither operation enters R. |
| Reuse storage, report a failed check | `bytemuck::try_cast_slice` checks layout. Its `checked` variant additionally checks destination bit patterns. [Layout checks](https://docs.rs/bytemuck/latest/bytemuck/fn.try_cast_slice.html) · [Value checks](https://docs.rs/bytemuck/latest/bytemuck/checked/fn.try_cast_slice.html) | A validated no-NA view over an already stable integer slice may have to scan every slot. A failure can identify the sentinel. Collecting all failing indices separately costs diagnostic storage. |
| Produce owned storage, return the value directly | `[T]::to_vec()` copies a slice. `bytemuck::zeroed_vec` unwraps its fallible allocation. [std](https://doc.rust-lang.org/std/primitive.slice.html#method.to_vec) · [bytemuck](https://docs.rs/bytemuck/latest/bytemuck/allocation/fn.zeroed_vec.html) | A Rust caller with a prepared `&[f64]` can use ordinary `.to_vec()`. An allocating API with no error return still depends on available memory. |
| Produce owned storage, report failure | `bytemuck::try_zeroed_vec` returns a layout or allocation failure. [bytemuck](https://docs.rs/bytemuck/latest/bytemuck/allocation/fn.try_zeroed_vec.html) | `RMatrixMut::try_copy_from(&x)` creates an independent matrix and `column.try_copy_to_r()` creates an independent vector. Both can encounter an R allocation error or an ALTREP provider condition. |

In bytemuck, a plain `cast_slice` can panic on unsuitable layout. Its `try_` form returns that error, and its `must_` form requires the compiler to prove the cast valid. In mx, reserve cast terminology for reinterpreting the same bits. A native `Vec<f64>` copy reads the same bits into a new buffer, and an integer-to-double coercion computes a new representation. [bytemuck cast conventions](https://docs.rs/bytemuck/latest/bytemuck/#failures)

`itertools::collect_vec()` identifies the output collection. Its `try_collect()` propagates the iterator's item error when collecting into a `Vec`. Recoverable allocation failure requires a separate guarantee, such as `Vec::try_reserve_exact` before filling a known-size destination. For mx, specify whether a method checks individual values, allocates a destination, or can dispatch an R provider. Even reading one ALTREP element can allocate inside that provider. [itertools collection](https://docs.rs/itertools/latest/itertools/trait.Itertools.html#method.collect_vec) · [itertools item errors](https://docs.rs/itertools/latest/itertools/trait.Itertools.html#method.try_collect) · [std reservation errors](https://doc.rust-lang.org/std/vec/struct.Vec.html#method.try_reserve_exact)

For example, an audited transparent `RInteger(i32)` that admits every bit pattern, including NA, could use `RInteger::wrap_slice(slots)` on an already admitted, scoped `&[i32]`. A present-integer newtype must establish its sentinel invariant first. Integer-to-double widening computes new numerical values and maps missingness. Logical-to-integer conversion still requires the explicit coercion marker. These distinctions apply after checking the R storage tag, root and borrow lifetime. [Transparent wrapper contract](https://docs.rs/bytemuck/latest/bytemuck/trait.TransparentWrapper.html#safety)

## Allocation and execution rules

**Acquire only what the operation needs.** Keep registration, R formals, dispatch, call attribution and unwind handling in the generated scaffolding. Select preparation through the Rust type for free functions, methods and type aliases. Make the native entry authoritative for numeric admission so direct registered calls get the same behavior. Retire a duplicated R guard after checking its condition fields, evaluation order and R dispatch semantics. A low-level SEXP input would receive the original object. Code relying on eager materialization would request contiguous access explicitly.

**Use bounded reads for lazy data.** A region visitor receives a slice valid for one invocation. For ordinary storage it can receive a proven native span. For a foreign ALTREP provider, mx can reuse initialized scratch on the main thread. Advance by the number actually returned, handle short reads, and report zero progress inside the declared length. Protect roots and Rust buffers across callbacks and release them on R errors. A fused filter and reduction can read just the selected columns and return a scalar without constructing a filtered vector. A scratch budget bounds mx's workspace; a provider controls allocations inside its own callbacks. [ALTREP region API](ALTREP_GET_REGION.md)

**Partition the output according to its layout.** A dense column is contiguous. A dense row is a strided view at offsets `row + col * nrow`. For column summaries, workers can own groups of columns. For all row totals, each worker can own a disjoint band of output rows and traverse contiguous runs of successive columns. That avoids per-row gathers, atomics and merging partial totals. Keep the serial traversal available for short or wide shapes. A parallel reduction must specify its addition order, NA/NaN policy and overflow behavior. [Current matrix API](RARRAY.md)

**Keep R operations on R's thread.** A GC root proves reachability. Before lending a native span, finish potentially reentrant argument preparation, establish stable backing, and check overlap across all arguments. Enforce the borrow across safe R entry points, including reentry through callbacks. Release the span before any operation that can invalidate it. Offer strict borrowed inputs only for paths where mx can enforce that contract. Workers can always use independent Rust buffers, and can use scoped spans once proven safe. For numeric output, `MaybeUninit<T>` stays inside the builder. All workers join before publication or cleanup, including on failure. List and string results install children on R's thread through GC-aware setters. [Threading](THREADS.md) · [GC protection](GC_PROTECT.md)

**Make ownership visible on return and edit.** Returning a whole untouched handle can reuse the original SEXP. Copying a selected column makes a small independent object that can outlive a large matrix cheaply. Returning a Rust-owned buffer as ALTREP transfers its owner and retains its capacity. For imported matrices, `RMatrixMut::try_copy_from(&x)?` allocates an independent payload. Its `as_mut()` lends the initialized cells. `freeze()` hands that same storage back as an `RMatrix<T>`. Returning the edited handle makes the new value visible to R while preserving other aliases. Same-shape numeric edits preserve applicable names, dimensions and dimnames. Rust kernels can use `&mut [T]` from an exclusive edit guard. At the R boundary, reject a value-style `fn edit(&mut [T]) -> ()` for atomic inputs because a detached result would be lost. Reference objects such as environments and external pointers keep their identity semantics.

## Earlier prototype measurements

On macOS arm64 with R 4.6.1, a compact 4,096 × 256 matrix represented 8 MiB of doubles. Each measurement used fresh input, verified the result and checked contiguous backing before and after. The installed mx 0.1.0 fixture includes its generated entry and function body. The region and row implementations were standalone C prototypes. The table sums R allocation events above a 16 KiB threshold.

| Requested result | Installed mx fixture | Alternative tested | Compact source after the alternative |
|---|---:|---:|---|
| Two dimensions | 8,388,656 B | 0 B using R's dimension attribute | Stayed compact |
| One ordinary R column | 8,421,472 B | 32,816 B using region reads | Stayed compact |
| One row sum | — | 0 B using strided element reads | Stayed compact |

On a million-row frame, the R expression `sum(frame$weight[frame$keep], na.rm = TRUE)` recorded 10,485,912 B above threshold. The fused prototype used 3 KiB of stack scratch and recorded zero R events above threshold for the same finite, exactly summable inputs. Both left the unused column compact. A separate Rust experiment over a 16 MiB matrix showed that gathering each row requested 16 MiB cumulatively. A column scan into preallocated row totals requested zero Rust heap bytes in the kernel. Four workers improved the tall case and slowed the shortest, widest case on that host. These observations motivate separate budgets for R allocations, Rust allocations, payload copies, peak workspace and retained owners. [R memory profiler](https://stat.ethz.ch/R-manual/R-devel/library/utils/html/Rprofmem.html)

## Advantages to verify beyond allocation counts

| Capability for the package author | Why the design can deliver it | Test that distinguishes it |
|---|---|---|
| Query data larger than the R vector-heap budget | A compact source can compute one cell or a selected column. The output can fit even when the source's full payload cannot. Offsets must remain `R_xlen_t`-sized along the entire path. | With a 512 MiB R vector-heap cap, read the dimensions and both ends of a compact 2 × 1,500,000,000 double matrix. The final pair uses offsets beyond signed 32-bit range. [Reproducer](../tests/perf/selective-matrix.R) |
| Accept providers that expose only the operation a function needs | R permits an ALTREP provider to supply an element or a region and refuse a contiguous pointer. A one-element decoder can work with such a class. | Pass a pointer-refusing length-one integer provider through a generated function. Check the value, its missing case, wrong lengths and `TRUE`. |
| Confine the effects of a read and recover after an error | Requesting one region can keep decoding, remote I/O, R allocations and errors confined to the requested range when the provider implements that granularity. The runtime controls which callbacks it requests. | Record requested offsets and handle short reads. Inject a provider failure partway through a column. Check that the caller receives a condition, no partial result escapes, and a subsequent read succeeds under GC stress. |
| Give R callers the same value semantics through different entry points | A single native admission rule can check whether an integer is a factor before its level codes reach plain arithmetic. | Compare a normal call and direct registered `.Call` on `factor("42")`, `7L` and `NA_integer_`. Preserve documented explicit coercions. |
| Choose how long a large parent stays alive | A view retains its parent. An ordinary copied column can outlive a file-backed source without retaining its handle or its other columns. | Keep the extracted result, drop the source and observe an owner finalizer before dropping the result. Check names and other metadata according to the chosen return contract. |

The input class determines how much underlying I/O a region request performs. Callback counts and argument ranges make that distinction observable. [Current rooting mechanisms](GC_PROTECT.md) · [External pointer ownership](EXTERNALPTR.md)

## Two further uses of the same design

**Validate missingness while doing useful work.** A function requesting an owned vector of present integers needs both a destination and evidence that no value is missing. mx could use a positive `INTEGER_NO_NA` answer for a provider that supplies one. With an unknown answer, it could check the sentinel while filling that same destination and collect every offending index. In the local R probe, `c(3L, 4L)` and `c(3L, NA_integer_)` both returned zero, and the compact range `1:1025` returned one. An unknown result requires checking the values. Querying the provider can itself cost a scan. Benchmark a known compact range, an ordinary vector with no missing values, and several missing values split across regions. mx already exposes the provider-side hook. [ALTREP support](ALTREP.md)

**Consume a stream once.** A function that counts records or computes a checksum can accept a forward reader and stop as soon as it has its answer. In a local R test, two two-byte reads on a non-seekable connection returned `ab` then `cd`; the current position is observable state. A cursor can expose `Read` on R’s thread and hand decoded, owned blocks to Rust workers. A matrix view or an ALTREP wrapper offering arbitrary indexing additionally needs a seekable backing, a replayable source, or a cache with an explicit lifetime and budget. A useful regression would record bytes consumed before early exit and verify that the caller can continue reading at that exact point. mx already has connection capability queries and adapters for Rust readers. [Connection API](CONNECTIONS.md)

## What would establish that mx delivers it

1. Exercise one generated numeric entry through a free function, method, alias and direct registered call. Accept an element-only integer ALTREP for a scalar, reject missing and logical input for plain `i32`, and check batched coercion failures. Measure ordinary real bulk copy separately from integer widening.
2. Repeat the dimensions, selected-column, sparse-row and selected-field experiments through real mx wrappers. Record pointer requests and provider callbacks as well as heap allocation. Require the built-in compact source to remain compact for metadata and selective reads. Test a foreign provider that allocates, returns short reads or raises an R condition.
3. Exercise dense and strided views on tall, wide and empty matrices. Verify bounds, column order, preserved metadata on edits, and results under aliased R names. Use compile-fail and reentry tests for escaping borrows and worker use of R handles.
4. Compare a directly filled R matrix with a Rust temporary followed by R encoding. Check dimensions and every value. Inject worker errors and panics under GC stress, verify joins and cleanup, and ensure incomplete storage cannot be read or published through the safe API.

The measured matrix entry provides a baseline for applying these contracts to additional native types and operations. A general safe scoped view, row folds, worker-filled output, and region-based integer widening for `Vec<f64>` remain design proposals.
