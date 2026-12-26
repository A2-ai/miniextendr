// Tier-3 webR Node smoke runner (closes #492).
//
// Boots a webR Node session inside the upstream/mirrored webR base image
// (see Dockerfile.webr's WEBR_BASE), NODEFS-mounts the wasm install
// produced by tier-2 (Phase 2 of `tests/webr-smoke.sh` / the
// `webr-install` GHA job), then drives `library(miniextendr)` to prove
// the side-module actually loads in a real webR runtime, not just at the
// emcc link step.
//
// Expected layout when this script runs:
//   /tmp/wasm-lib/miniextendr/      ← tier-2 R CMD INSTALL output
//   /opt/webr/src/dist/webr.mjs     ← Node-targeted webR bundle (loaded here)
//   /opt/webr/src/dist/R.wasm       ← R runtime + workers + vfs
//   /opt/webr/src/dist/webr-worker.js
//   /opt/webr/src/dist/vfs/
//
// webR's esbuild config (.webr/src/esbuild.ts) emits two distinct
// bundles: a *browser* one at /opt/webr/dist/webr.mjs (which stubs out
// `fs`/`worker_threads`/`url`/etc and can't run in Node), and a *Node*
// one at /opt/webr/src/dist/webr.{cjs,mjs} (the .mjs has a banner
// defining __dirname/__filename/createRequire so the ESM build works in
// Node). The image's Dockerfile wipes both `src/node_modules` and
// `src/dist`; the CI workflow rebuilds them via the upstream Makefile
// `$(PKG_DIST)/webr.mjs` target, which also copies R.wasm/R.js/vfs/
// webr-worker.js out of /opt/webr/dist into /opt/webr/src/dist so the
// bundle resolves all runtime assets via its own __dirname — no
// `baseUrl` override needed. (And we MUST NOT set a `file://` baseUrl:
// Node 18+'s `new Worker(string)` rejects file:// URL strings with
// ERR_WORKER_PATH, so the bundle would crash at init building the
// webr-worker.js worker path off such a baseUrl.)
//
// Hard miniextendr Imports are derived from rpkg/DESCRIPTION (minus base-R
// packages) and fetched from WASM_REPOS via `webR.installPackages` before
// the library load. If the network fetch fails the smoke aborts loudly — we
// cannot prove the side-module is healthy without the deps that its
// NAMESPACE pulls in. (A newly added Import, or a raised minimum version,
// must exist as a wasm binary in one of WASM_REPOS; this runner surfaces
// that requirement automatically.)
//
// Opt-in testthat pass (#1255): when SMOKE_TESTTHAT=1, also NODEFS-mounts
// rpkg/tests and runs the testthat suite against the already-loaded wasm
// install (`load_package = "installed"` — no recompile, no pkgload::load_all,
// just `library()` against what's already attached). This is *informational
// only* — many rpkg tests assume fork/thread/worker semantics that don't hold
// under webR's single-threaded, no-fork interpreter, so red counts here are
// expected and never fail the gate. Only a harness-level error (testthat
// itself won't install, the mount fails, R errors before producing counts)
// sets a non-zero exit code. See docs/WEBR.md.

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { checkPackageExports } from "./package-exports.mjs";

import { WebR } from "file:///opt/webr/src/dist/webr.mjs";

const WASM_LIB_MOUNT = "/wasm-rlib";
const HOST_WASM_LIB = "/tmp/wasm-lib";

// Scaffold leg (#1259, #1271): when set, end-user package(s) freshly
// scaffolded from minirextendr's templates have been wasm-installed into
// HOST_WASM_LIB alongside miniextendr (see the "Scaffold leg" /
// "Monorepo scaffold leg" steps in .github/workflows/webr.yml). Load each and
// drive the template's stock #[miniextendr] functions (add/hello — identical
// in the standalone rpkg and monorepo rpkg templates, kept as-is: their name
// collision with miniextendr's add is intentional, see the #1273 note at the
// loop below). Comma-separated list (#1271) so the monorepo-template package rides
// alongside the standalone one, e.g. SMOKE_SCAFFOLD_PKG=mxsmoke,mxmono.
// Unset/empty → behave exactly as before (e.g. tests/webr-smoke.sh without
// --scaffold).
const SCAFFOLD_PKGS = (process.env.SMOKE_SCAFFOLD_PKG ?? "")
  .split(",")
  .map((s) => s.trim())
  .filter((s) => s.length > 0);

