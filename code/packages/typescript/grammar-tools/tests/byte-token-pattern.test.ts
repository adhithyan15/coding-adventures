import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import {
  ByteTokenPatternError,
  compileByteTokenPattern,
  parseTokenGrammar,
  type ByteTokenProgram,
} from "../src/index.js";

const encoder = new TextEncoder();

// This test-only interpreter makes the ordered graph observable while the
// ahead-of-time scanner emitter is developed. A failed path can revisit an
// instruction only at a new byte position. The runtime scanner will not use
// this interpreter or allocate a set of visited positions.
function match(program: ByteTokenProgram, bytes: Uint8Array, start = 0): number | undefined {
  const pending: Array<readonly [number, number]> = [[program.entry, start]];
  const visited = new Set<number>();
  while (pending.length > 0) {
    const [index, offset] = pending.pop()!;
    const visit = index * (bytes.length + 1) + offset;
    if (visited.has(visit)) continue;
    visited.add(visit);

    const operation = program.operations[index];
    switch (operation.kind) {
      case "accept":
        return offset;
      case "split":
        pending.push([operation.second, offset], [operation.first, offset]);
        break;
      case "byte": {
        const value = bytes[offset];
        if (offset < bytes.length && operation.ranges.some(([low, high]) => low <= value && value <= high)) {
          pending.push([operation.next, offset + 1]);
        }
        break;
      }
    }
  }
}

function regex(pattern: string): ByteTokenProgram {
  return compileByteTokenPattern({ pattern, isRegex: true });
}

test("literal definitions consume exact bytes at the supplied start", () => {
  const program = compileByteTokenPattern({ pattern: "a+?", isRegex: false });
  assert.equal(match(program, encoder.encode("xxa+?"), 2), 5);
  assert.equal(match(program, encoder.encode("xxa+?"), 1), undefined);
  assert.equal(match(program, encoder.encode("a+")), undefined);
});

test("ordered alternatives and greedy repetitions preserve the reference match width", () => {
  const cases: Array<[string, string, number | undefined]> = [
    ["a|aa", "aa", 1],
    ["aa|a|b", "aa", 2],
    ["aa|a|b", "ab", 1],
    ["(?:a|aa)b", "aab", 3],
    ["a+a", "aaaa!", 4],
    ["a+a", "a!", undefined],
    ["a?a", "ax", 1],
    ["a*b", "b!", 1],
    ["a{0}b", "b!", 1],
    ["a{2}b", "aab!", 3],
    ["a{2}b", "aaab!", undefined],
    ["[a-c-]+", "-abcZ", 4],
    ["[-a-c]+", "abc-Z", 4],
    [String.raw`\[\]\(\)\?\*\+\{\}\|\.\^\$\/\\\-`, "[]()?*+{}|.^$/\\-", 16],
    [String.raw`\n\r\t`, "\n\r\t!", 3],
  ];
  for (const [pattern, input, expected] of cases) {
    assert.equal(match(regex(pattern), encoder.encode(input)), expected, `${pattern} / ${input}`);
  }
});

test("classes produce sorted, coalesced byte ranges and include the high-byte complement", () => {
  const program = regex("[b-dac-fb]");
  assert.deepEqual(program.operations, [
    { kind: "accept" },
    { kind: "byte", ranges: [[97, 102]], next: 0 },
  ]);
  const complement = regex(String.raw`[^a-z\r\n]`);
  assert.equal(match(complement, Uint8Array.of(0xff)), 1);
  assert.equal(match(complement, Uint8Array.of(0x80)), 1);
  assert.equal(match(complement, Uint8Array.of(0x61)), undefined);
  assert.equal(match(complement, Uint8Array.of(0x0a)), undefined);
});

