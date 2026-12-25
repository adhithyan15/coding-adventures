/**
 * The plugin host's job is to survive a plugin it does not trust.  Each test
 * emulates one CWE class at the three places a plugin can reach it: the wire,
 * the capability mediator and discovery on disk.
 */
import { mkdir, mkdtemp, open, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { PassThrough } from "node:stream";
import { afterEach, assertProperty, describe, expect, Gen, it, mutateSequence } from "@coding-adventures/test-bootstrap";
import {
  frozenClock,
  inMemoryCache,
  inMemoryEventBus,
  neverCancelledToken,
  noOpTelemetryEmitter,
  silentLogger,
  type StageContext,
} from "@coding-adventures/forme-stage";
import {
  decodeWireValue,
  discoverPlugins,
  encodeFrame,
  FrameDecoder,
  mediateCapabilityRequest,
  PluginHostError,
  RpcFault,
  RpcPeer,
} from "../src/index.js";

const roots: string[] = [];
afterEach(async () => {
  await Promise.all(roots.splice(0).map(root => rm(root, { recursive: true, force: true })));
});

const limits = { maxFrameBytes: 1 << 20, maxHeaderBytes: 128 };
const frame = (payload: string): Buffer =>
  Buffer.concat([Buffer.from(`Content-Length: ${Buffer.byteLength(payload)}\r\n\r\n`), Buffer.from(payload)]);

/** A context whose every backend records the call that reached it. */
function recordingContext(reached: string[], fetch?: StageContext["network"]["fetch"]): StageContext {
  const unreachable = async (): Promise<never> => { throw new Error("not used"); };
  return {
    logger: silentLogger(),
    cancellation: neverCancelledToken(),
    time: frozenClock({ timestamp: 123 }),
    cache: inMemoryCache(),
    telemetry: noOpTelemetryEmitter(),
    storage: {
      read: unreachable,
      async readBounded(path) { reached.push(path); return new Uint8Array(); },
      async write(path) { reached.push(path); },
      async exists(path) { reached.push(path); return true; },
      async *list(path) { reached.push(path); },
      async *watch(path) { reached.push(path); },
      async remove(path) { reached.push(path); },
      async stat(path) { reached.push(path); return { size: 0, mtimeMs: 0, type: "file" }; },
    },
    network: { fetch: fetch ?? (async url => { reached.push(String(url)); return new Response("ok"); }) },
    env: { async get(name) { reached.push(name); return "secret"; }, getOrThrow: unreachable },
    filesystem: {
      readAbsolute: unreachable,
      async readAbsoluteBounded(path) { reached.push(path); return new Uint8Array(); },
      async writeAbsolute(path) { reached.push(path); },
      async homeDir() { return "/h"; },
      async tempDir() { return "/t"; },
    },
    shell: { async run() { reached.push("shell"); return { exitCode: 0, stdout: new Uint8Array(), stderr: new Uint8Array() }; } },
    events: inMemoryEventBus(),
  };
}

describe("CWE suite: plugin wire protocol", () => {
  it("CWE-20: mutated frames only ever yield messages or a thrown Error", () => {
    const seed = [...encodeFrame({ jsonrpc: "2.0", id: -1, method: "m", params: { b: new Uint8Array([1, 2]) } })];
    assertProperty(Gen.u64(), value => {
      const bytes = Uint8Array.from(mutateSequence(Uint8Array.from(seed), value, 6));
      const decoder = new FrameDecoder(limits);
      try {
        decoder.push(bytes);
        decoder.finish();
      } catch (error) {
        return error instanceof Error;
      }
      return true;
    });
  });

  it("CWE-20: arbitrary chunking of arbitrary bytes cannot escape as a non-Error", () => {
    assertProperty(Gen.bytes(0, 200), bytes => {
      const decoder = new FrameDecoder(limits);
      try {
        for (let at = 0; at < bytes.length; at += 7) decoder.push(bytes.subarray(at, at + 7));
      } catch (error) {
        return error instanceof PluginHostError;
      }
      return true;
    });
  });

  it("CWE-400: a huge or non-canonical length is refused before any payload is buffered", () => {
    for (const length of ["1048577", "99999999999999999999", "007", "1e3", "+1", "0x10"]) {
      expect(() => new FrameDecoder(limits).push(Buffer.from(`Content-Length: ${length}\r\n\r\n`)))
        .toThrow(PluginHostError);
    }
    expect(() => new FrameDecoder(limits).push(Buffer.alloc(4096, "a"))).toThrow(/HEADER_TOO_LARGE/);
  });

  it("CWE-1321: prototype keys arrive as plain data", () => {
    const [message] = new FrameDecoder(limits).push(frame(
      '{"jsonrpc":"2.0","result":{"__proto__":{"polluted":1},"e":{"$forme":"escaped-object","entries":[["__proto__",{"polluted":2}]]}}}',
    ));
    expect(message).toBeDefined();
    expect(({} as Record<string, unknown>).polluted).toBeUndefined();
  });

  it("CWE-674: a deeply nested payload fails the peer instead of crashing the host", async () => {
    const depth = 200_000;
    const output = new PassThrough();
    const fatal: Error[] = [];
    let died!: () => void;
    const dead = new Promise<void>(resolve => { died = resolve; });
    const peer = new RpcPeer({
      input: new PassThrough(), output, ...limits, requestTimeoutMs: 60_000,
      onRequest: async () => null,
      onNotification: () => {},
      onFatal: error => { fatal.push(error); died(); },
    });
    peer.start();
    const pending = expect(peer.request("m", {})).rejects.toBeInstanceOf(Error);
    output.write(frame(`{"jsonrpc":"2.0","result":${"[".repeat(depth)}${"]".repeat(depth)}}`));
    await dead;
    await pending;
    expect(fatal).toHaveLength(1);
    expect(() => decodeWireValue(JSON.parse(`${"[".repeat(depth)}${"]".repeat(depth)}`))).toThrow(Error);
  });
});

describe("CWE suite: capability mediation", () => {
  const storageMethods = ["read", "write", "exists", "stat", "list", "watch", "remove"];
  const everything = [
    "storage:read", "storage:write", "env:ALLOWED", "filesystem:user", "system:time:wallclock",
    "network:example.com",
  ];

  it("CWE-22: no storage method passes an absolute, NUL or dot-dot path to the backend", async () => {
    const pieces = ["..", ".", "", "a", "/", "\\", "\0"];
    const paths: string[] = ["/etc/passwd", "..\\x", "a/..", ""];
    assertProperty(Gen.list(1, 5, Gen.integer(0, pieces.length - 1)), indexes => {
      paths.push(indexes.map(index => pieces[Number(index)]).join("/"));
      return true;
    });
    const hostile = paths.filter(path =>
      path === "" || path.startsWith("/") || path.includes("\0") || path.split(/[\\/]/).includes(".."));
    const reached: string[] = [];
    const context = recordingContext(reached);
    for (const path of hostile) {
      for (const method of storageMethods) {
        await expect(mediateCapabilityRequest(
          `ctx.storage.${method}`, { path, bytes: "" }, context, everything, () => ({ kind: "stream-handle", streamId: 1 }),
        )).rejects.toBeInstanceOf(RpcFault);
      }
    }
    expect(reached).toEqual([]);
  });

  it("CWE-862: without a grant no method reaches a backend, and the shell never does", async () => {
    const reached: string[] = [];
    const context = recordingContext(reached);
    const params = { path: "/a", name: "ALLOWED", bytes: "", url: "https://example.com/" };
    for (const method of [
      "ctx.storage.read", "ctx.storage.write", "ctx.env.get", "ctx.filesystem.readAbsolute",
      "ctx.filesystem.writeAbsolute", "ctx.filesystem.homeDir", "ctx.network.fetch", "ctx.time.nowMs",
    ]) {
      await expect(mediateCapabilityRequest(method, params, context, [])).rejects.toMatchObject({ rpcCode: -32001 });
    }
    await expect(mediateCapabilityRequest("ctx.shell.run", { command: "id" }, context, ["system:shell", ...everything]))
      .rejects.toMatchObject({ rpcCode: -32001 });
    await expect(mediateCapabilityRequest("ctx.__proto__", {}, context, everything))
      .rejects.toMatchObject({ rpcCode: -32601 });
    expect(reached).toEqual([]);
  });

  it("CWE-918: lookalike hosts, userinfo tricks and internal addresses are not the granted host", async () => {
    const reached: string[] = [];
    for (const url of [
      "https://example.com.evil.test/", "https://evil.test/?h=example.com", "https://example.com@evil.test/",
      "https://notexample.com/", "http://127.0.0.1/", "http://169.254.169.254/latest/meta-data/",
      "file:///etc/passwd",
    ]) {
      await expect(mediateCapabilityRequest("ctx.network.fetch", { url }, recordingContext(reached), everything))
        .rejects.toMatchObject({ rpcCode: -32001 });
    }
    expect(reached).toEqual([]);
  });

  it("CWE-918/601: a redirect to an ungranted or internal target is not followed", async () => {
    for (const location of ["http://169.254.169.254/", "https://evil.test/", "//evil.test/x", "http://example.com/"]) {
      const reached: string[] = [];
      const context = recordingContext(reached, async url => {
        reached.push(String(url));
        return new Response(null, { status: 302, headers: { location } });
      });
      await expect(mediateCapabilityRequest("ctx.network.fetch", { url: "https://example.com/" }, context, everything))
        .rejects.toMatchObject({ rpcCode: -32001 });
      expect(reached).toEqual(["https://example.com/"]);
    }
  });

  it("CWE-770: oversized writes and responses stop at the bound", async () => {
    const reached: string[] = [];
    const huge = Buffer.alloc(2 * 1024 * 1024).toString("base64");
    for (const method of ["ctx.storage.write", "ctx.filesystem.writeAbsolute"]) {
      await expect(mediateCapabilityRequest(method, { path: method.includes("file") ? "/a" : "a", bytes: huge },
        recordingContext(reached), everything)).rejects.toMatchObject({ rpcCode: -32003 });
    }
    const endless = recordingContext(reached, async () => new Response(new ReadableStream({
      pull(controller) { controller.enqueue(new Uint8Array(64 * 1024)); },
    })));
    await expect(mediateCapabilityRequest("ctx.network.fetch", { url: "https://example.com/" }, endless, everything))
      .rejects.toMatchObject({ rpcCode: -32003 });
    expect(reached).toEqual([]);
  });
});

async function pluginDirectory(entry: string): Promise<{ root: string; plugin: string }> {
  const base = await mkdtemp(join(tmpdir(), "forme-host-cwe-"));
  roots.push(base);
  const root = join(base, "plugins");
  const plugin = join(root, "p");
  await mkdir(plugin, { recursive: true });
  await writeFile(join(base, "outside.mjs"), "// outside\n");
  await writeFile(join(plugin, "plugin.toml"), `manifestVersion = 1
[plugin]
name = "@example/hostile"
version = "1.0.0"
apiVersion = 2
[runtime]
kind = "node"
entry = "${entry}"
[[contributes.stages]]
id = "echo"
consumes = "ContentNode"
produces = "ContentNode"
`);
  return { root, plugin };
}

describe("CWE suite: plugin discovery", () => {
  it("CWE-22: refuses an entry that climbs out or is absolute", async () => {
    for (const entry of ["../../outside.mjs", "/etc/hostname"]) {
      const { root } = await pluginDirectory(entry);
      await expect(discoverPlugins([root])).rejects.toBeInstanceOf(Error);
    }
  });

  it("CWE-59: refuses an entry that is a symlink out of the plugin", async () => {
    const { root, plugin } = await pluginDirectory("./entry.mjs");
    await symlink(join(root, "..", "outside.mjs"), join(plugin, "entry.mjs"));
    await expect(discoverPlugins([root])).rejects.toThrow(/ENTRY_OUTSIDE_PLUGIN/);
  });

  it("CWE-400: refuses an oversized manifest without reading it all", async () => {
    const { root, plugin } = await pluginDirectory("./entry.mjs");
    const manifest = await open(join(plugin, "plugin.toml"), "w");
    await manifest.truncate(512 * 1024 * 1024);
    await manifest.close();
    await expect(discoverPlugins([root])).rejects.toThrow(/bounded regular file/);
  });
});
