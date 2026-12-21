import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createServer } from "node:net";
import test from "node:test";
import { hookedByteView, zeroByteInputHooks } from "./byte_input_helpers.mjs";
import {
  BoardVmError,
  BoardVmSession,
  FLAG_IS_RESPONSE,
  MESSAGE_HELLO,
  MESSAGE_PING,
  MESSAGE_PONG,
  connectTcp,
  decodeFrame,
  decodeHello,
  decodePing,
  encodeFrame,
  encodeHelloAck,
  encodePong,
} from "../dist/index.js";

class ScriptedTransport {
  writes = [];
  closed = false;
  readsOutstanding = 0;
  ended = false;
  queued = [];
  waiters = [];

  constructor(handler) {
    this.handler = handler;
  }

  async write(bytes) {
    if (this.closed) throw new Error("closed");
    const owned = bytes.slice();
    this.writes.push(owned);
    const request = decodeFrame(owned);
    const response = this.handler?.(request);
    if (response) for (const chunk of response) this.push(chunk);
  }

  read() {
    if (this.queued.length) return Promise.resolve(this.queued.shift());
    if (this.closed || this.ended) return Promise.resolve(null);
    this.readsOutstanding += 1;
    return new Promise((resolve, reject) => this.waiters.push({ resolve, reject }));
  }

  push(bytes) {
    const chunk = bytes.slice();
    const waiter = this.waiters.shift();
    if (waiter) {
      this.readsOutstanding -= 1;
      waiter.resolve(chunk);
    } else {
      this.queued.push(chunk);
    }
  }

  end() {
    this.ended = true;
    for (const waiter of this.waiters.splice(0)) {
      this.readsOutstanding -= 1;
      waiter.resolve(null);
    }
  }

  async close() {
    if (this.closed) return;
    this.closed = true;
    this.queued = [];
    for (const waiter of this.waiters.splice(0)) {
      this.readsOutstanding -= 1;
      waiter.resolve(null);
    }
  }
}

function defaultReply(request, change = {}) {
  const messageType = request.messageType === MESSAGE_HELLO ? 0x02 : MESSAGE_PONG;
  const payload = request.messageType === MESSAGE_HELLO
    ? encodeHelloAck({
      selectedVersion: 1,
      boardName: "fixture-board",
      runtimeName: "bvm-test",
      hostNonce: decodeHello(request.payload).hostNonce,
      boardNonce: 0x1020_3040,
      maxFramePayload: 512,
    })
    : encodePong({ nonce: decodePing(request.payload).nonce });
  return encodeFrame({
    flags: change.flags ?? FLAG_IS_RESPONSE,
    messageType: change.messageType ?? messageType,
    requestId: change.requestId ?? request.requestId,
    payload: change.payload ?? payload,
  });
}

function splitEvery(bytes, widths) {
  const chunks = [];
  let offset = 0;
  for (const width of widths) {
    if (offset >= bytes.length) break;
    const end = Math.min(offset + width, bytes.length);
    chunks.push(bytes.slice(offset, end));
    offset = end;
  }
  if (offset < bytes.length) chunks.push(bytes.slice(offset));
  return chunks;
}

function fake(handler = (request) => [defaultReply(request)]) {
  return new ScriptedTransport(handler);
}

const options = { hostName: "typescript-client", hostNonce: 0x1234_5678, requestTimeoutMs: 200 };
const expectCode = (code, action) => assert.rejects(action, (error) => error instanceof BoardVmError && error.code === code);

test("HELLO establishes a descriptor, then PING returns the matching PONG", async () => {
  const transport = fake();
  const session = await BoardVmSession.connect(transport, options);
  assert.equal(session.descriptor.boardName, "fixture-board");
  assert.equal(session.descriptor.runtimeName, "bvm-test");
  assert.equal(session.maxFramePayload, 512);
  assert.deepEqual(await session.ping(0xffff_ffff), { nonce: 0xffff_ffff });
  assert.equal(decodeFrame(transport.writes[0]).messageType, MESSAGE_HELLO);
  assert.equal(decodeFrame(transport.writes[1]).messageType, MESSAGE_PING);
  await session.close();
  assert.equal(transport.closed, true);
  assert.equal(transport.readsOutstanding, 0);
});

