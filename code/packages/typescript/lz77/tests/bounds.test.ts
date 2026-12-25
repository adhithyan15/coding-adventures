/**
 * Bounds: counted work and counted allocations (KILN22 sections 3.5 and 10.5).
 *
 * "The work is bounded" is turned into a number. lz77 exports seams for this:
 * a counter that is called once per unit of work, an allocator, and a supplier
 * of the decoder's working memory. The tests give it fakes that count, and
 * fakes that fail, and hold the counts to the bound.
 *
 * The counter is blind to work that does not call it, and every input here is
 * small. These are tested bounds, not proved ones (KILN22 section 10.1, E5).
 *
 * Each test names the weakness class (CWE) it emulates.
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  Lz77Error,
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
  token,
  type Scratch,
  type Token,
} from "../src/lz77.js";

const none = new Uint8Array();
const MIB4 = 4 * 1024 * 1024;
const MIB64 = 64 * 1024 * 1024;
const BIG = Number.MAX_SAFE_INTEGER;

function codeOf(call: () => unknown): string {
  try {
    call();
  } catch (error) {
    return error instanceof Lz77Error ? error.code : "not an Lz77Error";
  }
  return "returned";
}

/** A view whose buffer has been transferred away: it reads as empty. */
function detached(): Uint8Array {
  const view = new Uint8Array([1, 2, 3, 4]);
  structuredClone(view.buffer, { transfer: [view.buffer] });
  return view;
}

/** Inputs chosen to make the search, or the copy loop, do its worst. */
function adversarial(size: number): Uint8Array[] {
  return [
    new Uint8Array(size).fill(65), // every start matches to the end
    Uint8Array.from({ length: size }, (_, i) => i & 1), // period two
    Uint8Array.from({ length: size }, (_, i) => (i % 17 === 16 ? 1 : 0)), // long near-matches
    Uint8Array.from({ length: size }, (_, i) => i & 255), // no short repeats
  ];
}

/** Decoder memory that records what it was asked for. */
function countingScratch() {
  const words: number[] = [];
  const seeds: number[] = [];
  const scratch: Scratch = {
    copySeed: (seed) => {
      seeds.push(seed.length);
      return new Uint8Array(seed);
    },
    words: (capacity) => {
      words.push(capacity);
      return new Uint32Array(capacity);
    },
  };
  return { words, seeds, scratch };
}

function countingAllocator() {
  const sizes: number[] = [];
  return {
    sizes,
    allocate: (size: number) => {
      sizes.push(size);
      return new Uint8Array(size);
    },
  };
}

/** `count` copies of 255 bytes each after one literal: the worst expansion. */
const bomb = (count: number): Token[] => [
  token(0, 0, 65),
  ...Array.from({ length: count }, () => token(1, 255, 65)),
];

describe("bounds on work", () => {
  it("CWE-400 decoding does at most one step per token and one per copied byte", () => {
    for (const count of [0, 1, 16, 256]) {
      const ts = bomb(count);
      let steps = 0;
      const out = decodeWithAllocator((size) => new Uint8Array(size), ts, none, MIB64, () => steps++);
      expect(steps <= ts.length + out.length).toBeTruthy();
      expect(out.length).toBe(1 + 256 * count);
    }
  });

  it("CWE-407 encoding compares at most window x length x minMatch bytes, on adversarial input", () => {
    for (const d of adversarial(600)) {
      for (const [w, m, n] of [[1, 255, 3], [64, 255, 3], [4096, 255, 3], [4096, 4, 4], [64, 255, 16]] as const) {
        let comparisons = 0;
        encodeCounted(d, w, m, n, MIB4, () => comparisons++);
        expect(comparisons <= w * d.length * n).toBeTruthy();
      }
    }
  });

  it("CWE-835 a longest match shorter than minMatch searches nothing at all", () => {
    let comparisons = 0;
    const ts = encodeCounted(new Uint8Array(512).fill(65), 4096, 2, 3, MIB4, () => comparisons++);
    expect(comparisons).toBe(0);
    expect(ts.length).toBe(512);
  });

  it("CWE-400 input over its budget is refused before a single comparison", () => {
    let comparisons = 0;
    const d = new Uint8Array(101);
    expect(codeOf(() => encodeCounted(d, 4096, 255, 3, 100, () => comparisons++))).toBe(
      "INPUT_LIMIT_EXCEEDED",
    );
    expect(comparisons).toBe(0);
    expect(codeOf(() => compress(d, 4096, 255, 3, 100))).toBe("INPUT_LIMIT_EXCEEDED");
    expect(codeOf(() => encode(d, 4096, 255, 3, 100))).toBe("INPUT_LIMIT_EXCEEDED");
  });

  it("CWE-674 a long stream decodes without the stack growing with it", () => {
    const ts = Array.from({ length: 200_000 }, () => token(0, 0, 65));
    expect(decode(ts).length).toBe(200_000);
    expect(decompress(serialiseTokens(ts)).length).toBe(200_000);
  });
});

