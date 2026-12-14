#!/usr/bin/env bash
# Drive the public recipes, recording the child commands instead of building.
set -euo pipefail
tmp=$(mktemp -d)
runner=$(command -v just)
export TRACE="$tmp/trace" TMPDIR="$tmp"
cat >"$tmp/just" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
[[ -z ${MINIEXTENDR_GCTORTURE_SHARD:-} && -z ${MINIEXTENDR_GCTORTURE_LIB:-} ]]
if [[ $1 == scripts/gc-stress-shard.R ]]; then
    [[ $NOT_CRAN == true && $MINIEXTENDR_STRESS == true ]]
    echo "stress $MINIEXTENDR_STRESS_SHARD" >>"$TRACE"
else
    [[ -z ${MINIEXTENDR_STRESS:-} && -z ${MINIEXTENDR_STRESS_SHARD:-} ]]
    if [[ $1 == minirextendr-test && $# == 2 ]]; then
        [[ $CARGO_NET_OFFLINE == true ]]
    fi
    echo "$*${MINIEXTENDR_RUN_E2E:+ e2e}" >>"$TRACE"
fi
if [[ $1 == "${FAIL_STEP:-}" ]]; then exit 29; fi
STUB
cp "$tmp/just" "$tmp/Rscript"
chmod +x "$tmp/just" "$tmp/Rscript"
export PATH="$tmp:$PATH"
# An inherited shard or stress flag must never shrink or expand a lane.
export MINIEXTENDR_STRESS=true MINIEXTENDR_STRESS_SHARD=2/3 MINIEXTENDR_RUN_E2E=1
export MINIEXTENDR_GCTORTURE_LIB=stale MINIEXTENDR_GCTORTURE_SHARD=1/2
lane() {
    local status=0
    : >"$TRACE"
    "$runner" "test-$1" >"$tmp/summary" 2>&1 || status=$?
    [[ $status == "$2" ]] || { cat "$tmp/summary"; exit 1; }
    diff -u - "$TRACE"
}

lane fast 0 <<'END'
agents-md-check
inline-tests-check
test-lock-preservation
minirextendr-test ^(exports-exist|gitattributes|r-floor)$
END
lane standard 0 <<'END'
agents-md-check
inline-tests-check
test-lock-preservation
rcmdinstall
test-reports
test
devtools-test
minirextendr-test
END
lane exhaustive 0 <<'END'
agents-md-check
inline-tests-check
test-lock-preservation
rcmdinstall
test-reports
test
devtools-test
minirextendr-test e2e
rcmdinstall
stress 1/6
stress 2/6
stress 3/6
stress 4/6
stress 5/6
stress 6/6
cross-install
cross-test
docker-webr-smoke
gctorture-full
END
FAIL_STEP=rcmdinstall lane exhaustive 29 <<'END'
agents-md-check
inline-tests-check
test-lock-preservation
rcmdinstall
END
grep -q 'steps FAIL 1 | PASS 3' "$tmp/summary"
echo 'test-lanes: OK'
