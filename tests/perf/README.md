# Weekly field and install measurements

The **Compare weekly measurements** job writes a Markdown table in the Actions
run summary. A schedule or manual run compares with the most recent earlier
successful `main` schedule that still has both `field-reads` and `install-times`.
Without that pair it reports current values only. A rerun never compares with
itself or a later run. A manual run does not replace the scheduled baseline.

To compare two downloaded pairs locally, put `field-reads.csv` and `installs.csv`
in each directory, then run from the project root:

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
