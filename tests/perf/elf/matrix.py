"""Ubuntu only. Run from the checkout root in a disposable CI workspace."""

import itertools
import os
from pathlib import Path
import shutil
import subprocess as sp
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
LINKERS = ('bfd', 'lld')
MODES = ('normal', 'local')
CROSS = Path('tests/cross-package')


def run(*args, **env):
    sp.run(args, env={**os.environ, **env}, check=True)


def r(*args, **env):
    run('Rscript', '--vanilla', *args, **env)


def check_installed(name, source, work, lib):
    """Change only the installed DLL between trials, not the R code."""
    ref = None
    for linker, mode in itertools.product(LINKERS, MODES):
        tag = f'{linker}-{mode}'
        trial = work / tag
        variant = trial / 'lib' / name
        shutil.copytree(lib / name, variant, ignore=shutil.ignore_patterns(name + '.so'))
        dll = variant / 'libs' / (name + '.so')
        os.link(work / (tag + '.so'), dll)
        # Invoke the actual writer in a fresh process, with the original
        # handwritten R files but without any cached generated outputs.
        (trial / 'src/rust').mkdir(parents=True)
        (trial / 'tools').mkdir()
        shutil.copy2(source / 'DESCRIPTION', trial)
        wrapper = name + '-wrappers.R'
        shutil.copytree(source / 'R', trial / 'R', ignore=shutil.ignore_patterns(wrapper))
        generated = trial / 'src' / dll.name
        os.link(dll, generated)
        r('rpkg/tools/write-wrappers.R', generated, 'false', MINIEXTENDR_WRAPPER_GEN='1')
        r(HERE / 'inspect.R', name, variant.parent, trial, R_LIBS=str(lib))
        artifacts = ('calls', 'exports', 'R/' + wrapper, 'src/rust/wasm_registry.rs')
        if ref is None:
            ref = trial
        for file in artifacts:
            if (trial / file).read_bytes() != (ref / file).read_bytes():
                raise RuntimeError(f'{name} {tag}: {file} differs')
        if mode == 'local':
            counts = trial / 'counts'
            run('Rscript', '--vanilla', 'scripts/r-test.R', source, '', variant.parent,
                R_LIBS=os.pathsep.join(map(str, (variant.parent, lib))), MX_TEST_COUNTS=str(counts))
            summary = counts.read_text().strip()
            if not summary.startswith('FAIL 0 | WARN 0 |') or summary.endswith('PASS 0'):
                raise RuntimeError(f'{name} {tag}: {summary}')
            print(f'ELF tests {name} {tag}: {summary}', flush=True)
            if name == 'miniextendr':
                r('rpkg/dev/test-mx-abi.R', R_LIBS=str(variant.parent))
    print(f'ELF parity {name}: R, wasm, native signatures and namespace match', flush=True)


def install(root, lib, name, source, target):
    start = time.monotonic()
    run('R', 'CMD', 'INSTALL', '--library=' + str(lib), target,
        R_MAKEVARS_USER=str(HERE / 'Makevars'), MX_ELF_PROBE=str(HERE),
        MX_ELF_HELPER=str(Path('rpkg/tools/link-rust.R').resolve()),
        MX_ELF_RESULTS=str(root), R_LIBS=str(lib))
    print(f'ELF install {name}: {time.monotonic()-start:.1f}s (includes all comparison links)',
          flush=True)
    work = root / name
    for dll in sorted(work.glob('*-local.so')):
        run('python3', HERE / 'census.py', dll, name)
    check_installed(name, source, work, lib)


def matrix(suite, root):
    lib = root / 'installed'
    lib.mkdir()
    r('-e', 'testthat::test_local("minirextendr", filter="^link-rust$", stop_on_failure=TRUE)')
    if suite == 'full':
        run('just', 'configure')
        install(root, lib, 'miniextendr', Path('rpkg'), 'rpkg')
    elif suite == 'vendor':
        run('just', 'showcase-upgrade')
        r('-e', 'devtools::load_all("minirextendr", quiet=TRUE); '
          'miniextendr_build_tarball("examples/pigworld", dest_path=commandArgs(TRUE)[1])', root)
        tarball, = root.glob('pigworld_*.tar.gz')
        entries = sp.check_output(['tar', '-tzf', tarball], text=True).splitlines()
        if 'pigworld/inst/vendor.tar.xz' not in entries:
            raise RuntimeError('not a vendored tarball')
        os.environ['CARGO_NET_OFFLINE'] = 'true'
        install(root, lib, 'pigworld', Path('examples/pigworld'), tarball)
    elif suite == 'cross':
        run('just', '-f', CROSS / 'justfile', 'configure-all')
        for name in ('producer.pkg', 'consumer.pkg'):
            install(root, lib, name, CROSS / name, CROSS / name)
        for ld, p, c in itertools.product(LINKERS, MODES, MODES):
            print(f'ELF ABI {ld} producer={p} consumer={c}', flush=True)
            r(HERE / 'pair.R', root / 'producer.pkg' / f'{ld}-{p}/lib',
              root / 'consumer.pkg' / f'{ld}-{c}/lib')
    else:
        raise ValueError(suite)


if __name__ == '__main__':
    if sys.platform != 'linux' or not os.getenv('GITHUB_ACTIONS'):
        raise SystemExit('Run on a disposable native Linux Actions runner')
    os.environ.update(CARGO_PROFILE='release', R_PROFILE_USER='/dev/null')
    matrix(sys.argv[1], Path(tempfile.mkdtemp(prefix='elf-', dir=os.environ['RUNNER_TEMP'])))
