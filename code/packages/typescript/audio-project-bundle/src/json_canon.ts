/**
 * Bounded iterative RFC 8259 JSON parser and canonical serializer (`AUD10`).
 *
 * ## Security Guarantees
 * - **Zero recursion (CWE-674)**: Uses explicit heap stacks capped at
 *   `MAX_JSON_DEPTH` (`32`) in both parsing and serialization.
 * - **Zero regular expressions (CWE-1333)** and zero `JSON.parse` /
 *   `JSON.stringify`: pure byte-slice scanning and deterministic emission.
 * - **Prototype-pollution immune (CWE-1321)**: JSON objects are represented
 *   exclusively as `Map<string, JsonValue>` (never dynamic `{}` dictionaries),
 *   so keys like `"__proto__"`, `"constructor"`, and `"toString"` are safe
 *   first-class strings without prototype lookups.
 * - **Strict validation (CWE-20 / CWE-400)**: Rejects duplicate object keys,
 *   trailing garbage, non-finite numbers (`NaN`/`Infinity`), malformed numbers
 *   (`01`, `+1`, `.5`, `1.`), lone UTF-16 surrogates, unescaped control bytes,
 *   invalid UTF-8, and oversized inputs/strings/arrays/objects/tokens under
 *   `WorkBudget`.
 */

import { WorkBudget, resolveWorkBudget } from "./budget.js";
import {
  BundleError,
  I64_MIN,
  MAX_JSON_ARRAY_LEN,
  MAX_JSON_DEPTH,
  MAX_JSON_NUMBER_BYTES,
  MAX_JSON_OBJECT_KEYS,
  MAX_JSON_STRING_BYTES,
  MAX_JSON_TOKENS,
  MAX_MANIFEST_BYTES,
  U64_MAX,
  assertPlainRecord,
  assertValidUnicodeScalars,
  readOwnProp,
  safeFormatValue,
  utf8DecodeStrict,
  validateArrayHeader,
  validateBytesInput,
} from "./error.js";

/** Canonical parsed JSON value representation (`Map` for JSON objects). */
export type JsonValue =
  | null
  | boolean
  | number
  | bigint
  | string
  | JsonValue[]
  | Map<string, JsonValue>;

interface ArrayFrame {
  readonly kind: "array";
  readonly items: JsonValue[];
}

interface ObjectFrame {
  readonly kind: "object";
  readonly mapping: Map<string, JsonValue>;
  pendingKey: string | null;
}

type ParseFrame = ArrayFrame | ObjectFrame;

const utf8Encoder = new TextEncoder();
const utf8Decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

function utf8CharWidth(first: number): number | null {
  if (first >= 0xc2 && first <= 0xdf) return 2;
  if (first >= 0xe0 && first <= 0xef) return 3;
  if (first >= 0xf0 && first <= 0xf4) return 4;
  return null;
}

function isAsciiDigit(b: number): boolean {
  return b >= 0x30 && b <= 0x39;
}

function isJsonWhitespace(b: number): boolean {
  return b === 0x20 || b === 0x09 || b === 0x0a || b === 0x0d;
}

function compareUtf8Bytes(a: Uint8Array, b: Uint8Array): number {
  const minLen = Math.min(a.byteLength, b.byteLength);
  for (let i = 0; i < minLen; i++) {
    const diff = a[i] - b[i];
    if (diff !== 0) return diff;
  }
  return a.byteLength - b.byteLength;
}

function sortJsonMapByUtf8(
  mapping: Map<string, JsonValue>,
): Map<string, JsonValue> {
  const entries: [Uint8Array, string, JsonValue][] = [];
  for (const [k, v] of mapping.entries()) {
    entries.push([utf8Encoder.encode(k), k, v]);
  }
  entries.sort((a, b) => compareUtf8Bytes(a[0], b[0]));
  const sorted = new Map<string, JsonValue>();
  for (let i = 0; i < entries.length; i++) {
    sorted.set(entries[i][1], entries[i][2]);
  }
  return sorted;
}

class JsonScanner {
  readonly raw: Uint8Array;
  readonly n: number;
  pos = 0;
  tokens = 0;

  constructor(raw: Uint8Array) {
    this.raw = raw;
    this.n = raw.byteLength;
  }

