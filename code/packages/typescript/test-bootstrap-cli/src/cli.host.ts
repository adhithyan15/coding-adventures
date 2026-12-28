/**
 * The host file: the only source file here that touches Node.  It builds the
 * four ports with the smallest authority each needs, hands them to the core
 * (cli.ts) and returns the core's status.  It holds no verdict and no parsing.
 *
 * Every adapter takes the Node functions it calls as a parameter.  That is why
 * a test can give it a fake and never replace anything in Node itself.
 *
 * Hand-written bridge; to be generated from Warrant capability contracts.  The
 * rules each adapter follows are those of its contract under
 * `code/specs/contracts/`.
 */

import { spawnSync } from "node:child_process";
import { closeSync, constants, fstatSync, lstatSync, openSync, readSync, statSync } from "node:fs";
import { dirname, resolve } from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";
import { reportLine, tapText } from "@coding-adventures/test-bootstrap/tap-out";
import { execute, FAILURE_EXIT, plan, testKey } from "./cli.js";
import type { Plan } from "./cli.js";
import { PortError } from "./host-ports.js";
import { readVerdict, VERDICT_PREFIX } from "./verdict.js";
import type {
  Reporter,
  ReportErrorCode,
  Sabotage,
  TapOut,
  TapOutErrorCode,
  TestRunErrorCode,
  TestRunner,
  TestRunResult,
  TextReadErrorCode,
  TextReader,
} from "./host-ports.js";

/** Somewhere text can be written: standard output or standard error. */
export interface Sink {
  write(text: string): unknown;
}

// ---------------------------------------------------------------------------
// TapOut and Reporter (host-tap-out, host-report)
// ---------------------------------------------------------------------------

/** TAP records become lines; test-bootstrap's `tapText` escapes every value. */
export function bindTapOut(out: Sink): TapOut {
  return tapText((line) => {
    try {
      out.write(`${line}\n`);
    } catch {
      throw new PortError<TapOutErrorCode>("WRITE_FAILED");
    }
  });
}

export const MAX_LINE_BYTES = 8192;
export const MAX_REPORT_LINES = 10_000;
const TRUNCATED = " [truncated]";

/** Cut at a code point boundary so that the line, mark included, fits. */
export function cutLine(line: string, limit: number = MAX_LINE_BYTES): string {
  const bytes = Buffer.from(line, "utf-8");
  if (bytes.length <= limit) return line;
  let end = limit - TRUNCATED.length;
  // 0b10xxxxxx is a continuation byte: not a place to cut.
  while (end > 0 && (bytes[end]! & 0xc0) === 0x80) end--;
  return bytes.subarray(0, end).toString("utf-8") + TRUNCATED;
}

interface Budget {
  left: number;
  warned: boolean;
}

/**
 * One call writes one line: escaped, prefixed and length-limited, so that text
 * from a hostile test cannot forge a TAP line or a CI command (CWE-117, 93).
 */
export function bindReporter(info: Sink, problem: Sink, lines: number = MAX_REPORT_LINES): Reporter {
  const emit = (sink: Sink, prefix: "info" | "problem", budget: Budget, parent: Budget | null, line: string): void => {
    if (budget.left <= 0 || (parent !== null && parent.left <= 0)) {
      if (budget.warned) return;
      budget.warned = true;
      line = "[more lines dropped]";
    } else {
      budget.left--;
      if (parent !== null) parent.left--;
    }
    try {
      sink.write(`${cutLine(reportLine(prefix, line))}\n`);
    } catch {
      throw new PortError<ReportErrorCode>("WRITE_FAILED");
    }
  };
  const make = (infoBudget: Budget, problemBudget: Budget, parents: [Budget, Budget] | null): Reporter =>
    Object.freeze({
      info: (line: string) => emit(info, "info", infoBudget, parents?.[0] ?? null, line),
      problem: (line: string) => emit(problem, "problem", problemBudget, parents?.[1] ?? null, line),
      limited(budget: number): Reporter {
        if (!Number.isInteger(budget) || budget < 0 || budget > Math.min(infoBudget.left, problemBudget.left)) {
          throw new PortError<ReportErrorCode>("INVALID_LIMIT");
        }
        return make({ left: budget, warned: false }, { left: budget, warned: false }, [infoBudget, problemBudget]);
      },
    });
  return make({ left: lines, warned: false }, { left: lines, warned: false }, null);
}

// ---------------------------------------------------------------------------
// TextReader (host-text-read)
// ---------------------------------------------------------------------------

