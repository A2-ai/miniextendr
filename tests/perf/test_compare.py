import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import compare


class Comparisons(unittest.TestCase):
    def test_byte_counts_keep_all_digits(self):
        self.assertIn("1919240 → 1919241", compare.cell(1919240.0, 1919241.0))

    def test_summary(self):
        with tempfile.TemporaryDirectory() as tmp:
            current = Path(tmp)
            previous = current / "before"
            previous.mkdir()
            header = "operation,median_ns,bytes,allocations,iterations,collections,commit,R\n"
            (previous / "field-reads.csv").write_text(header +
                "dollar,200,0,NA,20000,2,abc,4.5\nold,1,1,1,10,1,abc,4.5\n")
            (current / "field-reads.csv").write_text(header +
                "new,2,1,1,10,0,def,4.6\ndollar,150,8,NA,10000,1,def,4.6\n")
            for path, seconds, crates in [(previous, 10, 4), (current, 12, 1)]:
                (path / "installs.csv").write_text(
                    f"install,seconds,crates,commit,R\ncold,{seconds},{crates},local,4.6\n")
            self.assertIn("establishes a baseline", compare.report(current))
            text = compare.report(current, previous)
            self.assertIn("`abc` (R 4.5) → `def` (R 4.6)", text)
            self.assertIn("200 → 150 (-25.0%) | 0 → 8 (+8 absolute) | n/a | 1 (=)", text)
            self.assertIn("new (new)", text)
            self.assertIn("old (removed)", text)
            self.assertIn("10 → 12 (+20.0%) | 4 → 1 (-75.0%)", text)
            self.assertNotIn("Pigworld", text)

            header = "pigworld,value,commit,R\n"
            (current / "pigworld.csv").write_text(header + "DLL (bytes),80,def,4.6\n")
            first = compare.report(current, previous)
            self.assertIn("Pigworld: `def` (R 4.6)", first)
            self.assertIn("DLL (bytes) | 80", first)
            self.assertIn("10 → 12 (+20.0%)", first)
            (previous / "pigworld.csv").write_text(header + "DLL (bytes),100,abc,4.5\n")
            self.assertIn("DLL (bytes) | 100 → 80 (-20.0%)", compare.report(current, previous))

    @patch.dict(os.environ, GITHUB_RUN_NUMBER="8")
    @patch("compare.subprocess.check_output")
    def test_reruns_and_expiry(self, api):
        api.side_effect = [
            '{"workflow_runs":[{"id":9,"run_number":9},{"id":8,"run_number":8},'
            '{"id":7,"run_number":7},{"id":6,"run_number":6}]}',
            '{"artifacts":[{"name":"field-reads","expired":true},{"name":"install-times","expired":false}]}',
            '{"artifacts":[{"name":"field-reads","expired":false},{"name":"install-times","expired":false}]}',
        ]
        self.assertEqual(compare.history(), (6, ["field-reads", "install-times"]))
        self.assertIn("runs/7/artifacts", api.call_args_list[1].args[0][-1])
        api.side_effect = ['{"workflow_runs":[]}']
        self.assertEqual(compare.history(), (None, []))

    @patch.dict(os.environ, GITHUB_RUN_NUMBER="8")
    @patch("compare.subprocess.check_output")
    def test_pigworld_artifact(self, api):
        for expired in ("true", "false"):
            api.side_effect = [
                '{"workflow_runs":[{"id":7,"run_number":7}]}',
                '{"artifacts":[{"name":"field-reads","expired":false},'
                '{"name":"install-times","expired":false},'
                '{"name":"pigworld-metrics","expired":' + expired + '}]}'
            ]
            artifacts = ["field-reads", "install-times"]
            if expired == "false":
                artifacts.append("pigworld-metrics")
            self.assertEqual(compare.history(), (7, artifacts))


if __name__ == "__main__":
    unittest.main()
