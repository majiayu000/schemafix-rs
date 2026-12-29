"""Python competitors. Writes <out>/<tool>.jsonl and <out>/<tool>.timing.json.

    uv run python harness.py --tool json_repair_schema --corpus ../data/corpus.jsonl \
        --schemas ../schemas --out ../results --reps 5
"""

import argparse
import json
import time
from importlib.metadata import version
from pathlib import Path

import json_repair
import jsonschema
from instructor.v2.core.json import extract_json_from_codeblock

from models import MODELS


def json_repair_schema(mode):
    def run(raw, schema, validator, model):
        return json_repair.loads(raw, schema=schema, schema_repair_mode=mode)

    return run


def json_repair_plain(raw, schema, validator, model):
    value = json_repair.loads(raw)
    return value if validator.is_valid(value) else None


def instructor_layer(raw, schema, validator, model):
    # instructor JSON mode: extract the JSON span, json.loads(strict=False),
    # then pydantic lax validation (instructor.v2.core.function_calls).
    parsed = json.loads(extract_json_from_codeblock(raw), strict=False)
    return model.model_validate(parsed, strict=False).model_dump(mode="json")


TOOLS = {
    "json_repair_schema": (json_repair_schema("standard"), ["json-repair", "jsonschema"]),
    "json_repair_salvage": (json_repair_schema("salvage"), ["json-repair", "jsonschema"]),
    "json_repair_plain": (json_repair_plain, ["json-repair", "jsonschema"]),
    "instructor": (instructor_layer, ["instructor", "pydantic"]),
}


def call(fn, case, schema, validator, model):
    try:
        return fn(case["raw"], schema, validator, model)
    except Exception:  # every failure mode counts as "no value"
        return None


def output_line(case_id, output):
    """Values that cannot be represented as JSON count as no output."""
    try:
        return json.dumps({"id": case_id, "output": output}, allow_nan=False)
    except ValueError:
        return json.dumps({"id": case_id, "output": None}, allow_nan=False)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--tool", choices=TOOLS, required=True)
    parser.add_argument("--corpus", type=Path, required=True)
    parser.add_argument("--schemas", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--reps", type=int, required=True)
    args = parser.parse_args()

    fn, packages = TOOLS[args.tool]
    cases = []
    bytes_per_pass = 0
    with args.corpus.open() as fh:
        for line_no, line in enumerate(fh, 1):
            case = json.loads(line)
            for field in ("id", "schema", "raw"):
                if not isinstance(case, dict) or not isinstance(case.get(field), str):
                    parser.error(f"{args.corpus}:{line_no}: expected string field {field!r}")
            try:
                bytes_per_pass += len(case["raw"].encode("utf-8"))
            except UnicodeEncodeError:
                parser.error(f"{args.corpus}:{line_no}: raw must be encodable as UTF-8")
            cases.append(case)
    schemas = {p.stem: json.loads(p.read_text()) for p in args.schemas.glob("*.json")}
    validators = {k: jsonschema.Draft202012Validator(v) for k, v in schemas.items()}

    def ctx(case):
        name = case["schema"]
        return schemas[name], validators[name], MODELS[name]

    outputs = [call(fn, case, *ctx(case)) for case in cases]  # also warm-up
    samples = []
    for _ in range(args.reps):
        for case in cases:
            c = ctx(case)
            start = time.perf_counter_ns()
            call(fn, case, *c)
            samples.append(time.perf_counter_ns() - start)

    args.out.mkdir(parents=True, exist_ok=True)
    with (args.out / f"{args.tool}.jsonl").open("w") as fh:
        for case, output in zip(cases, outputs):
            fh.write(output_line(case["id"], output) + "\n")
    timing = {
        "tool": args.tool,
        "language": "python",
        "versions": {p: version(p) for p in packages},
        "reps": args.reps,
        "bytes_per_pass": bytes_per_pass,
        "samples_ns": samples,
    }
    (args.out / f"{args.tool}.timing.json").write_text(json.dumps(timing))


if __name__ == "__main__":
    main()
