# Interrupt checkpoints on R's main thread (#1541)

On 2026-12-14 an idle `miniextendr_api::check_user_interrupt()` took about
**23 ns**. This measures the runtime at `8310b49b7` with the benchmark added
alongside this report. The host was an Apple M3 Max, macOS 26.6.2 arm64,
R 4.6.1 and rustc 1.100.0. Other builds ran on the machine.

## Reproduce the measurement

Run the following command three times from the repository root.

```sh
just bench --locked --bench unwind_protect -- \
  call_unwinding_noop check_user_interrupt --sample-count=100 --sample-size=10000
```

Each column gives Divan's median per call in a fresh optimized benchmark
process, with 100 samples of 10,000 calls each.

| Main-thread operation | Run 1 | Run 2 | Run 3 |
|---|---:|---:|---:|
| `call_unwinding_noop` | 18.38 ns | 17.52 ns | 17.61 ns |
| `check_user_interrupt` | 23.55 ns | 22.45 ns | 22.57 ns |

The first row measures the unwind guard around an empty callback. The second
measures the complete poll inside one active miniextendr call, with the
outer boundary set up outside the timer. The continuation token can be
reused. The benchmark excludes first-use latency, signal delivery and
cleanup. A worker cannot poll R. The thread check rejects it before any R
call, so there is no worker round trip to time.

At 23 ns a poll, a 10 µs chunk spends about 0.23% extra on idle checks.
Polling every 10 ms adds about 2.3 µs per second. Size chunks by the longest
delay you can tolerate before the next check and measure on the target host.

## What a real interrupt did

On this host the POSIX child-process tests sent SIGINT after the child
entered the operation under test. The tests use the R package fixtures in
`rpkg/tests/testthat/test-check-user-interrupt.R` and the two native
libraries in `tests/cross-package/consumer.pkg/tests/testthat/test-view-unwinding.R`.

- With SIGINT pending before the first poll, the first check interrupted.
  Under `suspendInterrupts()` the check returned, then the pending interrupt
  reached R at a subsequent check.
- Both a Rust loop and R's `Sys.sleep()` signalled `interrupt, condition`.
  Calling handlers saw the same abort restart and could invoke the same
  custom restart. In separate Rscript processes both paths ran the
  `options(error = ...)` hook with the same stderr.
- Further interrupts during an R calling handler and the caller's R
  `on.exit()` cleanup were caught separately. The receiver could be borrowed
  again during cleanup. These were synchronized signals at explicit R
  checks. They give no guarantee about arbitrary R calls, signals arriving
  inside Rust destructors or how a host coalesces rapid signals.
- An interrupt in an R callback entered through the consumer's View and
  the producer's trait shim dropped the consumer's guard once and released
  the producer's mutable borrow. This exercises the cross-package R jump.
  The loop checkpoint itself is covered separately. There is no `ctrlc`
  feature on either side of the ABI.

## Checking another host

Windows Rterm, GUI delivery and webR remain unverified in [#1541](https://github.com/A2-ai/miniextendr/issues/1541).
For a native host with the example package installed, run this in a fresh
session and use the host's interrupt control while the method polls.
Record the R version, frontend, key or button, condition classes, and
whether the second call and a subsequent ordinary R interrupt work.

```r
print(R.version.string)
counter <- miniextendr::ErrorInRCounter$new()
for (i in 1:2) {
  print(tryCatch(counter$wait_for_interrupt(tempfile()), interrupt = class))
  counter$inc()
  stopifnot(counter$get() == 2L * i)
}
print(tryCatch(Sys.sleep(30), interrupt = class))
```

The method times out after 30 seconds. A webR delivery test needs the
frontend's own interrupt mechanism and a compatible workload. The
subprocess tests skip Emscripten and Windows.
