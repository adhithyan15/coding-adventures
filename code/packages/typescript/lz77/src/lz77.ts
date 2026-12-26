/**
 * LZ77 lossless compression algorithm (Lempel & Ziv, 1977).
 *
 * ## What Is LZ77?
 *
 * LZ77 replaces repeated byte sequences with compact backreferences into a
 * sliding window of recently seen data. It is the foundation of DEFLATE,
 * gzip, PNG, and zlib.
 *
 * ## The Sliding Window Model
 *
 * ```
 * ┌─────────────────────────────────┬──────────────────┐
 * │         SEARCH BUFFER           │ LOOKAHEAD BUFFER  │
 * │  (already processed — the       │  (not yet seen —  │
 * │   last windowSize bytes)        │  next maxMatch)   │
 * └─────────────────────────────────┴──────────────────┘
 *                                    ↑
 *                                cursor (current position)
 * ```
 *
 * At each step, the encoder finds the longest match in the search buffer.
 * If found and long enough (≥ minMatch), emit a backreference token.
 * Otherwise, emit a literal token.
 *
 * ## Token: (offset, length, nextChar)
 *
 * - **offset**: Distance back the match starts (1..windowSize), or 0.
 * - **length**: Number of bytes the match covers (0 = literal).
 * - **nextChar**: Literal byte immediately after the match.
 *
 * ## Overlapping Matches
 *
 * When offset < length, the match extends into bytes not yet decoded.
 * The decoder must copy byte-by-byte (not bulk) to handle this.
 * Example: output = [A, B], token = (2, 5, Z):
 *   Copy byte-by-byte → [A, B, A, B, A, B, A], then append Z → ABABABAZ.
 *
 * ## Hostile Input
 *
 * The encoder's promises say nothing about what the decoder is handed: the
 * bytes, the tokens and the seed buffer may all come from an attacker. So:
 *
 * - There is one decoder. It returns the whole output or throws an
 *   {@link Lz77Error}; it never returns a prefix.
 * - Every number is checked, never converted. `setUint8(x)` keeps only the
 *   low 8 bits of x, so a length of 256 would silently become 0.
 * - Nothing is allocated from a number that has not been checked.
 * - A caller's object is read once. A JavaScript property can be a getter that
 *   answers differently each time, so what is checked must be what is used.
 * - Reading a caller's object can run the caller's code, so what is needed
 *   from their buffers is copied before that code gets a chance to run.
 * - Every operation that can grow has a budget.
 *
 * The rules are CMP00's "Errors" and "Hostile input" sections.
 *
 * ## The Series: CMP00 → CMP05
 *
 * - CMP00 (LZ77, 1977) — Sliding-window backreferences. This module.
 * - CMP01 (LZ78, 1978) — Explicit dictionary (trie), no sliding window.
 * - CMP02 (LZSS, 1982) — LZ77 + flag bits; eliminates wasted literals.
 * - CMP03 (LZW,  1984) — Pre-initialized dictionary; powers GIF.
 * - CMP04 (Huffman, 1952) — Entropy coding; prerequisite for DEFLATE.
 * - CMP05 (DEFLATE, 1996) — LZ77 + Huffman; ZIP/gzip/PNG/zlib standard.
 */

/**
 * The ways an operation can fail. The list is closed, and the names are the
 * ones `code/specs/contracts/lz77/lz77.warrant` fixes (LZ77-001 to LZ77-009,
 * in this order).
 */
export type Lz77ErrorCode =
  | "MALFORMED_HEADER"
  | "TRUNCATED_INPUT"
  | "OFFSET_OUT_OF_RANGE"
  | "TRAILING_BYTES"
  | "INVALID_TOKEN"
  | "INVALID_PARAMETER"
  | "OUTPUT_LIMIT_EXCEEDED"
  | "TOKEN_LIMIT_EXCEEDED"
  | "INPUT_LIMIT_EXCEEDED";

