"""Coverage for scoring a selected benchmark corpus through the CLI."""

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


SCORE = Path(__file__).with_name("score.py")
WEATHER = {"location": "test", "unit": "celsius", "days": 1, "include_hourly": False}


class ScoreSubsetTests(unittest.TestCase):
    def score(self, rows):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            results = root / "results"
            results.mkdir()
            cases = []
            outputs = []
            for i, (expect, output) in enumerate(rows):
                cases.append({
                    "id": str(i), "schema": "weather",
                    "group": "syntax" if expect == "value" else "trap",
                    "category": "sample", "expect": expect,
                    "expected": WEATHER if expect == "value" else None,
                })
                outputs.append({"id": str(i), "output": output})
            corpus = root / "cases.jsonl"
            corpus.write_text("".join(json.dumps(row) + "\n" for row in cases))
            (results / "sample.jsonl").write_text("".join(json.dumps(row) + "\n" for row in outputs))
            (results / "sample.timing.json").write_text(json.dumps({
                "language": "python", "versions": {}, "reps": 1,
                "bytes_per_pass": 100, "samples_ns": [1000] * len(rows),
            }))
            run = subprocess.run(
                [sys.executable, str(SCORE), "--corpus", str(corpus), "--results", str(results)],
                capture_output=True, text=True, check=False,
            )
            self.assertEqual(run.returncode, 0, run.stderr)
            return run.stdout, json.loads((results / "summary.json").read_text())["sample"]["totals"]

    def test_reject_only(self):
        stdout, totals = self.score([("reject", None), ("reject", WEATHER)])
        self.assertIn("pass n/a", stdout)
        self.assertEqual(totals, {"value_cases": 0, "passed": 0, "reject_cases": 2,
                                  "correct": 1, "wrong_fix": 1})

    def test_value_only(self):
        stdout, totals = self.score([("value", WEATHER), ("value", None)])
        self.assertIn("pass 1/2", stdout)
        self.assertEqual(totals, {"value_cases": 2, "passed": 1, "reject_cases": 0,
                                  "correct": 1, "wrong_fix": 0})

    def test_mixed(self):
        stdout, totals = self.score([("value", WEATHER), ("reject", None)])
        self.assertIn("pass 1/1", stdout)
        self.assertEqual(totals, {"value_cases": 1, "passed": 1, "reject_cases": 1,
                                  "correct": 2, "wrong_fix": 0})


if __name__ == "__main__":
    unittest.main()
