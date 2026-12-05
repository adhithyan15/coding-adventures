import assert from "node:assert/strict";
import test from "node:test";
import { copyUint8Array, requireObjectFields } from "../dist/validation.js";
import { hookedByteView, zeroByteInputHooks } from "./byte_input_helpers.mjs";
import {
  BoardVmError,
  FLAG_IS_RESPONSE,
  FLAG_RESPONSE_REQUIRED,
  MESSAGE_HELLO,
  MAX_FRAME_PAYLOAD,
  crc16CcittFalse,
  decodeFrame,
  decodeWireFrame,
  decodeHello,
  decodeRawFrame,
  decodeUleb128,
  cobsDecode,
  cobsEncode,
  decodeHelloAck,
  decodePing,
  decodePong,
  encodeHelloAck,
  encodePing,
  encodePong,
  encodeFrame,
  encodeHello,
  encodeRawFrame,
  encodeWireFrame,
  encodeUleb128,
  maxCobsEncodedLength,
} from "../dist/index.js";

const bytes = (hex) => Uint8Array.from(hex.match(/../g)?.map((part) => Number.parseInt(part, 16)) ?? []);
const hex = (input) => Array.from(input, (byte) => byte.toString(16).padStart(2, "0")).join("");
const expectCode = (code, action) => assert.throws(action, (error) => error instanceof BoardVmError && error.code === code);

test("CRC-16/CCITT-FALSE matches its published check string", () => {
  assert.equal(crc16CcittFalse(new TextEncoder().encode("123456789")), 0x29b1);
});

test("bounded ULEB decoder classifies every single-byte prefix and fixed boundaries", () => {
  for (let value = 0; value <= 0xff; value += 1) {
    if (value < 0x80) assert.deepEqual(decodeUleb128(Uint8Array.of(value)), { value, bytesRead: 1 });
    else expectCode("TruncatedUleb", () => decodeUleb128(Uint8Array.of(value)));
  }

  const cases = [
    [0, "00"],
    [127, "7f"],
    [128, "8001"],
    [16_383, "ff7f"],
    [16_384, "808001"],
    [2_097_151, "ffff7f"],
    [2_097_152, "80808001"],
    [0xffff_ffff, "ffffffff0f"],
  ];
  for (const [value, spelling] of cases) {
    assert.equal(hex(encodeUleb128(value)), spelling);
    assert.deepEqual(decodeUleb128(bytes(spelling)), { value, bytesRead: spelling.length / 2 });
  }
  assert.deepEqual(decodeUleb128(bytes("8000")), { value: 0, bytesRead: 2 });
  expectCode("UlebOverflow", () => decodeUleb128(bytes("ffffffff10")));
  expectCode("UlebOverflow", () => decodeUleb128(bytes("8080808080")));
  expectCode("InvalidField", () => encodeUleb128(1.5));
  expectCode("InvalidField", () => encodeUleb128(Number.NaN));
  expectCode("InvalidField", () => encodeUleb128(0x1_0000_0000));
  expectCode("InvalidField", () => encodeUleb128(1n));
  expectCode("InvalidField", () => decodeUleb128(bytes("01"), -1));
  expectCode("InvalidField", () => decodeUleb128(bytes("01"), 2));
});

test("ULEB fifth byte accepts only the bounded u32 payload bits without continuation", () => {
  const prefix = [0xff, 0xff, 0xff, 0xff];
  for (let finalByte = 0; finalByte <= 0xff; finalByte += 1) {
    const input = Uint8Array.from([...prefix, finalByte]);
    if (finalByte <= 0x0f) {
      const expected = prefix.reduce(
        (value, byte, index) => value + BigInt(byte & 0x7f) * 128n ** BigInt(index),
        BigInt(finalByte & 0x7f) * 128n ** 4n,
      );
      assert.deepEqual(decodeUleb128(input), { value: Number(expected), bytesRead: 5 });
    } else {
      expectCode("UlebOverflow", () => decodeUleb128(input));
    }
  }
});

