#!/usr/bin/env python3
"""Measure warm-dependency rebuilds using the scaffold's actual R link and wrapper pass."""

import argparse
import hashlib
import json
import os
import re
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from time import perf_counter

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
TEMPLATES = ROOT / 'minirextendr/inst/templates'


def rustc(args):
    # Cargo invokes RUSTC_WRAPPER for every dependency and several compiler probes.
    if '--crate-name' not in args or not any(a.startswith('--emit=') for a in args):
        os.execvp(args[0], args)
    name = args[args.index('--crate-name') + 1]
    if name not in ('mxbench', 'benchcore'):
        os.execvp(args[0], args)
    start = perf_counter()
    # Inherit the descriptors advertised in CARGO_MAKEFLAGS.
    status = subprocess.call(args, close_fds=False)
    with open(os.environ['MX_TIMINGS'], 'a') as log:
        print(name, perf_counter() - start, file=log)
    return status


def render(template, **values):
    text = template.read_text()
    for key, value in values.items():
        text = text.replace('{{{' + key + '}}}', value).replace('{{' + key + '}}', value)
    if '{{' in text:
        raise ValueError(f'Unresolved substitution in {template}')
    return text


def scaffold(work, runtime, variant):
    pkg = work / 'rpkg'
    src = pkg / 'src'
    bridge = src / 'rust'
    bridge.mkdir(parents=True)
    (pkg / 'R').mkdir()
    (pkg / 'DESCRIPTION').write_text('Package: mxbench\nVersion: 0.1.0\n')
    (pkg / 'NAMESPACE').write_text('useDynLib(mxbench, .registration=TRUE)\n')
    layout = TEMPLATES if variant == 'standalone' else TEMPLATES / 'monorepo'
    tpl = layout / 'rpkg'
    shutil.copytree(tpl / 'tools', pkg / 'tools')
    for name in ['config.guess', 'config.sub']:
        shutil.copy(TEMPLATES.parent / 'scripts' / name, pkg / 'tools')
    for name in ['Makevars.in', 'win.def.in', 'stub.c']:
        shutil.copyfile(tpl / name, src / name)
    shutil.copyfile(tpl / 'build.rs', bridge / 'build.rs')
    (pkg / 'configure.ac').write_text(render(tpl / 'configure.ac', package='mxbench', version='0.1.0'))
    manifest = render(tpl / 'Cargo.toml.tmpl', package_rs='mxbench', crate_name='benchcore',
                      crate_path='../../../benchcore')
    # Resolve the selected checkout directly, without consulting the git remote.
    for crate in ['miniextendr-api', 'miniextendr-lint']:
        git = f'{crate} = {{ git = "https://github.com/A2-ai/miniextendr" }}'
        if git not in manifest:
            raise ValueError(f'Unexpected dependency declaration: {crate}')
        manifest = manifest.replace(git, f'{crate} = {{ path = {json.dumps((runtime / crate).as_posix())} }}')
    if variant != 'standalone':
        core = work / 'benchcore'
        (core / 'src').mkdir(parents=True)
        (core / 'src/lib.rs').touch()
        (core / 'Cargo.toml').write_text(render(layout / 'my-crate/Cargo.toml.tmpl', crate_name='benchcore'))
        (work / 'Cargo.toml').write_text(render(layout / 'Cargo.toml.tmpl', crate_name='benchcore',
                                               rpkg_name='rpkg', rust_version='1.88'))
        # Set the two cases explicitly, regardless of the current template default.
        for profile in ('dev', 'release'):
            header = f'[profile.{profile}.package."benchcore"]'
            block = header + '\ncodegen-units = 1\n'
            manifest = manifest.replace(block, '')
            if header in manifest:
                raise ValueError(f'Unexpected core override for {profile}')
            if variant == 'one':
                manifest += '\n' + block
    (bridge / 'Cargo.toml').write_text(manifest)
    prefix, marker, _ = (tpl / 'lib.rs').read_text().partition('/// A simple function')
    if not marker or 'miniextendr_init!()' not in prefix:
        raise ValueError('Unexpected scaffold entry point')
    (bridge / 'lib.rs').write_text(prefix + 'include!("exports.rs");\n')
    return pkg


def generate(pkg, n, edit):
    core = pkg.parent / 'benchcore/src'
    exports = []
    modules = {}
    for i in range(1, n + 1):
        center = i + (edit if i == 1 else 0)
        body = f'x.iter().map(|v| (v - {center}.0).powi(2)).sum()'
        name = f'bench_{i:05}'
        if core.exists():
            module = f'part{i % 32}'
            modules.setdefault(module, []).append(f'pub fn {name}(x: &[f64]) -> f64 {{ {body} }}\n')
            body = f'core_library::{module}::{name}(x)'
        exports.append(f'#[miniextendr]\npub fn {name}(x: &[f64]) -> f64 {{ {body} }}\n')
    if modules:
        (core / 'lib.rs').write_text(''.join(f'pub mod {m} {{\n{"".join(fns)}}}\n' for m, fns in modules.items()))
    (pkg / 'src/rust/exports.rs').write_text(''.join(exports))