/** The file operations the reader needs, and no others. */
export interface ReadFs {
  lstatSync(path: string): { isSymbolicLink(): boolean };
  openSync(path: string, flags: number): number;
  fstatSync(fd: number): { isFile(): boolean };
  readSync(fd: number, buffer: Uint8Array, offset: number, length: number, position: null): number;
  closeSync(fd: number): void;
}

const NODE_READ_FS: ReadFs = Object.freeze({ lstatSync, openSync, fstatSync, readSync, closeSync });
// Not every platform defines these two; where one is missing it adds nothing.
const OPEN_FLAGS = constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0);

export const MAX_FILE_BYTES = 4 * 1024 * 1024;
export const MAX_TOTAL_BYTES = 64 * 1024 * 1024;

const readFailure = (error: unknown): PortError<TextReadErrorCode> => {
  if (error instanceof PortError) return error as PortError<TextReadErrorCode>;
  const code = (error as { code?: unknown }).code;
  if (code === "ENOENT" || code === "ENOTDIR") return new PortError("NOT_FOUND");
  // O_NOFOLLOW meeting a link.
  if (code === "ELOOP") return new PortError("NOT_REGULAR_FILE");
  return new PortError("READ_FAILED");
};

/** At most `limit` bytes; one byte more is enough to know a file is too big. */
function readBounded(fs: ReadFs, path: string, limit: number): Uint8Array {
  if (fs.lstatSync(path).isSymbolicLink()) throw new PortError<TextReadErrorCode>("NOT_REGULAR_FILE");
  const fd = fs.openSync(path, OPEN_FLAGS);
  try {
    if (!fs.fstatSync(fd).isFile()) throw new PortError<TextReadErrorCode>("NOT_REGULAR_FILE");
    const chunks: Uint8Array[] = [];
    let total = 0;
    for (;;) {
      const chunk = new Uint8Array(65_536);
      const got = fs.readSync(fd, chunk, 0, chunk.length, null);
      if (got === 0) break;
      total += got;
      if (total > limit) throw new PortError<TextReadErrorCode>("TOO_LARGE");
      chunks.push(chunk.subarray(0, got));
    }
    return Buffer.concat(chunks);
  } finally {
    fs.closeSync(fd);
  }
}

export interface ReadLimits {
  readonly file: number;
  readonly total: number;
}

/**
 * A reader of exactly the files in `granted`.  The argument of `read` is a key
 * in that table, so there is no path to traverse (CWE-22).  Symlinks are
 * refused (CWE-59) and reading is bounded (CWE-400).
 */
export function bindTextReader(
  granted: ReadonlyMap<string, string>,
  fs: ReadFs = NODE_READ_FS,
  limits: ReadLimits = { file: MAX_FILE_BYTES, total: MAX_TOTAL_BYTES },
): TextReader {
  const spent = { bytes: 0 };
  const make = (table: ReadonlyMap<string, string>): TextReader =>
    Object.freeze({
      async read(name: string): Promise<string> {
        const path = table.get(name);
        if (path === undefined) throw new PortError<TextReadErrorCode>("NOT_GRANTED");
        let bytes: Uint8Array;
        try {
          bytes = readBounded(fs, path, Math.min(limits.file, limits.total - spent.bytes));
        } catch (error) {
          throw readFailure(error);
        }
        spent.bytes += bytes.length;
        try {
          return new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
        } catch {
          throw new PortError<TextReadErrorCode>("NOT_UTF8");
        }
      },
      names: () => [...table.keys()].sort(),
      narrow(wanted: readonly string[]): TextReader {
        const narrowed = new Map<string, string>();
        for (const name of wanted) {
          const path = table.get(name);
          if (path === undefined) throw new PortError<TextReadErrorCode>("NOT_GRANTED");
          narrowed.set(name, path);
        }
        return make(narrowed);
      },
    });
  return make(new Map(granted));
}

// ---------------------------------------------------------------------------
// TestRunner (host-test-run)
// ---------------------------------------------------------------------------

export const RUN_TIMEOUT_MS = 10 * 60 * 1000;
export const MAX_OUTPUT_BYTES = 16 * 1024 * 1024;

export interface SpawnResult {
  readonly status: number | null;
  readonly signal: string | null;
  readonly stdout: Uint8Array | null;
  readonly stderr: Uint8Array | null;
  readonly error?: Error & { code?: string };
}