test("COBS maximum length is itself a safe integer at its exact boundary", () => {
  const safeMax = BigInt(Number.MAX_SAFE_INTEGER);
  const encodedLength = (length) => length === 0n ? 1n : length + (length - 1n) / 254n + 1n;
  let low = 0n;
  let high = safeMax;
  while (low < high) {
    const middle = (low + high + 1n) >> 1n;
    if (encodedLength(middle) <= safeMax) low = middle;
    else high = middle - 1n;
  }
  assert.equal(maxCobsEncodedLength(Number(low)), Number(encodedLength(low)));
  expectCode("InvalidField", () => maxCobsEncodedLength(Number(low + 1n)));
});

test("COBS covers empty, zero, nonzero, and embedded-zero independent vectors", () => {
  const cases = [
    ["", "01"],
    ["00", "0101"],
    ["0102", "030102"],
    ["010002", "02010202"],
    ["0000", "010101"],
  ];
  for (const [source, encoded] of cases) {
    assert.equal(hex(cobsEncode(bytes(source))), encoded);
    assert.equal(hex(cobsDecode(bytes(encoded))), source);
  }
  expectCode("InvalidCobs", () => cobsDecode(bytes("00")));
  expectCode("InvalidCobs", () => cobsDecode(bytes("04aabb")));
  expectCode("PayloadTooLarge", () => cobsEncode(new Uint8Array(10), 2));
  expectCode("InvalidField", () => cobsEncode(new Uint8Array(), 1.5));
  expectCode("InvalidField", () => cobsDecode(bytes("01"), -1));
  for (const length of [253, 254, 255, 508, 509]) {
    const input = Uint8Array.from({ length }, (_, index) => (index % 251) + 1);
    const encoded = cobsEncode(input);
    assert.equal(encoded[0], length <= 253 ? length + 1 : 0xff);
    assert.deepEqual(cobsDecode(encoded), input);
  }

  const run = Uint8Array.from({ length: 508 }, (_, index) => (index % 254) + 1);
  const casesAtFullBlock = [
    [run.slice(0, 254), Uint8Array.from([0xff, ...run.slice(0, 254)])],
    [run, Uint8Array.from([0xff, ...run.slice(0, 254), 0xff, ...run.slice(254)])],
    [Uint8Array.from([0, ...run.slice(0, 254)]), Uint8Array.from([1, 0xff, ...run.slice(0, 254)])],
    [Uint8Array.from([0, ...run]), Uint8Array.from([1, 0xff, ...run.slice(0, 254), 0xff, ...run.slice(254)])],
  ];
  for (const [input, expected] of casesAtFullBlock) {
    assert.ok(maxCobsEncodedLength(input.length) >= expected.length);
    assert.deepEqual(cobsEncode(input), expected);
    assert.deepEqual(cobsEncode(input, expected.length), expected);
    assert.deepEqual(cobsDecode(expected), input);
  }
});

