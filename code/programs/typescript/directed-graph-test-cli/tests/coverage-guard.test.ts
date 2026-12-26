/**
 * coverage-guard.test.ts — the coverage gate must be able to fail.
 *
 * A gate nobody has seen refuse anything may not be a gate. These feed the
 * guard made-up reports and check that each defect is named.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";

interface Measured {
  path: string;
  coveredLinePercent?: number;
  coveredBranchPercent?: number;
}
type Guard = {
  coverageProblems(files: Measured[], expected: string[]): string[];
  default(events: AsyncIterable<unknown>): AsyncIterable<string>;
};

// The guard is plain JavaScript (Node loads it as a reporter). The specifier
// is held in a variable so that TypeScript does not ask for its declarations.
const specifier: string = "../hooks/coverage-guard.mjs";
const guard = (await import(specifier)) as Guard;

const file = (name: string, lines?: number, branches?: number): Measured => ({
  path: `C:\\repo\\packages\\typescript\\directed-graph\\src\\${name}`,
  coveredLinePercent: lines,
  coveredBranchPercent: branches,
});

/** Run the reporter over the given events and collect what it says. */
async function report(...events: unknown[]): Promise<string> {
  async function* stream() {
    yield* events;
  }
  let said = "";
  for await (const line of guard.default(stream())) said += line;
  return said;
}

/** The message the reporter fails with, or "passed". */
async function failure(...events: unknown[]): Promise<string> {
  try {
    await report(...events);
  } catch (e) {
    return (e as Error).message;
  }
  return "passed";
}

const coverage = (files: Measured[]) => ({
  type: "test:coverage",
  data: { summary: { files } },
});

describe("coverage guard", () => {
  const ALL = ["index.ts", "errors.ts", "graph.ts", "input.ts", "labeled-graph.ts", "text.ts", "visualization.ts"];

  it("accepts files at exactly 95 percent", () => {
    expect(guard.coverageProblems([file("a.ts", 95, 95)], ["a.ts"])).toEqual([]);
  });

  it("names a file below the line bar, and one below the branch bar", () => {
    const problems = guard.coverageProblems(
      [file("a.ts", 94.99, 100), file("b.ts", 100, 50)],
      ["a.ts", "b.ts"],
    );
    expect(problems).toEqual([
      "a.ts: lines 94.99% is below 95%",
      "b.ts: branches 50.00% is below 95%",
    ]);
  });

  it("names a file that was not measured", () => {
    expect(guard.coverageProblems([], ["a.ts"])).toEqual(["not measured: a.ts"]);
  });

  it("treats a missing percentage as a failure", () => {
    expect(guard.coverageProblems([file("a.ts")], ["a.ts"]).length).toBe(2);
  });

  it("passes a run in which every source meets the bar", async () => {
    const files = ALL.map((name) => file(name, 100, 95));
    expect(await report(coverage(files))).toContain("all 7 package source files");
  });

  it("fails a run in which one file is low though the totals are high", async () => {
    const files = ALL.map((name) =>
      file(name, 100, name === "visualization.ts" ? 86.11 : 100),
    );
    expect(await failure(coverage(files))).toContain(
      "visualization.ts: branches 86.11% is below 95%",
    );
  });

  it("fails a run that produced no coverage report", async () => {
    expect(await failure({ type: "test:pass" })).toContain("no coverage report");
  });

  it("fails a run whose report lists none of the sources", async () => {
    expect(await failure(coverage([]))).toContain("not measured: graph.ts");
  });
});

// Node drops what a `node:coverage` comment marks from the figures the guard
// reads, so the directive itself has to be refused.
const directives: string = "../hooks/refuse-coverage-directives.mjs";
const { refuseCoverageDirectives } = (await import(directives)) as {
  refuseCoverageDirectives(url: string, source: string | Uint8Array): void;
};

describe("coverage directives", () => {
  const src = "file:///repo/code/packages/typescript/directed-graph/src/graph.ts";
  const planted = "/* node:coverage disable */\nexport const x = 1;\n";

  it("are refused in a package source, given as text or bytes", () => {
    for (const source of [planted, new TextEncoder().encode(planted)]) {
      expect(() => refuseCoverageDirectives(src, source)).toThrow(
        "graph.ts holds a node:coverage directive",
      );
    }
  });

  it("are not looked for outside the package, and clean sources pass", () => {
    refuseCoverageDirectives("file:///repo/tests/x.test.ts", planted);
    refuseCoverageDirectives(src, "export const x = 1;\n");
  });
});
