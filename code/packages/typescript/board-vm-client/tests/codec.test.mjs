import assert from "node:assert/strict";
import test from "node:test";
import {
  BoardVmError,
  FLAG_IS_RESPONSE,
  FLAG_RESPONSE_REQUIRED,
  MESSAGE_HELLO,
  MAX_FRAME_PAYLOAD,
  crc16CcittFalse,
  decodeFrame,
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
  expectCode("InvalidField", () => decodeUleb128(bytes("01"), -1));
  expectCode("InvalidField", () => decodeUleb128(bytes("01"), 2));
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
