import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import test from "node:test";
import {
  BoardVmError, BoardVmRemoteError, BoardVmSession, FLAG_IS_RESPONSE,
  MESSAGE_CAPS_QUERY, MESSAGE_CAPS_REPORT, MESSAGE_ERROR, MESSAGE_HELLO,
  MESSAGE_PING, MESSAGE_PONG, decodeCapabilityDescriptor, decodeCapsReport,
  decodeErrorPayload, decodeFrame, decodeHello, decodePing, decodePong,
  encodeCapabilityDescriptor, encodeCapsReport, encodeErrorPayload, encodeFrame,
  encodeHelloAck, encodePong,
} from "../dist/index.js";

const fixture = fileURLToPath(new URL("../../../../fixtures/board-vm/protocol/v1/frames.tsv", import.meta.url));
const fromHex = (s) => Uint8Array.from(s.match(/../g)?.map((x) => Number.parseInt(x, 16)) ?? []);
const hex = (b) => Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");
const options = { hostName: "caps-test", hostNonce: 0x12345678, requestTimeoutMs: 100 };
const header = fromHex("07626f6172642d780972756e74696d652d790000010020100100");
const cap = fromHex("01700103001070726f6772616d2e72616d5f65786563");
function reportBytes(descriptors = [cap]) {
  const bytes = new Uint8Array(header.length + descriptors.reduce((n, d) => n + d.length, 0));
  bytes.set(header);
  bytes[header.length - 1] = descriptors.length;
  let offset = header.length;
  for (const descriptor of descriptors) { bytes.set(descriptor, offset); offset += descriptor.length; }
  return bytes;
}
function reply(request, type, payload, flags = FLAG_IS_RESPONSE, requestId = request.requestId) {
  return encodeFrame({ flags, messageType: type, requestId, payload });
}
class Transport {
  writes = []; closed = false; reads = []; replies = [];
  constructor(handler) { this.handler = handler; }
  async write(bytes) { const request = decodeFrame(bytes); this.writes.push(bytes.slice()); const value = this.handler(request); if (value) this.push(value); }
  async read() {
    if (this.reads.length) return this.reads.shift();
    return new Promise((resolve) => { this.waiters ??= []; this.waiters.push(resolve); });
  }
  push(bytes) {
    this.replies.push(bytes.slice());
    const waiter = this.waiters?.shift();
    if (waiter) waiter(bytes); else this.reads.push(bytes);
  }
  async close() { this.closed = true; }
}
function handler(request) {
  if (request.messageType === MESSAGE_HELLO) return reply(request, 2, encodeHelloAck({ selectedVersion: 1, boardName: "board", runtimeName: "runtime", hostNonce: decodeHello(request.payload).hostNonce, boardNonce: 9, maxFramePayload: 512 }));
  if (request.messageType === MESSAGE_PING) return reply(request, MESSAGE_PONG, encodePong(decodePing(request.payload)));
  return reply(request, MESSAGE_CAPS_REPORT, reportBytes());
}

