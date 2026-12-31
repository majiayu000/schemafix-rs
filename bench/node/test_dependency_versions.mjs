import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const harness = fileURLToPath(new URL("./harness.mjs", import.meta.url));
const versions = Object.fromEntries(["ajv", "jsonrepair"].map((name) => [
  name, JSON.parse(readFileSync(new URL(`./node_modules/${name}/package.json`, import.meta.url))).version,
]));

for (const foreignPackages of [false, true]) {
  test(`running outside bench/node, caller packages present: ${foreignPackages}`, (t) => {
    const cwd = mkdtempSync(join(tmpdir(), "schemafix-cwd-"));
    t.after(() => rmSync(cwd, { recursive: true, force: true }));
    if (foreignPackages) {
      for (const name of Object.keys(versions)) {
        const dir = join(cwd, "node_modules", name);
        mkdirSync(dir, { recursive: true });
        writeFileSync(join(dir, "package.json"), JSON.stringify({ name, version: "0.0.0-foreign" }));
      }
    }
    mkdirSync(join(cwd, "schemas"));
    writeFileSync(join(cwd, "schemas", "number.json"), '{"type":"integer"}');
    writeFileSync(join(cwd, "cases.jsonl"), '{"id":"one","schema":"number","raw":"1"}\n');
    const r = spawnSync(process.execPath, [harness, "--tool", "ajv_strict", "--schemas", "schemas",
      "--corpus", "cases.jsonl", "--out", "out", "--reps", "1"], { cwd, encoding: "utf8" });
    assert.equal(r.status, 0, r.stderr);
    const read = (name) => JSON.parse(readFileSync(join(cwd, "out", name), "utf8"));
    assert.deepEqual(read("ajv_strict.jsonl"), { id: "one", output: 1 });
    const timing = read("ajv_strict.timing.json");
    assert.deepEqual(timing.versions, { ...versions, node: process.version });
    assert.equal(timing.samples_ns.length, 1);
  });
}
