/**
 * Node reports coverage only for files something loaded.  Loading every source
 * file makes a new one with no tests count against the gate instead of being
 * invisible to it.
 */
import { readdirSync } from "node:fs";
import { describe, expect, it } from "@coding-adventures/test-bootstrap";

// worker-main.ts starts the worker when imported; the script excludes it too.
const notLoaded = new Set<string>(["worker-main.ts"]);
const sources = readdirSync(new URL("../src/", import.meta.url), { recursive: true, encoding: "utf8" })
  .map(name => name.replaceAll("\\", "/"))
  .filter(name => name.endsWith(".ts") && !notLoaded.has(name));

describe("coverage scope", () => {
  it("loads every source file", async () => {
    expect(sources.length).toBeGreaterThan(0);
    for (const name of sources) await import(new URL(`../src/${name}`, import.meta.url).href);
  });
});