test("COBS patch slots match independent exact zero and nonzero boundary bytes", () => {
  const beforeNonzeroRun = Uint8Array.from([0, ...new Uint8Array(253).fill(0x31), 0, 0x72]);
  assert.deepEqual(
    cobsEncode(beforeNonzeroRun),
    referenceCobsEncode(beforeNonzeroRun),
    "COBS patch slot mixed transition before zero run",
  );

  for (const length of [253, 254, 255, 508]) {
    const zeroInput = new Uint8Array(length);
    const zeroExpected = new Uint8Array(length + 1).fill(1);
    assert.deepEqual(cobsEncode(zeroInput), zeroExpected, `COBS patch slot zero run length=${length}`);
    assert.deepEqual(cobsEncode(zeroInput, zeroExpected.length), zeroExpected);

    const input = new Uint8Array(length).fill(0x5a);
    let expected;
    if (length === 253) {
      expected = Uint8Array.from([0xfe, ...input]);
    } else if (length === 254) {
      expected = Uint8Array.from([0xff, ...input]);
    } else if (length === 255) {
      expected = Uint8Array.from([0xff, ...input.slice(0, 254), 0x02, input[254]]);
    } else {
      expected = Uint8Array.from([0xff, ...input.slice(0, 254), 0xff, ...input.slice(254)]);
    }
    assert.deepEqual(cobsEncode(input), expected, `COBS patch slot nonzero run length=${length}`);
    assert.deepEqual(cobsEncode(input, expected.length), expected);
    assert.deepEqual(cobsDecode(expected), input);
    expectCode("PayloadTooLarge", () => cobsEncode(input, expected.length - 1));
  }

  const transitions = [
    Uint8Array.from([0, ...new Uint8Array(253).fill(0x31), 0, 0x72]),
    Uint8Array.from([...new Uint8Array(254).fill(0x32), 0]),
    Uint8Array.from([0, ...new Uint8Array(255).fill(0x33), 0]),
    Uint8Array.from([0, ...new Uint8Array(508).fill(0x34), 0x75]),
  ];
  for (const input of transitions) {
    const expected = referenceCobsEncode(input);
    assert.deepEqual(cobsEncode(input), expected, `transition length=${input.length}`);
    assert.deepEqual(cobsEncode(input, expected.length), expected);
  }
});

test("field validation copies allowlisted data fields with ordinary descriptors", () => {
  const input = Object.create(null);
  Object.defineProperty(input, "required", {
    value: 0x1234,
    writable: false,
    enumerable: false,
    configurable: false,
  });
  const copied = requireObjectFields(input, ["required"], "fixture", ["required", "optional"]);

  assert.equal(Object.getPrototypeOf(copied), null);
  assert.deepEqual(Reflect.ownKeys(copied), ["required"]);
  assert.deepEqual(Object.getOwnPropertyDescriptor(copied, "required"), {
    value: 0x1234,
    writable: true,
    enumerable: true,
    configurable: true,
  }, "field validation output descriptor");
  assert.equal(Object.hasOwn(copied, "optional"), false);
  expectCode("InvalidField", () => encodeHello({
    minVersion: 1,
    maxVersion: 1,
    hostName: "bvm",
    hostNonce: 1,
    [Symbol("unexpected")]: true,
  }));
});

test("HELLO and its stream frame match independent BVM01 golden bytes", () => {
  const hello = { minVersion: 1, maxVersion: 1, hostName: "bvm", hostNonce: 0x1234_abcd };
  assert.equal(hex(encodeHello(hello)), "01010362766dcdab3412");
  const frame = {
    flags: FLAG_RESPONSE_REQUIRED,
    messageType: MESSAGE_HELLO,
    requestId: 0x1234,
    payload: encodeHello(hello),
  };
  assert.equal(hex(encodeRawFrame(frame)), "01010134120a01010362766dcdab34121949");
  const wire = encodeFrame(frame);
  assert.equal(hex(wire), "1301010134120a01010362766dcdab3412194900");
  const decoded = decodeFrame(wire);
  assert.equal(decoded.version, 1);
  assert.equal(decoded.flags, FLAG_RESPONSE_REQUIRED);
  assert.equal(decoded.messageType, MESSAGE_HELLO);
  assert.equal(decoded.requestId, 0x1234);
  assert.deepEqual(decodeHello(decoded.payload), hello);
});

test("all strict wire truncations and raw truncations are rejected", () => {
  const wire = bytes("1301010134120a01010362766dcdab3412194900");
  for (let length = 0; length < wire.length; length += 1) {
    expectCode(length === 0 ? "InputTooShort" : "MissingTerminator", () => decodeFrame(wire.slice(0, length)));
  }
  const raw = bytes("01010134120a01010362766dcdab34121949");
  for (let length = 0; length < raw.length; length += 1) {
    expectCode(length < 8 ? "InputTooShort" : "BadCrc", () => decodeRawFrame(raw.slice(0, length)));
  }
});

