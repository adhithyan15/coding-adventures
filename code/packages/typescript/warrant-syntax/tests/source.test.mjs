import assert from "node:assert/strict";
import { test } from "node:test";
import { runInNewContext } from "node:vm";
import {
  DEFAULT_SOURCE_LIMITS,
  SourceAdmissionError,
  SourceDocument,
} from "../dist/index.js";

const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

function expectRefusal(bytes, kind, range, limits = DEFAULT_SOURCE_LIMITS) {
  assert.throws(() => SourceDocument.admit(bytes, limits), (error) => {
    assert.ok(error instanceof SourceAdmissionError);
    assert.equal(error.code, "W0001");
    assert.equal(error.kind, kind);
    assert.deepEqual(error.range, range);
    return true;
  });
}

test("checks effective limits, byte size, and scan work before source contents", () => {
  const invalid = Uint8Array.of(0x00, 0xff);
  for (const [name, maximum] of Object.entries(DEFAULT_SOURCE_LIMITS)) {
    for (const value of [-1, NaN, 0.5, Infinity, maximum + 1]) {
      expectRefusal(invalid, "InvalidLimits", undefined, { ...DEFAULT_SOURCE_LIMITS, [name]: value });
    }
  }
  expectRefusal(invalid, "SourceBytes", undefined, { ...DEFAULT_SOURCE_LIMITS, maxSourceBytes: 1 });
  expectRefusal(invalid, "Work", undefined, { ...DEFAULT_SOURCE_LIMITS, maxScanWork: 5 });
  expectRefusal(invalid, "Utf8", [1, 2], { ...DEFAULT_SOURCE_LIMITS, maxScanWork: 6 });

  const source = encoder.encode("ab");
  assert.equal(SourceDocument.admit(source, {
    maxSourceBytes: 2, maxScanWork: 6, maxOwnedBytes: 18,
  }).normalizedLength, 2);
});

test("pins source refusal precedence and maximal invalid UTF-8 ranges", () => {
  const cases = [
    [[0xef, 0xbb, 0xbf, 0xff], "Utf8", [3, 4]],
    [[0xef, 0xbb, 0xbf, 0x00], "Bom", [0, 3]],
    [[0x00, 0x0d], "Nul", [0, 1]],
    [[0x0d, 0x00], "BareCr", [0, 1]],
    [[0x0d], "BareCr", [0, 1]],
    [[0xe2, 0x82], "Utf8", [0, 2]],
    [[0xe2, 0x82, 0x41], "Utf8", [0, 2]],
    [[0xed, 0xa0, 0x80], "Utf8", [0, 1]],
    [[0xf0, 0x9f, 0x98, 0x41], "Utf8", [0, 3]],
    [[0x41, 0xf0, 0x80], "Utf8", [1, 2]],
    [[0xf4, 0x90, 0x80, 0x80], "Utf8", [0, 1]],
  ];
  for (const [bytes, kind, span] of cases) {
    expectRefusal(Uint8Array.from(bytes), kind, span, { ...DEFAULT_SOURCE_LIMITS, maxOwnedBytes: 0 });
  }

  const input = encoder.encode("authored sample\0");
  assert.throws(() => SourceDocument.admit(input), (error) => {
    assert.equal(String(error), "SourceAdmissionError: W0001: source NUL forbidden");
    assert.doesNotMatch(error.stack, /authored sample/);
    return true;
  });
});

test("accounts for the snapshot, line offsets, and only a needed normalized buffer", () => {
  for (const [text, charge, aliases] of [["", 16, true], ["a\nb", 35, true], ["a\r\nb", 39, false]]) {
    const input = encoder.encode(text);
    const limits = { ...DEFAULT_SOURCE_LIMITS, maxOwnedBytes: charge - 1 };
    expectRefusal(input, "OwnedBytes", undefined, limits);
    const document = SourceDocument.admit(input, { ...limits, maxOwnedBytes: charge });
    assert.equal(document.ownedBufferBytes, charge);
    assert.equal(document.normalizationReusesOriginal, aliases);
    assert.equal(document.originalLength, input.length);
  }
});

test("snapshots only the input view and refuses a shared backing buffer", () => {
  const bytes = encoder.encode("xa\r\ny");
  const document = SourceDocument.admit(bytes.subarray(1, 4));
  bytes.fill(0);
  assert.deepEqual([document.originalByteAt(0), document.originalByteAt(1), document.originalByteAt(2)],
    [0x61, 0x0d, 0x0a]);
  assert.deepEqual([document.normalizedByteAt(0), document.normalizedByteAt(1)], [0x61, 0x0a]);
  assert.equal(document.originalByteAt(3), undefined);
  assert.equal(document.normalizedByteAt(-1), undefined);
  for (const offset of [1.5, "not an offset", NaN, undefined]) {
    assert.equal(document.originalByteAt(offset), undefined);
    assert.equal(document.normalizedByteAt(offset), undefined);
  }
  assert.throws(() => SourceDocument.admit(new Uint8Array(new SharedArrayBuffer(2))),
    { name: "TypeError", message: "Warrant source requires a non-shared byte view" });
});

test("constructs documents only through source admission", () => {
  assert.throws(() => Reflect.construct(SourceDocument, []),
    { name: "TypeError", message: "Use SourceDocument.admit for source bytes" });
});

