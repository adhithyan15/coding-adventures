/**
 * Warrant source admission (VER04a).
 *
 * The scanner reads normalized bytes. Diagnostics point back to the original
 * bytes. Both views share the same coordinates within a line. A CR removed
 * from a CRLF pair only changes the offset at the start of the next line.
 */

export interface SourceLimits {
  readonly maxSourceBytes: number;
  readonly maxOwnedBytes: number;
  readonly maxScanWork: number;
}

const SOURCE_CEILING = 1024 * 1024;
const CR = 0x0d;
const LF = 0x0a;
const LINE_RECORD_BYTES = 2 * Float64Array.BYTES_PER_ELEMENT;
const ADMITTED = Symbol("admitted Warrant source");

export const DEFAULT_SOURCE_LIMITS: SourceLimits = Object.freeze({
  maxSourceBytes: SOURCE_CEILING,
  maxOwnedBytes: 64 * 1024 * 1024,
  maxScanWork: 3 * SOURCE_CEILING,
});

const SOURCE_MESSAGES = {
  InvalidLimits: "invalid source limits",
  SourceBytes: "source byte limit",
  Work: "source scan work limit",
  OwnedBytes: "source buffer capacity limit",
  Allocation: "source buffer allocation failed",
  Utf8: "invalid UTF-8",
  Bom: "source BOM forbidden",
  Nul: "source NUL forbidden",
  BareCr: "bare CR forbidden",
} as const;

export type SourceErrorKind = keyof typeof SOURCE_MESSAGES;
export type ByteRange = readonly [start: number, end: number];

export class SourceAdmissionError extends Error {
  readonly code = "W0001";
  readonly kind: SourceErrorKind;
  readonly range?: ByteRange;

  constructor(kind: SourceErrorKind, range?: ByteRange) {
    super(`W0001: ${SOURCE_MESSAGES[kind]}`);
    this.name = "SourceAdmissionError";
    this.kind = kind;
    this.range = range;
  }
}

export interface OriginalPosition {
  readonly byteOffset: number;
  readonly line: number;
  readonly byteColumn: number;
}

export interface OriginalSpan {
  readonly start: OriginalPosition;
  readonly end: OriginalPosition;
}

// Read the typed array's internal view and backing-store data. These getters
// work across realms and do not consult properties on the input object.
const typedArrayPrototype: object = Object.getPrototypeOf(Uint8Array.prototype);
const typedArrayTag = Object.getOwnPropertyDescriptor(typedArrayPrototype, Symbol.toStringTag)!.get!;
const typedArrayBuffer = Object.getOwnPropertyDescriptor(typedArrayPrototype, "buffer")!.get!;
const typedArrayLength = Object.getOwnPropertyDescriptor(typedArrayPrototype, "length")!.get!;
const arrayBufferLength = Object.getOwnPropertyDescriptor(ArrayBuffer.prototype, "byteLength")!.get!;

function withinLimit(value: number, ceiling: number): boolean {
  return Number.isSafeInteger(value) && value >= 0 && value <= ceiling;
}

/** Validate UTF-8 without allocating a decoded string or exposing its contents. */
function checkUtf8(source: Uint8Array<ArrayBuffer>, length: number): void {
  let start = 0;
  while (start < length) {
    const first = source[start];
    if (first <= 0x7f) {
      start++;
      continue;
    }
    if (first < 0xc2 || first > 0xf4) {
      throw new SourceAdmissionError("Utf8", [start, start + 1]);
    }

    // All continuation bytes are in 80..BF. Four lead bytes narrow the second
    // byte to exclude overlong forms, surrogates, and values beyond U+10FFFF.
    let width = 2;
    if (first >= 0xf0) width = 4;
    else if (first >= 0xe0) width = 3;
    let lower = 0x80;
    let upper = 0xbf;
    switch (first) {
      case 0xe0:
        lower = 0xa0;
        break;
      case 0xed:
        upper = 0x9f;
        break;
      case 0xf0:
        lower = 0x90;
        break;
      case 0xf4:
        upper = 0x8f;
        break;
    }

    for (let offset = start + 1; offset < start + width; offset++) {
      const continuation = source[offset];
      if (offset >= length || continuation < lower || continuation > upper) {
        // Match the reference's maximal subpart: include only the valid
        // prefix of this malformed sequence, up to the first bad byte or EOF.
        throw new SourceAdmissionError("Utf8", [start, offset]);
      }
      lower = 0x80;
      upper = 0xbf;
    }
    start += width;
  }
}

/** An owned, immutable byte snapshot and its normalized-to-original index. */
export class SourceDocument {
  readonly #original: Uint8Array<ArrayBuffer>;
  readonly #normalized: Uint8Array<ArrayBuffer>;
  readonly #lineStarts: Float64Array<ArrayBuffer>;

  private constructor(
    admitted: typeof ADMITTED,
    original: Uint8Array<ArrayBuffer>,
    normalized: Uint8Array<ArrayBuffer>,
    lineStarts: Float64Array<ArrayBuffer>,
  ) {
    if (admitted !== ADMITTED) throw new TypeError("Use SourceDocument.admit for source bytes");
    this.#original = original;
    this.#normalized = normalized;
    this.#lineStarts = lineStarts;
    Object.freeze(this);
  }