test("session snapshots injected chunks using intrinsic view bounds", async () => {
  const transport = {
    writes: [],
    async write(bytes) {
      const request = decodeFrame(bytes);
      this.writes.push(bytes.slice());
      this.reply = defaultReply(request);
    },
    async read() {
      const guarded = new Uint8Array(this.reply.length + 4);
      guarded.fill(0xee);
      guarded.set(this.reply, 2);
      guarded[this.reply.length + 2] = 0xff;
      const hooked = hookedByteView(guarded.buffer, 2, this.reply.length);
      this.hooks = hooked.hooks;
      return hooked.view;
    },
    async close() { this.closed = true; },
  };

  const session = await BoardVmSession.connect(transport, options);
  assert.deepEqual(transport.hooks, zeroByteInputHooks(), "session must snapshot without consulting chunk properties or species");
  assert.equal(session.descriptor.boardName, "fixture-board");
  assert.equal(transport.writes.length, 1);
  await session.close();
  assert.equal(transport.closed, true);
});

test("option record proxies are rejected before reflection", async () => {
  const hooks = { getPrototypeOf: 0, ownKeys: 0, getOwnPropertyDescriptor: 0 };
  const proxyOptions = new Proxy({ ...options }, {
    getPrototypeOf(target) {
      hooks.getPrototypeOf += 1;
      return Reflect.getPrototypeOf(target);
    },
    ownKeys(target) {
      hooks.ownKeys += 1;
      return Reflect.ownKeys(target);
    },
    getOwnPropertyDescriptor(target, property) {
      hooks.getOwnPropertyDescriptor += 1;
      return Reflect.getOwnPropertyDescriptor(target, property);
    },
  });
  const transport = {
    writes: 0,
    closed: false,
    async write() { this.writes += 1; },
    async read() { return null; },
    async close() { this.closed = true; },
  };
  let caught;
  try {
    await BoardVmSession.connect(transport, proxyOptions);
  } catch (error) {
    caught = error;
  }
  assert.deepEqual(hooks, { getPrototypeOf: 0, ownKeys: 0, getOwnPropertyDescriptor: 0 }, "proxy input must be rejected before invoking reflection traps");
  assert.ok(caught instanceof BoardVmError);
  assert.equal(caught.code, "InvalidField");
  assert.equal(transport.writes, 0);
  assert.equal(transport.closed, false);
});

test("HELLO_ACK checks selected version, echoed nonce, and bounded frame size", async () => {
  const wrongNonce = fake((request) => [encodeFrame({
    flags: FLAG_IS_RESPONSE,
    messageType: 0x02,
    requestId: request.requestId,
    payload: encodeHelloAck({ selectedVersion: 1, boardName: "b", runtimeName: "r", hostNonce: 7, boardNonce: 0, maxFramePayload: 8 }),
  })]);
  await expectCode("UnexpectedResponse", BoardVmSession.connect(wrongNonce, options));
  assert.equal(wrongNonce.closed, true);

  const unsupportedVersion = fake((request) => [encodeFrame({
    flags: FLAG_IS_RESPONSE,
    messageType: 0x02,
    requestId: request.requestId,
    payload: encodeHelloAck({ selectedVersion: 2, boardName: "b", runtimeName: "r", hostNonce: options.hostNonce, boardNonce: 0, maxFramePayload: 8 }),
  })]);
  await expectCode("UnexpectedResponse", BoardVmSession.connect(unsupportedVersion, options));
  assert.equal(unsupportedVersion.closed, true);

  const noPayload = fake((request) => [encodeFrame({
    flags: FLAG_IS_RESPONSE,
    messageType: 0x02,
    requestId: request.requestId,
    payload: encodeHelloAck({ selectedVersion: 1, boardName: "b", runtimeName: "r", hostNonce: options.hostNonce, boardNonce: 0, maxFramePayload: 0 }),
  })]);
  await expectCode("UnexpectedResponse", BoardVmSession.connect(noPayload, options));
});

