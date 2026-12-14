#!/usr/bin/env bash
# Capture both R/Cargo and inherited child output. Keep the log outside the
# checkout and R's session directory so it survives a failure or a clean build.
set -euo pipefail
name=$1
shift
tmp=${TMPDIR:-/tmp}
dir=$(mktemp -d "${tmp%/}/miniextendr-test.XXXXXXXX")
log="$dir/output.log"
export MX_TEST_COUNTS="$dir/counts"
start=$SECONDS
status=0
if [[ ${MINIEXTENDR_TEST_VERBOSE:-0} == 1 ]]; then
    "$@" 2>&1 | tee "$log" || status=$?
else
    "$@" >"$log" 2>&1 || status=$?
    if (( status != 0 )); then
        cat "$log" >&2
    fi
fi
if [[ -s "$MX_TEST_COUNTS" ]]; then
    counts=$(cat "$MX_TEST_COUNTS")
else
    # Startup failures (such as a missing package) have no test results.
    counts="no counts"
fi
printf '%s [ %s ] %ds (exit %d) log %s\n' "$name" "$counts" "$((SECONDS-start))" "$status" "$log"
exit "$status"
