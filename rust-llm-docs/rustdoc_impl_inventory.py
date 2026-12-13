#!/usr/bin/env python3
"""
Inventory every trait `impl` in a rustdoc JSON, grouped by trait, with the
fully-resolved `for` type and source span (file:line).

Purpose: spot duplicate / near-duplicate conversion implementations
(e.g. `IntoR for Vec<T>`, `IntoR for Vec<Option<T>>`, `IntoR for &[T]`,
`IntoR for Box<[T]>`) that share a body and could be collapsed behind a
macro or a blanket impl.

Usage:
    python rustdoc_impl_inventory.py <doc.json> [--traits T1,T2,...]
        [--source-label LABEL] [--out FILE]

Without --traits, inventories ALL traits. With --traits, restricts to the
named traits (matched on the trait's terminal path segment).

Output is markdown: one section per trait, a table of impl headers and
source spans. A trailing "clustering" section groups for-types by their
source span so macro-generated families and hand-rolled duplicates are
obvious at a glance.
"""

import json
import sys
import argparse
from pathlib import Path
from collections import defaultdict, Counter

sys.path.insert(0, str(Path(__file__).parent))
from rustdoc_common import format_impl, format_type


def trait_terminal(path: str) -> str:
    return path.rsplit("::", 1)[-1]


def span_str(item: dict) -> str:
    sp = item.get("span")
    if not sp:
        return "(no span)"
    fn = sp.get("filename", "?")
    # Registry packages use machine-specific absolute paths. Keep src/...
    # for them while preserving workspace-relative paths verbatim.
    if Path(fn).is_absolute() and "/src/" in fn:
        fn = "src/" + fn.rsplit("/src/", 1)[1]
    beg = sp.get("begin", [0, 0])
    return f"{fn}:{beg[0]}"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("json")
    ap.add_argument("--traits", default="", help="comma-separated trait names to restrict to")
    ap.add_argument(
        "--source-label",
        default="",
        help="stable source path to print instead of the JSON input path",
    )
    ap.add_argument("--out", default="", help="output markdown file")
    args = ap.parse_args()

    data = json.loads(Path(args.json).read_text())
    want = {t.strip() for t in args.traits.split(",") if t.strip()}
    out = inventory(data, args.source_label or args.json, want)
    if args.out:
        Path(args.out).write_text(out)
        print(f"Wrote {args.out} ({len(out)} bytes)")
    else:
        print(out)


def inventory(data: dict, source_label: str, want=()) -> str:
    index = data["index"]

    # trait terminal -> list of records
    by_trait = defaultdict(list)

    for it in index.values():
        if it["crate_id"] != 0:
            continue
        inner = it.get("inner", {})
        imp = inner.get("impl")
        if not imp:
            continue
        tr = imp.get("trait")
        if not tr:
            continue  # inherent impl, skip
        term = trait_terminal(tr.get("path", ""))
        if want and term not in want:
            continue
        for_ty = format_type(imp.get("for"), index)
        rec = {
            "for": for_ty,
            "span": span_str(it),
            "header": format_impl(imp, index),
            "blanket": imp.get("blanket_impl") is not None,
            "synthetic": imp.get("is_synthetic", False),
            "n_items": len(imp.get("items", []) or []),
        }
        by_trait[term].append(rec)

    lines = []
    lines.append("# Trait impl inventory")
    lines.append("")
    lines.append(f"Source: `{source_label}`")
    lines.append("")
    lines.append(f"Traits with impls: {len(by_trait)}")
    lines.append("")

    # summary table
    lines.append("## Summary (impl count per trait)")
    lines.append("")
    lines.append("| Trait | # impls | # non-blanket non-synthetic |")
    lines.append("|---|---|---|")
    trait_order = sorted(by_trait, key=lambda term: (-len(by_trait[term]), term))
    for term in trait_order:
        recs = by_trait[term]
        real = sum(1 for r in recs if not r["blanket"] and not r["synthetic"])
        lines.append(f"| `{term}` | {len(recs)} | {real} |")
    lines.append("")

    for term in trait_order:
        recs = by_trait[term]
        # Drop synthetic auto-trait noise AND blanket-impl instantiations.
        # Blanket impls (Tap, Pipe, Pointable, From/Into, ...) get one
        # rustdoc record per local type — hundreds of rows that carry no
        # dedup-audit signal. The summary table above still reports their
        # totals, so coverage stays discoverable.
        real = [r for r in recs if not r["synthetic"] and not r["blanket"]]
        if not real:
            continue
        lines.append(f"## `{term}` — {len(real)} impls")
        lines.append("")
        lines.append("| impl | #items | span |")
        lines.append("|---|---|---|")
        for r in sorted(real, key=lambda r: (r["span"], r["header"], r["n_items"])):
            header = r["header"].replace("|", "\\|")
            lines.append(f"| `{header}` | {r['n_items']} | {r['span']} |")
        lines.append("")

        # clustering by span (file:line) — macro families share a span
        span_groups = defaultdict(list)
        for r in real:
            span_groups[r["span"]].append(r["for"])
        multi = {s: v for s, v in span_groups.items() if len(v) > 1}
        if multi:
            lines.append(f"### `{term}` — for-types sharing a source span (likely macro-expanded / co-located)")
            lines.append("")
            for s, fors in sorted(
                multi.items(), key=lambda item: (-len(item[1]), item[0])
            ):
                rendered = ", ".join(f"`{for_type}`" for for_type in sorted(fors))
                lines.append(f"- **{s}** ({len(fors)} impls): {rendered}")
            lines.append("")

    return "\n".join(lines)


if __name__ == "__main__":
    main()
