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
  path: `C:\\repo\\packages\\typescript\\cli-builder\\src\\${name}`,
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

describe("coverage guard", () => {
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

  const failure = async (...events: unknown[]): Promise<string> => {
    try {
      await report(...events);
    } catch (e) {
      return (e as Error).message;
    }
    return "passed";
  };

  it("fails a run that produced no coverage report", async () => {
    expect(await failure({ type: "test:pass" })).toContain("no coverage report");
  });

  it("fails a run whose report lists none of the sources", async () => {
    const empty = { type: "test:coverage", data: { summary: { files: [] } } };
    expect(await failure(empty)).toContain("not measured: parser.ts");
  });
});