def run(pkg, env, cwd, *args):
    log = pkg.parent / 'build.log'
    with log.open('a') as out:
        result = subprocess.run(args, cwd=cwd, env=env, stdout=out, stderr=subprocess.STDOUT)
    if result.returncode:
        raise SystemExit(f'{args[0]} failed; see {log}\n' + '\n'.join(log.read_text().splitlines()[-18:]))


def build(pkg, env, n, edit):
    generate(pkg, n, edit)
    timings = pkg.parent / f'{edit}.times'
    start = perf_counter()
    run(pkg, dict(env, MX_TIMINGS=str(timings), RUSTC_WRAPPER=str(Path(__file__).resolve())), pkg / 'src',
        'R', 'CMD', 'SHLIB', '-o', 'mxbench.so', 'stub.c')
    elapsed = perf_counter() - start
    run(pkg, env, pkg, 'Rscript', '--vanilla', str(HERE / 'check-exports.R'), str(n), str(edit))
    samples = [line.split() for line in timings.read_text().splitlines()]
    expected = ['benchcore', 'mxbench'] if (pkg.parent / 'benchcore').exists() else ['mxbench']
    if [name for name, _ in samples] != expected:
        raise ValueError(f'Expected {expected} compilations, got {samples}')
    return dict(samples), elapsed, (pkg / 'src/mxbench.so').stat().st_size


def rust_symbols(names):
    candidates = sorted(s for s in names if re.fullmatch(r'_R[a-zA-Z0-9_]+', s))
    decoded = subprocess.check_output(['c++filt', '-s', 'rust', '-n'], text=True,
                                      input=''.join(s + '\n' for s in candidates)).splitlines()
    if len(candidates) != len(decoded):
        raise ValueError('Unexpected Rust demangler output')
    private = {s for s, d in zip(candidates, decoded) if s != d}
    if not private or private & {'_ReaderForPackage', '_ReaderFromArchive'}:
        raise ValueError('Expected Rust v0 definitions and public sentinel symbols')
    return private


def archive_hash(src):
    # configure selects a target-specific libdir for some feature sets.
    fields = (src / 'Makevars').read_text().splitlines()
    libdir = next(line.split('=', 1)[1].strip() for line in fields if line.startswith('CARGO_LIBDIR '))
    return hashlib.sha256((Path(libdir) / 'libmxbench.a').read_bytes()).digest()


def check_version_scripts(pkg, env, nm, localized):
    """Change only Make-time options on a warm link, without reconfiguring."""
    src = pkg / 'src'
    user = pkg.parent / 'Makevars.user'
    response = pkg / 'rust-target/rust-link.rsp'
    flags = response.read_bytes()
    for tag, option, hidden in (
        ('PKG_1', 'PKG_LIBS += -Wl,--version-script=package.map', '_ReaderForPackage'),
        ('', 'LDFLAGS += -Wl,--version-script,package.map', '_ReaderFromArchive'),
        ('', '', None),
    ):
        if hidden:
            (src / 'package.map').write_text(f'{tag} {{ local: {hidden}; }};\n')
        user.write_text(option + '\n')
        run(pkg, dict(env, R_MAKEVARS_USER=str(user)), src, 'R', 'CMD', 'SHLIB',
            '-o', 'mxbench.so', 'stub.c', 'probe.c')
        run(pkg, env, pkg, 'Rscript', '--vanilla', str(HERE / 'check-exports.R'), '2', '0')
        names = set(subprocess.check_output([*nm, src / 'mxbench.so'], text=True).splitlines())
        if hidden:
            if response.read_bytes() or names & localized != localized - {hidden}:
                raise ValueError(f'Package version script did not take precedence: {option}')
        elif not flags or response.read_bytes() != flags or names != localized:
            raise ValueError('Rust localization not restored after removing the package script')


