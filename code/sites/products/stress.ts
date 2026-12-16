/**
 * stress.ts — the Forme stress-test measurements recorded in the README
 * ("Forme stress test (PF-021)").  Run it from this directory:
 *
 *     npx tsx stress.ts
 *
 * It measures, on the machine it runs on:
 *
 *   1. a clean build (`forme clean`, `forme build`) and the verify step;
 *   2. the emitted pages: how many, and their weight (largest and median);
 *   3. a second build with nothing changed;
 *   4. an incremental build after editing ONE docs source file, with Forme's own
 *      build report: per-stage cache hits and misses, and the pages whose bytes
 *      changed versus the pages that came out identical.
 *
 * The edited source is restored byte for byte afterwards (it is a tracked file,
 * so `git diff` is also clean).  Wall-clock numbers vary by machine; the
 * counts do not.  Nothing here is part of the build or the tests.
 */

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const forme = resolve(here, "../../packages/typescript/forme-cli/bin/forme.mjs");
// The same explicit V8 heap as `npm run build` (package.json): a full build of the
// ~2,200 pages peaks above Node's default old-space limit on the macOS runner.
const NODE_HEAP = "--max-old-space-size=4096";
const edited = resolve(here, "../../specs/cli-builder-v1.1-spec.md");

function run(...args: string[]): number {
  const start = process.hrtime.bigint();
  execFileSync(process.execPath, [NODE_HEAP, forme, ...args], { cwd: here, stdio: ["ignore", "ignore", "inherit"] });
  return Number(process.hrtime.bigint() - start) / 1e9;
}

function walk(root: string, prefix = ""): string[] {
  return readdirSync(join(root, prefix)).sort().flatMap(name => {
    const rel = prefix === "" ? name : `${prefix}/${name}`;
    return statSync(join(root, rel)).isDirectory() ? walk(root, rel) : [rel];
  });
}

function snapshot(): Map<string, { sha: string; bytes: number; mtimeMs: number }> {
  const dist = resolve(here, "dist");
  const out = new Map<string, { sha: string; bytes: number; mtimeMs: number }>();
  for (const file of walk(dist).filter(name => !name.startsWith("."))) {
    const bytes = readFileSync(join(dist, file));
    out.set(file, { sha: createHash("sha256").update(bytes).digest("hex"), bytes: bytes.byteLength, mtimeMs: statSync(join(dist, file)).mtimeMs });
  }
  return out;
}

function report(path: string): { buildId: string; stages: { id: string; hits: number; misses: number; consumed: number; produced: number }[] } {
  const raw = JSON.parse(readFileSync(path, "utf8"));
  return {
    buildId: raw.buildId,
    stages: raw.stages.map((s: any) => ({ id: s.instanceId, hits: s.cacheHits, misses: s.cacheMisses, consumed: s.itemsConsumed, produced: s.itemsProduced })),
  };
}

const median = (xs: number[]): number => { const s = [...xs].sort((a, b) => a - b); const m = s.length >> 1; return s.length % 2 ? s[m]! : (s[m - 1]! + s[m]!) / 2; };

// 1-2. clean build, then the page weights
run("clean");
const cleanBuild = run("build", "--report", "dist/.forme-build-report.json");
const first = snapshot();
await new Promise(done => setTimeout(done, 1100));    // so file modification times can tell rewritten files apart
const firstReport = report(resolve(here, "dist/.forme-build-report.json"));
const verifyStart = process.hrtime.bigint();
execFileSync(process.execPath, [resolve(here, "node_modules/tsx/dist/cli.mjs"), "verify.ts"], { cwd: here, stdio: ["ignore", "ignore", "inherit"] });
const verify = Number(process.hrtime.bigint() - verifyStart) / 1e9;
const html = [...first].filter(([name]) => name.endsWith(".html")).map(([, v]) => v.bytes);

// 3. nothing changed
const noChange = run("build", "--report", "dist/.forme-build-report.json");
const noChangeReport = report(resolve(here, "dist/.forme-build-report.json"));

// 4. edit one docs source
const original = readFileSync(edited);
let incremental = 0;
let after: ReturnType<typeof snapshot>;
let incrementalReport: ReturnType<typeof report>;
try {
  // The edit must change a rendered page: add a visible line to a section the docs select.
  const text = original.toString("utf8");
  writeFileSync(edited, text.replace("## 1. Overview\n", "## 1. Overview\n\nStress-test edit.\n"));
  incremental = run("build", "--report", "dist/.forme-build-report.json");
  after = snapshot();
  incrementalReport = report(resolve(here, "dist/.forme-build-report.json"));
} finally {
  writeFileSync(edited, original);
}
const changed = [...after].filter(([name, v]) => first.get(name)?.sha !== v.sha).map(([name]) => name);
const rewritten = [...after].filter(([name, v]) => first.get(name)?.mtimeMs !== v.mtimeMs).map(([name]) => name);
run("build", "--report", "dist/.forme-build-report.json");     // leave dist matching the restored source

console.log(JSON.stringify({
  cleanBuildSeconds: +cleanBuild.toFixed(2),
  verifySeconds: +verify.toFixed(2),
  files: first.size,
  htmlPages: html.length,
  pageBytes: { max: Math.max(...html), median: median(html), total: html.reduce((a, b) => a + b, 0) },
  noChangeBuildSeconds: +noChange.toFixed(2),
  incrementalBuildSeconds: +incremental.toFixed(2),
  editedFile: "code/specs/cli-builder-v1.1-spec.md",
  pagesWithChangedBytes: changed,
  filesRewrittenOnDisk: rewritten.length,
  buildIds: { clean: firstReport.buildId, noChange: noChangeReport.buildId, afterEdit: incrementalReport!.buildId },
  stages: { clean: firstReport.stages, afterEdit: incrementalReport!.stages },
}, null, 2));