test("accepts byte views from another realm and rejects other view types", () => {
  const bytes = runInNewContext("Uint8Array.of(0x61, 0x0a)");
  const document = SourceDocument.admit(bytes);
  assert.equal(document.normalizedByteAt(0), 0x61);
  assert.equal(document.normalizedLength, 2);
  for (const input of [Uint16Array.of(0x61), new DataView(new ArrayBuffer(2)), [0x61]]) {
    assert.throws(() => SourceDocument.admit(input),
      { name: "TypeError", message: "Warrant source requires a non-shared byte view" });
  }
});

test("maps mixed line endings, Unicode scalars, and trailing EOF to raw byte columns", () => {
  const document = SourceDocument.admit(encoder.encode("é\r\n🙂\n\r\n"));
  const spans = [
    [2, 3, { byteOffset: 2, line: 1, byteColumn: 3 }, { byteOffset: 4, line: 2, byteColumn: 1 }],
    [3, 7, { byteOffset: 4, line: 2, byteColumn: 1 }, { byteOffset: 8, line: 2, byteColumn: 5 }],
    [8, 9, { byteOffset: 9, line: 3, byteColumn: 1 }, { byteOffset: 11, line: 4, byteColumn: 1 }],
  ];
  for (const [start, end, rawStart, rawEnd] of spans) {
    assert.deepEqual(document.originalSpan(start, end), { start: rawStart, end: rawEnd });
  }
  const eof = { byteOffset: 11, line: 4, byteColumn: 1 };
  assert.deepEqual(document.originalSpan(9, 9), { start: eof, end: eof });
  for (const [start, end] of [[1, 2], [4, 7], [3, 5], [7, 2], [-1, 0], [0, 10], [1.5, 2], [NaN, 2]]) {
    assert.equal(document.originalSpan(start, end), undefined);
  }
});

test("agrees with fatal decoding at UTF-8 boundaries for a deterministic byte corpus", () => {
  const boundaries = [0x41, 0x7f, 0x80, 0x8f, 0x90, 0x9f, 0xa0, 0xbf, 0xc0, 0xc1, 0xc2, 0xdf,
    0xe0, 0xe1, 0xec, 0xed, 0xee, 0xef, 0xf0, 0xf1, 0xf3, 0xf4, 0xf5, 0xff];
  for (const first of boundaries) {
    for (const second of boundaries) {
      for (const third of boundaries) {
        const source = Uint8Array.of(first, second, third);
        let valid = true;
        try {
          decoder.decode(source);
        } catch {
          valid = false;
        }
        if (valid) {
          assert.equal(SourceDocument.admit(source).originalLength, source.length);
        } else {
          assert.throws(() => SourceDocument.admit(source), (error) => error.kind === "Utf8");
        }
      }
    }
  }
  for (const text of ["\u{10000}", "\u{10ffff}", "x\uFEFF\u2028\u2029"]) {
    const source = encoder.encode(text);
    const doc = SourceDocument.admit(source);
    assert.equal(doc.originalLength, source.length);
    assert.equal(doc.originalSpan(0, source.length).end.line, 1);
  }
});

test("maps every scalar boundary in mixed sources against independently encoded prefixes", () => {
  const segments = ["", "ab", "é", "🙂", "\n", "\r\n", "\u2028"];
  for (const first of segments) {
    for (const middle of segments) {
      for (const last of segments) {
        const text = first + middle + last;
        const original = encoder.encode(text);
        const normalized = encoder.encode(text.replaceAll("\r\n", "\n"));
        const document = SourceDocument.admit(original);
        assert.deepEqual(normalized, Uint8Array.from(normalized, (_, i) => document.normalizedByteAt(i)));
        for (const match of text.matchAll(/\r\n|./gsu)) {
          const rawPrefix = text.slice(0, match.index + match[0].length);
          const lines = rawPrefix.split("\n");
          const start = encoder.encode(rawPrefix.replaceAll("\r\n", "\n")).length;
          assert.deepEqual(document.originalSpan(start, start).start, {
            byteOffset: encoder.encode(rawPrefix).length,
            line: lines.length,
            byteColumn: encoder.encode(lines.at(-1)).length + 1,
          });
        }
      }
    }
  }
});

test("admits exactly the source ceiling and refuses one byte beyond it", () => {
  const { maxSourceBytes } = DEFAULT_SOURCE_LIMITS;
  const source = new Uint8Array(maxSourceBytes + 1).fill(0x0a);
  assert.equal(SourceDocument.admit(source.subarray(0, maxSourceBytes)).normalizedLength, maxSourceBytes);
  expectRefusal(source, "SourceBytes", undefined);
});

test("decodes only complete scalars from the normalized source snapshot", () => {
  const original = encoder.encode("Aé\r\n雪𐐀");
  const document = SourceDocument.admit(original);
  original.fill(0xff);
  assert.equal(document.normalizedText([0, document.normalizedLength]), "Aé\n雪𐐀");
  assert.equal(document.normalizedText([1, 3]), "é");
  assert.equal(document.normalizedText([4, 7]), "雪");
  assert.equal(document.normalizedText([7, 11]), "𐐀");
  assert.equal(document.normalizedText([11, 11]), "");
  for (const range of [[-1, 0], [2, 3], [4, 6], [8, 11], [3, 1], [0, 12], [0.5, 1]]) {
    assert.equal(document.normalizedText(range), undefined, String(range));
  }
});
