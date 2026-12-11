# Releasing miniextendr

How to cut a tagged release of the two shippable artifacts, the **`miniextendr`
CLI** (a Rust binary) and **`rpkg`** (the R package, which installs as
`library(miniextendr)`). There is no release-automation workflow today; releases
are manual tag-and-push. This document is the recipe.

> Not to be confused with [`RELEASE_WORKFLOW.md`](RELEASE_WORKFLOW.md), which
> is about the CI workflow *downstream consumers* scaffold
> (`minirextendr::use_release_workflow()`), not about releasing miniextendr
> itself.

## Release gates

A release commit is tagged only after it passes the release column of the
[CI and release gates](MAINTAINER.md#ci-and-release-gates) on that exact
commit. The [release checklist](MAINTAINER.md#release-checklist) walks through
it and ends with the tag commands. GitHub enforces none of this; nothing is a
required check on `main` yet (#1391).

## Version bumping

One script bumps every version-bearing file in lockstep:

```bash
just bump-version 0.2.0        # or: bash scripts/bump-version.sh 0.2.0
```

It updates `[workspace.package].version` in the root `Cargo.toml` (which the CLI
inherits via `version.workspace = true`) and the `Version:` field of every
DESCRIPTION (`rpkg`, `minirextendr`, the cross-package test fixtures). Commit the
result on a branch and land it on `main` through a pull request. Tag the merged
commit only after the release gates pass on it; the release checklist ends with
the tag commands.

## Releasing the CLI

The CLI is a plain binary crate (`[[bin]] name = "miniextendr"`). Its only
dependencies are crates.io packages. It does **not** depend on
`miniextendr-api`/`-macros`, so it has no vendoring or git-pin entanglement.

Once the tag is pushed, users install straight from it, with no crates.io publish
and no CI infrastructure:

```bash
cargo install --git https://github.com/A2-ai/miniextendr --tag v0.2.0 miniextendr-cli
# add --features dev for the contributor-only `dev` subcommands
```

`cargo install --path miniextendr-cli` (or `just cli-install`) remains the
from-checkout path for local development.

> crates.io publishing is not set up. The crate carries no `publish = false`, so
> it *could* be published, but the git-tag install above covers distribution
> without it.

## Releasing rpkg

`rpkg` ships in **two modes**, and they behave differently. Both start from the
pushed tag above.

### Mode A — GitHub source install (`remotes`/`pak`/`devtools`)

```r
remotes::install_github("A2-ai/miniextendr", subdir = "rpkg", ref = "v0.2.0")
# pak::pak("A2-ai/miniextendr/rpkg@v0.2.0")
```

`remotes` downloads the **whole-repo** zipball (no `.git`), so the framework
crates (`miniextendr-api`, `-lint`, `-macros`) travel along as sibling
directories, and builds it via `pkgbuild`. Because DESCRIPTION sets
`Config/build/bootstrap: TRUE`, `pkgbuild` runs `rpkg/bootstrap.R` first.

On the default `build = TRUE` path, `pkgbuild` runs `bootstrap.R`, which never
vendors. Only a path dependency **outside the package** (`path = "../…"`, which
a staged/git install would strand) needs work: `tools/dev-bootstrap.R` stages
those crates under `src/rust/vendor/` with `cargo package` (#1580), and registry
and git dependencies resolve over the network. A package whose path
dependencies all live inside it (the exemplar's `satellite`) or that has none
(the typical scaffold) falls through to a plain source build (configure's
`[patch]` for the framework siblings, or cargo fetching the git URL).
`cargo-revendor` is never involved.

In a full-repository source checkout, configure looks for
`miniextendr-api/Cargo.toml` in the parent directories. When it finds the
framework siblings, its Cargo patch selects their code at the checked-out
revision. This also works in a full-repository archive without a `.git`
directory. For a build from the package directory alone, see
[Standalone source resolution](#standalone-source-resolution).

**Prerequisites:** Rust toolchain (`SystemRequirements: Cargo, rustc >= 1.88`)
and network access. `cargo-revendor` is not needed.
`autoconf` is **not** needed, because `configure` is committed.

### Mode B — released vendored tarball (reproducible, offline, CRAN-shaped)

This is the recommended release artifact. Vendoring is an explicit step that
only the release build runs; `devtools::build()` alone produces a Mode A
(source-mode) tarball.

```bash
just r-cmd-build               # → miniextendr_0.2.0.tar.gz, vendored
```

`just r-cmd-build` (and `just r-cmd-check`) run `just vendor` first, which
writes `inst/vendor.tar.xz` with `cargo-revendor` and asserts that the
framework crates were vendored from the local workspace rather than git@main
(#876). The recipe removes the archive and restores the committed `Cargo.lock`
when it exits. A scaffolded package does the same with
`minirextendr::miniextendr_build_tarball()`. This needs `cargo-revendor` on
PATH. Before attaching a tarball, confirm it contains `inst/vendor.tar.xz`
(`tar -tzf … | grep inst/vendor.tar.xz`).

Attach the resulting `miniextendr_0.2.0.tar.gz` to a GitHub Release. Users install
it offline and reproducibly:

```r
install.packages("miniextendr_0.2.0.tar.gz", repos = NULL, type = "source")
# remotes::install_url(".../releases/download/v0.2.0/miniextendr_0.2.0.tar.gz")
```

At install, `configure` detects `inst/vendor.tar.xz`, the **single latch**, and
switches to tarball mode: offline build from `vendored-sources`, no network, no
`cargo-revendor`.

To verify a release, compare the three framework sources in the **built
tarball's** lockfile with the commit of the release tag. The vendor step
copies the framework from the local checkout and stamps that commit in the
lockfile it ships alongside the vendor archive. Run the build from a clean
checkout of the tag so the recorded revision describes those sources.

```bash
archive=miniextendr_0.2.0.tar.gz
git rev-parse 'v0.2.0^{commit}'
tar -xOzf "$archive" miniextendr/src/rust/Cargo.lock |
  awk '/^name = / { pkg = $3 }
       /^source = / && pkg ~ /^"miniextendr-(api|lint|macros)"$/ { print pkg, $3 }'
```

Each of the three source URLs should end in the commit printed by Git.
The tarball carries its dependency sources for offline installation.

> **Building release artifacts on CI** (esp. macOS): the Rust toolchain ABI must
> match CRAN's R, or the `.so` fails to load / trips `--as-cran`. configure bakes
> a per-install `MACOSX_DEPLOYMENT_TARGET` floor into `.cargo/config.toml`
> (configure.ac:520–577), but a release runner should also pin the SDK. See
> [RELEASE_WORKFLOW.md](RELEASE_WORKFLOW.md) Gotchas 5–6. Note also that
> `minirextendr::use_release_workflow(rpkg_subdir = "rpkg")` scaffolds a
> known-good workflow for this exact subdir layout.

## Standalone source resolution

With the `rpkg` directory alone and no vendor archive or framework siblings,
Cargo resolves the framework from Git. The repository's checked-in
`rpkg/src/rust/Cargo.lock` pins a specific commit, which can predate the
release tag. The manifest declares a bare Git URL. Regenerating the lock in
this layout can therefore select a newer framework commit. Install the
release tarball to reproduce the framework sources built for a release.
The standalone manifest pin is tracked in [#1079](https://github.com/A2-ai/miniextendr/issues/1079).