// Informational testthat pass (#1255): opt-in via SMOKE_TESTTHAT=1. The local
// smoke (tests/webr-smoke.sh) defaults it ON; CI selects a bounded subset
// whenever tier 3 runs (#2377). See the header
// comment and informationalTestthat() below for the tolerate-and-report
// semantics.
const SMOKE_TESTTHAT = process.env.SMOKE_TESTTHAT === "1";
// SMOKE_TESTTHAT_FILTER (#1784): regex for testthat's `filter`, matched
// against test file names with the `test-` prefix and `.R` suffix removed.
// Unset or empty runs the whole suite.
const SMOKE_TESTTHAT_FILTER = process.env.SMOKE_TESTTHAT_FILTER ?? "";
const TESTS_MOUNT = "/rpkg-tests";

// The wasm package repositories, as CI's native jobs use the latest CRAN:
// cran.r-universe.dev builds wasm binaries of current CRAN releases, while
// repo.r-wasm.org (webR's default) can lag behind them (S7 0.2.2 there when
// rpkg needs S7 >= 1.0.0). webr::install reads both and, where both have a
// package, takes the higher version.
const WASM_REPOS = ["https://cran.r-universe.dev", "https://repo.r-wasm.org"];

// Base-R packages ship with webR itself — never install them from the repo.
const R_BASE_PKGS = new Set([
  "base", "compiler", "datasets", "graphics", "grDevices", "grid", "methods",
  "parallel", "splines", "stats", "stats4", "tcltk", "tools", "utils",
]);

// Parse the Imports field out of rpkg/DESCRIPTION so there is no hand-synced
// copy of the list here; the tier-2 workflow step derives its native-install
// list from the same file. DCF format: the field's value runs until the next
// line that starts at column 0.
function hardImportsFromDescription() {
  const descPath = join(
    dirname(fileURLToPath(import.meta.url)), "..", "..", "rpkg", "DESCRIPTION",
  );
  const lines = readFileSync(descPath, "utf8").split("\n");
  const start = lines.findIndex((l) => l.startsWith("Imports:"));
  if (start === -1) throw new Error(`No Imports field found in ${descPath}`);
  let field = lines[start].slice("Imports:".length);
  for (let i = start + 1; i < lines.length && /^[ \t]/.test(lines[i]); i++) {
    field += ` ${lines[i]}`;
  }
  const imports = field
    .split(",")
    .map((s) => s.trim().replace(/\s*\(.*\)$/, ""))
    .filter((s) => s.length > 0 && !R_BASE_PKGS.has(s));
  if (imports.length === 0) {
    throw new Error(`Parsed zero non-base Imports from ${descPath}`);
  }
  return imports;
}

const HARD_IMPORTS = hardImportsFromDescription();

function unwrapScalar(rJsResult) {
  if (rJsResult && Array.isArray(rJsResult.values) && rJsResult.values.length > 0) {
    return rJsResult.values[0];
  }
  return String(rJsResult);
}

// Module-scoped so the top-level teardown can terminate webR's worker even
// when main() bails on an error path.
let webR;

