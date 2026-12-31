"""Quote/literal corruptions must preserve supplementary Unicode code points."""

import ast
import json
import unittest

from corrupt import SYNTAX


VALUES = (
    "\U00010000",
    "\U0001f600",
    "\U0001f469\U0001f3fd\u200d\U0001f680",
    "\U0010ffff",
    "Tokyo \u6771\u4eac \U0001f680",
    "a '\U0001f600' \"b\" \\ line\nnext",
    r"\ud83d\ude00",
    "\u2028\u2029",
)


class UnicodeLiteralTests(unittest.TestCase):
    def test_single_quoted_keys_and_values_keep_unicode_scalars(self):
        for value in VALUES:
            with self.subTest(value=ascii(value)):
                truth = {value: [value, {"title": value}]}
                expected, raw = SYNTAX["single_quotes"]("event", truth, None)
                self.assertEqual(expected, truth)
                self.assertEqual(ast.literal_eval(raw), truth)
                with self.assertRaises(json.JSONDecodeError):
                    json.loads(raw)

    def test_python_atoms_and_unicode_scalars_round_trip_together(self):
        for value in VALUES:
            with self.subTest(value=ascii(value)):
                truth = {value: [value, True, False, None, {"title": value}]}
                expected, raw = SYNTAX["python_literals"]("event", truth, None)
                self.assertEqual(expected, truth)
                self.assertEqual(ast.literal_eval(raw), truth)
                with self.assertRaises(json.JSONDecodeError):
                    json.loads(raw)

    def test_ascii_corruption_keeps_the_original_syntax(self):
        truth = {"name": "O'Brien", "values": [True, False, None, 7]}
        _, single = SYNTAX["single_quotes"]("weather", truth, None)
        _, python = SYNTAX["python_literals"]("weather", truth, None)
        self.assertEqual(single, "{'name': 'O\\'Brien', 'values': [true, false, null, 7]}")
        self.assertEqual(python, '{"name": "O\'Brien", "values": [True, False, None, 7]}')


if __name__ == "__main__":
    unittest.main()
