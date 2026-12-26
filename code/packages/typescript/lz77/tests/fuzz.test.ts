/**
 * Fuzzing with `typescript/fuzz` (KILN22 sections 10.5 and 10.6).
 *
 * Three targets, each a mutation campaign from the committed corpus:
 *
 * | target     | reads its input as                               | holds                                   |
 * |------------|--------------------------------------------------|-----------------------------------------|
 * | decompress | a compressed stream, half of them re-framed      | refused by code, or decoded canonically |
 * | decode     | five bytes a token (offset, length, literal)     | no allocation on refusal; within budget |
 * | compress   | a three-byte parameter head, then plain data     | refused by code, or round-trips         |
 *
 * The budgets are tiny on purpose, so that mutants reach them.
 *
 * Coverage feedback comes from edges the target places by hand (which code
 * answered, how big the answer was), not from the source: the engine has no
 * instrumentation (KILN22 section 10.1). A campaign is a sample, not a proof.
 *
 * A failure prints the test's name and a count, never an input (CWE-209): no
 * check here hands input bytes to a matcher, and the campaign's crash records
 * are only counted.
 *
 * Each campaign prints what it achieved as `kiln-evidence` records, which the
 * Kiln judge holds to floors and to the Warrant file's error set (KILN22 slice
 * 4b). The judge finds the targets by their names: they start "fuzz target ".
 */

import { fuzzTarget, type CoverageBitmap, type FuzzOutcome } from "@coding-adventures/fuzz";
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  Lz77Error,
  compress,
  decodeWithAllocator,
  decodedSize,
  decompress,
  deserialiseTokens,
  fillOutput,
  serialiseTokens,
  token,
  type Lz77ErrorCode,
} from "../src/lz77.js";
import { PLAIN, STREAMS, TOKEN_BYTES } from "./fuzz-corpus.js";

/** Mutation calls per target, and the fewest that count as a campaign. */
const ITERATIONS = 20_000;
const MINIMUM_ITERATIONS = 20_000;
/** Each target must see this many inputs that are accepted, not refused. */
const MINIMUM_ACCEPTED = 1_000;
const SEED = 0x4c5a3737n; // "LZ77"

// The budgets the targets run under.
const MAX_OUTPUT = 512;
const MAX_TOKENS = 64;
const MAX_INPUT = 64;

/**
 * The codes this file expects, for coverage edges and for a run without Kiln
 * (`BUILD`). Under Kiln the judge takes the codes from the Warrant file and
 * does not read this list, so shortening it does not shorten what is required.
 */
const EVERY_CODE: readonly Lz77ErrorCode[] = [
  "MALFORMED_HEADER",
  "TRUNCATED_INPUT",
  "OFFSET_OUT_OF_RANGE",
  "TRAILING_BYTES",
  "INVALID_TOKEN",
  "INVALID_PARAMETER",
  "OUTPUT_LIMIT_EXCEEDED",
  "TOKEN_LIMIT_EXCEEDED",
  "INPUT_LIMIT_EXCEEDED",
];

/** What a target keeps, since the engine does not report it. */
interface Tally {
  accepted: number;
  readonly codes: Set<Lz77ErrorCode>;
}

/** A target's answer for one input: true if lz77 kept its promise. */
type Holds = (input: Uint8Array) => { accepted: boolean; size: number; ok: boolean };

function campaign(corpus: readonly Uint8Array[], holds: Holds) {
  const tally: Tally = { accepted: 0, codes: new Set() };
  const target = (input: Uint8Array, coverage: CoverageBitmap): FuzzOutcome => {
    const broke = (kind: string): FuzzOutcome => ({ status: "crash", kind, frames: [] });
    try {
      const { accepted, size, ok } = holds(input);
      if (!ok) return broke("contract");
      if (accepted) tally.accepted++;
      if (accepted) {
        coverage.recordEdge(100 + Math.min(size, 600));
        // Which accepted input it was, in 256 kinds: accepted mutants join the
        // corpus, so that later mutants start from something that parses.
        coverage.recordEdge(1000 + (input.reduce((sum, byte) => (sum * 31 + byte) % 65521, 7) % 256));
      } else {
        coverage.recordEdge(1);
      }
    } catch (error) {
      // Only an Lz77Error is a refusal. Anything else is a defect.
      if (!(error instanceof Lz77Error)) return broke("unexpected-error");
      tally.codes.add(error.code);
      coverage.recordEdge(2 + EVERY_CODE.indexOf(error.code));
    }
    return { status: "pass" };
  };
  const report = fuzzTarget([...corpus], { maxIterations: ITERATIONS, seed: SEED, maxInputLen: 512 }, target);
  return { report, tally };
}

