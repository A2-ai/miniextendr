"""Install a real scaffold and exercise three distinct registration paths."""

import argparse
import json
import os
import sys
from pathlib import Path
import runpy
import subprocess as sp

HERE = Path(__file__).resolve().parent
BENCH = runpy.run_path(str(HERE / 'bench-exports.py'))

RUST = '''
#[miniextendr]
pub fn retained_value(x: i32) -> i32 { x }

#[miniextendr]
pub trait RetainedRead {
    fn read_value(&self) -> i32;
}

#[derive(miniextendr_api::ExternalPtr)]
pub struct RetainedNumber { value: i32 }

#[miniextendr(env)]
impl RetainedNumber {
    pub fn new(value: i32) -> Self { Self { value } }
}

#[miniextendr(env)]
impl RetainedRead for RetainedNumber {
    fn read_value(&self) -> i32 { self.value }
}
'''

CHECK = '''
lib <- normalizePath(commandArgs(TRUE)[1], mustWork = TRUE)
ns <- loadNamespace("mxbench", lib.loc = lib)
dll <- getLoadedDLLs()[["mxbench"]]
stopifnot(identical(normalizePath(dll[["path"]]), file.path(lib, "mxbench/libs/mxbench.so")))
calls <- getDLLRegisteredRoutines(dll)$.Call
stopifnot(identical(ns$retained_value(41L), 41L))
x <- ns$RetainedNumber$new(42L)
stopifnot(identical(ns$RetainedNumber$RetainedRead$read_value(x), 42L))
writeLines(sort(paste(names(calls), vapply(calls, `[[`, integer(1), "numParameters"))),
           file.path(lib, "calls"))
cat("function, constructor and trait passed; native routines:", length(calls), "\\n")
'''


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('linker', choices=('bfd', 'lld', 'darwin'))
    parser.add_argument('work', type=Path)
    parser.add_argument('--control', action='store_true')
    a = parser.parse_args()
    root = a.work.resolve()
    root.mkdir()
    pkg = BENCH['scaffold'](root, BENCH['ROOT'], 'standalone')
    src = pkg / 'src'
    (src / 'rust/exports.rs').write_text(RUST)
    (pkg / 'DESCRIPTION').write_text('Package: mxbench\nVersion: 0.1.0\nTitle: Link Check\n'
                                     'Description: Check installed registration.\nLicense: MIT\n'
                                     'Author: Test\nMaintainer: Test <test@example.org>\n')
    sp.run(['autoconf'], cwd=pkg, check=True)
    config = root / 'Makevars'
    config.write_text('' if a.linker == 'darwin' else
                      f'override SHLIB_LD := python3 {Path(__file__).resolve()} record {root}/args '
                      f'$(SHLIB_LD) -fuse-ld={a.linker} -Wl,-v\n')
    env = dict(os.environ, R_MAKEVARS_USER=str(config), CARGO_PROFILE='release',
               CARGO_TARGET_DIR=str(root / 'target'), R_PROFILE_USER='/dev/null')
    reference = None
    for mode in ('ordinary', 'default'):
        lib = root / mode
        lib.mkdir()
        if mode == 'ordinary':
            env['MINIEXTENDR_DEAD_STRIP'] = '0'
        else:
            env.pop('MINIEXTENDR_DEAD_STRIP', None)
        sp.run(['bash', './configure'], cwd=pkg, env=env, check=True)
        proc = sp.run(['R', 'CMD', 'INSTALL', '--library=' + str(lib), pkg], env=env,
                      stdout=sp.PIPE, stderr=sp.STDOUT, text=True)
        print(proc.stdout, flush=True)
        proc.check_returncode()
        banner = {'lld': 'LLD ', 'bfd': 'GNU ld', 'darwin': 'clang'}[a.linker]
        if banner not in proc.stdout:
            raise RuntimeError(f'{a.linker} did not run')
        sp.run(['Rscript', '--vanilla', '-e', CHECK, lib], check=True, env=env)
        installed = lib / 'mxbench/libs/mxbench.so'
        archive = BENCH['archive_hash'](src)
        files = [archive, (lib / 'calls').read_bytes(), (pkg / 'R/mxbench-wrappers.R').read_bytes(),
                 (src / 'rust/wasm_registry.rs').read_bytes()]
        print('RETENTION', a.linker, mode, installed.stat().st_size, archive.hex(), flush=True)
        if mode == 'ordinary':
            reference = files
        elif files != reference:
            raise RuntimeError('archive, native calls or wrapper outputs changed')
    rsp = pkg / 'rust-target/rust-link.rsp'
    if not rsp.stat().st_size:
        raise RuntimeError('localization did not run')
    if a.control:
        # Reproduce the old link on a disposable copy. No new Rust compilation.
        control = root / 'unprotected'
        control.mkdir()
        dll = control / 'mxbench.so'
        script = rsp.read_text().replace(',-z,nostart-stop-gc', '')
        if script == rsp.read_text():
            raise RuntimeError('no flag removed for negative control')
        args = json.loads((root / 'args').read_text())
        idx = args.index('@../rust-target/rust-link.rsp')
        args[args.index('-o') + 1] = str(dll)
        # Also check coexistence with a package-supplied version definition.
        for kind, prefix in [('named', 'PKG_1'), ('anonymous', '')]:
            spec = control / (kind + '.map')
            spec.write_text(prefix + ' { global: R_init_mxbench; };\n')
            for mode in ('ordinary', 'default'):
                cmd = args if mode == 'default' else args[:idx] + args[idx + 1:]
                proc = sp.run([*cmd, '-Wl,--version-script=' + str(spec)], cwd=src,
                              stdout=sp.PIPE, stderr=sp.STDOUT, text=True)
                print('VERSION-SCRIPT', a.linker, kind, mode, proc.returncode,
                      proc.stdout[-400:] if proc.returncode else '', flush=True)
        args[idx] = script.strip()
        sp.run(args, cwd=src, check=True)
        sp.run(['Rscript', '--vanilla', '-e', '''
            dll <- dyn.load(commandArgs(TRUE)[1]); calls <- getDLLRegisteredRoutines(dll)$.Call
            cat("CONTROL registered:", length(calls), "\\n")
            ''', dll], env=env, check=True)


if __name__ == '__main__':
    if sys.argv[1:2] == ['record']:
        Path(sys.argv[2]).write_text(json.dumps(sys.argv[3:]))
        os.execvp(sys.argv[3], sys.argv[3:])
    main()
