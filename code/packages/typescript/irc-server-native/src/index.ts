// coding-adventures-irc-server-native — a high-performance IRC server for Node.js.
//
// All IRC and TCP logic runs in Rust (the `irc-net-reactor` engine on the
// home-grown kqueue/epoll reactor).  Node only launches and controls the
// server; there is no per-message callback into JavaScript, so the API is tiny.

import { createRequire } from "module";

/** The engine handle the addon returns: the only operations this class uses. */
export interface NativeServer {
  serve(): void;
  stop(): void;
  running(): boolean;
  localHost(): string;
  localPort(): number;
  dispose(): void;
}

/** The one entry point of the addon.  Tests pass a recording fake. */
export interface NativeModule {
  newServer(
    host: string,
    port: number,
    serverName: string,
    motd: string[],
    operPassword: string,
    maxConnections: number,
  ): NativeServer;
}

/**
 * Where the compiled addon lives, relative to this module: the package root,
 * one level above both `src/` (tests) and `dist/` (built).  It starts with
 * `../`, so Node resolves it as a file and never searches `node_modules` or
 * `NODE_PATH` for it (CWE-427).  There is no fallback.
 */
export const ADDON_SPECIFIER = "../irc_native_node.node";

/**
 * Turn a `require` function into the engine loader.  Tests pass a fake
 * `require` to see what is asked for and to make loading fail.
 */
export function createNativeLoader(
  requireAddon: (specifier: string) => unknown,
): () => NativeModule {
  return () => {
    try {
      return requireAddon(ADDON_SPECIFIER) as NativeModule;
    } catch (cause) {
      throw new Error(
        "failed to load irc_native_node.node; run this package's BUILD",
        { cause },
      );
    }
  };
}

// `createRequire(import.meta.url)` lets an ESM module load a CommonJS `.node`
// addon.
const loadNative = createNativeLoader(createRequire(import.meta.url));

// ── Input limits ────────────────────────────────────────────────────────────
//
// The engine writes `serverName` and the MOTD into the lines it sends to every
// client, and IRC ends a line at CR LF.  It also converts numbers with N-API's
// 32-bit truncation and pre-allocates one slot per MOTD entry.  So the options
// are checked here, before they cross into native code.
//
// | input                      | without the check                  | CWE |
// |----------------------------|------------------------------------|-----|
// | CR / LF / NUL in a string  | forged protocol lines              | 93  |
// | `new Array(2 ** 32 - 1)`   | allocation failure aborts Node     | 770 |
// | huge string                | unbounded copy, over-long lines    | 400 |
// | `port: NaN`                | silently becomes 0 (random port)   | 20  |
// | `maxConnections: 2**32+1`  | silently becomes 1                 | 190 |

/** RFC 1459 §2.3 caps a whole message at 512 characters. */
const MAX_TEXT_LENGTH = 512;
const MAX_MOTD_LINES = 1000;
const MAX_INT32 = 2 ** 31 - 1;

/** Error messages name the option and never its value: one is a password. */
function checkText(name: string, value: unknown): void {
  if (typeof value !== "string") throw new TypeError(`${name} must be a string`);
  if (value.length > MAX_TEXT_LENGTH) {
    throw new RangeError(`${name} is longer than ${MAX_TEXT_LENGTH} characters`);
  }
  if (/[\r\n\0]/.test(value)) {
    throw new RangeError(`${name} must not contain CR, LF or NUL`);
  }
}

function checkInteger(name: string, value: number, min: number, max: number): void {
  if (!Number.isInteger(value) || value < min || value > max) {
    throw new RangeError(`${name} must be an integer from ${min} to ${max}`);
  }
}

