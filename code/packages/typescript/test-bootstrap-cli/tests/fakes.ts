/**
 * In-memory stand-ins for the ports and for the few Node functions the
 * adapters take.  Each is a plain object passed in; nothing in Node or in
 * another package is replaced or spied on.
 */
import process from "node:process";
import type { Ports } from "../dist/cli.js";
import type { NodeHost, ReadFs, Spawn, SpawnResult } from "../dist/cli.host.js";
import { PortError } from "../dist/host-ports.js";
import type { Reporter, TapOut, TestRunner, TextReader } from "../dist/host-ports.js";

export const bytes = (text: string): Uint8Array => new TextEncoder().encode(text);

export interface Recorded {
  info: string[];
  problem: string[];
  tap: string[];
  runs: unknown[][];
}

export function fakePorts(
  options: { corpus?: Record<string, string | string[]>; run?: () => number } = {},
): { ports: Ports; seen: Recorded } {
  const seen: Recorded = { info: [], problem: [], tap: [], runs: [] };
  const report: Reporter = {
    info: (line) => seen.info.push(line),
    problem: (line) => seen.problem.push(line),
    limited: () => report,
  };
  const tap: TapOut = {
    header: (lane) => seen.tap.push(`header ${lane}`),
    plan: (total) => seen.tap.push(`plan ${total}`),
    ok: (number, id) => seen.tap.push(`ok ${number} ${id}`),
    notOk: (number, id) => seen.tap.push(`not ok ${number} ${id}`),
    bail: (reason) => seen.tap.push(`bail ${reason}`),
  };
  const tests: TestRunner = {
    async run(files, seed, sabotage) {
      seen.runs.push([files, seed, sabotage]);
      const status = options.run ? options.run() : 0;
      return { status, tap: new Uint8Array(), lcov: null };
    },
    narrow: () => tests,
  };
  // A value that is a list is the error code that reading the name throws.
  const files = options.corpus ?? {};
  const corpus: TextReader = {
    async read(name) {
      const held = files[name];
      if (held === undefined) throw new PortError("NOT_FOUND");
      if (Array.isArray(held)) throw new PortError(held[0]!);
      return held;
    },
    names: () => Object.keys(files).sort(),
    narrow: () => corpus,
  };
  return { ports: { report, tap, tests, corpus }, seen };
}

/** Thrown as Node throws: an error with a `code`. */
export const errno = (code: string): Error => Object.assign(new Error(code), { code });

export interface FakeFile {
  content?: Uint8Array;
  link?: boolean;
  directory?: boolean;
  lstatError?: string;
  openError?: string;
}

export function fakeReadFs(files: Record<string, FakeFile>): ReadFs & { open: Set<number> } {
  const handles: { file: FakeFile; at: number }[] = [];
  const open = new Set<number>();
  const find = (path: string): FakeFile => {
    const file = files[path];
    if (file === undefined) throw errno("ENOENT");
    return file;
  };
  return {
    open,
    lstatSync(path) {
      const file = find(path);
      if (file.lstatError) throw errno(file.lstatError);
      return { isSymbolicLink: () => file.link === true };
    },
    openSync(path) {
      const file = find(path);
      if (file.openError) throw errno(file.openError);
      const fd = handles.push({ file, at: 0 }) - 1;
      open.add(fd);
      return fd;
    },
    fstatSync: (fd) => ({ isFile: () => handles[fd]!.file.directory !== true }),
    readSync(fd, buffer, offset, length) {
      const handle = handles[fd]!;
      const chunk = (handle.file.content ?? new Uint8Array()).subarray(handle.at, handle.at + length);
      buffer.set(chunk, offset);
      handle.at += chunk.length;
      return chunk.length;
    },
    closeSync: (fd) => void open.delete(fd),
  };
}

export const ran = (result: Partial<SpawnResult> = {}): SpawnResult => ({
  status: 0,
  signal: null,
  stdout: null,
  stderr: null,
  ...result,
});

/** What the reporter writes when each of these files ran one test. */
export const verdictOf = (...files: string[]): Uint8Array =>
  bytes(
    [...files.map((file) => ({ file, completed: 1 })), { end: true }]
      .map((record) => `tf-verdict ${JSON.stringify(record)}\n`)
      .join(""),
  );

export function fakeSpawn(result: SpawnResult): { spawn: Spawn; calls: Parameters<Spawn>[] } {
  const calls: Parameters<Spawn>[] = [];
  return {
    calls,
    spawn: (...call) => {
      calls.push(call);
      return result;
    },
  };
}

export function fakeHost(changes: Partial<NodeHost> = {}): { host: NodeHost; out: () => string; err: () => string } {
  const out: string[] = [];
  const err: string[] = [];
  const sink = (into: string[]) => ({
    write: (chunk: string | Uint8Array) => into.push(typeof chunk === "string" ? chunk : new TextDecoder().decode(chunk)),
  });
  const host: NodeHost = {
    args: [],
    env: {},
    platform: process.platform === "win32" ? "win32" : "linux",
    program: "/node",
    cwd: () => "/work",
    here: "/repo/code/packages/typescript/test-bootstrap-cli/dist",
    neverPass: () => "file:///never-pass.js",
    reporter: () => "file:///reporter.mjs",
    stdout: sink(out),
    stderr: sink(err),
    spawn: fakeSpawn(ran()).spawn,
    isFile: () => true,
    readFs: fakeReadFs({}),
    ...changes,
  };
  return { host, out: () => out.join(""), err: () => err.join("") };
}
