from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from rustdoc_macro_inventory import render, syntax_sections


class MacroInventoryTests(unittest.TestCase):
    def test_scoped_tables_preserve_pairs_escapes_and_effects(self):
        table = r'''| On the parameter | On the inherent method | Effect |
|---|---|---|
| `no_na` | `no_na(x)` | Reject missing values \| not NULL. |'''
        text = f'''# Functions
## Parameters
{table}

## Unrelated
| Attribute | `call = wrapper` | `call = caller` |
|---|---|---|
| `caller` | yes | no |

# Methods
| Attribute | Effect |
|---|---|
| `serialize` | Complete return. |'''
        sections = list(syntax_sections(text, set()))
        self.assertEqual(sections[0], (3, 'Functions → Parameters', table))
        self.assertEqual(len(sections), 2)
        self.assertEqual(sections[1][1], 'Methods')
        self.assertIn('Complete return.', sections[1][2])

    def test_inline_mentions_are_local_and_skip_fenced_code(self):
        text = '''# Field
`#[dataframe(width = 3)]` or `#[other]`. `#[dataframe(width = 3)]`
```compile_fail
# Not a heading
`#[dataframe(typo)]`
| Attribute | Effect |
```
`#[dataframe(skip)]`
## Nested
`#[dataframe(names = ["a", "b"])]`'''
        self.assertEqual(list(syntax_sections(text, {'dataframe'})), [
            (2, 'Field', '- `#[dataframe(width = 3)]`'),
            (8, 'Field', '- `#[dataframe(skip)]`'),
            (10, 'Field → Nested', '- `#[dataframe(names = ["a", "b"])]`'),
        ])

    def test_declarations_and_selected_repo(self):
        index = {'0': {'inner': {'module': {'items': [1, 2, 3, 4]}}}}
        for i, (name, kind, helpers) in enumerate([
            ('Z', 'derive', ['altrep']), ('A', 'derive', ['altrep', 'r_data']),
            ('entry', 'attr', []), ('list', 'bang', []), ('Unreachable', 'derive', ['hidden']),
        ], 1):
            index[str(i)] = {
                'id': i, 'crate_id': 0, 'visibility': 'public', 'name': name,
                'inner': {'proc_macro': {'kind': kind, 'helpers': helpers}},
                'docs': '`#[altrep(field = "x")]`' if i == 1 else None,
            }
        with TemporaryDirectory() as tmp:
            repo = Path(tmp)
            manual = repo / 'docs/MINIEXTENDR_ATTRIBUTE.md'
            manual.parent.mkdir()
            manual.write_text('## Struct\n| Syntax | Result |\n|---|---|\n| `list` | [A list](LIST.md#types) or [a value](#values) |')
            config = repo / 'miniextendr-macros/src/crate_config.rs'
            config.parent.mkdir(parents=True)
            config.write_text('''const KEY: &str = "package.metadata.miniextendr.source_tags";
if full == "package.metadata.miniextendr.altrep_min_bytes" {
// "package.metadata.miniextendr.comment"
''')
            result = render({'root': 0, 'index': index}, repo)
            reverse = dict(reversed(list(index.items())))
            self.assertEqual(result, render({'root': 0, 'index': reverse}, repo))
        self.assertIn('`#[altrep]` → `A`, `Z`', result)
        self.assertIn('`#[r_data]` → `A`', result)
        self.assertIn('`#[entry]`', result)
        self.assertIn('`list!`', result)
        self.assertNotIn('Unreachable', result)
        self.assertEqual(result.count('`#[altrep(field = "x")]`'), 1)
        self.assertIn('docs/MINIEXTENDR_ATTRIBUTE.md:2', result)
        self.assertIn('](../../docs/LIST.md#types)', result)
        self.assertIn('](../../docs/MINIEXTENDR_ATTRIBUTE.md#values)', result)
        self.assertIn('`source_tags`', result)
        self.assertIn('`altrep_min_bytes`', result)
        self.assertNotIn('comment', result)