  skipWs(): void {
    const raw = this.raw;
    const n = this.n;
    let pos = this.pos;
    while (pos < n && isJsonWhitespace(raw[pos])) {
      pos++;
    }
    this.pos = pos;
  }

  countToken(budget: WorkBudget): void {
    this.tokens++;
    if (this.tokens > MAX_JSON_TOKENS) {
      throw BundleError.limitExceeded(
        "MAX_JSON_TOKENS",
        this.tokens,
        MAX_JSON_TOKENS,
      );
    }
    budget.charge(1);
  }

  matchesAscii(expected: string): boolean {
    if (this.pos + expected.length > this.n) {
      return false;
    }
    for (let i = 0; i < expected.length; i++) {
      if (this.raw[this.pos + i] !== expected.charCodeAt(i)) {
        return false;
      }
    }
    return true;
  }

  parseHex4(): number {
    if (this.pos + 4 > this.n) {
      throw BundleError.malformedJson(this.pos, "truncated \\uXXXX escape");
    }
    let val = 0;
    const raw = this.raw;
    for (let i = 0; i < 4; i++) {
      const b = raw[this.pos + i];
      let digit: number;
      if (b >= 0x30 && b <= 0x39) {
        digit = b - 0x30;
      } else if (b >= 0x61 && b <= 0x66) {
        digit = b - 0x61 + 10;
      } else if (b >= 0x41 && b <= 0x46) {
        digit = b - 0x41 + 10;
      } else {
        throw BundleError.malformedJson(
          this.pos + i,
          "invalid hex digit in \\uXXXX escape",
        );
      }
      val = (val << 4) | digit;
    }
    this.pos += 4;
    return val;
  }

  parseString(budget: WorkBudget): string {
    const raw = this.raw;
    const n = this.n;
    if (this.pos >= n || raw[this.pos] !== 0x22) {
      throw BundleError.malformedJson(this.pos, "expected '\"'");
    }
    this.pos++;
    const parts: string[] = [];
    let utf8Len = 0;

    const appendPiece = (piece: string, addedBytes: number): void => {
      const nextLen = utf8Len + addedBytes;
      if (nextLen > MAX_JSON_STRING_BYTES) {
        throw BundleError.limitExceeded(
          "MAX_JSON_STRING_BYTES",
          nextLen,
          MAX_JSON_STRING_BYTES,
        );
      }
      budget.chargeAlloc(addedBytes);
      utf8Len = nextLen;
      parts.push(piece);
    };

    while (this.pos < n) {
      const b = raw[this.pos];
      if (b === 0x22) {
        this.pos++;
        return parts.join("");
      }
      if (b < 0x20) {
        throw BundleError.malformedJson(
          this.pos,
          "unescaped control byte in JSON string",
        );
      }
      if (b === 0x5c) {
        this.pos++;
        if (this.pos >= n) {
          throw BundleError.malformedJson(
            this.pos,
            "unterminated escape in JSON string",
          );
        }
        const esc = raw[this.pos];
        this.pos++;
        if (esc === 0x22) {
          appendPiece('"', 1);
        } else if (esc === 0x5c) {
          appendPiece("\\", 1);
        } else if (esc === 0x2f) {
          appendPiece("/", 1);
        } else if (esc === 0x62) {
          appendPiece("\b", 1);
        } else if (esc === 0x66) {
          appendPiece("\f", 1);
        } else if (esc === 0x6e) {
          appendPiece("\n", 1);
        } else if (esc === 0x72) {
          appendPiece("\r", 1);
        } else if (esc === 0x74) {
          appendPiece("\t", 1);
        } else if (esc === 0x75) {
          const code1 = this.parseHex4();
          if (code1 >= 0xd800 && code1 <= 0xdbff) {
            if (
              this.pos + 2 > n ||
              raw[this.pos] !== 0x5c ||
              raw[this.pos + 1] !== 0x75
            ) {
              throw BundleError.malformedJson(
                this.pos,
                "lone high UTF-16 surrogate in JSON string",
              );
            }
            this.pos += 2;
            const code2 = this.parseHex4();
            if (code2 < 0xdc00 || code2 > 0xdfff) {
              throw BundleError.malformedJson(
                this.pos,
                "invalid low UTF-16 surrogate in JSON string",
              );
            }
            const cp =
              0x10000 + (((code1 - 0xd800) << 10) | (code2 - 0xdc00));
            const ch = String.fromCodePoint(cp);
            appendPiece(ch, utf8Encoder.encode(ch).byteLength);
          } else if (code1 >= 0xdc00 && code1 <= 0xdfff) {
            throw BundleError.malformedJson(
              this.pos,
              "lone low UTF-16 surrogate in JSON string",
            );
          } else {
            const ch = String.fromCharCode(code1);
            appendPiece(ch, utf8Encoder.encode(ch).byteLength);
          }
        } else {
          throw BundleError.malformedJson(
            this.pos - 1,
            "invalid escape sequence in JSON string",
          );
        }
        continue;
      }

      if (b < 0x80) {
        const start = this.pos;
        let pos = this.pos;
        while (pos < n) {
          const cur = raw[pos];
          if (cur >= 0x20 && cur < 0x80 && cur !== 0x22 && cur !== 0x5c) {
            pos++;
          } else {
            break;
          }
        }
        this.pos = pos;
        const segBytes = raw.subarray(start, pos);
        appendPiece(utf8Decoder.decode(segBytes), segBytes.byteLength);
      } else {
        const chLen = utf8CharWidth(b);
        if (chLen === null) {
          throw BundleError.malformedJson(
            this.pos,
            "invalid UTF-8 leading byte in JSON string",
          );
        }
        if (this.pos + chLen > n) {
          throw BundleError.malformedJson(
            this.pos,
            "truncated UTF-8 sequence in JSON string",
          );
        }
        const chunk = raw.subarray(this.pos, this.pos + chLen);
        let decoded: string;
        try {
          decoded = utf8Decoder.decode(chunk);
        } catch {
          throw BundleError.malformedJson(
            this.pos,
            "invalid UTF-8 sequence in JSON string",
          );
        }
        this.pos += chLen;
        appendPiece(decoded, chLen);
      }
    }

    throw BundleError.malformedJson(this.pos, "unterminated JSON string");
  }

