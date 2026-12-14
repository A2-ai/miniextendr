# Releasing miniextendr
<!-- maintainer-only -->

Use this checklist for the framework's R package (`rpkg`) and the
`miniextendr` CLI. We publish a Git tag and attach a vendored R source
tarball to the GitHub release. See the [installation instructions](../docs/RELEASING.md)
for users and the [downstream release workflow](../docs/RELEASE_WORKFLOW.md)
for authors of scaffolded packages.

## Version bumping

From a clean checkout, bump the release version on a branch. The commands
here use `0.2.0` as an example. Substitute the intended version throughout.

```bash
just bump-version 0.2.0
```

`scripts/bump-version.sh` updates the root workspace version (inherited
by the CLI), `rpkg/DESCRIPTION`, `minirextendr/DESCRIPTION`, the two
cross-package fixture descriptions and `tests/cross-package/shared-traits/Cargo.toml`.
Review the diff, commit the bump and land it on `main` through a pull request.

## Release checklist

Check every applicable [release gate](../docs/MAINTAINER.md#ci-and-release-gates)
on the exact merged commit before tagging. Check the run results directly
while branch protection is pending
([#1391](https://github.com/A2-ai/miniextendr/issues/1391)).

1. **Pin the merged commit to a branch.** A rebase or squash can change
   the commit ID. Fetch `main`, check that its tip is the merged version
   bump and push that exact revision. Replace `vX.Y.Z` with the release tag
   throughout the checklist.

   ```bash
   git fetch origin
   sha=$(git rev-parse origin/main)   # the bump commit, the commit you will tag
   git show --stat "$sha"
   git push origin "$sha:refs/heads/release/vX.Y.Z"
   ```

2. **Dispatch the release runs on that branch.** A dispatched `ci.yml` run
   skips the path filter and includes the oldrel and devel legs, heap-check
   rounds, both macOS architectures, feature runtime legs and standalone
   round-trip, plus all six GC-stress shards. Feature combos and Windows skip.

   ```bash
   gh workflow run ci.yml --ref release/vX.Y.Z
   gh workflow run webr.yml --ref release/vX.Y.Z               # webR-covered paths changed
   gh workflow run gctorture-nightly.yml --ref release/vX.Y.Z  # runtime-sensitive code changed
   ```

3. **Check that every run tested `$sha` and passed.** `CI Success` must be
   green. Verify both macOS rows, the feature runtime legs and the round-trip
   separately. The gctorture sweep has six shards with a 300-minute timeout.
   Some have hit that limit (#1751). A timeout leaves validation outstanding.

   ```bash
   gh run list --commit "$sha" --event workflow_dispatch --json workflowName,status,conclusion,url
   ```

4. **Run the local checks at `$sha`.** `just r-cmd-check` builds the vendored
   tarball and checks it. Run `just check-features` when feature selection
   changed, since CI runs it only on the weekly schedule. Miri is
   informational, but review its latest report.

   ```bash
   just r-cmd-check
   just check-features
   gh run list --workflow miri-nightly.yml --limit 1
   ```

5. **Tag `$sha` and push the tag**, then delete the release branch.

   ```bash
   git tag -a vX.Y.Z -m "vX.Y.Z" "$sha"
   git push origin vX.Y.Z
   git push origin --delete release/vX.Y.Z
   ```

   The tag push runs `ci.yml` once more, without the macOS, feature runtime and
   round-trip jobs. Its CRAN-like check uploads the checked, vendored source
   tarball as the `miniextendr-source-package` artifact. That tarball is for
   native installs only (the job does not regenerate the wasm registry), so
   build the [vendored release tarball](#vendored-release-tarball)
   from the tag before attaching it to the release.

6. **Record the evidence.** Put `$sha` and the run URLs in the release notes.
   While Windows support is deferred (#1654), state that the release has no
   Windows gate. The full release-path audit on every platform (vendoring,
   the built-tarball check, a clean-machine install and a scaffolded package)
   has not been run yet (#1335).

## Releasing the CLI

The `miniextendr-cli` crate builds the `miniextendr` binary from crates.io
dependencies. Pushing the tag makes it installable directly from Git.
There is no crates.io publication step. Test the default build locally
with `cargo install --path miniextendr-cli`. For contributor commands,
`just cli-install` adds `--features dev`.

## Releasing rpkg

### GitHub source installs

A GitHub source install starts with the repository archive. For a build
through `pkgbuild`, `Config/build/bootstrap: TRUE` runs `rpkg/bootstrap.R`
before the R package is copied. The bootstrap stages only path dependencies
outside the package. For those, `tools/dev-bootstrap.R` uses `cargo package`
and places the result under `src/rust/vendor/`. The exemplar's `satellite`
already lives inside the package.

A configure run with the full repository available detects the framework
siblings through `miniextendr-api/Cargo.toml` and patches Cargo to use them,
even when the checkout has no `.git` directory. For the package directory
alone, see [standalone source resolution](#standalone-source-resolution).
Registry and Git dependencies may require network access. Neither bootstrap
nor a plain `devtools::build()` vendors the dependencies.

### Vendored release tarball

Build the release archive from a clean checkout of the tag with
`cargo-revendor` on `PATH` (`just revendor-install`).

```bash
just r-cmd-build
```

The recipe runs a native install to regenerate the R wrappers and
`wasm_registry.rs`, then `just vendor` and `R CMD build`. The native-only
CI artifact does not regenerate the wasm registry. Vendoring writes
`inst/vendor.tar.xz` and checks that all three framework crates came
from the local workspace (#876). The build restores the original manifest,
lockfile, pre-freeze snapshot, vendor directory and archive on exit.

On install, `configure` detects `inst/vendor.tar.xz` and uses the archive's
`vendor/.cargo-config.toml` to resolve dependencies offline. The installer
does not need `cargo-revendor`. Verify the archive before attaching it.

```bash
tar -tzf miniextendr_0.2.0.tar.gz | grep '^miniextendr/inst/vendor.tar.xz$'
```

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

Attach the verified `miniextendr_0.2.0.tar.gz` to the GitHub release.
For a macOS runner, match the SDK and Rust toolchain ABI to CRAN's R.
`configure.ac` derives `MACOSX_DEPLOYMENT_TARGET` per install. See
[release workflow gotchas 5 and 6](../docs/RELEASE_WORKFLOW.md#gotcha-5-macos-sdk-and-deployment-target-must-match-cran).

## Standalone source resolution

For a standalone **source** copy, export a published tag to a new directory
outside any miniextendr checkout. This maintainer recipe reads the committed
package at the tag, even with local edits in the working tree.

```bash
just standalone-rpkg vX.Y.Z ../miniextendr-X.Y.Z
```

The exported manifest pins the API and lint dependencies to the tag's full
commit ID. Cargo resolves the macros crate from that same revision and
updates the exported lock. Regenerating this lock still selects all three
framework crates at that commit. Cargo needs network access unless the
dependencies are already cached. The export is for native source installs.

A plain copy of `rpkg` has a bare Git URL in its manifest. Its checked-in
lock can predate the release, and regenerating it can select a newer commit.
For an offline install use the [vendored release tarball](#vendored-release-tarball).
