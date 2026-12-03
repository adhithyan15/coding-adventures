import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import test from "node:test";
import {
  MAX_FRAME_PAYLOAD,
  crc16CcittFalse,
  decodeFrame,
  decodeHello,
  decodePing,
  decodePong,
  decodeRawFrame,
  encodeFrame,
  encodeHello,
  encodePing,
  encodePong,
  encodeRawFrame,
} from "../dist/index.js";

const fixturePath = fileURLToPath(new URL("../../../../fixtures/board-vm/protocol/v1/frames.tsv", import.meta.url));
const supportedOperations = new Set(["crc16", "raw", "frame", "hello", "ping", "pong"]);

test("BVM09 vectors for the implemented 03a operations match bytes, fields, and errors", async (t) => {
  const text = await readFile(fixturePath, "utf8");
  assert.equal(text.charCodeAt(0), "#".charCodeAt(0), "fixture must be UTF-8 without a BOM");
  assert.ok(!text.includes("\r"), "fixture must use LF line endings");
  const lines = text.trimEnd().split("\n");
  assert.equal(lines[0], "# bvm-protocol-corpus-v1");
  assert.equal(lines[1], "id\toperation\tinput_hex\texpected");

  const rows = lines.slice(2).filter((line) => line.length > 0 && !line.startsWith("#")).map((line) => {
    const fields = line.split("\t");
    assert.equal(fields.length, 4, `bad TSV row: ${fields[0]}`);
    return { id: fields[0], operation: fields[1], inputHex: fields[2], expected: fields[3] };
  });
  const ids = rows.map((row) => row.id);
  assert.equal(new Set(ids).size, rows.length, "vector IDs must be unique");
  assert.equal(rows.length, 150, "this consumer is pinned to the BVM09 slice-1 corpus size");
  const selected = rows.filter((row) => supportedOperations.has(row.operation));
  assert.equal(selected.length, 96, "03a consumes all CRC, raw/frame, HELLO, and PING/PONG vectors");

  for (const row of selected) {
    await t.test(`${row.id} (${row.operation})`, () => checkVector(row));
  }
});

function checkVector(row) {
  const input = fromHex(row.inputHex);
  if (row.operation === "crc16") {
    const expected = Number.parseInt(row.expected.slice("crc16=".length), 16);
    assert.equal(crc16CcittFalse(input), expected);
    return;
  }

  const expectedError = row.expected.startsWith("error=") ? row.expected.slice(6) : undefined;
  try {
    const result = decodeOperation(row.operation, input);
    if (expectedError) assert.fail(`expected ${expectedError}, decoded successfully`);
    assertAccepted(row, result, input);
  } catch (error) {
    if (!expectedError) throw error;
    assert.equal(errorCategory(error), expectedError, `${row.id} error category`);
  }
}

function decodeOperation(operation, input) {
  if (operation === "raw") return { frame: decodeRawFrame(input, MAX_FRAME_PAYLOAD) };
  if (operation === "frame") return { frame: decodeFrame(input, MAX_FRAME_PAYLOAD) };
  if (operation === "pong") return { payload: decodePong(input, MAX_FRAME_PAYLOAD) };
  const frame = decodeFrame(input, MAX_FRAME_PAYLOAD);
  if (operation === "hello") return { frame, payload: decodeHello(frame.payload, MAX_FRAME_PAYLOAD) };
  if (operation === "ping") return { frame, payload: decodePing(frame.payload, MAX_FRAME_PAYLOAD) };
  throw new Error(`unsupported operation ${operation}`);
}

