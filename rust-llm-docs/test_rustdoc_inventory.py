import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


HERE = Path(__file__).parent
EMPTY_GENERICS = {"params": [], "where_predicates": []}


def impl_item(item_id, trait, for_type, filename, line):
    return {
        "id": item_id,
        "crate_id": 0,
        "name": None,
        "docs": None,
        "visibility": "public",
        "span": {"filename": filename, "begin": [line, 1], "end": [line, 2]},
        "inner": {
            "impl": {
                "is_unsafe": False,
                "generics": EMPTY_GENERICS,
                "provided_trait_methods": [],
                "trait": {"path": trait, "id": 0, "args": None},
                "for": for_type,
                "items": [],
                "is_negative": False,
                "is_synthetic": False,
                "blanket_impl": None,
            }
        },
    }


def path_type(name, element):
    return {
        "resolved_path": {
            "path": name,
            "id": 0,
            "args": {
                "angle_bracketed": {
                    "args": [{"type": element}],
                    "constraints": [],
                }
            },
        }
    }


def run_renderer(script, items):
    with tempfile.TemporaryDirectory() as temp_dir:
        json_path = Path(temp_dir) / "fixture.json"
        json_path.write_text(json.dumps({"index": items}))
        result = subprocess.run(
            [sys.executable, str(HERE / script), str(json_path)],
            check=True,
            capture_output=True,
            text=True,
        )
    return result.stdout.replace(str(json_path), "fixture.json")


class InventoryOrderingTests(unittest.TestCase):
    def test_inventory_preserves_trait_inputs_and_predicates(self):
        record = impl_item(1, "From", {"generic": "T"}, "/cache/pkg/src/lib.rs", 12)
        impl = record["inner"]["impl"]
        impl["trait"] = path_type("From", {"generic": "E"})["resolved_path"]
        impl["generics"] = {
            "params": [{"name": "E", "kind": {"type": {}}}],
            "where_predicates": [{"bound_predicate": {
                "type": {"generic": "E"},
                "bounds": [{"trait_bound": {"trait": {"path": "Error"}}}],
            }}],
        }
        rendered = run_renderer("rustdoc_impl_inventory.py", {"1": record})
        self.assertIn("impl<E> From<E> for T where E: Error", rendered)
        self.assertIn("src/lib.rs:12", rendered)
        self.assertNotIn("/cache/", rendered)

    def test_impl_inventory_does_not_depend_on_json_object_order(self):
        records = [
            impl_item(1, "TryFromSexp", {"primitive": "u8"}, "a.rs", 10),
            impl_item(2, "TryFromSexp", {"primitive": "i8"}, "a.rs", 10),
            impl_item(3, "TryFromSexp", {"primitive": "u16"}, "b.rs", 20),
            impl_item(4, "TryFromSexp", {"primitive": "i16"}, "b.rs", 20),
            impl_item(5, "IntoR", {"primitive": "u8"}, "c.rs", 30),
            impl_item(6, "IntoR", {"primitive": "i8"}, "c.rs", 30),
            impl_item(7, "IntoR", {"primitive": "u16"}, "d.rs", 40),
            impl_item(8, "IntoR", {"primitive": "i16"}, "d.rs", 40),
        ]
        forward = {str(record["id"]): record for record in records}
        reverse = {str(record["id"]): record for record in reversed(records)}

        self.assertEqual(
            run_renderer("rustdoc_impl_inventory.py", forward),
            run_renderer("rustdoc_impl_inventory.py", reverse),
        )

    def test_manual_inventory_does_not_depend_on_json_object_order(self):
        vec_types = [
            path_type("Vec", {"primitive": primitive})
            for primitive in ("i8", "i16", "i32")
        ]
        box_types = [
            path_type("Box", {"slice": {"primitive": primitive}})
            for primitive in ("u8", "u16", "u32")
        ]
        records = [
            impl_item(index, "From", for_type, "manual.rs", index)
            for index, for_type in enumerate(vec_types + box_types, start=1)
        ]
        forward = {str(record["id"]): record for record in records}
        reverse = {str(record["id"]): record for record in reversed(records)}

        report = run_renderer("rustdoc_manual_vs_macro.py", forward)
        self.assertIn("`Vec<_>`: 3 single", report)
        self.assertEqual(report, run_renderer("rustdoc_manual_vs_macro.py", reverse))

    def test_comparison_distinguishes_repeated_and_unknown_locations(self):
        records = {
            str(i): impl_item(i, "From", path_type("std::collections::VecDeque", {"generic": f"T{i}"}), "a.rs", line)
            for i, line in enumerate([4, 4, 8, 8, 8, 8, 8, 8])
        }
        records["3"]["crate_id"] = 1
        records["4"]["inner"]["impl"]["blanket_impl"] = {"generic": "T"}
        records["5"]["inner"]["impl"]["is_synthetic"] = True
        records["6"]["span"] = records["7"]["span"] = None
        report = run_renderer("rustdoc_manual_vs_macro.py", records)
        self.assertIn("5 local impls, 2 known source locations", report)
        self.assertIn("`VecDeque<_>`: 1 single, 2 at repeated locations", report)
        self.assertIn("a.rs:8", report)
        self.assertNotIn("hand-rolled", report)
        self.assertIn("No shape meets the comparison threshold.", report)


if __name__ == "__main__":
    unittest.main()
