import { describe, it, expect, afterEach } from "@coding-adventures/test-bootstrap";
import net from "node:net";
import {
  ADDON_SPECIFIER,
  IrcServer,
  createNativeLoader,
  type IrcServerOptions,
  type NativeModule,
  type NativeServer,
} from "../src/index.js";

// End-to-end tests: start the real Rust IRC engine on an ephemeral port and
// drive live IRC clients over real TCP sockets via Node's `net`.

function connect(port: number): Promise<net.Socket> {
  return new Promise((resolve, reject) => {
    const sock = net.connect(port, "127.0.0.1");
    sock.once("connect", () => resolve(sock));
    sock.once("error", reject);
  });
}

function recvUntil(sock: net.Socket, needle: string, timeoutMs = 5000): Promise<string> {
  return new Promise((resolve) => {
    let buf = "";
    const onData = (chunk: Buffer) => {
      buf += chunk.toString("utf8");
      if (buf.includes(needle)) finish();
    };
    const timer = setTimeout(finish, timeoutMs);
    function finish() {
      clearTimeout(timer);
      sock.off("data", onData);
      resolve(buf);
    }
    sock.on("data", onData);
  });
}

async function register(sock: net.Socket, nick: string): Promise<void> {
  sock.write(`NICK ${nick}\r\nUSER ${nick} 0 * :${nick}\r\n`);
  const welcome = await recvUntil(sock, "001");
  if (!welcome.includes("001")) expect.fail(`expected 001 welcome for ${nick}, got: ${welcome}`);
  expect(welcome).toContain("001");
}

describe("IrcServer", () => {
  let server: IrcServer | undefined;
  const sockets: net.Socket[] = [];

  afterEach(() => {
    for (const s of sockets) s.destroy();
    sockets.length = 0;
    if (server) {
      server.stop();
      try {
        server.dispose();
      } catch {
        // already disposed or not disposable — ignore in teardown
      }
      server = undefined;
    }
  });

  it("reports the ephemeral bound address", () => {
    server = new IrcServer({ port: 0 });
    expect(server.localHost).toBe("127.0.0.1");
    expect(server.localPort).toBeGreaterThan(0);
    expect(server.localAddr).toBe(`127.0.0.1:${server.localPort}`);
  });

  it("flips running true after serve", async () => {
    server = new IrcServer({ port: 0 });
    expect(server.running).toBe(false);
    server.serve();
    await new Promise((r) => setTimeout(r, 100));
    expect(server.running).toBe(true);
  });

  it("registers a client and answers PING", async () => {
    server = new IrcServer({ port: 0, serverName: "irc.test" });
    server.serve();
    const alice = await connect(server.localPort);
    sockets.push(alice);
    await register(alice, "alice");
    alice.write("PING :liveness\r\n");
    const pong = await recvUntil(alice, "PONG");
    expect(pong).toContain("PONG");
  });

  it("broadcasts PRIVMSG between two clients", async () => {
    server = new IrcServer({ port: 0, serverName: "irc.test" });
    server.serve();
    const alice = await connect(server.localPort);
    const bob = await connect(server.localPort);
    sockets.push(alice, bob);
    await register(alice, "alice");
    await register(bob, "bob");
    alice.write("JOIN #test\r\n");
    bob.write("JOIN #test\r\n");
    await recvUntil(alice, "JOIN");
    await recvUntil(bob, "JOIN");

    // Alice speaks; Bob (a different connection) must receive it — exercises the
    // Rust engine's in-process mailbox fan-out.
    alice.write("PRIVMSG #test :hello bob\r\n");
    const received = await recvUntil(bob, "hello bob");
    expect(received).toContain("PRIVMSG");
    expect(received).toContain("hello bob");
  });

  it("refuses dispose while running", async () => {
    server = new IrcServer({ port: 0 });
    server.serve();
    await new Promise((r) => setTimeout(r, 100));
    expect(() => server!.dispose()).toThrow(/running/);
  });
});