/** Check the MOTD and return a private copy of exactly what was checked. */
function checkMotd(motd: string[]): string[] {
  if (!Array.isArray(motd)) throw new TypeError("motd must be an array of strings");
  // Length first: everything after this is work proportional to it.
  if (motd.length > MAX_MOTD_LINES) {
    throw new RangeError(`motd has more than ${MAX_MOTD_LINES} lines`);
  }
  const lines = Array.from(motd);
  // A hole in a sparse array reads as `undefined` and is refused here.
  for (const line of lines) checkText("motd line", line);
  return lines.length > 0 ? lines : ["Welcome."];
}

/** A stale or wrong addon must fail here, not at the first `serve()` (CWE-20). */
function checkMethods(what: string, value: unknown, names: readonly string[]): void {
  const missing = names.filter(
    (name) =>
      typeof (value as Record<string, unknown> | null | undefined)?.[name] !== "function",
  );
  if (missing.length > 0) {
    throw new TypeError(`${what} is missing: ${missing.join(", ")}`);
  }
}

export interface IrcServerOptions {
  /** Bind address. `"127.0.0.1"` is loopback; `"0.0.0.0"` is all interfaces. */
  host?: string;
  /** TCP port. `0` asks the OS for a free ephemeral port (read back via `localPort`). */
  port?: number;
  /** Hostname advertised in the `001` welcome and message prefixes. */
  serverName?: string;
  /** Message of the Day lines. Defaults to `["Welcome."]`. */
  motd?: string[];
  /** Password for the `OPER` command. Empty string (default) disables OPER. */
  operPassword?: string;
  /** Maximum simultaneous connections. */
  maxConnections?: number;
}

/**
 * A high-performance IRC server backed by the Rust `irc-net-reactor` engine.
 *
 * ```ts
 * const server = new IrcServer({ port: 6667 });
 * server.serve();           // returns immediately; the loop runs on a background thread
 * // ... later ...
 * server.stop();
 * ```
 */
export class IrcServer {
  private readonly native: NativeServer;

  /**
   * @param options server settings; every field has a default.
   * @param load    returns the engine.  Production code leaves it alone and
   *   gets the compiled Rust addon; a test passes a fake and can then see
   *   exactly which values the defaults turn into, without binding a socket.
   */
  constructor(options: IrcServerOptions = {}, load: () => NativeModule = loadNative) {
    const host = options.host ?? "127.0.0.1";
    const port = options.port ?? 6667;
    const serverName = options.serverName ?? "irc.local";
    const motd = checkMotd(options.motd ?? []);
    const operPassword = options.operPassword ?? "";
    const maxConnections = options.maxConnections ?? 1024;

    checkText("host", host);
    checkText("serverName", serverName);
    checkText("operPassword", operPassword);
    checkInteger("port", port, 0, 65535);
    checkInteger("maxConnections", maxConnections, 1, MAX_INT32);

    const native = load();
    checkMethods("the native module", native, ["newServer"]);
    const server = native.newServer(
      host,
      port,
      serverName,
      motd,
      operPassword,
      maxConnections,
    );
    checkMethods("the native server", server, [
      "serve",
      "stop",
      "running",
      "localHost",
      "localPort",
      "dispose",
    ]);
    this.native = server;
  }

  /** Start the event loop on a background thread. Returns immediately (does not
   *  block Node's event loop). Idempotent while already running. */
  serve(): void {
    this.native.serve();
  }

  /** Signal the loop to stop and join the background thread. */
  stop(): void {
    this.native.stop();
  }

  /** Release the engine (the server must be stopped first). */
  dispose(): void {
    this.native.dispose();
  }

  /** Whether the event loop is currently running. */
  get running(): boolean {
    return this.native.running();
  }

  /** The bound IP address. */
  get localHost(): string {
    return this.native.localHost();
  }

  /** The bound TCP port (the OS-assigned port when constructed with `port: 0`). */
  get localPort(): number {
    return this.native.localPort();
  }

  /** The bound `host:port` address. */
  get localAddr(): string {
    return `${this.localHost}:${this.localPort}`;
  }
}
