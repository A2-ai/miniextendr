"""Replay R's actual linker invocation, before the install cleans its archive."""

import hashlib
import os
from pathlib import Path
import re
import shutil
from statistics import median
import subprocess as sp
import sys
import time

HELPER = Path(os.environ['MX_ELF_HELPER'])


def digest(file):
    sha = hashlib.sha256()
    with file.open('rb') as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            sha.update(block)
    return sha.hexdigest()


def exports(dll):
    return set(sp.check_output(['nm', '-D', '--defined-only', '-j', dll], text=True).splitlines())


def rust_exports(names):
    # Independent reference, from the ordinary DLL, not the archive map.
    candidates = sorted(n for n in names if re.fullmatch(r'_R[a-zA-Z0-9_]+', n))
    text = ''.join(n + '\n' for n in candidates)
    plain = sp.check_output(['c++filt', '-s', 'rust', '-n'], input=text, text=True)
    decoded = plain.splitlines()
    if len(candidates) != len(decoded):
        raise ValueError('truncated demangler output')
    return {n for n, d in zip(candidates, decoded) if n != d}


def link(cmd, linker, output, *flags):
    args = cmd.copy()
    args[args.index('-o') + 1] = str(output)
    start = time.monotonic()
    result = sp.run([*args, '-fuse-ld=' + linker, '-Wl,-v', *flags],
                    stdout=sp.PIPE, stderr=sp.STDOUT, text=True)
    elapsed = time.monotonic() - start
    signature = 'GNU ld' if linker == 'bfd' else 'LLD '
    if result.returncode or signature not in result.stdout:
        raise RuntimeError(f'{linker} link failed or wrong linker selected:\n{result.stdout[:3000]}')
    return elapsed


def measure(archive, cmd):
    if archive.resolve() not in {Path(arg).resolve() for arg in cmd if arg.endswith('.a')}:
        raise ValueError(f'not a link input: {archive}')
    dll = Path(cmd[cmd.index('-o') + 1])
    work = Path(os.environ['MX_ELF_RESULTS']) / dll.stem
    work.mkdir()
    before = digest(archive)
    print(f'{dll}: archive {before}', flush=True)
    response = work / 'link.rsp'
    times = []
    for _ in range(3):
        start = time.monotonic()
        sp.run(['Rscript', '--vanilla', HELPER, archive, response, 'elf'], check=True)
        times.append(time.monotonic() - start)
    map_time = median(times)
    if not response.stat().st_size:
        raise RuntimeError('No Rust symbols classified on the test runner')
    # Use the actual installed package's response in its original position.
    # The standalone trait packages intentionally have no production hook.
    original = list(cmd)
    if dll.stem in ('miniextendr', 'pigworld'):
        generated = Path('../rust-target/rust-link.rsp')
        if generated.with_suffix('.rsp.symbols').read_bytes() != response.with_suffix('.rsp.symbols').read_bytes():
            raise RuntimeError('package and candidate maps differ')
        if generated.read_text().strip() != '-Wl,--gc-sections,-z,nostart-stop-gc,--version-script=' + str(generated) + '.symbols':
            raise RuntimeError('package did not enable the native helper')
        original.remove('@' + str(generated))
        print('ELF verified production response for', dll.stem, flush=True)
    else:
        cmd = [*cmd, '@' + str(response)]
    # Missing tools must invalidate an old successful response, not reuse it.
    fallback = work / 'fallback.rsp'
    shutil.copyfile(response, fallback)
    sp.run(['Rscript', '--vanilla', '-e',
            'withr::with_envvar(c(PATH=tempdir()), source(Sys.getenv("MX_ELF_HELPER")))',
            archive, fallback, 'elf'], check=True)
    if fallback.stat().st_size:
        raise RuntimeError('stale flags on missing-tool path')
    for ld in ('bfd', 'lld'):
        localized = work / (ld + '-local.so')
        ordinary = work / (ld + '-normal.so')
        missing = work / (ld + '-fallback.so')
        # No flags are inferred from the ordinary link. Alternate build order
        # so the first invocation cannot dominate the timing comparison.
        samples = {localized: [], ordinary: []}
        configs = [(localized, cmd), (ordinary, original)]
        for _ in range(4):
            for path, args in configs:
                samples[path].append(link(args, ld, path))
            configs.reverse()
        new_time, old_time = median(samples[localized]), median(samples[ordinary])
        link(original, ld, missing, '@' + str(fallback))
        if digest(ordinary) != digest(missing):
            raise RuntimeError(f'{ld}: missing-tool fallback changed the library')
        public = exports(ordinary)
        rust = rust_exports(public)
        difference = exports(localized) ^ (public - rust)
        if not rust or difference:
            raise RuntimeError(f'{ld}: {len(rust)} Rust exports, unexpected {sorted(difference)[:10]}')
        old, new = ordinary.stat().st_size, localized.stat().st_size
        print(f'ELF {dll.stem} {ld} {old} -> {new} bytes ({100*(1-new/old):.2f}% smaller), '
              f'Rust={len(rust)} retained={len(public-rust)} map={map_time:.3f}s '
              f'link={old_time:.3f}s/{new_time:.3f}s '
              f'net-link={map_time+new_time-old_time:+.3f}s fallback=identical', flush=True)
    if before != digest(archive):
        raise RuntimeError('archive changed across relinks')
    # Let the real install, including vendored wrapper validation, use the candidate.
    shutil.copy2(work / 'bfd-local.so', dll)


if __name__ == '__main__':
    measure(Path(sys.argv[1]), sys.argv[2:])
