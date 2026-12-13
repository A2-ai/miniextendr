#!/bin/sh
# Common mx-regen driver. Git runs this from the top of the current worktree.
# The list is private to this worktree even when the driver is shared.
set -eu

base=$1 current=$2 other=$3 marker=$4 path=$5
label_base=${6:-base} label_current=${7:-current} label_other=${8:-other}
# cargo revendor --stamp-lock in the framework repository only refreshes
# Git pins. Downstream cargo update --workspace also refreshes local versions.
maintainer=${MX_REGENERATE_MAINTAINER:-0}
if [ "$maintainer" = 1 ]; then
  command='just regenerate-merged'
  conflicts='pins'
else
  command='minirextendr::regenerate_merged()'
  conflicts='pins or local versions'
fi
gitdir=$(git rev-parse --git-dir)
list=$gitdir/mx-regenerate
case "$path" in
  *'
'*) echo "mx-regen: cannot record a path containing a newline" >&2; exit 1 ;;
esac

record() {
  if ! grep -Fxq -- "$path" "$list" 2>/dev/null; then
    printf '%s\n' "$path" >> "$list"
  fi
  printf "mx-regen: kept %s; run \`%s\` to %s\\n" "$1" "$command" "$2" >&2
}

merge_cargo_lock() {
  # Start with a real three-way text merge. A genuine dependency conflict
  # must keep these markers, including any clean edits outside the conflict.
  if git merge-file --diff3 --marker-size="$marker" \
      -L "$label_current" -L "$label_base" -L "$label_other" \
      "$current" "$base" "$other"; then
    exit 0
  fi

  # Resolve only *single-line* conflicts in a Cargo-generated package entry.
  # Looking at the entire entry matters: source comes AFTER version. Re-running
  # --ours for the whole file would also discard adjacent dependency changes.
  merged=$(awk -v size="$marker" -v maintainer="$maintainer" '
    function pin(line,   sha) {
      if (line !~ /^source = "git\+https:\/\/github\.com\/A2-ai\/miniextendr(\.git)?(\?[^"#]+)?#[0-9a-f]+"$/) return ""
      sha = line
      sub(/^.*#/, "", sha)
      if (length(sha) != 41) return ""
      return substr(line, 1, length(line) - length(sha))
    }
    function version(line) { return line ~ /^version = "[0-9]+[.][0-9]+[.][0-9]+([+-][A-Za-z0-9.+-]+)?"$/ }
    BEGIN {
      for (i = 1; i <= size; ++i) {
        left = left "<"; base = base "|"; mid = mid "="; right = right ">"
      }
    }
    {
      if ($0 == "[[package]]") ++pkg
      if (/^name = "/) named[pkg] = 1
      if (/^[[:space:]]*(source|checksum)[[:space:]]*=/) external[pkg] = 1
      block[NR] = pkg
      line[NR] = $0
    }
    END {
      for (i = 1; i <= NR; ++i) {
        if (index(line[i], left) != 1) { print line[i]; continue }
        id = block[i]
        if (!id || !named[id] || index(line[i+2], base) != 1 ||
            line[i+4] != mid || index(line[i+6], right) != 1) exit 1
        a = line[i+1]; b = line[i+3]; c = line[i+5]
        if (!maintainer && !external[id] && version(a) && version(b) && version(c)) {
          # A local workspace/path package has no registry or git source.
        } else if (pin(a) == "" || pin(a) != pin(b) || pin(a) != pin(c)) exit 1
        print a
        i += 6
        resolved++
      }
      if (!resolved) exit 1
    }
  ' "$current") || exit 1
  record "the conflicting $conflicts of $path from $label_current over $label_other" "refresh the lock"
  printf '%s\n' "$merged" > "$current"
}

case "$path" in
  Cargo.lock | */Cargo.lock) merge_cargo_lock ;;
  rv.lock | */rv.lock)
    # rv can reuse the existing lock. Keep every incoming version available
    # for review even across several replayed commits, not just the latest.
    mkdir -p "$gitdir/mx-regen-saved"
    saved="$gitdir/mx-regen-saved/rv.lock.$(git hash-object "$other")"
    cp "$other" "$saved"
    record "$path from $label_current, saving $label_other at $saved" "run rv sync"
    ;;
  NAMESPACE | */NAMESPACE | configure | */configure | man/*.Rd | */man/*.Rd | \
  R/*-wrappers.R | */R/*-wrappers.R | patches/templates.patch)
    record "$path from $label_current, dropping the change from $label_other" "rebuild it"
    ;;
  *) echo "mx-regen: no regeneration rule for $path" >&2; exit 1 ;;
esac