async function main() {
  await checkPackageExports(
    HOST_WASM_LIB,
    ["miniextendr", ...SCAFFOLD_PKGS],
    process.env.WEBR_EXPORT_REPORT,
  );

  console.log("[tier3] Initialising webR...");
  webR = new WebR({ interactive: false });
  await webR.init();
  console.log("[tier3] webR initialised.");

  // Mount the tier-2 install output into the webR virtual filesystem.
  // We mount /tmp/wasm-lib directly rather than copying into webR's
  // own wasm library — webR's site lib supplies base packages, and the
  // mounted .libPaths entry only needs to expose `miniextendr` itself.
  await webR.FS.mkdir(WASM_LIB_MOUNT);
  await webR.FS.mount("NODEFS", { root: HOST_WASM_LIB }, WASM_LIB_MOUNT);
  await webR.evalR(`.libPaths(c('${WASM_LIB_MOUNT}', .libPaths()))`);
  console.log(`[tier3] NODEFS-mounted ${HOST_WASM_LIB} -> ${WASM_LIB_MOUNT}.`);

  // Pre-install miniextendr's Imports from the wasm CRAN repositories.
  console.log(`[tier3] Installing Imports from ${WASM_REPOS.join(", ")}: ${HARD_IMPORTS.join(", ")}`);
  try {
    await webR.installPackages(HARD_IMPORTS, { mount: false, quiet: false, repos: WASM_REPOS });
  } catch (e) {
    console.error("[tier3] FAIL: installPackages threw:", e && e.message ? e.message : e);
    process.exitCode = 1;
    return;
  }

  // Sanity-verify each Import resolved (installPackages is best-effort —
  // a 404 on one package wouldn't necessarily throw).
  const missingResult = await webR.evalR(`
    pkgs <- c(${HARD_IMPORTS.map((p) => JSON.stringify(p)).join(", ")})
    paste(setdiff(pkgs, rownames(installed.packages())), collapse=",")
  `);
  const missing = unwrapScalar(await missingResult.toJs());
  if (typeof missing === "string" && missing.length > 0) {
    console.error("[tier3] FAIL: Imports missing after installPackages:", missing);
    process.exitCode = 1;
    return;
  }

  // The gating check: load the wasm-installed miniextendr.
  console.log("[tier3] library(miniextendr) ...");
  const loadResult = await webR.evalR(`
    tryCatch({
      suppressPackageStartupMessages(library(miniextendr))
      "OK"
    }, error = function(e) paste0("ERROR: ", conditionMessage(e)))
  `);
  const loadMsg = unwrapScalar(await loadResult.toJs());
  if (typeof loadMsg !== "string" || !loadMsg.startsWith("OK")) {
    console.error("[tier3] FAIL: library(miniextendr) failed:", loadMsg);
    process.exitCode = 1;
    return;
  }
  console.log("[tier3] OK: library(miniextendr) loaded.");

  // Minimal post-load sanity: ask for the installed version. Cheap proof
  // that the package metadata is intact and that R can introspect the
  // wasm-installed namespace.
  const versionResult = await webR.evalR(
    "as.character(packageVersion('miniextendr'))",
  );
  const version = unwrapScalar(await versionResult.toJs());
  console.log(`[tier3] miniextendr version: ${version}`);

  // An exiting handler leaves the trait shim through R_ContinueUnwind.
  // webR implements this jump with a wasm exception. A non-unwinding slot
  // would trap here before R could reach the handler (#1377).
  await webR.evalR(`
    local({
      caught <- tryCatch(miniextendr:::trait_view_calls_r(function() 41L, TRUE),
                         warning = identity)
      stopifnot(inherits(caught, "warning"),
                identical(conditionMessage(caught), "before the trait call"),
                identical(miniextendr:::trait_view_calls_r(function() 42L), 42L))
    })
  `);
  console.log("[tier3] OK: caught a trait warning and called the View again.");

  // R's BLAS/LAPACK (`blas-lapack` feature): the side module's dgemm_ /
  // dgesv_ imports must resolve to webR's own wasm libRblas / libRlapack
  // (Phase 2 points BLAS_LIBS / LAPACK_LIBS at them) and compute what R's
  // own %*% and solve() compute, and so must the imports behind the
  // factorizations. Gating: a link that resolved to the wrong signature
  // traps here, not at library().
  const blasResult = await webR.evalR(`
    tryCatch({
      if (!exists("blas_solve", envir = asNamespace("miniextendr"))) {
        "SKIP: miniextendr built without the blas-lapack feature"
      } else {
        a <- matrix(c(2, 1, 1, 3, 0, 1, 4, 2, 5), 3)
        b <- matrix(c(1, 2, 3, 4, 5, 6), 3)
        p <- miniextendr::blas_matrix_product(3L, 2L, 3L, as.vector(a), as.vector(b))
        x <- miniextendr::blas_solve(3L, 2L, as.vector(a), as.vector(b))
        same <- function(x, y) isTRUE(all.equal(as.vector(x), as.vector(y), tolerance = 1e-12))
        s <- crossprod(a)
        u <- miniextendr::blas_cholesky(3L, s, TRUE)
        qr <- miniextendr::blas_qr(3L, 3L, a, FALSE)
        svd <- miniextendr::blas_svd(3L, 3L, a)
        sym <- miniextendr::blas_symmetric_eigen(3L, s, TRUE)
        gen <- miniextendr::blas_general_eigen(3L, a, TRUE)
        vectors <- matrix(gen$vectors, 3)
        ok <- c(
          product = identical(p, as.vector(a %*% b)),
          solve = same(x, solve(a, b)),
          rcond = same(miniextendr::blas_rcond(3L, a, TRUE), rcond(a, "I")),
          vector = same(miniextendr::blas_matrix_vector_product(3L, 3L, a, b[, 1], TRUE),
                        crossprod(a, b[, 1])),
          crossprod = same(miniextendr::blas_crossprod(3L, 3L, a, FALSE), s),
          triangular = same(miniextendr::blas_triangular_solve(3L, 2L, s, b, TRUE, FALSE),
                            backsolve(s, b)),
          cholesky = same(u, chol(s)),
          cholesky_solve = same(miniextendr::blas_cholesky_solve(3L, 2L, u, b, TRUE), solve(s, b)),
          cholesky_inverse = same(miniextendr::blas_cholesky_inverse(3L, u, TRUE), solve(s)),
          qr = same(matrix(qr$q, 3) %*% matrix(qr$r, 3), a[, qr$pivot]),
          least_squares = same(miniextendr::blas_least_squares(3L, 3L, 2L, a, b), solve(a, b)),
          svd = same(matrix(svd$u, 3) %*% (svd$d * matrix(svd$vt, 3)), a),
          symmetric_eigen = same(sym$values, rev(eigen(s, symmetric = TRUE)$values)),
          general_eigen = same(Mod(a %*% vectors - vectors %*% diag(gen$values)) + 1, rep(1, 9))
        )
        if (all(ok)) "OK" else paste("MISMATCH:", toString(names(ok)[!ok]))
      }
    }, error = function(e) paste0("ERROR: ", conditionMessage(e)))
  `);
  const blasMsg = unwrapScalar(await blasResult.toJs());
  if (typeof blasMsg === "string" && blasMsg.startsWith("SKIP")) {
    console.log(`[tier3] ${blasMsg}`);
  } else if (blasMsg !== "OK") {
    console.error("[tier3] FAIL: BLAS/LAPACK smoke returned:", blasMsg);
    process.exitCode = 1;
    return;
  } else {
    console.log(
      "[tier3] OK: the linalg adapters match base R through webR's wasm libRblas / libRlapack.",
    );
  }

  // Scaffold leg (#1259, #1271): load each scaffolded end-user package and
  // call the template's stock functions — proof the templates' wasm branches
  // produce a side-module that not only links but dispatches into Rust in a
  // real webR runtime. The scaffolds have no R-level Imports, so no extra
  // installPackages round-trip is needed. The functions are the template's
  // stock add()/hello() (byte-identical in the standalone and monorepo rpkg
  // templates), *intentionally* colliding by name with miniextendr's add
  // (loaded above) and with each other: since #1273 the generated C wrapper
  // symbols are crate-prefixed (C_mxsmoke_add, C_mxmono_add from the
  // R-facing library target mxmono, and C_miniextendr_add). Even under
  // Emscripten's shared-GOT side-module linking each package must
  // dispatch into its own implementation —
  // asserted here in both directions (each scaffold's f64 add AND rpkg's i32
  // add). Loading the packages sequentially in ONE session is deliberate: it
  // is exactly the multi-package shared-GOT scenario #1273 describes, so
  // per-crate unique symbols are load-bearing here.
  for (const pkg of SCAFFOLD_PKGS) {
    console.log(`[tier3] scaffold leg: library(${pkg}) ...`);
    const scaffoldResult = await webR.evalR(`
      tryCatch({
        suppressPackageStartupMessages(library(${pkg}))
        paste(as.character(${pkg}::add(2, 3)),
              ${pkg}::hello("webR"),
              as.character(miniextendr::add(2L, 3L)), sep = " | ")
      }, error = function(e) paste0("ERROR: ", conditionMessage(e)))
    `);
    const scaffoldMsg = unwrapScalar(await scaffoldResult.toJs());
    if (scaffoldMsg !== "5 | Hello, webR! | 5") {
      console.error(
        `[tier3] FAIL: scaffold package ${pkg} smoke returned:`,
        scaffoldMsg,
      );
      process.exitCode = 1;
      return;
    }
    console.log(
      `[tier3] OK: ${pkg} loaded; add(2, 3) == 5 via its own f64 path, hello("webR") returned the template greeting, and miniextendr::add(2L, 3L) still hits rpkg's i32 add (#1273 cross-package symbol isolation).`,
    );

    if (pkg === "mxsmoke") {
      // The raising guard resolves classes from the wasm snapshot (#1808).
      // A failed assertion must fail the smoke even when testthat is off.
      const probe = new URL("./check-conversion-error.R", import.meta.url);
      await webR.evalR(readFileSync(probe, "utf8"));
      console.log("[tier3] OK: mxsmoke guard raised the registered conversion error classes.");

      // Each package owns its value and recipe classes (#1310). Only the
      // recipe needs package-specific dispatch after serialization (#2843).
      await webR.evalR(`
        local({
          x <- list(rpkg = miniextendr::vec_int_altrep(3L),
                    scaffold = mxsmoke::probe_int_altrep())
          saved <- unserialize(serialize(x, NULL))
          stopifnot(mxsmoke::is_mxsmoke_int_altrep(x$scaffold),
                    !mxsmoke::is_mxsmoke_int_altrep(x$rpkg),
                    !any(vapply(saved, miniextendr:::unsafe_C_altrep_sexp_is_altrep, logical(1))),
                    identical(saved, list(rpkg = 1:3, scaffold = c(11L, 22L, 33L))))
          ranges <- list(rpkg = miniextendr::range_int_altrep(1L, 4L),
                         scaffold = mxsmoke::probe_range_altrep())
          for (pair in list(ranges, unserialize(serialize(ranges, NULL)))) {
            stopifnot(
              mxsmoke::is_mxsmoke_int_altrep(pair$scaffold),
              !mxsmoke::is_mxsmoke_int_altrep(pair$rpkg),
              identical(pair$scaffold, 11:13),
              identical(pair$rpkg, 1:3)
            )
          }
        })
      `);
      console.log("[tier3] OK: vectors saved as values; range recipes retained package identity.");
    }
  }

  // Informational testthat pass (#1255). Runs LAST among the R-driving
  // steps: if the budget below abandons a wedged suite, the R worker is
  // left mid-eval and unusable for further evalR calls — nothing after this
  // point needs it (the top-level teardown's webR.close() terminates it).
  if (SMOKE_TESTTHAT) {
    let budgetTimer;
    const budget = new Promise((resolve) => {
      budgetTimer = setTimeout(() => resolve("budget"), TESTTHAT_BUDGET_MS);
    });
    const outcome = await Promise.race([
      informationalTestthat().then(
        () => "done",
        (e) => {
          console.error(
            "[tier3][testthat] FAIL: harness error before counts:",
            e && e.message ? e.message : e,
          );
          return "harness-error";
        },
      ),
      budget,
    ]);
    clearTimeout(budgetTimer);
    if (outcome === "harness-error") {
      // Per the #1255 semantics: test FAILURES never gate, but the harness
      // failing to produce a counts line at all is a smoke-infrastructure
      // regression and must be visible as a red gate.
      process.exitCode = 1;
      return;
    }
    if (outcome === "budget") {
      console.error(
        `[tier3][testthat] ${TESTTHAT_BUDGET_MS / 60000}-min budget exceeded before final counts. See the last test file above.`,
      );
      process.exitCode = 1;
      return;
    }
  }

  console.log("[tier3] Tier-3 PASSED.");
}