function assertAccepted(row, result, input) {
  const canonical = row.expected.includes(";canonical=")
    ? fromHex(row.expected.split(";canonical=")[1])
    : input;
  if (row.operation === "raw" || row.operation === "frame") {
    const expected = row.expected.split(";canonical=")[0];
    const values = expected.slice(expected.indexOf("=") + 1).split(",");
    const [version, flags, messageType, requestId, payloadHexValue] = values;
    assertFrame(result.frame, version, flags, messageType, requestId, payloadHexValue);
    const frameInput = {
      flags: result.frame.flags,
      messageType: result.frame.messageType,
      requestId: result.frame.requestId,
      payload: result.frame.payload,
    };
    const encoded = row.operation === "raw"
      ? encodeRawFrame(frameInput, MAX_FRAME_PAYLOAD)
      : encodeFrame(frameInput, MAX_FRAME_PAYLOAD);
    assert.deepEqual(encoded, canonical, `${row.id} canonical encoding`);
    return;
  }

  if (row.operation === "pong") {
    const expectedNonce = Number(row.expected.slice("pong=".length));
    assert.equal(result.payload.nonce, expectedNonce);
    assert.deepEqual(encodePong(result.payload, MAX_FRAME_PAYLOAD), input);
    return;
  }

  const values = row.expected.slice(row.expected.indexOf("=") + 1).split(",");
  const [version, flags, messageType, requestId, payloadHex, ...payloadValues] = values;
  assertFrame(result.frame, version, flags, messageType, requestId, payloadHex);
  if (row.operation === "hello") {
    const [minVersion, maxVersion, hostNameHex, hostNonce] = payloadValues;
    assert.deepEqual(result.payload, {
      minVersion: Number(minVersion),
      maxVersion: Number(maxVersion),
      hostName: new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(fromHex(hostNameHex)),
      hostNonce: Number(hostNonce),
    });
    assert.deepEqual(encodeFrame({
      flags: result.frame.flags,
      messageType: result.frame.messageType,
      requestId: result.frame.requestId,
      payload: encodeHello(result.payload, MAX_FRAME_PAYLOAD),
    }, MAX_FRAME_PAYLOAD), input);
  } else {
    const [nonce] = payloadValues;
    assert.equal(result.payload.nonce, Number(nonce));
    const payload = row.operation === "ping"
      ? encodePing(result.payload, MAX_FRAME_PAYLOAD)
      : encodePong(result.payload, MAX_FRAME_PAYLOAD);
    assert.deepEqual(encodeFrame({
      flags: result.frame.flags,
      messageType: result.frame.messageType,
      requestId: result.frame.requestId,
      payload,
    }, MAX_FRAME_PAYLOAD), input);
  }
}

function assertFrame(frame, version, flags, messageType, requestId, payloadHex) {
  assert.equal(frame.version, Number(version.replace(/^v/u, "")));
  assert.equal(frame.flags, Number(flags));
  assert.equal(frame.messageType, Number(messageType));
  assert.equal(frame.requestId, Number(requestId));
  assert.equal(hex(frame.payload), payloadHex === "-" ? "" : payloadHex);
}

function errorCategory(error) {
  const simple = {
    InputTooShort: "input_too_short",
    MissingTerminator: "missing_terminator",
    InvalidCobs: "invalid_cobs",
    TruncatedUleb: "truncated_uleb",
    UlebOverflow: "uleb_overflow",
    PayloadLengthMismatch: "payload_length_mismatch",
    BadCrc: "bad_crc",
    InvalidUtf8: "invalid_utf8",
    TrailingBytes: "trailing_bytes",
  };
  if (simple[error.code]) return simple[error.code];
  if (error.code === "UnsupportedVersion") return `unsupported_version:${error.detail}`;
  if (error.code === "ReservedFlags") return `reserved_flags:${error.detail}`;
  throw error;
}

function fromHex(value) {
  if (value === "-") return new Uint8Array();
  assert.match(value, /^(?:[0-9a-f]{2})*$/);
  return Uint8Array.from(value.match(/../g)?.map((part) => Number.parseInt(part, 16)) ?? []);
}

function hex(input) {
  return Array.from(input, (byte) => byte.toString(16).padStart(2, "0")).join("");
}