const sameBytes = (a: Uint8Array, b: Uint8Array): boolean =>
  a.length === b.length && a.every((value, i) => value === b[i]);

/**
 * Most mutations change a stream's length, and then only its header is ever
 * looked at. So half the inputs (those with an even byte sum) are re-framed: a
 * partial last token is dropped and the count is made to match, which sends
 * the mutant on into the token checks. The other half go in as they are.
 */
function framed(input: Uint8Array): Uint8Array {
  if (input.length < 4 || input.reduce((sum, byte) => sum + byte, 0) % 2 !== 0) return input;
  const count = Math.floor((input.length - 4) / 4);
  const stream = input.slice(0, 4 + 4 * count);
  new DataView(stream.buffer).setUint32(0, count);
  return stream;
}

const decompressTarget: Holds = (raw) => {
  const input = framed(raw);
  const out = decompress(input, MAX_OUTPUT, MAX_TOKENS);
  // Accepted: every byte of the stream was accounted for.
  const ok =
    out.length <= MAX_OUTPUT && sameBytes(serialiseTokens(deserialiseTokens(input, MAX_TOKENS)), input);
  return { accepted: true, size: out.length, ok };
};

const decodeTarget: Holds = (input) => {
  const view = new DataView(input.buffer, input.byteOffset, input.byteLength);
  const tokens = Array.from({ length: Math.min(Math.floor(input.length / 5), MAX_TOKENS) }, (_, i) =>
    token(view.getUint16(5 * i), view.getUint16(5 * i + 2), input[5 * i + 4]!),
  );
  // A fake allocator, to see that a refused list never asks for output.
  const asked: number[] = [];
  const allocate = (size: number) => {
    asked.push(size);
    return new Uint8Array(size);
  };
  try {
    const out = decodeWithAllocator(allocate, tokens, new Uint8Array(input.length % 4), MAX_OUTPUT);
    return { accepted: true, size: out.length, ok: out.length <= MAX_OUTPUT && asked.length === 1 };
  } catch (error) {
    if (asked.length !== 0) return { accepted: false, size: 0, ok: false };
    throw error;
  }
};

const compressTarget: Holds = (input) => {
  if (input.length < 3) return { accepted: false, size: 0, ok: true };
  const plain = input.subarray(3);
  const stream = compress(plain, input[0]! * 17, input[1]!, input[2]! % 32, MAX_INPUT);
  const back = decompress(stream, MAX_INPUT, MAX_INPUT);
  return { accepted: true, size: stream.length, ok: sameBytes(back, plain) };
};

/** The code of a refusal, or what happened instead. */
function codeOf(call: () => unknown): string {
  try {
    call();
  } catch (error) {
    return error instanceof Lz77Error ? error.code : "not an Lz77Error";
  }
  return "returned";
}

// Each campaign runs once, however many tests read it.
const once = <T>(run: () => T): (() => T) => {
  let result: T | undefined;
  return () => (result ??= run());
};
const CAMPAIGNS = {
  decompress: once(() => campaign(STREAMS, decompressTarget)),
  decode: once(() => campaign(TOKEN_BYTES, decodeTarget)),
  compress: once(() => campaign(PLAIN, compressTarget)),
};

const SUITE = "fuzz campaigns";

/**
 * The minimums of KILN22 section 10.6, for one target, named as its test is.
 * The records are printed first, so that the judge has them however the
 * checks below come out.
 */
function expectACampaign(name: string, { report, tally }: ReturnType<typeof campaign>): void {
  const test = `${SUITE} > ${name}`;
  console.log(`kiln-evidence iterations ${report.mutation.calls} ${test}`);
  console.log(`kiln-evidence accepted ${tally.accepted} ${test}`);
  for (const code of tally.codes) console.log(`kiln-evidence code ${code} ${test}`);
  expect(report.usedFallbackSeed).toBe(false);
  expect(report.mutation.calls >= MINIMUM_ITERATIONS).toBe(true);
  expect(report.mutation.pass).toBe(report.mutation.calls);
  expect(report.triage.pass).toBe(report.triage.calls);
  expect(report.crashes.length + report.unrecordedCrashOutcomes).toBe(0);
  expect(report.clean).toBe(true);
  expect(tally.accepted >= MINIMUM_ACCEPTED).toBe(true);
}