  parseNumber(): number | bigint {
    const raw = this.raw;
    const n = this.n;
    const start = this.pos;
    if (this.pos < n && raw[this.pos] === 0x2d) {
      this.pos++;
    }
    if (this.pos >= n) {
      throw BundleError.malformedJson(start, "incomplete JSON number");
    }

    const b0 = raw[this.pos];
    if (b0 === 0x30) {
      this.pos++;
      if (this.pos < n && isAsciiDigit(raw[this.pos])) {
        throw BundleError.malformedJson(
          this.pos,
          "leading zeros are forbidden in JSON numbers",
        );
      }
    } else if (isAsciiDigit(b0)) {
      while (this.pos < n && isAsciiDigit(raw[this.pos])) {
        this.pos++;
      }
    } else {
      throw BundleError.malformedJson(this.pos, "invalid JSON number syntax");
    }

    let isFloat = false;
    if (this.pos < n && raw[this.pos] === 0x2e) {
      isFloat = true;
      this.pos++;
      if (this.pos >= n || !isAsciiDigit(raw[this.pos])) {
        throw BundleError.malformedJson(
          this.pos,
          "decimal point must be followed by digits",
        );
      }
      while (this.pos < n && isAsciiDigit(raw[this.pos])) {
        this.pos++;
      }
    }

    if (
      this.pos < n &&
      (raw[this.pos] === 0x65 || raw[this.pos] === 0x45)
    ) {
      isFloat = true;
      this.pos++;
      if (
        this.pos < n &&
        (raw[this.pos] === 0x2b || raw[this.pos] === 0x2d)
      ) {
        this.pos++;
      }
      if (this.pos >= n || !isAsciiDigit(raw[this.pos])) {
        throw BundleError.malformedJson(
          this.pos,
          "exponent must contain digits",
        );
      }
      while (this.pos < n && isAsciiDigit(raw[this.pos])) {
        this.pos++;
      }
    }

    const numBytes = raw.subarray(start, this.pos);
    if (numBytes.byteLength > MAX_JSON_NUMBER_BYTES) {
      throw BundleError.limitExceeded(
        "MAX_JSON_NUMBER_BYTES",
        numBytes.byteLength,
        MAX_JSON_NUMBER_BYTES,
      );
    }
    const numStr = utf8Decoder.decode(numBytes);

    if (!isFloat) {
      const iv = BigInt(numStr);
      if (
        iv >= BigInt(Number.MIN_SAFE_INTEGER) &&
        iv <= BigInt(Number.MAX_SAFE_INTEGER)
      ) {
        const num = Number(iv);
        return num === 0 ? 0 : num;
      }
      if (iv >= I64_MIN && iv <= U64_MAX) {
        return iv;
      }
    }

    const fv = Number(numStr);
    if (!Number.isFinite(fv)) {
      throw BundleError.invalidInput(
        "json_number",
        "non-finite JSON number (NaN/Inf/overflow) rejected",
      );
    }
    return fv === 0 ? 0 : fv;
  }
}

