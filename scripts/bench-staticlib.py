#!/usr/bin/env python3
"""macOS experiment: compare two ways to link the same rpkg codegen units."""

import argparse
import os
from pathlib import Path
import re
import shlex
from statistics import median
import subprocess
import tempfile
import time


PKG = Path(__file__).resolve().parents[1] / 'rpkg'
SRC = PKG / 'src'
TARGET = PKG / 'rust-target'


def link_command(work):
    # Ask R to expand the same Makeconf variables as the full release build.
    dry_run = subprocess.check_output(
        ['R', 'CMD', 'SHLIB', '--dry-run', '-o', 'miniextendr.so',
         SRC / 'cli_static_wrappers.o', SRC / 'stub.o'],
        cwd=work, text=True,
        env=dict(os.environ, PKG_LIBS='RUST_INPUTS $(LAPACK_LIBS) $(BLAS_LIBS) $(FLIBS)'),
    )
    line = next(s.strip() for s in dry_run.splitlines() if s.strip().startswith('clang '))
    return shlex.split(line.split(';')[0])


def archive(rlink):
    # Keep the inputs for the next trial. Count only the compiler pass, not
    # the extra process startup introduced by splitting the rustc invocation.
    run = subprocess.run(
        ['rustc', '+nightly', '-Zlink-only', '-Ztime-passes', '-Csave-temps',
         '-Clinker=/usr/bin/false', rlink], cwd=SRC / 'rust', text=True,
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
    )
    if run.returncode:
        raise SystemExit(run.stdout)
    return float(re.search(r'time:\s+([\d.]+);.*\blink_binary\b', run.stdout)[1])


def verify(work):
    # Run each wrapper writer in its own R process with the original package's
    # hand-written R files but fresh destinations for both generated files.
    (work / 'DESCRIPTION').symlink_to(PKG / 'DESCRIPTION')
    (work / 'tools').mkdir()
    (work / 'R').mkdir()
    (work / 'src/rust').mkdir()
    for path in (PKG / 'R').glob('*.R'):
        if path.name != 'miniextendr-wrappers.R':
            (work / 'R' / path.name).symlink_to(path)
    subprocess.run(
        ['Rscript', '--vanilla', PKG / 'tools/write-wrappers.R', 'miniextendr.so', 'false'],
        cwd=work / 'src', env=dict(os.environ, MINIEXTENDR_WRAPPER_GEN='1'), check=True,
    )
    for file in ('R/miniextendr-wrappers.R', 'src/rust/wasm_registry.rs'):
        if (work / file).read_bytes() != (PKG / file).read_bytes():
            raise SystemExit(f'{work / file} differs from the original build')
    print(f'{work.name}: wrappers and wasm registry match')


def routines(library):
    # Load normally too, with the full package initialization path enabled.
    return subprocess.check_output(['Rscript', '--vanilla', '-e', r"""
        dll <- dyn.load(commandArgs(TRUE)[[1]], now = TRUE)
        calls <- getDLLRegisteredRoutines(dll)$.Call
        sum3 <- function(a, b, c) {
            .Call(calls[["C_miniextendr__mx_frame_fast_sum3_default"]], environment())
        }
        stopifnot(identical(sum3(10L, 12L, 20L), 42L))
        cat(sort(paste(names(calls), vapply(calls, `[[`, integer(1), "numParameters"))), sep = "\n")
    """, library], text=True)


def check_codegen(root, command, rlink):
    # Compare lazy archive extraction with making every bridge object an
    # explicit input. Leave the allocator and dependencies in the archive.
    archive(rlink)
    lib = rlink.parent / 'libminiextendr.a'
    members = subprocess.check_output(['ar', '-t', lib], text=True).splitlines()
    bridge = [m for m in members if m.startswith('miniextendr-') and '.miniextendr.' in m]
    if not bridge:
        raise SystemExit('No bridge objects found in the archive')
    subprocess.run(['ar', '-x', lib, *bridge], cwd=root, check=True)
    baseline = routines(SRC / 'miniextendr.so')
    for name in ('explicit', 'forced', 'normal'):
        work = root / name
        (work / 'src').mkdir(parents=True)
        library = work / 'src/miniextendr.so'
        link_map = work / 'link.map'
        cmd = command.copy()
        cmd[cmd.index('-o') + 1] = library
        slot = cmd.index('RUST_INPUTS')
        objects = [root / m for m in bridge] if name == 'explicit' else []
        cmd[slot:slot + 1] = [f'-Wl,-force_load,{lib}'] if name == 'forced' else [*objects, lib]
        # Avoid overflowing the 24-bit DWARF unwind offsets on this Mac.
        subprocess.run([*cmd, '-Wl,-dead_strip', f'-Wl,-map,{link_map}'], check=True)
        with link_map.open('rb') as lines:
            loaded = sum(line.startswith(b'[') and b'.miniextendr.' in line and
                         b'.rcgu.o' in line for line in lines)
        print(f'{name}: loaded {loaded}/{len(bridge)} bridge objects, {library.stat().st_size} bytes')
        if routines(library) != baseline:
            raise SystemExit(f'{name}: .Call registrations differ')
        verify(work)
    print(f'{len(baseline.splitlines())} registered .Call names and arities match; sum returned 42')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('rlink', type=Path)
    parser.add_argument('--runs', type=int, default=6)
    parser.add_argument('--check-cgu', action='store_true',
                        help='compare ordinary, explicit and forced archive extraction')
    args = parser.parse_args()
    rlink = args.rlink.resolve(strict=True)
    root = Path(tempfile.mkdtemp(dir=TARGET, prefix='link-probe-'))
    print(root)
    command = link_command(root)
    print(shlex.join(command))
    if args.check_cgu:
        check_codegen(root, command, rlink)
        return
    slot = command.index('RUST_INPUTS')
    out = command.index('-o') + 1
    for name in ('archive', 'direct'):
        (root / name / 'src').mkdir(parents=True)
    rows = []
    print('rustc_archive clang_archive clang_direct saved_seconds')
    for trial in range(args.runs):
        times = {}
        for name in (('archive', 'direct') if trial % 2 == 0 else ('direct', 'archive')):
            if name == 'archive':
                pack = archive(rlink)
            cmd = command.copy()
            cmd[out] = root / name / 'src/miniextendr.so'
            start = time.perf_counter()
            if name == 'direct':
                # A depfile lists inputs, not a portable link plan. This tests
                # one specific crate graph with Apple's order-independent ld.
                deps = rlink.with_suffix('.d').read_text().splitlines()[0]
                libs = [p for p in shlex.split(deps) if p.endswith('.rlib')]
                objs = sorted(rlink.parent.glob(rlink.stem + '.*.rcgu.o'))
                cmd[slot:slot + 1] = [*objs, *libs]
            else:
                cmd[slot] = rlink.parent / 'libminiextendr.a'
            subprocess.run(cmd, check=True)
            times[name] = time.perf_counter() - start
        rows.append((pack, times['archive'], times['direct'], pack + times['archive'] - times['direct']))
        print(' '.join(f'{v:.3f}' for v in rows[-1]), flush=True)
    print('median:', ' '.join(f'{median(col):.3f}' for col in zip(*rows)))
    print(f'{len(objs)} objects, {len(libs)} rlibs')
    baseline = routines(SRC / 'miniextendr.so')
    for name in ('archive', 'direct'):
        verify(root / name)
        if routines(root / name / 'src/miniextendr.so') != baseline:
            raise SystemExit(f'{name}: .Call registrations differ')
    print(f'{len(baseline.splitlines())} registered .Call names and arities match; sum returned 42')


if __name__ == '__main__':
    main()