describe("bounds on allocation", () => {
  it("CWE-409 a bomb is refused before any output buffer exists", () => {
    for (const max of [0, 1, 255, 4096]) {
      const fake = countingAllocator();
      expect(codeOf(() => decodeWithAllocator(fake.allocate, bomb(1000), none, max))).toBe(
        "OUTPUT_LIMIT_EXCEEDED",
      );
      expect(fake.sizes).toEqual([]);
    }
    expect(codeOf(() => decompress(serialiseTokens(bomb(1000)), 4096))).toBe("OUTPUT_LIMIT_EXCEEDED");
  });

  it("CWE-409 an accepted stream allocates its output once, at exactly its size", () => {
    const fake = countingAllocator();
    const out = decodeWithAllocator(fake.allocate, bomb(3), none, MIB64);
    expect(fake.sizes).toEqual([out.length]);
  });

  it("CWE-409 the token store never grows past what the output budget allows", () => {
    const fake = countingScratch();
    const ts = Array.from({ length: 1000 }, () => token(0, 0, 65));
    decodeWithAllocator((size) => new Uint8Array(size), ts, none, 1000, () => {}, fake.scratch);
    expect(fake.words.every((capacity) => capacity <= 1000)).toBeTruthy();
  });

  it("CWE-400 a seed over the budget is never copied", () => {
    const fake = countingScratch();
    expect(
      codeOf(() => decodeWithAllocator((s) => new Uint8Array(s), [], new Uint8Array(9), 8, () => {}, fake.scratch)),
    ).toBe("OUTPUT_LIMIT_EXCEEDED");
    expect(fake.seeds).toEqual([]);
    expect(fake.words).toEqual([]);
  });

  it("CWE-400 a declared count over the token budget is refused from the header alone", () => {
    const header = Uint8Array.of(255, 255, 255, 255);
    expect(codeOf(() => deserialiseTokens(header))).toBe("TOKEN_LIMIT_EXCEEDED");
    expect(codeOf(() => deserialiseTokens(Uint8Array.of(0, 0, 0, 2), 1))).toBe("TOKEN_LIMIT_EXCEEDED");
  });

  it("CWE-400 a list over the token budget is refused before a buffer is asked for", () => {
    const fake = countingAllocator();
    expect(codeOf(() => serialiseWithAllocator(fake.allocate, bomb(9), 9))).toBe("TOKEN_LIMIT_EXCEEDED");
    expect(fake.sizes).toEqual([]);
  });

  it("CWE-704 a list length that lies is refused before a buffer is asked for", () => {
    const fake = countingAllocator();
    const liar = (length: number) =>
      new Proxy([] as Token[], {
        get: (list, key) => (key === "length" ? length : Reflect.get(list, key)),
      });
    expect(codeOf(() => serialiseWithAllocator(fake.allocate, liar(-1), MIB4))).toBe("INVALID_PARAMETER");
    expect(codeOf(() => serialiseWithAllocator(fake.allocate, liar(2 ** 32), BIG))).toBe(
      "TOKEN_LIMIT_EXCEEDED",
    );
    expect(fake.sizes).toEqual([]);
  });

  it("CWE-787 a token that would overrun its buffer is stopped before any byte is copied", () => {
    let steps = 0;
    const words = Uint32Array.of(65, 1 * 0x10000 + 255 * 0x100 + 66);
    expect(codeOf(() => fillOutput(new Uint8Array(8), none, words, () => steps++))).toBe(
      "not an Lz77Error",
    );
    expect(steps).toBe(1);
  });

  it("CWE-190 a running sum past 2^31 and 2^32 does not wrap under the budget", () => {
    for (const each of [2 ** 30, 2 ** 31, 2 ** 32]) {
      const lengths = [each, each, each, each];
      expect(decodedSize(lengths, 0, BIG)).toBe(4 * each + 4);
      expect(codeOf(() => decodedSize(lengths, 0, MIB64))).toBe("OUTPUT_LIMIT_EXCEEDED");
    }
  });
});