function attachValue(
  stack: ParseFrame[],
  root: JsonValue[],
  val: JsonValue,
  budget: WorkBudget,
): void {
  if (stack.length === 0) {
    root.push(val);
    return;
  }
  const top = stack[stack.length - 1];
  if (top.kind === "array") {
    if (top.items.length >= MAX_JSON_ARRAY_LEN) {
      throw BundleError.limitExceeded(
        "MAX_JSON_ARRAY_LEN",
        top.items.length + 1,
        MAX_JSON_ARRAY_LEN,
      );
    }
    budget.chargeAlloc(32);
    top.items.push(val);
    return;
  }
  const key = top.pendingKey;
  if (key === null) {
    throw BundleError.malformedJson(0, "missing object key before value");
  }
  top.pendingKey = null;
  if (top.mapping.size >= MAX_JSON_OBJECT_KEYS) {
    throw BundleError.limitExceeded(
      "MAX_JSON_OBJECT_KEYS",
      top.mapping.size + 1,
      MAX_JSON_OBJECT_KEYS,
    );
  }
  if (top.mapping.has(key)) {
    throw BundleError.duplicateKey(key);
  }
  budget.chargeAlloc(64);
  top.mapping.set(key, val);
}

/**
 * Parse RFC 8259 JSON bytes iteratively (`<= MAX_JSON_DEPTH = 32`).
 *
 * Objects are returned as `Map<string, JsonValue>` with keys sorted
 * lexicographically by UTF-8 byte order (`CWE-1321` safe).
 */
