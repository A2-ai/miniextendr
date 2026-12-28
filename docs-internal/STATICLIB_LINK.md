# Can R skip the Rust static archive?
<!-- maintainer-only -->

This is a local macOS experiment, not a change to the package build.

Measured in late December 2026 on revisions before #3058 and #3105, and not
repeated since. The two changes to the unwind guard described
[below](#sharing-the-raising-guards-error-path) landed in #3058; the commits
`9e7bad68f` and `7993cff97` named here are its unpublished steps. #3105 then
turned on dead stripping for macOS links, so library sizes are smaller today.

`rpkg/src/rust/Cargo.toml` already asks for `staticlib` only. Cargo's
`--emit=dep-info,link` means “produce the crate's requested artifact”. For this
crate rustc makes an indexed `.a` containing the package objects, dependencies
and Rust runtime. It does not resolve them into a shared library. R's clang
command does that once, with the C objects and R's own flags. Build scripts
and proc macros still need real links.

## Results

Keep `staticlib`. Skipping it worked on this Mac, but the paired saving was
**0.197 s** (median of ten warm pairs, range 0.106 to 0.438 s). That is about
0.04% of the time spent compiling just the package crate. It is not a measured
end-to-end install speedup. With no source changes Cargo already reuses the
archive.

| Operation | Median seconds |
| --- | ---: |
| rustc packing the 366 MB archive | 0.232 |
| R's clang with the archive | 0.443 |
| R's clang with two objects and 249 rlibs | 0.458 |

For each pair the saving is the first two times added together minus the
third. The median of those differences need not equal a difference of medians.

On `1be7ec03d`, Apple Silicon, R 4.6.1 and rustc 1.102.0-nightly `6c709eb42`,
the full release `just gen-wrappers` took 1,491 s in a fresh target directory.
The separate no-link build reused dependencies. The package crate took
538.555 s in rustc, including 474.454 s in `LLVM_passes` (88%). The machine
was busy. Do not subtract these two builds to estimate a speedup.

Both libraries loaded with eager symbol resolution, had the same 7,584 `.Call`
names and arities as the original library and returned 42 from the three-input
sum via its frame entry point. Regenerated R wrappers and the wasm registry
matched the originals byte for byte. This was not a full package test suite.

## What the flags do

* On a small stable Rust 1.101 crate, `cargo rustc -vvvv --lib -- --emit=obj`
  emitted **both** `.o` and `.a`. The second `--emit` adds to Cargo's request.
  Standalone `rustc --emit=obj` omitted the archive but the object had
  unresolved `core`, `alloc` and unwinding symbols.
* Nightly `-Zno-link` leaves the crate's codegen units, allocator shim and a
  `.rlink` replay file. `-Zbinary-dep-depinfo` includes `.rlib` paths in the
  text depfile. The direct path gives those objects and libraries to clang
  instead of the archive. R cannot consume `.rlink` itself.
* The control replays the **same** codegen with `rustc -Zlink-only` and
  `-Clinker=/usr/bin/false`, then gives the archive to clang. The failing
  linker setting is deliberately scoped to the staticlib, not `RUSTFLAGS`.
  `link_binary` measures archive construction. `link_crate` and `link` are
  enclosing timers, not additional costs.

## Reproduction

Use a fresh worktree, the installed nightly, macOS arm64, the full detected
feature set (including `blas-lapack`) and the default release profile.

```sh
just worktree-sync
RUST_TOOLCHAIN=+nightly just gen-wrappers
scripts/probe-staticlib.sh
python3 scripts/bench-staticlib.py rpkg/rust-target/release/build/miniextendr/*/out/*.rlink --runs 10
```

The `cargo rustc -vvvv` probe is a separate invocation, not part of the
build being timed. It uses the same feature and C object flags as `Makevars`.
The script disables the outer compiler cache so the package invocation and
pass timings appear in the log. Cargo's build layout depends on its version;
pass the `.rlink` under the printed rustc `--out-dir` if it differs.

The benchmark uses `R CMD SHLIB --dry-run` to obtain R's clang flags, alternates
the two paths, and includes reading the depfile in the direct time. The archive
time excludes the extra process startup for `-Zlink-only`. Both paths write to
scratch directories under `rpkg/rust-target`. Do not use the probe for a real
install: Cargo expects the staticlib, and a depfile is not a linker contract.
It does not specify native library flags, selection or portable link order.

## Parallel code generation and registration

Keep the single-unit bridge and API defaults. The full example is not a good
canary for lost archive members. Its ordinary symbol references happened to
pull in **all 16** bridge objects on this Mac, whereas the smaller control
below silently lost every registration.

### Package build

Only the `miniextendr` bridge's release profile changed. `miniextendr-api`
stayed at one unit. Each row is one no-link build with dependencies warm.

| Bridge codegen units | Local ThinLTO | rustc `total` | Cargo command CPU (user + sys) | Largest bridge object |
| --- | --- | ---: | ---: | ---: |
| 1 | none | 538.6 s | 567.3 s | 61.3 MB |
| 16 | default | 832.3 s | 820.8 s | 33.8 MB |
| 16 | disabled | 739.8 s | 828.8 s | 45.3 MB |

These are observations, not a controlled speed ratio. The machine was busy
and long clock jumps affected the two 16-unit runs. The `total` column comes
from `-Ztime-passes`, not `/usr/bin/time`'s elapsed clock. CPU time is the
sum across threads and includes Cargo. The default 16-unit run reported
378.3 s in `LLVM_thinlto`. Without that pass, unit 0 was still finishing after
all 15 others were written. The next largest object was 5.8 MB. Splitting
into more units did not give evenly distributed work or demonstrate a win.

For both 16-unit variants, the linker map showed 16/16 bridge objects with
ordinary extraction, explicit package object inputs and `-Wl,-force_load`
on the whole staticlib. All six links passed the same `.Call`, live sum and
byte-for-byte wrapper and wasm registry checks as the archive experiment.
The ordinary default 16-unit link without dead stripping exceeded Mach-O's
24-bit DWARF unwind offsets. Adding `-Wl,-dead_strip` brought `__eh_frame`
under 16 MiB without narrowing the export list. All six checks use it.

After the baseline build above, run each probe and pass its own `.rlink`
from the bridge rustc `--out-dir` to the checker:

```sh
scripts/probe-staticlib.sh 16
python3 scripts/bench-staticlib.py --check-cgu /path/to/first.rlink
scripts/probe-staticlib.sh 16 -Clto=off
python3 scripts/bench-staticlib.py --check-cgu /path/to/second.rlink
```

### Registration-only modules

`scripts/probe-linkme-cgu.sh` generates a small Rust staticlib with 32 modules
that each contribute a `u32` to a `linkme` distributed slice. The C program
references only the function returning the slice length. With the installed
nightly and `linkme` 0.3.36 already cached:

```sh
CARGO_TARGET_DIR="$HOME/.cargo-target/mx-linkme-probe" scripts/probe-linkme-cgu.sh
```

| Bridge codegen units | macOS link | Entries observed |
| --- | --- | ---: |
| 1 | ordinary | 32/32 |
| 16 | ordinary | 0/32 |
| 16 | `-force_load` | 32/32 |

The 16-unit control also lost all entries without `-dead_strip` and with
`-Clto=off`. Supplying the bridge objects explicitly recovered all 32.
Retention inside a linked object cannot make the linker extract an unreferenced
archive member. These macOS experiments do not establish a portable fix.

## Bridge optimization levels

`cargo rustc -vvvv` passed `-Copt-level=N` to **only the final bridge crate**.
The 249 rlibs were warm, the profile was release, and the bridge and API each
used one codegen unit. Each build ended before archive construction. The
separate R link used `-Wl,-dead_strip` for all three levels. Sizes below are
decimal MB and the object column includes the allocator shim.

| Level | rustc `total` | Cargo CPU (user + sys) | Bridge objects | R library |
| --- | ---: | ---: | ---: | ---: |
| 1 | 1,061.3 s | 690.6 s | 83.86 MB | 223.66 MB |
| 2 | 2,056.1 s | 988.2 s | 60.62 MB | 205.24 MB |
| 3 | 1,278.9 s | 754.6 s | 61.35 MB | 205.65 MB |

Do not infer a speed ranking. There was one run per setting, in order,
under changing load and with a long interruption during level 2. Level 1
used 64.0 fewer CPU seconds than level 3 in this sequence but the earlier
level 3 control used only 567.3 CPU seconds. The variation between the two
level 3 measurements was larger than that difference. The stable finding
here is output size: level 1 added 18.0 MB to the shared object compared
with level 3. All three builds passed the frame call, registration and
byte-for-byte generation checks. Neither runtime performance nor the full
R test suite was measured.

From the configured baseline, run `scripts/probe-staticlib.sh 1 -Copt-level=1`
with the last digit set to 1, 2 and 3. For each `.rlink`, the ordinary archive
case of `scripts/bench-staticlib.py --check-cgu` reproduces the R link. Do not
include the IR analysis below in these timings.

## Where the IR comes from (baseline `9e7bad68f`)

The full release bridge generated **32,433,391 LLVM body lines** before LLVM
optimization. Of these, **18,739,299 (57.8%)** were in functions under
`miniextendr_api::unwind_protect`. This counts code compiled into the bridge,
including specializations of upstream generics, not the prebuilt dependencies.

| Function family | rustc instances of named item | LLVM body lines including nested closures |
| --- | ---: | ---: |
| `run_r_unwind_protect` | 22,404 | 7,094,408 |
| `with_r_unwind_protect_sourced` | 8,488 | 6,168,220 |
| `run_r_unwind_protect::trampoline` | 22,404 | 2,761,001 |
| `raise_rust_condition_via_stop` | 25,464 | 1,909,800 |
| `with_r_unwind_protect` | 4,804 | 735,012 |

The first row excludes the separate trampoline row. The count in the middle
column is from `-Zdump-mono-stats`, not the number of LLVM functions in the
family. For comparison, the 2,777 unmangled frame entry definitions themselves
had only 13,885 lines. That does not include the work in their callees.

`with_r_unwind_protect_sourced<F, R>` in
`miniextendr-api/src/unwind_protect.rs` used three different closures to call
`raise_rust_condition_via_stop` on error. They handle an error condition, an
unsupported nonfatal condition and a Rust panic. In the IR the three closure
types each occurred 8,488 times as the generic argument to that helper. This
explains all 25,464 instances.

Run the following separately from the timed builds on each revision. If
multiple `.ll` files exist, use the one under the printed rustc `--out-dir`.

```sh
RUSTC_WORKSPACE_WRAPPER="$PWD/scripts/bridge-ir.sh" scripts/probe-staticlib.sh 1
python3 scripts/profile-bridge.py rpkg/rust-target/release/build/miniextendr/*/out/*.ll \
    rpkg/rust-target/mono/miniextendr.mono_items.json
```

The workspace wrapper changes only the staticlib emission request to IR and
uses `-Cno-prepopulate-passes`. Rust MIR optimizations still apply. The 3.32 GB
text dump is streamed, not loaded into memory. The profiler counted all 626,363
`define` records in this toolchain's IR. It counts indented non-comment body
lines, including instruction continuations, not instructions, object bytes or
pass timings. Family attribution uses rustc's demangled comments and unmangled
C symbol prefixes. The separate rustc size estimates are not line counts.

## Sharing the raising guard's error path

Only the callback and its successful return need `F` and `R`. The guard still
captures the panic location before signalling deferred conditions and moves
the outcome and saved text into the nested guard so an exiting R handler can
drop them. On failure it now passes the owned payload, saved message, call and
telemetry source to one non-generic `#[cold]` function, `raise_guard_error`.
The condition builders still consume their captures before R's `stop()` jumps.

| Full release bridge, before LLVM passes | Before | After | Reduction |
| --- | ---: | ---: | ---: |
| IR definitions | 626,363 | 541,482 | 13.6% |
| IR body lines | 32,433,391 | 26,975,602 | 16.8% |
| Of which `unwind_protect` | 18,739,299 | 13,357,907 | 28.7% |
| Of which `with_r_unwind_protect_sourced` and its closures | 6,168,220 | 2,696,628 | 56.3% |
| `raise_rust_condition_via_stop` specializations in the bridge | 25,464 | 0 | 100% |

`nm -U` on the release API rlib showed one `raise_guard_error` and three
local `raise_rust_condition_via_stop` definitions. The work moved into the API
once per case, not once per callback type. The bridge still has 8,488
`with_r_unwind_protect_sourced` and 22,404 `run_r_unwind_protect` instances.
The 5,457,789 fewer lines are a measure of bridge IR, not an estimate of
compile-time savings or of the size of the whole dependency graph.

The repeat of `scripts/probe-staticlib.sh 1 -Copt-level=3` compiled only the
bridge. The IR-only run above had already rebuilt the API. An ordinary archive
link with `-Wl,-dead_strip` produced these sizes in bytes:

| Release output | Before | After |
| --- | ---: | ---: |
| Bridge objects including allocator | 61,350,424 | 60,315,816 |
| `miniextendr.so` | 205,647,728 | 204,323,440 |

Bridge CPU time was 622.5 s, **inside** the 567.3 to 754.6 s range of the two
unmodified runs. There is no reliable compile-time speedup estimate from these
measurements. The repeat retained all 7,584 `.Call` names and arities, returned
42 through the frame entry and regenerated byte-identical R wrappers and wasm
registry. No Cargo profile or package linker setting changed.

To include fresh R subprocesses, I installed the generated R files and the
measured `.so` in a temporary library and verified the installed DLL with
`cmp`. The following focused run passed 490 assertions with no failures,
warnings or skips. It includes reentrant handlers, GC stress, resource drops
on unwind, and a telemetry test that now checks all three error cases instead
of calling R's `stop()` without checking the hook. The eight telemetry
assertions passed against the original DLL too.

```sh
filter='^(raising-guard-conditions|panic-telemetry|ffi-guard|unwind|altrep-conditions|deferred-conditions|panic|panic-location|given-call-conditions|callless-conditions|subprocess-isolated)$'
NOT_CRAN=true MINIEXTENDR_STRESS=true Rscript scripts/r-test.R rpkg "$filter" "$lib"
```

## Sharing the R trampoline

Compared with `7993cff97`, `run_r_unwind_protect<F, R>` now keeps the
`FnOnce` and the result in two stack slots. A borrowed `FnMut()` takes the
callback once and writes its result. The non-generic `ProtectedCall::run`
passes R a thin pointer to a stack record containing that borrow and a panic
slot. The borrow lasts only for the synchronous `R_UnwindProtect` call. No
new allocation, `Send` bound or static lifetime is needed.

The inner catch still keeps a panic inside the trampoline until R has
restored its context. The outer catch distinguishes the cleanup handler's raw
jump marker from a Rust panic. The adapter drops any pending callback and
result **before** allowing the shared error path to resume R. A checked R
exit still has to belong to the current boundary; a raw jump still discards
this call's deferred conditions and restores the enclosing boundary first.

| Full release bridge | `7993cff97` | Shared trampoline | Reduction |
| --- | ---: | ---: | ---: |
| IR definitions | 541,482 | 396,780 | 26.7% |
| IR body lines | 26,975,602 | 20,928,337 | 22.4% |
| Of which `unwind_protect` | 13,357,907 | 8,756,034 | 34.5% |
| Of which `run_r_unwind_protect`, closures and trampoline | 9,855,409 | 5,253,536 | 46.7% |
| Bridge objects including allocator (bytes) | 60,315,816 | 59,071,160 | 2.1% |
| `miniextendr.so` (bytes) | 204,323,440 | 203,595,216 | 0.4% |

`nm -U` on the release API archive found one `ProtectedCall::run::trampoline`
and one cleanup handler. The bridge has no specialized C trampolines, but it
still has 22,404 typed adapters and 22,404 closures. Relative to the original
32,433,391 lines, the two extractions together removed **35.5%** of the
bridge IR. This is not a measure of whole-package build time.

### Release bridge timing

This measures the final `miniextendr` crate, **not** a clean R package build.
The fresh control compiled alongside the tail of the dependency build. To
check that effect, I replayed Cargo's `-vvvv` rustc invocations for the API
and bridge after the candidate, using `git archive 7993cff97 miniextendr-api`
in scratch space. Both `--extern miniextendr_api` paths (`.rmeta` and `.rlib`)
pointed at the rebuilt control API. The replay used separate output directories,
remapped the API source path and reproduced the control's 60,315,816 object
bytes. The candidate had also compiled the API separately, during the IR probe.

| Bridge only, `-Ztime-passes` (s) | Fresh control | Warm control | Warm shared |
| --- | ---: | ---: | ---: |
| `monomorphization_collector_graph_walk` | 38.66 | 15.56 | 13.68 |
| `codegen_to_LLVM_IR` | 24.12 | 15.79 | 11.99 |
| `LLVM_passes` | 486.00 | 484.28 | 318.33 |
| `total` | 614.51 | 544.72 | 374.58 |

The shared guard saved 170 s (31.2%) against the warm control in this run.
The LLVM pass difference alone was 166 s. These are elapsed times on the same
Mac, not a series of independent warm rebuilds. The warm comparison excludes
dependency builds, archive creation, the final clang link and R installation.

### Call overhead

The shared guard adds an indirect call. These are **C-side** costs, not
end-to-end R calls. The tagged guard is used by generated wrappers.

| `c_side_attribution` | Control (ns) | Shared (ns) | Median paired change (ns) |
| --- | ---: | ---: | ---: |
| Raising guard, no work | 19.39 | 21.47 | +2.16 |
| Tagged guard, no work | 16.00 | 18.14 | +2.20 |
| Tagged guard, integer round trip | 35.13 | 36.86 | +1.74 |

Build each revision with `RUSTUP_TOOLCHAIN=nightly just bench --bench
c_side_attribution --locked --no-run`, saving the first executable before
building the second. Run the two executables in alternating order for 12
pairs with `R_HOME` set to `R RHOME` and arguments `--bench --color never
--threads 1 --sample-count 200 --sample-size 1024 'l[345]_unwind'`. Each
column reports the median of the runs' medians. The paired change is the
median of the within-pair differences, not a subtraction of those columns.
All 12 pairs were slower for the empty tagged guard, 11 for each other case.

### Correctness checks

The API library tests passed (698 tests), including a move-only result
borrowing a stack `Cell` and a panic inside a nested boundary. Targeted Clippy
with `-D warnings` and `just fmt-check` passed. Both builds retained all 7,584
registered names and arities, returned 42 through the frame entry and wrote
byte-identical wrappers and wasm registries.

With the measured candidate DLL installed and checked by `cmp` as above, the
following 15 test files passed 1,272 assertions without failures, warnings or
skips. They cover direct R jumps, checked R exits, nested callbacks, restarts,
stale exits, SIGINT, cleanup and GC stress.

```sh
filter='^(raising-guard-conditions|panic-telemetry|ffi-guard|unwind|altrep-conditions|deferred-conditions|panic|panic-location|given-call-conditions|callless-conditions|subprocess-isolated|errors|foreign-callback|check-user-interrupt|quoted)$'
NOT_CRAN=true MINIEXTENDR_STRESS=true Rscript scripts/r-test.R rpkg "$filter" "$lib"
```