// One fixed sentence per code.  Nothing is ever interpolated: an error message
// often ends up in a log or a response, and a byte, offset or count copied from
// the input would carry attacker-chosen or secret data there with it (CWE-209).
const MESSAGES: Readonly<Record<Lz77ErrorCode, string>> = {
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

/**
 * The only error lz77 throws for bad input. Callers branch on `code`; the
 * message is for people and is the same for every input with that code.
 */
export class Lz77Error extends Error {
  readonly code: Lz77ErrorCode;

  constructor(code: Lz77ErrorCode) {
    super(MESSAGES[code]);
    this.name = "Lz77Error";
    this.code = code;
  }
}

/** A single LZ77 token: (offset, length, nextChar). */
export interface Token {
  /** Distance back the match starts (1..windowSize), or 0 for literal. */
  readonly offset: number;
  /** Number of bytes the match covers (0 = literal). */
  readonly length: number;
  /** Literal byte immediately after the match (0..255). */
  readonly nextChar: number;
}

/**
 * Creates a Token.
 *
 * This only builds the record. Whether the three numbers are acceptable is
 * judged by whatever consumes the token ({@link decode},
 * {@link serialiseTokens}), because a caller can write the same object by hand.
 *
 * @param offset - Distance back the match starts.
 * @param length - Number of bytes the match covers.
 * @param nextChar - Literal byte after the match.
 */
export function token(offset: number, length: number, nextChar: number): Token {
  return { offset, length, nextChar };
}

// ---- Intrinsics -------------------------------------------------------------

// Reading a token can run the caller's code, and that code can replace globals
// and prototype methods while a decode is under way.  So what the decoder needs
// from then on is taken once, when this module loads, and kept.  (This is not a
// sandbox: code that ran before lz77 was loaded can have replaced them already.)
const apply = Reflect.apply;
const isInteger = Number.isInteger;
const Bytes = Uint8Array;
const Words = Uint32Array;

// `value instanceof Uint8Array` and `value.length` can both be made to lie: a
// Proxy or `Object.create(Uint8Array.prototype)` passes the first, and a
// subclass may override the second.  The getters on the hidden %TypedArray%
// prototype read the engine's own slots and cannot be overridden.
const typedArray: object = Object.getPrototypeOf(Uint8Array.prototype) as object;
const intrinsic = (name: PropertyKey): ((this: unknown) => unknown) =>
  Object.getOwnPropertyDescriptor(typedArray, name)!.get!;
const kindOf = intrinsic(Symbol.toStringTag);
const bufferOf = intrinsic("buffer");
const byteOffsetOf = intrinsic("byteOffset");
const lengthGetter = intrinsic("length");
const lengthOf = (view: Uint8Array | Uint32Array): number =>
  apply(lengthGetter, view, []) as number;

const method = (name: string): ((...args: unknown[]) => unknown) =>
  Object.getOwnPropertyDescriptor(typedArray, name)!.value as (...args: unknown[]) => unknown;
/** `target.set(source)`, whatever `set` means by now. */
const setMethod = method("set");
const copyInto = (target: Uint8Array | Uint32Array, source: Uint8Array | Uint32Array): void => {
  apply(setMethod, target, [source]);
};

// A view can outlive its bytes: its buffer can be detached (transferred away),
// or, if it is resizable, shrunk until the view reaches past its end.  The
// getters above do not complain about either.  They answer 0, so such a view
// would pass for a valid empty one.  Any %TypedArray% method does complain,
// and `values` is the cheapest: it makes an iterator object, reads no element
// and runs none of the caller's code.
//
//   view over an 8-byte resizable buffer   length   values()
//   (2, 4), buffer still 8                      4   ok
//   (2, 4), buffer shrunk to 2                  0   TypeError  <- out of bounds
//   (2, length-tracking), shrunk to 2           0   ok         <- truly empty
const requireInBounds = method("values");

// ---- Limits -----------------------------------------------------------------

// The furthest back a copy may reach.  The wire's offset field is 16 bits wide,
// but the window is the limit: nothing this encoder writes goes further.
const MAX_OFFSET = 4096;
// The widest values the wire fields hold: offset is a u16, the others a u8.
const MAX_WIRE_OFFSET = 0xffff;
const MAX_BYTE = 0xff;
// The token count's field is a u32.  Unlike a budget, nobody can raise it.
const MAX_WIRE_COUNT = 0xffffffff;

// Budgets.  Each token stands for at least one input byte, so these three keep
// every default round trip legal.
const DEFAULT_MAX_INPUT_BYTES = 4 * 1024 * 1024;
const DEFAULT_MAX_OUTPUT_BYTES = 64 * 1024 * 1024;
const DEFAULT_MAX_TOKENS = 4 * 1024 * 1024;

/** A non-negative integer. `NaN`, `Infinity`, `"3"` and `{valueOf}` are not. */
function isCount(value: unknown): value is number {
  // Number.isInteger is false for anything that is not already a number, so
  // no caller-supplied valueOf ever runs.
  return isInteger(value) && (value as number) >= 0;
}

/** Refuses an encoder parameter or budget outside `low..high`. */
function requireRange(value: unknown, low: number, high: number): void {
  if (!isCount(value) || value < low || value > high) {
    throw new Lz77Error("INVALID_PARAMETER");
  }
}

/** Refuses a budget that is not a count: it must never switch a check off. */
function requireBudget(value: unknown): void {
  if (!isCount(value)) throw new Lz77Error("INVALID_PARAMETER");
}

/**
 * Returns the caller's bytes as a plain Uint8Array over the same memory (no
 * copy), or refuses them.  Everything after this reads the plain view, so the
 * length that is checked is the length that is used.
 */
function bytesOf(value: unknown): Uint8Array {
  // For anything that is not a real typed array the tag is undefined.
  if (apply(kindOf, value, []) !== "Uint8Array") throw new Lz77Error("INVALID_PARAMETER");
  try {
    apply(requireInBounds, value, []);
  } catch {
    // Detached, or out of bounds.
    throw new Lz77Error("INVALID_PARAMETER");
  }
  return new Bytes(
    apply(bufferOf, value, []) as ArrayBuffer,
    apply(byteOffsetOf, value, []) as number,
    lengthOf(value as Uint8Array),
  );
}

/** Refuses an argument that should be a token list and is not. */
function requireList(value: unknown): void {
  if (!Array.isArray(value)) throw new Lz77Error("INVALID_PARAMETER");
}

/**
 * Checks that a value is a token whose fields are non-negative integers, with
 * length and nextChar no wider than a byte.  Returns the fields as read, so a
 * check and its use see the same numbers.  The offset's own limits differ
 * between framing and decoding, so each caller applies its own.
 */
function checkToken(value: unknown): Token {
  if (typeof value !== "object" || value === null) {
    throw new Lz77Error("INVALID_TOKEN");
  }
  const { offset, length, nextChar } = value as Token;
  if (
    !isCount(offset) ||
    !isCount(length) ||
    !isCount(nextChar) ||
    length > MAX_BYTE ||
    nextChar > MAX_BYTE
  ) {
    throw new Lz77Error("INVALID_TOKEN");
  }
  return { offset, length, nextChar };
}

// ---- Work counters -----------------------------------------------------------

/**
 * Called once for each unit of work.  A test passes a counter so that "the
 * work is bounded" is a number it can check.  The counter sees only the work
 * that calls it.
 */
export type CountStep = () => void;

const uncounted: CountStep = () => {};

// ---- Encoder ------------------------------------------------------------------

/**
 * Finds the longest match in the search buffer.
 *
 * Scans the last `windowSize` bytes before `cursor` for the longest substring
 * matching the start of the lookahead buffer.
 *
 * @param data - Input bytes.
 * @param cursor - Current position (start of lookahead).
 * @param windowSize - Maximum lookback distance.
 * @param maxMatch - Maximum match length.
 * @param countComparison - Called once per byte comparison.
 * @returns [bestOffset, bestLength], both 0 if no match found.
 */
function findLongestMatch(
  data: Uint8Array,
  cursor: number,
  windowSize: number,
  maxMatch: number,
  countComparison: CountStep,
): [number, number] {
  let bestOffset = 0;
  let bestLength = 0;

  // The search buffer starts at most windowSize bytes back.
  const searchStart = Math.max(0, cursor - windowSize);

  // The lookahead cannot extend past the end of input.
  // Reserve 1 byte for nextChar.
  const lookaheadEnd = Math.min(cursor + maxMatch, data.length - 1);

  for (let pos = searchStart; pos < cursor; pos++) {
    let length = 0;
    // Match byte by byte. Matches may overlap (extend past cursor).
    while (cursor + length < lookaheadEnd) {
      countComparison();
      if (data[pos + length] !== data[cursor + length]) break;
      length++;
    }
    if (length > bestLength) {
      bestLength = length;
      bestOffset = cursor - pos; // Distance back from cursor.
    }
  }

  return [bestOffset, bestLength];
}

/**
 * Encodes data into an LZ77 token stream.
 *
 * Scans the input left-to-right, finding the longest match in the search
 * buffer for each position. If a match is long enough (≥ minMatch), emits
 * a backreference token; otherwise, emits a literal token.
 *
 * ## How much work can this be?
 *
 * For every position the encoder tries up to `windowSize` starting points and
 * compares each until the first difference. A match of length L costs at most
 * L + 1 comparisons per start and consumes L + 1 bytes; a position with no
 * usable match costs at most `minMatch` per start and consumes one byte. So
 * the total is at most `windowSize × data.length × minMatch`. At the largest
 * window and `minMatch` that is large: do not take these two from an untrusted
 * caller. When `maxMatch < minMatch` no match could ever be used, so nothing is
 * searched.
 *
 * @param data - Input bytes.
 * @param windowSize - Maximum lookback distance, 1..4096 (default 4096). A
 *   larger window would write offsets the decoder refuses.
 * @param maxMatch - Maximum match length, 0..255 (default 255).
 * @param minMatch - Minimum length for a backreference, 1..255 (default 3).
 * @param maxInputBytes - Refuse longer input (default 4 MiB).
 * @returns Array of Token objects representing the compressed stream.
 * @throws {Lz77Error} `INVALID_PARAMETER` or `INPUT_LIMIT_EXCEEDED`.
 *
 * @example
 * ```ts
 * const tokens = encode(new Uint8Array([65, 66, 65, 66, 65, 66, 65, 66]));
 * // tokens.length === 3 (two literals + one backreference)
 * ```
 */
export function encode(
  data: Uint8Array,
  windowSize = 4096,
  maxMatch = 255,
  minMatch = 3,
  maxInputBytes = DEFAULT_MAX_INPUT_BYTES,
): Token[] {
  return encodeCounted(data, windowSize, maxMatch, minMatch, maxInputBytes, uncounted);
}

/**
 * {@link encode} with a counter of byte comparisons. A test seam: it is
 * exported from this module and not from the package index.
 */
export function encodeCounted(
  data: Uint8Array,
  windowSize: number,
  maxMatch: number,
  minMatch: number,
  maxInputBytes: number,
  countComparison: CountStep,
): Token[] {
  const input = bytesOf(data);
  requireRange(windowSize, 1, MAX_OFFSET);
  requireRange(maxMatch, 0, MAX_BYTE);
  requireRange(minMatch, 1, MAX_BYTE);
  requireBudget(maxInputBytes);
  if (input.length > maxInputBytes) throw new Lz77Error("INPUT_LIMIT_EXCEEDED");
  // A match shorter than minMatch is thrown away, so if none can be longer the
  // search would be pure cost: up to windowSize x maxMatch per byte.
  const searching = maxMatch >= minMatch;

  const tokens: Token[] = [];
  let cursor = 0;

  while (cursor < input.length) {
    // A literal without a search: the last byte has no room for nextChar
    // after a match, and some parameters allow no match at all.
    if (!searching || cursor === input.length - 1) {
      tokens.push(token(0, 0, input[cursor]!));
      cursor++;
      continue;
    }

    const [offset, length] = findLongestMatch(
      input,
      cursor,
      windowSize,
      maxMatch,
      countComparison,
    );

    if (length >= minMatch) {
      // Emit a backreference token.
      const nextChar = input[cursor + length]!;
      tokens.push(token(offset, length, nextChar));
      cursor += length + 1;
    } else {
      // Emit a literal token (no match or too short).
      tokens.push(token(0, 0, input[cursor]!));
      cursor++;
    }
  }

  return tokens;
}

// ---- Decoder ------------------------------------------------------------------

/**
 * Adds up how many bytes a decode will produce, stopping as soon as the total
 * would pass `max`.  It is separate from the decoder so that the arithmetic can
 * be tested with sizes no real stream could reach: the sum is an ordinary
 * number (exact up to 2^53), never a 32-bit one.  `value | 0` would turn
 * 2^31 into a negative size and slip under every budget.
 *
 * ```
 * size = seedLength + (length₁ + 1) + (length₂ + 1) + ...
 * ```
 *
 * The lengths are pulled one at a time, so a generator that checks each token
 * as it yields it gets the errors in stream order: a bad offset in token 3 is
 * not reached if token 2 already broke the budget.
 *
 * A test seam: exported from this module and not from the package index.
 *
 * @param lengths - Each token's match length, in order.
 * @param seedLength - Bytes already in the output before the first token.
 * @param max - The output budget.
 * @returns The exact output size.
 * @throws {Lz77Error} `INVALID_PARAMETER`, `INVALID_TOKEN` or
 *   `OUTPUT_LIMIT_EXCEEDED`.
 */
export function decodedSize(lengths: Iterable<number>, seedLength: number, max: number): number {
  requireBudget(seedLength);
  requireBudget(max);
  let size = seedLength;
  if (size > max) throw new Lz77Error("OUTPUT_LIMIT_EXCEEDED");
  for (const length of lengths) {
    if (!isCount(length)) throw new Lz77Error("INVALID_TOKEN");
    size += length + 1; // the copy, then nextChar
    if (size > max) throw new Lz77Error("OUTPUT_LIMIT_EXCEEDED");
  }
  return size;
}

// One checked token as one number, so that the decoder can keep its own copy
// of the stream cheaply.  After the checks offset <= 4096, length <= 255 and
// nextChar <= 255, so the three are "digits" of one small integer:
//
//   packed = offset * 65536 + length * 256 + nextChar      (under 2^29)
function pack(offset: number, length: number, nextChar: number): number {
  return offset * 0x10000 + length * 0x100 + nextChar;
}

/**
 * Where the decoder's own working memory comes from. Both calls are injected,
 * so that a test can see every one of them and how big it was.
 */
export interface Scratch {
  /** The library's own copy of a seed that has passed the output budget. */
  copySeed(seed: Uint8Array): Uint8Array;
  /** Room for `capacity` packed tokens, all zero. */
  words(capacity: number): Uint32Array;
}

const plainScratch: Scratch = {
  copySeed: (seed) => new Bytes(seed),
  words: (capacity) => new Words(capacity),
};

// The decoder's copy of the stream: those numbers, 4 bytes each, in a typed
// array that doubles when it is full.  A plain number[] takes at least 8 bytes
// per entry, and more while it grows.
//
// How big can it get?  Only an accepted token is pushed, and every accepted
// token adds at least one byte of output.  So there are never more than
//
//     bound = maxOutputBytes - seedLength
//
// of them, and the capacity is never more than `bound` either (nor more than
// twice the number held, once past the first 64).  While it grows, the old and
// the new array together are at most 2 x bound words, 8 x bound bytes: within
// the warrant's `heap <= 8 * max_output_bytes + ...` for decode.
//
//     bound 1000:  64, 128, 256, 512, 1000      not 1024
//     bound 10:    10                           not 64
class Snapshot {
  private words: Uint32Array = new Words(0); // no room is asked for until needed
  private count = 0;

  constructor(
    private readonly scratch: Scratch,
    private readonly bound: number,
  ) {}

  push(word: number): void {
    const capacity = lengthOf(this.words);
    if (this.count === capacity) {
      const doubled = capacity === 0 ? 64 : capacity * 2;
      const bigger = this.scratch.words(doubled < this.bound ? doubled : this.bound);
      copyInto(bigger, this.words);
      this.words = bigger;
    }
    this.words[this.count++] = word;
  }

  /**
   * The numbers pushed so far, in order (a view, not a copy).  Built with the
   * constructor kept at load: `subarray` would ask the array which constructor
   * to use, and the caller's code may have changed the answer.
   */
  filled(): Uint32Array {
    return new Words(apply(bufferOf, this.words, []) as ArrayBuffer, 0, this.count);
  }
}

/**
 * First pass: judges each token against the output as it will be at that
 * point, yields its length, and then appends it to `snapshot`.
 *
 * The order of the last two matters. A generator stops at `yield` until the
 * next token is asked for, and {@link decodedSize} asks only after the yielded
 * length has passed the budget. So a token over the budget is never stored.
 *
 * This is the only place the caller's list is iterated, and {@link checkToken}
 * reads each field once. The second pass sees only `snapshot`: a list or a
 * token that answers differently the second time is never asked a second time.
 *
 * | length | offset                  | verdict             |
 * |--------|-------------------------|---------------------|
 * | 0      | 0                       | literal             |
 * | 0      | anything else           | OFFSET_OUT_OF_RANGE |
 * | > 0    | 0                       | OFFSET_OUT_OF_RANGE |
 * | > 0    | 1..min(produced, 4096)  | copy                |
 * | > 0    | beyond either limit     | OFFSET_OUT_OF_RANGE |
 */
function* checkedLengths(
  tokens: Token[],
  seedLength: number,
  snapshot: Snapshot,
): Generator<number> {
  let produced = seedLength;
  for (const value of tokens) {
    const { offset, length, nextChar } = checkToken(value);
    if (
      offset > MAX_OFFSET ||
      (length === 0 ? offset !== 0 : offset === 0 || offset > produced)
    ) {
      throw new Lz77Error("OFFSET_OUT_OF_RANGE");
    }
    yield length;
    // Reached only if the size check accepted this token.
    snapshot.push(pack(offset, length, nextChar));
    produced += length + 1;
  }
}

/**
 * Second pass: writes the seed and then the checked, packed tokens into
 * `output`, and insists that they fill it exactly.
 *
 * {@link decodeWithAllocator} has already checked and sized everything, so the
 * two refusals here cannot happen through it. They are kept because a typed
 * array ignores a write past its end: without them a sizing bug would return
 * wrong bytes in silence. Reaching one is a defect in lz77, not bad input, so
 * both throw a plain `Error` (see `internalError`) and never an
 * {@link Lz77Error}. Their messages differ, so that a test can tell which of
 * the checks stopped a wrong buffer.
 *
 * A test seam: exported from this module and not from the package index.
 */
export function fillOutput(
  output: Uint8Array,
  seed: Uint8Array,
  snapshot: Uint32Array,
  countStep: CountStep = uncounted,
): void {
  // Lengths, `set` and the digits are all read without looking anything up
  // that the caller's code could have replaced: see "Intrinsics" above.
  const size = lengthOf(output);
  const tokens = lengthOf(snapshot);
  copyInto(output, seed);
  let cursor = lengthOf(seed);
  // By index: `for...of` would call whatever the array iterator is by now.
  for (let at = 0; at < tokens; at++) {
    const packed = snapshot[at]!;
    const offset = packed >>> 16;
    const length = (packed >>> 8) & 0xff;
    // Checked before the copy starts, so a bad length costs no time.
    if (cursor + length + 1 > size) throw internalError("a token would overrun the output");
    countStep();
    const start = cursor - offset;
    // Copy byte by byte: when offset < length the copy reads bytes that this
    // same loop has just written.
    for (let i = 0; i < length; i++) {
      countStep();
      output[cursor + i] = output[start + i]!;
    }
    cursor += length;
    output[cursor++] = packed & 0xff;
  }
  requireExactly(cursor, size);
}

/** Supplies the output buffer: exactly `size` bytes, all zero. */
export type Allocator = (size: number) => Uint8Array;

const allocateBytes: Allocator = (size) => new Bytes(size);

// A typed array ignores a write past its end without a word, so a buffer of the
// wrong size would give back truncated output that looks fine.  This is a
// defect in lz77 or its allocator, not bad input, so it is not an Lz77Error:
// a caller that handles bad input by its code must not swallow it.
function internalError(what: string): Error {
  return new Error(`lz77 internal error: ${what}`);
}

function requireExactly(actual: number, expected: number): void {
  if (actual !== expected) throw internalError("the output was not filled exactly");
}

/**
 * {@link decode} with its allocator given to it, and an optional counter. A
 * test seam: exported from this module and not from the package index.
 *
 * Two passes. The first checks every token, keeps a private copy of it and
 * finds the size; only then is one buffer of exactly that size asked for. So
 * refused input allocates no output at all, and accepted input allocates it
 * once. The private copy is one number per token, and each token adds at least
 * a byte of output, so `maxOutputBytes` bounds it.
 *
 * The seed is copied too, before the first token is read. Reading a token can
 * run the caller's code, and that code could detach or shrink the seed's
 * buffer after its length had been counted. The copy is made only once the
 * seed is known to fit the budget, so it is at most `maxOutputBytes` long.
 *
 * @param allocate - Called once, after every check has passed.
 * @param tokens - The token stream.
 * @param initialBuffer - Seed for the search buffer.
 * @param maxOutputBytes - Budget for seed plus output.
 * @param countStep - Called once per token and once per copied byte.
 * @param scratch - Supplies the seed copy and the token store. Nothing is
 *   asked of it until the arguments and the seed's budget have passed.
 */
export function decodeWithAllocator(
  allocate: Allocator,
  tokens: Token[],
  initialBuffer: Uint8Array,
  maxOutputBytes: number,
  countStep: CountStep = uncounted,
  scratch: Scratch = plainScratch,
): Uint8Array {
  requireList(tokens);
  const view = bytesOf(initialBuffer);
  requireBudget(maxOutputBytes);
  const seedLength = lengthOf(view);
  if (seedLength > maxOutputBytes) throw new Lz77Error("OUTPUT_LIMIT_EXCEEDED");
  const seed = scratch.copySeed(view); // the library's own bytes
  const snapshot = new Snapshot(scratch, maxOutputBytes - seedLength);
  const size = decodedSize(
    checkedLengths(tokens, seedLength, snapshot),
    seedLength,
    maxOutputBytes,
  );

  const output = allocate(size);
  requireExactly(lengthOf(output), size);
  fillOutput(output, seed, snapshot.filled(), countStep);

  return output;
}

/**
 * Decodes an LZ77 token stream back into the original bytes.
 *
 * Processes each token: if length > 0, copies length bytes byte-by-byte
 * from the search buffer (handling overlapping matches), then appends
 * nextChar. It returns the whole output or throws.
 *
 * @param tokens - The token stream (output of encode).
 * @param initialBuffer - Optional seed for the search buffer (streaming use).
 * @param maxOutputBytes - Budget for seed plus output (default 64 MiB).
 * @returns Reconstructed bytes, seed included.
 * @throws {Lz77Error} `INVALID_PARAMETER`, `INVALID_TOKEN`,
 *   `OFFSET_OUT_OF_RANGE` or `OUTPUT_LIMIT_EXCEEDED`.
 *
 * @example
 * ```ts
 * const tokens = [token(0, 0, 65), token(1, 3, 68)];
 * decode(tokens); // Uint8Array [65, 65, 65, 65, 68] = "AAAAD"
 * ```
 */
export function decode(
  tokens: Token[],
  initialBuffer: Uint8Array = new Uint8Array(),
  maxOutputBytes = DEFAULT_MAX_OUTPUT_BYTES,
): Uint8Array {
  return decodeWithAllocator(allocateBytes, tokens, initialBuffer, maxOutputBytes);
}

// ---- Wire format ----------------------------------------------------------------

/**
 * Serialises a token list to bytes using a fixed-width format.
 *
 * Format:
 * - 4 bytes: token count (big-endian uint32)
 * - N × 4 bytes: each token as (offset: uint16 BE, length: uint8, nextChar: uint8)
 *
 * This is a teaching format, not an industry one. Production compressors use
 * variable-width bit-packing (see DEFLATE, zstd).
 *
 * This is framing only: any token the fields can hold is written. Whether its
 * offset makes sense is for {@link decode} to judge.
 *
 * The list's length is read once. The header and the number of tokens written
 * both come from that one reading, and each token is read once. A real array's
 * length is always a count, but a `Proxy` over one can answer anything, so it
 * is checked before it is compared or used.
 *
 * The count's field on the wire is 32 bits, and `setUint32` keeps only the low
 * 32: a count of 2^32 would be written as 0. So a list longer than 2^32 - 1 is
 * `TOKEN_LIMIT_EXCEEDED` whatever `maxTokens` says. (The budget itself may be
 * any count: {@link compress} passes its input budget here.)
 *
 * @param tokens - Token list to serialise.
 * @param maxTokens - Largest list accepted, checked before anything is
 *   allocated (default 4,194,304, what {@link deserialiseTokens} accepts).
 * @returns Binary representation.
 * @throws {Lz77Error} `INVALID_PARAMETER`, `TOKEN_LIMIT_EXCEEDED`,
 *   `INVALID_TOKEN`, or `OFFSET_OUT_OF_RANGE` for an offset too wide for its
 *   16 bits.
 */
export function serialiseTokens(tokens: Token[], maxTokens = DEFAULT_MAX_TOKENS): Uint8Array {
  return serialiseWithAllocator(allocateBytes, tokens, maxTokens);
}

/**
 * {@link serialiseTokens} with its allocator given to it. A test seam: exported
 * from this module and not from the package index.
 */
export function serialiseWithAllocator(
  allocate: Allocator,
  tokens: Token[],
  maxTokens: number,
): Uint8Array {
  requireList(tokens);
  requireBudget(maxTokens);
  const count: unknown = tokens.length;
  if (!isCount(count)) throw new Lz77Error("INVALID_PARAMETER");
  if (count > MAX_WIRE_COUNT) throw new Lz77Error("TOKEN_LIMIT_EXCEEDED");
  if (count > maxTokens) throw new Lz77Error("TOKEN_LIMIT_EXCEEDED");
  const buf = allocate(4 + count * 4);
  const view = new DataView(buf.buffer);

  // Write token count as big-endian uint32.
  view.setUint32(0, count, false);

  for (let i = 0; i < count; i++) {
    const base = 4 + i * 4;
    // Checked before writing: setUint8/16 keep only the low bits.
    const { offset, length, nextChar } = checkToken(tokens[i]);
    if (offset > MAX_WIRE_OFFSET) throw new Lz77Error("OFFSET_OUT_OF_RANGE");
    view.setUint16(base, offset, false); // 2 bytes: offset
    view.setUint8(base + 2, length); //     1 byte:  length
    view.setUint8(base + 3, nextChar); //   1 byte:  nextChar
  }

  return buf;
}

/**
 * Deserialises bytes back into a token list.
 *
 * Inverse of serialiseTokens. The stream must be exactly `4 + 4 × count`
 * bytes, and the three checks on the header's count are all made before a
 * single token object exists:
 *
 * ```
 * fewer than 4 bytes        MALFORMED_HEADER
 * count > maxTokens         TOKEN_LIMIT_EXCEEDED
 * length < 4 + 4 × count    TRUNCATED_INPUT
 * length > 4 + 4 × count    TRAILING_BYTES
 * ```
 *
 * The count is attacker-controlled, up to 2^32 - 1; `4 + 4 × count` is then
 * about 2^34, which ordinary numbers hold exactly.
 *
 * @param data - Binary data (output of serialiseTokens).
 * @param maxTokens - Largest declared count accepted (default 4,194,304).
 * @returns Token list.
 */
export function deserialiseTokens(data: Uint8Array, maxTokens = DEFAULT_MAX_TOKENS): Token[] {
  const stream = bytesOf(data);
  requireBudget(maxTokens);
  if (stream.length < 4) throw new Lz77Error("MALFORMED_HEADER");

  const view = new DataView(stream.buffer, stream.byteOffset, stream.byteLength);
  const count = view.getUint32(0, false);
  if (count > maxTokens) throw new Lz77Error("TOKEN_LIMIT_EXCEEDED");
  const expected = 4 + count * 4;
  if (stream.length < expected) throw new Lz77Error("TRUNCATED_INPUT");
  if (stream.length > expected) throw new Lz77Error("TRAILING_BYTES");

  const tokens: Token[] = [];
  for (let base = 4; base < expected; base += 4) {
    tokens.push(
      token(view.getUint16(base, false), view.getUint8(base + 2), view.getUint8(base + 3)),
    );
  }
  return tokens;
}

// ---- One-shot API -----------------------------------------------------------------

/**
 * Compresses data using LZ77.
 *
 * One-shot API: encode then serialise the token stream to bytes. The
 * parameters are {@link encode}'s.
 *
 * Do not compress a secret together with text someone else chooses: the
 * compressed length shows how much the two have in common (the CRIME attack).
 *
 * @example
 * ```ts
 * const compressed = compress(new TextEncoder().encode("AAAAAAA"));
 * decompress(compressed); // Uint8Array encoding of "AAAAAAA"
 * ```
 */
export function compress(
  data: Uint8Array,
  windowSize = 4096,
  maxMatch = 255,
  minMatch = 3,
  maxInputBytes = DEFAULT_MAX_INPUT_BYTES,
): Uint8Array {
  const tokens = encode(data, windowSize, maxMatch, minMatch, maxInputBytes);
  // There is at most one token per input byte, so the input budget, which the
  // caller may have raised, bounds the count too.
  return serialiseTokens(tokens, maxInputBytes);
}

/**
 * Decompresses data that was compressed with compress().
 *
 * Deserialises the byte stream into tokens, then decodes. A 4-byte token
 * yields at most 256 bytes, so the output is under 64 times the input, and in
 * any case under `maxOutputBytes`.
 *
 * @param data - Compressed bytes.
 * @param maxOutputBytes - Output budget (default 64 MiB).
 * @param maxTokens - Declared-count budget (default 4,194,304).
 * @returns Original uncompressed bytes.
 * @throws {Lz77Error}
 */
export function decompress(
  data: Uint8Array,
  maxOutputBytes = DEFAULT_MAX_OUTPUT_BYTES,
  maxTokens = DEFAULT_MAX_TOKENS,
): Uint8Array {
  // Our own arguments first, so a bad budget is not reported as a bad stream.
  requireBudget(maxOutputBytes);
  return decode(deserialiseTokens(data, maxTokens), new Uint8Array(), maxOutputBytes);
}