test("TCP session validates local session options before opening a connection", async () => {
  await expectCode("InvalidField", BoardVmSession.connectTcp({
    host: "127.0.0.1",
    port: 1,
    hostName: "typescript-client",
    hostNonce: "7",
    connectTimeoutMs: 50,
  }));
});

test("TCP option nulls and HELLO size failures are rejected before any dial", async () => {
  let accepted = 0;
  const server = createServer((socket) => {
    accepted += 1;
    socket.destroy();
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const address = server.address();
  assert.ok(address && typeof address !== "string");
  const base = {
    host: "127.0.0.1",
    port: address.port,
    hostName: "typescript-client",
    hostNonce: 1,
  };
  try {
    for (const option of ["requestTimeoutMs", "maxFramePayload", "connectTimeoutMs", "maxQueuedBytes"]) {
      await expectCode("InvalidField", BoardVmSession.connectTcp({ ...base, [option]: null }));
    }
    await expectCode("PayloadTooLarge", BoardVmSession.connectTcp({ ...base, hostName: "é", maxFramePayload: 8 }));
    await expectCode("PayloadTooLarge", BoardVmSession.connectTcp({
      ...base,
      hostName: "x".repeat(4090),
    }));
    await new Promise((resolve) => setImmediate(resolve));
    assert.equal(accepted, 0);
  } finally {
    await new Promise((resolve, reject) => server.close((error) => error ? reject(error) : resolve()));
  }
});

test("runtime option validation rejects inherited, accessor, and coerced values", async () => {
  const transport = fake();
  await expectCode("InvalidField", BoardVmSession.connect(transport, { ...options, hostNonce: "7" }));
  await expectCode("InvalidField", BoardVmSession.connect(transport, { ...options, hostNonce: 7n }));
  assert.equal(transport.writes.length, 0);
  const inherited = Object.create({ hostName: "inherited" });
  Object.defineProperty(inherited, "hostNonce", { value: 1, enumerable: true });
  await expectCode("InvalidField", BoardVmSession.connect(transport, inherited));
  const accessor = { hostNonce: 1 };
  Object.defineProperty(accessor, "hostName", { get() { throw new Error("must not evaluate"); }, enumerable: true });
  await expectCode("InvalidField", BoardVmSession.connect(transport, accessor));
  await expectCode("InvalidField", BoardVmSession.connect(transport, { ...options, requestTimeoutMs: null }));
  await expectCode("InvalidField", BoardVmSession.connect(transport, { ...options, maxFramePayload: null }));
  assert.equal(transport.writes.length, 0);
});

test("request response identity requires the matching ID, type, and response-only flags", async (t) => {
  const variants = [
    { label: "ID", change: (request) => ({ requestId: request.requestId + 1 }) },
    { label: "type", change: () => ({ messageType: MESSAGE_HELLO }) },
    { label: "direction", change: () => ({ flags: 0 }) },
    { label: "response-required success", change: () => ({ flags: FLAG_IS_RESPONSE | 1 }) },
    { label: "response-required error", change: () => ({ flags: FLAG_IS_RESPONSE | 1 | 4, messageType: 0x13 }) },
  ];
  for (const { label, change } of variants) {
    await t.test(label, async () => {
      const transport = fake((request) => [defaultReply(request, request.messageType === MESSAGE_HELLO ? {} : change(request))]);
      const session = await BoardVmSession.connect(transport, options);
      await expectCode("UnexpectedResponse", session.ping(4));
      assert.equal(transport.closed, true);
    });
  }
});

test("shared response exchange vectors reach public session ping", async () => {
  const fixture = new URL("../../../../fixtures/board-vm/protocol/v1/response-exchanges.tsv", import.meta.url);
  const rows = readFileSync(fixture, "utf8").split(/\r?\n/).filter((line) => line && !line.startsWith("#"));
  const names = rows.map((line) => line.split("\t")[0]);
  assert.deepEqual(names, [
    "normal_exact",
    "normal_response_required",
    "normal_unmarked",
    "error_exact",
    "error_response_required",
    "error_wrong_inner_id",
    "error_wrong_type",
    "error_unmarked",
    "outer_id_mismatch",
    "error_marker_without_response",
  ]);
  assert.equal(new Set(names).size, names.length, "shared response vector IDs must be unique");
  for (const line of rows) {
    const [name, flagsText, typeText, outerRelation, innerRelation, payloadKind, expected, tsExpected] = line.split("\t");
    assert.ok(name && flagsText && typeText && outerRelation && innerRelation && payloadKind && expected && tsExpected, `malformed fixture row: ${line}`);
    const transport = fake((request) => {
      if (request.messageType === MESSAGE_HELLO) return [defaultReply(request)];
      const flags = Number(flagsText);
      const type = Number(typeText);
      const requestId = outerRelation === "match" ? request.requestId : (request.requestId === 0xffff ? 1 : request.requestId + 1);
      let payload = new Uint8Array();
      if (payloadKind === "error") {
        const innerId = innerRelation === "match" ? request.requestId : (request.requestId === 0xffff ? 1 : request.requestId + 1);
        const text = new TextEncoder().encode("test error");
        payload = Uint8Array.of(9, 0, innerId & 0xff, innerId >>> 8, 1, 0, 0xff, 0xff, 0xff, 0xff, text.length, ...text);
      } else if (type === MESSAGE_PONG) {
        payload = encodePong({ nonce: decodePing(request.payload).nonce });
      }
      return [encodeFrame({ flags, messageType: type, requestId, payload })];
    });
    const session = await BoardVmSession.connect(transport, options);
    if (expected === "ok") {
      assert.deepEqual(await session.ping(0x12345678), { nonce: 0x12345678 }, name);
      await session.close();
    } else {
      const diagnostic = {
        flags: "response flags",
        id: "response ID",
        type: "response type",
      }[tsExpected];
      assert.ok(diagnostic, `unknown TypeScript fixture disposition: ${tsExpected}`);
      await assert.rejects(
        () => session.ping(0x12345678),
        (error) => error instanceof BoardVmError
          && error.code === "UnexpectedResponse"
          && error.message.includes(diagnostic),
        name,
      );
      assert.equal(transport.closed, true, name);
    }
  }
});

test("stream delimiter cannot terminate a COBS block that still expects data bytes", async () => {
  const transport = new ScriptedTransport(() => [Uint8Array.of(0x03, 0x01, 0x00)]);
  await assert.rejects(
    () => BoardVmSession.connect(transport, { ...options, requestTimeoutMs: 100 }),
    (error) => error instanceof BoardVmError && error.code === "InvalidCobs",
  );
  assert.equal(transport.closed, true);
});

test("response frames may arrive in arbitrary TCP-like fragments", async () => {
  const transport = fake((request) => splitEvery(defaultReply(request), [1, 1, 2, 3, 1, 5]));
  const session = await BoardVmSession.connect(transport, options);
  assert.deepEqual(await session.ping(0xfeed_beef), { nonce: 0xfeed_beef });
  await session.close();
});

test("malformed PONG payload and unsolicited frame bytes close the session", async (t) => {
  await t.test("malformed payload", async () => {
    const transport = fake((request) => [defaultReply(request, request.messageType === MESSAGE_PING ? { payload: Uint8Array.of(1, 2, 3) } : {})]);
    const session = await BoardVmSession.connect(transport, options);
    await expectCode("InputTooShort", session.ping(1));
    assert.equal(transport.closed, true);
  });
  await t.test("wrong echoed nonce", async () => {
    const transport = fake((request) => {
      if (request.messageType !== MESSAGE_PING) return [defaultReply(request)];
      return [defaultReply(request, { payload: encodePong({ nonce: decodePing(request.payload).nonce + 1 }) })];
    });
    const session = await BoardVmSession.connect(transport, options);
    await expectCode("UnexpectedResponse", session.ping(41));
    assert.equal(transport.closed, true);
  });
  await t.test("trailing frame bytes", async () => {
    const transport = fake((request) => {
      const frame = defaultReply(request);
      return request.messageType === MESSAGE_PING ? [new Uint8Array([...frame, ...frame])] : [frame];
    });
    const session = await BoardVmSession.connect(transport, options);
    await expectCode("UnexpectedResponse", session.ping(1));
    assert.equal(transport.closed, true);
  });
  await t.test("empty transport chunk", async () => {
    const transport = fake((request) => request.messageType === MESSAGE_PING ? [new Uint8Array()] : [defaultReply(request)]);
    const session = await BoardVmSession.connect(transport, options);
    await expectCode("TransportFailure", session.ping(1));
    assert.equal(transport.closed, true);
  });
  await t.test("unbranded typed-array proxy chunk", async () => {
    const transport = fake((request) => {
      if (request.messageType !== MESSAGE_PING) return [defaultReply(request)];
      return [new Proxy(defaultReply(request), {})];
    });
    transport.push = function (bytes) {
      this.queued.push(bytes);
    };
    const session = await BoardVmSession.connect(transport, options);
    await expectCode("TransportFailure", session.ping(1));
    assert.equal(transport.closed, true);
  });
});

test("a mismatched PONG closes before a queued caller can write another request", async () => {
  const transport = fake((request) => {
    if (request.messageType !== MESSAGE_PING) return [defaultReply(request)];
    return [defaultReply(request, { payload: encodePong({ nonce: decodePing(request.payload).nonce + 1 }) })];
  });
  const session = await BoardVmSession.connect(transport, options);
  const originalExchange = session.exchange.bind(session);
  let resolveContender;
  const contender = new Promise((resolve) => { resolveContender = resolve; });
  session.exchange = (...args) => {
    const result = originalExchange(...args);
    if (args[0] !== MESSAGE_PING) return result;
    // A reaction registered here runs after exchange settles but before
    // ping's continuation validates a PONG returned by the old implementation.
    return result.finally(() => {
      void session.ping(2).then(
        () => resolveContender("resolved"),
        (error) => resolveContender(error instanceof BoardVmError ? error.code : "unexpected"),
      );
    });
  };

  await expectCode("UnexpectedResponse", session.ping(1));
  assert.ok(["RequestInFlight", "SessionClosed"].includes(await contender));
  assert.equal(transport.writes.filter((wire) => decodeFrame(wire).messageType === MESSAGE_PING).length, 1);
  assert.equal(transport.closed, true);
});

test("concurrent requests are rejected without disturbing the active request", async () => {
  let holdPing = false;
  const transport = fake((request) => {
    if (request.messageType === MESSAGE_PING && !holdPing) {
      holdPing = true;
      return [];
    }
    return [defaultReply(request)];
  });
  const session = await BoardVmSession.connect(transport, { ...options, requestTimeoutMs: 5_000 });
  const first = session.ping(1);
  await new Promise((resolve) => setImmediate(resolve));
  await expectCode("RequestInFlight", session.ping(2));
  await session.close();
  await expectCode("InputTooShort", first);
  assert.equal(transport.readsOutstanding, 0);
});

test("timeout closes the session and releases its pending read", async () => {
  let answeredPing = false;
  const transport = fake((request) => {
    if (request.messageType === MESSAGE_PING && !answeredPing) {
      answeredPing = true;
      return [];
    }
    return [defaultReply(request)];
  });
  const session = await BoardVmSession.connect(transport, { ...options, requestTimeoutMs: 20 });
  await expectCode("RequestTimeout", session.ping(1));
  assert.equal(transport.closed, true);
  assert.equal(transport.readsOutstanding, 0);
  await expectCode("SessionClosed", session.ping(1));
});

test("request timeout does not await a custom transport close that never settles", async () => {
  const transport = fake((request) => request.messageType === MESSAGE_PING ? [] : [defaultReply(request)]);
  const close = transport.close.bind(transport);
  let closeStarted = false;
  transport.close = async () => {
    await close();
    closeStarted = true;
    await new Promise(() => undefined);
  };
  const session = await BoardVmSession.connect(transport, { ...options, requestTimeoutMs: 20 });
  const outcome = await Promise.race([
    expectCode("RequestTimeout", session.ping(1)),
    new Promise((_, reject) => setTimeout(() => reject(new Error("timeout was blocked by close")), 250)),
  ]);
  assert.equal(outcome, undefined);
  assert.equal(closeStarted, true);
  assert.equal(transport.readsOutstanding, 0);
});

test("close is idempotent and preserves the active request failure if close rejects", async () => {
  const transport = fake((request) => request.messageType === MESSAGE_PING ? [] : [defaultReply(request)]);
  const close = transport.close.bind(transport);
  transport.close = async () => {
    await close();
    throw new Error("close error");
  };
  const session = await BoardVmSession.connect(transport, options);
  const request = session.ping(1);
  await new Promise((resolve) => setImmediate(resolve));
  await session.close().catch(() => undefined);
  await expectCode("InputTooShort", request);
  await session.close().catch(() => undefined);
  assert.equal(transport.closed, true);
});

test("EOF during a partial response fails closed and closes the transport", async () => {
  const transport = new ScriptedTransport((request) => [defaultReply(request)]);
  transport.write = async (bytes) => {
    const request = decodeFrame(bytes);
    transport.writes.push(bytes.slice());
    if (request.messageType === MESSAGE_PING) {
      transport.push(defaultReply(request).slice(0, -1));
      transport.end();
    } else {
      for (const chunk of [defaultReply(request)]) transport.push(chunk);
    }
  };
  const session = await BoardVmSession.connect(transport, options);
  await expectCode("InputTooShort", session.ping(1));
  assert.equal(transport.closed, true);
});

test("an explicit localhost TCP peer performs fragmented HELLO and PING exchange", async (t) => {
  let peerSockets = 0;
  const server = createServer((socket) => {
    peerSockets += 1;
    let buffered = Buffer.alloc(0);
    socket.on("data", (chunk) => {
      buffered = Buffer.concat([buffered, chunk]);
      for (;;) {
        const terminator = buffered.indexOf(0);
        if (terminator < 0) break;
        const wire = buffered.subarray(0, terminator + 1);
        buffered = buffered.subarray(terminator + 1);
        const request = decodeFrame(wire);
        const response = defaultReply(request);
        socket.write(response.subarray(0, 4));
        setTimeout(() => socket.write(response.subarray(4)), 1);
      }
    });
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  t.after(() => new Promise((resolve) => server.close(resolve)));
  const address = server.address();
  assert.ok(address && typeof address === "object");
  const session = await BoardVmSession.connectTcp({
    host: "127.0.0.1",
    port: address.port,
    hostName: "tcp-test",
    hostNonce: 3,
    requestTimeoutMs: 500,
  });
  assert.deepEqual(await session.ping(9), { nonce: 9 });
  await session.close();
  assert.equal(peerSockets, 1);
});

test("TCP target validation rejects coercion and unsafe syntax before connecting", async () => {
  for (const target of [
    { host: "127.0.0.1", port: "3" },
    { host: "127.0.0.1", port: 3n },
    { host: "127.0.0.1", port: 0 },
    { host: "127.0.0.1", port: 65_536 },
    { host: "bad/path", port: 80 },
    { host: "   ", port: 80 },
  ]) {
    await expectCode("InvalidField", connectTcp(target));
  }
  assert.equal(MESSAGE_PONG, 0x15);
});

test("TCP transport bounds queued input and drains bytes before EOF", async (t) => {
  const server = createServer((socket) => {
    socket.write(Buffer.from([0x41, 0x00, 0x42]));
    socket.end();
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  t.after(() => new Promise((resolve) => server.close(resolve)));
  const address = server.address();
  const transport = await connectTcp({ host: "127.0.0.1", port: address.port, maxQueuedBytes: 16 });
  await new Promise((resolve) => setTimeout(resolve, 5));
  assert.deepEqual(await transport.read(), Uint8Array.of(0x41, 0, 0x42));
  assert.equal(await transport.read(), null);
  await transport.close();
  await transport.close();
  await assert.rejects(transport.write(Uint8Array.of(1)), /closed/);
});

test("TCP transport rejects a chunk larger than its read queue and closes the socket", async (t) => {
  const server = createServer((socket) => socket.write(Buffer.alloc(33, 0x41)));
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  t.after(() => new Promise((resolve) => server.close(resolve)));
  const address = server.address();
  const transport = await connectTcp({ host: "127.0.0.1", port: address.port, maxQueuedBytes: 32 });
  await new Promise((resolve) => setTimeout(resolve, 5));
  await assert.rejects(transport.read(), (error) => error instanceof BoardVmError && error.code === "PayloadTooLarge");
  await transport.close();
});


test("TCP transport rejects a second pending read and Uint16 write, then close resolves the first", { timeout: 5000 }, async (t) => {
  let transport;
  let peerBytes = 0;
  let acceptPeer;
  let observeData;
  const acceptedPeer = new Promise((resolve) => { acceptPeer = resolve; });
  const firstData = new Promise((resolve) => { observeData = resolve; });
  const peers = new Set();
  const server = createServer((socket) => {
    peers.add(socket);
    socket.on("data", (chunk) => {
      peerBytes += chunk.length;
      observeData(Array.from(chunk));
    });
    acceptPeer(socket);
  });
  t.after(async () => {
    for (const peer of peers) peer.destroy();
    if (transport) await transport.close().catch(() => undefined);
    if (server.listening) {
      await new Promise((resolve, reject) => {
        server.close((error) => error ? reject(error) : resolve());
      });
    }
  });

  await new Promise((resolve, reject) => {
    const failed = (error) => { server.off("listening", listening); reject(error); };
    const listening = () => { server.off("error", failed); resolve(); };
    server.once("error", failed);
    server.once("listening", listening);
    server.listen(0, "127.0.0.1");
  });
  const address = server.address();
  assert.ok(address && typeof address === "object");
  transport = await connectTcp({ host: "127.0.0.1", port: address.port, maxQueuedBytes: 16 });
  const peer = await acceptedPeer;
  const peerClosed = new Promise((resolve) => peer.once("close", resolve));

  let settledA = false;
  const pendingA = transport.read().then((value) => { settledA = true; return value; });
  await assert.rejects(transport.read(), (error) => {
    assert.ok(error instanceof BoardVmError);
    assert.equal(error.code, "RequestInFlight");
    return true;
  });
  await assert.rejects(transport.write(new Uint16Array([0x4142])), (error) => {
    assert.ok(error instanceof BoardVmError);
    assert.equal(error.code, "InvalidField");
    return true;
  });
  assert.equal(peerBytes, 0);
  await transport.write(Uint8Array.of(0x5a));
  assert.deepEqual(await firstData, [0x5a]);
  assert.equal(peerBytes, 1);
  assert.equal(settledA, false);

  const closeA = transport.close();
  const closeB = transport.close();
  await Promise.all([closeA, closeB]);
  assert.equal(await pendingA, null);
  assert.equal(await transport.read(), null);
  await assert.rejects(transport.write(Uint8Array.of(0x51)), (error) => {
    assert.ok(error instanceof BoardVmError);
    assert.equal(error.code, "SessionClosed");
    return true;
  });
  await peerClosed;
  assert.equal(peerBytes, 1);
});

test("TCP transport resolves a pending read with null on clean EOF", { timeout: 5000 }, async (t) => {
  let transport;
  let acceptPeer;
  const acceptedPeer = new Promise((resolve) => { acceptPeer = resolve; });
  const peers = new Set();
  const server = createServer((socket) => {
    peers.add(socket);
    acceptPeer(socket);
  });
  t.after(async () => {
    for (const peer of peers) peer.destroy();
    if (transport) await transport.close().catch(() => undefined);
    if (server.listening) {
      await new Promise((resolve, reject) => {
        server.close((error) => error ? reject(error) : resolve());
      });
    }
  });

  await new Promise((resolve, reject) => {
    const failed = (error) => { server.off("listening", listening); reject(error); };
    const listening = () => { server.off("error", failed); resolve(); };
    server.once("error", failed);
    server.once("listening", listening);
    server.listen(0, "127.0.0.1");
  });
  const address = server.address();
  assert.ok(address && typeof address === "object");
  transport = await connectTcp({ host: "127.0.0.1", port: address.port, maxQueuedBytes: 16 });
  const peer = await acceptedPeer;
  const peerClosed = new Promise((resolve) => peer.once("close", resolve));
  const pendingRead = transport.read();
  peer.resume();
  peer.end();
  assert.equal(await pendingRead, null);
  assert.equal(await transport.read(), null);
  await transport.close();
  await peerClosed;
});
test("TCP transport rejects a pending read when peer resets", { timeout: 5000 }, async (t) => {
  let transport;
  let resolveAcceptedPeer;
  const acceptedPeer = new Promise((resolve) => { resolveAcceptedPeer = resolve; });
  const peers = new Set();
  const fixtureErrors = [];
  const server = createServer((socket) => {
    peers.add(socket);
    socket.on("error", (error) => fixtureErrors.push(error));
    resolveAcceptedPeer(socket);
  });
  t.after(async () => {
    for (const peer of peers) peer.destroy();
    const serverClosing = server.listening
      ? new Promise((resolve, reject) => {
        server.close((error) => error ? reject(error) : resolve());
      })
      : Promise.resolve();
    const transportClosing = transport ? transport.close() : Promise.resolve();
    await Promise.all([serverClosing, transportClosing]);
    assert.deepEqual(fixtureErrors, []);
  }, { timeout: 5000 });
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => {
      server.off("error", reject);
      resolve();
    });
  });
  const address = server.address();
  assert.ok(address && typeof address !== "string");
  transport = await connectTcp({ host: "127.0.0.1", port: address.port });
  const peer = await acceptedPeer;
  const peerClosed = new Promise((resolve) => peer.once("close", resolve));
  const pendingReadFailure = assert.rejects(transport.read(), (error) => {
    assert.ok(error instanceof BoardVmError);
    assert.equal(error.code, "TransportFailure");
    assert.equal(error.message, "TCP transport failed");
    return true;
  });
  peer.resetAndDestroy();
  await Promise.all([pendingReadFailure, peerClosed]);
  assert.deepEqual(fixtureErrors, []);
  await assert.rejects(transport.read(), (error) => {
    assert.ok(error instanceof BoardVmError);
    assert.equal(error.code, "TransportFailure");
    assert.equal(error.message, "TCP transport failed");
    return true;
  });
});