export function parseJsonBudgeted(
  data: Uint8Array,
  budget?: WorkBudget,
): JsonValue {
  const b = resolveWorkBudget(budget);
  b.charge(1);
  const raw = validateBytesInput(
    data,
    "json",
    MAX_MANIFEST_BYTES,
    "MAX_MANIFEST_BYTES",
  );
  if (raw.byteLength === 0) {
    throw BundleError.malformedJson(0, "empty JSON input");
  }
  const scanWork = Math.max(1, Math.ceil(raw.byteLength / 16));
  b.checkAvailable(scanWork, 0);
  b.charge(scanWork);

  const scanner = new JsonScanner(raw);
  const stack: ParseFrame[] = [];
  const root: JsonValue[] = [];
  let expectValue = true;

  while (true) {
    scanner.skipWs();
    if (expectValue) {
      if (scanner.pos >= scanner.n) {
        throw BundleError.malformedJson(
          scanner.pos,
          "unexpected end of JSON input",
        );
      }
      scanner.countToken(b);
      const ch = raw[scanner.pos];
      if (ch === 0x7b) {
        if (stack.length >= MAX_JSON_DEPTH) {
          throw BundleError.limitExceeded(
            "MAX_JSON_DEPTH",
            stack.length + 1,
            MAX_JSON_DEPTH,
          );
        }
        scanner.pos++;
        scanner.skipWs();
        if (scanner.pos < scanner.n && raw[scanner.pos] === 0x7d) {
          scanner.countToken(b);
          scanner.pos++;
          attachValue(stack, root, new Map<string, JsonValue>(), b);
          expectValue = false;
        } else {
          const key = scanner.parseString(b);
          scanner.skipWs();
          if (scanner.pos >= scanner.n || raw[scanner.pos] !== 0x3a) {
            throw BundleError.malformedJson(
              scanner.pos,
              "expected ':' after object key",
            );
          }
          scanner.pos++;
          stack.push({
            kind: "object",
            mapping: new Map<string, JsonValue>(),
            pendingKey: key,
          });
          expectValue = true;
        }
      } else if (ch === 0x5b) {
        if (stack.length >= MAX_JSON_DEPTH) {
          throw BundleError.limitExceeded(
            "MAX_JSON_DEPTH",
            stack.length + 1,
            MAX_JSON_DEPTH,
          );
        }
        scanner.pos++;
        scanner.skipWs();
        if (scanner.pos < scanner.n && raw[scanner.pos] === 0x5d) {
          scanner.countToken(b);
          scanner.pos++;
          attachValue(stack, root, [], b);
          expectValue = false;
        } else {
          stack.push({ kind: "array", items: [] });
          expectValue = true;
        }
      } else if (ch === 0x22) {
        const s = scanner.parseString(b);
        attachValue(stack, root, s, b);
        expectValue = false;
      } else if (ch === 0x74) {
        if (scanner.matchesAscii("true")) {
          scanner.pos += 4;
          attachValue(stack, root, true, b);
          expectValue = false;
        } else {
          throw BundleError.malformedJson(scanner.pos, "invalid literal");
        }
      } else if (ch === 0x66) {
        if (scanner.matchesAscii("false")) {
          scanner.pos += 5;
          attachValue(stack, root, false, b);
          expectValue = false;
        } else {
          throw BundleError.malformedJson(scanner.pos, "invalid literal");
        }
      } else if (ch === 0x6e) {
        if (scanner.matchesAscii("null")) {
          scanner.pos += 4;
          attachValue(stack, root, null, b);
          expectValue = false;
        } else {
          throw BundleError.malformedJson(scanner.pos, "invalid literal");
        }
      } else if (ch === 0x2d || isAsciiDigit(ch)) {
        const num = scanner.parseNumber();
        attachValue(stack, root, num, b);
        expectValue = false;
      } else {
        throw BundleError.malformedJson(
          scanner.pos,
          "unexpected character while expecting JSON value",
        );
      }
    } else if (stack.length > 0) {
      if (scanner.pos >= scanner.n) {
        throw BundleError.malformedJson(
          scanner.pos,
          "unterminated JSON container",
        );
      }
      const ch = raw[scanner.pos];
      const top = stack[stack.length - 1];
      if (top.kind === "array") {
        if (ch === 0x2c) {
          scanner.countToken(b);
          scanner.pos++;
          expectValue = true;
        } else if (ch === 0x5d) {
          scanner.countToken(b);
          scanner.pos++;
          const arrFrame = stack.pop() as ArrayFrame;
          attachValue(stack, root, arrFrame.items, b);
          expectValue = false;
        } else {
          throw BundleError.malformedJson(
            scanner.pos,
            "expected ',' or ']' in JSON array",
          );
        }
      } else {
        if (ch === 0x2c) {
          scanner.countToken(b);
          scanner.pos++;
          scanner.skipWs();
          const key = scanner.parseString(b);
          if (top.mapping.has(key)) {
            throw BundleError.duplicateKey(key);
          }
          scanner.skipWs();
          if (scanner.pos >= scanner.n || raw[scanner.pos] !== 0x3a) {
            throw BundleError.malformedJson(
              scanner.pos,
              "expected ':' after object key",
            );
          }
          scanner.pos++;
          top.pendingKey = key;
          expectValue = true;
        } else if (ch === 0x7d) {
          scanner.countToken(b);
          scanner.pos++;
          const objFrame = stack.pop() as ObjectFrame;
          attachValue(stack, root, sortJsonMapByUtf8(objFrame.mapping), b);
          expectValue = false;
        } else {
          throw BundleError.malformedJson(
            scanner.pos,
            "expected ',' or '}' in JSON object",
          );
        }
      }
    } else {
      scanner.skipWs();
      if (scanner.pos < scanner.n) {
        throw BundleError.malformedJson(
          scanner.pos,
          "trailing garbage after JSON root value",
        );
      }
      if (root.length === 0) {
        throw BundleError.malformedJson(scanner.pos, "missing JSON root value");
      }
      return root[0];
    }
  }
}