export type Spawn = (
  program: string,
  args: readonly string[],
  options: {
    cwd: string;
    env: Record<string, string>;
    stdio: "pipe";
    timeout: number;
    maxBuffer: number;
  },
) => SpawnResult;

/** Everything about a test run that the consumer of the port cannot choose. */
export interface Runner {
  /** The Node executable, by absolute path: no `PATH` is searched. */
  readonly program: string;
  readonly cwd: string;
  /** `process.platform`: it says what separates the parts of a path. */
  readonly platform: string;
  /** The `--import` URL that makes every assertion fail. */
  readonly neverPass: string;
  /** The URL of the reporter that says which files ran a test (verdict.ts). */
  readonly reporter: string;
  readonly env: Readonly<Record<string, string>>;
  readonly spawn: Spawn;
  readonly isFile: (path: string) => boolean;
  /** Where the runner's two streams are copied as they were written. */
  readonly stdout: (bytes: Uint8Array) => void;
  readonly stderr: (bytes: Uint8Array) => void;
}

/**
 * `node --test` reads each file argument as a glob pattern, not as a name, and
 * a pattern that matches nothing runs nothing and succeeds.  Its syntax is
 * large (`*`, `?`, `[..]`, `{..}`, the extended `@(..)`, `+(..)`, `!(..)`, and
 * on POSIX the backslash escape), so the characters that cannot spell a pattern
 * are listed, and every other one is refused.
 */
const PLAIN_PART = /^[A-Za-z0-9._\-@+=,~ ]*$/;

/**
 * Whether every part of an absolute path, parent directories included, is
 * plain.  Only Windows separates parts with `\` too and starts with a drive.
 */
export function plainPath(path: string, platform: string): boolean {
  const windows = platform === "win32";
  const rest = windows ? path.replace(/^[A-Za-z]:/, "") : path;
  return rest.split(windows ? /[\\/]/ : "/").every((part) => PLAIN_PART.test(part));
}
/** What Node can run as a test file.  The manifest grants these and no others. */
const RUNNABLE = /\.(?:[cm]?js|[cm]?ts)$/;

/**
 * The environment of the test files: built from nothing (VER38 section 9.4, the
 * owner's "Empty environment everywhere").  Nothing of the caller's is copied,
 * and there is no option that adds a variable.
 *
 * Two things Node would otherwise copy by itself are pinned:
 *
 *  - `NODE_V8_COVERAGE`, which `child_process` adds when the parent has it;
 *  - on Windows, libuv adds a list of variables the given set lacks.  Each is
 *    given here: the three that locate the operating system are read from the
 *    host (programs do not start without them), the rest are empty, so no user
 *    name, profile, temporary folder or search path reaches a test.
 */
export function testEnvironment(
  platform: string,
  host: Readonly<Record<string, string | undefined>>,
): Record<string, string> {
  const env: Record<string, string> = {};
  if (host["NODE_V8_COVERAGE"] !== undefined) env["NODE_V8_COVERAGE"] = "";
  if (platform === "win32") {
    for (const name of ["SYSTEMDRIVE", "SYSTEMROOT", "WINDIR"]) env[name] = host[name] ?? "";
    for (const name of [
      "HOMEDRIVE",
      "HOMEPATH",
      "LOGONSERVER",
      "PATH",
      "TEMP",
      "TMP",
      "USERDOMAIN",
      "USERNAME",
      "USERPROFILE",
    ]) {
      env[name] = "";
    }
  }
  return env;
}

/**
 * Take the reporter's lines out of the runner's standard error, leaving every
 * other byte as it was: `latin1` maps each byte to one character and back.
 */
function splitVerdict(stderr: Uint8Array): { rest: Uint8Array; lines: string[] } {
  const lines: string[] = [];
  const rest: string[] = [];
  for (const line of Buffer.from(stderr).toString("latin1").split(/(?<=\n)/)) {
    if (line.startsWith(VERDICT_PREFIX)) lines.push(Buffer.from(line, "latin1").toString("utf-8"));
    else rest.push(line);
  }
  return { rest: Buffer.from(rest.join(""), "latin1"), lines };
}

const startFailure = (result: SpawnResult): TestRunErrorCode | null => {
  const code = result.error?.code;
  if (code === "ETIMEDOUT") return "TIMED_OUT";
  if (code === "ENOBUFS") return "OUTPUT_LIMIT_EXCEEDED";
  if (result.error !== undefined) return "START_FAILED";
  // No exit status means a signal ended it.  That is never success.
  return result.status === null || result.signal !== null ? "KILLED" : null;
};

