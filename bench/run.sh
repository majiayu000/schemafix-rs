#!/usr/bin/env bash
# Reproduce the whole benchmark:  bench/run.sh <label> [reps]
# Results land in bench/results/<label>/ (raw outputs, timings, summary.json, env.json).
set -euo pipefail

LABEL="${1:?usage: bench/run.sh <label> [reps]}"
REPS="${2-5}"
if [[ ! $REPS =~ ^[1-9][0-9]*$ ]]; then
  printf 'bench/run.sh: reps must be a positive decimal integer without leading zeros\n' >&2
  exit 2
fi
SEED=20261126
PER_SCHEMA=30
BENCH="$(cd "$(dirname "$0")" && pwd)"
OUT="$BENCH/results/$LABEL"
CORPUS="$OUT/inputs/corpus.jsonl"
SCHEMAS="$BENCH/schemas"
mkdir -p "$OUT"
# Never attach today's dependency versions to timing files from an older build.
LOCK="$BENCH/rust/Cargo.lock"
SNAPSHOT="$OUT/rust.Cargo.lock"
if [[ -f "$SNAPSHOT" ]]; then
  if ! cmp -s "$LOCK" "$SNAPSHOT"; then
    printf 'bench/run.sh: Rust lockfile differs from this label; use a new label\n' >&2
    exit 2
  fi
else
  for result in "$OUT"/*.jsonl "$OUT"/*.timing.json; do
    [[ -e "$result" ]] || continue
    printf 'bench/run.sh: existing results have no recorded Rust lockfile; use a new label\n' >&2
    exit 2
  done
  cp "$LOCK" "$SNAPSHOT"
fi

# Don't assign today's corpus to measurements that predate snapshots.
if [[ ! -f "$CORPUS" ]]; then
  for result in "$OUT"/*.jsonl "$OUT"/*.timing.json; do
    [[ -e "$result" ]] || continue
    printf 'bench/run.sh: existing results have no recorded corpus; use a new label\n' >&2
    exit 2
  done
fi

(cd "$BENCH/python" && uv sync -q)
(cd "$BENCH/node" && npm ci --silent)
(cd "$BENCH/rust" && cargo build --release --locked -q)

mkdir -p "$OUT/inputs"
GENERATED="$(mktemp "$OUT/inputs/.corpus.XXXXXX")"
trap 'rm -f "$GENERATED"' EXIT
(cd "$BENCH/corpus" && uv run --project "$BENCH/python" python gen.py \
  --seed "$SEED" --per-schema "$PER_SCHEMA" --out "$GENERATED")
if [[ -f "$CORPUS" ]]; then
  if ! cmp -s "$GENERATED" "$CORPUS"; then
    printf 'bench/run.sh: corpus differs from this label; use a new label\n' >&2
    exit 2
  fi
else
  mv "$GENERATED" "$CORPUS"
fi

for tool in schemafix jsonrepair_jsonschema rstructor_mock rstructor_decode; do
  echo "== $tool"
  "$BENCH/rust/target/release/schemafix-bench" "$tool" "$CORPUS" "$SCHEMAS" "$OUT" "$REPS"
done
for tool in json_repair_schema json_repair_salvage json_repair_plain instructor; do
  echo "== $tool"
  (cd "$BENCH/python" && uv run python harness.py --tool "$tool" --corpus "$CORPUS" \
    --schemas "$SCHEMAS" --out "$OUT" --reps "$REPS")
done
for tool in ajv_strict ajv_coerce; do
  echo "== $tool"
  (cd "$BENCH/node" && node harness.mjs --tool "$tool" --corpus "$CORPUS" \
    --schemas "$SCHEMAS" --out "$OUT" --reps "$REPS")
done

cat > "$OUT/env.json" <<JSON
{
  "machine": "$(sysctl -n hw.model 2>/dev/null || uname -m)",
  "cpu": "$(sysctl -n machdep.cpu.brand_string 2>/dev/null || uname -p)",
  "cores": "$(sysctl -n hw.ncpu 2>/dev/null || nproc)",
  "memory_bytes": "$(sysctl -n hw.memsize 2>/dev/null || echo unknown)",
  "os": "$(uname -sr)",
  "rustc": "$(rustc --version)",
  "python": "$(cd "$BENCH/python" && uv run python --version)",
  "node": "$(node --version)",
  "seed": $SEED,
  "per_schema": $PER_SCHEMA,
  "reps": $REPS,
  "date": "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
}
JSON

(cd "$BENCH" && uv run --project python python score.py --results "$OUT" --corpus "$CORPUS")