// ── Informational testthat pass (#1255, opt-in via SMOKE_TESTTHAT=1) ────────
// Restores the coverage dropped when the local and CI runners were unified
// onto this script: run rpkg's testthat suite inside the webR session and
// report counts. Tolerate-and-report by design — many tests legitimately
// fail or skip under wasm (thread / fork / subprocess assumptions),
// so red counts NEVER touch the exit code. Only a harness error before the
// counts line (testthat won't install, the mount fails, test_dir itself
// errors) rejects, which main() converts into a red gate. The Promise.race
// budget in main() keeps a wedged suite from eating the outer step timeout.
const TESTTHAT_BUDGET_MS = 20 * 60 * 1000;

async function informationalTestthat() {
  // testthat is in rpkg's Suggests, not Imports, so it is not part of the
  // HARD_IMPORTS install above. webr::install resolves Depends/Imports
  // recursively, so testthat's own dependency tree comes along for free.
  // Other Suggests (dplyr, ggplot2, ...) are deliberately NOT installed:
  // tests guarded by skip_if_not_installed() skip, and anything else that
  // fails on a missing Suggest is tolerated noise in an informational pass.
  console.log(`[tier3][testthat] Installing testthat from ${WASM_REPOS.join(", ")}...`);
  await webR.installPackages(["testthat"], { mount: false, quiet: false, repos: WASM_REPOS });

  // Mount rpkg/tests (not the whole source tree — the suite only needs the
  // tests dir, and the package code itself comes from the wasm install
  // already loaded above). NODEFS is read-write: failing snapshot tests may
  // write _snaps/*.new files back into the checkout — untracked,
  // informational diagnostics, safe to delete.
  const testsDir = join(
    dirname(fileURLToPath(import.meta.url)), "..", "..", "rpkg", "tests",
  );
  await webR.FS.mkdir(TESTS_MOUNT);
  await webR.FS.mount("NODEFS", { root: testsDir }, TESTS_MOUNT);
  const filterLabel = SMOKE_TESTTHAT_FILTER
    ? ` (filter: ${JSON.stringify(SMOKE_TESTTHAT_FILTER)})`
    : "";
  console.log(
    `[tier3][testthat] NODEFS-mounted ${testsDir} -> ${TESTS_MOUNT}; running test_dir${filterLabel}...`,
  );
  // Hand the regex to R as a string value, not spliced into the code, so no
  // quoting in the filter can break the R source.
  await webR.objs.globalEnv.bind(
    ".smoke_testthat_filter",
    SMOKE_TESTTHAT_FILTER,
  );

  // - MINIEXTENDR_STRESS stays unset: the gctorture blocks are ~94% of the
  //   suite's native runtime and have their own dedicated CI job; under the
  //   (much slower) wasm interpreter they are prohibitive. They are opt-in,
  //   so they skip here as in every non-stress CI job (see
  //   rpkg/tests/testthat/helper-gc-stress.R).
  // - NOT_CRAN=true: mirrors test_local()'s local_assume_not_on_cran();
  //   without it every skip_on_cran() guard (including the gc-stress
  //   helper's) skips for the wrong reason and deflates the counts.
  // - load_package = "installed": run against the wasm-installed package
  //   already attached — never pkgload::load_all(), which would try to
  //   compile Rust inside the webR session.
  // Stream each file name while the suite runs. evalR normally buffers R's
  // console output until the evaluation returns, which loses the last file
  // when the budget expires.
  const progress = (async () => {
    for await (const msg of webR.stream()) {
      if (msg.type === "stdout" && msg.data.startsWith("[tier3][testthat] ")) {
        console.log(msg.data);
      }
    }
    throw new Error("webR closed before testthat returned counts");
  })();
  const result = webR.evalRString(`
    local({
      Sys.setenv(NOT_CRAN = "true")
      reporter <- R6::R6Class(inherit = testthat::SilentReporter, public = list(
        start_file = function(filename) cat("[tier3][testthat] ", filename, "\\n", sep = "")
      ))
      res <- testthat::test_dir(
        "${TESTS_MOUNT}/testthat",
        package = "miniextendr",
        load_package = "installed",
        reporter = reporter$new(),
        stop_on_failure = FALSE,
        filter = if (nzchar(.smoke_testthat_filter)) .smoke_testthat_filter else NULL
      )
      df <- as.data.frame(res)
      sprintf(
        "COUNTS passed=%d failed=%d skipped=%d errors=%d warnings=%d",
        sum(df$passed), sum(df$failed), sum(df$skipped),
        sum(df$error), sum(df$warning)
      )
    })
  `, { captureStreams: false });
  const line = await Promise.race([result, progress]);
  if (typeof line !== "string" || !line.startsWith("COUNTS ")) {
    throw new Error(String(line));
  }
  console.log(
    `[tier3][testthat] ${line.slice("COUNTS ".length)}${filterLabel} (informational — test failures do not gate)`,
  );
}

// webR boots a dedicated worker (Node `worker_threads`) to host the R runtime.
// That worker — plus the channel listeners and the open NODEFS mount — keeps
// Node's event loop alive after main() resolves, so the process never exits on
// its own. Under CI that means a fully *successful* run still hangs until
// `timeout 900 node smoke.mjs` kills it with exit code 124 (the failure this
// runner was hitting). webR.close() terminates the worker; the explicit
// process.exit() then guarantees a prompt, deterministic exit regardless of any
// residual handles. This is a pass/fail CI gate, so an explicit exit code is
// exactly the contract we want. All the meaningful "[tier3] …" lines are
// emitted before we get here, so force-exiting can't truncate them.
main()
  .catch((e) => {
    console.error("[tier3] Uncaught runner error:", e && e.stack ? e.stack : e);
    process.exitCode = 1;
  })
  .finally(() => {
    if (webR) {
      try {
        webR.close();
      } catch {
        // Best-effort teardown — we're exiting anyway.
      }
    }
    process.exit(process.exitCode ?? 0);
  });
