"""Score every <results>/<tool>.jsonl against the corpus with one referee
validator (Python jsonschema, Draft 2020-12) and summarise timings.

    uv run --project bench/python python bench/score.py --results bench/results/current
"""

import argparse
import filecmp
import json
import statistics
import tomllib
from collections import defaultdict
from decimal import Decimal
from pathlib import Path

import jsonschema

BENCH = Path(__file__).parent


def reject_constant(token):
    raise ValueError(f"invalid JSON numeric constant: {token}")


def load_value(text):
    """Preserve JSON fractions and exponent spellings for the referee."""
    return json.loads(text, parse_float=Decimal, parse_constant=reject_constant)


def is_integer(checker, value):
    if isinstance(value, Decimal):
        return value.is_finite() and value == value.to_integral_value()
    return jsonschema.Draft202012Validator.TYPE_CHECKER.is_type(value, "integer")


Referee = jsonschema.validators.extend(
    jsonschema.Draft202012Validator,
    type_checker=jsonschema.Draft202012Validator.TYPE_CHECKER.redefine("integer", is_integer),
)


def same(a, b) -> bool:
    """JSON equality that keeps bool distinct from numbers."""
    if isinstance(a, bool) or isinstance(b, bool):
        return type(a) is type(b) and a == b
    if isinstance(a, (int, float, Decimal)) and isinstance(b, (int, float, Decimal)):
        return a == b
    if isinstance(a, dict) and isinstance(b, dict):
        return a.keys() == b.keys() and all(same(a[k], b[k]) for k in a)
    if isinstance(a, list) and isinstance(b, list):
        return len(a) == len(b) and all(same(x, y) for x, y in zip(a, b))
    return type(a) is type(b) and a == b


def rust_versions(names, lock_path):
    if not lock_path.is_file():
        raise ValueError(f"missing measured Rust lockfile {lock_path}; pass --rust-lock with the run's Cargo.lock")
    lock = tomllib.loads(lock_path.read_text())
    found = defaultdict(set)
    for package in lock["package"]:
        found[package["name"]].add(package["version"])
    # A name alone cannot distinguish two dependency versions in the same build.
    return {name: next(iter(found[name])) if len(found[name]) == 1 else "?" for name in names}


def percentile(sorted_ns, q):
    return sorted_ns[min(len(sorted_ns) - 1, int(q * len(sorted_ns)))]


def validate_oracles(cases, validators):
    """Validate the selected corpus once, independently of any tool output."""
    for case in cases:
        case_id = case["id"]
        schema = case.get("schema")
        if not isinstance(schema, str) or schema not in validators:
            raise ValueError(f"case {case_id!r}: unknown benchmark schema {schema!r}")
        expect = case.get("expect")
        if expect not in ("value", "reject"):
            raise ValueError(f"case {case_id!r}: expect must be 'value' or 'reject', got {expect!r}")
        if expect == "value":
            if "expected" not in case or not validators[schema].is_valid(case["expected"]):
                raise ValueError(f"case {case_id!r}: expected value must satisfy schema {schema!r}")
        elif case.get("expected") is not None:
            raise ValueError(f"case {case_id!r}: reject cases cannot specify an expected value")


def score_tool(path, cases, validators):
    expected_ids = {case["id"] for case in cases}
    if len(expected_ids) != len(cases):
        raise ValueError(f"{path}: duplicate case ID in corpus")
    outputs = {}
    with path.open() as fh:
        for row in map(load_value, fh):
            case_id = row["id"]
            if case_id not in expected_ids:
                raise ValueError(f"{path}: unexpected output ID {case_id!r}")
            if case_id in outputs:
                raise ValueError(f"{path}: duplicate output ID {case_id!r}")
            outputs[case_id] = row["output"]
    totals = dict.fromkeys(("value_cases", "passed", "correct", "wrong_fix", "reject_cases"), 0)
    per_category = defaultdict(lambda: [0, 0, 0])  # correct, wrong, total
    for case in cases:
        case_id = case["id"]
        if case_id not in outputs:
            raise ValueError(f"{path}: missing output for case ID {case_id!r}")
        out = outputs[case_id]
        produced = out is not None and validators[case["schema"]].is_valid(out)
        if case["expect"] == "value":
            totals["value_cases"] += 1
            totals["passed"] += produced
            ok = produced and same(out, case["expected"])
        else:
            totals["reject_cases"] += 1
            ok = not produced
        wrong = produced and not ok
        totals["correct"] += ok
        totals["wrong_fix"] += wrong
        cat = per_category[(case["group"], case["category"])]
        cat[0] += ok
        cat[1] += wrong
        cat[2] += 1
    return totals, {f"{g}/{c}": v for (g, c), v in per_category.items()}


def by_group(samples, cases):
    groups = defaultdict(list)
    for i, sample in enumerate(samples):
        groups[cases[i % len(cases)]["group"]].append(sample)
    return {
        g: {"p50_us": percentile(sorted(v), 0.5) / 1e3, "p99_us": percentile(sorted(v), 0.99) / 1e3}
        for g, v in groups.items()
    }


