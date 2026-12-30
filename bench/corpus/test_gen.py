"""CLI validation for the synthetic corpus generator."""

import hashlib
import io
import sys
import unittest
from contextlib import contextmanager, redirect_stderr, redirect_stdout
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

    def test_fixed_seed_bytes_match_published_digest_with_crlf_default(self):
        argv = ["gen.py", "--seed", "20261126", "--per-schema", "30", "--out", "corpus.jsonl"]
        data = io.BytesIO()

        @contextmanager
        def open_output(_path, mode, *, encoding=None, newline=None):
            self.assertEqual(mode, "w")
            stream = io.TextIOWrapper(data, encoding=encoding or "cp1252",
                                      newline="\r\n" if newline is None else newline)
            try:
                yield stream
            finally:
                stream.detach()  # Flush while keeping the captured bytes readable.

        with (
            patch.object(sys, "argv", argv),
            patch.object(Path, "mkdir"),
            patch.object(Path, "open", open_output),
            redirect_stdout(io.StringIO()),
        ):
            gen.main()
        self.assertEqual(hashlib.sha1(data.getvalue()).hexdigest(),
                         "f4291b72427449328ffc2ad56caed8b4438d299e")


if __name__ == "__main__":
    unittest.main()
