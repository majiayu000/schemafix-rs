"""CLI validation for the synthetic corpus generator."""

import hashlib
import io
import stat
import sys
import unittest
from contextlib import contextmanager, redirect_stderr, redirect_stdout
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace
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
        old_open = Path.open

        def open_output(path, mode, *, encoding=None, newline=None):
            self.assertEqual(mode, "w")
            return old_open(path, mode, encoding=encoding or "cp1252",
                            newline="\r\n" if newline is None else newline)

        with TemporaryDirectory() as tmp:
            output = Path(tmp) / "corpus.jsonl"
            output.write_bytes(b"old corpus")
            if sys.platform != "win32":
                output.chmod(0o640)
            argv = ["gen.py", "--seed", "20261126", "--per-schema", "30", "--out", str(output)]
            with (
                patch.object(sys, "argv", argv),
                patch.object(Path, "open", open_output),
                redirect_stdout(io.StringIO()),
            ):
                gen.main()
            self.assertEqual(hashlib.sha1(output.read_bytes()).hexdigest(),
                             "f4291b72427449328ffc2ad56caed8b4438d299e")
            if sys.platform != "win32":
                self.assertEqual(stat.S_IMODE(output.stat().st_mode), 0o640)
            self.assertEqual(list(output.parent.iterdir()), [output])


    def test_late_write_failure_does_not_publish_partial_corpus(self):
        old_open = Path.open
        for existed in (False, True):
            with self.subTest(existed=existed), TemporaryDirectory() as tmp:
                root = Path(tmp)
                output = root / "corpus.jsonl"
                previous = b"previous complete corpus\n"
                if existed:
                    output.write_bytes(previous)
                writes = []

                @contextmanager
                def fail_later(path, mode, **kwargs):
                    with old_open(path, mode, **kwargs) as fh:
                        def write(record):
                            writes.append(record)
                            if len(writes) == 2:
                                raise OSError("synthetic write failure")
                            return fh.write(record)
                        yield SimpleNamespace(write=write)

                argv = ["gen.py", "--seed", "42", "--per-schema", "1", "--out", str(output)]
                with (
                    patch.object(sys, "argv", argv),
                    patch.object(Path, "open", fail_later),
                    redirect_stdout(io.StringIO()) as stdout,
                    self.assertRaisesRegex(OSError, "synthetic write failure"),
                ):
                    gen.main()
                self.assertEqual(len(writes), 2)
                self.assertEqual(stdout.getvalue(), "")
                if existed:
                    self.assertEqual(output.read_bytes(), previous)
                    self.assertEqual(list(root.iterdir()), [output])
                else:
                    self.assertFalse(output.exists())
                    self.assertEqual(list(root.iterdir()), [])


    @unittest.skipIf(sys.platform == "win32", "symlink creation may require privileges")
    def test_existing_output_symlink_still_updates_its_target(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            target = root / "target.jsonl"
            target.write_bytes(b"previous corpus")
            output = root / "corpus.jsonl"
            output.symlink_to(target.name)
            argv = ["gen.py", "--seed", "42", "--per-schema", "1", "--out", str(output)]
            with patch.object(sys, "argv", argv), redirect_stdout(io.StringIO()):
                gen.main()
            self.assertTrue(output.is_symlink())
            self.assertEqual(output.read_bytes(), target.read_bytes())
            self.assertEqual(len(target.read_bytes().splitlines()), 69)
            self.assertEqual(set(root.iterdir()), {output, target})


if __name__ == "__main__":
    unittest.main()