def result_paths(directory):
    outputs = {p.stem: p for p in directory.glob("*.jsonl")}
    timings = {p.name.removesuffix(".timing.json") for p in directory.glob("*.timing.json")}
    if not outputs and not timings:
        raise ValueError(f"{directory}: no benchmark result files")
    missing = sorted([f"{name}.jsonl" for name in timings - outputs.keys()]
                     + [f"{name}.timing.json" for name in outputs.keys() - timings])
    if missing:
        raise ValueError(f"{directory}: missing benchmark files: {', '.join(missing)}")
    return sorted(outputs.values())


def corpus_bytes(cases):
    # Score-only subsets can omit raw altogether; measured corpora include it on every row.
    if not any("raw" in case for case in cases):
        return None
    total = 0
    for case in cases:
        raw = case.get("raw")
        if not isinstance(raw, str):
            raise ValueError(f"case {case['id']!r}: raw must be a string on every measured corpus row")
        total += len(raw.encode("utf-8"))
    return total


def timing_summary(path, cases, rust_lock=None, *, input_bytes=None):
    t = json.loads(path.read_text())
    tool = path.name.removesuffix(".timing.json")
    if "tool" in t and t["tool"] != tool:
        raise ValueError(f"{path}: recorded timing tool {t['tool']!r} does not match filename tool {tool!r}")
    reps = t["reps"]
    samples = t["samples_ns"]
    if not cases:
        raise ValueError(f"{path}: cannot score timings for an empty corpus")
    if type(reps) is not int or reps < 1:
        raise ValueError(f"{path}: reps must be a positive integer")
    if not isinstance(samples, list):
        raise ValueError(f"{path}: samples_ns must be an array")
    expected = len(cases) * reps
    if len(samples) != expected:
        raise ValueError(
            f"{path}: expected {expected} timing samples ({len(cases)} cases x {reps} reps), "
            f"got {len(samples)}"
        )
    for i, sample in enumerate(samples):
        if type(sample) is not int or sample < 0:
            raise ValueError(f"{path}: samples_ns[{i}] must be a nonnegative integer")
    measured_bytes = t["bytes_per_pass"]
    if type(measured_bytes) is not int or measured_bytes < 0:
        raise ValueError(f"{path}: bytes_per_pass must be a nonnegative integer")
    if input_bytes is not None and measured_bytes != input_bytes:
        raise ValueError(f"{path}: recorded {measured_bytes} input bytes per pass; "
                         f"the selected corpus has {input_bytes} UTF-8 bytes")
    ns = sorted(samples)
    total = sum(ns)
    if total == 0:
        raise ValueError(f"{path}: total measured time must be positive")
    versions = t["versions"]
    if t["language"] == "rust":
        versions = rust_versions(versions, rust_lock or path.with_name("rust.Cargo.lock"))
    return {
        "language": t["language"],
        "versions": versions,
        "reps": reps,
        "calls": len(ns),
        "ops_per_sec": len(ns) / total * 1e9,
        "mb_per_sec": measured_bytes * reps / total * 1e3,
        "p50_us": percentile(ns, 0.50) / 1e3,
        "p99_us": percentile(ns, 0.99) / 1e3,
        "mean_us": statistics.fmean(ns) / 1e3,
        "by_group": by_group(samples, cases),
    }


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--results", type=Path, required=True)
    parser.add_argument("--corpus", type=Path, help="measured corpus (default: label snapshot, then bench/data/corpus.jsonl)")
    parser.add_argument("--rust-lock", type=Path, help="Cargo.lock from the measured Rust build (default: <results>/rust.Cargo.lock)")
    args = parser.parse_args()

    snapshot = args.results / "inputs" / "corpus.jsonl"
    if snapshot.is_file():
        if args.corpus is not None and not filecmp.cmp(args.corpus, snapshot, shallow=False):
            parser.error("--corpus differs from the input recorded for this result label")
        corpus = snapshot
    else:
        corpus = args.corpus or BENCH / "data" / "corpus.jsonl"
    cases = [load_value(line) for line in corpus.open()]
    schemas = {p.stem: load_value(p.read_text()) for p in (BENCH / "schemas").glob("*.json")}
    validators = {k: Referee(v) for k, v in schemas.items()}

    validate_oracles(cases, validators)
    input_bytes = corpus_bytes(cases)
    summary = {}
    for path in result_paths(args.results):
        totals, categories = score_tool(path, cases, validators)
        summary[path.stem] = {
            "totals": totals,
            "categories": categories,
            "timing": timing_summary(path.with_suffix(".timing.json"), cases, args.rust_lock, input_bytes=input_bytes),
        }
    (args.results / "summary.json").write_text(json.dumps(summary, indent=2))
    for tool, s in summary.items():
        t, tm = s["totals"], s["timing"]
        passed = f"{t['passed']}/{t['value_cases']}" if t["value_cases"] else "n/a"
        print(
            f"{tool:24} pass {passed}  correct {t['correct']}/{len(cases)}"
            f"  wrong {t['wrong_fix']}  {tm['ops_per_sec']:>9.0f} ops/s  {tm['mb_per_sec']:7.2f} MB/s"
            f"  p50 {tm['p50_us']:8.1f}us  p99 {tm['p99_us']:8.1f}us"
        )


if __name__ == "__main__":
    main()
