import ast
import json
import unittest

from corrupt import SYNTAX


class SingleQuoteTests(unittest.TestCase):
    def render(self, truth):
        expected, raw = SYNTAX["single_quotes"]("event", truth, None)
        self.assertEqual(expected, truth)
        return raw

    def test_quotes_and_escapes_round_trip_in_keys_and_values(self):
        for value in ('Meeting "A"', "O'Brien", r"""\'""", r'\\"', 'line\nbreak', '東京'):
            with self.subTest(value=value):
                truth = {value: [value, {"title": value}]}
                self.assertEqual(ast.literal_eval(self.render(truth)), truth)

    def test_only_string_delimiters_change(self):
        truth = {"flags": [True, False, None, 7], "value": "true"}
        self.assertEqual(self.render(truth), "{'flags': [true, false, null, 7], 'value': 'true'}")
        for value in (True, False, None, 17):
            self.assertEqual(self.render(value), json.dumps(value))


if __name__ == "__main__":
    unittest.main()
