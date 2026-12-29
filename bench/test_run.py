"""Test the benchmark entry point without running dependencies or touching results."""

import subprocess
import unittest
from pathlib import Path

DRIVER = Path(__file__).with_name("run.sh")


def run_driver(*args):
    # Stop at the driver's first attempted output write, before any setup tools run.
    shell = 'mkdir() { printf "first mkdir: reps=%s\\n" "$REPS"; return 73; }; source /dev/stdin'
    return subprocess.run(
        ["bash", "-c", shell, str(DRIVER), "smoke", *args],
        input=DRIVER.read_text(), text=True, capture_output=True, check=False,
    )


class Repetitions(unittest.TestCase):
    def test_rejects_bad_reps_before_creating_output(self):
        for reps in ("0", "-1", "1.5", "abc", "", "05", "+3"):
            with self.subTest(reps=reps):
                result = run_driver(reps)
                self.assertEqual(result.returncode, 2)
                self.assertIn("reps must be a positive decimal integer", result.stderr)
                self.assertEqual(result.stdout, "")

    def test_default_and_positive_reps_reach_setup(self):
        for args, expected in [((), "5"), (("1",), "1"), (("12",), "12")]:
            with self.subTest(args=args):
                result = run_driver(*args)
                self.assertEqual(result.returncode, 73)
                self.assertEqual(result.stdout, f"first mkdir: reps={expected}\n")


if __name__ == "__main__":
    unittest.main()
