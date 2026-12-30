import json
import unittest

from corrupt import SYNTAX


class TrailingCommaTests(unittest.TestCase):
    def render(self, value):
        expected, raw = SYNTAX["trailing_comma"]("event", value, None)
        self.assertEqual(expected, value)
        return raw

    def test_closers_inside_strings_are_data(self):
        for value in ('Room [A]', 'note: {city}', 'a ] }', 'a "q}" \\ end]', 'line\nbreak}'):
            with self.subTest(value=value):
                self.assertEqual(self.render({"title": value}), '{\n  "title": ' + json.dumps(value) + ',\n}')

    def test_keys_and_nested_empty_containers(self):
        self.assertEqual(
            self.render({"key]": [{}, [], {"city}": "Oslo]"}]}),
            '{\n  "key]": [\n    {},\n    [],\n    {\n      "city}": "Oslo]",\n    },\n  ],\n}',
        )

    def test_empty_containers_and_scalar(self):
        for value in ({}, [], "end]", True, None):
            with self.subTest(value=value):
                self.assertEqual(self.render(value), json.dumps(value))


if __name__ == "__main__":
    unittest.main()
