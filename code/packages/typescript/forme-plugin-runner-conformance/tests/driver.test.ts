import { Buffer } from "node:buffer";
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  ConformanceFrameDecoder,
  RunnerConformanceError,
  RunnerRemoteError,
  RunnerSession,
  decodeWireValue,
  encodeFrame,
  encodeWireValue,
  type RunnerCommand,
} from "../src/index.js";

async function expectRejects(
  promise: Promise<unknown>,
  expected?: RegExp | (new (...args: never[]) => Error),
): Promise<unknown> {
  let caught: unknown;
  try {
    await promise;
  } catch (err) {
    caught = err;
  }
  expect(caught instanceof Error).toBe(true);
  if (expected instanceof RegExp) {
    expect(expected.test((caught as Error).message)).toBe(true);
  } else if (typeof expected === "function") {
    expect(caught instanceof expected).toBe(true);
  }
  return caught;
}

function command(
  source: string,
  timeoutMs = 1_000,
  extraArgs: readonly string[] = [],
): RunnerCommand {
  return {
    executable: process.execPath,
    args: ["--input-type=module", "--eval", source, ...extraArgs],
    modeArgument: false,
    timeoutMs,
    expectedRunner: "fake",
    expectedRunnerVersion: "0",
  };
}

const STATIC_WRITER_SOURCE =
  'process.stdin.once("data",()=>{const[stderr="",bytes=""]=process.argv.slice(1);process.stderr.write(stderr);process.stdout.write(Buffer.from(bytes,"base64"));});setTimeout(()=>{},5000);';

function writerCommand(
  messages: readonly Readonly<Record<string, unknown>>[],
  stderr = "",
  timeoutMs = 1_000,
): RunnerCommand {
  const bytes = Buffer.concat(messages.map(message => encodeFrame(message))).toString("base64");
  return command(STATIC_WRITER_SOURCE, timeoutMs, [stderr, bytes]);
}

describe("conformance wire codec", () => {
  it("round-trips bytes, arrays, ordinary objects, and reserved-looking objects", () => {
    const value = {
      bytes: new Uint8Array([0, 255]),
      list: [null, true, 4, "x"],
      reserved: { $forme: "bytes", base64: "plain", nested: { ok: true } },
    };
    expect(decodeWireValue(encodeWireValue(value))).toEqual(value);
    expect(decodeWireValue({ plain: { value: 1 } })).toEqual({ plain: { value: 1 } });
  });

  it("rejects circular values, oversized output, and malformed envelopes", () => {
    const circular: Record<string, unknown> = {};
    circular.self = circular;
    expect(() => encodeWireValue(circular)).toThrow(/circular/);
    expect(() => encodeFrame({ value: "too large" }, 1)).toThrow(/bound/);
    expect(() => encodeFrame({ value: new Uint8Array(4096) }, 4096)).toThrow(/bound/);
    expect(() => decodeWireValue({ $forme: "bytes", base64: "!" })).toThrow(/canonical/);
    expect(() => decodeWireValue({ $forme: "escaped-object", entries: [["x", 1], ["x", 2]] })).toThrow(/escaped-object/);
    expect(() => decodeWireValue({ $forme: "escaped-object", entries: ["bad"] })).toThrow(/escaped-object/);
  });

  it("preflights every JSON and binary shape before encoding", () => {
    const omitted = () => undefined;
    const rich = {
      nullValue: null,
      text: '"\\\b\f\n\r\t\u0001é漢😀\ud800',
      finite: 1.5,
      nonFinite: Number.NaN,
      yes: true,
      no: false,
      array: [undefined, omitted, Symbol("omitted"), 1, 2],
      object: { kept: 1, undefined, omitted, symbol: Symbol("omitted"), second: 2 },
      reserved: { $forme: "ordinary", first: 1, second: 2 },
      bytes: new Uint8Array([1, 2, 3]),
    };
    expect(() => encodeFrame(rich, 4096)).not.toThrow();
    expect(() => encodeFrame({ value: 1n }, 4096)).toThrow(/BigInt/);
    const circular: Record<string, unknown> = {};
    circular.self = circular;
    expect(() => encodeFrame(circular, 4096)).toThrow(/circular/);
  });

  it("decodes fragmented and adjacent frames with canonical bounds", () => {
    const decoder = new ConformanceFrameDecoder(128, 64);
    const first = encodeFrame({ jsonrpc: "2.0", id: 1, result: null });
    const second = encodeFrame({ jsonrpc: "2.0", method: "log", params: {} });
    expect(decoder.push(first.subarray(0, 8))).toEqual([]);
    expect(decoder.push(Buffer.concat([first.subarray(8), second]))).toEqual([
      { jsonrpc: "2.0", id: 1, result: null },
      { jsonrpc: "2.0", method: "log", params: {} },
    ]);
  });

  const invalidFrameCases: Array<[string, ConformanceFrameDecoder, Buffer]> = [
    ["header bound", new ConformanceFrameDecoder(128, 4), Buffer.from("Content-Length: 1")],
    ["header terminator bound", new ConformanceFrameDecoder(128, 4), Buffer.from("12345\r\n\r\n")],
    ["missing length", new ConformanceFrameDecoder(128, 64), Buffer.from("X: 1\r\n\r\n")],
    ["duplicate length", new ConformanceFrameDecoder(128, 64), Buffer.from("Content-Length: 1\r\nContent-Length: 1\r\n\r\n")],
    ["noncanonical length", new ConformanceFrameDecoder(128, 64), Buffer.from("Content-Length: 01\r\n\r\n")],
    ["frame bound", new ConformanceFrameDecoder(1, 64), Buffer.from("Content-Length: 2\r\n\r\n")],
    ["invalid json", new ConformanceFrameDecoder(128, 64), Buffer.from("Content-Length: 1\r\n\r\n{")],
    ["non-object json", new ConformanceFrameDecoder(128, 64), Buffer.from("Content-Length: 4\r\n\r\nnull")],
  ];
  for (const [label, decoder, bytes] of invalidFrameCases) {
    it(`rejects ${label}`, () => {
      let caught: unknown;
      try {
        decoder.push(bytes);
      } catch (err) {
        caught = err;
      }
      expect(caught instanceof RunnerConformanceError).toBe(true);
    });
  }
});

