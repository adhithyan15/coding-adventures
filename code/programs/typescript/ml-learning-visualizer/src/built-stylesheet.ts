/**
 * built-stylesheet.ts — the CSS a built page actually loads.
 *
 * `vite build` writes each stylesheet as a file and links it from index.html:
 *
 *     dist/index.html  --<link data-lattice href>-->  dist/assets/app-*.css
 *
 * Reading through the link, rather than guessing a file name, also proves that
 * the page loads what we are about to inspect.  Used by tests only.
 */

import { readFileSync } from "node:fs";
import { join } from "node:path";

export function builtStylesheet(dist: string): string {
  const page = readFileSync(join(dist, "index.html"), "utf8");
  const links = [...page.matchAll(/<link [^>]*data-lattice[^>]*href="([^"]+)"/g)];
  if (links.length === 0) {
    throw new Error("index.html links no Lattice stylesheet; run `npm run build` first");
  }
  // The href carries the deploy base; the file is always under dist/assets.
  return links
    .map((link) => readFileSync(join(dist, "assets", link[1]!.split("/").pop()!), "utf8"))
    .join("\n");
}
