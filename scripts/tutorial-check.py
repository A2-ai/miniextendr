#!/usr/bin/env python3
"""Compare the code in the full-project tutorial with examples/pigworld.

A fenced block of the tutorial comes from the package file that the line right
before its fence names:

    <!-- from: src/rust/world.rs -->

and must be there line for line. Rust and TOML blocks always need that line.
Other blocks (R code, shell commands, output) may do without. The blocks of a
file marked

    <!-- all of: src/rust/world.rs -->

must also add up to the whole file, blank lines between them aside.

Exits non-zero and names the block when something differs.
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TUTORIAL = ROOT / "site/content/full-project-tutorial.md"
PACKAGE = ROOT / "examples/pigworld"
MARKER = re.compile(r"<!-- (from|all of): (\S+) -->")

errors, wholes, checked = [], {}, 0
lines = TUTORIAL.read_text().splitlines()
fence = None
for number, line in enumerate(lines, start=1):
    if not line.startswith("```"):
        continue
    if fence is None:
        fence = number
        continue
    code = "\n".join(lines[fence : number - 1])
    language, marker = lines[fence - 1][3:], MARKER.fullmatch(lines[fence - 2])
    if marker:
        checked += 1
        kind, name = marker.groups()
        if f"\n{code}\n" not in f"\n{(PACKAGE / name).read_text()}\n":
            errors.append(f"{TUTORIAL.name}:{fence}: this block is not in examples/pigworld/{name}")
        if kind == "all of":
            wholes.setdefault(name, []).append(code)
    elif language in ("rust", "toml"):
        errors.append(f"{TUTORIAL.name}:{fence}: name the file this block is from: <!-- from: path -->")
    fence = None

for name, blocks in wholes.items():
    if "\n\n".join(blocks) != (PACKAGE / name).read_text().rstrip("\n"):
        errors.append(f"{TUTORIAL.name}: its blocks don't add up to all of examples/pigworld/{name}")

for error in errors:
    print(error, file=sys.stderr)
print(f"tutorial-check: {checked} blocks compared, {len(errors)} problem(s)")
sys.exit(bool(errors) or not checked)
