#!/usr/bin/env bash
# The public recipes run this through test-report.sh. Stop after a failed
# step so later tests never exercise a stale installation.
set -euo pipefail
lane=$1
case "$lane" in
    fast|standard|exhaustive) ;;
    *) echo "Unknown test lane: $lane" >&2; exit 2 ;;
esac
unset MINIEXTENDR_STRESS MINIEXTENDR_STRESS_SHARD MINIEXTENDR_RUN_E2E
unset MINIEXTENDR_GCTORTURE_SHARD MINIEXTENDR_GCTORTURE_LIB

passed=0
step() {
    echo "==> $*"
    local status=0
    "$@" || status=$?
    if (( status != 0 )); then
        echo "steps FAIL 1 | PASS $passed" >"$MX_TEST_COUNTS"
        return "$status"
    fi
    passed=$((passed + 1))
    echo "steps FAIL 0 | PASS $passed" >"$MX_TEST_COUNTS"
}

step just agents-md-check
step just inline-tests-check
step just test-lock-preservation

if [[ $lane == fast ]]; then
    export CARGO_NET_OFFLINE=true
    step just minirextendr-test '^(exports-exist|gitattributes|r-floor)$'
    exit 0
fi

# rcmdinstall configures first. devtools-test regenerates the help pages
# and NAMESPACE from that install before loading the native tests.
step just rcmdinstall
step just test-reports
step just test
step just devtools-test
if [[ $lane == standard ]]; then
    step just minirextendr-test
    exit 0
fi
step env MINIEXTENDR_RUN_E2E=1 just minirextendr-test

# Install again to pick up any new exports. Use separate R processes for
# each CI shard so one shard's GC settings cannot affect another.
step just rcmdinstall
for shard in 1 2 3 4 5 6; do
    step env NOT_CRAN=true MINIEXTENDR_STRESS=true MINIEXTENDR_STRESS_SHARD="$shard/6" \
        Rscript scripts/gc-stress-shard.R
done
step just cross-install
step just cross-test
step just docker-webr-smoke
step just gctorture-full
