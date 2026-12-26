// support.ts — ports for tests: one that records every call, one that fails
// on command, and a throwaway repository root.
//
// Nothing here patches a module. Each helper WRAPS a port and is passed to the
// code under test as its `files` parameter, which is the whole point of the
// library taking its file access as a parameter (CLAUDE.md rule 20).

import { cpSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import type { DocShardFiles } from "../src/files.js";

/** One call a port received: the method and the path it was given. */
export interface RecordedCall {
  readonly operation: keyof DocShardFiles;
  readonly path: string;
}

/** Wrap `inner` so every call is appended to `calls` before it runs. */
export function recordingFiles(inner: DocShardFiles): { files: DocShardFiles; calls: RecordedCall[] } {
  const calls: RecordedCall[] = [];
  const note = (operation: keyof DocShardFiles, path: string) => calls.push({ operation, path });
  const files: DocShardFiles = {
    kind: (path) => (note("kind", path), inner.kind(path)),
    readText: (path) => (note("readText", path), inner.readText(path)),
    list: (path) => (note("list", path), inner.list(path)),
    realpath: (path) => (note("realpath", path), inner.realpath(path)),
    makeDirectory: (path) => (note("makeDirectory", path), inner.makeDirectory(path)),
    createText: (path, text) => (note("createText", path), inner.createText(path, text)),
    replaceText: (path, text) => (note("replaceText", path), inner.replaceText(path, text)),
    removeFile: (path) => (note("removeFile", path), inner.removeFile(path)),
  };
  return { files, calls };
}

/** An `Error` with a POSIX `code`, as a real `node:fs` failure carries. */
export function codedError(code: string): Error {
  return Object.assign(new Error(`${code}: injected by a test`), { code });
}

/**
 * Wrap `inner` so that `operation` on any path for which `when(path)` holds
 * throws `failure` instead of running.
 */
export function faultingFiles(
  inner: DocShardFiles,
  operation: keyof DocShardFiles,
  when: (path: string) => boolean,
  failure: unknown,
): DocShardFiles {
  const check = (called: keyof DocShardFiles, path: string): void => {
    if (called === operation && when(path)) throw failure;
  };
  return {
    kind: (path) => (check("kind", path), inner.kind(path)),
    readText: (path) => (check("readText", path), inner.readText(path)),
    list: (path) => (check("list", path), inner.list(path)),
    realpath: (path) => (check("realpath", path), inner.realpath(path)),
    makeDirectory: (path) => (check("makeDirectory", path), inner.makeDirectory(path)),
    createText: (path, text) => (check("createText", path), inner.createText(path, text)),
    replaceText: (path, text) => (check("replaceText", path), inner.replaceText(path, text)),
    removeFile: (path) => (check("removeFile", path), inner.removeFile(path)),
  };
}

/** A fresh temporary directory, removed by `cleanup`. */
export function tempRoot(prefix: string): { root: string; cleanup: () => void } {
  const root = mkdtempSync(join(tmpdir(), prefix));
  return { root, cleanup: () => rmSync(root, { recursive: true, force: true }) };
}

/**
 * Copy one registered document's shard directory from the real repository
 * into `root`, at the same relative path, so the CLI can run against a
 * repository that contains just that document.
 */
export function copyShardDirectory(realRoot: string, root: string, documentPath: string): string {
  const relativeDirectory = `${documentPath.slice(0, -".md".length)}.d`;
  const target = join(root, relativeDirectory);
  mkdirSync(dirname(target), { recursive: true });
  cpSync(join(realRoot, relativeDirectory), target, { recursive: true });
  return target;
}

/** A text sink that keeps what was written, for asserting on CLI output. */
export function captureSink(): { write(text: string): boolean; text(): string } {
  const chunks: string[] = [];
  return {
    write(text: string) {
      chunks.push(text);
      return true;
    },
    text: () => chunks.join(""),
  };
}
