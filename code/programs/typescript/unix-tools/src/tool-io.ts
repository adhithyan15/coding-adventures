/**
 * tool-io -- what a command line tool needs from the process it runs in.
 *
 * A tool's `run(argv, io, openFs, exit)` touches nothing but its arguments:
 *
 *     argv     the command line, as `process.argv` gives it
 *     io       where output goes, and the umask
 *     openFs   the filesystem capability, built on request
 *     exit     told the exit status, exactly once
 *
 * So a test can run a whole tool in-process with fakes, and `node-io.ts` is
 * the one place that plugs in the real process. This is a hand-written
 * bridge, to be generated from capability contracts.
 *
 * `openFs` is a function, not a value, so that `--help` still works where the
 * filesystem operations are not supported.
 *
 * @module tool-io
 */

import { Parser, type ParseResult, type Parsed } from "./unix-parser.js";
import type { SafeFs } from "./safe-fs.js";

export interface ToolIo {
  stdout(text: string): void;
  stderr(text: string): void;
  umask(): number;
}

/**
 * What the other tools need from the process: `run(host)` touches the command
 * line, the terminal, the environment and the exit status only through this.
 * `node-io.ts` builds the real one; a test passes a fake.
 *
 * Their file and subprocess calls still go straight to `node:fs` and
 * `node:child_process`. That gap is deliberate for now; it is what remains to
 * be moved behind capabilities.
 */
export interface ToolHost {
  argv: string[];
  platform: string;
  env: Record<string, string | undefined>;
  cwd(): string;
  stdout: {
    write(chunk: string | Uint8Array): boolean;
    on(event: "error", listener: (err: NodeJS.ErrnoException) => void): unknown;
    once(event: "drain", listener: () => void): unknown;
  };
  stderr: { write(text: string): unknown };
  stdin: { isTTY?: boolean };
  /** All of descriptor 0. */
  readStdin(): Buffer;
  /** All of `/dev/stdin`, which opens it afresh. */
  readDevStdin(): Buffer;
  getgroups?(): number[];
  on(event: "SIGINT", listener: () => void): unknown;
  /** Call `then` once, `ms` from now. */
  after(ms: number, then: () => void): void;
  /** Call `tick` every `ms`, for as long as the process lives. */
  every(ms: number, tick: () => void): void;
  /** Leave now. Does not return. */
  exit(status?: number): never;
  /** The status to leave with, once the work in hand is done. */
  exitCode?: number | string | null;
}

export type OpenFs = () => SafeFs;

/** Show control characters as \xNN, so a file name cannot drive the terminal. */
export function printable(text: string): string {
  return text.replace(
    /[\x00-\x1f\x7f-\x9f\u2028\u2029]/g,
    (c) => `\\x${c.charCodeAt(0).toString(16).padStart(2, "0")}`,
  );
}

/** `io` with every message escaped. A final newline is the message's own. */
export function quoting<T extends ToolIo>(io: T): T {
  const line = (text: string): string =>
    text.endsWith("\n") ? printable(text.slice(0, -1)) + "\n" : printable(text);
  return {
    ...io,
    stdout: (text: string) => io.stdout(line(text)),
    stderr: (text: string) => io.stderr(line(text)),
  };
}

/** Record the exit status. The caller returns straight after. */
export type Exit = (status: number) => void;

/**
 * Parse the command line. Help, the version and usage errors are dealt with
 * here (`exit` is called); null means there is nothing left to do.
 */
export function parseCommandLine(
  tool: string,
  specFile: string,
  argv: string[],
  io: ToolIo,
  exit: Exit,
): ParseResult | null {
  let result: Parsed;
  try {
    result = new Parser(specFile, argv).parse();
  } catch (err: unknown) {
    if (!err || typeof err !== "object" || !("errors" in err)) throw err;
    for (const error of (err as { errors: Array<{ message: string }> }).errors) {
      quoting(io).stderr(`${tool}: ${error.message}\n`);
    }
    exit(1);
    return null;
  }
  if ("text" in result) io.stdout(result.text + "\n");
  else if ("version" in result && !("flags" in result)) io.stdout(result.version + "\n");
  else return result as ParseResult;
  exit(0);
  return null;
}

/** Build the capability, or refuse (exit 2) where it cannot be built. */
export function openOrRefuse(tool: string, openFs: OpenFs, io: ToolIo, exit: Exit): SafeFs | null {
  try {
    return openFs();
  } catch (err: unknown) {
    io.stderr(`${tool}: ${(err as Error).message}\n`);
    exit(2);
    return null;
  }
}
