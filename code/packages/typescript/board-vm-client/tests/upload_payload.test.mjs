import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import test from "node:test";
import {
  BoardVmError,
  MAX_FRAME_PAYLOAD,
  decodeProgramBegin,
  decodeProgramChunk,
  decodeProgramEnd,
  encodeProgramBegin,
  encodeProgramChunk,
  encodeProgramEnd,
  maxProgramChunkBytes,
} from "../dist/index.js";

const fixturePath = fileURLToPath(new URL("../../../../fixtures/board-vm/protocol/v1/frames.tsv", import.meta.url));
const programRows = [
  "PROGRAM_BEGIN_V1", "PROGRAM_BEGIN_TRUNCATED", "PROGRAM_BEGIN_UNSUPPORTED_FORMAT", "PROGRAM_BEGIN_TRAILING",
  "PROGRAM_CHUNK_V1", "PROGRAM_CHUNK_TRUNCATED", "PROGRAM_CHUNK_TRUNCATED_LENGTH", "PROGRAM_CHUNK_TRAILING",
  "PROGRAM_END_V1", "PROGRAM_END_TRUNCATED", "PROGRAM_END_TRAILING",
];

function fromHex(hex) {
  if (hex === "-") return new Uint8Array();
  return Uint8Array.from(hex.match(/../gu) ?? [], (byte) => Number.parseInt(byte, 16));
}