describe("runner session fail-closed behavior", () => {
  it("accepts a bounded response and records notifications", async () => {
    const session = new RunnerSession(writerCommand([
      { jsonrpc: "2.0", method: "log", params: { message: "ok" } },
      { jsonrpc: "2.0", id: 1, result: { ok: true } },
    ], "diagnostic"), "ignored");
    expect(await session.request("test", {})).toEqual({ ok: true });
    expect(session.notifications).toEqual([{ jsonrpc: "2.0", method: "log", params: { message: "ok" } }]);
    await session.terminate();
    const exitInfo = await session.waitForExit();
    expect(exitInfo.signal).toBe("SIGTERM");
    expect(exitInfo.stderr).toBe("diagnostic");
    expect(() => session.beginRequest("late", {})).toThrow(/closed/);
    expect(() => session.writeRaw(new Uint8Array())).toThrow(/closed/);
    await session.terminate();
  });

  it("surfaces canonical remote errors", async () => {
    const session = new RunnerSession(writerCommand([
      { jsonrpc: "2.0", id: 1, error: { code: -32001, message: "denied", data: { capability: "x" } } },
    ]), "ignored");
    const err = await expectRejects(session.request("test", {}), RunnerRemoteError) as RunnerRemoteError;
    expect(err.name).toBe("RunnerRemoteError");
    expect(err.rpcCode).toBe(-32001);
    expect(err.message).toBe("denied");
    expect(err.data).toEqual({ capability: "x" });
    await session.terminate();
  });

  const malformedMessageCases: Array<[string, Record<string, unknown>]> = [
    ["jsonrpc", { jsonrpc: "1.0", id: 1, result: null }],
    ["response id", { jsonrpc: "2.0", id: -1, result: null }],
    ["unknown id", { jsonrpc: "2.0", id: 2, result: null }],
    ["result xor error", { jsonrpc: "2.0", id: 1, result: null, error: null }],
    ["missing result", { jsonrpc: "2.0", id: 1 }],
    ["malformed error", { jsonrpc: "2.0", id: 1, error: { code: "bad", message: 1 } }],
    ["request id", { jsonrpc: "2.0", id: 1, method: "ctx.test", params: {} }],
    ["request params", { jsonrpc: "2.0", id: -1, method: "ctx.test", params: [] }],
  ];
  for (const [label, message] of malformedMessageCases) {
    it(`rejects malformed ${label} messages`, async () => {
      const session = new RunnerSession(writerCommand([message]), "ignored");
      await expectRejects(session.request("test", {}), RunnerConformanceError);
      await session.terminate();
    });
  }

  it("times out a silent runner and validates timeout configuration", async () => {
    expect(() => new RunnerSession(command("setTimeout(()=>{},5000)", 0), "ignored")).toThrow(/timeout/);
    expect(() => new RunnerSession(command("setTimeout(()=>{},5000)", 60_001), "ignored")).toThrow(/timeout/);
    const session = new RunnerSession(command("setTimeout(()=>{},5000)", 20), "ignored");
    await expectRejects(session.request("silent", {}), /timed out/);
    await session.terminate();
  });

  it("retires a timed-out runner and escalates when SIGTERM can be ignored", async () => {
    const session = new RunnerSession(command('process.on("SIGTERM",()=>{});setTimeout(()=>{},5000)', 200), "ignored");
    await expectRejects(session.request("silent", {}), /timed out/);
    // Windows terminates child processes immediately for SIGTERM, so the
    // handler cannot keep this fixture alive long enough to exercise SIGKILL.
    const expectedSignal = process.platform === "win32" ? "SIGTERM" : "SIGKILL";
    const exitInfo = await session.waitForExit();
    expect(exitInfo.signal).toBe(expectedSignal);
  });

  it("kills runners that exceed aggregate stdout and queued-work bounds", async () => {
    const stdoutFlood = new RunnerSession(command(
      'process.stdin.once("data",async()=>{const payload=Buffer.from(JSON.stringify({jsonrpc:"2.0",method:"log",params:{padding:"x".repeat(3900)}}));const frame=Buffer.concat([Buffer.from(`Content-Length: ${payload.length}\\r\\n\\r\\n`),payload]);for(let i=0;i<70;i++){process.stdout.write(frame);await new Promise(resolve=>setTimeout(resolve,1));}});setTimeout(()=>{},5000)',
      1_000,
    ), "ignored");
    await expectRejects(stdoutFlood.request("test", {}), /stdout exceeds/);
    const stdoutExit = await stdoutFlood.waitForExit();
    expect(typeof stdoutExit.signal).toBe("string");

    const requests = Array.from({ length: 65 }, (_, index) => ({
      jsonrpc: "2.0", id: -(index + 1), method: "ctx.block", params: {},
    }));
    const queuedFlood = new RunnerSession(writerCommand(requests, "", 1_000), "ignored");
    queuedFlood.onRequest(async () => new Promise<never>(() => undefined));
    await expectRejects(queuedFlood.request("test", {}), /queued work exceeds/);
    await queuedFlood.terminate();
  });

  it("kills runners that exceed the notification lifetime bound", async () => {
    const frames = Array.from({ length: 257 }, () => encodeFrame({
      jsonrpc: "2.0", method: "log", params: {},
    }).toString("base64"));
    const source = 'process.stdin.once("data",async()=>{for(const frame of process.argv.slice(1)){process.stdout.write(Buffer.from(frame,"base64"));await new Promise(resolve=>setTimeout(resolve,1));}});setTimeout(()=>{},15000);';
    // Windows timer granularity can make 257 deliberate yields exceed one
    // second even though the runner is healthy and continuously producing.
    const session = new RunnerSession(command(source, 10_000, frames), "ignored");
    await expectRejects(session.request("test", {}), /notification count exceeds/);
    await session.terminate();
  });

  it("reports spawn failures", async () => {
    const session = new RunnerSession({
      ...command(""),
      executable: "/definitely/missing/forme-runner",
    }, "ignored");
    await expectRejects(session.request("test", {}), /could not be started/);
  });
});
