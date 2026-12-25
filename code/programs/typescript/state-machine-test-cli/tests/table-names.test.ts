/**
 * A definition is untrusted text. A control machine's names are pasted into
 * the vector file, the diagram and (in Rust) source code, so the reader takes
 * plain identifiers only. Same grammar as `state_machine::names` in Rust.
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

import {
  check,
  definitionFromStatesJson,
  toMermaid,
  vectorsJson,
} from "@coding-adventures/state-machine/src/table.js";
import {
  SmError,
  StateMachineError,
} from "@coding-adventures/state-machine/src/errors.js";

const source = readFileSync(
  new URL(
    "../../../../packages/rust/state-machine-source-compiler/tests/fixtures/lease.states.json",
    import.meta.url,
  ),
  "utf8",
);

const HOSTILE = [
  "a,}pub fn evil(){}enum Z{b",
  'a","injected":"b',
  "a\\",
  "{}",
  "a'b",
  "a\nb",
  "a\r\n```\n# heading",
  "a//",
  "a/*",
  "*/",
  "a --> b",
  "needs pairing",
  "requeue(1)",
  "$any",
  "1a",
  "_a",
  "a.b",
  "a\0b",
  "l\u0435ase",
  "a\u200bb",
  "a\u202eb",
  "\uff41",
  "a".repeat(129),
  "a".repeat(100_000),
];

// The machine name and one name of each other kind in the fixture.
const KINDS = ["lease", "acked", "claim", "attempts_left", "requeue"];

const renamed = (old: string, name: string) =>
  source.replaceAll(`"${old}"`, () => JSON.stringify(name));

test("the reader refuses every hostile name wherever it appears", () => {
  for (const name of HOSTILE) {
    for (const old of KINDS) {
      assert.throws(
        () => definitionFromStatesJson(renamed(old, name)),
        (error: unknown) =>
          error instanceof StateMachineError &&
          error.code === SmError.INVALID_NAME &&
          error.value === name &&
          // The message never repeats the input.
          error.message.length < 80,
        `${old} -> ${JSON.stringify(name.slice(0, 40))}`,
      );
    }
  }
  assert.throws(() => definitionFromStatesJson(renamed("acked", "")));
});

test("the longest legal name and awkward keywords are accepted", () => {
  for (const name of ["a".repeat(128), "self", "constructor", "a-b_9"]) {
    const definition = definitionFromStatesJson(renamed("acked", name));
    assert.ok(vectorsJson(definition).includes(`"${name}"`));
  }
});

test("the writers refuse a hand-built bad name themselves", () => {
  const good = definitionFromStatesJson(source);
  const bad = 'a"\n```';
  for (const definition of [
    { ...good, name: bad },
    { ...good, states: [...good.states, { id: bad, final: true }] },
    { ...good, alphabet: [...good.alphabet, bad] },
    { ...good, guards: [...good.guards, bad] },
    {
      ...good,
      transitions: good.transitions.map((t) => ({ ...t, actions: [bad] })),
    },
  ]) {
    assert.throws(() => vectorsJson(definition), StateMachineError);
    assert.throws(() => toMermaid(definition), StateMachineError);
    assert.ok(
      check(definition).some((f) => f.kind === "bad-name" && f.at === bad),
    );
  }
});

// A small seeded fuzz: mutated definition text either parses into identifiers
// only, or throws an Error.
test("fuzz: mutated definitions never yield a bad name", () => {
  let seed = 22776;
  const next = (n: number) => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return (seed >>> 8) % n;
  };
  const pieces = ['"', "{", "}", ",", " ", "\\n", "/*", "a", "0", "\u0435", ""];
  let accepted = 0;
  for (let round = 0; round < 20_000; round++) {
    let text = source;
    for (let edit = next(3); edit >= 0; edit--) {
      const at = next(text.length);
      text = text.slice(0, at) + pieces[next(pieces.length)] + text.slice(at + next(3));
    }
    let definition;
    try {
      definition = definitionFromStatesJson(text);
    } catch (error) {
      assert.ok(error instanceof Error);
      continue;
    }
    accepted++;
    assert.ok(!check(definition).some((f) => f.kind === "bad-name"));
    assert.doesNotThrow(() => JSON.parse(vectorsJson(definition)));
  }
  assert.ok(accepted > 0, "the fuzz never reached past the reader");
});
