#!/usr/bin/env bash
# Carry a pull request label change over to the PR's CI or webR run.
# Called by .github/workflows/pr-labels.yml.
#
#   scripts/pr-label.sh <pr-number> <label> <labeled|unlabeled>
#
# ci.yml and webr.yml read the PR's labels when a run starts and do not run
# on label events. A run started by a label event would put check runs under
# their job names, and the PR's check list keeps one check run per name, the
# newest; a run that skipped jobs would then hide the real run's results.
# Instead, a label change re-runs or cancels the run of the PR's head commit.
# A re-run is a new attempt of the same run: it reads the current labels and
# its check runs replace the old ones.
#
# - If the run read its labels after the change (or has not read them yet),
#   it already has the change: nothing to do.
# - `webr`: adding it re-runs a run that skipped (or had cancelled) the
#   wasm32 jobs, once that run completes; removing it cancels the run while
#   they are queued or running and then re-runs it, so the list shows them
#   skipped, not cancelled. A run that ran them is left alone.
# - Opt-in CI labels: restart the run (cancel it if it is still running,
#   then re-run it), as their label events did before.
#
# GH_REPO names the repository; GH_TOKEN must be allowed to re-run and
# cancel Actions runs. DRY_RUN=1 prints the decision and acts on nothing.
set -euo pipefail

pr=$1 label=$2 action=$3
export LABEL=$label ACTION=$action TIER2='wasm32 R CMD INSTALL (tier 2)'
if [ "$label" = webr ]; then
  workflow=webr.yml
  export READER='webR image pin lockstep'
else
  workflow=ci.yml
  export READER='Detect changes'
fi
dry=${DRY_RUN:-}

head=$(gh api "repos/$GH_REPO/pulls/$pr" --jq .head.sha)
run=$(gh run list --workflow "$workflow" --commit "$head" --event pull_request \
  --limit 1 --json databaseId --jq '.[0].databaseId // empty')
if [ -z "$run" ]; then
  echo "No $workflow run for $head: a run that starts later reads the current labels."
  exit 0
fi
jobs="repos/$GH_REPO/actions/runs/$run/jobs?filter=latest&per_page=100"

# When the label changed. If the event list lags behind, now is late enough.
changed=$(gh api "repos/$GH_REPO/issues/$pr/events" --paginate \
  --jq '.[] | select(.event == env.ACTION and .label.name == env.LABEL) | .created_at' | tail -n 1)
changed=${changed:-$(date -u +%Y-%m-%dT%H:%M:%SZ)}

# Exit unless the run's latest attempt read its labels before the change.
# Checked again before cancelling: another label change may have re-run it.
check_read() {
  local read_at
  read_at=$(gh api "$jobs" --jq '.jobs[] | select(.name == env.READER) |
    .steps[] | select(.name == "Read current PR labels") | .started_at // empty')
  if [ -z "$read_at" ] || [[ "$read_at" > "$changed" ]]; then
    echo "Run $run reads its labels after the $action of $label at $changed: nothing to do."
    exit 0
  fi
  echo "Run $run read its labels at $read_at, before the $action of $label at $changed."
}
check_read

if [ "$label" = webr ]; then
  # The tier-2 job is listed once pin-lockstep has decided it: as skipped,
  # or as queued to run.
  tier2=
  for _ in $(seq 60); do
    tier2=$(gh api "$jobs" --jq '.jobs[] | select(.name == env.TIER2) | "\(.status) \(.conclusion // "")"')
    [ -n "$tier2" ] && break
    sleep 5
  done
  if [ -z "$tier2" ]; then
    echo "::error::Run $run did not list its tier-2 job within 5 minutes."
    exit 1
  fi
  echo "Tier-2 job: $tier2."
  # Removing the label cancels the wasm32 jobs and then re-runs the run, so
  # the new attempt skips them instead of leaving them cancelled.
  case "$action $tier2" in
    "labeled completed skipped" | "labeled completed cancelled" | "unlabeled completed cancelled") ;;
    "unlabeled completed "*) echo "Nothing is running: nothing to do."; exit 0 ;;
    unlabeled*)
      echo "Cancelling run $run."
      # Another label change may have cancelled it already.
      [ -n "$dry" ] || gh run cancel "$run" || true ;;
    *) echo "The wasm32 jobs are running or ran: nothing to do."; exit 0 ;;
  esac
else
  status=$(gh run view "$run" --json status --jq .status)
  if [ "$status" != completed ]; then
    check_read
    echo "Cancelling run $run ($status) to restart it."
    # Another label change may have cancelled it already.
    [ -n "$dry" ] || gh run cancel "$run" || true
  fi
fi

echo "Re-running run $run once it completes."
[ -z "$dry" ] || exit 0
until [ "$(gh run view "$run" --json status --jq .status)" = completed ]; do sleep 5; done
if ! gh run rerun "$run"; then
  # Another label change may have re-run it first.
  status=$(gh run view "$run" --json status --jq .status)
  [ "$status" != completed ] || exit 1
  echo "Run $run is running again ($status)."
fi