/**
 * Not a way to run programs: the program, its flags, directory, environment and
 * limits are fixed in `runner`, the files in `granted`.  The consumer picks
 * which granted files, and whether assertions are sabotaged.  A seed is part of
 * the contract and travels nowhere: no test file reads one.
 */
export function bindTestRunner(granted: ReadonlyMap<string, string>, runner: Runner): TestRunner {
  const make = (table: ReadonlyMap<string, string>): TestRunner => {
    const paths = (keys: readonly string[]): string[] =>
      keys.map((key) => {
        const path = table.get(key);
        if (path === undefined) throw new PortError<TestRunErrorCode>("NOT_GRANTED");
        return path;
      });
    return Object.freeze({
      async run(files: readonly string[], _seed: bigint, sabotage: Sabotage): Promise<TestRunResult> {
        if (files.length === 0) throw new PortError<TestRunErrorCode>("NO_FILES");
        const chosen = paths(files);
        // An absolute path can also never be taken for a flag (CWE-88).
        if (chosen.some((path) => !plainPath(path, runner.platform) || !RUNNABLE.test(path))) {
          throw new PortError<TestRunErrorCode>("NOT_GRANTED");
        }
        if (!chosen.every((path) => runner.isFile(path))) throw new PortError<TestRunErrorCode>("NOT_FOUND");
        const preload = sabotage === "NeverPass" ? ["--import", runner.neverPass] : [];
        const result = runner.spawn(
          runner.program,
          [
            "--experimental-strip-types",
            ...preload,
            "--test",
            // TAP as before on stdout; the verdict records on stderr, which
            // test files cannot write to directly (theirs arrives inside TAP).
            "--test-reporter=tap",
            "--test-reporter-destination=stdout",
            `--test-reporter=${runner.reporter}`,
            "--test-reporter-destination=stderr",
            ...chosen,
          ],
          {
            cwd: runner.cwd,
            env: { ...runner.env },
            stdio: "pipe",
            timeout: RUN_TIMEOUT_MS,
            maxBuffer: MAX_OUTPUT_BYTES,
          },
        );
        const tap = result.stdout ?? new Uint8Array();
        if (tap.length > 0) runner.stdout(tap);
        const { rest, lines } = splitVerdict(result.stderr ?? new Uint8Array());
        if (rest.length > 0) runner.stderr(rest);
        const failure = startFailure(result);
        if (failure !== null) throw new PortError<TestRunErrorCode>(failure);
        // A failing run keeps its own status.  A passing one must also show
        // that every file ran something.
        if (result.status === 0) {
          const verdict = readVerdict(lines);
          if (!verdict.complete) throw new PortError<TestRunErrorCode>("RESULT_UNREADABLE");
          if (!chosen.every((path) => verdict.ran.has(path))) throw new PortError<TestRunErrorCode>("NOT_RUN");
        }
        return Object.freeze({ status: result.status!, tap, lcov: null });
      },
      narrow(files: readonly string[]): TestRunner {
        const wanted = paths(files);
        return make(new Map(files.map((key, index) => [key, wanted[index]!])));
      },
    });
  };
  return make(new Map(granted));
}

// ---------------------------------------------------------------------------
// The composition: what this process gives to the core
// ---------------------------------------------------------------------------

/** What the composition takes from the process.  `nodeHost()` is the real one. */
export interface NodeHost {
  readonly args: readonly string[];
  readonly env: Readonly<Record<string, string | undefined>>;
  readonly platform: string;
  readonly program: string;
  readonly cwd: () => string;
  /** The directory of this file, to find the corpus beside an in-repo checkout. */
  readonly here: string;
  readonly neverPass: () => string;
  readonly reporter: () => string;
  readonly stdout: { write(chunk: string | Uint8Array): unknown };
  readonly stderr: { write(chunk: string | Uint8Array): unknown };
  readonly spawn: Spawn;
  readonly isFile: (path: string) => boolean;
  readonly readFs: ReadFs;
}

export function nodeHost(): NodeHost {
  return Object.freeze({
    args: process.argv.slice(2),
    env: process.env,
    platform: process.platform,
    program: process.execPath,
    cwd: () => process.cwd(),
    here: dirname(fileURLToPath(import.meta.url)),
    // The copy of the library this package resolves; test files in the same
    // checkout resolve the same real file, so one sabotage switch serves both.
    neverPass: () => import.meta.resolve("@coding-adventures/test-bootstrap/never-pass"),
    reporter: () => new URL("../bin/verdict-reporter.mjs", import.meta.url).href,
    stdout: process.stdout,
    stderr: process.stderr,
    spawn: spawnSync as unknown as Spawn,
    isFile: (path: string) => statSync(path, { throwIfNoEntry: false })?.isFile() === true,
    readFs: NODE_READ_FS,
  });
}

