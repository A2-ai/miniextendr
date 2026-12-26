#!/usr/bin/env python3
"""
Compare local conversion impls by container shape and source location.

A macro invocation can generate one impl or many. File and line alone do not
prove whether an impl was written by hand or whether it can be consolidated.

Usage:
    python rustdoc_manual_vs_macro.py <doc.json> [--traits T1,T2,...]
        [--source-label LABEL] [--out FILE]
"""

import json
import re
import sys
import argparse
from pathlib import Path
from collections import Counter, defaultdict

sys.path.insert(0, str(Path(__file__).parent))
from rustdoc_common import format_type
from rustdoc_impl_inventory import span_str, trait_terminal

SHAPE_RULES = [
    (r"^Vec<Option<.*>>$", "Vec<Option<_>>"),
    (r"^Vec<.*>$", "Vec<_>"),
    (r"^VecDeque<.*>$", "VecDeque<_>"),
    (r"^\[.*; .*\]$", "[_; N]"),
    (r"^Box<\[Option<.*>\]>$", "Box<[Option<_>]>"),
    (r"^Box<\[.*\]>$", "Box<[_]>"),
    (r"^&.*\[.*\]$", "&[_]"),
    (r"^Option<.*>$", "Option<_>"),
    (r"^HashSet<.*>$", "HashSet<_>"),
    (r"^BTreeSet<.*>$", "BTreeSet<_>"),
    (r"^HashMap<.*>$", "HashMap<_>"),
    (r"^BTreeMap<.*>$", "BTreeMap<_>"),
]


def container_shape(s: str) -> str:
    s = s.strip().removeprefix("std::collections::")
    for pat, repl in SHAPE_RULES:
        if re.match(pat, s):
            return repl
    return s  # scalar / named / other


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("json")
    ap.add_argument(
        "--traits",
        default="From,Into,TryFrom,TryInto",
        help="comma-separated trait names to audit (terminal path segment)",
    )
    ap.add_argument(
        "--source-label",
        default="",
        help="stable source path to print instead of the JSON input path",
    )
    ap.add_argument("--out", default="")
    args = ap.parse_args()

    index = json.loads(Path(args.json).read_text())["index"]
    traits = [t.strip() for t in args.traits.split(",") if t.strip()]
    recs = defaultdict(list)
    for item in index.values():
        imp = item["inner"].get("impl")
        if item["crate_id"] != 0 or not imp or not imp.get("trait"):
            continue
        term = trait_terminal(imp["trait"]["path"])
        if term not in traits or imp.get("is_synthetic") or imp.get("blanket_impl") is not None:
            continue
        recs[term].append((format_type(imp["for"], index), span_str(item)))

    out = [
        "# Conversion impls by container shape and source location",
        "",
        f"Source: `{args.source_label or args.json}`",
        "",
        "Local impls only, excluding synthetic impls and blanket instantiations. "
        "Within each trait, compare shapes with at least three single-location entries "
        "or a mix of single and repeated file:line entries. Only the single entries "
        "are listed. A macro can produce just one impl per invocation; neither count "
        "establishes how the impl was written. See the impl inventory for all signatures.",
        "",
    ]
    for term in traits:
        records = recs[term]
        locations = Counter(span for _, span in records if span != "(no span)")
        repeated = Counter()
        singles = defaultdict(list)
        for ty, span in records:
            if locations[span] > 1:
                repeated[container_shape(ty)] += 1
            elif locations[span] == 1:
                singles[container_shape(ty)].append((ty, span))
        out.extend([f"## {term}", "", f"{len(records)} local impls, {len(locations)} known source locations.", ""])
        shapes = [shape for shape, members in singles.items() if repeated[shape] or len(members) >= 3]
        if not shapes:
            out.extend(["No shape meets the comparison threshold.", ""])
        for shape in sorted(shapes, key=lambda sh: (-len(singles[sh]), sh)):
            out.append(f"- `{shape}`: {len(singles[shape])} single, {repeated[shape]} at repeated locations")
            for ty, span in sorted(singles[shape]):
                out.append(f"    - `{ty}` — {span}")
        if shapes:
            out.append("")

    text = "\n".join(out)
    if args.out:
        Path(args.out).write_text(text)
        print(f"Wrote {args.out} ({len(text)} bytes)")
    else:
        print(text)


if __name__ == "__main__":
    main()
