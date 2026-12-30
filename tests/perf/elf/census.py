"""Count on-disk ELF bytes and non-overlapping named text ranges."""
from collections import Counter
from pathlib import Path
import re
import subprocess as sp
import sys
import tempfile


def category(name, package):
    if name.startswith('C_' + package.replace('.', '_') + '_'):
        return 'frame' if '_mx_frame_' in name else 'entry'
    if 'trampoline' in name or 'unwind_protect' in name:
        return 'unwind callbacks'
    if 'C_' + package.replace('.', '_') + '_' in name:
        return 'wrapper related'
    if 'miniextendr_api' in name:
        if 'externalptr' in name or '::abi::' in name:
            return 'externalptr/abi'
        if 'from_r' in name or 'into_r' in name or 'convert' in name:
            return 'conversions'
        if '::registry' in name or 'wrapper' in name:
            return 'registry'
        return 'other runtime'
    if name.startswith(('std::', 'alloc::', 'core::', '<std::', '<core::', '<alloc::')):
        return 'std/core/alloc'
    return 'other'


def census(dll, package):
    size = dll.stat().st_size
    sections = Counter()
    headers = sp.check_output(['readelf', '-WS', dll], text=True)
    for line in headers.splitlines():
        match = re.match(r'^\s*\[\s*\d+\]\s+(\S+)\s+(\S+)\s+\w+\s+\w+\s+(\w+)', line)
        if match and match[2] not in ('NOBITS', 'NULL') and match[1] != 'NULL':
            sections[match[1]] += int(match[3], 16)
    sections['headers/padding'] = size - sum(sections.values())
    assert sections['headers/padding'] >= 0 and sections['.text'] > 0
    symbols = sp.check_output(['nm', '-nS', '--defined-only', dll], text=True).splitlines()
    entries = [s.split(None, 3) for s in symbols if re.match(r'^\w+ \w+ [Tt] ', s)]
    decoded = sp.check_output(['c++filt', '-s', 'rust', '-n'], text=True,
                              input=''.join(row[3] + '\n' for row in entries)).splitlines()
    assert len(entries) == len(decoded)
    code = Counter()
    end = 0
    for (pc, length, _, _), name in zip(entries, decoded):
        pos = int(pc, 16)
        stop = pos + int(length, 16)
        code[category(name, package)] += max(0, stop - max(pos, end))
        end = max(stop, end)
    code['unnamed/padding'] = sections['.text'] - sum(code.values())
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp) / 'copy.so'
        sp.run(['strip', '--strip-unneeded', '-o', out, dll], check=True)
        print('CENSUS', package, dll.name, size, 'stripped copy', out.stat().st_size,
              'sections', dict(sections.most_common()), 'text', dict(code.most_common()), flush=True)


if __name__ == '__main__':
    census(Path(sys.argv[1]), sys.argv[2])
