import { spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, readdirSync, symlinkSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { afterAll, describe, expect, it } from "@coding-adventures/test-bootstrap";
import { loadDocShardCheckout } from "../src/checkout-binding.js";
import { parseCheckoutCommand, parseDocShardCommand } from "../src/cli-builder.js";
import { main } from "../src/cli.js";
import { docShardContents, joinDocShards } from "../src/index.js";
import { tempRoot } from "./support.js";

const packageDir = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const bin = join(packageDir, "src/bin.ts");
const loader = join(packageDir, "tests/resolve-ts.mjs");
const checkout = tempRoot("doc-shard-bound-checkout-");
const unrelated = tempRoot("doc-shard-bound-cwd-");
afterAll(() => {
  checkout.cleanup();
  unrelated.cleanup();
});
const binding = join(checkout.root, "doc-shard.json");
const document = "docs/CHANGELOG.md";
const path = join(checkout.root, document);
const note = "# Changelog\n\n## New\n\nSecond.\n\n## Earlier\n\nFirst.\n";
const plan = { path: document, headingLevel: 2, newestFirst: true };
const launch = (...args: string[]) =>
  spawnSync(process.execPath, [
    "--experimental-transform-types", "--disable-warning=ExperimentalWarning", "--import", loader, bin, ...args,
  ], { cwd: unrelated.root, encoding: "utf8" });

function writeBinding(value: unknown): void {
  writeFileSync(binding, JSON.stringify(value), "utf8");
}

describe("the destination checkout launcher", () => {
  it("uses the selected binding from an unrelated directory and refuses out-of-plan targets", () => {
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, note, "utf8");
    const neighbor = join(unrelated.root, "CHANGELOG.md");
    writeFileSync(neighbor, "neighbor remains untouched\n", "utf8");
    writeBinding({ version: 1, plans: [plan] });
    const target = loadDocShardCheckout(binding);
    expect(target.plans).toEqual([plan]);
    expect(Object.isFrozen(target.plans)).toBe(true);
    expect(parseCheckoutCommand(["--checkout", binding, "--", "--check", document])).toEqual({
      path: binding, command: ["--check", document],
    });

    const sharded = launch("--checkout", binding, "--", "--shard", document);
    expect(sharded.stderr).toBe("");
    expect(sharded.status).toBe(0);
    expect(sharded.stdout).toMatch(/sharded docs\/CHANGELOG.md into 3 files/);
    expect(readdirSync(join(checkout.root, "docs/CHANGELOG.d")).length).toBe(3);
    const checked = launch("--checkout", binding, "--", "--check", document);
    expect(checked.status).toBe(0);
    expect(checked.stdout).toBe("");
    expect(checked.stderr).toBe("");
    expect(main(["--checkout=" + binding, "--", "--check", document])).toBe(0);

    const outOfPlan = launch("--checkout", binding, "--", "--unshard", "CHANGELOG.md");
    expect(outOfPlan.status).toBe(2);
    expect(outOfPlan.stderr).toMatch(/not a sharded document/);
    const absent = "docs/ABSENT.md";
    writeBinding({ version: 1, plans: [plan, { ...plan, path: absent }] });
    const missingDocument = launch("--checkout", binding, "--", "--check", absent);
    expect(missingDocument.status).toBe(1);
    expect(missingDocument.stderr.length > 0).toBe(true);
    expect(readFileSync(neighbor, "utf8")).toBe("neighbor remains untouched\n");
    expect(readFileSync(path, "utf8")).toBe(note);
  });

  it("reports usage without opening a binding for a missing or incompatible command", () => {
    for (const args of [
      ["--checkout"],
      ["--checkout", join(checkout.root, "missing.json"), "--", "--shard"],
      ["--checkout", binding, "--", "--list", "unknown"],
    ]) {
      expect(parseCheckoutCommand(args)).toBeUndefined();
      const result = launch(...args);
      expect(result.status).toBe(2);
      expect(result.stderr).toMatch(/^usage: doc-shard-cli --checkout/);
    }
  });

  it("rejects a relative root supplied by a caller", () => {
    expect(main(["--list", "render-targets"], { root: "relative", plans: [] })).toBe(1);
  });

  it("refuses help and missing-command replies from the parser boundary", () => {
    const help = () => ({ text: "usage", commandPath: ["doc-shard-cli"] });
    const empty = () => ({
      program: "doc-shard-cli", commandPath: ["doc-shard-cli"],
      flags: {}, arguments: {}, explicitFlags: [],
    });
    expect(parseDocShardCommand(["--check"], help)).toBeUndefined();
    expect(parseCheckoutCommand(["--checkout", binding, "--", "--check"], help)).toBeUndefined();
    expect(parseDocShardCommand(["--check"], empty)).toBeUndefined();
  });

  it("round-trips a document through the package's public entry", () => {
    const documentPlan = { ...plan, headingLevel: 2 as const };
    const shards = docShardContents(note, documentPlan);
    expect(shards.size).toBe(3);
    expect(joinDocShards(shards, documentPlan)).toBe(note);
  });

  it("refuses invalid portable paths, unexpected data and case-folded duplicates", () => {
    for (const contents of [
      { version: 2, plans: [plan] },
      { version: 1, plans: [] },
      { version: 1, plans: [plan], root: "." },
      { version: 1, plans: [{ ...plan, path: "../CHANGELOG.md" }] },
      { version: 1, plans: [{ ...plan, path: "docs/CON.md" }] },
      { version: 1, plans: [plan, { ...plan, path: "Docs/changelog.md" }] },
      { version: 1, plans: [{ ...plan, entryShape: "other" }] },
      { version: 1, plans: [{ ...plan, entryShape: 3 }] },
      { version: 1, plans: [{ ...plan, headingLevel: 1 }] },
      { version: 1, plans: [{ ...plan, newestFirst: "no" }] },
      { version: 1, plans: [{ ...plan, appendOnly: "no" }] },
      { version: 1, plans: [{ ...plan, arbitrary: true }] },
      { version: 1, plans: [{ ...plan, path: 1 }] },
      { version: 1, plans: [null] },
      { version: 1, plans: "none" },
      null,
    ]) {
      writeBinding(contents);
      expect(() => loadDocShardCheckout(binding)).toThrow(/invalid checkout binding/);
      const result = launch("--checkout", binding, "--", "--list", "render-targets");
      expect(result.status).toBe(1);
      expect(result.stdout).toBe("");
      expect(result.stderr).toMatch(/invalid checkout binding/);
    }
  });

  it("keeps explicit heading, record order and append policy in the bound plans", () => {
    const plans = [{ ...plan, headingLevel: 3, newestFirst: false, appendOnly: false, entryShape: "bullet" }];
    writeBinding({ version: 1, plans });
    expect(loadDocShardCheckout(binding).plans).toEqual(plans);
  });

  it("refuses malformed, oversized and linked binding files", () => {
    for (const invalid of ["{invalid", Buffer.alloc(1024 * 1024 + 1, 0x20)]) {
      writeFileSync(binding, invalid);
      expect(() => loadDocShardCheckout(binding)).toThrow(/invalid checkout binding/);
      const result = launch("--checkout", binding, "--", "--check");
      expect(result.status).toBe(1);
      expect(result.stderr).toMatch(/invalid checkout binding/);
    }
    if (process.platform !== "win32") {
      const configured = join(checkout.root, "linked.json");
      writeBinding({ version: 1, plans: [plan] });
      symlinkSync(binding, configured);
      expect(() => loadDocShardCheckout(configured)).toThrow(/invalid checkout binding/);
      const result = launch("--checkout", configured, "--", "--check");
      expect(result.status).toBe(1);
      expect(result.stderr).toMatch(/invalid checkout binding/);
    }
  });
});