test("BVM09 capability, CAPS header, and ERROR vectors decode and re-encode exactly", async () => {
  const text = await readFile(fixture, "utf8");
  const rows = text.trimEnd().split("\n").slice(2).map((line) => line.split("\t")).filter((r) => ["capability", "caps_header", "error"].includes(r[1]));
  assert.equal(rows.length, 12);
  for (const [id, operation, input, expected] of rows) {
    const bytes = fromHex(input);
    if (operation === "capability" && expected.startsWith("capability=")) {
      const value = decodeCapabilityDescriptor(bytes);
      const [tag, idValue, version, flags, name] = expected.split(/[=,]/u);
      assert.equal(tag, "capability");
      const expectedValue = { id: Number(idValue), version: Number(version), flags: Number(flags), name: new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(fromHex(name)) };
      assert.deepEqual(value, expectedValue);
      assert.deepEqual(encodeCapabilityDescriptor(expectedValue), bytes);
    } else if (operation === "caps_header" && id === "CAPS_HEADER_V1") {
      const value = decodeCapsReport(bytes);
      const [tag, boardId, runtimeId, maxProgramBytes, maxStackValues, maxHandles, supportsStoreProgram, count] = expected.split(/[=,]/u);
      assert.equal(tag, "caps_header");
      const expectedValue = {
        boardId: new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(fromHex(boardId)),
        runtimeId: new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(fromHex(runtimeId)),
        maxProgramBytes: Number(maxProgramBytes), maxStackValues: Number(maxStackValues), maxHandles: Number(maxHandles),
        supportsStoreProgram: supportsStoreProgram === "1", capabilities: [],
      };
      assert.deepEqual(value, expectedValue);
      assert.equal(Number(count), value.capabilities.length);
      assert.deepEqual(encodeCapsReport(expectedValue), bytes);
    } else if (operation === "error" && expected.startsWith("error_payload=")) {
      const value = decodeErrorPayload(bytes);
      const [tag, code, requestId, programId, bytecodeOffset, message] = expected.split(/[=,]/u);
      assert.equal(tag, "error_payload");
      const expectedValue = { code: Number(code), requestId: Number(requestId), programId: Number(programId), bytecodeOffset: Number(bytecodeOffset), message: new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(fromHex(message)) };
      assert.deepEqual(value, expectedValue);
      assert.deepEqual(encodeErrorPayload(expectedValue), bytes);
    } else {
      const expectedCodes = {
        input_too_short: "InputTooShort", truncated_uleb: "TruncatedUleb", invalid_bool: "InvalidBool",
        invalid_utf8: "InvalidUtf8", trailing_bytes: "TrailingBytes",
      };
      const code = expected.startsWith("error=invalid_bool:") ? "InvalidBool" : expectedCodes[expected.slice(6)];
      const detail = expected.startsWith("error=invalid_bool:") ? Number(expected.slice(expected.lastIndexOf(":") + 1)) : undefined;
      const decode = () => operation === "capability" ? decodeCapabilityDescriptor(bytes) : operation === "caps_header" ? decodeCapsReport(bytes) : decodeErrorPayload(bytes);
      assert.throws(decode, (error) => error instanceof BoardVmError && error.code === code && error.detail === detail, `${id} must reject with ${code}`);
    }
  }
});

test("CAPS_REPORT preserves unsorted duplicate descriptors and rejects malformed bounds", () => {
  const first = fromHex("01700103001070726f6772616d2e72616d5f65786563");
  const second = fromHex("01020100000474657374");
  const third = fromHex("017001ffff0178");
  const bytes = reportBytes([first, second, third]);
  const value = decodeCapsReport(bytes);
  assert.deepEqual(value.capabilities.map((d) => d.id), [28673, 513, 28673]);
  assert.equal(value.capabilities[2].flags, 0xffff);
  assert.deepEqual(encodeCapsReport(value), bytes);
  assert.throws(() => decodeCapsReport(new Uint8Array([...header.slice(0, -1), 0x7f])), (e) => e instanceof BoardVmError && e.code === "PayloadLengthMismatch");
  assert.throws(() => decodeCapsReport(new Uint8Array([...header.slice(0, -1), 0x80])), (e) => e instanceof BoardVmError && e.code === "TruncatedUleb");
  const badBool = header.slice(); badBool[header.length - 2] = 2;
  assert.throws(() => decodeCapsReport(badBool), (e) => e instanceof BoardVmError && e.code === "InvalidBool");
  assert.throws(() => decodeCapsReport(new Uint8Array([...header, 0])), (e) => e instanceof BoardVmError && e.code === "TrailingBytes");
  const base = decodeCapsReport(header);
  assert.throws(() => encodeCapsReport({ ...base, capabilities: new Proxy([], {}) }), (e) => e instanceof BoardVmError && e.code === "InvalidField");
  assert.throws(() => encodeCapsReport({ ...base, capabilities: new Array(1) }), (e) => e instanceof BoardVmError && e.code === "InvalidField");
  const accessor = [];
  Object.defineProperty(accessor, "0", { get() { throw new Error("must not invoke caller getter"); }, enumerable: true });
  accessor.length = 1;
  assert.throws(() => encodeCapsReport({ ...base, capabilities: accessor }), (e) => e instanceof BoardVmError && e.code === "InvalidField");
});