function hex(bytes) {
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

function assertError(operation, code, detail, label = code) {
  try {
    operation();
  } catch (error) {
    assert.ok(error instanceof BoardVmError, `${label}: expected BoardVmError`);
    assert.equal(error.code, code, `${label}: expected ${code}`);
    if (detail !== undefined) assert.equal(error.detail, detail, `${label}: error detail`);
    return;
  }
  assert.fail(`${label}: expected ${code} refusal`);
}

test("BVM09 PROGRAM payload rows match independent fields, bytes, and errors", async (t) => {
  const text = await readFile(fixturePath, "utf8");
  assert.equal(text.charCodeAt(0), "#".charCodeAt(0), "BVM09 fixture has no BOM");
  assert.ok(!text.includes("\r"), "BVM09 fixture uses LF");
  const lines = text.trimEnd().split("\n");
  assert.equal(lines[0], "# bvm-protocol-corpus-v1");
  assert.equal(lines[1], "id\toperation\tinput_hex\texpected");
  const rows = lines.slice(2).filter((line) => line && !line.startsWith("#")).map((line) => {
    const fields = line.split("\t");
    assert.equal(fields.length, 4);
    return { id: fields[0], operation: fields[1], inputHex: fields[2], expected: fields[3] };
  }).filter((row) => row.operation.startsWith("program_"));
  assert.deepEqual(rows.map((row) => row.id), programRows);
  for (const row of rows) await t.test(row.id, () => checkCorpusRow(row));
});

function checkCorpusRow(row) {
  const input = fromHex(row.inputHex);
  const [expectedOperation, ...fields] = row.expected.split(/[=,]/u);
  if (row.expected.startsWith("error=")) {
    assert.equal(expectedOperation, "error", `${row.id} error tag`);
    const [, category, number] = row.expected.match(/^error=([^:]+)(?::(\d+))?$/u) ?? [];
    const code = ({ input_too_short: "InputTooShort", truncated_uleb: "TruncatedUleb", uleb_overflow: "UlebOverflow", trailing_bytes: "TrailingBytes", unsupported_value: "UnsupportedValue" })[category];
    assert.ok(code, `unexpected fixture error ${category}`);
    const decoder = row.operation === "program_begin" ? decodeProgramBegin : row.operation === "program_chunk" ? decodeProgramChunk : decodeProgramEnd;
    assertError(() => decoder(input), code, number === undefined ? undefined : Number(number), row.id);
    return;
  }
  assert.equal(expectedOperation, row.operation, `${row.id} operation tag`);
  let expected;
  let encoded;
  if (row.operation === "program_begin") {
    assert.equal(fields.length, 4, `${row.id} field count`);
    expected = { programId: Number(fields[0]), format: Number(fields[1]), totalLen: Number(fields[2]), programCrc32: Number(fields[3]) };
    assert.deepEqual(decodeProgramBegin(input), expected);
    encoded = encodeProgramBegin(expected);
  } else if (row.operation === "program_chunk") {
    assert.equal(fields.length, 3, `${row.id} field count`);
    expected = { programId: Number(fields[0]), offset: Number(fields[1]), bytes: fromHex(fields[2]) };
    assert.deepEqual(decodeProgramChunk(input), expected);
    encoded = encodeProgramChunk(expected);
  } else {
    assert.equal(fields.length, 1, `${row.id} field count`);
    expected = { programId: Number(fields[0]) };
    assert.deepEqual(decodeProgramEnd(input), expected);
    encoded = encodeProgramEnd(expected);
  }
  assert.deepEqual(encoded, input, `${row.id} expected-value encoding`);
}

test("PROGRAM_BEGIN rejects unsupported format 2", () => {
  assertError(() => decodeProgramBegin(fromHex("0700020010000000000000")), "UnsupportedValue", 2, "UnsupportedValue format byte 2");
  assertError(() => encodeProgramBegin({ programId: 7, format: "1", totalLen: 0, programCrc32: 0 }), "InvalidField", undefined, "format must be a u8");
  assertError(() => encodeProgramBegin({ programId: 7, format: 2, totalLen: 0, programCrc32: 0 }), "UnsupportedValue", 2, "UnsupportedValue encoder format byte 2");
});

test("PROGRAM_BEGIN rejects trailing bytes", () => {
  assertError(() => decodeProgramBegin(fromHex("07000100100000efbeadde00")), "TrailingBytes", undefined, "BEGIN TrailingBytes");
});

test("PROGRAM_CHUNK rejects trailing bytes", () => {
  assertError(() => decodeProgramChunk(fromHex("0700000000000000")), "TrailingBytes", undefined, "CHUNK TrailingBytes");
});

test("PROGRAM_END rejects trailing bytes", () => {
  assertError(() => decodeProgramEnd(fromHex("070000")), "TrailingBytes", undefined, "END TrailingBytes");
});

test("PROGRAM_CHUNK enforces exact payload ceiling before copying", () => {
  const exact = new Uint8Array(127);
  assert.equal(encodeProgramChunk({ programId: 7, offset: 0, bytes: exact }, 135).length, 134, "M=135 leaves one byte unused at the n=127 boundary");
  let rejected = false;
  try { encodeProgramChunk({ programId: 7, offset: 0, bytes: new Uint8Array(128) }, 135); }
  catch (error) { assert.ok(error instanceof BoardVmError); assert.equal(error.code, "PayloadTooLarge"); rejected = true; }
  assert.equal(rejected, true, "M=135 one-over case must be rejected");
  assert.equal(encodeProgramChunk({ programId: 7, offset: 0, bytes: new Uint8Array(127) }, 134).length, 134);
});

test("PROGRAM_CHUNK decoder returns owned bytes", () => {
  const sourceBytes = new Uint8Array([0xaa]);
  const encodedBeforeMutation = encodeProgramChunk({ programId: 7, offset: 0, bytes: sourceBytes });
  sourceBytes[0] = 0xbb;
  assert.equal(encodedBeforeMutation[7], 0xaa, "encoder output must not alias caller bytes");
  const input = fromHex("07008000000001aa");
  const chunk = decodeProgramChunk(input);
  input[input.length - 1] = 0xbb;
  assert.deepEqual(chunk.bytes, fromHex("aa"), "decoded chunk must be independent of caller input");
  chunk.bytes[0] = 0xcc;
  assert.equal(input[input.length - 1], 0xbb, "returned bytes must be owned");
});

test("PROGRAM_CHUNK input rejects Proxies and accessor records without invoking hooks", () => {
  let traps = 0;
  const proxy = new Proxy(new Uint8Array([0xaa]), { get() { traps += 1; throw new Error("unexpected get trap"); } });
  assertError(() => encodeProgramChunk({ programId: 7, offset: 0, bytes: proxy }), "InvalidField", undefined, "typed-array Proxy refusal");
  let getterCalls = 0;
  const accessorRecord = { programId: 7, offset: 0 };
  Object.defineProperty(accessorRecord, "bytes", { enumerable: true, get() { getterCalls += 1; return new Uint8Array(); } });
  assertError(() => encodeProgramChunk(accessorRecord), "InvalidField", undefined, "chunk accessor refusal");
  assert.equal(traps, 0, "typed-array Proxy must be refused before property access");
  assert.equal(getterCalls, 0, "accessor record must be refused without invoking getter");
  let subclassHooks = 0;
  class HookedBytes extends Uint8Array {
    get length() { subclassHooks += 1; throw new Error("length getter invoked"); }
    [Symbol.iterator]() { subclassHooks += 1; throw new Error("iterator invoked"); }
  }
  const hooked = new HookedBytes(1);
  Uint8Array.prototype.set.call(hooked, [0xaa]);
  const encoded = encodeProgramChunk({ programId: 7, offset: 0, bytes: hooked });
  assert.deepEqual(encoded, fromHex("07000000000001aa"));
  assert.equal(subclassHooks, 0, "typed-array subclass getters and iterators must not run");
});

test("PROGRAM payload codecs preserve literal u16 and u32 boundaries", () => {
  assert.deepEqual(encodeProgramBegin({ programId: 0x1234, format: 1, totalLen: 36, programCrc32: 0xbad6949e }), fromHex("341201240000009e94d6ba"));
  assert.deepEqual(encodeProgramChunk({ programId: 0x1234, offset: 0, bytes: fromHex("aabb") }), fromHex("34120000000002aabb"));
  assert.deepEqual(encodeProgramEnd({ programId: 0x1234 }), fromHex("3412"));
  assert.deepEqual(encodeProgramBegin({ programId: 1, format: 1, totalLen: 1, programCrc32: 1 }), fromHex("0100010100000001000000"));
  assert.deepEqual(encodeProgramBegin({ programId: 0x7fff, format: 1, totalLen: 0x7fff_ffff, programCrc32: 0x7fff_ffff }), fromHex("ff7f01ffffff7fffffff7f"));
  const allMax = { programId: 0xffff, format: 1, totalLen: 0xffff_ffff, programCrc32: 0xffff_ffff };
  assert.deepEqual(encodeProgramBegin(allMax), fromHex("ffff01ffffffffffffffff"));
  assert.deepEqual(decodeProgramBegin(encodeProgramBegin(allMax)), allMax);
  assert.deepEqual(encodeProgramEnd({ programId: 0 }), fromHex("0000"));
  assert.deepEqual(decodeProgramEnd(fromHex("ffff")), { programId: 0xffff });
  assert.deepEqual(encodeProgramChunk({ programId: 0, offset: 1, bytes: new Uint8Array() }), fromHex("00000100000000"));
  assert.deepEqual(encodeProgramChunk({ programId: 0xffff, offset: 0x7fff_ffff, bytes: new Uint8Array([0xaa]) }), fromHex("ffffffffff7f01aa"));
  assert.deepEqual(encodeProgramChunk({ programId: 0xffff, offset: 0xffff_ffff, bytes: new Uint8Array([0xaa]) }), fromHex("ffffffffffff01aa"));
  assertError(() => encodeProgramEnd({ programId: -1 }), "InvalidField", undefined, "programId below u16");
  assertError(() => encodeProgramEnd({ programId: 0x1_0000 }), "InvalidField", undefined, "programId above u16");
  assertError(() => encodeProgramBegin({ programId: 0, format: 1, totalLen: -1, programCrc32: 0 }), "InvalidField", undefined, "totalLen below u32");
  assertError(() => encodeProgramBegin({ programId: 0, format: 1, totalLen: 0x1_0000_0000, programCrc32: 0 }), "InvalidField", undefined, "totalLen above u32");
});

test("PROGRAM_BEGIN and END honor exact payload bounds", () => {
  const begin = { programId: 0x1234, format: 1, totalLen: 36, programCrc32: 0xbad6949e };
  assert.equal(encodeProgramBegin(begin, 11).length, 11, "BEGIN M=11 exact fit");
  assertError(() => encodeProgramBegin(begin, 10), "PayloadTooLarge", undefined, "BEGIN M=10 one-under");
  assert.deepEqual(decodeProgramBegin(encodeProgramBegin(begin), 11), begin);
  assert.deepEqual(encodeProgramEnd({ programId: 0x1234 }, 2), fromHex("3412"), "END M=2 exact fit");
  assertError(() => encodeProgramEnd({ programId: 0x1234 }, 1), "PayloadTooLarge", undefined, "END M=1 one-under");
});

test("PROGRAM_CHUNK accepts valid nonminimal ULEB and encodes shortest form", () => {
  const decoded = decodeProgramChunk(fromHex("0700800000008100aa"));
  assert.deepEqual(decoded, { programId: 7, offset: 128, bytes: fromHex("aa") });
  assert.deepEqual(encodeProgramChunk(decoded), fromHex("07008000000001aa"));
});

test("PROGRAM_CHUNK rejects truncated and overflowing ULEB lengths", () => {
  assertError(() => decodeProgramChunk(fromHex("07000000000080")), "TruncatedUleb", undefined, "truncated chunk ULEB");
  assertError(() => decodeProgramChunk(fromHex("070000000000ffffffff1f")), "UlebOverflow", undefined, "overflowing chunk ULEB");
});

test("PROGRAM_CHUNK emits literal ULEB boundary prefixes", () => {
  const cases = [[127, "7f"], [128, "8001"], [16383, "ff7f"], [16384, "808001"]];
  for (const [length, prefix] of cases) {
    const bytes = new Uint8Array(length);
    const encoded = encodeProgramChunk({ programId: 0x1234, offset: 0, bytes }, 65535);
    assert.equal(hex(encoded.slice(6, 6 + fromHex(prefix).length)), prefix, `length=${length} prefix`);
    assert.deepEqual(decodeProgramChunk(encoded, 65535), { programId: 0x1234, offset: 0, bytes });
  }
});

test("maxProgramChunkBytes matches independent exhaustive ULEB bounds", () => {
  const ranges = [[0, 0x7f, 1], [0x80, 0x3fff, 2], [0x4000, 0x1f_ffff, 3], [0x20_0000, 0x0fff_ffff, 4], [0x1000_0000, 0xffff_ffff, 5]];
  for (let maxPayload = 1; maxPayload <= 0xffff; maxPayload += 1) {
    let expected;
    for (const [low, high, prefixBytes] of ranges) {
      const candidate = Math.min(high, maxPayload - 6 - prefixBytes);
      if (candidate >= low) expected = expected === undefined ? candidate : Math.max(expected, candidate);
    }
    assert.equal(maxProgramChunkBytes(maxPayload), expected, `M=${maxPayload}`);
  }
  assert.equal(maxProgramChunkBytes(), 4088, "default frame payload M=4096");
  assertError(() => maxProgramChunkBytes(0), "InvalidField", undefined, "sizing M below valid frame range");
  assertError(() => maxProgramChunkBytes(0x1_0000), "InvalidField", undefined, "sizing M above u16 payload range");
  assert.equal(maxProgramChunkBytes(MAX_FRAME_PAYLOAD), 65526, "standalone u16 payload M=65535");
});

test("PROGRAM_CHUNK fits the 65535-byte standalone payload cap", () => {
  const bytes = new Uint8Array(65526);
  assert.equal(encodeProgramChunk({ programId: 0xffff, offset: 0xffff_ffff, bytes }, 65535).length, 65535);
  assertError(() => encodeProgramChunk({ programId: 0xffff, offset: 0xffff_ffff, bytes: new Uint8Array(65527) }, 65535), "PayloadTooLarge", undefined, "standalone M=65535 one-over");
});
test("PROGRAM_CHUNK rejects oversized input before private copy", () => {
  const NativeUint8Array = globalThis.Uint8Array;
  const calibrationBytes = new NativeUint8Array(17);
  const oversizedBytes = new NativeUint8Array(0x20_0000);
  const calibrationInput = { programId: 0x1234, offset: 0, bytes: calibrationBytes };
  const oversizedInput = { programId: 0x1234, offset: 0, bytes: oversizedBytes };
  let calibrationCopies = 0;
  let oversizedCopies = 0;
  let calibrationOutput;
  let oversizedError;
  // Count only one-number-argument constructors matching an input copy; exclude backing-buffer views and other allocations.
  globalThis.Uint8Array = new Proxy(NativeUint8Array, {
    construct(target, args) {
      if (args.length === 1 && args[0] === 17) calibrationCopies += 1;
      if (args.length === 1 && args[0] === 0x20_0000) oversizedCopies += 1;
      return Reflect.construct(target, args, target);
    },
  });
  try {
    calibrationOutput = encodeProgramChunk(calibrationInput, 0xffff);
    try {
      encodeProgramChunk(oversizedInput, 0xffff);
    } catch (error) {
      oversizedError = error;
    }
  } finally {
    globalThis.Uint8Array = NativeUint8Array;
  }
  assert.equal(calibrationCopies, 1, "17-byte calibration observes one private input copy");
  assert.equal(calibrationOutput.length, 24, "17-byte chunk has literal 24-byte encoded payload");
  assert.ok(oversizedError instanceof BoardVmError, "oversized chunk must throw BoardVmError");
  assert.equal(oversizedError.code, "PayloadTooLarge", "oversized chunk has typed payload limit error");
  assert.equal(oversizedCopies, 0, "oversized PROGRAM_CHUNK must be rejected before the private input copy");
});
