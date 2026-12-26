/**
 * Our chmod against GNU chmod, from a recording.
 *
 * `scripts/record-chmod-oracle.mjs` ran GNU chmod once and wrote down what it
 * did with about 1700 combinations of mode, starting mode, file or directory,
 * and umask. Here the same combinations go through our whole command line,
 * against a filesystem that is just one number in memory. No host program is
 * run and no real file is touched.
 */

import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { run } from "../src/chmod.js";
import type { Dir, Pinned, SafeFs } from "../src/safe-fs.js";

interface Oracle {
  version: string;
  deliberate: Record<string, string>;
  cases: Array<[string, number, number, number, number, number]>;
}

const oracle = JSON.parse(
  readFileSync(new URL("./fixtures/chmod-gnu-oracle.json", import.meta.url), "utf8"),
) as Oracle;

/** Run our chmod on one imaginary file and say what became of it. */
function ours(words: string, start: number, isDir: boolean, umask: number): [number, number] {
  let mode = start;
  let status = -1;
  const pinned = {
    info: () => ({ kind: isDir ? "dir" : "file", mode }),
    chmod: (next: number) => {
      mode = next;
    },
    close: () => {},
  } as unknown as Pinned;
  const dir = { pin: () => pinned, close: () => {} } as unknown as Dir;
  const fs: SafeFs = { euid: 0, openDir: () => dir };
  run(
    ["chmod", ...words.split(" "), "f"],
    { stdout: () => {}, stderr: () => {}, umask: () => umask },
    () => fs,
    (code) => {
      if (status === -1) status = code;
    },
  );
  return [status, mode];
}

/** `words start kind umask -> status mode`, all modes in octal. */
const show = (words: string, start: number, dir: number, umask: number, status: number, mode: number) =>
  `'${words}' ${start.toString(8)} ${dir ? "dir" : "file"} umask ${umask.toString(8)} -> ${status} ${mode.toString(8)}`;

describe(`chmod agrees with ${oracle.version}`, () => {
  it("has a recording worth comparing with", () => {
    expect(oracle.cases.length).toBeGreaterThan(1500);
    expect(oracle.cases.filter((c) => c[4] === 0).length).toBeGreaterThan(1000);
    expect(oracle.cases.filter((c) => c[4] === 1).length).toBeGreaterThan(50);
  });

  it("in exit status and resulting mode, except where listed", () => {
    const differences = oracle.cases
      .filter(([words]) => !(words in oracle.deliberate))
      .flatMap(([words, start, dir, umask, status, result]) => {
        const [mine, mode] = ours(words, start, dir === 1, umask);
        if (mine === status && mode === result) return [];
        return [`GNU ${show(words, start, dir, umask, status, result)}; ours ${mine} ${mode.toString(8)}`];
      });
    expect(differences).toEqual([]);
  });

  it("and every listed difference is a refusal that is still a difference", () => {
    const listed = oracle.cases.filter(([words]) => words in oracle.deliberate);
    expect(listed.length).toBe(Object.keys(oracle.deliberate).length);
    for (const [words, start, dir, umask, status, result] of listed) {
      const mine = ours(words, start, dir === 1, umask);
      expect(mine).toEqual([1, start]);
      expect(mine).not.toEqual([status, result]);
    }
  });
});