// The constructor fills in a default for every option.  These cases pin the
// values that are observable from outside: the loopback default host, the
// message of the day, and that an empty one falls back to "Welcome.".
describe("IrcServer options", () => {
  let server: IrcServer | undefined;
  const sockets: net.Socket[] = [];

  afterEach(() => {
    for (const s of sockets) s.destroy();
    sockets.length = 0;
    if (server) {
      server.stop();
      server.dispose();
      server = undefined;
    }
  });

  async function greeting(options: IrcServerOptions): Promise<string> {
    server = new IrcServer({ port: 0, ...options });
    server.serve();
    const sock = await connect(server.localPort);
    sockets.push(sock);
    sock.write("NICK carol\r\nUSER carol 0 * :carol\r\n");
    // 376 is RPL_ENDOFMOTD, the last line of the registration burst.
    return recvUntil(sock, " 376 ");
  }

  it("sends the given message of the day and server name", async () => {
    const text = await greeting({
      host: "127.0.0.1",
      serverName: "irc.options",
      motd: ["first line", "second line"],
      operPassword: "secret",
      maxConnections: 4,
    });
    expect(text).toContain(":irc.options 001 carol");
    expect(text).toContain("first line");
    expect(text).toContain("second line");
  });

  it("falls back to the default name and greeting", async () => {
    const text = await greeting({ motd: [] });
    expect(text).toContain(":irc.local 001 carol");
    expect(text).toContain("Welcome.");
  });
});

/** A fake engine that records what it was asked to build. */
function fakeEngine() {
  const calls: Parameters<NativeModule["newServer"]>[] = [];
  const handle: NativeServer = {
    serve() {},
    stop() {},
    running: () => false,
    localHost: () => "127.0.0.1",
    localPort: () => 6667,
    dispose() {},
  };
  const module: NativeModule = {
    newServer(...args) {
      calls.push(args);
      return handle;
    },
  };
  return { calls, handle, load: (): NativeModule => module };
}

// The defaults that cannot be observed over a socket (port 6667, the OPER
// password, the connection limit) are read off a fake engine instead.
describe("IrcServer construction defaults", () => {
  it("fills in every option that was left out", () => {
    const engine = fakeEngine();
    const server = new IrcServer(undefined, engine.load);
    expect(engine.calls).toEqual([["127.0.0.1", 6667, "irc.local", ["Welcome."], "", 1024]]);
    expect(server.localAddr).toBe("127.0.0.1:6667");
  });

  it("passes every given option through unchanged", () => {
    const engine = fakeEngine();
    new IrcServer(
      {
        host: "0.0.0.0",
        port: 7000,
        serverName: "irc.given",
        motd: ["hi"],
        operPassword: "secret",
        maxConnections: 4,
      },
      engine.load,
    );
    expect(engine.calls).toEqual([["0.0.0.0", 7000, "irc.given", ["hi"], "secret", 4]]);
  });
});

// Hostile options must be refused before anything reaches native code: every
// case also checks that the engine was never asked to build a server.
describe("IrcServer hostile options", () => {
  function refuses(options: unknown, message: string): void {
    const engine = fakeEngine();
    expect(() => new IrcServer(options as IrcServerOptions, engine.load)).toThrow(message);
    expect(engine.calls).toEqual([]);
  }

  it("CWE-93: refuses CR, LF and NUL in every string that reaches the wire", () => {
    for (const bad of ["a\r\nERROR :forged", "a\nb", "a\rb", "a\0b"]) {
      refuses({ host: bad }, "host must not contain");
      refuses({ serverName: bad }, "serverName must not contain");
      refuses({ operPassword: bad }, "operPassword must not contain");
      refuses({ motd: ["fine", bad] }, "motd line must not contain");
    }
  });

  it("CWE-770: refuses a 2^32-1 entry motd without walking it", () => {
    refuses({ motd: new Array(2 ** 32 - 1) }, "motd has more than 1000 lines");
    refuses({ motd: new Array(1001).fill("x") }, "motd has more than 1000 lines");
  });

  it("CWE-400: refuses oversized strings and accepts ones at the limit", () => {
    const tooLong = "x".repeat(513);
    refuses({ serverName: tooLong }, "serverName is longer than 512");
    refuses({ host: tooLong }, "host is longer than 512");
    refuses({ operPassword: tooLong }, "operPassword is longer than 512");
    refuses({ motd: ["x".repeat(1 << 24)] }, "motd line is longer than 512");

    const engine = fakeEngine();
    new IrcServer({ motd: new Array(1000).fill("x".repeat(512)) }, engine.load);
    expect(engine.calls).toHaveLength(1);
  });

  it("CWE-20: refuses values of the wrong type, including holes in the motd", () => {
    refuses({ host: 7 }, "host must be a string");
    refuses({ serverName: {} }, "serverName must be a string");
    refuses({ motd: "one line" }, "motd must be an array");
    refuses({ motd: new Array(3) }, "motd line must be a string");
    refuses({ motd: ["ok", 5] }, "motd line must be a string");
  });

  it("CWE-20: refuses a port that is not an integer from 0 to 65535", () => {
    for (const port of [NaN, Infinity, -1, 65536, 6667.5, "6667"]) {
      refuses({ port }, "port must be an integer");
    }
  });

  it("CWE-190: refuses a connection limit that 32-bit conversion would change", () => {
    for (const maxConnections of [0, -1, 1.5, NaN, 2 ** 31, 2 ** 32 + 1]) {
      refuses({ maxConnections }, "maxConnections must be an integer");
    }
  });

  it("CWE-209: does not echo a rejected password in the error", () => {
    let message = "";
    try {
      new IrcServer({ operPassword: "hunter2\n" }, fakeEngine().load);
    } catch (error) {
      message = (error as Error).message;
    }
    expect(message).toContain("operPassword");
    expect(message.includes("hunter2")).toBe(false);
  });
});

