/**
 * unix-parser.test.ts -- a shell glob over many files must keep working.
 *
 * `rm *` in a large directory is ordinary use. CLI Builder's default limit of
 * 4096 arguments would refuse it, so the tools parse with their own limits
 * (src/unix-parser.ts). The specs are the tools' real ones.
 */

import { describe, expect, it } from "vitest";
import { fileURLToPath } from "node:url";
import { ParseErrors } from "@coding-adventures/cli-builder";
import { Parser } from "../src/unix-parser.js";

const spec = (tool: string): string =>
  fileURLToPath(new URL(`../${tool}.json`, import.meta.url));

/** `count` distinct file names. */
const names = (count: number): string[] =>
  Array.from({ length: count }, (_, i) => `f${i}`);

/** Parse a command line with a tool's spec and return its file list. */
function filesGiven(tool: string, files: string[]): string[] {
  const result = new Parser(spec(tool), [tool, ...files]).parse();
  return (result as unknown as { arguments: { files: string[] } }).arguments.files;
}

/** The error types and first message of a command line that must be refused. */
function refusal(files: string[]): { types: string[]; message: string } {
  try {
    filesGiven("rm", files);
  } catch (e) {
    if (e instanceof ParseErrors) {
      return { types: e.errors.map((x) => x.errorType), message: e.message };
    }
    throw e;
  }
  return { types: [], message: "" };
}

describe("unix tools accept a large glob", () => {
  for (const tool of ["rm", "cat", "ls"]) {
    it(`${tool} accepts 10000 file arguments`, () => {
      expect(filesGiven(tool, names(10_000))).toHaveLength(10_000);
    });
  }

  it("accepts 131072 arguments and refuses 131073", () => {
    expect(filesGiven("rm", names(131_072))).toHaveLength(131_072);
    const refused = refusal(names(131_073));
    expect(refused.types).toEqual(["argv_limit_exceeded"]);
    expect(refused.message).toContain("131072");
  });

  it("still refuses more than 2 MiB of arguments", () => {
    const long = Array.from({ length: 600 }, () => "x".repeat(4000));
    const refused = refusal(long);
    expect(refused.types).toEqual(["argv_limit_exceeded"]);
    expect(refused.message).toContain("2097152 bytes");
  });

  it("is what every tool parses with", () => {
    // Vite reads the sources; a tool that imports the library's Parser again
    // would quietly go back to 4096 arguments.
    const sources = import.meta.glob("../src/*.ts", {
      query: "?raw",
      import: "default",
      eager: true,
    }) as Record<string, string>;
    const tools = Object.entries(sources).filter(
      ([path]) => !path.endsWith("/unix-parser.ts"),
    );
    expect(tools.length).toBeGreaterThanOrEqual(56);
    const bypassing = tools
      .filter(([, text]) => /from "@coding-adventures\/cli-builder/.test(text))
      .map(([path]) => path);
    expect(bypassing).toEqual([]);
  });
});
