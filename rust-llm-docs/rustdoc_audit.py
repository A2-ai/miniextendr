"""Compare named, locked dependencies with the public miniextendr-api surface.

Run it from the root of a miniextendr checkout, after sourcing rustdoc-json.sh.
Output goes to generated/audit/<dependency>/ beside this script.
"""

import argparse
import json
import os
import subprocess
from collections import defaultdict
from pathlib import Path

from rustdoc_common import format_generics, format_impl, format_type
from rustdoc_impl_inventory import inventory, span_str
from rustdoc_megadoc import generate_megadoc, item_kind
from rustdoc_paths import canonical_path, reachable_items


def audit(api: dict, dep: dict, features: str) -> str:
    """Join across rustdoc documents by defining crate, kind and definition path.

    IDs are local to a document. Public aliases are labels, never join keys.
    """
    name = dep["index"][str(dep["root"])]["name"]
    external = {int(i) for i, c in api["external_crates"].items() if c["name"] == name}
    if len(external) > 1:
        raise ValueError(f"multiple versions of {name} in miniextendr-api rustdoc")

    def key(path):
        return path["kind"], tuple(path["path"])

    targets = {int(i): key(p) for i, p in api["paths"].items() if p["crate_id"] in external}
    exports = defaultdict(list)
    for i, paths in reachable_items(api).items():
        if i in targets:
            exports[targets[i]].extend("::".join(path) for path in paths)

    impls = defaultdict(list)
    for item in api["index"].values():
        imp = item["inner"].get("impl")
        if not imp or item["crate_id"] or not imp["trait"]:
            continue
        if imp["is_synthetic"] or imp["blanket_impl"] is not None or imp["is_negative"]:
            continue
        target = imp["for"].get("resolved_path", {}).get("id")
        if target in targets:
            header = format_impl(imp, api["index"])
            impls[targets[target]].append(f"`{header}` ({span_str(item)})")

    rows = []
    for i, paths in reachable_items(dep).items():
        item = dep["index"].get(str(i))
        if not item or item["crate_id"]:
            continue
        kind = item_kind(item)
        if kind not in {"struct", "enum", "union", "type_alias", "trait", "trait_alias"}:
            continue
        label = "::".join(canonical_path(dep, i, paths))
        if kind == "type_alias":
            alias = item["inner"][kind]
            params, where = format_generics(alias["generics"], dep["index"])
            label += f"{params}{where} = " + format_type(alias["type"], dep["index"])
        target = key(dep["paths"][str(i)])
        names = ", ".join(f"`{p}`" for p in sorted(exports[target]))
        evidence = "<br>".join(sorted(impls[target]))
        rows.append((label, kind, names, evidence))

    modules = sorted(exports[("module", (name,))])
    lines = [
        f"# {name} {dep['crate_version']} and miniextendr-api {api['crate_version']}",
        "",
        "[Upstream API](api.md) · [Upstream trait impls](impls.md)",
        "",
        f"Built with `--no-default-features --features {features}`.",
        "",
        f"Of {len(rows)} reachable local definitions (types, traits and aliases), "
        f"miniextendr-api implements traits directly on {sum(bool(r[3]) for r in rows)}.",
        "",
        "Each row counts one definition. A dash means the column has no direct evidence. "
        "The last column counts explicit positive impls on the exact self type. "
        "Review aliases, blankets, wrappers and runtime behavior separately.",
        "",
    ]
    if modules:
        lines.extend(["Crate re-exports via " + ", ".join(f"`{m}`" for m in modules), ""])
    lines.extend(["| Public item | Kind | API re-exports | Direct impls |", "|---|---|---|---|"])
    for label, kind, names, evidence in sorted(rows):
        cells = [f"`{label}`", kind, names or "—", evidence or "—"]
        lines.append("| " + " | ".join(c.replace("|", "\\|") for c in cells) + " |")
    return "\n".join(lines) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dependencies", nargs="+", help="optional dependency names")
    args = parser.parse_args()
    cargo = ["cargo", "+" + os.environ.get("DOC_TOOLCHAIN", "nightly")]
    metadata = json.loads(subprocess.check_output(
        [*cargo, "metadata", "--locked", "--format-version", "1", "--no-deps"]
    ))
    api = next(p for p in metadata["packages"] if p["name"] == "miniextendr-api")
    optional = {d["name"] for d in api["dependencies"] if d["optional"] and d["kind"] is None}
    selected = sorted(set(args.dependencies))
    for name in selected:
        if name not in optional or name not in api["features"]:
            parser.error(f"{name} must be an optional dependency with a same-named API feature")

    # Selecting a dependency with -p would otherwise turn its defaults back on.
    features = ",".join(f"miniextendr-api/{f}" for f in ["default", *selected])
    subprocess.run([
        *cargo, "doc", "--locked", "--lib", "--no-deps", "--no-default-features",
        "--features", features, "-p", "miniextendr-api",
        *(arg for name in selected for arg in ("-p", name)),
    ], check=True)
    doc = Path(metadata["target_directory"]) / "doc"
    framework = json.loads((doc / "miniextendr_api.json").read_text())
    for name in selected:
        source = doc / (name.replace("-", "_") + ".json")
        dep = json.loads(source.read_text())
        out = Path(__file__).resolve().parent / "generated/audit" / name
        out.mkdir(parents=True, exist_ok=True)
        (out / "api.md").write_text(generate_megadoc(dep))
        (out / "impls.md").write_text(inventory(dep, f"target/doc/{source.name}"))
        (out / "audit.md").write_text(audit(framework, dep, features))
        print(out / "audit.md")


if __name__ == "__main__":
    main()
