"""Install a release scaffold with lld and call the generated APIs from R."""

import os
from pathlib import Path
import runpy
import subprocess
import sys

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
stopifnot(identical(ns$retained_value(41L), 41L))
x <- ns$RetainedNumber$new(42L)
stopifnot(identical(ns$RetainedNumber$RetainedRead$read_value(x), 42L))
'''


def main(work):
    bench = runpy.run_path(str(Path(__file__).with_name('bench-exports.py')))
    pkg = bench['scaffold'](work, bench['ROOT'], 'standalone')
    (pkg / 'src/rust/exports.rs').write_text(RUST)
    with (pkg / 'DESCRIPTION').open('a') as desc:
        desc.write('Title: Link Check\nDescription: Check installed registration.\nLicense: MIT\n'
                   'Author: Test\nMaintainer: Test <test@example.org>\n')
    lib = work / 'library'
    lib.mkdir()
    config = work / 'Makevars'
    config.write_text('override SHLIB_LD := $(SHLIB_LD) -fuse-ld=lld -Wl,-v\n')
    env = dict(os.environ, R_MAKEVARS_USER=str(config), CARGO_PROFILE='release',
               CARGO_TARGET_DIR=str(work / 'target'), R_PROFILE_USER='/dev/null')
    subprocess.run(['autoconf'], cwd=pkg, check=True)
    subprocess.run(['bash', './configure'], cwd=pkg, env=env, check=True)
    install = subprocess.run(['R', 'CMD', 'INSTALL', '--library=' + str(lib), pkg],
                             env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    print(install.stdout, flush=True)
    install.check_returncode()
    flags = (pkg / 'rust-target/rust-link.rsp').read_text()
    if 'LLD ' not in install.stdout or '--gc-sections' not in flags:
        raise RuntimeError('expected an lld link with Rust symbol localization enabled')
    subprocess.run(['Rscript', '--vanilla', '-e', CHECK, lib], check=True)


if __name__ == '__main__':
    main(Path(sys.argv[1]).resolve())
