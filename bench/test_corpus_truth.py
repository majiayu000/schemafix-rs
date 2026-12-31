"""Verify the benchmark's expected values against the same schemas as its scorer."""

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from score import Referee, load_value


BENCH = Path(__file__).resolve().parent


class CorpusTruthTests(unittest.TestCase):
    def assert_valid_answers(self, schemas, rows):
        validators = {name: Referee(load_value(source)) for name, source in schemas.items()}
        self.assertTrue(validators, "no benchmark schemas found")
        seen = set()
        for line in rows:
            row = load_value(line)
            if row["expect"] != "value":
                continue
            error = next(validators[row["schema"]].iter_errors(row["expected"]), None)
            if error is not None:
                self.fail(f"{row['id']}: {error.json_path}: {error.message}")
            seen.add(row["schema"])
        self.assertEqual(seen, set(validators))

    def test_generated_values_satisfy_their_schemas(self):
        schemas = {p.stem: p.read_text() for p in (BENCH / "schemas").glob("*.json")}
        with tempfile.TemporaryDirectory() as tmp:
            corpus = Path(tmp) / "cases.jsonl"
            subprocess.run(
                [sys.executable, str(BENCH / "corpus" / "gen.py"), "--seed", "20261126",
                 "--per-schema", "30", "--out", str(corpus)],
                capture_output=True, text=True, check=True,
            )
            with corpus.open() as rows:
                self.assert_valid_answers(schemas, rows)

    def test_integer_values_and_bounds_are_exact(self):
        def row(number):
            return '{"id":"fixture","schema":"n","expect":"value","expected":' + number + '}'

        integer = '{"type":"integer"}'
        bound = '{"type":"integer","maximum":13.99999999999999999}'
        self.assert_valid_answers({"n": bound}, [row("13.0")])
        for schema, number in ((integer, "9007199254740992.5"), (bound, "14")):
            with self.subTest(number=number), self.assertRaisesRegex(AssertionError, "fixture:"):
                self.assert_valid_answers({"n": schema}, [row(number)])


if __name__ == "__main__":
    unittest.main()
