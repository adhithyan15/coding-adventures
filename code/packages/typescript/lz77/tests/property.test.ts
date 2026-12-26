/**
 * Properties: KILN22 sections 10.4, 10.5 and 10.6.
 *
 * Two groups. First, the Warrant file's `claim` blocks, one test each, named
 * `warrant claim <name>`. HAND-WRITTEN, NOT WARRANT-DERIVED: the TypeScript
 * Warrant compiler cannot read the file (KILN22 section 14, Q7). A claim says
 * "for all"; a test tries 1,000 generated cases, on small inputs. That is
 * evidence, not proof.
 *
 * Second, properties that emulate a weakness class (CWE) and show what lz77
 * does when attacked that way, with fault-injecting fakes where the fault is
 * inside lz77's own collaborators. Each names its class.
 *
 * A failing property prints the property's name, a closed failure ID and a
 * fingerprint, never the input (CWE-209): `assertProperty` redacts unless told
 * otherwise, and no check here passes input to a matcher.
 */

import { Gen, assertProperty, fnv1a64 } from "@coding-adventures/pbt";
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
  type Lz77ErrorCode,
  type Token,
} from "../src/lz77.js";
import {
  NOT_BYTES,
  NOT_COUNTS,
  between,
  data,
  dataFrom,
  detached,
  edgeTokenFrom,
  pick,
  stream,
  tokenList,
  wireToken,
} from "./generators.js";
import {
  admit,
  concat,
  err,
  modelDecode,
  ok,
  outcome,
  rep,
  same,
  sameBytes,
  sameValue,
  step,
} from "./warrant-support.js";

/** How many cases each property draws, and the fewest that count as a run. */
const CASES = 1_000;
const MINIMUM_CASES = 1_000;

/**
 * Runs one property. No generator here filters, so every drawn case is
 * executed; the count is checked so that a run that checked too little fails.
 *
 * The count is also printed as an evidence record, which the Kiln judge holds
 * to a floor of its own, built from the base commit (KILN22 slice 4b): a
 * change that lowers the numbers here still fails there. The record names the
 * test in full, so `suite` is the enclosing `describe`.
 */
function property<T>(suite: string, name: string, gen: Gen<T>, holds: (value: T) => boolean): void {
  it(name, () => {
    let executed = 0;
    assertProperty(
      gen,
      (value) => {
        executed++;
        return holds(value);
      },
      { numTests: CASES, seed: fnv1a64(new TextEncoder().encode(name)) },
    );
    console.log(`kiln-evidence cases ${executed} ${suite} > ${name}`);
    expect(executed >= MINIMUM_CASES).toBe(true);
  });
}

const claim = <T>(name: string, gen: Gen<T>, holds: (value: T) => boolean): void =>
  property("warrant claims", `warrant claim ${name}`, gen, holds);

const none = new Uint8Array();
const MIB4 = 4 * 1024 * 1024;
const MIB64 = 64 * 1024 * 1024;
const BIG = Number.MAX_SAFE_INTEGER;

const u8 = new Gen((rng) => rng.bounded(256));

/** `decompress(compress(d))` and friends give back `d`. */
const giveBack = (d: Uint8Array, z: Uint8Array): boolean =>
  same(outcome(() => decompress(z)), ok(d));

/** Window, longest match and shortest match: anywhere in their legal ranges. */
const parameters = new Gen((rng) => ({
  d: dataFrom(rng),
  w: pick(rng, [1, 2, 4, 4096, between(rng, 1, 4096)]),
  m: pick(rng, [0, 1, 2, 3, 255, between(rng, 0, 255)]),
  n: pick(rng, [1, 2, 3, 255, between(rng, 1, 255)]),
}));

/** A copy length, a budget and a literal. */
const oneToken = new Gen((rng) => ({
  t: edgeTokenFrom(rng),
  seed: rng.bounded(4) === 0 ? rep(65, between(rng, 0, 5000)) : dataFrom(rng),
  m: pick(rng, [0, 1, 2, 8, 100, 6000, MIB64, between(rng, 0, 300)]),
}));

/** Token `i` of the encoding of `d`, if there is one. */
const encodedToken = new Gen((rng) => {
  const d = dataFrom(rng);
  return { d, i: rng.bounded(encode(d).length + 3) };
});

