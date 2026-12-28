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
import { printable, reason } from "./quote.js";
import { memoryInput, readStatus, type Enough, type InputStream, type Limit, type Limits } from "./input.js";

export { printable };

/** What a read of standard input, or of a file, may ask for. */
export interface Want {
  /** Which inputs the cap covers; "special" (all but regular files) if unsaid. */
  limit?: Limit;
  /** Stop once this says enough has been read. */
  enough?: Enough;
}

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
 * Most of their file and subprocess calls still go straight to `node:fs` and
 * `node:child_process`. That gap is deliberate for now; it is what remains to
 * be moved behind capabilities. `readFile` is the first to move, for `-c`.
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
    /** Set when standard output is a terminal. */
    isTTY?: boolean;
  };
  stderr: { write(text: string): unknown };
  stdin: { isTTY?: boolean };
  /** All of descriptor 0, under the cap (see `input.ts`). */
  readStdin(want?: Want): Buffer;
  /** All of `/dev/stdin`, which opens it afresh. */
  readDevStdin(want?: Want): Buffer;
  /** All of a file. A path given as bytes is opened by exactly those bytes. */
  readFile(path: string | Buffer): Buffer;
  /**
   * Standard input a piece at a time: 0, or "/dev/stdin" to open it afresh.
   * A host without this has only the whole of it (`stdinStream`).
   */
  openStdin?(how: 0 | "/dev/stdin"): InputStream;
  /** Which file descriptor `fd` has open, or null if it cannot be asked. */
  identify?(fd: number): FileIdentity | null;
  /** Caps other than the usual ones, set where the host is built. */
  limits?: Limits;
  /**
   * Does `path` reach the same file as descriptor 0, however it is spelt
   * (`/dev/stdin`, a link to it, the redirected file itself)?
   */
  isStandardInput(path: string): StdinAnswer;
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

/**
 * "Is this standard input?" has three answers, not two: the question itself
 * can fail, and neither "yes" nor "no" would then be true. They are words, so
 * a caller has to say which one it means; `if (answer)` would be wrong.
 */
export type StdinAnswer = "yes" | "no" | "unknown";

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

/** Standard input as UTF-8 text, which is what most tools work on. */
export const asText = (bytes: Buffer): string => bytes.toString("utf-8");

/** Standard input as a byte string: one character per byte, nothing lost. */
export const asByteString = (bytes: Buffer): string => bytes.toString("latin1");

/** Standard input exactly as it came, for hashing or copying. */
export const asBytes = (bytes: Buffer): Buffer => bytes;

/**
 * All of standard input, or null if it cannot be had. It fails closed.
 *
 * Two things can go wrong, and both lose the whole of the input:
 *
 * | What                     | Example               | Thrown by |
 * |--------------------------|-----------------------|-----------|
 * | the descriptor won't read | `cat < somedir`      | the read  |
 * | the bytes won't decode   | longer than a string  | `decode`  |
 *
 * Saying nothing would let a pipeline take the loss for empty input
 * (CWE-390), so this writes `TOOL: -: reason` to standard error, with control
 * characters escaped, and sets the exit status to 1 before it returns. The
 * null is for the caller to deal with: skip the operand, or stop. An empty
 * string is a different answer, meaning the input really was empty.
 *
 * It does not exit, so a tool with more operands can still do them.
 */
export function readStandardInput<T extends string | Buffer>(
  tool: string,
  host: ToolHost,
  decode: (bytes: Buffer) => T,
  want?: Want,
): T | null {
  try {
    return decode(host.readStdin(want));
  } catch (err: unknown) {
    host.stderr.write(`${tool}: -: ${reason(err)}\n`);
    host.exitCode = readStatus(err);
    return null;
  }
}

/** Standard input to be read a piece at a time (see `ToolHost.openStdin`). */
export function stdinStream(host: ToolHost, how: 0 | "/dev/stdin" = 0): InputStream {
  return (
    host.openStdin?.(how) ?? memoryInput(how === 0 ? host.readStdin() : host.readDevStdin())
  );
}

/** What tells one open file from another. */
export interface FileIdentity {
  dev: bigint;
  ino: bigint;
  size: bigint;
  /** A regular file: the only kind that grows as it is written to. */
  regular: boolean;
}

/**
 * Are descriptors `input` and `output` the same regular file? If so, its size
 * now; if not, or if it cannot be told, null.
 *
 * Copying a file onto its own end never finishes: what was just written is
 * there to be read (`cat s >> s`).
 */
export function selfFeeding(
  host: ToolHost,
  input: number | undefined,
  output: number = 1,
): number | null {
  if (input === undefined) return null;
  const from = host.identify?.(input);
  const to = host.identify?.(output);
  if (!from || !to || !from.regular || !to.regular) return null;
  return from.dev === to.dev && from.ino === to.ino ? Number(from.size) : null;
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
