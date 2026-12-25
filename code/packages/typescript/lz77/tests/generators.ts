/**
 * Generators and the hostile values shared by the property and bounds suites.
 *
 * All randomness comes from the `SplitMix64` stream `typescript/pbt` hands a
 * generator, so a seed names a run: the same seed gives the same inputs.
 */

import { Gen, type SplitMix64 } from "@coding-adventures/pbt";
import { compress, token, type Token } from "../src/lz77.js";

/** A whole number in `low..high`, both ends included. */
export const between = (rng: SplitMix64, low: number, high: number): number =>
  low + rng.bounded(high - low + 1);

/** One of the listed values. */
export const pick = <T>(rng: SplitMix64, values: readonly T[]): T =>
  values[rng.bounded(values.length)]!;

/**
 * Bytes an LZ77 encoder has something to do with. Uniform random bytes almost
 * never repeat, so most cases draw from a few symbols, which gives long and
 * overlapping matches; one in eight is long enough to pass 64 tokens, where the
 * decoder's token store has to grow.
 */
export function dataFrom(rng: SplitMix64): Uint8Array {
  const symbols = pick(rng, [1, 2, 3, 4, 256, 256]);
  const length = rng.bounded(8) === 0 ? between(rng, 80, 300) : between(rng, 0, 40);
  return Uint8Array.from({ length }, () => rng.bounded(symbols));
}

export const data = new Gen(dataFrom);

/** Any token the wire can hold. */
export const wireToken = new Gen((rng): Token =>
  token(rng.bounded(0x10000), rng.bounded(256), rng.bounded(256)),
);

/**
 * A token whose fields sit at the edges a decoder cares about: a literal, a
 * copy from just inside or outside the output, or from the window's edge.
 */
export function edgeTokenFrom(rng: SplitMix64): Token {
  const offset = pick(rng, [0, 0, 1, 2, 3, 4, 5, 8, 4096, 4097, between(rng, 0, 12)]);
  const length = pick(rng, [0, 0, 1, 2, 5, 9, 255, between(rng, 0, 6)]);
  return token(offset, length, rng.bounded(256));
}

export const tokenList = new Gen((rng): Token[] =>
  Array.from({ length: rng.bounded(6) }, () => edgeTokenFrom(rng)),
);

/**
 * Streams for the decoder: valid ones, the same ones damaged in one place, and
 * noise. Hostile input is mostly almost-right input.
 */
export function streamFrom(rng: SplitMix64): Uint8Array {
  if (rng.bounded(5) === 0) {
    return Uint8Array.from({ length: rng.bounded(24) }, () => rng.bounded(256));
  }
  const good = compress(dataFrom(rng));
  switch (rng.bounded(5)) {
    case 0:
      return good.subarray(0, rng.bounded(good.length));
    case 1:
      return Uint8Array.from([...good, rng.bounded(256)]);
    case 2:
    case 3: {
      const changed = good.slice();
      changed[rng.bounded(changed.length)] = rng.bounded(256);
      return changed;
    }
    default:
      return good;
  }
}

export const stream = new Gen(streamFrom);

/** Values that are not non-negative integers, one of which lies about itself. */
export const NOT_COUNTS: readonly unknown[] = [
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
  [1],
  1n,
  { valueOf: () => 1 },
];

/** Values that are not a `Uint8Array`, however they look. */
export const NOT_BYTES: readonly unknown[] = [
  "abc",
  null,
  undefined,
  7,
  {},
  [1, 2, 3],
  new ArrayBuffer(4),
  new Uint16Array(4),
  new DataView(new ArrayBuffer(4)),
  { length: 4 },
  Object.create(Uint8Array.prototype),
  new Proxy(new Uint8Array(4), {}),
];

/** A view whose buffer has been transferred away: it reads as empty. */
export function detached(): Uint8Array {
  const view = new Uint8Array([1, 2, 3, 4]);
  structuredClone(view.buffer, { transfer: [view.buffer] });
  return view;
}
