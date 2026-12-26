/**
 * built-stylesheet.ts — the CSS a built page actually loads.
 *
 * `vite build` writes each stylesheet as a file and links it from index.html:
 *
 *     dist/index.html  --<link data-lattice href>-->  dist/assets/app-*.css
 *
 * Reading through the link, rather than guessing a file name, also proves that
 * the page loads what we are about to inspect.  Used by tests only.
 *
 * A dist/ left over from an earlier build would let the tests pass on old CSS,
 * so index.html must be at least as new as every .lattice source.  This goes by
 * modification time: after a checkout touches a source, build again.  A change
 * to the compiler itself is not noticed.
 */

import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";

export function builtStylesheet(dist: string, sources: string): string {
  const built = statSync(join(dist, "index.html"), { throwIfNoEntry: false });
  if (!built) throw new Error("no dist/index.html; run `npm run build` first");
  const stale = readdirSync(sources, { recursive: true, encoding: "utf8" })
    .filter((name) => name.endsWith(".lattice"))
    .filter((name) => statSync(join(sources, name)).mtimeMs > built.mtimeMs);
  if (stale.length > 0) {
    throw new Error(`dist/ is older than ${stale.join(", ")}; run \`npm run build\` again`);
  }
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
