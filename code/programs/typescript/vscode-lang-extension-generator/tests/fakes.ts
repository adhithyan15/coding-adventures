/**
 * In-memory implementations of the generator's ports, and faulty ones.
 *
 * `memoryFiles` behaves like a small disk: directories and files in two sets,
 * exclusive creation, "not a directory" on the obvious misuse.  `failingOn`
 * wraps it so that one chosen operation throws, the way a full or read-only
 * disk would.
 */
import * as path from "node:path";
import type { CliHost, ExtensionFiles, ReadText } from "../src/generator.js";

export class MemoryFiles implements ExtensionFiles, ReadText {
  readonly files = new Map<string, string>();
  readonly dirs = new Set<string>(["/"]);
  /** Every mutating call, so a test can assert that nothing was touched. */
  readonly mutations: string[] = [];

  listEntries(dir: string): string[] | null {
    if (this.files.has(dir)) throw new Error(`ENOTDIR: ${dir}`);
    if (!this.dirs.has(dir)) return null;
    return [...this.files.keys(), ...this.dirs]
      .filter((p) => p !== dir && path.dirname(p) === dir)
      .map((p) => path.basename(p));
  }

  createDirectory(dir: string): void {
    this.mutations.push(`mkdir ${dir}`);
    for (let d = dir; !this.dirs.has(d); d = path.dirname(d)) {
      if (this.files.has(d)) throw new Error(`EEXIST: ${d}`);
      this.dirs.add(d);
      if (path.dirname(d) === d) break;
    }
  }

  writeNewFile(file: string, content: string): void {
    this.mutations.push(`write ${file}`);
    if (this.files.has(file) || this.dirs.has(file)) throw new Error(`EEXIST: ${file}`);
    this.files.set(file, content);
  }

  readText(file: string): string {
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
    listEntries: (dir) => (gate("listEntries"), files.listEntries(dir)),
    createDirectory: (dir) => (gate("createDirectory"), files.createDirectory(dir)),
    writeNewFile: (file, content) => (gate("writeNewFile"), files.writeNewFile(file, content)),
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