  static admit(source: Uint8Array<ArrayBuffer>, limits: SourceLimits = DEFAULT_SOURCE_LIMITS): SourceDocument {
    const { maxSourceBytes, maxOwnedBytes, maxScanWork } = limits;
    if (!withinLimit(maxSourceBytes, DEFAULT_SOURCE_LIMITS.maxSourceBytes)
      || !withinLimit(maxOwnedBytes, DEFAULT_SOURCE_LIMITS.maxOwnedBytes)
      || !withinLimit(maxScanWork, DEFAULT_SOURCE_LIMITS.maxScanWork)) {
      throw new SourceAdmissionError("InvalidLimits");
    }
    if (typedArrayTag.call(source) !== "Uint8Array") {
      throw new TypeError("Warrant source requires a non-shared byte view");
    }
    try {
      arrayBufferLength.call(typedArrayBuffer.call(source));
    } catch {
      throw new TypeError("Warrant source requires a non-shared byte view");
    }
    const length: number = typedArrayLength.call(source);
    if (length > maxSourceBytes) throw new SourceAdmissionError("SourceBytes");
    if (3 * length > maxScanWork) throw new SourceAdmissionError("Work");
    checkUtf8(source, length);
    if (source[0] === 0xef && source[1] === 0xbb && source[2] === 0xbf) {
      throw new SourceAdmissionError("Bom", [0, 3]);
    }

    // Scan once for structural refusals and the exact size of every owned
    // buffer. The caller keeps its input view. No document allocation happens
    // until every source and buffer limit has been checked.
    let lineCount = 1;
    let removedCr = 0;
    for (let i = 0; i < length; i++) {
      const byte = source[i];
      if (byte === 0) throw new SourceAdmissionError("Nul", [i, i + 1]);
      if (byte === CR) {
        if (source[i + 1] !== LF) throw new SourceAdmissionError("BareCr", [i, i + 1]);
        removedCr++;
      }
      if (byte === LF) lineCount++;
    }
    const foldedLength = removedCr === 0 ? 0 : length - removedCr;
    if (length + foldedLength + lineCount * LINE_RECORD_BYTES > maxOwnedBytes) {
      throw new SourceAdmissionError("OwnedBytes");
    }

    let original: Uint8Array<ArrayBuffer>;
    let normalized: Uint8Array<ArrayBuffer>;
    let lineStarts: Float64Array<ArrayBuffer>;
    try {
      original = new Uint8Array(length);
      normalized = removedCr === 0 ? original : new Uint8Array(foldedLength);
      lineStarts = new Float64Array(lineCount * 2);
    } catch {
      throw new SourceAdmissionError("Allocation");
    }

    // Copy the input, fold CRLF, and write line boundary pairs in the final
    // scan. The zero-filled first pair already describes the first line.
    let removedSoFar = 0;
    let lineIndex = 2;
    for (let i = 0; i < length; i++) {
      const byte = source[i];
      original[i] = byte;
      if (byte === CR) {
        removedSoFar++;
        continue;
      }
      if (normalized !== original) normalized[i - removedSoFar] = byte;
      if (byte === LF) {
        lineStarts[lineIndex] = i + 1;
        lineStarts[lineIndex + 1] = i + 1 - removedSoFar;
        lineIndex += 2;
      }
    }
    return new SourceDocument(ADMITTED, original, normalized, lineStarts);
  }

  get originalLength(): number { return this.#original.length; }
  get normalizedLength(): number { return this.#normalized.length; }
  get normalizationReusesOriginal(): boolean { return this.#original === this.#normalized; }

  get ownedBufferBytes(): number {
    return this.#original.byteLength + this.#lineStarts.byteLength
      + (this.normalizationReusesOriginal ? 0 : this.#normalized.byteLength);
  }

  originalByteAt(offset: number): number | undefined {
    return Number.isInteger(offset) ? this.#original[offset] : undefined;
  }

  normalizedByteAt(offset: number): number | undefined {
    return Number.isInteger(offset) ? this.#normalized[offset] : undefined;
  }

  originalSpan(start: number, end: number): OriginalSpan | undefined {
    if (start > end || !this.#isBoundary(start) || !this.#isBoundary(end)) return undefined;
    return { start: this.#position(start), end: this.#position(end) };
  }

  /** Decode a normalized byte range on UTF-8 code point boundaries. */
  normalizedText([start, end]: ByteRange): string | undefined {
    if (start > end || !this.#isBoundary(start) || !this.#isBoundary(end)) return undefined;
    let text = "";
    for (let offset = start; offset < end;) {
      const first = this.#normalized[offset++];
      if (first < 0x80) {
        text += String.fromCharCode(first);
        continue;
      }
      // Admission checked the code units and these endpoints cannot cut a scalar.
      const width = first < 0xe0 ? 2 : first < 0xf0 ? 3 : 4;
      let scalar = first & (0x7f >> width);
      for (let read = 1; read < width; read++) scalar = (scalar << 6) | (this.#normalized[offset++] & 0x3f);
      text += String.fromCodePoint(scalar);
    }
    return text;
  }

  #isBoundary(offset: number): boolean {
    return Number.isInteger(offset) && offset >= 0 && offset <= this.#normalized.length
      && (offset === this.#normalized.length || (this.#normalized[offset] & 0xc0) !== 0x80);
  }

  #position(offset: number): OriginalPosition {
    // Search for the last normalized line start at or before the offset.
    // In particular, the boundary after a folded newline selects the next
    // original line and therefore includes the removed CR in its raw offset.
    let line = 0;
    let high = this.#lineStarts.length / 2;
    while (line + 1 < high) {
      const middle = Math.floor((line + high) / 2);
      if (offset >= this.#lineStarts[middle * 2 + 1]) line = middle;
      else high = middle;
    }
    const column = offset - this.#lineStarts[line * 2 + 1];
    return {
      byteOffset: this.#lineStarts[line * 2] + column,
      line: line + 1,
      byteColumn: column + 1,
    };
  }
}
