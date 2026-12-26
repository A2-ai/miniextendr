# WebR / WASM support

Building miniextendr for [webR](https://docs.r-wasm.org/webr/latest/), which is R
compiled to WebAssembly via Emscripten.

**Status: supported, CI-validated.** Three CI tiers run in
`.github/workflows/webr.yml`: tier 1 (`wasm32-unknown-emscripten`
cargo-check), tier 2 (full `R CMD INSTALL` of `rpkg` inside the
webR container, linked as an emcc side module), and tier 3 (a webR Node session
that drives `library(miniextendr)` against the wasm install). All three run
weekly, on `v*` tags and on `workflow_dispatch`. Pushes to `main` that touch
webR paths run the pin check, tier 1 and the monorepo wasm32 check. On
matching PRs, add `webr` to run all three tiers alongside the pin check.
Apply the label for wasm-specific changes or when a reviewer asks. A local
`just docker-webr-smoke` recipe drives the same path inside the pinned
webR Docker image.

Tracking: umbrella #470. Shipped: tier 1/2/3 CI (#480 / #491 / #492),
cross-package wasm stubs (#493), side-module `RUSTFLAGS`
(`-Zdefault-visibility=hidden`, #494), `link_to_r()` wasm gating (#482), webR
base-image mirror (#496), the redundant `-C relocation-model=pic` flag
dropped (#745), the base-image pin bumped to a tagged webR v0.6.0 / R 4.6.0
release (#755), dependency guidance (#752; see "Dependencies and webR"
below), the compiled-imports lint (#925,
`minirextendr::miniextendr_webr_import_lint()`), and the informational
testthat-under-wasm pass (#1255, `SMOKE_TESTTHAT=1`; see "Building locally"
below), and the arm64-native dev image (`Dockerfile.webr-arm64`, #788 / PR
#916, validated on Apple Silicon in #1254; see "arm64-native dev image"
below). Open follow-ups: #495 (cross-crate trait dispatch), #747 (drop
mirror creds once the GHCR package is public).

## Target

The target is `wasm32-unknown-emscripten`, *not* `wasm32-unknown-unknown`. We need
Emscripten's libc/pthread shims because R itself relies on them; webR's
build of R links against `emcc`'s sysroot.

## Why Rust nightly is mandatory

webR's reference Dockerfile installs nightly Rust with `--component rust-src`
and `--target wasm32-unknown-emscripten`. The `rust-src` component is the
giveaway: it enables `cargo -Z build-std`, which is nightly-only. Two reasons
we genuinely need it (not just "the upstream uses it, so we copy"):

### 1. Emscripten ABI must match the active `emcc`

`rustup target add wasm32-unknown-emscripten` ships a precompiled `std`,
but that `std` was built against whatever Emscripten was current when the
toolchain snapshot was cut. The Emscripten ABI shifts between releases in
its libc shim layout, exception model (Wasm exceptions vs JS exceptions),
filesystem layer and syscall numbering. webR pins its own Emscripten via the
`ghcr.io/r-wasm/flang-wasm` base image, and that version routinely diverges
from what rustup's snapshot saw.

Mismatched `std` against active `emcc` produces either link-time symbol
errors or, worse, runtime UB in the libc layer. The only robust fix is to
rebuild `std` from source against the live Emscripten toolchain, which is
exactly what `-Z build-std=std,panic_abort` does. Stable `cargo` cannot do
this.

### 2. `panic = "abort"` for `std` itself

R-on-WASM doesn't unwind the way native targets do. Emscripten's exception
support is its own world, and `rwasm` builds with `panic = "abort"` to dodge
the entire issue. `Cargo.toml`'s `[profile.*] panic = "abort"` only affects
*your* crate; the precompiled `std` shipped by rustup is built with
`panic = "unwind"` and stable Cargo can't relink it. `-Z build-std=std,
panic_abort` rebuilds `std` itself with the matching panic strategy, so the
panic-abort cfg is consistent across the whole call graph.

### Knock-on consequence

Anything we ship that targets webR is implicitly nightly. We don't need
to bend over backwards to keep the WASM code path stable-clean. Feature
gates that require nightly cargo are fine on this path, as long as the
native (non-WASM) build remains stable-buildable.

## Building locally

Everything lives inside the `Dockerfile.webr` image (inherits
`ghcr.io/r-wasm/webr` digest-pinned, layers `just`/`autoconf`/`cargo-limit`).
amd64-only. On Apple Silicon Docker Desktop runs it under Rosetta, which is
slow and can kill node mid-run (see "Rosetta: node traps on Apple Silicon"
below). On Apple Silicon, prefer the native-arm64 alternative,
"arm64-native dev image" below (`Dockerfile.webr-arm64`, `WEBR_ARM64=1`),
which runs no amd64 code.

```bash
just docker-webr-build         # one-time image build (~5–10 min cold)
just docker-webr-shell         # interactive shell, repo bind-mounted at /work
just docker-webr-test          # cargo check miniextendr-api on wasm32 (fast)
just docker-webr-smoke         # full smoke: build wasm side-module + load in
                               # webR Node session (canonical smoke.mjs runner)
```

**Base image and tags.** The base-image pin points at
`ghcr.io/a2-ai/webr-mirror`, which needs GHCR credentials until the package
is public (#747). Without them, build from upstream at the same digest (the
mirror preserves digests, so the bytes are identical):

```bash
just docker-webr-build --build-arg WEBR_BASE=ghcr.io/r-wasm/webr@sha256:3fbf3dc3537c5b31bca94dd797dc25364693b18d71b1d0975f318fbfd6269d86
just docker-webr-arm64-build --build-arg WEBR_AMD64_DONOR=ghcr.io/r-wasm/webr@sha256:3fbf3dc3537c5b31bca94dd797dc25364693b18d71b1d0975f318fbfd6269d86
```

Then run `bash tests/webr-smoke.sh` directly (with `WEBR_ARM64=1` for the
arm64 image): `docker-webr-smoke`, `docker-webr-test` and the
`docker-webr-arm64-shell` / `-run` / `-smoke` recipes first rebuild through
their build recipe, which uses the private default base
(`docker-webr-shell` and `docker-webr-run` use the built image as is). Pick
the image tag with `just docker_webr_image=<tag> …` (or
`docker_webr_arm64_image`) on the recipes and `WEBR_IMAGE=<tag>` on the
script; the defaults are `miniextendr-webr-dev:latest` and
`miniextendr-webr-dev-arm64:latest`.

`just docker-webr-smoke` (`tests/webr-smoke.sh`) drives three phases inside
the container, plus an optional fourth (`--scaffold` / `WEBR_SCAFFOLD=1`,
#1270, off by default; see below). Every phase runs in **one** container
(`docker run -d … sleep infinity`, then `docker exec` per step), because each
phase reads what the previous one left under `/tmp` (the wasm library, the
scaffolds) and `/opt/webr/src/dist` (the Node bundle); CI gets the same from
its single job container (#1290). `--keep` leaves the container running and
prints how to enter and remove it.

1. **Native `R CMD INSTALL` of `rpkg`** against `/opt/R/current/bin/R` to run
   the wrapper-gen pass and regenerate `rpkg/src/rust/wasm_registry.rs`. The
   snapshot is **gitignored** (regenerated on every host install; see
   "Generated artifacts" in the root `CLAUDE.md`), so this native pass is
   what produces it in the first place: a fresh clone has no snapshot at all,
   and a stale one would register the wrong set of R routines under wasm.
   (The cross-package fixtures under `tests/cross-package/` ship
   deliberately *empty* stubs, with content-hash `0000000000000000`, since
   they're never deployed to webR; see #493.)
2. **wasm32 install.** The smoke runs `CC=emcc bash rpkg/configure` followed by
   `R CMD INSTALL --no-test-load --no-staged-install` against
   `/opt/webr/host/R-4.6.0/bin/R` (webR's own host R) with
   `R_MAKEVARS_USER=/opt/webr/packages/webr-vars.mk`. The install's lazy-load
   loads rpkg's Imports in that R, whose library tree is separate from the
   native R's, so the smoke (like CI tier 2) first installs the Imports
   through it into a shared `R_LIBS_USER` (`/tmp/r-shared-lib`). Result lands
   in an empty temp library, `/tmp/wasm-lib/miniextendr/`, which phase 3
   NODEFS-mounts; the smoke checks that `libs/miniextendr.so` starts with the
   wasm magic bytes (an ELF file there means a silent native fallback).
3. **webR Node session.** The smoke rebuilds webR's *Node* bundle, then runs the
   canonical runner `tests/webr-node-smoke/smoke.mjs` (the same script CI
   tier 3 uses), which imports `file:///opt/webr/src/dist/webr.mjs` (see
   "Running a webR session in Node" below), NODEFS-mounts the wasm R lib
   tree, installs the hard Imports from cran.r-universe.dev and
   repo.r-wasm.org (the higher version wins; repo.r-wasm.org can lag behind
   CRAN), and drives
   `library(miniextendr)` + `packageVersion()`. With `SMOKE_TESTTHAT=1`
   (the local-smoke default; disable with `SMOKE_TESTTHAT=0`; restrict the
   files with `SMOKE_TESTTHAT_FILTER=<regex>`, see "Rosetta" below) it then runs
   an **informational testthat pass** (#1255): the runner installs testthat
   from the same repositories, NODEFS-mounts `rpkg/tests`, and runs the suite
   against the wasm install (`load_package = "installed"`, with
   `MINIEXTENDR_STRESS` unset so the opt-in gctorture blocks, which have
   their own CI job, don't run under the much slower interpreter). Suite counts are
   reported but test failures never gate: many tests legitimately fail or
   skip under wasm (thread / fork / subprocess assumptions). The runner prints the file name as each file starts. A harness error or a
   20-minute timeout before the final counts fails the step.

Pass `--scaffold` (or set `WEBR_SCAFFOLD=1`) to add a local-parity
reproduction of CI's scaffold legs (#1259 standalone + #1271 monorepo)
between phases 2 and 3: installs minirextendr from the checkout, scaffolds a
fresh end-user package (`mxsmoke`) with `create_miniextendr_package()` **and**
a fresh monorepo (`mxmono`) with `create_miniextendr_monorepo()`, points
their framework git deps at the checkout via `use_local_miniextendr()`, and
repeats the native → wasm two-step install on each into the same
`/tmp/wasm-lib` phase 2 uses. Phase 3 then also loads `mxsmoke` + `mxmono`
alongside `miniextendr` (comma-separated `SMOKE_SCAFFOLD_PKG`). This is the
local reproduction of a scaffold-leg CI failure without hand-driving the
container; without the flag, behavior is unchanged. Closes #1270.

First cold run on Apple Silicon (measured 2026-09-27 while other builds
shared the machine): about an hour for the amd64 image under Rosetta (phase 1
about 20 minutes, the wasm32 cargo build 14, the webR session with the
testthat pass about 16), 27 minutes for the arm64-native image. Subsequent
runs reuse the docker image and most cargo artefacts (the amd64 rerun took
23 minutes).

### Rosetta: node traps on Apple Silicon (#1254)

On Apple Silicon, Docker Desktop runs the amd64 image under Rosetta, and
node can die with SIGTRAP (exit 133, `Trace/breakpoint trap`) right after
Rosetta prints its own assertion:

```
assertion failed [block != nullptr]: BasicBlock requested for unrecognized address
(BuilderBase.h:550 block_for_offset)
```

The trap is in Rosetta's translation of node's JIT code, not in the package,
the wasm module or R. It strikes at random points: a downstream package's
webR testthat suite trapped in 3 of 5 runs on one Mac, each time somewhere
else (once at `Initialising webR...`, before any test ran), and the same
tree passed on a rerun. The amd64 smoke run for #1254 hit it once, in
phase 3 while webR installed the Imports from repo.r-wasm.org, and the
automatic rerun passed.

Some code traps nearly every time rather than at random: one test trapped
in four whole-suite runs in a row on three trees. When the same test traps
on consecutive runs, a rerun is a poor bet. Run the files after it on their
own with `SMOKE_TESTTHAT_FILTER` (a regex matched against test file names
without the `test-` prefix and `.R` suffix, passed to testthat's `filter`;
unset or empty runs the whole suite), or use the arm64 image:

```bash
SMOKE_TESTTHAT_FILTER='^(dataframe|list)' just docker-webr-smoke
```

The smoke therefore reruns a failed step **once** when that step's output
holds the assertion text (`tests/webr-smoke-retry.sh`, tested without Docker
by `just test-webr-smoke-retry`), says why, and counts the reruns in its
final `Smoke test PASSED` line; a second trap on the same step fails the
run. Exit 133 alone never triggers the rerun (133 is any SIGTRAP), and a trap
inside `make`'s npm child still triggers it (make exits 2, the text is in the
log). The arm64-native image below takes Rosetta out of the loop.

## arm64-native dev image (#788, validated in #1254)

> **Status: validated on Apple Silicon on 2026-09-27** (macOS 26.6.2,
> Docker Desktop 29.8.0). The image builds and the whole arm64 smoke passes
> in 27 minutes cold: the native aarch64 Linux install regenerates
> `wasm_registry.rs`, the arm64-built side-module loads in the webR Node
> session (`library(miniextendr)`), and the informational testthat pass
> reports passed=9062, failed=6, skipped=50, errors=100. Phase 1 needed
> miniextendr-api to compile for `aarch64-unknown-linux-gnu`, where `c_char`
> is `u8`; the ALTREP class-name pointers now use `c_char` (PR #1618), and
> the Rust lint CI job runs `cargo check --target aarch64-unknown-linux-gnu`
> so it stays that way. The amd64 image under Rosetta passes the same smoke
> with the same counts, after one automatic rerun of a trapped step (see
> "Rosetta: node traps on Apple Silicon" above).

The amd64 image runs on Apple Silicon only under Rosetta. That is slow, node can
trap there (see "Rosetta: node traps on Apple Silicon" above), and the
2026-05-27 attempt at the full datafusion+arrow wasm compile under qemu
exhausted host disk and crashed Docker Desktop. `Dockerfile.webr-arm64` builds
**natively on arm64** by composing prebuilt parts, so there is no emulated
execution and no source build of emcc / flang / R→wasm:

| Piece | Source | Why no source build |
|---|---|---|
| emcc | `emscripten/emsdk:5.0.7-arm64` (linux/arm64/v8, Ubuntu 24.04) | emsdk ships *prebuilt* emcc per host arch |
| Rust nightly + `wasm32-unknown-emscripten` + `rust-src` | `rustup` `--default-host aarch64-unknown-linux-gnu` | prebuilt arm64 toolchain |
| host R 4.6.0 | `rig add 4.6.0` | prebuilt arm64 R |
| wasm R sysroot (`/opt/webr/{wasm,R/build,tools,packages,dist,src}`, `R/R-VERSION`) | `COPY --from=` the amd64 mirror | wasm objects + headers + scripts are arch-portable; FS copy only |

Neither flang (Fortran→wasm) nor the R→wasm build is needed: miniextendr is
Rust + C with no Fortran, and the wasm R is already prebuilt. Those upstream
parts exist only to build R itself to wasm, which a dev image reuses.

```bash
just docker-webr-arm64-build         # build natively on arm64
just docker-webr-arm64-shell         # interactive shell, repo at /work
just docker-webr-arm64-smoke         # arm64 end-to-end smoke (WEBR_ARM64=1)
```

### Why emcc `5.0.7-arm64` specifically (the ABI match)

The emcc that links `miniextendr.so` must match the emcc that built the
prebuilt wasm R, or the side-module won't load. The pinned base (webR v0.6.0,
#755) built its wasm R with Emscripten **5.0.7** (commit `263db4cf`).
`emscripten/emsdk:5.0.7-arm64` (digest `sha256:19b3a361d842…`, pushed
2026-04-30) is the linux/arm64/v8 build of the **same** release and commit:
same emcc on a different host arch ⇒ same wasm ABI. The image's sanity layer
compares its `emscripten-version.txt` with the one copied from the donor, so
bumping the base pin without moving the emsdk tag fails the build. The first
cut paired emsdk **4.0.8** with the 5.0.7 donor, and that 4.0.8 base was
Ubuntu 22.04, too old (glibc 2.35) for the posit PM Noble binaries the image
installs (#1254).

> The #788 issue body assumed host R **4.5.1**; the base image was since bumped
> to webR v0.6.0 / **R 4.6.0** (#755), so the arm64 image pins `rig add 4.6.0`
> to stay header-compatible with the copied wasm R. This is deliberately *not*
> the repo's pinned dev R (`rproject.toml`'s 4.6); it tracks whatever the
> prebuilt wasm R was built from.

### Validation checklist (#1254)

Checked on an Apple Silicon Mac (macOS 26.6.2, Docker Desktop 29.8.0, 14
CPUs / 16 GiB for the VM) on 2026-09-27, building from the upstream base at
the pinned digest (see "Base image and tags" above) and running
`WEBR_ARM64=1 bash tests/webr-smoke.sh`:

- [x] **Image builds.** `just docker-webr-arm64-build` completes: the donor
      `COPY --from=` resolves, the native toolchain installs, and the sanity
      layer passes (aarch64, emcc 5.0.7 equal to the donor's, R 4.6.0, Node
      22.16.0). About 3 minutes once the two base images are pulled (the
      donor pull took 2 minutes on its own).
- [x] **Side-module ABI load.** Phase 2 links `miniextendr.so` with the
      arm64 emcc (the file starts with the wasm magic bytes) and Phase 3's
      `library(miniextendr)` loads it in a webR Node session.
- [x] **Sysroot link/load.** The amd64-built wasm sysroot under `/opt/webr`
      links and loads under the arm64-host emcc end to end (same run).
- [x] **Native-R orchestration on arm64.** Both passes run through the
      rig-installed arm64 `R` on `PATH`, and Phase 1's native aarch64 Linux
      install regenerates `wasm_registry.rs`. This needed the `c_char` fix
      (PR #1618): before it, miniextendr-api did not compile for
      `aarch64-unknown-linux-gnu` (`expected *const u8, found *const i8`).
- [x] **Node bundle rebuild.** `make /opt/webr/src/dist/webr.mjs` succeeds
      with the copied `/opt/webr/src` tree and the bundled Node 22.16.0, and
      `webR/config.ts` carries R 4.6.0 (the image copies `R/R-VERSION`).
- [x] **Compile weight / disk.** The cold smoke took 27 minutes (about 10
      for phases 1 and 2, 1 for the Node bundle, 16 for the webR session with
      the informational testthat pass). The image is 4.8 GB, the container's
      writable layer 1.4 GB, and `rpkg/rust-target` 2.6 GB (2.0 GB aarch64
      Linux, 0.6 GB wasm32). No disk pressure on a 60 GB Docker Desktop disk.

The image uses the current Rust nightly (1.100.0-nightly, 2026-09-25 on this
run); the donor and CI use the nightly baked into the webR image
(1.97.0-nightly, 2026-05-18). The run passed on the newer nightly, so the
image does not pin it.

## How `CC=emcc` cooperates with our build

webR's per-package install passes `R_MAKEVARS_USER=webr-vars.mk` which
overrides `CC=emcc`, `CXX=em++`, `LDFLAGS=-s SIDE_MODULE=1 -s WASM_BIGINT
-s ASSERTIONS=1 …`, and zeroes out `LIBR`/`LIBINTL`/`STRIP_*`.
`rpkg/configure.ac` detects this. When `CC` matches `emcc|em++` it sets:

- `IS_WASM_INSTALL=true` (substituted into `Makevars`)
- `CARGO_BUILD_TARGET=wasm32-unknown-emscripten`
- `RUST_TOOLCHAIN=+nightly` (only if not already pinned)
- `CARGO_BUILD_STD_FLAG=-Z build-std=std,panic_abort`

…and refuses to proceed if `src/rust/wasm_registry.rs` is absent (the wasm
install path can't run the host wrapper-gen pass that would otherwise regenerate
it). The package's build script enforces a related invariant through
`miniextendr_lint::build_script()`, whatever `MINIEXTENDR_LINT` says: on a
wasm32 target it requires `wasm_registry.rs` beside `Cargo.toml`, parses its
`// generator-version: N` header and stops the build unless the number equals
`miniextendr_lint::WASM_REGISTRY_GENERATOR_VERSION`. A package's `build.rs`
holds no version of its own. Version 7 records disambiguated wrapper and
vtable symbols. Regenerate older snapshots before cross-compiling, since their
declarations can refer to a different function. When the snapshot format
changes, bump `GENERATOR_VERSION` in
`miniextendr-api/src/wasm_registry_writer.rs` and
`WASM_REGISTRY_GENERATOR_VERSION` in `miniextendr-lint/src/lib.rs` together
(a `miniextendr-api` test fails while they differ), and the header of the
stub snapshots in `tests/cross-package/*/src/rust/` (a `miniextendr-lint`
test runs the check on them).

A generator-version mismatch has one of two causes. Either the snapshot is
stale: run a native `R CMD INSTALL` of the package, then rebuild the wasm
tarball from that tree so it includes the regenerated
`src/rust/wasm_registry.rs`. Or the package's `Cargo.lock` resolves
`miniextendr-api` and `miniextendr-lint` to different commits: pin both to the
same one. Use the same framework revision, Cargo lockfile and package features
for both builds. The header identifies the generator format. Two framework
revisions can share a format number even when they register different
functions.

Every `#[miniextendr]` item in the snapshot must also exist in the wasm build.
The two builds can use different compilers (the image's nightly is often older
than the host's stable), and only one of them targets wasm32. An export behind
`#[rustversion::since(..)]` or `#[cfg(not(target_arch = "wasm32"))]` is then
listed in the snapshot but missing from the module. The link succeeds, and
`library()` fails with "could not load dynamic lib" and
`TypeError: Cannot read properties of undefined (reading 'value')`. Keep the
exported function unconditional and put the condition inside its body.

`Makevars.in` branches the `$(WRAPPERS_R)` recipe on `IS_WASM_INSTALL`: the
native branch `dyn.load`s the freshly-built shared object and calls back into it
to emit the wrappers, while the wasm32 branch is a no-op that reuses the
pre-generated files (host R can't `dyn.load` a wasm SIDE_MODULE, so wrappers and
`wasm_registry.rs` must be produced by a prior native build and shipped in).

## Two R installations inside the container

webR's image carries two distinct R trees and you have to reach for the
right one:

| Path | Use |
|---|---|
| `/opt/R/current/bin/R` | Native (rig-managed 4.6.0). Phase 1 of the smoke script runs the host wrapper-gen with it. |
| `/opt/webr/host/R-4.6.0/bin/R` | webR's own host R, configured for wasm cross-compilation. Phase 2 runs the wasm `R CMD INSTALL` with it and `webr-vars.mk`. |
| `/tmp/wasm-lib/` | Empty temp library the wasm install writes to (phase 2). NODEFS-mounted into the webR Node session. |

`R_SOURCE=/opt/webr/R/build/R-4.6.0` and `WASM_TOOLS=/opt/webr/tools` must
be exported during the wasm install, because `webr-vars.mk` references both. The
arm64-native image has neither amd64 R: both passes run through its
rig-installed arm64 `R` on `PATH` (see "arm64-native dev image" below).

## Other webR build constraints

- **Macro-emitted C symbols are crate-prefixed (#1273).** Native `dyn.load`
  uses `RTLD_LOCAL`, so identical symbol names across package `.so`s never
  meet. webR, however, loads each package as an Emscripten SIDE_MODULE sharing one
  GOT, where the **first-loaded** module's definition of an exported name wins
  for every later module. Two packages both exporting `C_add` meant the second
  package's `R_registerRoutines` table captured function pointers into the
  first package's code (observed in the #1259 scaffold leg). Every
  `#[miniextendr]`-generated `#[no_mangle]` symbol therefore carries the
  consuming crate's name: `C_<crate>_<fn>`, `C_<crate>_<Type>__<method>`,
  `__mx_altrep_reg_<crate>_<Ident>`, `__VTABLE_<crate>_..._FOR_...`, etc.
  (single source of truth: `miniextendr-macros/src/naming.rs`). Registration
  name and linker symbol stay identical, so the generated `wasm_registry.rs`
  keeps reconstructing its `extern` declarations from `R_CallMethodDef.name`.
  Within a crate, a free function called `Grid__size` and the method
  `Grid::size` would both produce `C_<crate>_Grid__size`. The method keeps
  that symbol. The free function gets `C_<crate>_0_10_Grid__size`, where
  `0` introduces components prefixed by their byte lengths. The same rule
  protects ambiguous joins in trait and field names, and reserves the
  `_mx_` family for generated helpers. R-facing names are unchanged.
  **Hand-written `extern "C-unwind"` fns, `#[export_name = "..."]`, and
  `c_symbol = "..."` overrides pass through verbatim**, so if you use them, you
  own their cross-package uniqueness on webR (prefix them with your package
  name). Two R packages whose library targets have the same name can
  still collide. The scaffold derives the target name from the R package
  name. When copying a template, check the `[lib] name` in `Cargo.toml`, or
  `[package] name` if no library name is set.

  Run `minirextendr::miniextendr_doctor(webr = TRUE)` after a native install
  to check the registered `.Call` names in `src/rust/wasm_registry.rs`
  (#1312). For `my.pkg`, it accepts `C_my_pkg_` and `my_pkg_` as prefixes.
  A warning about `C_add` or `C_rust_add` points to a possible collision.
  A matching prefix cannot guarantee uniqueness across packages. The
  check skips a missing or unreadable table. Reinstall after changing
  Rust code, features or the library name to refresh the snapshot.

  On wasm, Rust calls the runtime initialization and registration
  functions directly. R's per-package C-callable table stores the addresses
  of `mx_wrap`, `mx_get` and `mx_query` (#1310).
- **`linkme` does not support `wasm32-*` targets.** `linkme-impl` emits a
  `unsupported_platform` compile error for any `target_os` outside its
  whitelist. miniextendr leans on `linkme::distributed_slice` for runtime
  registration of `R_CallMethodDef`s, ALTREP class init, and trait dispatch
  tables; on WASM that's replaced by a host-generated `wasm_registry.rs`
  that pre-bakes the same registrations at build time. Cross-crate trait
  dispatch on WASM is the remaining follow-up, tracked in #495.
- **No host execution of WASM during install.** `--no-test-load` and
  `--no-staged-install` are mandatory. Anything that loads the side-module
  on the host (e.g. `dyn.load`-based wrapper-gen) is gated off via
  `IS_WASM_INSTALL`; R wrappers and `wasm_registry.rs` are pre-generated
  by Phase 1's native build and shipped through into Phase 2's source tree.
- **`RUSTFLAGS` for the side-module** are set by `rpkg/configure.ac`'s
  `is_wasm_install` branch (and mirrored into the minirextendr templates):
  `-Zdefault-visibility=hidden` (#494). This flag is load-bearing, not
  cosmetic: webR links the Rust staticlib into a `-s SIDE_MODULE=1` shared
  object, and without hidden default visibility the staticlib exports ~3000
  mangled stdlib/dep symbols into the side-module's EXPORT table. webR's
  JS-side `dyn.load` then fails with `TypeError: Cannot read properties of
  undefined` on the pinned emcc, or with a hard `emcc: error: invalid export name`
  on emcc 4.0.8+. Hiding symbols by default leaves only the `#[no_mangle]
  extern "C"` entry points exported. This is `savvy`'s approach
  (yutannihilation/savvy#372), endorsed by webR's maintainer
  (r-wasm/webr#532). Note `-s SIDE_MODULE=1` is an emcc *link* flag supplied
  by `webr-vars.mk`, not a `RUSTFLAG`, because the staticlib is a `cargo build
  --lib` archive cargo never links. (`-C relocation-model=pic` was set here
  too until #745: PR #749 proved the link succeeds without it and tier-3
  confirmed the runtime load is unaffected. wasm32-unknown-emscripten is
  position-independent by default, so the flag was a no-op.)
- **`blas-lapack` needs webR's wasm BLAS/LAPACK in `PKG_LIBS`.** The
  package's `$(LAPACK_LIBS) $(BLAS_LIBS) $(FLIBS)` line resolves from the
  install's `R_MAKEVARS_USER`. webR's `packages/webr-vars.mk` overrides
  `FLIBS` (flang's `libFortranRuntime.a`) but leaves `BLAS_LIBS` /
  `LAPACK_LIBS` at the host R's native libraries, which `wasm-ld` rejects as
  "unknown file type". `rwasm`'s `webr-vars.mk` points them at
  `/opt/webr/wasm/R-<ver>/lib/R/lib/libR{blas,lapack}.so`; Phase 2 of the
  webR workflow (and `tests/webr-smoke.sh`) does the same with a wrapper
  makefile that includes webr-vars.mk and adds two `override` lines. The
  wasm libraries of webR 0.6.0 export every routine `sys` declares with the
  same parameters, the hidden CHARACTER lengths included (`dgemm_` has 15
  `i32` parameters: 13 arguments and two lengths). See
  [LINKING.md](LINKING.md#blas-and-lapack-blas-lapack).

## Running a webR session in Node (the two-bundle gotcha)

webR's esbuild config emits **two** bundles and only one runs in Node:

| Bundle | Path | Runtime |
|---|---|---|
| **browser** | `/opt/webr/dist/webr.mjs` | browser only. It stubs out `fs`/`worker_threads`/`url` via `blankImportPlugin` and *crashes in Node* |
| **Node** | `/opt/webr/src/dist/{webr.mjs,webr.cjs}` | Node. The `.mjs` carries a `__dirname`/`__filename`/`createRequire` banner |

So the Node runner imports the **Node** bundle, with **no** `baseUrl`:

```js
import { WebR } from "file:///opt/webr/src/dist/webr.mjs";
const webR = new WebR({ interactive: false });   // NO file:// baseUrl
```

Two non-obvious constraints:

1. **The image deletes `src/dist` and `src/node_modules`** (its Dockerfile runs
   `make clean` to shrink the published image, see `.webr/Dockerfile`). You must
   **rebuild the Node bundle first**: `cd /opt/webr/src && make
   /opt/webr/src/dist/webr.mjs`. That target chains `npm ci` →
   `webR/config.ts` (sed from `.in`) → `npm run build` (tsc + esbuild) → an
   asset-copy of `R.wasm`/`R.js`/`vfs`/`webr-worker.js` out of
   `/opt/webr/dist` into `/opt/webr/src/dist`, so the bundle resolves all
   runtime assets via its own `__dirname` and needs no `baseUrl` (~20s on
   a warm runner).
2. **Do NOT set a `file://` baseUrl.** Node 18+'s `new Worker(string)` rejects
   `file://` URL strings with `ERR_WORKER_PATH`, so the bundle crashes at init
   while building the `webr-worker.js` worker path. (This is the trap the old
   `import { WebR } from "file:///opt/webr/dist/webr.mjs"` + `baseUrl` advice
   walked straight into, because that import loaded the *browser* bundle, which can't run
   in Node at all.)

`tests/webr-node-smoke/smoke.mjs` (CI tier-3) is the worked reference; its
header comment is the source of truth for the bundle layout. The Node process
must `webR.close()` (terminates the worker) and call `process.exit()` in a
top-level `.finally()`. Otherwise the worker keeps Node's event loop alive and
the run hangs until the watchdog `timeout` kills it (exit 124, see
`reviews/2026-05-29-tier3-webr-node-smoke-exit-hang.md`).

### R expression limit in a smoke test

A fresh Node session with webR 0.6.0 starts with
`getOption("expressions")` equal to 400. R uses this option to limit nested
expression evaluation. A deeply recursive call can reach it and report
`evaluation nested too deeply`. Raising it also allows more recursion on the
WebAssembly runtime's limited stack.

If a downstream test needs a reproducible limit, set it in the test session
after initialization and before loading the package.

```js
await webR.init();
await webR.evalRVoid("options(expressions = 400)");
await webR.evalRVoid("library(mypkg)");
```

A package's `.onLoad()` runs inside its caller's R session. Setting the limit
there would change it for every other package in that session too.

## Dependencies and webR

The wasm `R CMD INSTALL` finishes with a lazy-load / byte-compile step that
spawns a *host* R whose `.libPaths()` points into the wasm library tree (see
"Two R installations" above). If your package's `NAMESPACE` eagerly imports
a **compiled** package (`importFrom(somePkg, …)` or `import(somePkg)` where
`somePkg` ships a `.so`), that step calls `loadNamespace(somePkg)`, the host
R tries to `dyn.load` the wasm-built `somePkg.so`, and dies:

```
unable to load shared object '.../somePkg.so': invalid ELF header
```

This is the same host-R-loads-a-wasm-object failure that bites webR's own
base packages, which the build handles by installing to an empty temp library (the
`install-to-temp-lib` pattern; see tier 2 / #491 / #744). The difference is
the *trigger*: #491/#744 are about webR's own base-package `.so`s, whereas
this failure is driven by *your package's own declared imports*, so the
framework can't paper over it for you.

### Why `--no-byte-compile` alone doesn't save you

Both the wasm-install scripts and CI pass `--no-byte-compile` (see
`tests/webr-smoke.sh` and `.github/workflows/webr.yml`, mirroring rwasm's
flag set). That suppresses the *byte-compile* half of the cascade, but the
lazy-load step that materialises the namespace still runs `loadNamespace()`
for everything in your `Imports`/`Depends` namespace-load graph. Skipping
byte-compilation does **not** prune your declared imports, so an
`importFrom` of a compiled package still reaches for its `.so`. The only
robust fix is to keep the compiled dependency out of the namespace-load graph
entirely, as the guidance below describes.

**Guidance:**

- **Pure-R dependencies** (withr, …) are safe to `importFrom`, since they have no
  `.so` for the host R to choke on. But "pure R" must hold for the *whole*
  `Depends`/`Imports` graph, not just the package itself, and verify before
  assuming: many common utility packages are compiled despite their pure-R
  reputation. rlang, cli, glue, fs, and purrr are all
  `NeedsCompilation: yes` and ship a `libs/` directory, and lifecycle (itself
  pure R) hard-imports compiled cli + rlang (verified 2026-06). Check the
  installed package for `libs/` or read `NeedsCompilation` from its
  `DESCRIPTION`, or just run the lint below, which walks the graph for you.
- **Compiled or heavy dependencies you only need at runtime** (Shiny, DBI
  backends, data.table, …) belong in `Suggests`, not `Imports`. Call them
  with `pkg::fn()` behind a `requireNamespace()` guard. That keeps them out
  of the namespace-load graph, so the wasm install's lazy-load never reaches
  for their `.so`. (Pure-R umbrellas count too: shiny itself has no `.so`,
  but two of its hard Imports, httpuv and later, do.)
- **If you control the wasm build environment**, a third option is to make
  *native* copies of every compiled namespace import reachable by the host R
  during the wasm `R CMD INSTALL`. The lazy-load sub-R then resolves the
  native `.so`, never a wasm one. This is how rpkg itself gets away with
  hard-importing compiled cli/vctrs: tier 2 pre-installs native copies into
  a shared `R_LIBS_USER` before the wasm install. It does **not** help for
  builds you don't control (rwasm / repo.r-wasm.org). For those, keep compiled
  deps out of the namespace-load graph as above.

This mirrors what a downstream package did (moved its Shiny stack to
`Suggests` + `::`). Documented under #752; the lint is
`minirextendr::miniextendr_webr_import_lint()` (also reachable as
`miniextendr_doctor(webr = TRUE)`, #925). It statically probes each
namespace-level import (the `libs/` dir or `NeedsCompilation` field of the
installed copy, recursing through pure-R umbrellas' `Depends`/`Imports`)
and falls back to a curated known-compiled list for dependencies that are
not installed locally. No `loadNamespace()`, no network.

### S7 1.0.0 and webR's default repository (#2417)

A package with S7 classes imports `S7 (>= 1.0.0)` (#2386). Examples are rpkg
and whatever `minirextendr::use_s7()` writes. repo.r-wasm.org, webR's default
repository, still serves S7 0.2.2 (`upstream/webr-580-repo-lags-cran-s7.md`),
so in a session on default settings the package fails to load:

```
namespace 'S7' 0.2.2 is being loaded, but >= 1.0.0 is required
```

Name cran.r-universe.dev, which builds wasm binaries of current CRAN
releases, ahead of webR's default repository:

```r
webr::install(pkgs, repos = c("https://cran.r-universe.dev", "https://repo.r-wasm.org"))
```

In JavaScript the same list goes in `webR.installPackages(pkgs, { repos: [...] })`, as
`tests/webr-node-smoke/smoke.mjs` does.

- **Order of installs.** `webr::install()` skips a package that is
  already installed, without comparing versions, so S7 has to come from this
  list before 0.2.2 lands in the library.
- **Which version wins.** Where both repositories carry a package,
  `available.packages()` keeps the later version.

The floor stays at 1.0.0 on purpose. S7 objects take their format from the S7
present when the package is *built*, which for a wasm binary is the build
host's native copy (see "Two R installations" above). A package built with S7
1.0.0 and loaded on 0.2.2 half-works: `S7::method()` on a generated generic
fails with `Can't find property <S7_generic>@dispatch_args`. The floor turns
that into a clean refusal to load. Keep the host's S7 at 1.0.0 or later too.

## GitHub Actions for your monorepo

Run `minirextendr::use_webr_workflow()` at the workspace root and commit
`.github/workflows/webr.yml`. Set `rpkg_subdir` for nested bindings and
`crate_name` to choose between library packages in a virtual workspace.

The workflow checks your core Rust library for `wasm32-unknown-emscripten`
on pull requests. Add the `webr` label, push to `main` or dispatch the
workflow manually to run the full build in the public webR container.
The native install writes the registry and R wrappers. The same container
cross-compiles the package and loads it in a fresh Node session.

The smoke test installs non-base Imports and Depends from the wasm
repositories. If you have `tests/testthat`, it also installs testthat
and runs the suite against the installed package with `NOT_CRAN=true`.
Test failures fail the job. Add any extra system libraries or test-only
dependencies your package needs to the workflow.

On the weekly schedule, `v*` release tags and manual runs, miniextendr's
own CI scaffolds a fresh `mxmono` package and runs the generated workflow's
native install, wasm install and Node smoke steps. The smoke test checks
`mxmono::add()` with testthat.

## CI

`.github/workflows/webr.yml` runs three tiers plus two scaffold legs (#1259
standalone, #1271 monorepo) and a monorepo-template wasm check
(`monorepo-wasm-check`, see below). The weekly schedule, `v*` tags and
manual dispatch run all jobs. Matching pushes to `main` run `pin-lockstep`,
tier 1 and `monorepo-wasm-check`. Matching PRs always run `pin-lockstep`
and need the `webr` label for the rest. A run reads the labels when it
starts. Adding `webr` later re-runs the PR's run if it skipped those jobs,
and removing it cancels them and re-runs the run without them (`pr-labels.yml`). The path filter for branch pushes
and PRs covers
`miniextendr-api/**`, `miniextendr-macros/**`, `miniextendr-engine/**`,
`miniextendr-lint/**`, `rpkg/**`, `minirextendr/**`, `tests/cross-package/**`,
`tests/webr-node-smoke/**`, `tests/webr-smoke.sh`, `Cargo.{toml,lock}`,
`Dockerfile.webr`, `Dockerfile.webr-arm64`, and `.github/workflows/webr.yml`.

**Tier 1** runs `cargo check --target wasm32-unknown-emscripten` for
`miniextendr-api` and the two cross-package stub crates (#493). It catches
cfg-gating regressions and macro-emission bugs that fail to compile on
wasm32. Tiers 2 and 3 catch link errors and runtime issues.

Tier 1 needs no R on the runner: `link_to_r()` in `miniextendr-api/build.rs`
(and its `miniextendr-engine` sibling) skips libR resolution when
`CARGO_CFG_TARGET_ARCH` is `wasm32` (#482). The `rpkg/src/rust` cargo check
is still absent from tier 1 for a different reason: `rpkg/configure` invokes
`Rscript` directly for feature detection and the bare-ubuntu runner has no R
installed. Tier 2 exercises the full rpkg install path inside the webR
container instead.

**Tier 2 + 3** run as a single `webr-install` job inside the webR container
(`ghcr.io/a2-ai/webr-mirror`, a digest-preserved mirror of
`ghcr.io/r-wasm/webr`; see #496 / `.github/workflows/mirror-webr.yml`).
The job runs the same three phases as the local smoke: Phase 1 (native
install regenerates `wasm_registry.rs`), Phase 2 (emcc wasm install →
`/tmp/wasm-lib/miniextendr`, the empirical validator for the side-module
`RUSTFLAGS`), then **tier 3**, the Node + webR session
(`tests/webr-node-smoke/smoke.mjs`) that NODEFS-mounts the wasm install,
installs the package's Imports from `cran.r-universe.dev` and `repo.r-wasm.org`, and drives
`library(miniextendr)`. Tier 2 only proves the side-module *links*; tier 3
is what proves it *loads* in a real webR runtime. Each tier-3 run also tests
scalar conversions and wrapper visibility against the installed wasm package.
A manual dispatch accepts a `testthat_filter` regex, including `.*` for all
test files. The runner reports file names and final assertion counts (#2377).

The same job also runs a **scaffold leg** (#1259): it installs minirextendr
from the checkout, scaffolds a fresh end-user package with
`create_miniextendr_package()`, points the scaffold's framework git deps at
the checkout via `use_local_miniextendr()` (the `.miniextendr-local` marker →
`[patch."https://github.com/A2-ai/miniextendr"]` in the generated
`.cargo/config.toml`), and repeats the native→wasm two-step install on it,
in this order: a native `R CMD INSTALL` (wrapper-gen writes the scaffold's
`wasm_registry.rs`), a `roxygen2::roxygenise()` pass + reinstall (the
scaffolded `NAMESPACE` is a stub until the documented `document()` step
runs), then the `CC=emcc` install into the same `/tmp/wasm-lib`. Tier 3 then
loads the scaffolded package alongside miniextendr (`SMOKE_SCAFFOLD_PKG`) and
calls the template's stock functions `add()` / `hello()`. rpkg also exports an
`add`, and that collision is now **intentional coverage**: since #1273 the
generated wrapper symbols are crate-prefixed (`C_mxsmoke_add` vs
`C_miniextendr_add`), so both packages loaded into one shared-GOT webR session
must dispatch to their own implementations. `mxsmoke::add(2, 3)` returns `5`
via mxsmoke's own f64 path while miniextendr's i32 `add` keeps working. Before
#1273 the leg had to rename the scaffold's stock fns to dodge the first-loaded
module's symbol winning the GOT. This is the only CI
coverage of the **template** copies of the wasm branches in `configure.ac` /
`Makevars.in` / `build.rs` (`minirextendr/inst/templates/rpkg/`). Before it,
a template-only regression could only surface for end users.

The smoke also adds a raising guard to the temporary `mxsmoke` scaffold
(#1808). The guard raises `arg_error!` inside `with_r_unwind_protect_or_raise`,
so Rust has to resolve the package's `conversion_error_class` from the
registry. Native R and webR both check that `mxsmoke_error_argument` and
`mxsmoke_error` precede the standard error classes in order, the condition
carries the expected kind, parameter and message, and a valid call still
works. These checks gate the smoke even when the testthat pass is disabled.

Before loading the packages, the smoke compares the exports in their linked
side modules. Repeated `C_`, `mx_` or `miniextendr_` exports fail the check,
except for the archive anchors. The C stub's `miniextendr_anchor` points
to the empty `miniextendr_force_link` function to pull the package archive
member into the link. The hosted job saves
the export count for each package and every shared export with its owners
and WebAssembly kinds in the `webr-export-inventory` JSON artifact (#1310).
Built-in ALTREP registrations must be absent from the export tables. Each
package’s snapshot refers to those functions by their Rust module paths.
Once both packages are loaded, the smoke creates a built-in `Vec<i32>`
ALTREP vector in each. It checks that only the scaffold's vector inherits
its `Vec_i32` class and that both vectors retain their values. It repeats
the checks after an R serialization round trip to exercise class lookup
by package name.

The **monorepo template** tree (`minirextendr/inst/templates/monorepo/rpkg/`)
carries its own copies of the same wasm branches and gets two-tier coverage
(#1271). On labeled PRs, the `monorepo-wasm-check` job scaffolds a fresh
monorepo with `create_miniextendr_monorepo()`, runs one native
`R CMD INSTALL` (to regenerate `wasm_registry.rs`, since the wasm build hard-fails
on a missing/stub copy), then `cargo check --target wasm32-unknown-emscripten`
on the scaffolded rpkg crate: no emcc link, no webR container, but it covers
the template `build.rs`/cfg-gating drift class. On the weekly schedule,
`v*` tags and manual dispatch, `webr-install` additionally runs the full
**monorepo scaffold leg**: the same native → roxygenise → native → `CC=emcc`
sequence installs the monorepo scaffold `mxmono` into the same `/tmp/wasm-lib`.
Its stock `add()` and `hello()` extend the intentional #1273 collision to a
third package. The R-facing library target `mxmono` generates `C_mxmono_add`.
The workspace library `mxmono-core` is a dependency. Tier 3 loads `mxmono`
alongside `miniextendr` and `mxsmoke` (`SMOKE_SCAFFOLD_PKG` is a comma-separated
list). Local smoke parity for
both legs is `tests/webr-smoke.sh --scaffold` (#1270, above).

## See also

- Issue #470 is the umbrella tracking issue for webR/WASM support.
- Issue #495 covers cross-crate trait dispatch, #752 the dependency guidance
  (this section), and #925 the lint for `importFrom` of compiled deps
  (`miniextendr_webr_import_lint()`, shipped).
  #788 added the arm64-native dev image (`Dockerfile.webr-arm64` + the
  `docker-webr-arm64-*` just recipes + the `WEBR_ARM64=1` smoke path;
  checked on Apple Silicon in #1254, see its checklist), and #1255 the
  informational testthat-under-wasm pass (`SMOKE_TESTTHAT=1`, shipped).
- Issues #491 / #744 cover the base-package variant of the host-R-loads-a-wasm-
  object failure, solved via the install-to-temp-lib pattern (the dependency
  guidance above is the consumer-package-imports variant of the same failure).
- `tests/webr-node-smoke/smoke.mjs` is the CI tier-3 Node runner (single source
  of truth for the runtime smoke; `tests/webr-smoke.sh` Phase 3 invokes it).
- `tests/webr-smoke.sh` is the local end-to-end smoke runner. It mirrors the green
  `webr.yml` tier-2/3 job step-for-step (Phase 2 → `/tmp/wasm-lib`, Phase 3 →
  `make` the Node bundle, then run `smoke.mjs`), including the CI-only
  scaffold leg behind `--scaffold` / `WEBR_SCAFFOLD=1` (#1270, off by
  default). Every phase runs in one container (#1290). The default (amd64)
  image runs under Rosetta on Apple Silicon, and a step that hits the
  Rosetta trap is rerun once (`tests/webr-smoke-retry.sh`, #1254);
  `WEBR_ARM64=1` selects the `Dockerfile.webr-arm64` native-arm64 path
  (#788).
- `Dockerfile.webr-arm64` is the native-arm64 dev image (#788, validated in
  #1254): amd64 sysroot donor +
  `emscripten/emsdk:5.0.7-arm64` + native arm64 Rust/R. See
  "arm64-native dev image" above for the validation checklist.
- `.webr/` holds a vendored clone of the webR repo for offline reference.
- `.webr/Dockerfile` is the upstream Rust toolchain install we inherit.
- `.webr/packages/webr-vars.mk` is the Makevars override webR uses for
  every R package install under WASM.