def footprint(work, runtime, elf):
    """Measure the fixed cost without a byte threshold tied to a Rust toolchain."""
    pkg = scaffold(work, runtime, 'standalone')
    src = pkg / 'src'
    env = dict(os.environ, CARGO_PROFILE='release', CARGO_TARGET_DIR=str(pkg / 'rust-target'))
    (src / 'probe.c').write_text('void _ReaderForPackage(void) {}\n')
    lib = src / 'rust/lib.rs'
    lib.write_text(lib.read_text().replace('use miniextendr_api::miniextendr;', ''))
    if elf:
        # The C probe lives outside the archive. Also protect a public name in it.
        with lib.open('a') as f:
            f.write('#[unsafe(export_name = "_ReaderFromArchive")]\npub extern "C" fn reader() {}\n')
    run(pkg, env, pkg, 'autoconf')
    print('exports\tlink\tdll_bytes\tpublic_symbols\trust_v0_symbols', flush=True)
    darwin = sys.platform == 'darwin'
    prefix = '_' if darwin else ''
    required = {prefix + 'R_init_mxbench', prefix + '_ReaderForPackage'}
    if elf:
        required.add('_ReaderFromArchive')
    nm = ['nm', '-gUj'] if darwin else ['nm', '-D', '--defined-only', '-j']
    for n in (0, 2):
        generate(pkg, n, 0)
        if n:
            path = src / 'rust/exports.rs'
            path.write_text('use miniextendr_api::miniextendr;\n' + path.read_text())
        # Check the shipped template, including its opt-out. Only the ordinary
        # link serves as the independent oracle for expected dynamic exports.
        for mode in (('elf-archive', 'standard') if elf else ('standard',)):
            if elf:
                env['MINIEXTENDR_DEAD_STRIP'] = '0' if mode == 'standard' else '1'
            run(pkg, env, pkg, 'bash', './configure')
            run(pkg, env, src, 'R', 'CMD', 'SHLIB', '-o', 'mxbench.so', 'stub.c', 'probe.c')
            run(pkg, env, pkg, 'Rscript', '--vanilla', str(HERE / 'check-exports.R'), str(n), '0')
            dll = src / 'mxbench.so'
            names = set(subprocess.check_output([*nm, dll], text=True).splitlines())
            missing = required - names
            if missing:
                raise ValueError(f'Native exports lost: {missing}')
            rust = sum(s.startswith(prefix + '_R') for s in names - required)
            print(n, mode, dll.stat().st_size, len(names), rust, sep='\t', flush=True)
            if elf:
                wrappers = [(pkg / f).read_bytes() for f in ('R/mxbench-wrappers.R', 'src/rust/wasm_registry.rs')]
                if mode == 'elf-archive':
                    localized = names
                    expected = wrappers
                    digest = archive_hash(src)
                    if n:
                        check_version_scripts(pkg, env, nm, localized)
                else:
                    public = names - rust_symbols(names)
                    if archive_hash(src) != digest:
                        raise ValueError('Cargo archive changed between ELF links')
                    if localized != public:
                        raise ValueError(f'ELF export mismatch: {localized ^ public}')
                    if wrappers != expected:
                        raise ValueError('ELF links generated different R or wasm wrappers')


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--footprint', action='store_true', help='measure empty and two-export release DLLs')
    p.add_argument('--sizes', nargs='+', type=int, default=[10, 100, 1000, 5000])
    p.add_argument('--rounds', type=int, default=1)
    p.add_argument('--profile', choices=['release', 'dev'], default='release')
    p.add_argument('--core', action='store_true', help='compare monorepo core CGU=1 with the Cargo default')
    p.add_argument('--runtime', type=Path, action='append', help='checkout to compile against; repeat for A/B')
    p.add_argument('--elf', action='store_true', help='compare archive-derived ELF localization and section GC against a normal link')
    args = p.parse_args()
    if args.elf and not sys.platform.startswith('linux'):
        p.error('--elf requires a native Linux runner')
    if min(args.sizes + [args.rounds]) < 1:
        p.error('sizes and rounds must be positive')
    root = Path(os.environ.get('CARGO_TARGET_DIR', Path.home() / '.cargo-target')).resolve()
    root.mkdir(exist_ok=True, parents=True)
    work = Path(tempfile.mkdtemp(prefix='mx-exports-', dir=root))
    print(f'Fixtures and logs: {work}', file=sys.stderr)
    if args.footprint or args.elf:
        return footprint(work, ROOT, args.elf)
    cases = []
    for index, runtime in enumerate(args.runtime or [ROOT]):
        for variant in (['one', 'default'] if args.core else ['standalone']):
            pkg = scaffold(work / f'{index}-{variant}', runtime.resolve(), variant)
            env = dict(os.environ, CARGO_PROFILE=args.profile, CARGO_TARGET_DIR=str(pkg / 'rust-target'),
                       RUSTC_WRAPPER='', RUSTC_WORKSPACE_WRAPPER='')
            generate(pkg, 1, 0)
            run(pkg, env, pkg, 'autoconf')
            run(pkg, env, pkg, 'bash', './configure')
            print(f'Warming {runtime} ({variant})', file=sys.stderr, flush=True)
            build(pkg, env, 1, 0)
            cases.append((str(runtime.resolve()), variant, pkg, env))
    print('runtime\tprofile\tcore\tround\texports\tcore_s\tbridge_s\tbuild_s\tdll_bytes', flush=True)
    edit = 0
    for iteration in range(1, args.rounds + 1):
        for n in args.sizes:
            edit += 1
            for runtime, variant, pkg, env in cases:
                times, elapsed, size = build(pkg, env, n, edit)
                print(runtime, args.profile, variant, iteration, n, times.get('benchcore', '-'),
                      times['mxbench'], f'{elapsed:.4f}', size, sep='\t', flush=True)
        # Reverse each size's comparison on the next pass, even with an even number of sizes.
        cases.reverse()


if __name__ == '__main__':
    if 'MX_TIMINGS' in os.environ:
        sys.exit(rustc(sys.argv[1:]))
    main()
