"""Exercise label-local benchmark inputs without installing or running competitors."""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

DRIVER = Path(__file__).with_name("run.sh")
SETUP = """
npm() { :; }; cargo() { :; }
uv() {
  while (( $# )); do
    if [[ $1 == --out ]]; then printf '%s\\n' "$ROW" > "$2"; return; fi
    shift
  done
}
source /dev/stdin
"""


class CorpusProvenance(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.bench = Path(tmp.name)
        for path in ("corpus", "data", "node", "python", "rust/target/release"):
            (self.bench / path).mkdir(parents=True)
        (self.bench / "rust/Cargo.lock").write_text("fixture lock")
        probe = self.bench / "rust/target/release/schemafix-bench"
        probe.write_text('#!/bin/sh\nprintf "%s\\n" "$2"\nexit 73\n')
        probe.chmod(0o755)
        self.historical = self.bench / "data/corpus.jsonl"
        self.historical.write_bytes(b"historical fixture\n")
        self.out = self.bench / "results/smoke"
        self.snapshot = self.out / "inputs/corpus.jsonl"

    def run_case(self, row):
        return subprocess.run(
            ["bash", "-c", SETUP, str(self.bench / "run.sh"), "smoke", "1"],
            input=DRIVER.read_text(), text=True, capture_output=True,
            env={**os.environ, "ROW": row},
        )

    def test_first_run_and_identical_rerun_use_the_saved_input(self):
        for _ in range(2):
            result = self.run_case('{"raw":"a"}')
            self.assertEqual(result.returncode, 73, result.stderr)
            self.assertEqual(result.stdout.splitlines()[-1], str(self.snapshot))
            self.assertEqual(self.snapshot.read_text(), '{"raw":"a"}\n')
            self.assertEqual(self.historical.read_bytes(), b"historical fixture\n")

    def test_same_size_change_preserves_original_and_stops_before_measurement(self):
        self.assertEqual(self.run_case('{"raw":"a"}').returncode, 73)
        result = self.run_case('{"raw":"b"}')
        self.assertEqual(result.returncode, 2)
        self.assertIn("corpus differs", result.stderr)
        self.assertNotIn("== schemafix", result.stdout)
        self.assertEqual(self.snapshot.read_text(), '{"raw":"a"}\n')

    def check_raw_only_without_lock(self, *, has_corpus):
        self.out.mkdir(parents=True)
        raw = self.out / "schemafix.jsonl"
        payload = b'{"id":"case-0","output":null}\n'
        raw.write_bytes(payload)
        if has_corpus:
            self.snapshot.parent.mkdir()
            self.snapshot.write_bytes(b'{"raw":"a"}\n')
        result = self.run_case('{"raw":"a"}')
        self.assertFalse((self.out / "rust.Cargo.lock").exists())
        self.assertEqual(result.returncode, 2)
        self.assertIn("no recorded Rust lockfile", result.stderr)
        self.assertNotIn("== schemafix", result.stdout)
        self.assertEqual(raw.read_bytes(), payload)
        self.assertEqual(self.snapshot.exists(), has_corpus)
        if has_corpus:
            self.assertEqual(self.snapshot.read_bytes(), b'{"raw":"a"}\n')

    def test_raw_only_without_snapshots_is_not_stamped(self):
        self.check_raw_only_without_lock(has_corpus=False)

    def test_raw_only_with_corpus_still_needs_original_lock(self):
        self.check_raw_only_without_lock(has_corpus=True)

    def test_does_not_retroactively_stamp_results_without_a_snapshot(self):
        self.out.mkdir(parents=True)
        (self.out / "rust.Cargo.lock").write_text("fixture lock")
        (self.out / "schemafix.jsonl").write_text("previous result")
        result = self.run_case('{"raw":"a"}')
        self.assertEqual(result.returncode, 2)
        self.assertIn("no recorded corpus", result.stderr)
        self.assertFalse(self.snapshot.exists())
        self.assertEqual((self.out / "schemafix.jsonl").read_text(), "previous result")


if __name__ == "__main__":
    unittest.main()
