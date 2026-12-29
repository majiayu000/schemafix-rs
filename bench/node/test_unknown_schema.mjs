import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const cwd = fileURLToPath(new URL(".", import.meta.url));

test("an unknown corpus schema fails before writing results; ordinary rejection still counts", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "schemafix-node-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const corpus = join(dir, "cases.jsonl");
  const schemas = join(dir, "schemas");
  const out = join(dir, "out");
  mkdirSync(schemas);
  writeFileSync(join(schemas, "weather.json"), '{"type":"integer"}');
  const row = (id, schema, raw) => JSON.stringify({ id, schema, raw });
  const run = () => spawnSync(process.execPath, ["harness.mjs", "--tool", "ajv_strict",
    "--corpus", corpus, "--schemas", schemas, "--out", out, "--reps", "1"], { cwd, encoding: "utf8" });
  const good = row("one", "weather", "1");
  const rejected = row("two", "weather", '"text"');
  for (const badSchema of ["wether", "constructor"]) {
    writeFileSync(corpus, [good, row("bad", badSchema, "1")].join("\n"));
    const bad = run();
    assert.notEqual(bad.status, 0);
    assert.ok(bad.stderr.includes(`case bad: unknown schema ${JSON.stringify(badSchema)}`), bad.stderr);
    assert.equal(existsSync(out), false);
  }
  writeFileSync(corpus, [good, rejected].join("\n"));
  const ok = run();
  assert.equal(ok.status, 0, ok.stderr);
  const rows = readFileSync(join(out, "ajv_strict.jsonl"), "utf8").trim().split("\n").map(JSON.parse);
  assert.deepEqual(rows, [{ id: "one", output: 1 }, { id: "two", output: null }]);
  assert.equal(JSON.parse(readFileSync(join(out, "ajv_strict.timing.json"), "utf8")).samples_ns.length, 2);
});
