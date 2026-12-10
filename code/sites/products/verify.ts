/**
 * verify.ts — post-build verification for the products site.
 *
 * Runs after `forme build` and checks, fail-closed:
 *   1. the build report succeeded and carries the `site` DeployArtifact;
 *   2. every `data/<slug>.product` has a route `/products/<slug>/index.html`,
 *      plus the catalog, and no route lacks a data file;
 *   3. the sha256 manifest in the report equals the bytes on disk;
 *   4. no page ships a script or an unresolved asset placeholder, and every
 *      page carries the "Built with Forme" footer;
 *   5. the published build report (`products/build-report.json`) lists the
 *      real stages and carries the sha256 of every page, matching the bytes on
 *      disk, with no absolute paths;
 *   6. the claims lint passes for every product (paths exist, `Live` is
 *      backed by a deployed route, privacy deny-list is clean);
 *   7. every prose page (`data/pages/*.page`) has its route, and its text
 *      passes the same privacy deny-list;
 *   8. the wayback collection (`data/wayback.collection`) has its route, and
 *      every card passes the claims lint (paths exist, `Live` is backed);
 *   9. the documentation sites (`docs` lists) have their routes, and the link
 *      checker finds every internal href and fragment of every page resolvable.
 */

import { createHash } from "node:crypto";
import { readFile, readdir, rm } from "node:fs/promises";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { PIPELINE_STAGES, REPORT_JSON_ROUTE, REPORT_PAGE_ROUTE, type PublishedBuildReport } from "./build-report.ts";
import { lintProduct, lintText, lintWayback, loadWordlist } from "./claims.ts";
import { pageStrings, parsePageModel } from "./page-model.ts";
import { NOW_BUILDING_PAGE } from "./now-building-page.ts";
import { activityStrings, loadActivity } from "./activity.ts";
import { parseProductModel } from "./model.ts";
import { diagramRoutes, docsRoutes } from "./render-docs.ts";
import { gitRepoIo } from "./docs-generators.ts";
import { indexPackages, loadPackages, parsePackages, slugsOfLine } from "./packages-model.ts";
import { PACKAGES_LINE } from "./packages-scope.ts";
import { packageRoutes, packageStrings } from "./render-packages.ts";
import { checkLinks, productsLinkOptions } from "./link-check.ts";
import { WAYBACK_ROUTE, parseWaybackCollection, waybackEntries } from "./wayback-model.ts";

const here = dirname(fileURLToPath(import.meta.url));
const dist = resolve(here, "dist");
const reportPath = resolve(dist, ".forme-build-report.json");
const report = JSON.parse(await readFile(reportPath, "utf8")) as BuildReport;
const site = report.outputs.site;
if (report.schemaVersion !== 1 || report.outcome !== "success" || site?.kind !== "DeployArtifact") {
  throw new Error("Products Forme build report is missing its successful site artifact");
}

const dataFiles = (await readdir(resolve(here, "data"))).filter(name => name.endsWith(".product")).sort();
if (dataFiles.length === 0) throw new Error("Products site has no data files");
const slugs = dataFiles.map(name => name.replace(/\.product$/, ""));

const pageDataFiles = (await readdir(resolve(here, "data/pages"))).filter(name => name.endsWith(".page")).sort();
if (pageDataFiles.length === 0) throw new Error("Products site has no prose pages");
// The /factory/now-building/ page is a constant in now-building-page.ts, so it is added by hand here.
const pageNames = [...pageDataFiles, "now-building-page.ts"];
const pages = [
  ...await Promise.all(pageDataFiles.map(async name =>
    parsePageModel(JSON.parse(await readFile(resolve(here, "data/pages", name), "utf8")), name))),
  NOW_BUILDING_PAGE,
];

const wayback = parseWaybackCollection(JSON.parse(await readFile(resolve(here, "data/wayback.collection"), "utf8")));

const productModels = await Promise.all(dataFiles.map(async name =>
  parseProductModel(JSON.parse(await readFile(resolve(here, "data", name), "utf8")), name)));

// The package pages (PF-020b): the same scope the render stage used.
const packagesData = parsePackages(loadPackages(resolve(here, "../data")));
const packages = indexPackages(packagesData, productModels,
  PACKAGES_LINE === null ? null : slugsOfLine(PACKAGES_LINE, productModels, packagesData));

const pageRoutes = [
  "/products/index.html",
  `/${WAYBACK_ROUTE}/index.html`,
  ...wayback.sections.filter(section => section.subpage !== null).map(section => `/${WAYBACK_ROUTE}/${section.subpage}/index.html`),
  ...slugs.map(slug => `/products/${slug}/index.html`),
  ...pages.map(page => `/${page.route}/index.html`),
  ...docsRoutes(productModels),
  ...diagramRoutes(productModels, gitRepoIo(resolve(here, "../../.."))),
  ...packageRoutes(packages),
].sort();
const expectedRoutes = [...pageRoutes, REPORT_JSON_ROUTE, REPORT_PAGE_ROUTE].sort();
const actualRoutes = site.manifest.routes.map(route => route.pattern).sort();
if (JSON.stringify(actualRoutes) !== JSON.stringify(expectedRoutes)) {
  throw new Error(`Products routes differ.\n expected ${JSON.stringify(expectedRoutes)}\n actual   ${JSON.stringify(actualRoutes)}`);
}
// The only assets a Products page may ship are the screenshots its `.product`
// records declare (PF01 section 7).  Forme copies each under a content hash
// (`<stem>.<sha256>.<ext>`); every one must be declared, hashed correctly and
// on disk, and nothing undeclared may ride along.
const screenshotSrcs = [...new Set(productModels.flatMap(model => model.screenshots.map(shot => shot.src)))].sort();
const expectedAssetNames = screenshotSrcs.map(src => src.slice(src.lastIndexOf("/") + 1)).sort();
const actualAssets = site.manifest.assets;
const actualAssetNames = actualAssets.map(asset => {
  const match = /^products\/assets\/(.+)\.([0-9a-f]{64})(\.[a-z]+)$/.exec(asset.path);
  if (match === null || match[2] !== asset.sha256) throw new Error(`Products asset is not content-hashed: ${asset.path}`);
  return `${match[1]}${match[3]}`;
}).sort();
if (JSON.stringify(actualAssetNames) !== JSON.stringify(expectedAssetNames)) {
  throw new Error(`Products assets differ from the declared screenshots.\n expected ${JSON.stringify(expectedAssetNames)}\n actual   ${JSON.stringify(actualAssetNames)}`);
}
if (site.files.length !== expectedRoutes.length + actualAssets.length) {
  throw new Error(`Products report lists ${site.files.length} files, expected ${expectedRoutes.length + actualAssets.length}`);
}

