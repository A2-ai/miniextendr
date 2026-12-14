# Upstream issues we track

Problems whose cause lives in another project but that affect miniextendr or
packages built with it. Tracking them here keeps the upstream state, our
workaround and our own issue in one place, without commenting upstream by
default.

One file per upstream issue, named `<project>-<number>-<slug>.md`, with:

- **Upstream**: link, state, and when it was filed.
- **Our issue**: the miniextendr issue that tracks our side (docs, workaround, version bump).
- **Impact**: what breaks for us or our users, and when.
- **Workaround**: what to do until upstream fixes it.
- **Closes when**: what has to happen upstream and on our side.
- **Last checked**: date and what the upstream issue looked like then. Update it when you re-check.

Remove the file once upstream has fixed it and our side is done.

When the upstream fix is merged but not released, name the file after the
merged pull request, and say in **Closes when** which release we wait for.

## Index

| File | Project | Upstream | State (last checked) |
| --- | --- | --- | --- |
| [`rv-538-local-directory.md`](rv-538-local-directory.md) | A2-ai/rv | #538 | open (2026-12-13) |
| [`sccache-2313-server-keeps-inherited-fds.md`](sccache-2313-server-keeps-inherited-fds.md) | mozilla/sccache | #2313 | open (2026-12-12) |
| [`sccache-2911-gha-retry-outlasts-startup.md`](sccache-2911-gha-retry-outlasts-startup.md) | mozilla/sccache | #3064 (introduced by #2911) | fixed in v0.20.1, CI still pins v0.20.0 with `SCCACHE_SKIP_CACHE_CHECK` (2026-12-12) |
| [`serde-1682-content-no-128-bit-integers.md`](serde-1682-content-no-128-bit-integers.md) | serde-rs/serde | #1682, #2230 | open in 1.0.230 (2026-12-12) |
| [`webr-580-repo-lags-cran-s7.md`](webr-580-repo-lags-cran-s7.md) | r-wasm/webr | #580, #625 (cadence) | R 4.6 binaries have S7 0.2.2 on repo.r-wasm.org and 1.0.1 on cran.r-universe.dev (2026-12-12) |