describe("IrcServer native bridge faults", () => {
  it("CWE-427: asks only for the package's own addon, with no fallback", () => {
    const asked: string[] = [];
    const load = createNativeLoader((specifier) => {
      asked.push(specifier);
      throw new Error("Cannot find module");
    });

    expect(load).toThrow("run this package's BUILD");
    expect(asked).toEqual([ADDON_SPECIFIER]);
    // A relative specifier: never looked up in node_modules, and from an
    // installed `dist/` it stays inside the package.
    const dist = "file:///app/node_modules/coding-adventures-irc-server-native/dist/index.js";
    expect(new URL(ADDON_SPECIFIER, dist).pathname).toBe(
      "/app/node_modules/coding-adventures-irc-server-native/irc_native_node.node",
    );
    expect(ADDON_SPECIFIER.startsWith("../")).toBe(true);
  });

  it("CWE-703: keeps the underlying load failure as the cause", () => {
    const boom = new Error("invalid ELF header");
    let caught: unknown;
    try {
      new IrcServer({}, createNativeLoader(() => {
        throw boom;
      }));
    } catch (error) {
      caught = error;
    }
    expect((caught as Error).cause).toBe(boom);
  });

  it("CWE-703: lets a refused bind reach the caller", () => {
    const load = (): NativeModule => ({
      newServer() {
        throw new Error("failed to bind IRC server: address in use");
      },
    });
    expect(() => new IrcServer({}, load)).toThrow("address in use");
  });

  it("CWE-703: lets serve, stop and dispose failures reach the caller", () => {
    const engine = fakeEngine();
    const fail = (what: string) => () => {
      throw new Error(`${what} failed`);
    };
    engine.handle.serve = fail("serve");
    engine.handle.stop = fail("stop");
    engine.handle.dispose = fail("dispose");
    const server = new IrcServer({}, engine.load);

    expect(() => server.serve()).toThrow("serve failed");
    expect(() => server.stop()).toThrow("stop failed");
    expect(() => server.dispose()).toThrow("dispose failed");
  });

  it("CWE-20: rejects a module or server handle of the wrong shape", () => {
    for (const exported of [undefined, null, 42, {}, { newServer: "no" }]) {
      expect(() => new IrcServer({}, () => exported as unknown as NativeModule)).toThrow(
        "the native module is missing: newServer",
      );
    }
    const partial = { serve() {}, stop() {}, running() {}, localHost() {}, localPort() {} };
    for (const [handle, missing] of [[undefined, "serve"], [partial, "dispose"]] as const) {
      const load = (): NativeModule => ({ newServer: () => handle as unknown as NativeServer });
      expect(() => new IrcServer({}, load)).toThrow(missing);
    }
  });
});
