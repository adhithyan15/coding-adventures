/**
 * A control definition is untrusted: the reader and the checks are bounded,
 * the writers emit only checked strings, and no message repeats the input.
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

import {
  TableRun,
  check,
  checkBindings,
  definitionFromStatesJson,
  toMermaid,
  vectorsJson,
} from "@coding-adventures/state-machine/src/table.js";
import { StateMachineError } from "@coding-adventures/state-machine/src/errors.js";

const source = readFileSync(
  new URL(
    "../../../../packages/rust/state-machine-source-compiler/tests/fixtures/lease.states.json",
    import.meta.url,
  ),
  "utf8",
);
const lease = definitionFromStatesJson(source);
const names = (n: number, p: string) => Array.from({ length: n }, (_, i) => `${p}${i}`);

/** `states` x `events` pairs, none of them handled. */
const grid = (states: number, events: number) => ({
  name: "grid",
  initial: "s0",
  alphabet: names(events, "e"),
  guards: [],
  states: names(states, "s").map((id) => ({ id, final: false })),
  transitions: [],
  refusals: [],
});

test("findings are capped and the rest counted", () => {
  const findings = check(grid(100, 100));
  assert.equal(findings.length, 257);
  assert.equal(findings[256]?.kind, "truncated");
});

test("too many pairs is refused, by the check and by the writer", () => {
  const findings = check(grid(257, 256));
  assert.deepEqual(findings.map((f) => f.kind), ["too-large"]);
  assert.throws(() => vectorsJson(grid(257, 256)), StateMachineError);
  assert.equal(check(grid(256, 256)).length, 257);
});

test("the vector file is bounded when every pair has many guards", () => {
  const guards = names(8, "g");
  const definition = {
    ...grid(1, 1000),
    guards,
    transitions: names(1000, "e").flatMap((on) =>
      guards.map((guard) => ({ from: "s0", on, to: "s0", guard, actions: [] })),
    ),
  };
  assert.throws(() => vectorsJson(definition), StateMachineError);
});

/** The fixture with one edit to its parsed JSON, as text. */
function edited(edit: (json: any) => void): string {
  const json = JSON.parse(source);
  edit(json);
  return JSON.stringify(json);
}

const limited = (text: string, code: string) =>
  assert.throws(
    () => definitionFromStatesJson(text),
    (e: unknown) => e instanceof StateMachineError && e.code === code,
    code,
  );

test("the reader has the limits of the Rust readers", () => {
  limited(source + " ".repeat(256 * 1024), "DEFINITION_LIMIT_EXCEEDED");
  // 100,000 characters, 300,000 bytes.
  limited(source + "\u3000".repeat(100_000), "DEFINITION_LIMIT_EXCEEDED");
  limited(
    edited((j) => (j.states = names(4097, "s").map((id) => ({ id })))),
    "STATE_LIMIT_EXCEEDED",
  );
  limited(edited((j) => (j.alphabet = names(4097, "e"))), "SYMBOL_LIMIT_EXCEEDED");
  limited(
    edited((j) => (j.transitions[0].actions = names(4097, "a"))),
    "SYMBOL_LIMIT_EXCEEDED",
  );
  for (const key of ["transitions", "refusals"]) {
    limited(
      edited((j) => (j[key] = Array.from({ length: 16385 }, () => ({})))),
      "TRANSITION_LIMIT_EXCEEDED",
    );
  }
});

test("a repeated key is refused, as the Rust reader refuses it", () => {
  for (const text of [
    source.replace('"name": "lease",', '"name": "other", "name": "lease",'),
    source.replace('"name": "lease",', '"n\\u0061me": "lease", "name": "lease",'),
    source.replace('"to": "acked",', '"to": "ready", "to": "acked",'),
  ]) {
    assert.notEqual(text, source);
    assert.throws(() => definitionFromStatesJson(text), /duplicate key/);
  }
  // The same key in sibling objects, and key-like strings as values, are fine.
  definitionFromStatesJson(source);
});

test("the writers refuse a bad or undeclared reference", () => {
  const first = lease.transitions[0]!;
  const rest = lease.transitions.slice(1);
  const refused = lease.refusals.slice(1);
  for (const bad of ['a"\n```', "undeclared"]) {
    for (const definition of [
      { ...lease, initial: bad },
      { ...lease, transitions: [{ ...first, from: bad }, ...rest] },
      { ...lease, transitions: [{ ...first, to: bad }, ...rest] },
      { ...lease, transitions: [{ ...first, on: bad }, ...rest] },
      { ...lease, transitions: [{ ...first, guard: bad }, ...rest] },
      { ...lease, refusals: [{ from: bad, on: "ack" }, ...refused] },
      { ...lease, refusals: [{ from: "ready", on: bad }, ...refused] },
    ]) {
      assert.throws(() => vectorsJson(definition), StateMachineError);
      assert.throws(() => toMermaid(definition), StateMachineError);
    }
  }
});

test("no message repeats raw input", () => {
  const bad = "x\n[forged] ".repeat(50);
  const attempts = [
    () => definitionFromStatesJson(edited((j) => (j[bad] = 1))),
    () => definitionFromStatesJson(edited((j) => (j.transitions[0].to = bad))),
    () => definitionFromStatesJson(bad),
    () => new TableRun(lease, bad),
    () => new TableRun(lease).setCurrentState(bad),
    () => checkBindings(lease, { guards: { [bad]: () => true }, effects: {} }),
  ];
  for (const attempt of attempts) {
    assert.throws(
      attempt,
      (e: unknown) =>
        e instanceof Error && !e.message.includes("\n") && e.message.length < 200,
    );
  }
});