/** Escape a string into a quoted UTF-8 JSON string literal under `budget`. */
export function escapeJsonStrBytes(
  s: unknown,
  budget: WorkBudget,
): Uint8Array {
  if (typeof s !== "string") {
    throw BundleError.invalidInput(
      "json_string",
      `expected string, got ${safeFormatValue(s)}`,
    );
  }
  if (s.length > MAX_MANIFEST_BYTES) {
    throw BundleError.limitExceeded(
      "MAX_MANIFEST_BYTES",
      s.length,
      MAX_MANIFEST_BYTES,
    );
  }
  assertValidUnicodeScalars("json_string", s);
  const rawUtf8 = utf8Encoder.encode(s);
  if (rawUtf8.byteLength > MAX_JSON_STRING_BYTES) {
    throw BundleError.limitExceeded(
      "MAX_JSON_STRING_BYTES",
      rawUtf8.byteLength,
      MAX_JSON_STRING_BYTES,
    );
  }

  const out: number[] = [0x22];
  for (let i = 0; i < rawUtf8.byteLength; i++) {
    const b = rawUtf8[i];
    if (b === 0x22) {
      out.push(0x5c, 0x22);
    } else if (b === 0x5c) {
      out.push(0x5c, 0x5c);
    } else if (b === 0x08) {
      out.push(0x5c, 0x62);
    } else if (b === 0x0c) {
      out.push(0x5c, 0x66);
    } else if (b === 0x0a) {
      out.push(0x5c, 0x6e);
    } else if (b === 0x0d) {
      out.push(0x5c, 0x72);
    } else if (b === 0x09) {
      out.push(0x5c, 0x74);
    } else if (b < 0x20) {
      const hex = b.toString(16).padStart(4, "0");
      out.push(
        0x5c,
        0x75,
        hex.charCodeAt(0),
        hex.charCodeAt(1),
        hex.charCodeAt(2),
        hex.charCodeAt(3),
      );
    } else {
      out.push(b);
    }
    if (out.length + 1 > MAX_MANIFEST_BYTES) {
      throw BundleError.limitExceeded(
        "MAX_MANIFEST_BYTES",
        out.length + 1,
        MAX_MANIFEST_BYTES,
      );
    }
  }
  out.push(0x22);
  budget.chargeAlloc(out.length);
  return Uint8Array.from(out);
}

function appendOutBytes(
  chunks: Uint8Array[],
  totalBytes: number,
  chunk: Uint8Array,
  budget: WorkBudget,
): number {
  const nextLen = totalBytes + chunk.byteLength;
  if (nextLen > MAX_MANIFEST_BYTES) {
    throw BundleError.limitExceeded(
      "MAX_MANIFEST_BYTES",
      nextLen,
      MAX_MANIFEST_BYTES,
    );
  }
  budget.chargeAlloc(chunk.byteLength);
  chunks.push(chunk);
  return nextLen;
}

const mapSizeGetter = Object.getOwnPropertyDescriptor(
  Map.prototype,
  "size",
)?.get;
const mapEntriesMethod = Map.prototype.entries;

const BYTES_NULL = utf8Encoder.encode("null");
const BYTES_TRUE = utf8Encoder.encode("true");
const BYTES_FALSE = utf8Encoder.encode("false");
const BYTES_LBRACKET = utf8Encoder.encode("[");
const BYTES_RBRACKET = utf8Encoder.encode("]");
const BYTES_LBRACE = utf8Encoder.encode("{");
const BYTES_RBRACE = utf8Encoder.encode("}");
const BYTES_COMMA = utf8Encoder.encode(",");
const BYTES_COLON = utf8Encoder.encode(":");

type SerOp =
  | { readonly op: "val"; readonly payload: unknown; readonly depth: number }
  | { readonly op: "key"; readonly payload: string }
  | { readonly op: "raw"; readonly payload: Uint8Array };

/**
 * Serialize `value` into canonical compact deterministic UTF-8 JSON bytes.
 *
 * Uses an explicit heap stack (zero recursion, `<= MAX_JSON_DEPTH = 32`),
 * sorts object keys lexicographically by UTF-8 byte order, canonicalizes
 * `-0.0` to `0`, and rejects non-finite floats, sparse arrays, or invalid types.
 */
