/**
 * site-styles.ts — assemble the products site's stylesheet.
 *
 * The site CSS is the concatenation of
 *
 *     1. every Lattice source in `latticePaths`, compiled to CSS (in order), then
 *     2. the hand-written `products.css`.
 *
 * Only the design tokens (tokens.lattice) are Lattice so far (FM04 9.7, issue
 * #21011); the rest of products.css stays plain CSS until later slices move it.
 *
 * Boundaries.  This module is pure apart from the two things it is handed:
 *
 *   - `readText`  reads one stylesheet source by its configured path.  The stage
 *                 supplies a reader scoped to exactly the configured files.
 *   - `compiler`  turns Lattice text into CSS (forme-style-lattice's
 *                 `LatticeCompiler`), so tests can inject a fake and the stage
 *                 binds the real transpiler at the application boundary.
 *
 * Failure.  A Lattice error throws `LatticeStyleError` (file, line, column) and
 * no stylesheet is returned, so the site build fails instead of shipping partial
 * CSS.  The result depends only on the source texts, so builds are deterministic.
 */

import { compileLatticeStyle, type LatticeCompiler } from "@coding-adventures/forme-style-lattice";

export interface SiteStyleSources {
  /** Repository-relative path of the hand-written stylesheet (products.css). */
  readonly cssPath: string;
  /** Lattice sources compiled in front of it, in order. */
  readonly latticePaths: readonly string[];
  readonly readText: (path: string) => Promise<string>;
  readonly compiler: LatticeCompiler;
}

export async function loadSiteCss(sources: SiteStyleSources): Promise<string> {
  const parts: string[] = [];
  for (const path of sources.latticePaths) {
    const text = await sources.readText(path);
    parts.push(compileLatticeStyle(sources.compiler, { name: path, text }).css);
  }
  parts.push(await sources.readText(sources.cssPath));
  return parts.join("\n");
}
