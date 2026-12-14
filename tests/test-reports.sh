#!/usr/bin/env bash
# Run from the repository root with the usual rv dependencies. No Rust build.
set -euo pipefail
tmp=$(mktemp -d)
export TMPDIR="$tmp/temp"
mkdir -p "$TMPDIR" "$tmp/pkg space/tests/testthat"
unset MINIEXTENDR_TEST_VERBOSE
expect_status() {
    local expected=$1 status=0
    shift
    "$@" >"$tmp/out" 2>&1 || status=$?
    if [[ $status != "$expected" ]]; then
        cat "$tmp/out" >&2
        echo "Expected exit $expected, got $status" >&2
        exit 1
    fi
}
contains() {
    grep -Fq "$1" "${2:-$tmp/out}" || {
        cat "${2:-$tmp/out}" >&2
        echo "Missing output: $1" >&2
        exit 1
    }
}

# Exercise devtools, testthat and a subprocess writing directly to stderr.
cat >"$tmp/pkg space/DESCRIPTION" <<'DESC'
Package: reportfixture
Title: Report Fixture
Version: 0.0.1
Suggests: testthat
Config/testthat/edition: 3
DESC
touch "$tmp/pkg space/NAMESPACE" "$tmp/pkg space/tests/testthat.R"
cat >"$tmp/pkg space/tests/testthat/test-pass.R" <<'TEST'
test_that("a pass", {
  cat("fixture output\n")
  system("echo child-output >&2")
  expect_true(TRUE)
})
test_that("an explicit skip", skip("fixture"))
TEST
cat >"$tmp/pkg space/tests/testthat/test-fail.R" <<'TEST'
test_that("first", expect_true(FALSE))
test_that("a warning", { warning("fixture warning"); expect_true(TRUE) })
test_that("still runs", {
  message("last test ran")
  expect_true(TRUE)
})
TEST
cat >"$tmp/pkg space/tests/testthat/test-error.R" <<'TEST'
test_that("error", stop("fixture error"))
TEST
run=(bash scripts/test-report.sh fixture Rscript scripts/r-test.R "$tmp/pkg space")
expect_status 0 "${run[@]}" '^pass$'
contains '[ FAIL 0 | WARN 0 | SKIP 1 | PASS 1 ]'
[[ $(wc -l <"$tmp/out") -eq 1 ]]
log=$(sed -n 's/^.*) log //p' "$tmp/out")
contains 'fixture output' "$log"
contains 'child-output' "$log"
MINIEXTENDR_TEST_VERBOSE=1 expect_status 0 "${run[@]}" '^pass$'
contains 'fixture output'
contains 'child-output'
# The installed-package path uses exactly the same summary and exit rules.
mkdir "$tmp/installed"
expect_status 0 R CMD INSTALL --library="$tmp/installed" "$tmp/pkg space"
expect_status 0 "${run[@]}" '^pass$' "$tmp/installed"
contains '[ FAIL 0 | WARN 0 | SKIP 1 | PASS 1 ]'
expect_status 1 "${run[@]}" '^error$' "$tmp/installed"
contains '[ FAIL 1 | WARN 0 | SKIP 0 | PASS 0 ]'
expect_status 1 "${run[@]}" ''
contains 'fixture error'
contains 'last test ran'
contains '[ FAIL 2 | WARN 1 | SKIP 1 | PASS 3 ]'
contains '(exit 1) log '
expect_status 1 "${run[@]}" '^no-such-file$'
contains '[ no counts ]'
contains '(exit 1) log '
MINIEXTENDR_TEST_VERBOSE=1 expect_status 37 bash scripts/test-report.sh early bash -c 'echo early; exit 37'
contains '(exit 37) log '

# Give the real just recipe a fake checkout, cargo and nested just. Fail
# its first and last legs and check the lock guard in both directions.
runner=$(command -v just)
mkdir -p "$tmp/bin" "$tmp/repo/rpkg/src/rust" "$tmp/repo/scripts" "$tmp/repo/tests/smoke"
cp justfile "$tmp/repo/"
cp scripts/{test-report,with-rpkg-lock}.sh "$tmp/repo/scripts/"
cp tests/smoke/demanding-smoke.sh "$tmp/repo/tests/smoke/"
export PATH="$tmp/bin:$PATH"
cd "$tmp/repo"
export LOCK="$PWD/rpkg/src/rust/Cargo.lock"
echo original >"$LOCK"
cat >"$tmp/bin/cargo" <<'FAKE'
#!/usr/bin/env bash
echo generated >"$LOCK"
echo cargo-output
if [[ $* == 'test --workspace '* ]]; then exit "${FAIL_FIRST:-0}"; fi
FAKE
cat >"$tmp/bin/just" <<'FAKE'
#!/usr/bin/env bash
case "$1" in
    test-ui) echo last-leg; exit "${FAIL_LAST:-0}" ;;
    test-rpkg) exit 0 ;;
    templates-check) echo smoke-failed; exit 23 ;;
    *) echo unexpected-command; exit 90 ;;
esac
FAKE
chmod +x "$tmp/bin/cargo" "$tmp/bin/just"
expect_status 0 "$runner" test
contains 'legs FAIL 0 | PASS 8'
[[ $(cat "$LOCK") == original ]]
FAIL_FIRST=22 FAIL_LAST=42 expect_status 1 "$runner" test
contains 'root workspace FAILED (exit 22)'
contains 'last-leg'
contains 'legs FAIL 2 | PASS 6'
[[ $(cat "$LOCK") == original ]]

# A successful command after a failed one used to mask its status.
for verbose in 0 1; do
    MINIEXTENDR_TEST_VERBOSE=$verbose expect_status 23 bash tests/smoke/demanding-smoke.sh --quick
    contains 'smoke-failed'
    contains 'Failed: 1'
    contains 'Artifacts saved to:'
    if grep -Fq unexpected-command "$tmp/out"; then exit 1; fi
done
echo "test-reports: OK"
