"""One two-export release archive; compare installed R and linker options on native Ubuntu."""
from collections import Counter
from pathlib import Path
import hashlib
import json
import os
import re
import runpy
import shutil
import subprocess as sp
import sys

HERE = Path(__file__).resolve().parent
BENCH = runpy.run_path(str(HERE / 'bench-exports.py'))
CHECK = '''
lib <- normalizePath(commandArgs(TRUE)[1], mustWork=TRUE)
ns <- loadNamespace('mxbench', lib.loc=lib)
dll <- getLoadedDLLs()[['mxbench']]
stopifnot(identical(normalizePath(dll[['path']]), file.path(lib,'mxbench/libs/mxbench.so')))
calls <- getDLLRegisteredRoutines(dll)$.Call
stopifnot(!anyDuplicated(names(calls)), length(calls)>=2L,
          identical(ns$bench_00001(c(0,1,2)),2), identical(ns$bench_00002(c(0,1,2)),5))
e <- tryCatch(ns$bench_00001('bad'), error=identity)
stopifnot(inherits(e,'error'))
writeLines(c(sort(paste(names(calls),vapply(calls,`[[`,integer(1),'numParameters'))),
             class(e), conditionMessage(e), deparse(conditionCall(e))),file.path(lib,'calls'))
'''


def output(*args):
    return sp.check_output(args, text=True)


def sections(dll):
    pattern = r'^\s*\[\s*\d+\]\s+(\.\S+)\s+\S+\s+\w+\s+(\w+)\s+(\w+)'
    return {name: (int(offset, 16), int(size, 16)) for name, offset, size in
            re.findall(pattern, output('readelf', '-WS', dll), re.M)}


def origins(dll):
    # Account for the .debug_info section by compilation unit, not by guessing
    # the owner of the other (shared) DWARF string and line tables.
    raw = output('readelf', '--debug-dump=info', '--dwarf-depth=1', dll)
    totals = Counter()
    for unit in raw.split('Compilation Unit @ offset ')[1:]:
        length = re.search(r'Length:\s+(0x[0-9a-f]+|[0-9]+)\s+\((32|64)-bit\)', unit)
        name = re.search(r'DW_AT_name\s*:\s*(.*)', unit)
        if not (name and length):
            raise ValueError(unit[:400])
        source = name[1].split(': ')[-1]
        key = source.split('.')[0].split('/')[0]
        totals[key or source[:60]] += int(length[1], 0) + (4 if length[2]=='32' else 12)
    assert sum(totals.values()) == sections(dll)['.debug_info'][1], totals
    print('ORIGINS', totals.most_common(20))


def inspect(dll, label, reference):
    lib = dll.parents[2]
    sp.run(['Rscript', '--vanilla', '-e', CHECK, lib], check=True)
    sec = sections(dll)
    data = dll.read_bytes()
    def chunk(name):
        pos, size = sec[name]
        return data[pos:pos+size]
    exports = sorted(output('nm', '-D', '--defined-only', '-j', dll).splitlines())
    assert {'R_init_mxbench','mx_debug_probe'} <= set(exports)
    probe = next(line.split()[0] for line in output('nm','-D',dll).splitlines() if line.endswith(' mx_debug_probe'))
    location = output('addr2line','-e',dll,probe).strip().split('/')[-1]
    debug = sum(size for name, (_, size) in sec.items() if name.startswith(('.debug', '.zdebug')))
    symbols = sum(sec.get(name,(0,0))[1] for name in ('.symtab','.strtab'))
    local = output('nm','--defined-only','-j',dll).splitlines() if symbols else []
    rust = sum(s.startswith('_R') for s in local)
    text = hashlib.sha256(chunk('.text')).hexdigest()[:16]
    print('RESULT',label,'bytes',len(data),'debug',debug,'sym',symbols,'rust_names',rust,
          'exports',len(exports),'probe',location,'text',text,'unwind',sec['.eh_frame'][1])
    signature = (exports,(lib/'calls').read_bytes(),sec['.text'][1],sec['.eh_frame'][1])
    if reference is not None:
        assert reference == signature, label
    if label.endswith(('default','compress')):
        assert debug and 'probe.c:' in location and rust, label
    if label.endswith(('ld-debug','copy-debug')):
        assert not debug and rust and 'probe.c:' not in location, label
    return signature


