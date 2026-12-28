import { createHash } from "node:crypto";
import { execFile } from "node:child_process";
import { readFileSync } from "node:fs";
import { readFile, readdir } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { describe, expect, it } from "vitest";
import { checkLinks, productsLinkOptions } from "./link-check.ts";
import { parseProductModel } from "./model.ts";
import { diagramRoutes, docsRoutes } from "./render-docs.ts";
import { gitRepoIo } from "./docs-generators.ts";
import { indexPackages, loadPackages, parsePackages, slugsOfLine } from "./packages-model.ts";
import { PACKAGES_LINE } from "./packages-scope.ts";
import { packageRoutes } from "./render-packages.ts";

const execFileAsync = promisify(execFile);
const here = dirname(fileURLToPath(import.meta.url));
const forme = resolve(here, "../../packages/typescript/forme-cli/bin/forme.mjs");
// The same explicit V8 heap as `npm run build` (package.json): a full build of the
// ~2,200 pages peaks above Node's default old-space limit on the macOS runner.
const NODE_HEAP = "--max-old-space-size=4096";

describe("reproducible build", () => {
  it("produces byte-identical output from two clean builds", async () => {
    const first = await cleanBuild();
    const second = await cleanBuild();
    const slugs = (await readdir(resolve(here, "data")))
      .filter(name => name.endsWith(".product"))
      .map(name => name.replace(/\.product$/, ""));
    const pageRoutes = (await readdir(resolve(here, "data/pages")))
      .filter(name => name.endsWith(".page"))
      .map(name => JSON.parse(readFileSync(resolve(here, "data/pages", name), "utf8")).route as string);
    const models = slugs.map(slug => parseProductModel(JSON.parse(readFileSync(resolve(here, "data", `${slug}.product`), "utf8"))));
    const packagesData = parsePackages(loadPackages(resolve(here, "../data")));
    const packages = indexPackages(packagesData, models, PACKAGES_LINE === null ? null : slugsOfLine(PACKAGES_LINE, models, packagesData));
    expect(Object.keys(first).sort()).toEqual(
      [
        "products/index.html", "products/build-report.json", "products/build-report/index.html", "products/wayback/index.html", "products/wayback/gate-level/index.html",
        ...slugs.map(slug => `products/${slug}/index.html`),
        ...pageRoutes.map(route => `${route}/index.html`),
        // Forme copies each declared screenshot under a content hash (PF01 section 7).
        ...models.flatMap(model => model.screenshots).map(shot => {
          const name = shot.src.slice(shot.src.lastIndexOf("/") + 1);
          const dot = name.lastIndexOf(".");
          const sha = createHash("sha256").update(readFileSync(resolve(here, "../../..", shot.src))).digest("hex");
          return `products/assets/${name.slice(0, dot)}.${sha}${name.slice(dot)}`;
        }),
        "factory/now-building/index.html", // a constant page (now-building-page.ts), not a data file
        ...docsRoutes(models).map(route => route.slice(1)),
        ...diagramRoutes(models, gitRepoIo(resolve(here, "../../.."))).map(route => route.slice(1)),
        ...packageRoutes(packages).map(route => route.slice(1)),
      ].sort(),
    );
    expect(second).toEqual(first);
    // PF-021: the second build is on disk; every internal link of every page resolves.
    const links = checkLinks(resolve(here, "dist"), productsLinkOptions(here));
    expect(links.problems).toEqual([]);
    expect(links.pages).toBeGreaterThan(40);
    // Two clean builds of ~2,200 pages plus a full link check. On the Windows
    // runner the whole products package took ~890s in a passing run and timed
    // out here at 10 minutes in the next, so a 10-minute budget for this one
    // test left no margin as the site grows. 20 minutes keeps it a hang guard,
    // not a performance gate; build speed is tracked separately.
  }, 1_200_000);
});

async function cleanBuild(): Promise<Record<string, string>> {
  await run("clean");
  await run("build", "--reproducible");
  const hashes: Record<string, string> = {};
  for (const path of await walk(resolve(here, "dist"))) {
    const bytes = await readFile(resolve(here, "dist", path));
    hashes[path] = createHash("sha256").update(bytes).digest("hex");
  }
  return hashes;
}

async function run(...args: string[]): Promise<void> {
  const configArgs = process.env.PRODUCTS_BUILD_ACTIVITY_FIXTURE === "1"
    ? ["--config", "forme.activity-test.config.ts"]
    : [];
  const result = await execFileAsync(process.execPath, [NODE_HEAP, forme, ...args, ...configArgs], { cwd: here });
  expect(result.stderr).toBe("");
}

async function walk(root: string, prefix = ""): Promise<string[]> {
  const out: string[] = [];
  for (const entry of await readdir(join(root, prefix), { withFileTypes: true })) {
    const rel = prefix === "" ? entry.name : `${prefix}/${entry.name}`;
    if (entry.isDirectory()) out.push(...await walk(root, rel));
    else out.push(rel);
  }
  return out;
}
