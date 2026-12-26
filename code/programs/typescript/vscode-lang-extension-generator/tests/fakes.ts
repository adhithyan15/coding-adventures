/**
 * In-memory implementations of the generator's ports, and faulty ones.
 *
 * `memoryFiles` behaves like a small disk: directories and files in two sets,
 * exclusive creation, "not a directory" on the obvious misuse.  `failingOn`
 * wraps it so that one chosen operation throws, the way a full or read-only
 * disk would.
 */
import * as path from "node:path";
import type { CliHost, ExtensionFiles, PathKind, ReadText } from "../src/generator.js";

export class MemoryFiles implements ExtensionFiles, ReadText {
  readonly files = new Map<string, string>();
  readonly dirs = new Set<string>(["/", "."]);
  /** Links by path; the fake never follows them, `kind` just reports them. */
  readonly links = new Set<string>();
  /** Every mutating call, so a test can assert that nothing was touched. */
  readonly mutations: string[] = [];
  private staged = 0;

  kind(p: string): PathKind {
    if (this.links.has(p)) return "symlink";
    if (this.dirs.has(p)) return "directory";
    return this.files.has(p) ? "other" : "absent";
  }

  createDirectory(dir: string): void {
    this.mutations.push(`mkdir ${dir}`);
    if (this.kind(dir) !== "absent") throw new Error(`EEXIST: ${dir}`);
    if (!this.dirs.has(path.dirname(dir))) throw new Error(`ENOENT: ${dir}`);
    this.dirs.add(dir);
  }

  writeNewFile(file: string, content: string): void {
    this.mutations.push(`write ${file}`);
    if (this.kind(file) !== "absent") throw new Error(`EEXIST: ${file}`);
    if (!this.dirs.has(path.dirname(file))) throw new Error(`ENOENT: ${file}`);
    this.files.set(file, content);
  }

  rename(from: string, to: string): void {
    this.mutations.push(`rename ${from} ${to}`);
    if (this.kind(to) !== "absent") throw new Error(`ENOTEMPTY: ${to}`);
    const moved = (p: string): string => to + p.slice(from.length);
    for (const dir of [...this.dirs]) {
      if (dir === from || dir.startsWith(`${from}/`)) {
        this.dirs.delete(dir);
        this.dirs.add(moved(dir));
      }
    }
    for (const [file, content] of [...this.files]) {
      if (file.startsWith(`${from}/`)) {
        this.files.delete(file);
        this.files.set(moved(file), content);
      }
    }
  }

  removeTree(root: string): void {
    this.mutations.push(`remove ${root}`);
    for (const dir of [...this.dirs]) {
      if (dir === root || dir.startsWith(`${root}/`)) this.dirs.delete(dir);
    }
    for (const file of [...this.files.keys()]) {
      if (file.startsWith(`${root}/`)) this.files.delete(file);
    }
  }

  stagingSuffix(): string {
    return String(++this.staged);
  }

  readText(file: string, _maxBytes?: number): string {
    const content = this.files.get(file);
    if (content === undefined) throw new Error(`ENOENT: ${file}`);
    return content;
  }

  /** Put a file there as if someone else had, without recording a mutation. */
  seed(file: string, content: string): void {
    for (let d = path.dirname(file); !this.dirs.has(d); d = path.dirname(d)) this.dirs.add(d);
    this.files.set(file, content);
  }

  /** Paths below `root`, relative to it, sorted. */
  under(root: string): string[] {
    return [...this.files.keys()]
      .filter((p) => p.startsWith(`${root}/`))
      .map((p) => p.slice(root.length + 1))
      .sort();
  }
}

/** `files`, except that `operation` throws `message` from its `nth` call on. */
export function failingOn(
  files: ExtensionFiles,
  operation: keyof ExtensionFiles,
  message: string,
  nth = 1,
): ExtensionFiles {
  let calls = 0;
  const gate = (name: keyof ExtensionFiles): void => {
    if (name === operation && ++calls >= nth) throw new Error(message);
  };
  return {
    kind: (p) => (gate("kind"), files.kind(p)),
    createDirectory: (dir) => (gate("createDirectory"), files.createDirectory(dir)),
    writeNewFile: (file, content) => (gate("writeNewFile"), files.writeNewFile(file, content)),
    rename: (from, to) => (gate("rename"), files.rename(from, to)),
    removeTree: (dir) => (gate("removeTree"), files.removeTree(dir)),
    stagingSuffix: () => (gate("stagingSuffix"), files.stagingSuffix()),
  };
}

/** A CLI host over a `MemoryFiles`, with captured output. */
export interface FakeHost extends CliHost {
  disk: MemoryFiles;
  out: string[];
  err: string[];
}

export function fakeHost(cliSpec: string, overrides: Partial<CliHost> = {}): FakeHost {
  const disk = new MemoryFiles();
  const out: string[] = [];
  const err: string[] = [];
  return {
    disk,
    out,
    err,
    files: disk,
    source: disk,
    report: { out: (t) => void out.push(t), err: (t) => void err.push(t) },
    readCliSpec: () => cliSpec,
    ...overrides,
  };
}