def main(root):
    root.mkdir()
    pkg = BENCH['scaffold'](root, BENCH['ROOT'], 'standalone')
    src = pkg/'src'
    BENCH['generate'](pkg, 2, 0)
    (src/'probe.c').write_text('int mx_debug_probe(int n) { return n + 1; }\n')
    (pkg/'DESCRIPTION').write_text('Package: mxbench\nVersion: 0.1.0\nTitle: Debug Check\n'
                                   'Description: Check installed diagnostics.\nLicense: MIT\n'
                                   'Author: Test\nMaintainer: Test <test@example.org>\n')
    sp.run(['autoconf'],cwd=pkg,check=True)
    config = root/'Makevars'
    env = dict(os.environ, R_MAKEVARS_USER=str(config), CARGO_PROFILE='release',
               CARGO_TARGET_DIR=str(root/'cargo'), R_PROFILE_USER='/dev/null')
    config.write_text('override SHLIB_LD := python3 '+str(Path(__file__).resolve())+
                      ' record '+str(root/'args')+' $(SHLIB_LD) -fuse-ld=bfd\n'
                      'override CFLAGS += -g\n$(file >'+str(root/'strip-setting')+',$(R_STRIP_SHARED_LIB))\n')
    sp.run(['bash','./configure'],cwd=pkg,env=env,check=True)
    ref = files = None
    for mode, flags, extra in [('default', [], {}), ('r-strip',['--strip'],{}),
                               ('r-debug',['--strip'],{'R_STRIP_SHARED_LIB':'strip --strip-debug'}),
                               ('ordinary-again',[],{})]:
        lib = root/mode
        lib.mkdir()
        sp.run(['R','CMD','INSTALL','--no-configure','--library='+str(lib),*flags,pkg],
               env={**env,**extra},check=True)
        dll = lib/'mxbench/libs/mxbench.so'
        print('R_STRIP_SHARED_LIB='+ (root/'strip-setting').read_text().strip(),mode)
        ref = inspect(dll, 'bfd-'+mode, ref)
        artifacts = (BENCH['archive_hash'](src),(src/'mxbench.so').read_bytes(),
                     (pkg/'R/mxbench-wrappers.R').read_bytes(), (src/'rust/wasm_registry.rs').read_bytes())
        if files is None:
            files = artifacts
            origins(dll)
            print('DIAGNOSTIC', (lib/'calls').read_text()[:620])
        assert files == artifacts, mode
        if not flags:
            assert dll.read_bytes() == files[1]
    # Replay the captured R driver on copies, preserving the original archive,
    # response file, R installation and compiler flags.
    cmd = json.loads((root/'args').read_text())
    assert '-fuse-ld=bfd' in cmd and '--gc-sections' in (pkg/'rust-target/rust-link.rsp').read_text()
    for ld in ('bfd','lld'):
        for mode, flags in [('default',[]),('ld-debug',['-Wl,--strip-debug']),
                            ('compress',['-Wl,--compress-debug-sections=zlib']),('copy-debug',None)]:
            label = ld+'-replay-'+mode
            lib = root/label
            shutil.copytree(root/'default'/'mxbench',lib/'mxbench',ignore=shutil.ignore_patterns('mxbench.so'))
            dll = lib/'mxbench/libs/mxbench.so'
            if flags is None:
                sp.run(['strip','--strip-debug','-o',dll,root/(ld+'-replay-default')/'mxbench/libs/mxbench.so'],check=True)
            else:
                args = cmd.copy()
                args[args.index('-fuse-ld=bfd')] = '-fuse-ld='+ld
                args[args.index('-o')+1] = str(dll)
                sp.run([*args,*flags],cwd=src,check=True)
            if mode=='default':
                local_ref = inspect(dll,label,None)
                assert local_ref[:2] == ref[:2]
            else:
                inspect(dll,label,local_ref)
    print('PASS: archive, warm source DLL, wrappers, wasm registry, exports, arities, successful and failing R calls')


if __name__ == '__main__':
    if sys.argv[1:2] == ['record']:
        Path(sys.argv[2]).write_text(json.dumps(sys.argv[3:]))
        os.execvp(sys.argv[3],sys.argv[3:])
    if sys.platform != 'linux' or not os.getenv('GITHUB_ACTIONS'):
        raise SystemExit('Run only on disposable native Ubuntu CI')
    main(Path(sys.argv[1]).resolve())
