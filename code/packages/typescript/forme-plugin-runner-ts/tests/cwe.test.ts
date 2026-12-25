/**
 * Hostile-input tests for the plugin runner's wire boundary.  The host on the
 * other end of the pipe is treated as untrusted: each test emulates one CWE
 * class and shows the decoder refuses it instead of crashing, growing without
 * bound or polluting shared objects.
 */
import { PassThrough } from "node:stream";
import { assertProperty, describe, expect, Gen, it, mutateSequence } from "@coding-adventures/test-bootstrap";
import {
  FrameDecoder,
  RunnerProtocolError,
  RunnerRpcPeer,
  decodeWireValue,
  encodeFrame,
} from "../src/wire.js";

const limits = { maxFrameBytes: 64 * 1024, maxHeaderBytes: 256 };
const frame = (payload: string): Buffer =>
  Buffer.from(`Content-Length: ${Buffer.byteLength(payload)}\r\n\r\n${payload}`);

/** The only acceptable outcomes for hostile bytes: messages, or a protocol error. */
function decodeSafely(bytes: Uint8Array): "accepted" | "refused" {
  try {
    const decoder = new FrameDecoder(limits);
    decoder.push(bytes);
    decoder.finish();
    return "accepted";
  } catch (error) {
    if (error instanceof RunnerProtocolError) return "refused";
    throw error;
  }
}

describe("CWE suite: plugin runner wire", () => {
  it("CWE-20: mutated frames are either decoded or refused with a protocol error", () => {
    const valid = encodeFrame({ jsonrpc: "2.0", id: 1, method: "stage.run", params: { input: new Uint8Array([1, 2]) } });
    let refused = 0;
    for (let seed = 1; seed <= 500; seed += 1) {
      if (decodeSafely(mutateSequence(new Uint8Array(valid), seed, 4)) === "refused") refused += 1;
    }
    expect(refused).toBeGreaterThan(0);
  });

  it("CWE-20: arbitrary bytes never escape the protocol error type", () => {
    assertProperty(Gen.bytes(0, 512), bytes => {
      decodeSafely(bytes);
      return true;
    });
  });

  it("CWE-400: refuses an unterminated header and an oversized declared length", () => {
    expect(() => new FrameDecoder(limits).push(Buffer.alloc(limits.maxHeaderBytes + 1, 0x41)))
      .toThrow(/header exceeds/);
    expect(() => new FrameDecoder(limits).push(Buffer.from("Content-Length: 4294967296\r\n\r\n")))
      .toThrow(/payload exceeds/);
  });

  it("CWE-190: refuses lengths beyond safe integers, negative, signed or padded", () => {
    for (const length of ["9007199254740993", "99999999999999999999999999", "-1", "+5", "05", "1e3", "0x10"]) {
      expect(() => new FrameDecoder(limits).push(Buffer.from(`Content-Length: ${length}\r\n\r\n`)))
        .toThrow(RunnerProtocolError);
    }
    expect(() => new FrameDecoder(limits).push(
      Buffer.from("Content-Length: 2\r\nContent-Length: 2\r\n\r\n{}"),
    )).toThrow(/exactly one/);
  });

  it("CWE-674: deeply nested input is refused, not a stack overflow", () => {
    const depth = 30_000;
    const nested = `{"a":${"[".repeat(depth)}${"]".repeat(depth)}}`;
    expect(["accepted", "refused"]).toContain(decodeSafely(frame(nested)));
    let value: unknown = 1;
    for (let index = 0; index < 100_000; index += 1) value = [value];
    // Outbound too: a runaway structure fails as an error the peer can report.
    expect(() => encodeFrame({ value }, limits.maxFrameBytes)).toThrow(Error);
  });

  it("CWE-674: refuses a circular outbound value", () => {
    const circular: Record<string, unknown> = {};
    circular.self = circular;
    expect(() => encodeFrame({ circular }, limits.maxFrameBytes)).toThrow(/circular/);
  });

  it("CWE-1321: __proto__ keys stay own data and never touch Object.prototype", () => {
    for (const payload of [
      '{"__proto__":{"polluted":true}}',
      '{"$forme":"escaped-object","entries":[["__proto__",{"polluted":true}]]}',
    ]) {
      const decoded = decodeWireValue(JSON.parse(payload)) as Record<string, unknown>;
      expect(Object.prototype.hasOwnProperty.call(decoded, "__proto__")).toBe(true);
      expect(Object.getPrototypeOf(decoded)).toBe(Object.prototype);
      expect(({} as Record<string, unknown>).polluted).toBeUndefined();
    }
  });

  it("CWE-20: refuses forged byte and escaped-object envelopes", () => {
    for (const payload of [
      '{"$forme":"bytes","base64":"%%%%"}',
      '{"$forme":"bytes","base64":"QR=="}',
      '{"$forme":"escaped-object","entries":[["a",1],["a",2]]}',
      '{"$forme":"escaped-object","entries":[[1,2]]}',
    ]) {
      expect(decodeSafely(frame(payload))).toBe("refused");
    }
  });

  it("CWE-703: a throwing or rejecting request handler becomes an error response", async () => {
    const faults: Array<() => Promise<unknown>> = [
      () => { throw new Error("sync fault"); },
      async () => { throw null; },
      async () => ({ big: 1n }),
    ];
    for (const fault of faults) {
      const input = new PassThrough();
      const output = new PassThrough();
      const reply = new Promise<Buffer>(resolve => output.once("data", resolve));
      const peer = new RunnerRpcPeer({
        ...limits, input, output,
        onRequest: fault,
        onNotification: () => undefined,
      });
      const running = peer.run().catch(() => undefined);
      input.write(encodeFrame({ jsonrpc: "2.0", id: 1, method: "x" }));
      const [message] = new FrameDecoder(limits).push(await reply);
      expect((message as { error: { code: number } }).error.code).toBe(-32603);
      peer.shutdown();
      await running;
    }
  });
});
