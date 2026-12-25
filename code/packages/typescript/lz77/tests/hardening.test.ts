/**
 * Hostile input: KILN22 section 10.3 and CMP00 "Errors" and "Hostile input".
 *
 * Each block names the weakness class (CWE) it gives evidence for.  A test
 * here is evidence, not proof: it shows what happens for the inputs it tries.
 *
 * Two habits run through the file.  A refusal is checked by its code, and a
 * call that returns anything is reported as "returned", so a partial result
 * can never pass for a refusal.  And the work and memory claims are checked by
 * counting, through the seams the source exports for that: a counter and an
 * allocator that the test supplies.
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import * as index from "../src/index.js";
import {
  Lz77Error,
  type Token,
  compress,
  decode,
  decodeWithAllocator,
  decodedSize,
  decompress,
  deserialiseTokens,
  encode,
  encodeCounted,
  fillOutput,
  serialiseTokens,
  serialiseWithAllocator,
  type Scratch,
  token,
} from "../src/lz77.js";

// ---- Helpers ------------------------------------------------------------------

function codeOf(fn: () => unknown): string {
  try {
    fn();
  } catch (error) {
    return error instanceof Lz77Error ? error.code : "not an Lz77Error";
  }
  return "returned";
}

const bytes = (...values: number[]) => new Uint8Array(values);
const none = new Uint8Array();
const enc = (s: string) => new TextEncoder().encode(s);
const BUDGET = 64 * 1024 * 1024;
const MIB4 = 4 * 1024 * 1024;

// A stream written by hand, so that it can say things the serialiser refuses.
function wire(count: number, ...body: number[]): Uint8Array {
  return bytes(count >>> 24, (count >>> 16) & 255, (count >>> 8) & 255, count & 255, ...body);
}

// Values that are not non-negative integers.  The last one would turn into 1 if
// anything asked it for a number.
const NOT_COUNTS: unknown[] = [
  -1,
  1.5,
  Number.NaN,
  Number.POSITIVE_INFINITY,
  Number.NEGATIVE_INFINITY,
  "1",
  "",
  null,
  true,
  {},
  [],
  [1],
  1n,
  { valueOf: () => 1 },
];

const NOT_BYTES: unknown[] = [
  "abc",
  null,
  7,
  {},
  [1, 2, 3],
  new ArrayBuffer(4),
  new Uint16Array(4),
  { length: 4 },
];

// A small deterministic generator, so that a failure can be replayed.
function seeded(seed: number): (limit: number) => number {
  let state = seed;
  return (limit) => {
    state = (state * 48271) % 2147483647;
    return state % limit;
  };
}

function sample(next: (limit: number) => number, length: number, alphabet: number): Uint8Array {
  return Uint8Array.from({ length }, () => next(alphabet));
}

// Working memory that remembers what it was asked for.
function scratching(): { seeds: number[]; words: number[]; scratch: Scratch } {
  const seeds: number[] = [];
  const words: number[] = [];
  return {
    seeds,
    words,
    scratch: {
      copySeed: (seed) => {
        seeds.push(seed.length);
        return new Uint8Array(seed);
      },
      words: (capacity) => {
        words.push(capacity);
        return new Uint32Array(capacity);
      },
    },
  };
}

// The token store's sizes as it doubles from 64 up to `last`.
const doublingTo = (last: number): number[] => {
  const sizes: number[] = [];
  for (let size = 64; size < last; size *= 2) sizes.push(size);
  return [...sizes, last];
};

// A list that hands out literals for as long as anyone asks (up to a stop, so
// that a broken budget fails the test instead of hanging it).
function endlessLiterals(): Token[] {
  const list = [token(0, 0, 65)];
  list[Symbol.iterator] = function* () {
    for (let i = 0; i < 100_000; i++) yield token(0, 0, 65);
    return undefined;
  };
  return list;
}

// An independent decoder for VALID tokens only, to compare the real one with.
function model(tokens: Token[], seed: Uint8Array): Uint8Array {
  const out: number[] = Array.from(seed);
  for (const t of tokens) {
    for (let i = 0; i < t.length; i++) out.push(out[out.length - t.offset]!);
    out.push(t.nextChar);
  }
  return Uint8Array.from(out);
}

// An allocator that remembers each size it was asked for.
function recording(): { sizes: number[]; allocate: (size: number) => Uint8Array } {
  const sizes: number[] = [];
  return {
    sizes,
    allocate: (size) => {
      sizes.push(size);
      return new Uint8Array(size);
    },
  };
}

// ---- The error type (CWE-209) -------------------------------------------------

describe("Lz77Error", () => {
  it("is a typed Error with a code and one fixed message per code", () => {
    const messages: Record<index.Lz77ErrorCode, string> = {
      MALFORMED_HEADER: "lz77: the stream is too short to hold a header",
      TRUNCATED_INPUT: "lz77: the stream ends before the declared tokens",
      OFFSET_OUT_OF_RANGE: "lz77: a token offset is out of range",
      TRAILING_BYTES: "lz77: there are bytes after the last declared token",
      INVALID_TOKEN: "lz77: a token field is not an integer in range",
      INVALID_PARAMETER: "lz77: an argument is not of the right type or range",
      OUTPUT_LIMIT_EXCEEDED: "lz77: the output would exceed its budget",
      TOKEN_LIMIT_EXCEEDED: "lz77: the declared token count exceeds its budget",
      INPUT_LIMIT_EXCEEDED: "lz77: the input exceeds its budget",
    };
    for (const code of Object.keys(messages) as index.Lz77ErrorCode[]) {
      const error = new Lz77Error(code);
      expect(error).toBeInstanceOf(Error);
      expect(error.name).toBe("Lz77Error");
      expect(error.code).toBe(code);
      expect(error.message).toBe(messages[code]);
    }
  });

  it("says the same thing whatever the input held", () => {
    const messageOf = (fn: () => unknown): string => {
      try {
        fn();
      } catch (error) {
        return (error as Error).message;
      }
      return "returned";
    };
    for (const offset of [5001, 61234, 65535]) {
      expect(messageOf(() => decode([token(offset, 77, 88)]))).toBe(
        "lz77: a token offset is out of range",
      );
    }
    for (const count of [5000, 123456]) {
      expect(messageOf(() => decompress(wire(count, 9, 9, 9)))).toBe(
        "lz77: the stream ends before the declared tokens",
      );
    }
  });

  it("is exported by the package index, and the test seams are not", () => {
    expect(index.Lz77Error).toBe(Lz77Error);
    expect(Object.keys(index).sort()).toEqual([
      "Lz77Error",
      "compress",
      "decode",
      "decompress",
      "deserialiseTokens",
      "encode",
      "serialiseTokens",
      "token",
    ]);
  });
});

// ---- Malformed streams (CWE-20) -----------------------------------------------

describe("Framing", () => {
  const streams = () => [
    compress(none),
    compress(enc("A")),
    compress(enc("ABABABAB")),
    compress(enc("hello hello hello, world")),
  ];

  it("truncation at every byte is an error", () => {
    for (const stream of streams()) {
      for (let cut = 0; cut < stream.length; cut++) {
        const expected = cut < 4 ? "MALFORMED_HEADER" : "TRUNCATED_INPUT";
        expect(codeOf(() => decompress(stream.slice(0, cut)))).toBe(expected);
        expect(codeOf(() => deserialiseTokens(stream.slice(0, cut)))).toBe(expected);
      }
    }
  });

  it("any byte after the last declared token is an error", () => {
    for (const stream of streams()) {
      for (const extra of [[0], [255], [0, 0, 0, 65], Array.from(stream)]) {
        const longer = bytes(...stream, ...extra);
        expect(codeOf(() => decompress(longer))).toBe("TRAILING_BYTES");
        expect(codeOf(() => deserialiseTokens(longer))).toBe("TRAILING_BYTES");
      }
    }
  });

  it("reads a stream that is a view into a larger buffer", () => {
    const stream = compress(enc("ABABABAB"));
    const padded = bytes(9, 9, 9, ...stream, 9, 9);
    expect(decompress(padded.subarray(3, 3 + stream.length))).toEqual(enc("ABABABAB"));
  });
});

// ---- Offsets (CWE-125, P15, P16, P21) -----------------------------------------

describe("Offsets", () => {
  const history = new Uint8Array(8192).fill(65);

  it("accepts a copy from 4096 back and refuses one from 4097", () => {
    expect(decode([token(4096, 1, 66)], history).length).toBe(8194);
    expect(codeOf(() => decode([token(4097, 1, 66)], history))).toBe("OFFSET_OUT_OF_RANGE");
    expect(codeOf(() => decompress(wire(1, 16, 1, 1, 0)))).toBe("OFFSET_OUT_OF_RANGE");
  });

  it("accepts a copy from the first byte and refuses one from before it", () => {
    for (const produced of [1, 2, 7]) {
      const seed = history.subarray(0, produced);
      expect(decode([token(produced, 1, 66)], seed).length).toBe(produced + 2);
      expect(codeOf(() => decode([token(produced + 1, 1, 66)], seed))).toBe("OFFSET_OUT_OF_RANGE");
    }
    // The same edge when the history comes from earlier tokens.
    const literal = token(0, 0, 65);
    expect(decode([literal, token(1, 3, 66), token(5, 1, 67)])).toEqual(enc("AAAABAC"));
    expect(codeOf(() => decode([literal, token(1, 3, 66), token(6, 1, 67)]))).toBe(
      "OFFSET_OUT_OF_RANGE",
    );
  });

  it("refuses a copy with offset 0", () => {
    expect(codeOf(() => decode([token(0, 3, 66)], history))).toBe("OFFSET_OUT_OF_RANGE");
  });

  it("refuses a literal with any offset but 0", () => {
    for (const offset of [1, 2, 4096, 4097, 65535]) {
      expect(codeOf(() => decode([token(offset, 0, 66)], history))).toBe("OFFSET_OUT_OF_RANGE");
      expect(codeOf(() => decompress(serialiseTokens([token(offset, 0, 66)])))).toBe(
        "OFFSET_OUT_OF_RANGE",
      );
    }
  });

  it("refuses a bad token at any position, after good ones", () => {
    const good = [token(0, 0, 65), token(0, 0, 66), token(2, 2, 67)];
    for (let at = 0; at <= good.length; at++) {
      const tokens = [...good.slice(0, at), token(4000, 1, 0), ...good.slice(at)];
      expect(codeOf(() => decode(tokens))).toBe("OFFSET_OUT_OF_RANGE");
      expect(codeOf(() => decompress(serialiseTokens(tokens)))).toBe("OFFSET_OUT_OF_RANGE");
    }
  });

  it("decodes seeded valid tokens as an independent model does", () => {
    const next = seeded(0x125);
    for (let round = 0; round < 200; round++) {
      const seed = sample(next, next(5), 256);
      const tokens: Token[] = [];
      let produced = seed.length;
      for (let i = next(12); i > 0; i--) {
        const length = produced === 0 ? 0 : next(20);
        const offset = length === 0 ? 0 : 1 + next(Math.min(produced, 4096));
        tokens.push(token(offset, length, next(256)));
        produced += length + 1;
      }
      expect(decode(tokens, seed)).toEqual(model(tokens, seed));
    }
  });
});

// ---- Number conversion and types (CWE-704, CWE-681, CWE-843, CWE-835) ----------

describe("Token fields", () => {
  const fields = ["offset", "length", "nextChar"] as const;
  const good = { offset: 1, length: 1, nextChar: 66 };

  it("refuses a field that is not a non-negative integer", () => {
    for (const field of fields) {
      for (const value of [...NOT_COUNTS, undefined]) {
        const bad = { ...good, [field]: value } as never;
        expect(codeOf(() => decode([bad], bytes(65)))).toBe("INVALID_TOKEN");
        expect(codeOf(() => serialiseTokens([bad]))).toBe("INVALID_TOKEN");
      }
    }
  });

  it("refuses a length or nextChar wider than a byte, instead of truncating it", () => {
    for (const value of [256, 300, 65536, 2 ** 32]) {
      for (const bad of [token(1, value, 66), token(1, 1, value), token(0, 0, value)]) {
        expect(codeOf(() => decode([bad], bytes(65)))).toBe("INVALID_TOKEN");
        expect(codeOf(() => serialiseTokens([bad]))).toBe("INVALID_TOKEN");
      }
    }
  });

  it("refuses an offset too wide for the wire", () => {
    for (const offset of [65536, 65537, 2 ** 32 + 1]) {
      expect(codeOf(() => serialiseTokens([token(offset, 1, 66)]))).toBe("OFFSET_OUT_OF_RANGE");
      expect(codeOf(() => decode([token(offset, 1, 66)], bytes(65)))).toBe("OFFSET_OUT_OF_RANGE");
    }
  });

  it("frames every offset the wire can hold, whatever the decoder thinks of it", () => {
    for (const offset of [0, 4096, 4097, 65535]) {
      for (const length of [0, 255]) {
        const tokens = [token(offset, length, 255)];
        expect(deserialiseTokens(serialiseTokens(tokens))).toEqual(tokens);
      }
    }
  });

  it("refuses a token that is not an object, and a hole in the list", () => {
    for (const bad of [null, undefined, 1, "abc", true]) {
      expect(codeOf(() => decode([bad as never]))).toBe("INVALID_TOKEN");
      expect(codeOf(() => serialiseTokens([bad as never]))).toBe("INVALID_TOKEN");
    }
    const holed: Token[] = [token(0, 0, 65)];
    holed[2] = token(0, 0, 66);
    expect(codeOf(() => decode(holed))).toBe("INVALID_TOKEN");
    expect(codeOf(() => serialiseTokens(holed))).toBe("INVALID_TOKEN");
  });

  it("reports a bad field before a bad offset, and a bad offset before the budget", () => {
    expect(codeOf(() => decode([token(9999, 256, 0)], none, 0))).toBe("INVALID_TOKEN");
    expect(codeOf(() => decode([token(9999, 1, 0)], none, 0))).toBe("OFFSET_OUT_OF_RANGE");
    // An earlier token over the budget wins over a later bad one.
    expect(codeOf(() => decode([token(0, 0, 1), token(9999, 1, 0)], none, 0))).toBe(
      "OUTPUT_LIMIT_EXCEEDED",
    );
  });
});

describe("Parameters and arguments", () => {
  const data = enc("abcabcabcabc");
  // [windowSize, maxMatch, minMatch, maxInputBytes], one of them wrong.
  const outOfRange: unknown[][] = [
    [0, 255, 3],
    [4097, 255, 3],
    [65536, 255, 3],
    [4096, 256, 3],
    [4096, 65536, 3],
    [4096, 255, 0],
    [4096, 255, 256],
    ...NOT_COUNTS.flatMap((v) => [
      [v, 255, 3],
      [4096, v, 3],
      [4096, 255, v],
      [4096, 255, 3, v],
    ]),
  ];

  it("encode and compress refuse every parameter outside its range", () => {
    for (const [w, max, min, budget] of outOfRange as number[][]) {
      expect(codeOf(() => encode(data, w, max, min, budget))).toBe("INVALID_PARAMETER");
      expect(codeOf(() => compress(data, w, max, min, budget))).toBe("INVALID_PARAMETER");
    }
    // Parameters are judged before the input budget.
    expect(codeOf(() => compress(data, 0, 255, 3, 0))).toBe("INVALID_PARAMETER");
  });

  it("every legal parameter round-trips and is respected", () => {
    const next = seeded(0x704);
    const input = sample(next, 700, 3);
    for (const window of [1, 2, 17, 4096]) {
      for (const max of [0, 1, 3, 255]) {
        for (const min of [1, 2, 3, 255]) {
          const tokens = encode(input, window, max, min);
          const broken = tokens.filter(
            (t) =>
              t.offset > window || t.length > max || (t.length === 0) !== (t.offset === 0) ||
              (t.length > 0 && t.length < min),
          );
          expect(broken).toEqual([]);
          expect(decompress(compress(input, window, max, min))).toEqual(input);
        }
      }
    }
  });

  it("an omitted or undefined argument takes its default", () => {
    const u = undefined;
    expect(compress(data, u, u, u, u)).toEqual(compress(data));
    expect(decompress(compress(data), u, u)).toEqual(data);
    expect(decode(encode(data), u, u)).toEqual(data);
  });

  it("refuses data that is not bytes", () => {
    for (const bad of [...NOT_BYTES, undefined] as never[]) {
      expect(codeOf(() => encode(bad))).toBe("INVALID_PARAMETER");
      expect(codeOf(() => compress(bad))).toBe("INVALID_PARAMETER");
      expect(codeOf(() => decompress(bad))).toBe("INVALID_PARAMETER");
      expect(codeOf(() => deserialiseTokens(bad))).toBe("INVALID_PARAMETER");
    }
    for (const bad of NOT_BYTES as never[]) {
      expect(codeOf(() => decode([], bad))).toBe("INVALID_PARAMETER");
    }
  });

  it("refuses a token list that is not a list", () => {
    for (const bad of ["abc", null, 7, {}, new Set(), { length: 0 }] as never[]) {
      expect(codeOf(() => decode(bad))).toBe("INVALID_PARAMETER");
      expect(codeOf(() => serialiseTokens(bad))).toBe("INVALID_PARAMETER");
    }
    expect(codeOf(() => serialiseTokens(undefined as never))).toBe("INVALID_PARAMETER");
  });

  it("refuses a decoding budget that is not a count, before reading the input", () => {
    for (const bad of NOT_COUNTS as never[]) {
      expect(codeOf(() => decode([], none, bad))).toBe("INVALID_PARAMETER");
      // The streams and tokens here are broken too; the budget is reported.
      expect(codeOf(() => decompress(bytes(1), bad))).toBe("INVALID_PARAMETER");
      expect(codeOf(() => decompress(bytes(1), 1, bad))).toBe("INVALID_PARAMETER");
      expect(codeOf(() => deserialiseTokens(bytes(1), bad))).toBe("INVALID_PARAMETER");
      expect(codeOf(() => decode([null as never], none, bad))).toBe("INVALID_PARAMETER");
    }
  });
});

// ---- Budgets (CWE-400, CWE-409) -----------------------------------------------

describe("Budgets", () => {
  it("the input budget is exact, and by default 4 MiB", () => {
    expect(encode(enc("AB"), 4096, 255, 3, 2).length).toBe(2);
    expect(codeOf(() => encode(enc("AB"), 4096, 255, 3, 1))).toBe("INPUT_LIMIT_EXCEEDED");
    expect(codeOf(() => compress(enc("AB"), 4096, 255, 3, 1))).toBe("INPUT_LIMIT_EXCEEDED");
    // A window of 1 keeps encoding 4 MiB of zeros quick.
    expect(encode(new Uint8Array(MIB4), 1).length).toBeLessThan(MIB4 / 200);
    const over = new Uint8Array(MIB4 + 1);
    expect(codeOf(() => encode(over, 1))).toBe("INPUT_LIMIT_EXCEEDED");
    expect(codeOf(() => compress(over, 1))).toBe("INPUT_LIMIT_EXCEEDED");
  });

  it("the output budget is exact and covers the seed", () => {
    const stream = compress(enc("AAAAAAA"));
    expect(decompress(stream, 7).length).toBe(7);
    expect(codeOf(() => decompress(stream, 6))).toBe("OUTPUT_LIMIT_EXCEEDED");
    expect(decode([token(0, 0, 66)], bytes(65), 2)).toEqual(enc("AB"));
    expect(codeOf(() => decode([token(0, 0, 66)], bytes(65), 1))).toBe("OUTPUT_LIMIT_EXCEEDED");
    expect(codeOf(() => decode([], bytes(65, 66), 1))).toBe("OUTPUT_LIMIT_EXCEEDED");
    expect(decode([], none, 0)).toEqual(none);
  });

  it("the default output budget is 64 MiB", () => {
    const seed = new Uint8Array(BUDGET);
    expect(codeOf(() => decode([token(0, 0, 66)], seed))).toBe("OUTPUT_LIMIT_EXCEEDED");
    expect(decode([token(0, 0, 66)], seed.subarray(1)).length).toBe(BUDGET);
  });

  it("the token budget is judged on the declared count", () => {
    const stream = compress(enc("ABABABAB"));
    expect(deserialiseTokens(stream, 3).length).toBe(3);
    expect(decompress(stream, BUDGET, 3)).toEqual(enc("ABABABAB"));
    expect(codeOf(() => deserialiseTokens(stream, 2))).toBe("TOKEN_LIMIT_EXCEEDED");
    expect(codeOf(() => decompress(stream, BUDGET, 2))).toBe("TOKEN_LIMIT_EXCEEDED");
    // The default: 4,194,304 declared is a short stream, one more is too many.
    expect(codeOf(() => decompress(wire(MIB4)))).toBe("TRUNCATED_INPUT");
    expect(codeOf(() => decompress(wire(MIB4 + 1)))).toBe("TOKEN_LIMIT_EXCEEDED");
  });

  it("refused input never reaches the allocator", () => {
    const literal = token(0, 0, 65);
    const copy = token(1, 255, 65);
    const refused: [Token[], Uint8Array, number][] = [
      [[literal, copy, copy], none, 512],
      [[literal, token(4097, 1, 0)], none, BUDGET],
      [[literal, token(0, 3, 0)], none, BUDGET],
      [[literal, token(1, 0, 0)], none, BUDGET],
      [[literal, token(1, 256, 0)], none, BUDGET],
      [[literal], bytes(1, 2), 1],
      [[literal], none, -1],
    ];
    const spy = recording();
    const own = scratching();
    for (const [tokens, seed, budget] of refused) {
      const call = () =>
        decodeWithAllocator(spy.allocate, tokens, seed, budget, undefined, own.scratch);
      expect(codeOf(call)).not.toBe("returned");
    }
    expect(spy.sizes).toEqual([]);
    // Working memory is another matter: a seed that fits is copied before its
    // tokens are read.  The two whose seed or budget fails are not: five copies.
    expect(own.seeds).toEqual([0, 0, 0, 0, 0]);
  });

  it("accepted input is allocated once, at exactly its size", () => {
    const spy = recording();
    const out = decodeWithAllocator(spy.allocate, [token(1, 255, 66)], bytes(65), BUDGET);
    expect(spy.sizes).toEqual([257]);
    expect(out.length).toBe(257);
  });

  it("the output never passes its budget", () => {
    const next = seeded(0x409);
    for (let round = 0; round < 300; round++) {
      const tokens = [token(0, 0, 65), ...Array.from({ length: next(6) }, () => token(1, 1 + next(255), 0))];
      const budget = next(700);
      const size = tokens.reduce((sum, t) => sum + t.length + 1, 0);
      if (size <= budget) {
        expect(decode(tokens, none, budget).length).toBe(size);
      } else {
        expect(codeOf(() => decode(tokens, none, budget))).toBe("OUTPUT_LIMIT_EXCEEDED");
      }
    }
  });
});

// ---- Working memory (CWE-400) ---------------------------------------------------

describe("Working memory", () => {
  const run = (tokens: Token[], seed: Uint8Array, budget: number) => {
    const own = scratching();
    const code = codeOf(() =>
      decodeWithAllocator((n) => new Uint8Array(n), tokens, seed, budget, undefined, own.scratch),
    );
    return { code, seeds: own.seeds, words: own.words };
  };

  it("the token store doubles from 64, and only when a token needs room", () => {
    for (const count of [64, 128, 1024, 4096]) {
      const tokens = Array.from({ length: count }, () => token(0, 0, 65));
      expect(run(tokens, none, BUDGET)).toEqual({
        code: "returned",
        seeds: [0],
        words: doublingTo(count),
      });
      // One more token, one more doubling.
      expect(run([...tokens, token(0, 0, 65)], none, BUDGET).words).toEqual(doublingTo(count * 2));
    }
    expect(run([], none, BUDGET).words).toEqual([]);
    expect(run([token(0, 3, 65)], none, BUDGET).words).toEqual([]);
  });

  it("the token store never outgrows the room left in the budget", () => {
    // Every literal is one byte, so budget - seed tokens fit, and no more.
    for (const [budget, seed] of [[10, 0], [64, 0], [1000, 0], [1024, 0], [1027, 3], [65536, 0]]) {
      const bound = budget! - seed!;
      const made = run(endlessLiterals(), new Uint8Array(seed!), budget!);
      expect(made.code).toBe("OUTPUT_LIMIT_EXCEEDED");
      expect(made.seeds).toEqual([seed!]);
      expect(made.words).toEqual(doublingTo(bound));
    }
    for (const [budget, seed] of [[0, 0], [5, 5]]) {
      const made = run(endlessLiterals(), new Uint8Array(seed!), budget!);
      expect(made).toEqual({ code: "OUTPUT_LIMIT_EXCEEDED", seeds: [seed!], words: [] });
    }
  });

  it("a huge budget costs nothing until the output needs it", () => {
    // Anything sized from the budget itself could not be allocated.
    for (const budget of [2 ** 40, Number.MAX_SAFE_INTEGER]) {
      expect(decode([token(0, 0, 65)], bytes(66), budget)).toEqual(enc("BA"));
      expect(decompress(compress(enc("ABABABAB")), budget)).toEqual(enc("ABABABAB"));
    }
  });
});

// ---- Counted work (CWE-400, CWE-407) -------------------------------------------

describe("Work", () => {
  it("decoding does one step per token and one per copied byte", () => {
    const tokens = encode(enc("abracadabra ".repeat(200)));
    const copied = tokens.reduce((sum, t) => sum + t.length, 0);
    let steps = 0;
    const out = decodeWithAllocator((n) => new Uint8Array(n), tokens, none, BUDGET, () => {
      steps++;
    });
    expect(steps).toBe(tokens.length + copied);
    expect(steps).toBeLessThanOrEqual(tokens.length + out.length);
  });

  it("encoding compares at most windowSize x n x minMatch bytes", () => {
    const next = seeded(0x400);
    const inputs = [
      new Uint8Array(600),
      sample(next, 600, 2),
      sample(next, 600, 256),
      enc("ab".repeat(300)),
    ];
    for (const input of inputs) {
      for (const [window, max, min] of [[1, 255, 1], [8, 255, 3], [64, 8, 8], [4096, 255, 3]]) {
        let comparisons = 0;
        encodeCounted(input, window!, max!, min!, MIB4, () => {
          comparisons++;
        });
        expect(comparisons).toBeGreaterThan(0);
        expect(comparisons).toBeLessThanOrEqual(window! * input.length * min!);
      }
    }
  });

  it("searches nothing when no match could be long enough", () => {
    const input = new Uint8Array(512);
    let comparisons = 0;
    const count = () => {
      comparisons++;
    };
    for (const [max, min] of [[254, 255], [0, 1], [2, 3]]) {
      const tokens = encodeCounted(input, 4096, max!, min!, MIB4, count);
      expect(tokens.length).toBe(input.length);
    }
    expect(comparisons).toBe(0);
    encodeCounted(input.subarray(0, 16), 4096, 3, 3, MIB4, count);
    expect(comparisons).toBeGreaterThan(0);
  });

  it("refused input costs no work", () => {
    let work = 0;
    const count = () => {
      work++;
    };
    expect(codeOf(() => encodeCounted(enc("abcd"), 4096, 255, 3, 3, count))).toBe(
      "INPUT_LIMIT_EXCEEDED",
    );
    const bad = [token(0, 0, 65), token(9, 9, 9)];
    expect(codeOf(() => decodeWithAllocator((n) => new Uint8Array(n), bad, none, BUDGET, count))).toBe(
      "OFFSET_OUT_OF_RANGE",
    );
    expect(work).toBe(0);
  });
});

// ---- Size arithmetic (CWE-190) --------------------------------------------------

describe("decodedSize", () => {
  it("is the seed plus length + 1 for each token", () => {
    expect(decodedSize([], 0, 0)).toBe(0);
    expect(decodedSize([0, 5, 255], 10, 1000)).toBe(273);
    // A seed alone can be over the budget.
    expect(codeOf(() => decodedSize([], 5, 4))).toBe("OUTPUT_LIMIT_EXCEEDED");
  });

  it("stays exact past 2^31 and 2^32", () => {
    // No real stream is this large; the lengths are synthetic.
    expect(decodedSize([2 ** 31], 0, 2 ** 40)).toBe(2 ** 31 + 1);
    expect(decodedSize([2 ** 31, 2 ** 31], 7, 2 ** 40)).toBe(2 ** 32 + 9);
    expect(codeOf(() => decodedSize([2 ** 31], 0, BUDGET))).toBe("OUTPUT_LIMIT_EXCEEDED");
    expect(codeOf(() => decodedSize([2 ** 31, 2 ** 31], 0, 2 ** 32))).toBe("OUTPUT_LIMIT_EXCEEDED");
    expect(codeOf(() => decodedSize([2 ** 32], 0, BUDGET))).toBe("OUTPUT_LIMIT_EXCEEDED");
  });

  it("stops pulling lengths once the budget is passed", () => {
    let pulled = 0;
    function* endless(): Generator<number> {
      while (pulled < 1000) {
        pulled++;
        yield 255;
      }
    }
    expect(codeOf(() => decodedSize(endless(), 0, 1000))).toBe("OUTPUT_LIMIT_EXCEEDED");
    expect(pulled).toBe(4);
  });

  it("refuses arguments that are not counts", () => {
    for (const bad of NOT_COUNTS as never[]) {
      expect(codeOf(() => decodedSize([], bad, 1))).toBe("INVALID_PARAMETER");
      expect(codeOf(() => decodedSize([], 0, bad))).toBe("INVALID_PARAMETER");
      expect(codeOf(() => decodedSize([bad], 0, 1))).toBe("INVALID_TOKEN");
    }
  });
});

// ---- The output buffer (CWE-787) ------------------------------------------------

describe("Output buffer", () => {
  const internal = "lz77 internal error: the output was not filled exactly";

  it("a buffer of the wrong size is a defect, not a shorter answer", () => {
    for (const slip of [-1, 1]) {
      const wrong = (n: number) => new Uint8Array(n + slip);
      let steps = 0;
      const count = () => {
        steps++;
      };
      const tokens = [token(0, 0, 65), token(1, 3, 66)];
      expect(() => decodeWithAllocator(wrong, tokens, none, BUDGET, count)).toThrow(internal);
      expect(steps).toBe(0); // caught before a byte is written
    }
  });

  it("the last write must land exactly at the end", () => {
    // Packed tokens are offset * 65536 + length * 256 + nextChar.
    const literal = Uint32Array.of(65);
    expect(() => fillOutput(new Uint8Array(3), none, literal)).toThrow(internal);
    const output = new Uint8Array(1);
    fillOutput(output, none, literal);
    expect(output).toEqual(bytes(65));
  });

  it("a copy that would run past the end is a defect, refused before it starts", () => {
    let steps = 0;
    const count = () => {
      steps++;
    };
    const long = Uint32Array.of(65536 + 255 * 256);
    const overrun = () => fillOutput(new Uint8Array(3), bytes(65), long, count);
    expect(overrun).toThrow("lz77 internal error: a token would overrun the output");
    // Not OUTPUT_LIMIT_EXCEEDED: a caller handling bad input must not catch it.
    expect(codeOf(overrun)).toBe("not an Lz77Error");
    expect(steps).toBe(0);
  });
});

// ---- Objects that change between reads (CWE-367, CWE-20) ------------------------

// A token whose getters give the next value of a script on each read, and then
// repeat the last one.
function shifting(offset: number[], length: number[], nextChar: number[]): Token {
  const script = (values: number[]) => {
    let read = 0;
    return () => values[Math.min(read++, values.length - 1)]!;
  };
  const o = script(offset);
  const l = script(length);
  const c = script(nextChar);
  return {
    get offset() {
      return o();
    },
    get length() {
      return l();
    },
    get nextChar() {
      return c();
    },
  };
}

describe("Objects that change between reads", () => {
  it("a length that grows after its check is never read again", () => {
    for (const later of [3, 3_000_000_000, Number.POSITIVE_INFINITY]) {
      const tokens = [shifting([0], [0, later], [65])];
      expect(decode(tokens, none, 1)).toEqual(bytes(65));
    }
  });

  it("an offset or nextChar that changes after its check is never read again", () => {
    const moved = [token(0, 0, 65), shifting([1, 999_999], [3], [66])];
    expect(decode(moved)).toEqual(enc("AAAAB"));
    expect(decode([shifting([0], [0], [65, 300])])).toEqual(bytes(65));
  });

  it("the token list is iterated once", () => {
    const list = [token(0, 0, 65)];
    let iterations = 0;
    list[Symbol.iterator] = function* () {
      iterations++;
      yield iterations === 1 ? token(0, 0, 65) : token(9, 3, 66);
      return undefined;
    };
    expect(decode(list)).toEqual(bytes(65));
    expect(iterations).toBe(1);
  });

  it("serialising counts the list once", () => {
    const list = [token(0, 0, 1), token(0, 0, 2)];
    list[0] = {
      get offset() {
        list.length = 1;
        return 0;
      },
      length: 0,
      nextChar: 1,
    };
    // The second token is gone: refused, not a header that claims two.
    expect(codeOf(() => serialiseTokens(list))).toBe("INVALID_TOKEN");

    const growing = [token(0, 0, 1)];
    growing[0] = {
      get offset() {
        growing.push(token(0, 0, 9));
        return 0;
      },
      length: 0,
      nextChar: 1,
    };
    expect(serialiseTokens(growing)).toEqual(wire(1, 0, 0, 0, 1));
  });

  it("serialising reads each field once", () => {
    const one = [shifting([0, 70000], [0, 999], [7, 300])];
    expect(serialiseTokens(one)).toEqual(wire(1, 0, 0, 0, 7));
  });

  it("the token count is checked before serialise allocates", () => {
    expect(codeOf(() => serialiseTokens(new Array(2 ** 32 - 1)))).toBe("TOKEN_LIMIT_EXCEEDED");
    expect(codeOf(() => serialiseTokens(new Array(MIB4 + 1)))).toBe("TOKEN_LIMIT_EXCEEDED");
    const two = [token(0, 0, 1), token(0, 0, 2)];
    expect(serialiseTokens(two, 2).length).toBe(12);
    expect(codeOf(() => serialiseTokens(two, 1))).toBe("TOKEN_LIMIT_EXCEEDED");
    for (const bad of NOT_COUNTS as never[]) {
      expect(codeOf(() => serialiseTokens(two, bad))).toBe("INVALID_PARAMETER");
    }
  });

  it("compress is not stopped by the token default when the input budget allows more", () => {
    // One literal per byte, one byte more than the default token budget.
    const data = new Uint8Array(MIB4 + 1);
    expect(compress(data, 1, 0, 3, MIB4 + 1).length).toBe(4 + 4 * data.length);
  });

  it("a list length that is not a count is refused before it is used", () => {
    // Only a Proxy can do this: a real array's length is always a count.
    const claiming = (length: unknown): Token[] =>
      new Proxy([token(0, 0, 1)], {
        get: (list, key) => (key === "length" ? length : Reflect.get(list, key)),
      });
    expect(serialiseTokens(claiming(1))).toEqual(wire(1, 0, 0, 0, 1));
    for (const bad of [...NOT_COUNTS, undefined]) {
      // Budget 0: the answer must not come from comparing with the budget.
      for (const budget of [0, MIB4]) {
        expect(codeOf(() => serialiseTokens(claiming(bad), budget))).toBe("INVALID_PARAMETER");
      }
    }
    // A length that would answer 1 to the budget check and more to the
    // allocation is never asked for a number at all.
    let asked = 0;
    const changing = { valueOf: () => (asked++ === 0 ? 1 : 1000) };
    expect(codeOf(() => serialiseTokens(claiming(changing)))).toBe("INVALID_PARAMETER");
    expect(asked).toBe(0);
  });

  it("a list too long for the 32-bit count is refused, whatever the budget", () => {
    const claiming = (length: number): Token[] =>
      new Proxy([token(0, 0, 1)], {
        get: (list, key) => (key === "length" ? length : Reflect.get(list, key)),
      });
    const sizes: number[] = [];
    const stop = new Error("enough");
    const allocate = (size: number): Uint8Array => {
      sizes.push(size);
      throw stop; // 16 GiB is not something to hand out in a test
    };
    for (const length of [2 ** 32, 2 ** 32 + 1, Number.MAX_SAFE_INTEGER]) {
      const call = () => serialiseWithAllocator(allocate, claiming(length), 2 ** 53);
      expect(codeOf(call)).toBe("TOKEN_LIMIT_EXCEEDED");
      expect(codeOf(() => serialiseTokens(claiming(length), 2 ** 53))).toBe("TOKEN_LIMIT_EXCEEDED");
    }
    expect(sizes).toEqual([]);
    // The longest list the field can count gets as far as asking for room.
    expect(() => serialiseWithAllocator(allocate, claiming(2 ** 32 - 1), 2 ** 53)).toThrow(stop);
    expect(sizes).toEqual([4 + 4 * (2 ** 32 - 1)]);
    // A budget above 2^32 is a legal budget.
    expect(serialiseTokens([token(0, 0, 1)], 2 ** 53)).toEqual(wire(1, 0, 0, 0, 1));
  });

  it("objects that only look like bytes are refused", () => {
    const impostors = [
      Object.create(Uint8Array.prototype),
      new Proxy(new Uint8Array(4), {}),
      new Uint8ClampedArray(4),
    ] as Uint8Array[];
    const detached = new Uint8Array([1, 2]);
    structuredClone(detached.buffer, { transfer: [detached.buffer as ArrayBuffer] });
    for (const bad of [...impostors, detached]) {
      expect(codeOf(() => encode(bad))).toBe("INVALID_PARAMETER");
      expect(codeOf(() => compress(bad))).toBe("INVALID_PARAMETER");
      expect(codeOf(() => decompress(bad))).toBe("INVALID_PARAMETER");
      expect(codeOf(() => deserialiseTokens(bad))).toBe("INVALID_PARAMETER");
      expect(codeOf(() => decode([], bad))).toBe("INVALID_PARAMETER");
    }
  });

  it("a subclass that lies about its length is read by its real length", () => {
    class Lying extends Uint8Array {
      override get length(): number {
        return 1;
      }
    }
    expect(codeOf(() => encode(new Lying([1, 2, 3]), 4096, 255, 3, 1))).toBe(
      "INPUT_LIMIT_EXCEEDED",
    );
    expect(encode(new Lying([1, 2, 3])).length).toBe(3);
    expect(codeOf(() => decode([], new Lying([1, 2, 3]), 1))).toBe("OUTPUT_LIMIT_EXCEEDED");
  });
});

// ---- Buffers that move (CWE-367, CWE-672) ---------------------------------------

// The tests compile against ES2022, which does not know resizable buffers.
type Resizable = ArrayBuffer & { resize(length: number): void };
const ResizableBuffer = ArrayBuffer as unknown as new (
  length: number,
  options: { maxByteLength: number },
) => Resizable;

function resizable(...values: number[]): Resizable {
  const buffer = new ResizableBuffer(values.length, { maxByteLength: 64 });
  new Uint8Array(buffer).set(values);
  return buffer;
}

const detach = (view: Uint8Array): void => {
  structuredClone(view.buffer, { transfer: [view.buffer as ArrayBuffer] });
};

// Every call that takes bytes, given `bad` as those bytes.
function codesFor(bad: Uint8Array): string[] {
  return [
    codeOf(() => encode(bad)),
    codeOf(() => compress(bad)),
    codeOf(() => decompress(bad)),
    codeOf(() => deserialiseTokens(bad)),
    codeOf(() => decode([], bad)),
    codeOf(() => decode([token(0, 0, 66)], bad)),
  ];
}
const allRefused = Array<string>(6).fill("INVALID_PARAMETER");

describe("Buffers that move", () => {
  it("a view left out of bounds by a shrink is refused, not read as empty", () => {
    // A fixed-length view cut off part way, one cut off entirely, and a
    // length-tracking view whose start is now past the end.
    for (const [offset, length, newSize] of [[0, 8, 4], [4, 4, 0], [4, undefined, 2]]) {
      const buffer = resizable(0, 0, 0, 0, 0, 0, 0, 0);
      const view = new Uint8Array(buffer, offset!, length);
      buffer.resize(newSize!);
      expect(codesFor(view)).toEqual(allRefused);
    }
  });

  it("an empty view that is still in bounds is empty, and growing it back works", () => {
    const buffer = resizable(9, 9, 65, 66);
    const tracking = new Uint8Array(buffer, 2);
    const fixed = new Uint8Array(buffer, 2, 2);
    buffer.resize(2); // the tracking view now ends exactly where it starts
    expect(compress(tracking)).toEqual(wire(0));
    expect(decode([], tracking)).toEqual(none);
    expect(codeOf(() => decompress(tracking))).toBe("MALFORMED_HEADER");
    buffer.resize(4);
    expect(compress(fixed)).toEqual(compress(bytes(0, 0)));
    // A whole resizable buffer shrunk to nothing is in bounds too.
    const whole = new Uint8Array(buffer);
    buffer.resize(0);
    expect(compress(whole)).toEqual(wire(0));
  });

  // What a hostile getter can do to a seed while its token is being read.
  const attacks: [string, (seed: Uint8Array) => void][] = [
    ["detaches", detach],
    ["shrinks", (seed) => (seed.buffer as Resizable).resize(0)],
    ["overwrites", (seed) => void seed.fill(0)],
  ];

  it("a seed detached, shrunk or overwritten by a token getter is already copied", () => {
    for (const [, attack] of attacks) {
      const seed = new Uint8Array(resizable(65, 66));
      const hostile: Token = {
        get offset() {
          attack(seed);
          return 2;
        },
        length: 3,
        nextChar: 67,
      };
      expect(decode([hostile], seed)).toEqual(enc("ABABAC"));
    }
  });

  it("a getter that takes the seed away cannot turn a refusal into another error", () => {
    for (const [, attack] of attacks) {
      const seed = new Uint8Array(resizable(65));
      const hostile: Token = {
        get offset() {
          attack(seed);
          return 2; // one byte of history, so this is too far back
        },
        length: 1,
        nextChar: 67,
      };
      expect(codeOf(() => decode([hostile], seed))).toBe("OFFSET_OUT_OF_RANGE");
    }
  });

  it("globals replaced by a token getter do not change what is decoded", () => {
    const shared = Object.getPrototypeOf(Uint8Array.prototype) as object;
    // [object, property, what to put there]
    const swaps: [object, PropertyKey, PropertyDescriptor][] = [
      [shared, Symbol.iterator, { value: function* () { yield 4096 * 65536 + 255 * 256; } }],
      [shared, "subarray", { value: () => new Uint32Array(0) }],
      [shared, "set", { value: () => {} }],
      [shared, "length", { get: () => 0 }],
      [Math, "floor", { value: () => 4096 }],
      [Math, "min", { value: () => 1 }],
      [Number, "isInteger", { value: () => false }],
      [Function.prototype, "call", { value: () => 0 }],
      [globalThis, "Uint32Array", { value: class { length = 0; } }],
      [globalThis, "Uint8Array", { value: class { length = 0; } }],
    ];
    const seed = bytes(65, 66);
    for (const [target, key, replacement] of swaps) {
      const before = Object.getOwnPropertyDescriptor(target, key)!;
      const hostile: Token = {
        get offset() {
          Object.defineProperty(target, key, { configurable: true, ...replacement });
          return 2;
        },
        length: 3,
        nextChar: 67,
      };
      // Enough tokens after it that the store has to grow.
      const tokens = [hostile, ...Array.from({ length: 100 }, () => token(0, 0, 68))];
      let out: Uint8Array | string;
      try {
        out = decode(tokens, seed);
      } catch (error) {
        out = String(error);
      } finally {
        Object.defineProperty(target, key, before);
      }
      expect([String(key), out]).toEqual([
        String(key),
        enc("ABABAC" + "D".repeat(100)),
      ]);
    }
  });

  it("a seed over the budget is refused before any token is read", () => {
    let reads = 0;
    const watched: Token = {
      get offset() {
        reads++;
        return 0;
      },
      length: 0,
      nextChar: 1,
    };
    const spy = recording();
    expect(codeOf(() => decodeWithAllocator(spy.allocate, [watched], bytes(1, 2), 1))).toBe(
      "OUTPUT_LIMIT_EXCEEDED",
    );
    expect(reads).toBe(0);
    expect(spy.sizes).toEqual([]);
  });

  it("the private copy of the tokens keeps them all as it grows", () => {
    // It starts with room for 64 and doubles.
    for (const count of [63, 64, 65, 128, 129, 5000]) {
      const values = Array.from({ length: count }, (_, i) => i % 251);
      expect(decode(values.map((v) => token(0, 0, v)))).toEqual(Uint8Array.from(values));
    }
  });
});

// ---- What a token is (CWE-502) ---------------------------------------------------

describe("Token shape", () => {
  it("tokens built from input have exactly the three fields", () => {
    const data = enc("abcabcabc!");
    const produced = [...encode(data), ...deserialiseTokens(compress(data)), token(0, 0, 1)];
    for (const t of produced) {
      expect(Object.keys(t).sort()).toEqual(["length", "nextChar", "offset"]);
      expect(Object.getPrototypeOf(t)).toBe(Object.prototype);
    }
  });
});
