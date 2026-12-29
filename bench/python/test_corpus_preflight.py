"""Reject malformed corpus rows without replacing either prior result file."""

import io
import json
import sys
import tempfile
import unittest
from contextlib import redirect_stderr
from pathlib import Path
from unittest.mock import Mock, patch

import harness


class CorpusPreflight(unittest.TestCase):
    def test_bad_later_row_preserves_outputs(self):
        good = {"id": "ok", "schema": "weather", "raw": "1"}
        for bad, reason in [
            ({"schema": "weather", "raw": "2"}, "expected string field 'id'"),
            ({**good, "id": 2}, "expected string field 'id'"),
            ({**good, "id": "two", "raw": None}, "expected string field 'raw'"),
            ({**good, "id": "two", "raw": "\ud800"}, "raw must be encodable as UTF-8"),
            ([], "expected string field 'id'"),
            ({**good, "id": "two", "schema": False}, "expected string field 'schema'"),
        ]:
            with self.subTest(bad=bad), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                schemas = root / "schemas"
                schemas.mkdir()
                (schemas / "weather.json").write_text("{}")
                corpus = root / "cases.jsonl"
                corpus.write_text("\n".join(map(json.dumps, (good, bad))))
                files = [root / "fixture.jsonl", root / "fixture.timing.json"]
                for path in files:
                    path.write_text("prior result")
                argv = ["harness", "--tool", "fixture", "--corpus", str(corpus),
                        "--schemas", str(schemas), "--out", str(root), "--reps", "1"]
                runner = Mock(return_value=1)
                with (
                    patch.dict(harness.TOOLS, {"fixture": (runner, [])}),
                    patch.object(sys, "argv", argv),
                    redirect_stderr(io.StringIO()) as stderr,
                    self.assertRaises(SystemExit) as error,
                ):
                    harness.main()
                self.assertEqual(error.exception.code, 2)
                self.assertIn(f"{corpus}:2: {reason}", stderr.getvalue())
                runner.assert_not_called()
                self.assertEqual([p.read_text() for p in files], ["prior result"] * 2)


if __name__ == "__main__":
    unittest.main()
