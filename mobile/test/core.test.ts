// The real core, loaded as the app loads it.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { loadCore } from "../src/core.ts";

const file = (name: string) => readFile(new URL(`../public/${name}`, import.meta.url));
const readKel = await loadCore(await file("ckeri-core.wasm"));
const sample = new Uint8Array(await file("sample.cesr"));

test("reads an inception and a rotation", () => {
  const events = readKel(sample);
  assert.deepEqual(events.map((e) => [e.sequence, e.type]), [[0, "icp"], [1, "rot"]]);
  assert.equal(events[1].digest, "EIJARdhjFLBpxhnwjhKkHoNYkOCNm5n9TlHGXrhZOQxH");
  assert.ok(events.every((e) => e.signatures > 0));
});

test("gives the parser's reason for a refusal", () => {
  assert.throws(() => readKel(new TextEncoder().encode("junk")), {
    message: "KEL does not start with a KERI 1.0 JSON message",
  });
  assert.throws(() => readKel(sample.subarray(0, sample.length - 100)), /KEL/);
});

test("stays usable over many calls and a log larger than its first memory", () => {
  assert.throws(() => readKel(new Uint8Array(32 * 1024 * 1024).fill(0x7b)));
  for (let i = 0; i < 500; i++) assert.equal(readKel(sample).length, 2);
});

test("an empty log has no events", () => {
  assert.deepEqual(readKel(new Uint8Array()), []);
});