describe(SUITE, () => {
  const target = (name: string, run: () => ReturnType<typeof campaign>): void =>
    it(name, () => expectACampaign(name, run()));

  target(
    "fuzz target decompress: CWE-20 every mutated stream is refused by code or decoded canonically",
    CAMPAIGNS.decompress,
  );
  target(
    "fuzz target decode: CWE-409 no mutated token list allocates for a refusal or passes the budget",
    CAMPAIGNS.decode,
  );
  target(
    "fuzz target compress: CWE-704 every mutated input and parameter is refused by code or round-trips",
    CAMPAIGNS.compress,
  );

  it("CWE-755 together the campaigns reach every error code the Warrant file names", () => {
    const reached = new Set(Object.values(CAMPAIGNS).flatMap((run) => [...run().tally.codes]));
    expect(EVERY_CODE.filter((code) => !reached.has(code))).toEqual([]);
  });

  // A byte-level mutator can only produce bytes. These are the refusals it
  // cannot reach, each injected directly.
  it("CWE-843 what is not bytes, not a token or not a list is refused by code", () => {
    const detached = new Uint8Array([1, 2, 3, 4]);
    structuredClone(detached.buffer, { transfer: [detached.buffer] });
    const codes = [
      () => decompress(detached),
      () => decompress({ length: 4 } as never),
      () => serialiseTokens([null as never]),
      () => serialiseTokens(7 as never),
      () => decodeWithAllocator((s) => new Uint8Array(s), [7 as never], new Uint8Array(), 8),
    ].map(codeOf);
    expect(codes).toEqual([
      "INVALID_PARAMETER",
      "INVALID_PARAMETER",
      "INVALID_TOKEN",
      "INVALID_PARAMETER",
      "INVALID_TOKEN",
    ]);
  });

  it("CWE-20 an offset too wide for the wire is refused, never masked", () => {
    expect(codeOf(() => serialiseTokens([token(65_536, 1, 65)]))).toBe("OFFSET_OUT_OF_RANGE");
  });

  // The campaigns' budgets keep their inputs small, so the far side of a
  // budget, and a list that is long or lies about its length, are injected.
  it("CWE-400 budgets and list lengths out of reach of the mutator are enforced", () => {
    const many = Array.from({ length: 100 }, () => token(0, 0, 65));
    const liar = (length: unknown) =>
      new Proxy([] as never[], {
        get: (list, key) => (key === "length" ? length : Reflect.get(list, key)),
      });
    const codes = [
      () => serialiseTokens(many, 99),
      () => serialiseTokens(liar(2 ** 32)),
      () => serialiseTokens(liar(-1)),
      () => decodeWithAllocator((s) => new Uint8Array(s), [], new Uint8Array(9), 8),
      () => decodedSize([], 0, -1),
      () => decodedSize([], 9, 8),
      () => decodedSize([1.5], 0, 8),
    ].map(codeOf);
    expect(codes).toEqual([
      "TOKEN_LIMIT_EXCEEDED",
      "TOKEN_LIMIT_EXCEEDED",
      "INVALID_PARAMETER",
      "OUTPUT_LIMIT_EXCEEDED",
      "INVALID_PARAMETER",
      "OUTPUT_LIMIT_EXCEEDED",
      "INVALID_TOKEN",
    ]);
    expect(decodeWithAllocator((s) => new Uint8Array(s), many, new Uint8Array(), 100).length).toBe(100);
  });

  it("CWE-787 a token that would overrun its buffer is stopped before the copy", () => {
    const overrun = () => fillOutput(new Uint8Array(1), new Uint8Array(), Uint32Array.of(0x10141));
    expect(codeOf(overrun)).toBe("not an Lz77Error");
  });

  it("CWE-787 an allocator one byte short is a defect, never output", () => {
    let refused: unknown;
    try {
      decodeWithAllocator((size) => new Uint8Array(size - 1), [token(0, 0, 65)], new Uint8Array(), 1);
    } catch (error) {
      refused = error;
    }
    expect(refused instanceof Error && !(refused instanceof Lz77Error)).toBe(true);
  });
});
