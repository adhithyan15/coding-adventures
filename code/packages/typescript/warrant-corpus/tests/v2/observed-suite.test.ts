import assert from "node:assert/strict";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { loadV2Corpus, runObservedSuite } from "../../src/v2/corpus.ts";
import type { Value } from "../../src/v2/values.ts";
import type { V2Subject } from "../../src/v2/subject.ts";
import { makeV2Subject } from "../../src/v2/subject.ts";
import { parseV2Binding, BindingArgumentError, type V2BindingHost } from "../../src/v2/binding.ts";

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../../../../../../");
const CORPUS = join(REPO_ROOT, "code", "specs", "fixtures", "board-vm-crc-warrant-v2");
const PREDICATES = join(REPO_ROOT, "code", "specs", "fixtures", "logic-gates-basic-warrant-v2");

function crc16(input: Uint8Array): number {
  let crc = 0xffff;
  for (const byte of input) {
    crc ^= byte << 8;
    for (let bit = 0; bit < 8; bit += 1) crc = ((crc << 1) ^ ((crc & 0x8000) === 0 ? 0 : 0x1021)) & 0xffff;
  }
  return crc;
}

const CRC_HOST: V2BindingHost = {
  values: { Bytes: ["Uint8Array"], U16: ["number"] },
  exports: ["crc16CcittFalse"],
  discriminators: [],
  immutable: [],
};
const CRC_BINDING = new TextEncoder().encode([
  "lane typescript",
  "package typescript/board-vm-client",
  "module board_vm_crc",
  "import src/codec.ts",
  "source src",
  "seed 0",
  "depth full",
  "levels ir.core,ir.fixed",
  "values Bytes=Uint8Array U16=number",
  "op crc16 export=crc16CcittFalse args=Uint8Array ret=number",
  "",
].join("\n"));

function crcSubject(corpus: ReturnType<typeof loadV2Corpus>, fn: (input: Uint8Array) => number, observedArgs: Uint8Array[]): V2Subject {
  return makeV2Subject(parseV2Binding(CRC_BINDING), corpus, CRC_HOST, new Map([
    ["crc16CcittFalse", (input: Uint8Array) => { observedArgs.push(input); return fn(input); }],
  ]));
}

test("observed suite calls the real subject and checks returned values against the corpus model", () => {
  const corpus = loadV2Corpus(CORPUS, ["ir.core", "ir.fixed"]);
  const record = corpus.suites.find((row) => row.id === "warrant/board_vm_crc/exhaustive/crc16_singleton");
  assert.ok(record);
  const received: Uint8Array[] = [];
  const subject = crcSubject(corpus, crc16, received);
  const run = runObservedSuite(corpus, record, subject);
  assert.equal(run.cases, 256);
  assert.equal(run.calls, 256);
  assert.equal(run.observedCalls, 256);
  assert.equal(subject.callsTo("crc16"), 256);
  assert.equal(new Set(received).size, 256, "the subject adapter passes a fresh byte array for each invocation");
  const previousSubject = record.suite?.program.state.subject;
  const previousCalls = record.suite?.program.state.calls;
  const sentinel = () => 7;
  (record.suite as NonNullable<typeof record.suite>).program.state.subject = sentinel;
  (record.suite as NonNullable<typeof record.suite>).program.state.calls = 991;
  assert.equal(runObservedSuite(corpus, record, subject).cases, 256);
  assert.equal(record.suite?.program.state.subject, sentinel);
  assert.equal(record.suite?.program.state.calls, 991);
  (record.suite as NonNullable<typeof record.suite>).program.state.calls = 992;
  const wrongSubject = crcSubject(corpus, (input) => crc16(input) ^ 1, []);
  assert.throws(() => runObservedSuite(corpus, record, wrongSubject), /observed subject result differs/);
  assert.equal(record.suite?.program.state.subject, sentinel);
  assert.equal(record.suite?.program.state.calls, 992);
  if (previousSubject !== undefined) (record.suite as NonNullable<typeof record.suite>).program.state.subject = previousSubject;
  if (previousCalls !== undefined) (record.suite as NonNullable<typeof record.suite>).program.state.calls = previousCalls;
  assert.throws(() => subject.call("crc16", [new Uint8Array(4097)]), BindingArgumentError);
  assert.throws(() => subject.call("missing", []), BindingArgumentError);
  assert.equal(subject.callsTo("crc16"), 512, "refused calls are not counted as entered host operations");
});

test("observed suite fails when a real subject result differs from the compiled expected model", () => {
  const corpus = loadV2Corpus(CORPUS, ["ir.core", "ir.fixed"]);
  const record = corpus.suites.find((row) => row.id === "warrant/board_vm_crc/exhaustive/crc16_singleton");
  assert.ok(record);
  const received: Uint8Array[] = [];
  const subject = crcSubject(corpus, (input) => crc16(input) ^ 1, received);
  assert.throws(() => runObservedSuite(corpus, record, subject satisfies V2Subject), /observed subject result differs/);
  assert.equal(subject.callsTo("crc16"), 1);
});

test("observed predicate runs have counters even though they have no output digest", () => {
  const corpus = loadV2Corpus(PREDICATES, ["ir.core"]);
  const record = corpus.suites.find((row) => row.id.endsWith("nand_not_equals_not"));
  assert.ok(record);
  const counts = new Map<string, number>();
  const subject: V2Subject = {
    call(op: string): Value { counts.set(op, (counts.get(op) ?? 0) + 1); return { ok: 0 }; },
    callsTo(op: string): number { return counts.get(op) ?? 0; },
  };
  const run = runObservedSuite(corpus, record, subject);
  assert.equal(run.cases, 2);
  assert.equal(run.calls, 4);
  assert.equal(run.observedCalls, 4);
  assert.equal([...counts.values()].reduce((sum, value) => sum + value, 0), 4);
});

test("observed predicate failure stops the run instead of writing a pass result", () => {
  const corpus = loadV2Corpus(PREDICATES, ["ir.core"]);
  const record = corpus.suites.find((row) => row.id.endsWith("nand_not_equals_not"));
  assert.ok(record);
  const counts = new Map<string, number>();
  const subject: V2Subject = {
    call(op: string): Value { counts.set(op, (counts.get(op) ?? 0) + 1); return { ok: op === "nand_not" ? 0 : 1 }; },
    callsTo(op: string): number { return counts.get(op) ?? 0; },
  };
  assert.throws(() => runObservedSuite(corpus, record, subject), /observed predicate did not hold/);
  assert.equal([...counts.values()].reduce((sum, value) => sum + value, 0), 2);
});