/** A number outside `low..high`, both sides of it and far from it. */
const outside = (low: number, high: number) =>
  new Gen((rng) => {
    const below = low > 0 && rng.bounded(3) === 0;
    return {
      d: dataFrom(rng),
      x: below ? rng.bounded(low) : pick(rng, [high + 1, high + 2, 2 ** 31, 2 ** 32 + 1, BIG]),
    };
  });

const dataOverBudget = new Gen((rng) => {
  const d = Uint8Array.from({ length: between(rng, 1, 30) }, () => rng.bounded(4));
  return { d, b: rng.bounded(d.length) };
});

describe("warrant claims", () => {
  // ---- round trips
  claim("token_round_trip", data, (d) => same(outcome(() => decode(encode(d))), ok(d)));
  claim("byte_round_trip", data, (d) => giveBack(d, compress(d)));
  claim("parameterised_round_trip", parameters, ({ d, w, m, n }) =>
    giveBack(d, compress(d, w, m, n, MIB4)),
  );
  claim("round_trip_after_a_prefix", Gen.tuple(data, data), ([p, d]) =>
    giveBack(concat(p, d), compress(concat(p, d))),
  );
  claim("wire_round_trip_of_one_token", wireToken, (t) =>
    same(outcome(() => deserialiseTokens(serialiseTokens([t]))), ok([t])),
  );

  // ---- truncation and trailing bytes
  const cut = new Gen((rng) => {
    const z = compress(dataFrom(rng));
    return { z, k: z.length > 4 ? between(rng, 4, z.length - 1) : z.length };
  });
  claim("cut_after_the_header_is_truncated", cut, ({ z, k }) =>
    k >= z.length || same(outcome(() => decompress(z.subarray(0, k))), err("TRUNCATED_INPUT")),
  );
  claim("cut_inside_the_header_is_malformed", Gen.tuple(data, new Gen((rng) => rng.bounded(4))), ([d, k]) =>
    same(outcome(() => decompress(compress(d).subarray(0, k))), err("MALFORMED_HEADER")),
  );
  claim("header_without_tokens_is_truncated", new Gen((rng) => pick(rng, [1, 2, MIB4, between(rng, 1, MIB4)])), (n) => {
    const header = new Uint8Array(4);
    new DataView(header.buffer).setUint32(0, n);
    return same(outcome(() => decompress(header)), err("TRUNCATED_INPUT"));
  });
  claim("trailing_byte_is_rejected", Gen.tuple(data, u8), ([d, x]) =>
    same(outcome(() => decompress(concat(compress(d), Uint8Array.of(x)))), err("TRAILING_BYTES")),
  );
  claim("a_second_stream_is_rejected", Gen.tuple(data, data), ([a, b]) =>
    same(outcome(() => decompress(concat(compress(a), compress(b)))), err("TRAILING_BYTES")),
  );

  // ---- determinism and the exact wire image
  claim("encode_is_deterministic", data, (d) => sameValue(encode(d), encode(d)));
  claim("compress_is_encode_then_serialise", data, (d) =>
    same(outcome(() => compress(d)), outcome(() => serialiseTokens(encode(d)))),
  );
  claim("wire_image_of_one_token", wireToken, (t) =>
    same(
      outcome(() => serialiseTokens([t])),
      ok(Uint8Array.of(0, 0, 0, 1, t.offset >> 8, t.offset & 255, t.length, t.nextChar)),
    ),
  );
  claim(
    "compress_with_is_encode_with_then_serialise",
    new Gen((rng) => ({
      d: dataFrom(rng),
      w: pick(rng, [0, 1, 16, 4096, 4097]),
      m: pick(rng, [0, 3, 255, 256]),
      n: pick(rng, [0, 1, 3, 256]),
      b: pick(rng, [0, 5, 100, MIB4]),
    })),
    ({ d, w, m, n, b }) =>
      same(
        outcome(() => compress(d, w, m, n, b)),
        outcome(() => serialiseTokens(encode(d, w, m, n, b), b)),
      ),
  );
  claim("wire_length", data, (d) => compress(d).length === 4 + 4 * encode(d).length);
  claim("compress_one_byte_image", u8, (x) =>
    sameBytes(compress(Uint8Array.of(x)), Uint8Array.of(0, 0, 0, 1, 0, 0, 0, x)),
  );
  claim("serialise_is_serialise_with_the_default", tokenList, (ts) =>
    same(outcome(() => serialiseTokens(ts, MIB4)), outcome(() => serialiseTokens(ts))),
  );
  claim(
    "serialise_refuses_a_list_over_budget",
    new Gen((rng) => {
      const ts = Array.from({ length: between(rng, 1, 8) }, () => edgeTokenFrom(rng));
      return { ts, m: rng.bounded(ts.length) };
    }),
    ({ ts, m }) => same(outcome(() => serialiseTokens(ts, m)), err("TOKEN_LIMIT_EXCEEDED")),
  );

  // ---- invariants of encoder output
  claim("encoded_offset_is_within_produced_output", encodedToken, ({ d, i }) => {
    const ts = encode(d);
    const t = ts[i];
    return t === undefined || t.offset <= decode(ts.slice(0, i)).length;
  });
  claim("encoded_offset_is_within_window", encodedToken, ({ d, i }) => {
    const t = encode(d)[i];
    return t === undefined || t.offset <= 4096;
  });
  claim("encoded_tokens_are_canonical", encodedToken, ({ d, i }) => {
    const t = encode(d)[i];
    return (
      t === undefined ||
      (t.length <= 255 && (t.length === 0 ? t.offset === 0 : t.offset > 0 && t.length >= 3))
    );
  });
  claim("encode_with_respects_its_parameters", parameters, ({ d, w, m }) => {
    const longest = Math.max(m, 3);
    return encode(d, w, longest, 3, d.length).every((t) => t.offset <= w && t.length <= longest);
  });
  claim("encode_is_encode_with_the_defaults", data, (d) =>
    sameValue(encode(d, 4096, 255, 3, MIB4), encode(d)),
  );

  // ---- parameter ranges
  const refuses = (call: () => unknown): boolean => same(outcome(call), err("INVALID_PARAMETER"));
  claim("encode_with_rejects_window_outside_its_range", outside(1, 4096), ({ d, x }) =>
    refuses(() => encode(d, x, 255, 3, MIB4)),
  );
  claim("encode_with_rejects_unrepresentable_max_match", outside(0, 255), ({ d, x }) =>
    refuses(() => encode(d, 4096, x, 3, MIB4)),
  );
  claim("encode_with_rejects_min_match_outside_its_range", outside(1, 255), ({ d, x }) =>
    refuses(() => encode(d, 4096, 255, x, MIB4)),
  );
  claim("compress_with_rejects_window_outside_its_range", outside(1, 4096), ({ d, x }) =>
    refuses(() => compress(d, x, 255, 3, MIB4)),
  );
  claim("compress_with_rejects_unrepresentable_max_match", outside(0, 255), ({ d, x }) =>
    refuses(() => compress(d, 4096, x, 3, MIB4)),
  );
  claim("compress_with_rejects_min_match_outside_its_range", outside(1, 255), ({ d, x }) =>
    refuses(() => compress(d, 4096, 255, x, MIB4)),
  );

  // ---- budgets
  claim("encode_with_refuses_input_over_budget", dataOverBudget, ({ d, b }) =>
    same(outcome(() => encode(d, 4096, 255, 3, b)), err("INPUT_LIMIT_EXCEEDED")),
  );
  claim("compress_with_refuses_input_over_budget", dataOverBudget, ({ d, b }) =>
    same(outcome(() => compress(d, 4096, 255, 3, b)), err("INPUT_LIMIT_EXCEEDED")),
  );
  claim(
    "decompress_refuses_a_count_over_the_token_budget",
    new Gen((rng) => {
      const n = pick(rng, [1, 2, MIB4 + 1, 0xffffffff, between(rng, 1, 0xffff)]);
      return { n, m: pick(rng, [0, 100, MIB64]), t: rng.bounded(Math.min(n, 1000)) };
    }),
    ({ n, m, t }) => {
      const header = new Uint8Array(4);
      new DataView(header.buffer).setUint32(0, n);
      return same(outcome(() => decompress(header, m, t)), err("TOKEN_LIMIT_EXCEEDED"));
    },
  );
  claim(
    "decompress_output_within_budget",
    Gen.tuple(stream, new Gen((rng) => pick(rng, [0, 1, 7, 40, 300, MIB64]))),
    ([z, m]) => {
      const result = outcome(() => decompress(z, m, MIB4));
      return "err" in result ? result.err !== "NOT_AN_LZ77_ERROR" : result.ok.length <= m;
    },
  );
  claim("decode_output_within_budget", oneToken, ({ t, seed, m }) => {
    const result = outcome(() => decode([t], seed, m));
    return "err" in result || result.ok.length <= m;
  });
  claim("decode_is_decode_with_the_default", oneToken, ({ t, seed }) =>
    same(outcome(() => decode([t], seed)), outcome(() => decode([t], seed, MIB64))),
  );
  claim("decompress_is_decompress_with_the_defaults", stream, (z) =>
    same(outcome(() => decompress(z)), outcome(() => decompress(z, MIB64, MIB4))),
  );

  // ---- the decoder never reads before position 0, or beyond the window
  claim(
    "bad_offset_is_rejected",
    new Gen((rng) => ({
      x: rng.bounded(256),
      o: pick(rng, [0, 2, 3, 4096, 4097, 65535, between(rng, 2, 65535)]),
      l: between(rng, 1, 255),
      c: rng.bounded(256),
    })),
    ({ x, o, l, c }) =>
      same(outcome(() => decode([token(0, 0, x), token(o, l, c)])), err("OFFSET_OUT_OF_RANGE")),
  );
  claim(
    "offset_beyond_window_is_rejected",
    new Gen((rng) => ({
      p: rep(66, between(rng, 0, 8192)),
      o: pick(rng, [4097, 4098, 65535, between(rng, 4097, 65535)]),
      l: rng.bounded(256),
      c: rng.bounded(256),
    })),
    ({ p, o, l, c }) => same(outcome(() => decode([token(o, l, c)], p)), err("OFFSET_OUT_OF_RANGE")),
  );
  claim(
    "literal_with_a_nonzero_offset_is_rejected",
    new Gen((rng) => ({
      p: rep(66, between(rng, 0, 8192)),
      o: pick(rng, [1, 2, 4096, 4097, 65535, between(rng, 1, 65535)]),
      c: rng.bounded(256),
    })),
    ({ p, o, c }) => same(outcome(() => decode([token(o, 0, c)], p)), err("OFFSET_OUT_OF_RANGE")),
  );
  claim("literal_with_offset_zero_is_accepted", u8, (c) =>
    same(outcome(() => decode([token(0, 0, c)])), ok(Uint8Array.of(c))),
  );

  // ---- the decoder against the reference models
  claim(
    "decode_copy_matches_the_model",
    new Gen((rng) => ({
      a: rng.bounded(256),
      b: rng.bounded(256),
      far: rng.bounded(2) === 1,
      l: between(rng, 1, 255),
      c: rng.bounded(256),
    })),
    ({ a, b, far, l, c }) =>
      same(
        outcome(() => decode([token(0, 0, a), token(0, 0, b), token(far ? 2 : 1, l, c)])),
        ok(step(Uint8Array.of(a, b), far ? 2 : 1, l, c)),
      ),
  );
  claim(
    "decode_uses_the_initial_buffer",
    new Gen((rng) => ({
      p: Uint8Array.from({ length: between(rng, 1, 200) }, () => rng.bounded(256)),
      l: between(rng, 1, 255),
      c: rng.bounded(256),
    })),
    ({ p, l, c }) => same(outcome(() => decode([token(1, l, c)], p)), ok(step(p, 1, l, c))),
  );
  claim("decode_agrees_with_admit", oneToken, ({ t, m }) => {
    const result = outcome(() => decode([t], none, m));
    const size = admit(t.offset, t.length, 0, m);
    return "err" in result ? same(size, result) : same(size, ok(result.ok.length));
  });
  claim(
    "length_above_the_wire_maximum_is_refused",
    new Gen((rng) => ({
      o: rng.bounded(10_000),
      l: pick(rng, [256, 257, 2 ** 31, BIG, between(rng, 256, 100_000)]),
      p: rng.bounded(10_000),
      m: rng.bounded(100_000),
    })),
    // A claim about the file's model; the implementation's answer is checked
    // by the CWE-704 property below.
    ({ o, l, p, m }) => same(admit(o, l, p, m), err("INVALID_TOKEN")),
  );

  // ---- the format's own expansion limit
  claim("expansion_is_below_64", stream, (z) => {
    const result = outcome(() => decompress(z));
    return "err" in result || result.ok.length <= 64 * z.length;
  });
});

