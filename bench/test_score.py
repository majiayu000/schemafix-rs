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
    def run_score(self, rows, *, reps=1, samples=None, case_ids=None, output_rows=None,
                  timing_tool="sample", case_overrides=None, measured_bytes=100):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            results = root / "results"
            results.mkdir()
            cases = []
            outputs = []
            for i, (expect, output) in enumerate(rows):
                case_id = str(i) if case_ids is None else case_ids[i]
                cases.append({
                    "id": case_id, "schema": "weather",
                    "group": "syntax" if expect == "value" else "trap",
                    "category": "sample", "expect": expect,
                    "expected": WEATHER if expect == "value" else None,
                })
                outputs.append({"id": case_id, "output": output})
            if case_overrides is not None:
                for case, fields in zip(cases, case_overrides, strict=True):
                    case.update(fields)
            if output_rows is not None:
                outputs = [{"id": key, "output": value} for key, value in output_rows]
            corpus = root / "cases.jsonl"
            corpus.write_text("".join(json.dumps(row) + "\n" for row in cases))
            (results / "sample.jsonl").write_text("".join(json.dumps(row) + "\n" for row in outputs))
            (results / "sample.timing.json").write_text(json.dumps({
                "tool": timing_tool, "language": "python", "versions": {}, "reps": reps,
                "bytes_per_pass": measured_bytes, "samples_ns": [1000] * len(rows) if samples is None else samples,
            }))
            run = subprocess.run(
                [sys.executable, str(SCORE), "--corpus", str(corpus), "--results", str(results)],
                capture_output=True, text=True, check=False,
            )
            summary = results / "summary.json"
            return run, json.loads(summary.read_text())["sample"] if summary.exists() else None

    def score(self, rows):
        run, summary = self.run_score(rows)
        self.assertEqual(run.returncode, 0, run.stderr)
        return run.stdout, summary["totals"]

    def test_label_snapshot_is_the_default_and_rejects_same_size_substitutions(self):
        with tempfile.TemporaryDirectory() as tmp:
            results = Path(tmp)
            snapshot = results / "inputs/corpus.jsonl"
            snapshot.parent.mkdir()
            row = {"id": "a", "schema": "weather", "group": "syntax", "category": "clean",
                   "raw": "A", "expect": "value", "expected": WEATHER}
            snapshot.write_text(json.dumps(row) + "\n")
            (results / "sample.jsonl").write_text(json.dumps({"id": "a", "output": WEATHER}) + "\n")
            (results / "sample.timing.json").write_text(json.dumps({
                "language": "python", "versions": {}, "reps": 1,
                "bytes_per_pass": 1, "samples_ns": [1000],
            }))
            alternate = results / "copy"
            alternate.write_bytes(snapshot.read_bytes())
            cmd = [sys.executable, str(SCORE), "--results", str(results)]
            for flags in ([], ["--corpus", str(alternate)]):
                run = subprocess.run(cmd + flags, capture_output=True, text=True)
                self.assertEqual(run.returncode, 0, run.stderr)
                self.assertIn("correct 1/1", run.stdout)
            summary = results / "summary.json"
            before = summary.read_bytes()
            alternate.write_text(json.dumps({**row, "raw": "B"}) + "\n")
            run = subprocess.run(cmd + ["--corpus", str(alternate)], capture_output=True, text=True)
            self.assertEqual(run.returncode, 2)
            self.assertIn("--corpus differs", run.stderr)
            self.assertEqual(summary.read_bytes(), before)

    def test_decimal_tokens_are_scored_at_their_json_precision(self):
        # Keep numeric spellings verbatim: floats in the test would hide the defect.
        def order(quantity, price):
            return (
                '{"order_id":1,"customer":{"name":"a","email":"a@example.com"},'
                '"items":[{"sku":"s","quantity":' + quantity + ',"unit_price":' + price
                + '}],"priority":"normal","notes":null}'
            )

        # Expected / output quantity, expected / output price, (correct, wrong, total).
        variants = [
            ("fraction_for_integer", "1", "1.00000000000000001", "1", "1", [0, 0, 1]),
            ("different_prices", "1", "1", "0.10000000000000001", "0.1", [0, 1, 1]),
            ("equal_prices", "1", "1", "0.10000000000000001", "0.1000000000000000100", [1, 0, 1]),
            ("integer_exponent", "9007199254740993", "9007199254740993e0", "2", "2.0", [1, 0, 1]),
            ("boolean", "1", "true", "1", "1", [0, 0, 1]),
        ]
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            results = root / "results"
            results.mkdir()
            cases, outputs = [], []
            for name, eq, oq, ep, op, _ in variants:
                case = {"id": name, "schema": "order", "group": "schema", "category": name,
                        "expect": "value", "expected": "__value__"}
                cases.append(json.dumps(case).replace('"__value__"', order(eq, ep)))
                outputs.append(json.dumps({"id": name, "output": "__value__"})
                               .replace('"__value__"', order(oq, op)))
            corpus = root / "cases.jsonl"
            corpus.write_text("\n".join(cases) + "\n")
            (results / "sample.jsonl").write_text("\n".join(outputs) + "\n")
            (results / "sample.timing.json").write_text(json.dumps({
                "language": "python", "versions": {}, "reps": 1,
                "bytes_per_pass": 100, "samples_ns": [1000] * len(cases),
            }))
            run = subprocess.run(
                [sys.executable, str(SCORE), "--corpus", str(corpus), "--results", str(results)],
                capture_output=True, text=True, check=False,
            )
            self.assertEqual(run.returncode, 0, run.stderr)
            summary = json.loads((results / "summary.json").read_text())["sample"]
            self.assertEqual(summary["categories"], {
                "schema/" + name: counts for name, *_, counts in variants
            })
            self.assertEqual(summary["totals"]["passed"], 3)

    def test_bare_nonfinite_constants_are_not_json_outputs(self):
        for token in ("NaN", "Infinity", "-Infinity"):
            with self.subTest(token=token):
                run, summary = self.run_score([("value", {**WEATHER, "days": float(token)})])
                self.assertNotEqual(run.returncode, 0)
                self.assertIn(f"invalid JSON numeric constant: {token}", run.stderr)
                self.assertIsNone(summary)

        # These spellings remain valid inside a JSON string.
        run, summary = self.run_score([("value", {**WEATHER, "location": "Infinity"})])
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual(summary["totals"]["passed"], 1)

    def test_invalid_oracles_cannot_receive_scores(self):
        rows = [("reject", None)]
        for fields, error in (
            ({"expect": "valeu"}, "expect must be 'value' or 'reject'"),
            ({"schema": "weahter"}, "unknown benchmark schema 'weahter'"),
            ({"expect": "value", "expected": {"days": 99}}, "expected value must satisfy schema"),
            ({"expected": WEATHER}, "reject cases cannot specify an expected value"),
        ):
            with self.subTest(fields=fields):
                run, summary = self.run_score(rows, case_overrides=[fields])
                self.assertNotEqual(run.returncode, 0)
                self.assertIn("case '0': " + error, run.stderr)
                self.assertIsNone(summary)

    def test_result_ids_match_the_corpus_once(self):
        rows = [("value", WEATHER), ("reject", None)]
        for case_ids, outputs, error in (
            (["0", "0"], [("0", WEATHER)], "duplicate case ID in corpus"),
            (None, [("0", None), ("0", WEATHER), ("1", None)], "duplicate output ID '0'"),
            (None, [("0", WEATHER), ("1", None), ("other", None)], "unexpected output ID 'other'"),
            (None, [("1", None)], "missing output for case ID '0'"),
        ):
            with self.subTest(error=error):
                run, summary = self.run_score(rows, case_ids=case_ids, output_rows=outputs)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn(error, run.stderr)
                self.assertIsNone(summary)

        run, summary = self.run_score(rows, output_rows=[("1", None), ("0", WEATHER)])
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual(summary["totals"]["correct"], 2)

    def test_rust_versions_follow_the_measured_run(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            results = root / "results"
            results.mkdir()
            corpus = root / "cases.jsonl"
            corpus.write_text(json.dumps({"id": "a", "schema": "weather", "group": "trap",
                                          "category": "sample", "expect": "reject"}) + "\n")
            (results / "sample.jsonl").write_text('{"id":"a","output":null}\n')
            (results / "sample.timing.json").write_text(json.dumps({
                "tool": "sample", "language": "rust", "versions": ["jsonschema", "dep", "absent"],
                "reps": 1, "bytes_per_pass": 1, "samples_ns": [1000],
            }))
            cmd = [sys.executable, str(SCORE), "--results", str(results), "--corpus", str(corpus)]
            summary = results / "summary.json"
            previous = b'{"previous": true}\n'
            summary.write_bytes(previous)
            run = subprocess.run(cmd, capture_output=True, text=True)
            self.assertNotEqual(run.returncode, 0)
            self.assertIn("--rust-lock", run.stderr)
            self.assertEqual(summary.read_bytes(), previous)
            for filename, args, version in (("rust.Cargo.lock", [], "0.1.0"),
                                             ("older.lock", ["--rust-lock"], "0.0.9")):
                lock = (root if args else results) / filename
                lock.write_text(f'[[package]]\nname="jsonschema"\nversion="{version}"\n'
                                '[[package]]\nname="dep"\nversion="1"\n'
                                '[[package]]\nname="dep"\nversion="2"\n')
                run = subprocess.run(cmd + (args + [str(lock)] if args else []),
                                     capture_output=True, text=True)
                self.assertEqual(run.returncode, 0, run.stderr)
                versions = json.loads(summary.read_text())["sample"]["timing"]["versions"]
                self.assertEqual(versions, {"jsonschema": version, "dep": "?", "absent": "?"})

    def test_timing_tool_must_match_its_filename(self):
        run, summary = self.run_score([("value", WEATHER)], timing_tool="other")
        self.assertNotEqual(run.returncode, 0)
        self.assertIn("recorded timing tool 'other' does not match filename tool 'sample'", run.stderr)
        self.assertIsNone(summary)

    def test_measured_input_bytes_match_the_selected_corpus(self):
        rows = [("value", WEATHER), ("reject", None)]
        inputs = [{"raw": "雪"}, {"raw": "a"}]
        for byte_count, error in ((2, "selected corpus has 4 UTF-8 bytes"),
                                  (True, "bytes_per_pass must be a nonnegative integer"),
                                  (-1, "bytes_per_pass must be a nonnegative integer")):
            with self.subTest(byte_count=byte_count):
                run, summary = self.run_score(rows, case_overrides=inputs, measured_bytes=byte_count)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn(error, run.stderr)
                self.assertIsNone(summary)
        for missing in ({}, {"raw": None}):
            with self.subTest(missing=missing):
                run, summary = self.run_score(rows, case_overrides=[inputs[0], missing], measured_bytes=3)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn("case '1': raw must be a string", run.stderr)
                self.assertIsNone(summary)
        run, summary = self.run_score(rows, reps=2, samples=[1000] * 4,
                                      case_overrides=inputs, measured_bytes=4)
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual(summary["timing"]["mb_per_sec"], 2.0)

    def test_mismatched_timing_samples(self):
        rows = [("value", WEATHER), ("reject", None)]
        for count in (2, 5):
            with self.subTest(count=count):
                run, summary = self.run_score(rows, reps=2, samples=[1000] * count)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn(f"expected 4 timing samples (2 cases x 2 reps), got {count}", run.stderr)
                self.assertIsNone(summary)

    def test_timing_requires_elapsed_nanoseconds(self):
        rows = [("value", WEATHER), ("reject", None)]
        invalid = "samples_ns[1] must be a nonnegative integer"
        for samples, message in (
            ({"a": 1, "b": 2}, "samples_ns must be an array"),
            ([1100, -100], invalid),
            ([1000, True], invalid),
            ([1000, 0.5], invalid),
            ([1000, "5"], invalid),
            ([1000, float("nan")], invalid),
            ([1000, float("inf")], invalid),
            ([0, 0], "total measured time must be positive"),
        ):
            with self.subTest(samples=samples):
                run, summary = self.run_score(rows, samples=samples)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn(message, run.stderr)
                self.assertIsNone(summary)

        # A single zero-duration call is possible at the timer's resolution.
        run, summary = self.run_score(rows, samples=[0, 1000])
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual(summary["timing"]["ops_per_sec"], 2_000_000)
        self.assertEqual(summary["timing"]["by_group"]["syntax"]["p50_us"], 0)

    def test_timing_requires_nonempty_workload(self):
        for rows, reps, error in (
            ([], 1, "empty corpus"),
            ([("value", WEATHER)], 0, "reps must be a positive integer"),
            ([("value", WEATHER)], 1.5, "reps must be a positive integer"),
        ):
            with self.subTest(rows=rows, reps=reps):
                run, summary = self.run_score(rows, reps=reps, samples=[])
                self.assertNotEqual(run.returncode, 0)
                self.assertIn(error, run.stderr)
                self.assertIsNone(summary)

    def test_complete_multiple_passes(self):
        run, summary = self.run_score([("value", WEATHER), ("reject", None)],
                                      reps=2, samples=[1000, 3000, 2000, 4000])
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual(summary["timing"]["calls"], 4)
        self.assertEqual(summary["timing"]["by_group"], {
            "syntax": {"p50_us": 2.0, "p99_us": 2.0},
            "trap": {"p50_us": 4.0, "p99_us": 4.0},
        })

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

    def test_result_directory_requires_complete_tool_pairs(self):
        cases = [((), "no benchmark result files"),
                 (("lost.timing.json",), "missing benchmark files: lost.jsonl"),
                 (("lost.jsonl",), "missing benchmark files: lost.timing.json"),
                 (("sample.v1.jsonl", "sample.v1.timing.json", "lost.timing.json"),
                  "missing benchmark files: lost.jsonl"),
                 (("sample.v1.jsonl", "sample.v1.timing.json"), None)]
        for names, error in cases:
            with self.subTest(names=names), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                results = root / "results"
                results.mkdir()
                corpus = root / "cases.jsonl"
                corpus.write_text(json.dumps({"id": "a", "schema": "weather", "group": "trap",
                                              "category": "sample", "expect": "reject"}) + "\n")
                for name in names:
                    row = ({"tool": name.removesuffix(".timing.json"), "language": "python",
                            "versions": {}, "bytes_per_pass": 1,
                            "reps": 1, "samples_ns": [1000]} if name.endswith(".timing.json")
                           else {"id": "a", "output": None})
                    (results / name).write_text(json.dumps(row) + "\n")
                summary = results / "summary.json"
                previous = b'{"previous": true}\n'
                summary.write_bytes(previous)
                run = subprocess.run(
                    [sys.executable, str(SCORE), "--corpus", str(corpus), "--results", str(results)],
                    capture_output=True, text=True, check=False,
                )
                if error:
                    self.assertNotEqual(run.returncode, 0)
                    self.assertIn(error, run.stderr)
                    self.assertEqual(summary.read_bytes(), previous)
                else:
                    self.assertEqual(run.returncode, 0, run.stderr)
                    self.assertEqual(json.loads(summary.read_text())["sample.v1"]["totals"]["correct"], 1)

    def test_mixed(self):
        stdout, totals = self.score([("value", WEATHER), ("reject", None)])
        self.assertIn("pass 1/1", stdout)
        self.assertEqual(totals, {"value_cases": 1, "passed": 1, "reject_cases": 1,
                                  "correct": 2, "wrong_fix": 0})


if __name__ == "__main__":
    unittest.main()