test("raw decoding snapshots Buffer bytes before checking CRC and returning payload", () => {
  const source = Buffer.from("01010134120a01010362766dcdab34121949", "hex");
  const decoded = decodeRawFrame(source);
  const originalPayload = decoded.payload.slice();
  source.fill(0xff);
  assert.deepEqual(decoded.payload, originalPayload);
  assert.deepEqual(decoded.payload, bytes("01010362766dcdab3412"));
});

test("over-limit raw and COBS inputs are rejected before private-copy allocation", () => {
  const oversizedRaw = new Uint8Array(20);
  assert.equal(countUint8ArrayAllocations(() => expectCode("PayloadTooLarge", () => decodeRawFrame(oversizedRaw, 1))), 0);

  const input = Uint8Array.of(1, 2, 3);
  assert.equal(countUint8ArrayAllocations(() => expectCode("PayloadTooLarge", () => cobsEncode(input, 1))), 0);
});

test("COBS capacities reject before copying, then honor exact canonical output and decode limits", () => {
  const fullRun = Uint8Array.from({ length: 255 }, (_, index) => (index % 251) + 1);
  const canonical = cobsEncode(fullRun);
  assert.equal(canonical.length, maxCobsEncodedLength(fullRun.length));

  // The minimum possible encoded size is input length + 1. A smaller caller
  // cap can be rejected without inspecting or snapshotting the input.
  assert.equal(countUint8ArrayAllocations(() => expectCode(
    "PayloadTooLarge",
    () => cobsEncode(fullRun, fullRun.length),
  )), 0);

  // This cap clears the cheap lower bound but is one byte below the exact
  // canonical size, so the bounded snapshot is needed to prove rejection.
  expectCode("PayloadTooLarge", () => cobsEncode(fullRun, canonical.length - 1));
  assert.deepEqual(cobsEncode(fullRun, canonical.length), canonical);
  assert.deepEqual(cobsDecode(canonical, fullRun.length), fullRun);
  expectCode("PayloadTooLarge", () => cobsDecode(canonical, fullRun.length - 1));

  const oversizedEncoded = new Uint8Array(maxCobsEncodedLength(2) + 1);
  assert.equal(countUint8ArrayAllocations(() => expectCode(
    "PayloadTooLarge",
    () => cobsDecode(oversizedEncoded, 2),
  )), 0);
});

test("COBS rejects literal zero bytes inside an encoded block", () => {
  const malformedWire = bytes("03010002010103807c00");
  expectCode("InvalidCobs", () => cobsDecode(malformedWire.subarray(0, 3)));
  expectCode("InvalidCobs", () => decodeWireFrame(malformedWire));
  expectCode("InvalidCobs", () => decodeFrame(malformedWire));
});

test("COBS matches an independent encoder over every short zero/nonzero pattern", () => {
  const alphabet = [0x00, 0x01, 0xff];
  for (let length = 0; length <= 4; length += 1) {
    const combinations = alphabet.length ** length;
    for (let ordinal = 0; ordinal < combinations; ordinal += 1) {
      const input = new Uint8Array(length);
      let digits = ordinal;
      for (let index = 0; index < length; index += 1) {
        input[index] = alphabet[digits % alphabet.length];
        digits = Math.floor(digits / alphabet.length);
      }
      const expected = referenceCobsEncode(input);
      assert.deepEqual(cobsEncode(input), expected, `input=${hex(input)}`);
      assert.deepEqual(cobsDecode(expected), input, `input=${hex(input)}`);
    }
  }
});

function referenceCobsEncode(input) {
  const blocks = [];
  let run = [];
  for (let index = 0; index < input.length; index += 1) {
    if (input[index] === 0) {
      blocks.push(run);
      run = [];
    } else {
      run.push(input[index]);
      if (run.length === 254 && index + 1 < input.length) {
        blocks.push(run);
        run = [];
      }
    }
  }
  if (run.length > 0 || blocks.length === 0 || input[input.length - 1] === 0) blocks.push(run);
  return Uint8Array.from(blocks.flatMap((block) => [block.length + 1, ...block]));
}

