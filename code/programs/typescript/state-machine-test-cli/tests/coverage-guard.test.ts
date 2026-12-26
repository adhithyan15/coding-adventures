/**
 * Negative controls for the coverage gate: hand the guard a made-up coverage
 * report and check that it refuses a bad one. A gate that has never been seen
 * to fail is not known to work.
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";

// The hook is plain JavaScript; a computed specifier keeps tsc from asking for
// declarations.
const HOOK = "../hooks/coverage-guard.mjs" as string;
const NAMES = ["index", "dfa", "errors", "limits", "minimize", "modal", "names", "nfa", "pda", "render", "sealed-set", "stack", "table", "types"];

type Figures = { coveredLinePercent: number; coveredBranchPercent: number };

async function run(change: Record<string, Partial<Figures>>): Promise<string> {
  const { default: guard } = await import(HOOK);
  const files = NAMES.map((name) => ({
    path: `/repo/code/packages/typescript/state-machine/src/${name}.ts`,
    coveredLinePercent: 100,
    coveredBranchPercent: 100,
    ...change[name],
  }));
  async function* events() {
    yield { type: "test:coverage", data: { summary: { files } } };
  }
  let output = "";
  for await (const chunk of guard(events())) {
    output += chunk;
  }
  return output;
}

async function refusal(change: Record<string, Partial<Figures>>): Promise<string> {
  try {
    await run(change);
    return "";
  } catch (error) {
    return (error as Error).message;
  }
}

describe("coverage guard", () => {
  it("passes a report where every file reaches 95", async () => {
    const out = await run({ pda: { coveredLinePercent: 95, coveredBranchPercent: 95 } });
    expect(out.includes("95 % or more")).toBe(true);
  });

  it("refuses one file under 95 branches", async () => {
    const message = await refusal({ pda: { coveredBranchPercent: 94.99 } });
    expect(message.endsWith("pda.ts")).toBe(true);
  });

  it("refuses one file under 95 lines", async () => {
    const message = await refusal({ dfa: { coveredLinePercent: 90 } });
    expect(message.endsWith("dfa.ts")).toBe(true);
  });
});