// ---- Weakness emulation -------------------------------------------------------

/** Every message lz77 may say, one per code, learned from the class itself. */
const CODES: readonly Lz77ErrorCode[] = [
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
const MESSAGES = new Map(CODES.map((code) => [code, new Lz77Error(code).message]));

/** A fake allocator that counts what it is asked for. */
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

const decodeCase = new Gen((rng) => ({
  ts: Array.from({ length: rng.bounded(6) }, () => edgeTokenFrom(rng)),
  seed: dataFrom(rng).subarray(0, 8),
  max: pick(rng, [0, 4, 12, 40, 300, 100_000]),
}));

const EMULATION = "weakness emulation";
const emulation = <T>(name: string, gen: Gen<T>, holds: (value: T) => boolean): void =>
  property(EMULATION, name, gen, holds);

describe(EMULATION, () => {
  emulation("CWE-125 every offset used is in 1..produced, as the reference model says", decodeCase, ({ ts, seed, max }) =>
    same(outcome(() => decode(ts, seed, max)), modelDecode(ts, seed, max)),
  );

  emulation(
    "CWE-787 an allocator that is one byte short or long never yields output",
    new Gen((rng) => ({ d: dataFrom(rng), by: pick(rng, [-1, 1]) })),
    ({ d, by }) => {
      const ts = encode(d);
      const short = (size: number) => new Uint8Array(Math.max(0, size + by));
      // An empty stream cannot be given a shorter buffer than none.
      if (ts.length === 0 && by === -1) return true;
      try {
        decodeWithAllocator(short, ts, none, MIB64);
        return false;
      } catch (error) {
        return !(error instanceof Lz77Error) && error instanceof Error;
      }
    },
  );

  emulation(
    "CWE-787 a token store that overruns the buffer is stopped, not ignored",
    new Gen((rng) => between(rng, 1, 255)),
    (length) => {
      // One literal, then a copy that needs more room than the buffer has.
      const words = Uint32Array.of(65, 1 * 0x10000 + length * 0x100 + 66);
      try {
        fillOutput(new Uint8Array(length), none, words);
        return false;
      } catch (error) {
        return !(error instanceof Lz77Error) && error instanceof Error;
      }
    },
  );

  emulation("CWE-20 a damaged stream is refused, and an accepted one is exactly canonical", stream, (z) => {
    const result = outcome(() => deserialiseTokens(z));
    if ("err" in result) return result.err !== "NOT_AN_LZ77_ERROR";
    // Accepted: every byte is accounted for, so writing the tokens gives it back.
    return sameBytes(serialiseTokens(result.ok), z);
  });

  emulation("CWE-409 refused input never reaches the output allocator", decodeCase, ({ ts, seed, max }) => {
    const fake = countingAllocator();
    const result = outcome(() => decodeWithAllocator(fake.allocate, ts, seed, max));
    if ("err" in result) return fake.sizes.length === 0;
    return fake.sizes.length === 1 && fake.sizes[0] === result.ok.length && result.ok.length <= max;
  });

  emulation(
    "CWE-190 sizes past 2^31 and 2^32 are summed exactly, never wrapped",
    new Gen((rng) => {
      const big = pick(rng, [2 ** 31 - 1, 2 ** 31, 2 ** 32 - 1, 2 ** 32, 2 ** 40]);
      return { lengths: Array.from({ length: between(rng, 1, 4) }, () => big + rng.bounded(3)) };
    }),
    ({ lengths }) => {
      const total = lengths.reduce((sum, length) => sum + length + 1, 0);
      return (
        decodedSize(lengths, 0, BIG) === total &&
        same(outcome(() => decodedSize(lengths, 0, total - 1)), err("OUTPUT_LIMIT_EXCEEDED"))
      );
    },
  );

  emulation(
    "CWE-835 a length no loop can count to is refused before any copy",
    new Gen((rng) => pick(rng, NOT_COUNTS)),
    (length) =>
      same(outcome(() => decode([token(0, 0, 65), token(1, length as number, 66)])), err("INVALID_TOKEN")) &&
      same(outcome(() => serialiseTokens([token(1, length as number, 66)])), err("INVALID_TOKEN")) &&
      same(outcome(() => decodedSize([length as number], 0, MIB64)), err("INVALID_TOKEN")),
  );

  emulation(
    "CWE-704 a field or parameter too wide for the wire is refused, never truncated",
    new Gen((rng) => ({ d: dataFrom(rng), wide: pick(rng, [256, 257, 512, 65_536, 2 ** 32 + 3, BIG]) })),
    ({ d, wide }) =>
      same(outcome(() => compress(d, 4096, wide, 3)), err("INVALID_PARAMETER")) &&
      same(outcome(() => serialiseTokens([token(0, wide, 65)])), err("INVALID_TOKEN")) &&
      same(outcome(() => serialiseTokens([token(0, 0, wide)])), err("INVALID_TOKEN")) &&
      same(
        outcome(() => serialiseTokens([token(Math.max(wide, 65_536), 1, 65)])),
        err("OFFSET_OUT_OF_RANGE"),
      ),
  );

  emulation(
    "CWE-843 a value of the wrong type is refused at every argument",
    new Gen((rng) => ({
      bytes: rng.bounded(8) === 0 ? detached() : pick(rng, NOT_BYTES),
      count: pick(rng, NOT_COUNTS),
    })),
    ({ bytes, count }) => {
      const wrong = bytes as Uint8Array;
      const bad = count as number;
      const list = bytes === undefined ? (null as never) : (bytes as never);
      const calls: Array<() => unknown> = [
        () => encode(wrong),
        () => compress(wrong),
        () => decompress(wrong),
        () => deserialiseTokens(wrong),
        () => decode([], wrong === undefined ? (null as never) : wrong),
        () => serialiseTokens(Array.isArray(bytes) ? (7 as never) : list),
        () => decode(Array.isArray(bytes) ? (7 as never) : list),
        () => encode(none, bad),
        () => encode(none, 4096, bad),
        () => encode(none, 4096, 255, bad),
        () => encode(none, 4096, 255, 3, bad),
        () => compress(none, 4096, 255, 3, bad),
        () => serialiseTokens([], bad),
        () => serialiseWithAllocator((size) => new Uint8Array(size), [], bad),
        () => deserialiseTokens(new Uint8Array(4), bad),
        () => decompress(new Uint8Array(4), bad),
        () => decompress(new Uint8Array(4), MIB64, bad),
        () => decode([], none, bad),
        () => decodedSize([], bad, MIB64),
        () => decodedSize([], 0, bad),
      ];
      return calls.every((call) => same(outcome(call), err("INVALID_PARAMETER")));
    },
  );

  emulation(
    "CWE-502 a decoded token is plain data with exactly three fields",
    stream,
    (z) => {
      const result = outcome(() => deserialiseTokens(z));
      return (
        "err" in result ||
        result.ok.every(
          (t: Token) =>
            Object.getPrototypeOf(t) === Object.prototype &&
            Reflect.ownKeys(t).join() === "offset,length,nextChar",
        )
      );
    },
  );

  emulation("CWE-209 an error says only the fixed sentence of its code", Gen.tuple(stream, decodeCase), ([z, c]) => {
    const calls: Array<() => unknown> = [
      () => decompress(z, c.max, 16),
      () => decode(c.ts, c.seed, c.max),
      () => compress(c.seed, c.max),
      () => encode(c.seed, 4096, 255, 3, c.max),
    ];
    return calls.every((call) => {
      try {
        call();
        return true;
      } catch (error) {
        return error instanceof Lz77Error && error.message === MESSAGES.get(error.code);
      }
    });
  });

  emulation(
    "CWE-704 a list whose length is not a count, or does not fit the wire, is refused",
    new Gen((rng) => {
      const wide = pick(rng, [true, false]);
      return {
        wide,
        length: wide ? pick(rng, [2 ** 32, 2 ** 32 + 1, BIG]) : pick(rng, NOT_COUNTS),
      };
    }),
    ({ wide, length }) => {
      // A Proxy over an array can answer anything for its length.
      const list = new Proxy([] as Token[], {
        get: (target, key) => (key === "length" ? length : Reflect.get(target, key)),
      });
      return same(
        outcome(() => serialiseTokens(list, BIG)),
        err(wide ? "TOKEN_LIMIT_EXCEEDED" : "INVALID_PARAMETER"),
      );
    },
  );

  emulation(
    "CWE-843 a token that is not an object is refused, and so is a seed over its budget",
    new Gen((rng) => ({ bad: pick(rng, [null, 7, "t", true, undefined]), size: between(rng, 1, 40) })),
    ({ bad, size }) =>
      same(outcome(() => decode([bad as never])), err("INVALID_TOKEN")) &&
      same(outcome(() => serialiseTokens([bad as never])), err("INVALID_TOKEN")) &&
      same(outcome(() => decodedSize([], size, size - 1)), err("OUTPUT_LIMIT_EXCEEDED")),
  );

  emulation("CWE-400 encode compares at most window x length x minMatch bytes", parameters, ({ d, w, m, n }) => {
    let comparisons = 0;
    encodeCounted(d, w, m, n, MIB4, () => comparisons++);
    return comparisons <= w * d.length * n;
  });
});