test("frame rejects invalid CRC, flags, version, and exact payload length", () => {
  const validRaw = bytes("01010134120a01010362766dcdab34121949");
  const corrupt = validRaw.slice();
  corrupt[8] ^= 1;
  expectCode("BadCrc", () => decodeRawFrame(corrupt));

  const reserved = validRaw.slice();
  reserved[1] = 0x80;
  putCrc(reserved);
  expectCode("ReservedFlags", () => decodeRawFrame(reserved));
  const unsupported = validRaw.slice();
  unsupported[0] = 2;
  putCrc(unsupported);
  expectCode("UnsupportedVersion", () => decodeRawFrame(unsupported));
  const lengthMismatch = validRaw.slice();
  lengthMismatch[5] = 9;
  putCrc(lengthMismatch);
  expectCode("PayloadLengthMismatch", () => decodeRawFrame(lengthMismatch));
});

function putCrc(frame) {
  const crc = crc16CcittFalse(frame.subarray(0, frame.length - 2));
  frame[frame.length - 2] = crc & 0xff;
  frame[frame.length - 1] = crc >>> 8;
}

function countUint8ArrayAllocations(action) {
  const OriginalUint8Array = globalThis.Uint8Array;
  let allocations = 0;
  globalThis.Uint8Array = new Proxy(OriginalUint8Array, {
    construct(target, args) {
      allocations += 1;
      return Reflect.construct(target, args, target);
    },
  });
  try {
    action();
    return allocations;
  } finally {
    globalThis.Uint8Array = OriginalUint8Array;
  }
}

test("typed payload codecs preserve BOM and reject malformed UTF-8 and field coercion", () => {
  const bomHello = Uint8Array.of(1, 1, 3, 0xef, 0xbb, 0xbf, 1, 0, 0, 0);
  assert.equal(decodeHello(bomHello).hostName, "\uFEFF");
  expectCode("InvalidUtf8", () => decodeHello(Uint8Array.of(1, 1, 1, 0xff, 1, 0, 0, 0)));
  expectCode("InvalidField", () => encodeHello({ minVersion: "1", maxVersion: 1, hostName: "bvm", hostNonce: 0 }));
  expectCode("InvalidField", () => encodeHello({ minVersion: 1, maxVersion: 1, hostName: "\ud800", hostNonce: 0 }));
  expectCode("InvalidField", () => encodeHello(Object.create({ hostNonce: 1 })));
  expectCode("InvalidField", () => encodeHello({ minVersion: 1, maxVersion: 1, hostName: "bvm", hostNonce: 1, extra: true }));
  expectCode("TrailingBytes", () => decodeHello(Uint8Array.of(1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0)));
  expectCode("InputTooShort", () => decodeHello(Uint8Array.of(1)));
  expectCode("InputTooShort", () => decodeHello(Uint8Array.of(1, 1, 2, 65, 0)));
  expectCode("PayloadTooLarge", () => encodeHello({ minVersion: 1, maxVersion: 1, hostName: "ab", hostNonce: 0 }, 8));
});

test("revoked proxies and unbranded typed-array proxies become typed input errors", () => {
  const arrayProxy = Proxy.revocable([], {});
  arrayProxy.revoke();
  expectCode("InvalidField", () => encodeHello(arrayProxy.proxy));

  const bytesProxy = Proxy.revocable(Uint8Array.of(1, 2, 3), {});
  bytesProxy.revoke();
  expectCode("InvalidField", () => decodeRawFrame(bytesProxy.proxy));
});