test("CAPS_REPORT encoder rejects non-boolean store-program values exactly", () => {
  const base = decodeCapsReport(header);
  for (const supportsStoreProgram of [0, 1, "true", null, {}]) {
    assert.throws(
      () => encodeCapsReport({ ...base, supportsStoreProgram }),
      (error) => error instanceof BoardVmError && error.code === "InvalidField" && error.message === "supportsStoreProgram must be a boolean",
    );
  }
});

test("CAPS_REPORT encoder rejects counts above 4096/6 before reading sparse entries", () => {
  const base = decodeCapsReport(header);
  const tooMany = new Array(683);
  assert.throws(
    () => encodeCapsReport({ ...base, capabilities: tooMany }),
    (error) => error instanceof BoardVmError && error.code === "PayloadTooLarge" && error.message === "capability count exceeds maxFramePayload",
  );
  const boundary = new Array(682);
  assert.throws(
    () => encodeCapsReport({ ...base, capabilities: boundary }),
    (error) => error instanceof BoardVmError && error.code === "InvalidField" && error.message === "capabilities must be dense own data elements",
  );
});

test("CAPS query publishes frozen correlated snapshot and keeps valid ERROR recoverable", async () => {
  const transport = new Transport(handler);
  const session = await BoardVmSession.connect(transport, options);
  const snapshot = await session.queryCapabilities();
  const request = decodeFrame(transport.writes[1]);
  assert.equal(request.messageType, MESSAGE_CAPS_QUERY);
  assert.equal(request.flags, 1);
  assert.equal(request.requestId, 2);
  assert.equal(request.payload.length, 0);
  const response = decodeFrame(transport.replies[1]);
  assert.equal(response.flags, FLAG_IS_RESPONSE);
  assert.equal(response.messageType, 0x04);
  assert.equal(response.requestId, request.requestId);
  assert.deepEqual(response.payload, reportBytes());
  assert.equal(request.messageType, 0x03);
  assert.equal(MESSAGE_CAPS_REPORT, 0x04);
  assert.equal(MESSAGE_ERROR, 0x13);
  assert.equal(snapshot.boardId, "board-x");
  assert.equal(session.capabilitiesSnapshot, snapshot);
  assert.equal(Object.isFrozen(snapshot), true); assert.equal(Object.isFrozen(snapshot.capabilities), true);
  assert.equal(Object.isFrozen(snapshot.capabilities[0]), true);
  const err = { code: 4, requestId: 3, programId: 0xffff, bytecodeOffset: 0xffff_ffff, message: "bad query" };
  transport.handler = (request) => request.messageType === MESSAGE_CAPS_QUERY
    ? reply(request, MESSAGE_ERROR, encodeErrorPayload(err), 0x06)
    : handler(request);
  const refresh = session.queryCapabilities();
  assert.equal(session.capabilitiesSnapshot, undefined);
  await assert.rejects(refresh, (e) => e instanceof BoardVmRemoteError && e.name === "BoardVmRemoteError" && e.code === 4 && e.codeName === "PayloadTooLarge" && e.requestId === 3 && e.programId === 0xffff && e.bytecodeOffset === 0xffff_ffff && e.message === "bad query");
  const errorReply = decodeFrame(transport.replies[2]);
  assert.equal(errorReply.flags, 0x06); assert.equal(errorReply.messageType, 0x13); assert.equal(errorReply.requestId, 3);
  assert.deepEqual(errorReply.payload, encodeErrorPayload(err));
  assert.equal(session.capabilitiesSnapshot, undefined);
  assert.deepEqual(await session.ping(5), { nonce: 5 });
  assert.equal(transport.closed, false);
  const pingRequest = decodeFrame(transport.writes[3]);
  assert.equal(pingRequest.messageType, MESSAGE_PING);
  assert.equal(pingRequest.requestId, 4);
  await session.close();
});