/**
 * Where the self-corpus may be.  When `TF_CORPUS` is set, to anything, it is
 * the only place: a wrong value fails the run and never falls back to another
 * copy.  It is read here only to decide what to grant, and must name a `.tfv`
 * file, so that it cannot point the reader at anything else.  Otherwise the
 * checkout places are granted, most specific first; the names sort in that
 * order.
 */
export function corpusGrant(host: Pick<NodeHost, "env" | "here" | "cwd">): Map<string, string> {
  const override = host.env["TF_CORPUS"];
  if (override !== undefined) {
    if (!override.endsWith(".tfv")) throw new Error("TF_CORPUS must name a .tfv file");
    return new Map([["corpus/0-TF_CORPUS", resolve(host.cwd(), override)]]);
  }
  const tail = "specs/fixtures/test-bootstrap-v1/cases.tfv";
  return new Map([
    ["corpus/1-checkout", resolve(host.here, "../../../..", tail)],
    ["corpus/2-cwd", resolve(host.cwd(), tail)],
    ["corpus/3-cwd-code", resolve(host.cwd(), "code", tail)],
  ]);
}

/** The test files the plan names, each as one absolute path. */
export function testGrant(chosen: Plan, cwd: () => string): Map<string, string> {
  if (chosen.kind !== "files") return new Map();
  return new Map(chosen.files.map((file, index) => [testKey(index), resolve(cwd(), file)]));
}

/** Build the ports, run the core, write the document, return the status. */
export async function main(host: NodeHost = nodeHost()): Promise<number> {
  const report = bindReporter(host.stdout, host.stderr);
  try {
    const chosen = plan(host.args);
    const outcome = await execute(chosen, {
      report,
      tap: bindTapOut(host.stdout),
      corpus: bindTextReader(chosen.kind === "self-corpus" ? corpusGrant(host) : new Map(), host.readFs),
      tests: bindTestRunner(testGrant(chosen, host.cwd), {
        program: host.program,
        platform: host.platform,
        cwd: chosen.kind === "files" ? host.cwd() : host.here,
        neverPass: chosen.kind === "files" && chosen.sabotage === "NeverPass" ? host.neverPass() : "",
        reporter: host.reporter(),
        env: testEnvironment(host.platform, host.env),
        spawn: host.spawn,
        isFile: host.isFile,
        stdout: (bytes) => host.stdout.write(bytes),
        stderr: (bytes) => host.stderr.write(bytes),
      }),
    });
    if (outcome.document !== undefined) host.stdout.write(outcome.document);
    return outcome.status;
  } catch (error) {
    report.problem(`unexpected fatal error: ${error instanceof Error ? (error.stack ?? error.message) : String(error)}`);
    return 1;
  }
}

// ---------------------------------------------------------------------------
// The entry: how the status reaches the process
// ---------------------------------------------------------------------------

/** A stream that can report, later, that a write failed. */
export interface ErrorSource {
  on(event: "error", listener: () => void): unknown;
}

export interface EntryProcess {
  readonly stdout: ErrorSource;
  readonly stderr: ErrorSource;
  exitCode?: number | string | null | undefined;
}

/**
 * Run the command and set the exit status.
 *
 * A write can fail after `write` has returned (a closed pipe, a full disk).  The
 * stream then emits `error`, and with no listener Node ends with a stack trace
 * that holds local paths.  Listening turns it into the same quiet failure as
 * `WRITE_FAILED`: status 1, and no more is written.  The error may come before
 * or after the run ends, so it is remembered and also applied at once.
 */
export async function runEntry(target: EntryProcess, run: () => Promise<number>): Promise<void> {
  let writeFailed = false;
  const fail = (): void => {
    writeFailed = true;
    target.exitCode = FAILURE_EXIT;
  };
  target.stdout.on("error", fail);
  target.stderr.on("error", fail);
  let status: number;
  try {
    status = await run();
  } catch {
    // `main` catches its own errors; only a failing report of one gets here.
    status = FAILURE_EXIT;
  }
  target.exitCode = writeFailed ? FAILURE_EXIT : status;
}