test("byte snapshots copy exact prefixes from offset views", () => {
  const backing = Uint8Array.of(0xee, 0xa1, 0xb2, 0xc3, 0xd4, 0xff);
  const source = hookedByteView(backing.buffer, 1, 4);
  const empty = copyUint8Array(source.view, 0);
  const partial = copyUint8Array(source.view, 2);
  const full = copyUint8Array(source.view);
  const fullExplicit = copyUint8Array(source.view, 4);
  assert.deepEqual([...empty], []);
  assert.deepEqual([...partial], [0xa1, 0xb2]);
  assert.deepEqual([...full], [0xa1, 0xb2, 0xc3, 0xd4]);
  assert.deepEqual([...fullExplicit], [0xa1, 0xb2, 0xc3, 0xd4]);
  assert.notEqual(full.buffer, backing.buffer);
  assert.equal(full.byteOffset, 0);
  full[0] = 0;
  assert.equal(backing[1], 0xa1);
  assert.deepEqual([...backing], [0xee, 0xa1, 0xb2, 0xc3, 0xd4, 0xff]);
  assert.deepEqual(source.hooks, zeroByteInputHooks(), "copy must not consult caller-owned typed-array hooks");
});

test("public decode snapshots subclass input without caller-owned hooks", () => {
  const raw = encodeRawFrame({ flags: 0, messageType: 0x14, requestId: 3, payload: Uint8Array.of(9, 8) });
  const guarded = new Uint8Array(raw.length + 4);
  guarded.fill(0xee);
  guarded.set(raw, 2);
  guarded[raw.length + 2] = 0xff;
  const input = hookedByteView(guarded.buffer, 2, raw.length);
  const decoded = decodeRawFrame(input.view);
  assert.equal(decoded.messageType, 0x14);
  assert.equal(decoded.requestId, 3);
  assert.deepEqual([...decoded.payload], [9, 8]);
  assert.deepEqual(input.hooks, zeroByteInputHooks(), "public decode must not consult caller-owned typed-array hooks");
  assert.equal(guarded[0], 0xee);
  assert.equal(guarded[1], 0xee);
  assert.equal(guarded[raw.length + 2], 0xff);
  assert.equal(guarded[raw.length + 3], 0xee);
});

test("growable shared backing is rejected before byte parsing or encoding", { skip: typeof SharedArrayBuffer === "undefined" || typeof SharedArrayBuffer.prototype.grow !== "function" }, () => {
  const growable = new SharedArrayBuffer(4, { maxByteLength: 8 });
  const growableView = new Uint8Array(growable);
  expectCode("InvalidField", () => decodeRawFrame(growableView));
  expectCode("InvalidField", () => cobsEncode(growableView));
  expectCode("InvalidField", () => decodePing(growableView));
  expectCode("InvalidField", () => encodeRawFrame({
    flags: 0,
    messageType: 1,
    requestId: 1,
    payload: growableView,
  }));

  const fixed = new SharedArrayBuffer(4);
  new Uint8Array(fixed).set([0, 0, 0, 0]);
  assert.deepEqual(decodePing(new Uint8Array(fixed)), { nonce: 0 });
});

test("resizable and detached ArrayBuffer views are rejected as typed input errors", { skip: typeof ArrayBuffer.prototype.resize !== "function" || typeof Object.getOwnPropertyDescriptor(ArrayBuffer.prototype, "detached")?.get !== "function" }, () => {
  const resizable = new Uint8Array(new ArrayBuffer(4, { maxByteLength: 8 }));
  expectCode("InvalidField", () => decodeRawFrame(resizable));
  expectCode("InvalidField", () => cobsEncode(resizable));
  expectCode("InvalidField", () => decodePing(resizable));

  const detachedBuffer = new ArrayBuffer(4);
  const detachedView = new Uint8Array(detachedBuffer);
  structuredClone(detachedBuffer, { transfer: [detachedBuffer] });
  expectCode("InvalidField", () => decodeRawFrame(detachedView));
  expectCode("InvalidField", () => cobsEncode(detachedView));
  expectCode("InvalidField", () => decodePing(detachedView));
  expectCode("InvalidField", () => encodeRawFrame({
    flags: 0,
    messageType: 1,
    requestId: 1,
    payload: detachedView,
  }));
});

test("the response flag value is exactly the BVM01 response bit", () => {
  assert.equal(FLAG_IS_RESPONSE, 2);
});