test("malformed CAPS ERROR correlation and envelopes are fatal with no later request", async () => {
  const cases = [
    ["inner ID", (request) => reply(request, MESSAGE_ERROR, encodeErrorPayload({ code: 1, requestId: request.requestId + 1, programId: 0, bytecodeOffset: 0, message: "bad" }), 0x06, request.requestId)],
    ["outer ID", (request) => reply(request, MESSAGE_ERROR, encodeErrorPayload({ code: 1, requestId: request.requestId, programId: 0, bytecodeOffset: 0, message: "bad" }), 0x06, request.requestId + 1)],
    ["wrong flags", (request) => reply(request, MESSAGE_ERROR, encodeErrorPayload({ code: 1, requestId: request.requestId, programId: 0, bytecodeOffset: 0, message: "bad" }), 0x07)],
    ["wrong type", (request) => reply(request, MESSAGE_CAPS_REPORT, reportBytes(), 0x06)],
  ];
  for (const [label, make] of cases) {
    const transport = new Transport((request) => request.messageType === MESSAGE_CAPS_QUERY ? make(request) : handler(request));
    const session = await BoardVmSession.connect(transport, options);
    await assert.rejects(session.queryCapabilities(), (e) => e instanceof BoardVmError && e.code === "UnexpectedResponse", label);
    assert.equal(transport.closed, true, label);
    assert.equal(transport.writes.length, 2, label);
    assert.equal(session.capabilitiesSnapshot, undefined, label);
  }
});

test("overlapping refresh leaves the snapshot intact while the active PING completes", async () => {
  let holdPing = true;
  const transport = new Transport((request) => request.messageType === MESSAGE_PING && holdPing ? undefined : handler(request));
  const session = await BoardVmSession.connect(transport, options);
  const snapshot = await session.queryCapabilities();
  const pending = session.ping(9);
  await new Promise((resolve) => setImmediate(resolve));
  await assert.rejects(session.queryCapabilities(), (e) => e instanceof BoardVmError && e.code === "RequestInFlight");
  assert.equal(session.capabilitiesSnapshot, snapshot);
  const pingRequest = decodeFrame(transport.writes[2]);
  holdPing = false;
  transport.push(reply(pingRequest, MESSAGE_PONG, encodePong({ nonce: 9 })));
  assert.deepEqual(await pending, { nonce: 9 });
  await session.close();
});

test("closing during CAPS_QUERY prevents a late report from publishing", async () => {
  const transport = new Transport((request) => request.messageType === MESSAGE_CAPS_QUERY ? undefined : handler(request));
  const session = await BoardVmSession.connect(transport, options);
  const query = session.queryCapabilities();
  await new Promise((resolve) => setImmediate(resolve));
  const request = decodeFrame(transport.writes[1]);
  await session.close();
  transport.push(reply(request, MESSAGE_CAPS_REPORT, reportBytes()));
  await assert.rejects(query, (e) => e instanceof BoardVmError && e.code === "SessionClosed");
  assert.equal(session.capabilitiesSnapshot, undefined);
});

test("a timed-out CAPS query cannot publish a late report", async () => {
  const transport = new Transport((request) => request.messageType === MESSAGE_CAPS_QUERY ? undefined : handler(request));
  const session = await BoardVmSession.connect(transport, { ...options, requestTimeoutMs: 5 });
  const query = session.queryCapabilities();
  const timedOut = assert.rejects(query, (e) => e instanceof BoardVmError && e.code === "RequestTimeout");
  await new Promise((resolve) => setImmediate(resolve));
  const request = decodeFrame(transport.writes[1]);
  await timedOut;
  transport.push(reply(request, MESSAGE_CAPS_REPORT, reportBytes()));
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(session.capabilitiesSnapshot, undefined);
  assert.equal(transport.closed, true);
});
