#!/usr/bin/env bash
# Run with bash tests/refresh-issues-cache.sh. No GitHub access required.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
tmp="$(mktemp -d)"
trap 'trash "$tmp"' EXIT

cat > "$tmp/gh" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
state= limit=
while (( $# )); do
  case "$1" in
    --state) state=$2; shift 2 ;;
    --limit) limit=$2; shift 2 ;;
    *) shift ;;
  esac
done
case "$state" in
  open) count=1 ;;
  closed) count=${CLOSED:?} ;;
  *) exit 2 ;;
esac
if [[ $state == closed && $limit -gt 1000 && ${FAIL_RETRY:-} == yes ]]; then
  exit 42
fi
jq -n --argjson count "$count" --argjson limit "$limit" --arg state "$state" '
  [range(1; ([$count,$limit] | min) + 1) |
   {number: ., state: $state, labels: [], title: "Issue", body: "details"}]'
STUB
chmod +x "$tmp/gh"
export PATH="$tmp:$PATH"

cache=$tmp/cache
for n in 0 999 1000 1001 2001; do
  CLOSED=$n bash "$root/scripts/refresh-issues-cache.sh" "$cache"
  jq -e --argjson n "$n" 'map(.number) == [range(1; $n + 1)]' "$cache/_closed-index.json" >/dev/null
  jq -e 'map(.number) == [1]' "$cache/_open-index.json" >/dev/null
  grep -qx details "$cache/issue-1.md"
done

# A failure during pagination must leave the previous snapshot intact.
echo untouched > "$cache/issue-2.md"
if CLOSED=1001 FAIL_RETRY=yes bash "$root/scripts/refresh-issues-cache.sh" "$cache"; then
  echo "Expected the second fetch to fail" >&2
  exit 1
fi
jq -e 'length == 2001' "$cache/_closed-index.json" >/dev/null
grep -qx untouched "$cache/issue-2.md"
