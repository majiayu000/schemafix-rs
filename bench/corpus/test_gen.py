"""CLI validation for the synthetic corpus generator."""

import io
import sys
import unittest
from contextlib import redirect_stderr
from pathlib import Path
from unittest.mock import patch

import gen


class GeneratorArgumentTests(unittest.TestCase):
    def test_nonpositive_count_never_opens_or_creates_the_output(self):
        for count in ("0", "-1"):
            with self.subTest(count=count):
                argv = ["gen.py", "--seed", "42", "--per-schema", count, "--out", "corpus.jsonl"]
                with (
                    patch.object(sys, "argv", argv),
                    patch.object(Path, "mkdir") as mkdir,
                    patch.object(Path, "open") as open_output,
                    redirect_stderr(io.StringIO()) as stderr,
                    self.assertRaises(SystemExit) as error,
                ):
                    gen.main()
                self.assertEqual(error.exception.code, 2)
                self.assertIn("--per-schema must be a positive integer", stderr.getvalue())
                mkdir.assert_not_called()
                open_output.assert_not_called()


if __name__ == "__main__":
    unittest.main()
