"""Compare field-reads.csv and installs.csv, locally or in the weekly CI summary."""

import argparse
import csv
import json
import math
import os
from pathlib import Path
import subprocess
import tempfile


# CSV file, row key and (column, unit) pairs. Collection counts depend on the
# requested iteration count, so compare rates rather than totals.
TABLES = (
    ("field-reads.csv", "operation", (("median_ns", "Median ns"), ("bytes", "Bytes"),
                                     ("allocations", "Allocations"), ("collections", "GC / 10k"))),
    ("installs.csv", "install", (("seconds", "Seconds"), ("crates", "Crates compiled"))),
)
ARTIFACTS = ("field-reads", "install-times")


def load(path, key):
    with path.open(newline="", encoding="utf-8") as source:
        rows = list(csv.DictReader(source))
    table = {row[key]: row for row in rows}
    if not table or len(table) != len(rows):
        raise ValueError(f"{path}: expected one row per {key}")
    return table


def value(row, column):
    if row is None or row[column] in ("", "NA"):
        return None
    result = float(row[column])
    if column == "collections":
        result *= 10000 / int(row["iterations"])
    if not math.isfinite(result):
        raise ValueError(f"Invalid {column}: {row[column]}")
    return result


def cell(old, new):
    if new is None:
        return "n/a" if old is None else f"{old:g} → n/a"
    if old is None:
        return f"{new:g}"
    change = f"{100 * (new - old) / old:+.1f}%" if old else f"{new:+g} absolute"
    return f"{old:g} → {new:g} ({change})" if old != new else f"{new:g} (=)"


def describe(table):
    row = next(iter(table.values()))
    return f"`{row['commit'][:10]}` (R {row['R']})"


def report(current, previous=None):
    lines = ["# miniextendr performance", ""]
    if previous is None:
        lines.append("No earlier measurements available. This run establishes a baseline.")
    else:
        lines.append("Previous → current. Positive changes mean higher cost. No timing thresholds.")
    for filename, key, metrics in TABLES:
        new = load(current / filename, key)
        old = load(previous / filename, key) if previous else {}
        versions = [describe(old), describe(new)] if old else [describe(new)]
        lines.extend(["", f"## {key.title()}: {' → '.join(versions)}", "",
                      " | ".join([key.title()] + [name for _, name in metrics]),
                      " | ".join(["---"] + ["---:"] * len(metrics))])
        for name in dict.fromkeys([*new, *old]):
            label = name
            if name not in new:
                label += " (removed)"
            elif old and name not in old:
                label += " (new)"
            cells = [cell(value(old.get(name), col), value(new.get(name), col)) for col, _ in metrics]
            lines.append(" | ".join([label, *cells]))
    return "\n".join(lines)


def history():
    """Use only completed, successful main schedules older than this run, even on reruns."""
    def api(path):
        return json.loads(subprocess.check_output(["gh", "api", f"repos/{{owner}}/{{repo}}/actions/{path}"]))

    runs = api("workflows/ci.yml/runs?branch=main&event=schedule&status=success&per_page=30")
    for run in runs["workflow_runs"]:
        if run["run_number"] >= int(os.environ["GITHUB_RUN_NUMBER"]):
            continue
        artifacts = api(f"runs/{run['id']}/artifacts?per_page=100")["artifacts"]
        if set(ARTIFACTS) <= {item["name"] for item in artifacts if not item["expired"]}:
            return run["id"]
    return None


def download(run_id, folder):
    for name in ARTIFACTS:
        subprocess.run(["gh", "run", "download", str(run_id), "--name", name,
                        "--dir", str(folder)], check=True)
    return folder


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("current", type=Path, help="directory containing both CSV files")
    group = parser.add_mutually_exclusive_group()
    group.add_argument("--previous", type=Path, help="earlier measurement directory")
    group.add_argument("--ci", action="store_true", help="download the current and previous Actions artifacts")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        if args.ci:
            download(os.environ["GITHUB_RUN_ID"], args.current)
            baseline = history()
            if baseline:
                args.previous = download(baseline, Path(tmp))
        print(report(args.current, args.previous))
        if args.ci and args.previous:
            print(f"\n[Previous run]({os.environ['GITHUB_SERVER_URL']}/{os.environ['GITHUB_REPOSITORY']}/actions/runs/{baseline})")
