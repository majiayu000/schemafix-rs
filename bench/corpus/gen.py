"""Generate the synthetic benchmark corpus.

    uv run --project bench/python python bench/corpus/gen.py --seed 20261126 --per-schema 30 --out bench/data/current.jsonl

Every record is synthetic: a random valid instance (truth.py) plus one
corruption (corrupt.py). Output: UTF-8 JSON Lines with LF line endings.
"""

import argparse
import copy
import json
import random
import stat
from pathlib import Path
from tempfile import TemporaryDirectory

from corrupt import SCHEMA_FIXES, SYNTAX
from traps import EXPECT_TRUTH_TRAPS, TRAPS
from truth import GENERATORS

GROUPS = {"syntax": SYNTAX, "schema": SCHEMA_FIXES, "trap": TRAPS}


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--seed", type=int, required=True)
    parser.add_argument("--per-schema", type=int, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if args.per_schema < 1:
        parser.error("--per-schema must be a positive integer")

    rng = random.Random(args.seed)
    records = []
    for schema, generate in GENERATORS.items():
        for base in range(args.per_schema):
            truth = generate(rng)
            for group, table in GROUPS.items():
                for category, corrupt in table.items():
                    produced = corrupt(schema, copy.deepcopy(truth), rng)
                    if produced is None:
                        continue
                    expected, raw = produced
                    reject = group == "trap" and category not in EXPECT_TRUTH_TRAPS
                    records.append(
                        {
                            "id": f"{schema}-{base:03d}-{category}",
                            "schema": schema,
                            "group": group,
                            "category": category,
                            "raw": raw,
                            "expect": "reject" if reject else "value",
                            "expected": None if reject else expected,
                        }
                    )
    args.out.parent.mkdir(parents=True, exist_ok=True)
    # Follow an existing output symlink just as open("w") did, but publish a
    # complete regular file only after serialization and close both succeed.
    destination = args.out.resolve()
    try:
        existing = destination.stat()
    except FileNotFoundError:
        mode = None
    else:
        if not stat.S_ISREG(existing.st_mode):
            raise ValueError("corpus output must be a regular file")
        mode = stat.S_IMODE(existing.st_mode)
    with TemporaryDirectory(prefix=".schemafix-corpus-", dir=destination.parent) as tmp:
        staged = Path(tmp) / "corpus.jsonl"
        with staged.open("w", encoding="utf-8", newline="\n") as fh:
            for record in records:
                fh.write(json.dumps(record) + "\n")
        if mode is not None:
            staged.chmod(mode)
        staged.replace(destination)
    print(f"wrote {len(records)} records to {args.out} (seed={args.seed})")


if __name__ == "__main__":
    main()