test("Warrant token patterns match the sticky reference on short words and suffix probes", () => {
  const grammar = parseTokenGrammar(readFileSync(
    new URL("../../../../grammars/warrant/warrant.tokens", import.meta.url), "utf8",
  ));
  const samples = new Set([
    "", "->", "=>", "==", "!=", "<=", ">=", "-- note π\n", " \t ",
    'b"00ff"', 'b"0"', 'b"00ff', 'b"bad!"', '""', '"one\\\" two"', '"emoji 🌿"',
    '"\\🌿"', '"unterminated', '"line\nbreak"', "0", "00", "08u8", "123u8", "123u16",
    "123u32", "123u64", "123i8", "123i16", "123i32", "123i64", "0x", "0x0f", "0x0fu64",
    "123u640", "abc.Def_2", "name..x", "first.second.third.", "name.", "!abc", "(", ")",
    "1234567890".repeat(8) + "u32", "1234567890".repeat(8) + "u3x",
    'b"' + "00".repeat(32), 'b"' + "00".repeat(32) + '"',
  ]);
  let words = [""];
  for (let size = 1; size <= 3; size++) {
    words = words.flatMap((prefix) => ["a", "b", "0", "1", '.', '"', "-"].map((byte) => prefix + byte));
    for (const word of words) samples.add(word);
  }

  for (const definition of [...grammar.skipDefinitions, ...grammar.definitions]) {
    const program = compileByteTokenPattern(definition);
    const reference = definition.isRegex ? new RegExp(definition.pattern, "y") : undefined;
    for (const sample of samples) {
      let value: string | undefined;
      if (reference !== undefined) {
        reference.lastIndex = 0;
        value = reference.exec(sample)?.[0];
      } else if (sample.startsWith(definition.pattern)) {
        value = definition.pattern;
      }
      assert.equal(match(program, encoder.encode(sample)), value === undefined ? undefined : encoder.encode(value).length,
        `${definition.name} / ${JSON.stringify(sample)}`);
    }
  }
});

test("refusals expose closed kinds and an offset without echoing grammar text", () => {
  function refused(pattern: string, kind: ByteTokenPatternError["kind"], at?: number): void {
    assert.throws(() => regex(pattern), (error: unknown) => {
      assert.ok(error instanceof ByteTokenPatternError);
      assert.equal(error.kind, kind, pattern);
      assert.ok(Number.isInteger(error.offset) && error.offset >= 0 && error.offset <= pattern.length);
      if (at !== undefined) assert.equal(error.offset, at);
      assert.doesNotMatch(error.message + JSON.stringify(error), /LEAK_SENTINEL/);
      return true;
    });
  }
  for (const pattern of ["", "a|", "|a", "(?:)", "a)", "a[", "a[xy", "[]", "[^]", "[z-a]", "a{", "a{}", "a\\", "(?:a", "*"]) {
    refused(pattern, "syntax");
  }
  for (const pattern of ["a.", "^a", "a$", "(a)", "(?<=a)b", String.raw`a\1`, String.raw`\p{L}`, String.raw`\w`, "a{2,3}", "a??b", "a*+b", "a++b", "[λ]"]) {
    refused(pattern, "unsupported");
  }
  refused("a(?=LEAK_SENTINEL)", "unsupported", 1);
  for (const pattern of ["a*", "a?", "a{0}", "a+|b?", "(?:a?)*b", "(?:a?){2}b"]) {
    refused(pattern, "nullable");
  }
  assert.throws(() => compileByteTokenPattern({ pattern: "", isRegex: false }), { kind: "nullable", offset: 0 });
  assert.throws(() => compileByteTokenPattern({ pattern: "aλ", isRegex: false }), { kind: "unsupported", offset: 1 });
});

test("length, nesting, repeat count and operation limits have inclusive edges", () => {
  assert.equal(regex("a".repeat(512)).operations.length, 513);
  assert.throws(() => regex("a".repeat(513)), { kind: "limit", offset: 512 });
  const nest = (depth: number): string => "(?:".repeat(depth) + "a" + ")".repeat(depth);
  assert.equal(regex(nest(32)).operations.length, 2);
  assert.throws(() => regex(nest(33)), { kind: "limit", offset: 96 });
  assert.equal(regex("a{32}").operations.length, 33);
  assert.throws(() => regex("a{33}"), { kind: "limit", offset: 1 });
  assert.equal(regex("(?:(?:a{32}){31}){2}a{32}a{31}").operations.length, 2048);
  assert.throws(() => regex("(?:(?:a{32}){32}){2}"), { kind: "limit" });
});

test("lowering is deterministic and seals the public operation graph", () => {
  const first = regex("(?:ab|c)+d?");
  assert.deepEqual(first, regex("(?:ab|c)+d?"));
  assert.ok(Object.isFrozen(first));
  assert.ok(Object.isFrozen(first.operations));
  for (const operation of first.operations) {
    assert.ok(Object.isFrozen(operation));
    if (operation.kind === "byte") {
      assert.ok(Object.isFrozen(operation.ranges));
      assert.ok(operation.ranges.every(Object.isFrozen));
    }
  }
});
