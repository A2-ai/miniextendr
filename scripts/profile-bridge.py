#!/usr/bin/env python3
"""Summarize rustc's mono-item estimates and unoptimized LLVM IR for rpkg."""

import argparse
from collections import Counter
import json
from pathlib import Path


def functions(path):
    # Rustc prints a demangled name above most definitions. Unmangled C entry
    # points have no such comment. Keep the pass streaming: the IR is large.
    comment = None
    name = None
    with path.open('rb') as ir:
        for line in ir:
            if name is not None:
                if line.startswith(b'}'):
                    yield name.decode(errors='replace'), lines
                    name = None
                elif line.startswith(b'  ') and line[2:3] != b';':
                    lines += 1
            elif line.startswith(b'define '):
                symbol = line.split(b'@', 1)[1].split(b'(', 1)[0].strip(b'"')
                name = comment if comment and symbol.startswith(b'_R') else symbol
                lines = 0
                comment = None
            elif not line.startswith(b'; Function Attrs:'):
                comment = line[2:].rstrip() if line.startswith(b'; ') else None


def family(name):
    if name.startswith('C_miniextendr__mx_frame_'):
        return 'frame entries'
    if name.startswith('C_miniextendr_'):
        return 'other C entries'
    if name.startswith('miniextendr::') and '::C_miniextendr_' in name.split('::<', 1)[0]:
        return 'bridge entry helpers'
    if name.startswith('miniextendr_api::unwind_protect::'):
        return 'unwind: ' + name.split('::<', 1)[0].split('::', 2)[2]
    if name.startswith('miniextendr_api::frame::'):
        return 'API frame helpers'
    if name.startswith('miniextendr_api::externalptr::'):
        return 'API external pointer helpers'
    return 'remaining functions'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('ir', type=Path)
    parser.add_argument('mono', type=Path)
    args = parser.parse_args()
    counts = Counter()
    sizes = Counter()
    raise_sites = Counter()
    sourced = ('miniextendr_api::unwind_protect::raise_rust_condition_via_stop::<'
               'miniextendr_api::unwind_protect::with_r_unwind_protect_sourced<')
    for name, lines in functions(args.ir):
        if name.startswith(sourced):
            raise_sites[name.rsplit('::', 1)[1].rstrip('>')] += 1
        key = family(name)
        counts[key] += 1
        sizes[key] += lines
    print('definitions  body lines  group')
    for key, size in sizes.most_common():
        print(f'{counts[key]:11,d} {size:11,d}  {key}')
    print(f'{sum(counts.values()):11,d} {sum(sizes.values()):11,d}  total')
    unwind = sum(size for key, size in sizes.items() if key.startswith('unwind: '))
    print(f'Unwind subtotal: {unwind:,} ({unwind / sum(sizes.values()):.1%})')
    print('Condition raises from with_r_unwind_protect_sourced:', dict(raise_sites))
    items = json.loads(args.mono.read_bytes())
    print('\ninstances   total estimate  generic item (rustc size units, not IR lines)')
    generic = [item for item in items if item['instantiation_count'] > 1]
    for item in sorted(generic, key=lambda x: -x['total_estimate'])[:15]:
        print(f"{item['instantiation_count']:9,d} {item['total_estimate']:16,d}  {item['name']}")


if __name__ == '__main__':
    main()
