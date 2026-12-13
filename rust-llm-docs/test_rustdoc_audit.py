import unittest

from rustdoc_audit import audit
from rustdoc_megadoc import generate_megadoc
from test_rustdoc_inventory import impl_item
from test_rustdoc_megadoc import item


def fixture():
    # Two public aliases for a definition in a private module. The prelude
    # also glob-imports the root, forming a cycle.
    items = [
        item(0, "dep", {"module": {"items": [1, 4, 5]}}),
        item(1, "hidden", {"module": {"items": [2, 3]}}, visibility="default"),
        item(2, "Inner", {"struct": {"kind": "unit", "impls": []}}),
        item(3, "Private", {"struct": {"kind": "unit", "impls": []}}),
        item(4, None, {"use": {"name": "Report", "source": "hidden::Inner",
                               "id": 2, "is_glob": False}}),
        item(5, "prelude", {"module": {"items": [6, 7]}}),
        item(6, None, {"use": {"name": "Other", "source": "hidden::Inner",
                               "id": 2, "is_glob": False}}),
        item(7, None, {"use": {"name": "", "source": "crate", "id": 0, "is_glob": True}}),
    ]
    return {
        "root": 0, "crate_version": "1.0", "index": {str(i["id"]): i for i in items},
        "paths": {"2": {"path": ["dep", "hidden", "Inner"], "kind": "struct", "crate_id": 0}},
    }


def framework():
    target = {"resolved_path": {"id": 10, "path": "dep::Report"}}
    items = [
        item(0, "api", {"module": {"items": [1]}}),
        item(1, None, {"use": {"name": "Report", "source": "dep::Report",
                               "id": 10, "is_glob": False}}),
        impl_item(2, "Condition", target, "src/errors.rs", 12),
        impl_item(3, "Unrelated", {"resolved_path": {"id": 11, "path": "Report"}}, "a.rs", 1),
        impl_item(4, "Automatic", target, "a.rs", 2),
        impl_item(5, "Blanket", target, "a.rs", 3),
        impl_item(6, "Negative", target, "a.rs", 4),
    ]
    items[4]["inner"]["impl"]["is_synthetic"] = True
    items[5]["inner"]["impl"]["blanket_impl"] = {"generic": "T"}
    items[6]["inner"]["impl"]["is_negative"] = True
    return {
        "root": 0, "crate_version": "0.1", "index": {str(i["id"]): i for i in items},
        "external_crates": {"8": {"name": "dep"}, "9": {"name": "other"}},
        "paths": {
            "10": {"path": ["dep", "hidden", "Inner"], "kind": "struct", "crate_id": 8},
            "11": {"path": ["other", "hidden", "Inner"], "kind": "struct", "crate_id": 9},
        },
    }


class AuditTests(unittest.TestCase):
    def test_digest_uses_public_path_and_skips_unreachable_items(self):
        rendered = generate_megadoc(fixture())
        self.assertIn("### `Report`", rendered)
        self.assertIn("### Re-export `prelude::Other`", rendered)
        self.assertNotIn("### `hidden::Inner`", rendered)
        self.assertNotIn("Private", rendered)

    def test_direct_evidence_survives_renames_and_different_local_ids(self):
        report = audit(framework(), fixture(), "miniextendr-api/dep")
        self.assertIn("implements traits directly on 1.", report)
        self.assertEqual(report.count("| struct |"), 1)
        self.assertIn("| `Report` | struct | `Report` | `impl Condition for dep::Report`", report)
        self.assertIn("src/errors.rs:12", report)
        for excluded in ("Unrelated", "Automatic", "Blanket", "Negative"):
            self.assertNotIn(excluded, report)

    def test_multiple_upstream_crate_ids_are_ambiguous(self):
        api = framework()
        api["external_crates"]["9"]["name"] = "dep"
        with self.assertRaisesRegex(ValueError, "multiple versions"):
            audit(api, fixture(), "miniextendr-api/dep")

    def test_local_glob_exposes_an_alias_without_a_direct_impl(self):
        dep = fixture()
        dep["index"]["5"]["inner"]["module"]["items"].append(8)
        dep["index"]["8"] = item(8, None, {"use": {
            "name": "", "source": "hidden", "id": 1, "is_glob": True,
        }})
        dep["index"]["3"]["inner"] = {"type_alias": {
            "generics": {}, "type": {"resolved_path": {"id": 2, "path": "Report"}},
        }}
        dep["paths"]["3"] = {
            "path": ["dep", "hidden", "Private"], "kind": "type_alias", "crate_id": 0,
        }
        rendered = audit(framework(), dep, "miniextendr-api/dep")
        self.assertIn("| `prelude::Private = Report` | type_alias | — | — |", rendered)
        self.assertIn("implements traits directly on 1.", rendered)
