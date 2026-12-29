"""Verify the benchmark's expected values against the same schemas as its scorer."""

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from jsonschema import Draft202012Validator


BENCH = Path(__file__).resolve().parent


class CorpusTruthTests(unittest.TestCase):
    def test_generated_values_satisfy_their_schemas(self):
        validators = {
            schema.stem: Draft202012Validator(json.loads(schema.read_text()))
            for schema in (BENCH / "schemas").glob("*.json")
        }
        self.assertTrue(validators, "no benchmark schemas found")
        seen = set()
        with tempfile.TemporaryDirectory() as tmp:
            corpus = Path(tmp) / "cases.jsonl"
            subprocess.run(
                [sys.executable, str(BENCH / "corpus" / "gen.py"), "--seed", "20261126",
                 "--per-schema", "30", "--out", str(corpus)],
                capture_output=True, text=True, check=True,
            )
            with corpus.open() as rows:
                for line in rows:
                    row = json.loads(line)
                    if row["expect"] != "value":
                        continue
                    error = next(validators[row["schema"]].iter_errors(row["expected"]), None)
                    if error is not None:
                        self.fail(f"{row['id']}: {error.json_path}: {error.message}")
                    seen.add(row["schema"])
        self.assertEqual(seen, set(validators))


if __name__ == "__main__":
    unittest.main()
