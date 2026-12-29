"""The Python benchmark must only write interoperable JSON results."""

import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import harness


class ResultJsonTest(unittest.TestCase):
    def test_nested_nonfinite_outputs_are_rejections(self):
        # Use legal JSON inputs; a competitor may overflow or return NaN.
        outputs = {
            "overflow": {"items": [{"unit_price": float("inf")}]},
            "negative": [float("-inf")],
            "nan": {"v": float("nan")},
            "finite": {"v": [0, -1.25, "NaN", "Infinity", 10**40]},
        }
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            schemas = root / "schemas"
            schemas.mkdir()
            (schemas / "order.json").write_text("{}")
            corpus = root / "cases.jsonl"
            cases = [{"id": key, "raw": json.dumps(key), "schema": "order"} for key in outputs]
            corpus.write_text("".join(json.dumps(case) + "\n" for case in cases))
            args = ["harness", "--tool", "fixture", "--corpus", str(corpus),
                    "--schemas", str(schemas), "--out", str(root), "--reps", "1"]
            fixture = (lambda raw, *_: outputs[json.loads(raw)], [])
            with patch.dict(harness.TOOLS, {"fixture": fixture}), patch.object(sys, "argv", args):
                harness.main()
            def reject(token):
                raise ValueError(f"non-JSON token: {token}")

            rows = [json.loads(line, parse_constant=reject) for line in
                    (root / "fixture.jsonl").read_text().splitlines()]
            self.assertEqual(rows, [{"id": k, "output": v if k == "finite" else None}
                                    for k, v in outputs.items()])
            timing = json.loads((root / "fixture.timing.json").read_text())
            self.assertEqual(len(timing["samples_ns"]), len(cases))
