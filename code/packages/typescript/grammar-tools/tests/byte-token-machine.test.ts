import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { stripTypeScriptTypes } from "node:module";
import { test } from "node:test";
import {
  compileByteTokenMachineSource,
  parseTokenGrammar,
  type TokenDefinition,
} from "../src/index.js";

type Pattern = Pick<TokenDefinition, "pattern" | "isRegex">;

interface Machine {
  BYTE_TOKEN_START: number;
  acceptedByteToken(state: number): number;
  advanceByteToken(state: number, byte: number): number;
}

const encoder = new TextEncoder();
const literal = (pattern: string): Pattern => ({ pattern, isRegex: false });
const regex = (pattern: string): Pattern => ({ pattern, isRegex: true });

async function load(source: string): Promise<Machine> {
  const javascript = stripTypeScriptTypes(source);
  return import("data:text/javascript," + encodeURIComponent(javascript));
}

// Each new acceptance outranks any saved checkpoint. The scanner still needs
// to charge replay when a returned checkpoint precedes the end of this probe.
function matchAt(machine: Machine, input: string, start = 0): { index: number; end: number } | undefined {
  const bytes = encoder.encode(input);
  let state = machine.BYTE_TOKEN_START;
  let checkpoint: { index: number; end: number } | undefined;
  for (let offset = start; offset < bytes.length; offset++) {
    state = machine.advanceByteToken(state, bytes[offset]);
    if (state === -1) break;
    const index = machine.acceptedByteToken(state);
    if (index !== -1) checkpoint = { index, end: offset + 1 };
  }
  return checkpoint;
}

test("generated TypeScript keeps catalogue order, alternative order and greedy checkpoints", async () => {
  const cases = [
    { patterns: [literal("a"), literal("aa")], input: "aa", index: 0, end: 1 },
    { patterns: [literal("aa"), literal("a")], input: "aa", index: 0, end: 2 },
    { patterns: [literal("aa"), literal("a")], input: "ab", index: 1, end: 1 },
    { patterns: [regex("a|aa"), literal("aa")], input: "aa", index: 0, end: 1 },
    { patterns: [regex("(?:a|aa)b"), literal("a")], input: "aab", index: 0, end: 3 },
    { patterns: [regex("a+a"), literal("a")], input: "aaaa!", index: 0, end: 4 },
    { patterns: [regex("a+b"), literal("a")], input: "aaaa!", index: 1, end: 1 },
  ];
  for (const { patterns, input, index, end } of cases) {
    const machine = await load(compileByteTokenMachineSource(patterns));
    assert.deepEqual(matchAt(machine, input), { index, end });
    assert.equal(matchAt(machine, "!"), undefined);
    assert.equal(matchAt(machine, ""), undefined);
  }
});

test("the canonical definition catalogue agrees with ordered sticky matches", async () => {
  const grammar = parseTokenGrammar(readFileSync(
    new URL("../../../../grammars/warrant/warrant.tokens", import.meta.url), "utf8",
  ));
  const definitions = [...grammar.skipDefinitions, ...grammar.definitions];
  const source = compileByteTokenMachineSource(definitions);
  assert.equal(source, compileByteTokenMachineSource(definitions));
  const machine = await load(source);
  const reference = definitions.map(({ isRegex, pattern }) =>
    isRegex ? new RegExp(pattern, "y") : pattern,
  );
  const samples = [
    "", "x", "->", "=>", "<=", "<", "-- comment π\n", " \t", "--", "-", "a.b", "a.b.", "a..b",
    "0", "00", "0x", "0xf", "0x01u32extra", "1u8", "99i64", "1u640", "1u3",
    "1234567890".repeat(10) + "u32", "1234567890".repeat(10) + "u3x",
    'b"00ff"', 'b"0"', 'b"0f' + "aa".repeat(24), 'b"00x"', 'b"00😀"',
    '"😀"', '"\\😀"', '"unterminated', '"a\na"', '"\\\nb"', ")", "(name", "|",
  ];
  let words = [""];
  for (let size = 1; size <= 3; size++) {
    words = words.flatMap((prefix) => ["0", "1", "b", '"', ".", "-", "a"].map((byte) => prefix + byte));
    samples.push(...words);
  }
  for (const sample of samples) {
    const input = "!" + sample;
    let expected: { index: number; end: number } | undefined;
    for (let index = 0; index < reference.length; index++) {
      const definition = reference[index];
      let value: string | undefined;
      if (typeof definition === "string") {
        if (input.startsWith(definition, 1)) value = definition;
      } else {
        definition.lastIndex = 1;
        value = definition.exec(input)?.[0];
      }
      if (value !== undefined) {
        expected = { index, end: 1 + encoder.encode(value).length };
        break;
      }
    }
    assert.deepEqual(matchAt(machine, input, 1), expected, JSON.stringify(sample));
  }
});

test("emission keeps grammar text out of generated code and rejects invalid byte inputs", async () => {
  const text = '"; LEAK_SENTINEL \\';
  const source = compileByteTokenMachineSource([literal(text), regex("[^a-z]")]);
  assert.doesNotMatch(source, /LEAK_SENTINEL|RegExp|eval|\.tokens/);
  const machine = await load(source);
  assert.deepEqual(matchAt(machine, text), { index: 0, end: encoder.encode(text).length });
  for (const byte of [-1, 256, 65.5, Infinity, NaN]) {
    assert.equal(machine.advanceByteToken(machine.BYTE_TOKEN_START, byte), -1);
  }
  assert.equal(machine.advanceByteToken(-1, 65), -1);
  assert.equal(machine.acceptedByteToken(-1), -1);
  assert.equal(machine.acceptedByteToken(machine.BYTE_TOKEN_START), -1);
  assert.throws(() => compileByteTokenMachineSource([regex("a(?=b)")]), { kind: "unsupported" });
});

test("catalogue, graph, state and construction-work limits fail closed", () => {
  assert.throws(() => compileByteTokenMachineSource([]), { kind: "definitions" });
  const wide = Array.from({ length: 128 }, () => literal("a"));
  assert.ok(compileByteTokenMachineSource(wide).includes("advanceByteToken"));
  assert.throws(() => compileByteTokenMachineSource([...wide, literal("a")]), { kind: "definitions" });
  const repeated = Array.from({ length: 17 }, () => literal("a".repeat(512)));
  assert.throws(() => compileByteTokenMachineSource(repeated), { kind: "operations" });

  // Which trailing "a" can begin the final fixed-width suffix changes with
  // the recent input. The state cap bounds the machine for that vocabulary.
  assert.throws(() => compileByteTokenMachineSource([regex("[ab]*a[ab]{16}")]), { kind: "states" });
  const manyRanges = Array.from({ length: 128 }, () => regex("[ACEGIKMOQSUWYacegikmoqsuwy]{32}"));
  assert.throws(() => compileByteTokenMachineSource(manyRanges), { kind: "work" });
});

test("layout compilation proves a finite checkpoint replay bound", async () => {
  const options = { requireBoundedReplay: true };
  const bounded = await load(compileByteTokenMachineSource([regex("[0-9]+(?:u64)?"), regex("[a-z]+")], options));
  assert.equal(Reflect.get(bounded, "BYTE_TOKEN_MAX_REPLAY"), 2);
  assert.throws(
    () => compileByteTokenMachineSource([regex("a+b"), literal("a")], options),
    { kind: "replay" },
  );
  // A long path before any checkpoint can stop with no match and no replay.
  const first = await load(compileByteTokenMachineSource([regex("a+b")], options));
  assert.equal(Reflect.get(first, "BYTE_TOKEN_MAX_REPLAY"), 0);
});
