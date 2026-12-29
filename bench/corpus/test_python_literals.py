import ast
import json
import random
import unittest

from corrupt import SYNTAX
from truth import GENERATORS


class PythonLiteralTests(unittest.TestCase):
    def test_each_schema_requires_repair(self):
        rng = random.Random(42)
        for schema, generate in GENERATORS.items():
            with self.subTest(schema=schema):
                truth = generate(rng)
                if schema == "order":
                    truth["notes"] = "leave at door"
                expected, raw = SYNTAX["python_literals"](schema, truth, rng)
                with self.assertRaises(json.JSONDecodeError):
                    json.loads(raw)
                self.assertEqual(ast.literal_eval(raw), expected)

    def test_preserves_atoms_in_strings_and_keys(self):
        truth = {'null"true': ['untrue', 'false', 'a\\b "null"', True, False, None]}
        expected, raw = SYNTAX["python_literals"]("weather", truth, None)
        self.assertEqual(ast.literal_eval(raw), expected)


if __name__ == "__main__":
    unittest.main()