test("HELLO_ACK and PING/PONG payloads round-trip exact little-endian fields", () => {
  const ack = {
    selectedVersion: 1,
    boardName: "board",
    runtimeName: "runtime",
    hostNonce: 0x1234_abcd,
    boardNonce: 0xfedc_ba98,
    maxFramePayload: 1024,
  };
  assert.deepEqual(decodeHelloAck(encodeHelloAck(ack)), ack);
  assert.deepEqual(decodePing(encodePing({ nonce: 0xffff_ffff })), { nonce: 0xffff_ffff });
  assert.deepEqual(decodePong(encodePong({ nonce: 0x0102_0304 })), { nonce: 0x0102_0304 });
  expectCode("InputTooShort", () => decodePing(bytes("010203")));
  expectCode("TrailingBytes", () => decodePong(bytes("0102030405")));
  expectCode("PayloadTooLarge", () => encodePing({ nonce: 1 }, 3));
  expectCode("InvalidField", () => encodePing({ nonce: 1.5 }));
  expectCode("InvalidField", () => encodePing({ nonce: 1n }));
});

test("frame size and header fields stay bounded and reject runtime coercion", () => {
  expectCode("InvalidField", () => encodeRawFrame({ flags: "1", messageType: 1, requestId: 1, payload: new Uint8Array() }));
  expectCode("InvalidField", () => encodeRawFrame({ flags: 1, messageType: 256, requestId: 1, payload: new Uint8Array() }));
  expectCode("InvalidField", () => encodeRawFrame({ flags: 1, messageType: 1, requestId: 1.2, payload: new Uint8Array() }));
  expectCode("InvalidField", () => encodeRawFrame({ flags: 1, messageType: 1, requestId: 1, payload: [] }));
  expectCode("InvalidField", () => encodeRawFrame(Object.create({ flags: 1 })));
  expectCode("PayloadTooLarge", () => encodeRawFrame({ flags: 1, messageType: 1, requestId: 1, payload: new Uint8Array(2) }, 1));
  expectCode("PayloadTooLarge", () => decodeRawFrame(new Uint8Array(20), 1));
  expectCode("PayloadTooLarge", () => decodeFrame(new Uint8Array(20), 1));
  expectCode("InvalidField", () => encodeFrame({ flags: 1, messageType: 1, requestId: 1, payload: new Uint8Array() }, 0));
});

test("declared payload cap is enforced despite maximum ULEB header slack", () => {
  for (const limit of [1, 127, 128, 16_383]) {
    for (const length of [limit - 1, limit, limit + 1]) {
      const raw = encodeRawFrame({
        flags: 0,
        messageType: 0x80,
        requestId: 1,
        payload: new Uint8Array(length),
      }, MAX_FRAME_PAYLOAD);
      const wire = encodeFrame({
        flags: 0,
        messageType: 0x80,
        requestId: 1,
        payload: new Uint8Array(length),
      }, MAX_FRAME_PAYLOAD);
      if (length <= limit) {
        assert.equal(decodeRawFrame(raw, limit).payload.length, length);
        assert.equal(decodeFrame(wire, limit).payload.length, length);
      } else {
        expectCode("PayloadTooLarge", () => decodeRawFrame(raw, limit));
        expectCode("PayloadTooLarge", () => decodeFrame(wire, limit));
      }
    }
  }

  const mismatchedRaw = encodeRawFrame({
    flags: 0,
    messageType: 0x80,
    requestId: 1,
    payload: new Uint8Array(2),
  }, MAX_FRAME_PAYLOAD);
  mismatchedRaw[5] = 4; // Declares four bytes while two payload bytes remain.
  putCrc(mismatchedRaw);
  expectCode("PayloadTooLarge", () => decodeRawFrame(mismatchedRaw, 3));
  expectCode("PayloadTooLarge", () => decodeFrame(encodeWireFrame(mismatchedRaw, MAX_FRAME_PAYLOAD), 3));
});