export function serializeCanonicalJsonBudgeted(
  value: unknown,
  budget?: WorkBudget,
): Uint8Array {
  const b = resolveWorkBudget(budget);
  const chunks: Uint8Array[] = [];
  let totalBytes = 0;
  const ops: SerOp[] = [{ op: "val", payload: value, depth: 0 }];

  while (ops.length > 0) {
    b.charge(1);
    const step = ops.pop()!;
    if (step.op === "raw") {
      totalBytes = appendOutBytes(chunks, totalBytes, step.payload, b);
    } else if (step.op === "key") {
      const encodedKey = escapeJsonStrBytes(step.payload, b);
      const nextLen = totalBytes + encodedKey.byteLength;
      if (nextLen > MAX_MANIFEST_BYTES) {
        throw BundleError.limitExceeded(
          "MAX_MANIFEST_BYTES",
          nextLen,
          MAX_MANIFEST_BYTES,
        );
      }
      chunks.push(encodedKey);
      totalBytes = nextLen;
    } else {
      const payload = step.payload;
      const depth = step.depth;
      if (payload === null) {
        totalBytes = appendOutBytes(chunks, totalBytes, BYTES_NULL, b);
      } else if (typeof payload === "boolean") {
        totalBytes = appendOutBytes(
          chunks,
          totalBytes,
          payload ? BYTES_TRUE : BYTES_FALSE,
          b,
        );
      } else if (typeof payload === "bigint") {
        if (payload < I64_MIN || payload > U64_MAX) {
          throw BundleError.invalidInput(
            "json_int",
            "integer outside signed 64-bit / unsigned 64-bit range",
          );
        }
        totalBytes = appendOutBytes(
          chunks,
          totalBytes,
          utf8Encoder.encode(payload.toString(10)),
          b,
        );
      } else if (typeof payload === "number") {
        if (!Number.isFinite(payload)) {
          throw BundleError.invalidInput(
            "json_float",
            "cannot serialize non-finite float",
          );
        }
        const clean = payload === 0 ? 0 : payload;
        totalBytes = appendOutBytes(
          chunks,
          totalBytes,
          utf8Encoder.encode(String(clean)),
          b,
        );
      } else if (typeof payload === "string") {
        const encodedStr = escapeJsonStrBytes(payload, b);
        const nextLen = totalBytes + encodedStr.byteLength;
        if (nextLen > MAX_MANIFEST_BYTES) {
          throw BundleError.limitExceeded(
            "MAX_MANIFEST_BYTES",
            nextLen,
            MAX_MANIFEST_BYTES,
          );
        }
        chunks.push(encodedStr);
        totalBytes = nextLen;
      } else if (Array.isArray(payload)) {
        if (depth + 1 > MAX_JSON_DEPTH) {
          throw BundleError.limitExceeded(
            "MAX_JSON_DEPTH",
            depth + 1,
            MAX_JSON_DEPTH,
          );
        }
        const arrLen = validateArrayHeader(
          payload,
          "json_array",
          MAX_JSON_ARRAY_LEN,
          "MAX_JSON_ARRAY_LEN",
        );
        const commaCount = arrLen > 1 ? arrLen - 1 : 0;
        b.checkAvailable(1 + arrLen + commaCount, 2 + commaCount);
        totalBytes = appendOutBytes(chunks, totalBytes, BYTES_LBRACKET, b);
        ops.push({ op: "raw", payload: BYTES_RBRACKET });
        for (let idx = arrLen - 1; idx >= 0; idx--) {
          if (!Object.prototype.hasOwnProperty.call(payload, idx)) {
            throw BundleError.invalidInput(
              "json_array",
              `sparse array hole at index ${idx}`,
            );
          }
          ops.push({ op: "val", payload: payload[idx], depth: depth + 1 });
          if (idx > 0) {
            ops.push({ op: "raw", payload: BYTES_COMMA });
          }
        }
      } else if (payload instanceof Map) {
        if (depth + 1 > MAX_JSON_DEPTH) {
          throw BundleError.limitExceeded(
            "MAX_JSON_DEPTH",
            depth + 1,
            MAX_JSON_DEPTH,
          );
        }
        let mapSize: number;
        try {
          if (Object.getPrototypeOf(payload) !== Map.prototype) {
            throw BundleError.invalidInput(
              "json_object",
              "Map must have Map.prototype",
            );
          }
          mapSize = mapSizeGetter?.call(payload) as number;
        } catch (err) {
          if (err instanceof BundleError) {
            throw err;
          }
          throw BundleError.invalidInput(
            "json_object",
            `invalid Map object ${safeFormatValue(payload)}`,
          );
        }
        if (mapSize > MAX_JSON_OBJECT_KEYS) {
          throw BundleError.limitExceeded(
            "MAX_JSON_OBJECT_KEYS",
            mapSize,
            MAX_JSON_OBJECT_KEYS,
          );
        }
        const commaCount = mapSize > 1 ? mapSize - 1 : 0;
        b.checkAvailable(1 + mapSize * 3 + commaCount, 2 + mapSize * 3 + commaCount);
        const keyed: [Uint8Array, string, unknown][] = [];
        for (const [k, v] of mapEntriesMethod.call(payload)) {
          if (typeof k !== "string") {
            throw BundleError.invalidInput(
              "json_key",
              `object keys must be string, got ${safeFormatValue(k)}`,
            );
          }
          assertValidUnicodeScalars("json_key", k);
          keyed.push([utf8Encoder.encode(k), k, v]);
        }
        keyed.sort((a, c) => compareUtf8Bytes(a[0], c[0]));
        totalBytes = appendOutBytes(chunks, totalBytes, BYTES_LBRACE, b);
        ops.push({ op: "raw", payload: BYTES_RBRACE });
        for (let idx = keyed.length - 1; idx >= 0; idx--) {
          ops.push({ op: "val", payload: keyed[idx][2], depth: depth + 1 });
          ops.push({ op: "raw", payload: BYTES_COLON });
          ops.push({ op: "key", payload: keyed[idx][1] });
          if (idx > 0) {
            ops.push({ op: "raw", payload: BYTES_COMMA });
          }
        }
      } else if (
        typeof payload === "object" &&
        payload !== null &&
        !ArrayBuffer.isView(payload)
      ) {
        const rec = assertPlainRecord(payload, "json_object");
        const keys = Object.keys(rec);
        if (depth + 1 > MAX_JSON_DEPTH) {
          throw BundleError.limitExceeded(
            "MAX_JSON_DEPTH",
            depth + 1,
            MAX_JSON_DEPTH,
          );
        }
        if (keys.length > MAX_JSON_OBJECT_KEYS) {
          throw BundleError.limitExceeded(
            "MAX_JSON_OBJECT_KEYS",
            keys.length,
            MAX_JSON_OBJECT_KEYS,
          );
        }
        const commaCount = keys.length > 1 ? keys.length - 1 : 0;
        b.checkAvailable(
          1 + keys.length * 3 + commaCount,
          2 + keys.length * 3 + commaCount,
        );
        const keyed: [Uint8Array, string, unknown][] = [];
        for (let i = 0; i < keys.length; i++) {
          const k = keys[i];
          assertValidUnicodeScalars("json_key", k);
          keyed.push([utf8Encoder.encode(k), k, readOwnProp(rec, k)]);
        }
        keyed.sort((a, c) => compareUtf8Bytes(a[0], c[0]));
        totalBytes = appendOutBytes(chunks, totalBytes, BYTES_LBRACE, b);
        ops.push({ op: "raw", payload: BYTES_RBRACE });
        for (let idx = keyed.length - 1; idx >= 0; idx--) {
          ops.push({ op: "val", payload: keyed[idx][2], depth: depth + 1 });
          ops.push({ op: "raw", payload: BYTES_COLON });
          ops.push({ op: "key", payload: keyed[idx][1] });
          if (idx > 0) {
            ops.push({ op: "raw", payload: BYTES_COMMA });
          }
        }
      } else {
        throw BundleError.invalidInput(
          "json_value",
          `unsupported JSON value ${safeFormatValue(payload)}`,
        );
      }
    }
  }

  const out = new Uint8Array(totalBytes);
  let offset = 0;
  for (let i = 0; i < chunks.length; i++) {
    out.set(chunks[i], offset);
    offset += chunks[i].byteLength;
  }
  return out;
}

/** Convenience helper to decode canonical JSON bytes to a UTF-8 string. */
export function canonicalJsonBytesToString(bytes: Uint8Array): string {
  return utf8DecodeStrict("json", bytes);
}
