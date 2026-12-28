# Matrix reads, value edits and parallel construction

A package author should be able to count values in one column, change a labelled matrix, or build a new result in parallel by choosing a Rust type and calling a method. The objects that need different contracts are the **selection**, the **editable copy**, and the **unpublished output**. Ordinary and ALTREP matrices can share the same input type. These are proposed Rust APIs. The underlying draft at `2f0223d0e` already has checked metadata and low-level element and column access. [Implemented draft](DATA_ACCESS_PROPOSAL.md#what-the-draft-already-implements)

## A rooted matrix and its selections

```rust
#[miniextendr]
fn finite_in_second_column(x: RMatrix<f64>) -> RResult<usize> {
    x.column(1)?.try_fold(0usize, |n, v| n + usize::from(v.is_finite()))
}
```

This counts finite doubles in column two and returns zero for an empty column. Both R NA and ordinary NaN fail `is_finite`. Rust coordinates are zero-based. A wrapper that accepts a position from R converts its one-based index at entry. An out-of-range column is an error even for a matrix with zero rows.

The proposed `RMatrix<T>` owns a main-thread GC root and hides the call lifetime. It is movable on that thread. A selection borrows its matrix, records the axis and index, and holds no data pointer. Returning the whole matrix transfers its root to R. A subset can escape by copying the selected values into a rooted result. The existing `RMatrix<T>` is a `Copy` alias of `RArray<T, 2>` over a bare SEXP. Changing that alias affects code that copies it, its inbound conversion and its constructors. Use the existing `Preserved` ownership pattern, keep the raw array internal to the safe handle, and avoid a public `Deref` to a copyable unrooted view.

A preserved input costs a root even for an identity call. If that cost matters, a separate `MatrixRef<'_, T>` can borrow a generated `Root` through `TryFromRoot`. Measure both before migrating hot call sites. A type alias of the owned handle can already use ordinary trait dispatch. [Current matrix](../miniextendr-api/src/rarray.rs) · [Preserved](../miniextendr-api/src/preserved.rs) · [Rooted conversions](../miniextendr-api/src/from_r/rooted.rs)

| Selection operation | Work performed on R’s thread | User-visible consequence |
|---|---|---|
| `get` on one cell | Checked offset, then `*_ELT` | One value. The provider can allocate or raise a condition. |
| `column(j)?.try_fold(init, f)` | Read successive bounded regions. Feed copied values to `f` in row order. | No column-sized destination. Short reads advance by the actual count. |
| `row(i)?.try_fold(init, f)` | Read selected offsets `i + j * nrow`, or gather only those positions from proven contiguous storage. | Column order is preserved and unrelated rows need no element request. |
| `try_visit_chunks(f)` | Stage selected values in initialized scratch. Pass a temporary `&[T]` to `f`. | `ControlFlow::Break` stops future requests. Already fetched values in the last chunk count as read-ahead. |
| `try_copy_to_r()` | Allocate a result payload and copy the selection into it. | A plain independent vector. The current unnamed column contract drops matrix attributes. |

An author who needs element-by-element stopping can request individual cells. For a bounded visitor, let the author choose a maximum block length with `NonZeroUsize`. Measure the default separately for small and large selections. If a provider signals on the fifth value of a requested block, mx can receive that condition before the visitor sees a match in the third position. An element request limits the range mx asks for. The provider still decides how much storage to decode internally.

For an arbitrary Rust visitor, use a higher-ranked bound such as `F: for<'b> FnMut(&'b [T]) -> ControlFlow<B>`. Keep its state and accumulator on the Rust caller’s side of the unwind bridge. Guard each potentially dispatching refill, then invoke the visitor on Rust-owned scratch after the R call returns. This permits a visitor to call mx again. A lifetime on a slice alone cannot stop reentrant R code from invalidating an R-backed borrow.

A built-in reduction that never invokes user code can process several blocks in one protected call, with only plain scalar state across provider callbacks. That distinction matters because setting up an unwind continuation can allocate. [Column copy](../miniextendr-api/src/rarray/column.rs) · [Callback bridge](../miniextendr-api/src/unwind_protect.rs)

Validate the tag, rank, dimension product and index before traversal. Check offsets and byte bounds with long-vector arithmetic. Keep the source and any separately used lazy dimension attribute rooted. For a selection reused after a user callback, revalidate geometry before relying on cached offsets. A changed shape or an unsatisfied range is an error. In a generated mx boundary a provider’s original R exit resumes after Rust cleanup. Standalone Rust receives the structured provider error through the fallible accessor. Never carry a provider pointer across the callback.

A sequence of reads observes values as the provider serves them. A caller requiring a snapshot must acquire one. An ordinary matrix scan with no intervening user or provider code can validate once.

## An edit preserves the input’s value semantics

```rust
#[miniextendr]
fn clear_first(x: RMatrix<f64>, clear: bool) -> RResult<RMatrix<f64>> {
    if !clear || x.is_empty()? {
        return Ok(x);
    }
    let mut out = RMatrixMut::try_copy_from(&x)?;
    out.as_mut()[0] = 0.0;
    Ok(out.freeze())
}
```

The proposed constructor is `RMatrixMut::<T>::try_copy_from(source: &RMatrix<T>) -> RResult<Self>`. The borrow leaves the source available to the caller on success and on failure. A successful call creates independent, initialized ordinary R storage. Reading a lazy source, allocating the destination or validating the supported metadata can fail. The name follows the copying constructor in `bytes` and makes that cost visible. [Bytes::copy_from_slice](https://docs.rs/bytes/latest/bytes/struct.Bytes.html#method.copy_from_slice)

Once prepared, `RMatrixMut<T>` implements `AsMut<[T]>`. Each `as_mut()` borrows the initialized cells. `freeze(self) -> RMatrix<T>` ends exclusive Rust access and moves the existing root and payload into the return handle. Both operations are allocation-free and invoke no R API. R can subsequently apply its normal mutation semantics to the returned object. Dropping the private handle on error abandons the edit. [BytesMut::freeze](https://docs.rs/bytes/latest/bytes/struct.BytesMut.html#method.freeze)

A fresh builder with exclusive, initialized storage can yield the mutable handle directly. A separate `try_into_mut(self) -> Result<RMatrixMut<T>, Self>` would make sense only for a handle that already tracks whether it owns unpublished storage. It would transfer that storage or give the original handle back, with no copy, provider call or allocation on either path. Every imported matrix would take the latter path. Leave this method off the initial imported handle. [Bytes::try_into_mut](https://docs.rs/bytes/latest/bytes/struct.Bytes.html#method.try_into_mut) · [Conversion names and costs](DATA_ACCESS_PROPOSAL.md#how-the-names-communicate-cost)

R’s sharedness tests count R references and cannot prove exclusive Rust access. The public edit guard exposes neither the raw SEXP nor an aliasable rooted handle. [Current RCow](../miniextendr-api/src/rcow.rs) · [R reference-count predicates](https://github.com/r-devel/r-svn/blob/b97751d42ca84090beed641f32dc8fb96204c0f4/src/include/Rinternals.h#L237-L252)

For the initial generic edit, accept a plain double matrix whose attributes consist of `dim`, optional `dimnames` and optional `names`. Preserve those attributes and the bits of every untouched value. Classed inputs, S4 objects and additional metadata require a type-specific editing policy. Check this on the edit path. An untouched matrix can pass through with its original identity and metadata. Use a checked attribute copy under a root. Sharing labels also shares any resources reachable from those labels. Independence here applies to the payload. R’s `copyMostAttrib` omits all three structural attributes, so using it alone loses the matrix contract. The current `RCow::Owned(Vec<T>)` encodes through a slice and produces a plain vector. Retain that vector behavior for authors who requested a vector. [R attribute implementation](https://github.com/r-devel/r-svn/blob/b97751d42ca84090beed641f32dc8fb96204c0f4/src/main/attrib.c#L295-L321)

### Changing a few values in a huge matrix

A full ordinary edit necessarily allocates space for every cell. A distinct operation, tentatively `x.with_cell(row, col, value)?`, could return a read-only ALTREP matrix with shared base storage and a sparse set of replacements. The prototype stores one replacement, roots the base through ALTREP `data1`, and handles element and region reads. A region crossing a replacement reads the base up to the patch, supplies the patch, then resumes after it. This avoids requesting an overridden element from a provider for which that element is expensive or even fails.

For multiple edits, use checked linear offsets and last-write-wins semantics for duplicate positions. A `BTreeMap` supports ordered range lookup while collecting edits. A sorted array of offset/value pairs also supports binary search and is compact once the set is frozen. Keep one base and consolidate successive patches. While the overlay exists, it retains that base. Specify whether the base supplies stable values or live external data before promising snapshot semantics.

The experiment implements read-only element and region access. Before exposing a generally writable or serializable R class, define how `Dataptr` creates authoritative ordinary backing, how R-level duplicates isolate subsequent writes, and how serialization restores either the base plus patch or the materialized result. Preserve long offsets across serialization. Test mutations through two R names, versioned serialization, an unavailable external backing, and reads after writable pointer access. mx’s ALTREP bridge already has policies for authoritative backing and duplication. [ALTREP support](ALTREP.md)

## A parallel constructor writes the final result once

```rust
#[miniextendr]
fn pair_columns(values: Vec<f64>) -> RResult<RMatrix<f64>> {
    RMatrix::from_fn_parallel([values.len(), 2], |[row, col]| {
        if col == 0 { values[row] } else { values[row] * values[row] }
    })
}
```

Give the infallible producer one coordinate and require one `T` back. A fallible counterpart accepts `Fn([usize; 2]) -> Result<T, E> + Send + Sync` with a transferable `E`. For ordinary returned errors, collect the failed coordinates and diagnostics in R column-major order before returning the error. This costs space proportional to the number of failures. A producer panic or infrastructure failure interrupts collection. Join every outstanding worker before propagating the failure on R’s thread. Elementwise constructors call the producer zero times for either zero extent.

1. On R’s thread, validate each extent against R’s integer dimensions, the checked product against the running R’s vector limit, and the payload byte length against `isize::MAX`. Root the ordinary result immediately. R’s `allocMatrix` protects its vector while attaching dimensions. Its return value still needs a root. [R matrix allocation](https://github.com/r-devel/r-svn/blob/b97751d42ca84090beed641f32dc8fb96204c0f4/src/main/array.c#L221-L244)
2. Keep the root and SEXP on the main thread. Give workers disjoint private `MaybeUninit<T>` slots. mx writes each returned value exactly once. The public producer receives only indices. Restrict direct writes to audited atomic representations, starting with `f64`. The current `RNativeType` is a public, safely implementable trait. Its tag alone cannot prove layout and alignment for arbitrary downstream implementations. A newtype with a validity rule can use `TryFrom` at the boundary without acquiring permission to write native memory. [Native element types](../miniextendr-api/src/sexp_types.rs) · [Rust initialization contract](https://doc.rust-lang.org/std/mem/union.MaybeUninit.html)
3. Use bounded scoped work following the existing Rayon pool policy. Keep R quiescent during a worker fill. Worker code consumes ordinary Rust inputs, invokes no R API, and never receives an R handle from the constructor. `Send + Sync` governs captures. The mx main-thread check still governs any attempt to call R. A serial fallback must also keep the destination private across the user producer and guard reentrant R calls. Finish or unwind all work before publishing or releasing the root. A partial numeric payload is safe to abandon because it holds no GC edges or Rust destructors. String, list and expression outputs need main-thread write barriers. [mx pool sizing](../miniextendr-api/src/optionals/parallel.rs) · [Scoped threads](https://doc.rust-lang.org/std/thread/fn.scope.html) · [Writing R Extensions](https://cran.r-project.org/doc/manuals/r-release/R-exts.html#OpenMP-support)

mx already allocates R memory before Rayon work. The correction concerns initialization and rooting. `RArray::new` allocates a payload, calls the allocating `set_dims` before rooting that payload, and then creates `&mut [T]`. The safe `with_r_vec`, `with_r_matrix` and `with_r_array` helpers root their payloads but likewise construct typed mutable slices over fresh slots. Rust requires those slots to contain initialized `T` values when the slice is created. The shared `alloc_r_vector` helpers also warrant a call-site audit. [R numeric allocation](https://github.com/r-devel/r-svn/blob/b97751d42ca84090beed641f32dc8fb96204c0f4/src/main/memory.c#L2988-L3000)

Give the initialized chunk API a defined initial value for callers that read or leave slots untouched. Route total map constructors through write-only slots to avoid that initialization pass. For `ParCollectR`, account for actual completed writes before publication. A safe iterator trait’s reported length alone is insufficient evidence. [RArray constructors](../miniextendr-api/src/rarray.rs) · [Rayon output paths](../miniextendr-api/src/optionals/rayon_bridge.rs) · [Vector allocators](../miniextendr-api/src/into_r.rs) · [Rust slice requirements](https://doc.rust-lang.org/std/slice/fn.from_raw_parts_mut.html)

## What each operation allocates or retains

For a matrix of `N` doubles, a selection of `K` cells and a scratch limit of `B` doubles, these are mx payload costs. R roots, unwind continuations, worker scheduling and allocations chosen by a provider are additional.

| Operation | Additional payload | Retained owner or copy |
|---|---|---|
| Return the unchanged handle | None | The original R object |
| Fold a selected column | At most `min(B, K)` scratch elements in an implementation sized to the selection, or a fixed `B` stack array | Source retained for the read. Consumer accumulator is additional. |
| Return an ordinary selected column | `K` output elements plus bounded scratch for a lazy provider | Result payload independent of the source |
| Edit an imported ordinary or lazy matrix | `N` output elements plus bounded scratch | Original stays valid for other R names |
| Apply `P` distinct sparse patches | Storage proportional to `P` until materialization | Base and labels stay reachable through the overlay |
| Build a new matrix from an index function | `N` final output slots | Rust inputs, error diagnostics and scheduling are additional. The example owns a `Vec<f64>` input. |

## Experiments and review units

Run `Rscript tests/perf/matrix-contracts/run.R --with-mx` from the worktree containing the installed draft. Omitting `--with-mx` runs the standalone C and Rust cases with base R. Compilation happens in R’s temporary directory. The panic message in the worker-failure case is intentional. These experiments exercise candidate algorithms independently of a public Rust matrix API. [Runner](../tests/perf/matrix-contracts/run.R) · [R-facing probes](../tests/perf/matrix-contracts/matrix_contracts.c) · [Rust worker kernel](../tests/perf/matrix-contracts/fill.rs)

| Question | Observed on macOS arm64 |
|---|---|
| Can two access policies find the same value but have different effects? | A match in position three consumed 3 values in 3 one-value requests or 8 values in 1 request. On the installed draft’s short-read provider, early exit and a strided row scan left its offset-7 error pending. The later full-column read raised it. In a second layout a one-value request found the match at offset 6. A two-value request covering offsets 6 and 7 raised the error before the visitor could see that same match. |
| What fits under a 512 MiB R vector-heap cap? | Identity, a final-column lookup, and a replacement at linear position 3,000,000,000 succeeded on a compact double matrix. Both base and overlay stayed compact. Ordinary detachment failed and the original remained readable. A separate overlaid result still served unmodified values after its last external reference to the base was dropped and GC ran. |
| Can an overlay mask a failing base value? | Copying the patched column through the installed mx entry returned `c(5, 6, -42, 8, 9)`. Copying the original still raised its classed provider error at the overridden position. |
| What happens to aliases and metadata? | A committed ordinary edit preserved dimensions, labels, names, and the bytes of untouched NA, NaN and negative zero. Abandoning an edit left the alias unchanged. The existing edited `RCow` fixture returned a dimensionless vector. |
| What happens after a partial fill? | Under forced GC, a producer error and a producer panic each resulted in two completed joins, no returned matrix, and a successful subsequent construction. Zero-row and zero-column output retained the requested dimensions. |

The standalone cases passed on R 4.4.3, 4.5.3 and 4.6.1. The comparisons using the installed mx provider and `RCow` ran on R 4.6.1.

| Suggested dedicated change | Dependency and completion test |
|---|---|
| Fresh numeric storage and rooting | Independent correctness change. Cover `RArray::new`, the shared allocation helpers and affected Rayon callers. Test dimensions under GC torture, an initializer that reads and leaves cells untouched on the initialized API, and a total producer that fails after partial writes. |
| Rooted matrix selections and folds | Build on the draft metadata, unwind and column paths. Test a type alias, a generated method and a direct entry, early exit, short reads, a reentrant visitor, empty selections and large offsets. Compile-fail examples must reject an escaping chunk slice and sending the rooted handle to a worker. |
| Ordinary same-shape edits | Use the rooted handle and private initialized storage. Assert identity for no edit, independent source and destination payloads after `try_copy_from(&x)`, source readability after a failed copy, the same backing across `as_mut()` and `freeze()`, zero allocations and provider calls for both of those operations, and exact structural metadata. |
| Worker-filled matrix constructors | Use the private allocation primitive and existing pool. Compare against a `Vec` temporary followed by R encoding. Record R payload allocations, Rust temporary bytes and worker joins separately. Compare serial and parallel paths on tall, wide and empty shapes. |
| Sparse replacement ALTREP | Independent of ordinary edit implementation once the input and metadata contracts are defined. Verify masked provider failures, base retention and long offsets. Establish writable-pointer, duplication and serialization semantics before making them public. |
