/**
 * forme.config.ts — seven-stage Forme DAG for the products site.
 *
 *   source → parse → resolve-assets → route → render ──────────→ emit
 *                                         └──→ load-assets ──(assets)─┘
 *
 * Routes are `/products/<slug>/index.html`, so the live URL is
 * `/coding-adventures/products/<slug>/`.  The render stage also emits the
 * catalog at `/products/index.html` and the prose pages (`data/pages/*.page`:
 * /factory/, /factory/lessons/, /factory/playbook/, /about/) and the wayback collection
 * (`data/wayback.collection`, /products/wayback/), which it reads itself because they are
 * documents, not product records.  As with the blog, the repo-name prefix
 * is a GitHub Pages detail handled by `publicPathPrefix`, not by routing.
 *
 * `reproducibleBuild: true` pins the build time, so two clean builds are
 * byte-identical (checked by product-build.test.ts).
 */

import sourceFs from "@coding-adventures/forme-source-fs";
import resolveAssetRefsFs from "@coding-adventures/forme-resolve-asset-refs-fs";
import router from "@coding-adventures/forme-router";
import loadAssetsFs from "@coding-adventures/forme-load-assets-fs";
import emitSiteFs from "@coding-adventures/forme-emit-site-fs";
import type { PipelineConfig } from "@coding-adventures/forme-pipeline-config";
import parseProduct from "./parse-product.ts";
import renderProducts from "./render-products.ts";
import { repoStateDigest } from "./repo-state.ts";
import { PACKAGES_LINE } from "./packages-scope.ts";

const config: PipelineConfig = {
  name: "coding-adventures-products",
  settings: {
    storageRoot: ".",
    cacheDir: ".forme/cache",
    reproducibleBuild: true,
    maxConcurrency: null,
    logLevel: "info",
    bestEffort: false,
    deadlineMs: null,
  },
  stages: [
    { id: "source", stage: sourceFs, config: { glob: "**/*.product", root: "data", persistIdentities: true } },
    { id: "parse", stage: parseProduct, config: {} },
    { id: "resolve-assets", stage: resolveAssetRefsFs, config: { root: "data", persistIdentities: true } },
    { id: "route", stage: router, config: { routeTemplate: "/{slug}/index.html" } },
    { id: "render", stage: renderProducts, config: { cssPath: "products.css", latticePaths: ["tokens.lattice"], pagesDir: "data/pages", waybackPath: "data/wayback.collection", statsDir: "../data", packagesLine: PACKAGES_LINE, repoRoot: "../../..", repoStateDigest: repoStateDigest("../../..") } },
    { id: "load-assets", stage: loadAssetsFs, config: { root: "data" } },
    {
      id: "emit",
      stage: emitSiteFs,
      config: { outDir: "dist", assetDir: "products/assets", publicPathPrefix: "/coding-adventures" },
    },
  ],
  wires: [
    { from: { id: "source" }, to: { id: "parse" } },
    { from: { id: "parse" }, to: { id: "resolve-assets" } },
    { from: { id: "resolve-assets" }, to: { id: "route" } },
    { from: { id: "route" }, to: { id: "render" } },
    { from: { id: "route" }, to: { id: "load-assets" } },
    { from: { id: "render" }, to: { id: "emit" } },
    { from: { id: "load-assets" }, to: { id: "emit", port: "assets" } },
  ],
  outputs: [{ fromInstance: "emit", name: "site" }],
};

export default config;