for (const file of site.files) {
  if (file.sha256 === null) throw new Error(`Products report did not hash ${file.path}`);
  const bytes = await readFile(resolve(dist, file.path));
  if (createHash("sha256").update(bytes).digest("hex") !== file.sha256) {
    throw new Error(`Products report and on-disk bytes differ for ${file.path}`);
  }
  if (!file.path.endsWith(".html")) continue;
  const text = bytes.toString("utf8");
  if (text.includes("<script") || text.includes("forme-asset:")) {
    throw new Error(`Products page has a script or unresolved asset: ${file.path}`);
  }
  if (!text.includes("Built with <a")) throw new Error(`Products page is missing the Built with Forme footer: ${file.path}`);
}

// The published report must describe this build exactly.
const realStages = report.stages.map(stage => ({ id: stage.instanceId, stage: stage.stageName }));
if (JSON.stringify(realStages) !== JSON.stringify(PIPELINE_STAGES)) {
  throw new Error(`Published stage list differs from the real build.\n real ${JSON.stringify(realStages)}`);
}
const reportText = await readFile(resolve(dist, REPORT_JSON_ROUTE.slice(1)), "utf8");
const published = JSON.parse(reportText) as PublishedBuildReport;
// The report hashes each page as the renderer produced it, with `forme-asset:<id>`
// placeholders; the emitter then rewrites those to hashed public URLs.  Undo that
// rewrite (the manifest records every id and path) so the hash is comparable.
const pageFiles = site.files.filter(file => pageRoutes.includes(`/${file.path}`));
const placeholderHash = async (path: string): Promise<string> => {
  let text = await readFile(resolve(dist, path), "utf8");
  for (const asset of actualAssets) text = text.replaceAll(`/coding-adventures/${asset.path}`, `forme-asset:${asset.id}`);
  return createHash("sha256").update(text).digest("hex");
};
const want = (await Promise.all(pageFiles.map(async file => `${file.path}:${await placeholderHash(file.path)}`))).sort();
const have = published.outputs.map(output => `${output.path}:${output.sha256}`).sort();
if (JSON.stringify(want) !== JSON.stringify(have)) {
  throw new Error("Published build report hashes differ from the pages on disk");
}
if (/(?:\/Users\/|\/home\/|[A-Za-z]:\\|\.forme\/)/.test(reportText)) {
  throw new Error("Published build report contains a local path");
}

const wordlist = loadWordlist();
const repoRoot = resolve(here, "../../..");
const problems: string[] = [];
for (const name of dataFiles) {
  const model = parseProductModel(JSON.parse(await readFile(resolve(here, "data", name), "utf8")), name);
  problems.push(...lintProduct(model, { repoRoot, wordlist }));
}
problems.push(...lintWayback(wayback, new Set(slugs), { repoRoot, wordlist }));
for (const [index, page] of pages.entries()) {
  problems.push(...lintText(pageStrings(page), pageNames[index]!, wordlist));
}
// PF-019: the optional activity feed and open-PR snapshot are public the moment
// they render, so their strings face the same deny-list.  loadActivity also
// validates their shape and refuses anything malformed.
problems.push(...lintText(packageStrings(packages), "package pages", wordlist));
problems.push(...lintText(activityStrings(loadActivity(resolve(repoRoot, "code/sites/data"), wordlist)), "activity feed", wordlist));
if (problems.length > 0) throw new Error(`Claims lint failed:\n${problems.join("\n")}`);

// PF-021: every internal link of every page resolves to an emitted file and anchor.
const links = checkLinks(dist, productsLinkOptions(here));
if (links.problems.length > 0) throw new Error(`Link check failed:\n${links.problems.join("\n")}`);

await rm(reportPath);
console.log(`products verification: ${links.pages} pages, ${links.internal} internal links resolved (${links.otherSite} to other sites, ${links.external} external not fetched), catalog + ${slugs.length} product pages + ${packages.data.packages.length} package pages + ${pages.length} prose pages (${pages.map(page => page.route).join(", ")}) + wayback collection (${waybackEntries(wayback).length} entries) + build report (${slugs.join(", ")})`);

interface BuildReport {
  readonly schemaVersion: number;
  readonly outcome: string;
  readonly stages: readonly { readonly instanceId: string; readonly stageName: string }[];
  readonly outputs: {
    readonly site?: {
      readonly kind: string;
      readonly manifest: {
        readonly routes: readonly { readonly pattern: string }[];
        readonly assets: readonly { readonly id: string; readonly path: string; readonly sha256: string }[];
      };
      readonly files: readonly { readonly path: string; readonly sha256: string | null }[];
    };
  };
}
