/*
 * Rewrite `geometry.jsdom.json` from jsdom itself (BR05 §8).
 *
 *   node tests/fixtures/geometry-golden.mjs <path to an installed jsdom>
 *
 * jsdom is not a dependency of dom-env: a manifest may not newly declare it
 * (B06b). Run this with the copy a package that still declares it installed.
 */
import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { resolve } from "node:path";

const load = createRequire(import.meta.url);
const root = resolve(process.argv[2]);
const { JSDOM } = load(root);
const file = new URL("./geometry.jsdom.json", import.meta.url);
const golden = JSON.parse(readFileSync(file, "utf8"));
golden.jsdom = load(resolve(root, "package.json")).version;

const { document } = new JSDOM("<!DOCTYPE html><body></body>").window;
for (const one of golden.cases) {
  const element = one.svg
    ? document.createElementNS("http://www.w3.org/2000/svg", one.tag)
    : document.createElement(one.tag);
  for (const [name, value] of Object.entries(one.attributes)) element.setAttribute(name, value);
  if (one.attached) document.body.appendChild(element);
  const rect = element.getBoundingClientRect();
  one.rect = Object.fromEntries(golden.fields.map((field) => [field, rect[field]]));
}
writeFileSync(file, JSON.stringify(golden, null, 2) + "\n");
