/**
 * `node --test-timeout` caps a whole test FILE as well as each test.  A cap
 * below the sum of the budgets inside the integration file cancels it on a slow
 * runner, however generous each test's own budget is (#17972).  This runs on
 * every platform, so the mistake is caught before Windows CI meets it.
 */
import { readFileSync } from "node:fs";
import { describe, expect, it } from "@coding-adventures/test-bootstrap";

const manifest = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8")) as {
  scripts: Record<string, string>;
};
const suite = readFileSync(new URL("./windows-integration.test.ts", import.meta.url), "utf8");
const budgets = [...suite.matchAll(/(?:timeout: |\}, )(\d[\d_]*)/g)].map(match => Number(match[1]!.replaceAll("_", "")));

describe("test file time budget", () => {
  it.each(["test", "test:coverage"])("the %s script outlasts every budget in the integration file", name => {
    const cap = Number(/--test-timeout=(\d+)/.exec(manifest.scripts[name as string]!)?.[1] ?? Infinity);
    expect(budgets).toContain(240_000);
    expect(cap).toBeGreaterThan(budgets.reduce((total, budget) => total + budget, 0));
  });
});