describe("faults in collaborators", () => {
  const broken = () => {
    throw new RangeError("injected allocation failure");
  };

  it("CWE-787 an allocator that fails, or lies about its size, yields no output", () => {
    expect(codeOf(() => decodeWithAllocator(broken, bomb(1), none, MIB64))).toBe("not an Lz77Error");
    expect(codeOf(() => serialiseWithAllocator(broken, bomb(1), MIB4))).toBe("not an Lz77Error");
    for (const by of [-1, 1]) {
      expect(
        codeOf(() => decodeWithAllocator((s) => new Uint8Array(s + by), bomb(1), none, MIB64)),
      ).toBe("not an Lz77Error");
    }
  });

  it("CWE-400 working memory that fails stops the decode, and no output is allocated", () => {
    const fake = countingAllocator();
    for (const scratch of [
      { copySeed: broken, words: (c: number) => new Uint32Array(c) },
      { copySeed: (s: Uint8Array) => new Uint8Array(s), words: broken },
    ]) {
      expect(
        codeOf(() => decodeWithAllocator(fake.allocate, bomb(1), none, MIB64, () => {}, scratch)),
      ).toBe("not an Lz77Error");
    }
    expect(fake.sizes).toEqual([]);
  });

  it("CWE-704 a parameter or field outside its range is refused before any work", () => {
    let comparisons = 0;
    const d = new Uint8Array(8);
    for (const [w, m, n] of [[0, 255, 3], [4097, 255, 3], [4096, 256, 3], [4096, 255, 0], [4096, 255, 256]] as const) {
      expect(codeOf(() => encodeCounted(d, w, m, n, MIB4, () => comparisons++))).toBe("INVALID_PARAMETER");
    }
    expect(comparisons).toBe(0);
    expect(codeOf(() => serialiseTokens([token(0, 256, 0)]))).toBe("INVALID_TOKEN");
    expect(codeOf(() => serialiseTokens([token(65_536, 1, 0)]))).toBe("OFFSET_OUT_OF_RANGE");
  });

  it("CWE-843 what is not bytes, a list or a token asks for no memory", () => {
    const fake = countingAllocator();
    const scratch = countingScratch();
    const run = (tokens: never, seed: never, max: never) =>
      codeOf(() => decodeWithAllocator(fake.allocate, tokens, seed, max, () => {}, scratch.scratch));
    expect(run(7 as never, none as never, 8 as never)).toBe("INVALID_PARAMETER");
    expect(run([] as never, "a" as never, 8 as never)).toBe("INVALID_PARAMETER");
    expect(run([] as never, none as never, 1.5 as never)).toBe("INVALID_PARAMETER");
    expect(fake.sizes).toEqual([]);
    expect(run([null] as never, none as never, 8 as never)).toBe("INVALID_TOKEN");
    expect(run([7] as never, none as never, 8 as never)).toBe("INVALID_TOKEN");
    expect(run([token(-1, 0, 0)] as never, none as never, 8 as never)).toBe("INVALID_TOKEN");
    expect(run([token(1, 0, 0)] as never, none as never, 8 as never)).toBe("OFFSET_OUT_OF_RANGE");
    expect(fake.sizes).toEqual([]);
    expect(codeOf(() => serialiseTokens(7 as never))).toBe("INVALID_PARAMETER");
    expect(codeOf(() => decodedSize([], -1, 8))).toBe("INVALID_PARAMETER");
    expect(codeOf(() => decodedSize([-1], 0, 8))).toBe("INVALID_TOKEN");
    expect(codeOf(() => decodedSize([], 9, 8))).toBe("OUTPUT_LIMIT_EXCEEDED");
  });

  it("CWE-20 a stream cut short or run long is refused, never read in part", () => {
    expect(codeOf(() => deserialiseTokens(new Uint8Array(3)))).toBe("MALFORMED_HEADER");
    expect(codeOf(() => deserialiseTokens(Uint8Array.of(0, 0, 0, 1)))).toBe("TRUNCATED_INPUT");
    expect(codeOf(() => deserialiseTokens(Uint8Array.of(0, 0, 0, 0, 0)))).toBe("TRAILING_BYTES");
    expect(decompress(serialiseTokens([]))).toEqual(none);
  });

  it("CWE-416 a view whose buffer was taken away is refused, not read as empty", () => {
    expect(codeOf(() => compress(detached()))).toBe("INVALID_PARAMETER");
  });
});
