"""Check numeric fidelity in the Instructor benchmark's Order model."""

import json
import unittest

from models import Order


class OrderPriceTests(unittest.TestCase):
    def test_valid_prices_round_trip_without_rounding(self):
        for price in (2**53 + 1, -(2**53 + 1), 42, 12.75):
            with self.subTest(price=price):
                order = {
                    "order_id": 1,
                    "customer": {"name": "Ada", "email": "ada@example.com"},
                    "items": [{"sku": "A", "quantity": 1, "unit_price": price}],
                    "priority": "normal",
                    "notes": None,
                }
                raw = json.dumps(order)
                result = Order.model_validate(json.loads(raw), strict=False).model_dump(mode="json")
                self.assertEqual(result, order)


if __name__ == "__main__":
    unittest.main()
