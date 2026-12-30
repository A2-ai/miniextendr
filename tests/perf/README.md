# Weekly field, install and pigworld measurements

The **Compare weekly measurements** job writes a Markdown table in the Actions
run summary. A schedule or manual run compares with the most recent earlier
successful `main` schedule that still has both `field-reads` and `install-times`.
Without that pair it reports current values only. A rerun never compares with
itself or a later run. A manual run does not replace the scheduled baseline.

The showcase job also uploads `pigworld-metrics` (`pigworld.csv`). A previous
schedule without this artifact still supplies field and install comparisons.
The first pigworld table then reports current values only.

To compare two downloaded runs locally, put `field-reads.csv`, `installs.csv`
and, when available, `pigworld.csv` in each directory. From the project root:

```sh
python3 tests/perf/compare.py current --previous previous
python3 tests/perf/test_compare.py
```

Rows match by operation or install label, not order. Positive deltas mean
higher cost. A zero baseline uses an absolute change. GC counts are normalized
to 10,000 iterations. Missing memory measurements are `n/a`, not zero. Check the
R versions and commits above the tables before attributing a change to the code.
There are no thresholds on elapsed time. The ordinary tests still enforce
native call counts and cache reuse.

## Installed simulation

On Linux or macOS with `size` and `nm` available:

```sh
just showcase-build
just bench-pigworld > pigworld.csv
```

The benchmark uses the installed release of the tutorial package in a fresh R
process with four Rayon threads. It checks that 100 individual steps from R
produce the same final summary and data frame as one Rust `run(100)` call.
The monitored loop also records population and mean energy after every tick.
The table reports median call times, including GC, plus a single namespace
load time. A prebound population getter separates lookup from invocation.

Installed file bytes include the DLL. Executable text is the DLL's `.text`
section (`__text` on macOS), not its full mapped size. Native exports count
public definitions, not the number of registered `.Call` routines. Compare
like platforms and toolchains; none of these numbers is a pass/fail limit.
