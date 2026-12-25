"""Index miniextendr proc macros, their helpers and documented options by context."""

import argparse
from collections import defaultdict
import json
import os
from pathlib import Path
import re

from rustdoc_impl_inventory import span_str
from rustdoc_megadoc import macro_label
from rustdoc_paths import reachable_items


# Select reference tables, not individual options. Keep the whole row: e.g.
# `ignore` is written inside a class selector, and `convert` on a parameter
# is `convert(p)` on its method. Preserve Markdown escapes and nested syntax.
OPTION_TABLES = {
    "| Attribute | Effect |",
    "| Attribute | Applies To | Effect |",
    "| Method attribute | Effect |",
    "| Syntax | System | R Pattern |",
    "| Syntax | Result |",
    "| Option alongside `r_data_accessors` | Where | Effect |",
    "| Option inside `#[miniextendr(...)]` | Effect |",
    "| On the parameter | On the inherent method | Effect |",
    "| Impl option | Effect |",
    "| Field attribute | Effect |",
    "| Field option | Reading an R list | Writing an R list | The field's type needs |",
}


def syntax_sections(text, attributes):
    """Yield source line, heading path and a reference table or inline mention."""
    lines = text.splitlines()
    headings = {}
    fence = None
    seen = set()
    for i, line in enumerate(lines):
        if fence:
            if line.strip().startswith(fence):
                fence = None
            continue
        if match := re.match(r"^\s*(`{3,}|~{3,})", line):
            fence = match[1]
            continue
        if match := re.match(r"^(#+) (.+)", line):
            level = len(match[1])
            headings = {k: name for k, name in headings.items() if k < level}
            headings[level] = match[2]
        context = " → ".join(headings.values())
        if line.startswith("|"):
            if line.rstrip() in OPTION_TABLES:
                end = i + 1
                while end < len(lines) and lines[end].startswith("|"):
                    end += 1
                yield i + 1, context, "\n".join(lines[i:end])
            continue
        for attr, name in re.findall(r"`(#\[(\w+)[^`]*?\])`", line):
            # A bare procedural attribute often introduces a *negative* statement
            # (e.g. #[miniextendr] no longer supports ALTREP struct mode).
            if attr == "#[miniextendr]":
                continue
            if name in attributes and (context, attr) not in seen:
                seen.add((context, attr))
                yield i + 1, context, f"- `{attr}`"


def render(data, repo, docs_dir="../../docs"):
    public = reachable_items(data)
    macros = []
    helpers = defaultdict(list)
    for item in data["index"].values():
        proc = item["inner"].get("proc_macro")
        if not proc or item["crate_id"] != 0 or item["id"] not in public:
            continue
        macros.append(item)
        for helper in proc["helpers"]:
            helpers[helper].append(item["name"])
    macros.sort(key=macro_label)
    out = [
        "# Proc macros and attributes", "",
        "Declarations come from rustdoc. A helper name does not imply that every "
        "derive accepts every option. See `miniextendr-macros.md` for restrictions.",
        "", "## Public entry points", "",
    ]
    for item in macros:
        out.append(f"- `{macro_label(item)}` — `{span_str(item)}`")
    out.extend(["", "## Declared helper → derives", ""])
    for helper, derives in sorted(helpers.items()):
        out.append(f"- `#[{helper}]` → " + ", ".join(f"`{d}`" for d in sorted(derives)))

    out.extend([
        "", "## Documented syntax by placement", "",
        "Reference tables retain their original scope, effects and source-relative links. "
        "Bullets are inline mentions in macro docs, not a grammar or a guarantee of valid combinations.",
    ])
    manual = Path("docs/MINIEXTENDR_ATTRIBUTE.md")
    # The tables link both to neighbouring manuals and to sections of the
    # original reference, not to sections of the generated inventory.
    reference = re.sub(
        r"\]\(([\w-]+\.md)?(#[\w-]+)?\)",
        lambda m: f"]({docs_dir}/{m[1] or manual.name}{m[2] or ''})",
        (repo / manual).read_text(),
    )
    sources = [(str(manual), reference, set())]
    for item in macros:
        proc = item["inner"]["proc_macro"]
        names = set(proc["helpers"])
        if proc["kind"] == "attr":
            names.add(item["name"])
        if names:
            sources.append((macro_label(item), item["docs"] or "", names))
    for source, text, names in sources:
        previous = None
        for number, section, block in syntax_sections(text, names):
            if section != previous:
                location = source if names else f"{source}:{number}"
                out.extend(["", f"### `{location}`" + (f" → {section}" if section else ""), ""])
            elif block.startswith("|") or out[-1].startswith("|"):
                out.append("")
            out.append(block)
            previous = section

    config = Path("miniextendr-macros/src/crate_config.rs")
    out.extend(["", "## Cargo settings (not attributes)", "",
                "Keys referenced by the `[package.metadata.miniextendr]` reader:", ""])
    # The reader uses both named constants and direct comparisons.
    keys = {}
    for number, line in enumerate((repo / config).read_text().splitlines(), 1):
        if not line.lstrip().startswith("//"):
            for key in re.findall(r'"package\.metadata\.miniextendr\.(\w+)"', line):
                keys.setdefault(key, number)
    for key, number in sorted(keys.items()):
        out.append(f"- `{key}` — `{config}:{number}`")
    return "\n".join(out) + "\n"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("json", type=Path)
    parser.add_argument("--repo", required=True, type=Path)
    parser.add_argument("--out", required=True, type=Path)
    args = parser.parse_args()
    docs_dir = Path(os.path.relpath(args.repo / "docs", args.out.parent)).as_posix()
    args.out.write_text(render(json.loads(args.json.read_text()), args.repo, docs_dir))
