/**
 * diagrams.ts — where MD05's pure renderer meets this site (the application boundary).
 *
 * The renderer (`@coding-adventures/mermaid-diagram-image`) holds no host
 * authority.  What it needs from the outside is one thing: the MD04 envelope for
 * a piece of Mermaid source.  This file supplies it from a **committed envelope
 * cache** under `data/diagrams/`, read through the same narrow `RepoIo` the docs
 * pages already use, so the site build needs no Rust toolchain and no process
 * spawn:
 *
 *     data/diagrams/<sha256 of the fence text>.envelope.json
 *
 * The file name is the hash of the source, so editing a fence can never pick up a
 * stale envelope: the lookup misses and the build fails (this site requires
 * diagrams, MD03).  `refresh-diagrams.ts` regenerates the cache by running the
 * Rust `mermaid-to-diagram-ir` CLI; that is the only place a process is spawned.
 *
 * The images are published as ordinary routes: `/products/diagrams/<hash16>.svg`.
 */

import { createDiagramProvider, type DiagramProvider, type MermaidIrSource } from "@coding-adventures/mermaid-diagram-image";
import type { RepoIo } from "./docs-generators.ts";
import { BASE } from "./site-shell.ts";

/** Repository-relative directory of the committed envelopes. */
export const DIAGRAM_CACHE_DIR = "code/sites/products/data/diagrams";

/** Route directory (without the site prefix) the SVGs are published under. */
export const DIAGRAM_ROUTE_DIR = "/products/diagrams";

/** Repository path of the cached envelope for source with this SHA-256. */
export function envelopePath(sourceSha256: string): string {
  return `${DIAGRAM_CACHE_DIR}/${sourceSha256}.envelope.json`;
}

/** Route of one published image. */
export function diagramRoute(fileName: string): string {
  return `${DIAGRAM_ROUTE_DIR}/${fileName}`;
}

/**
 * Read envelopes from the committed cache.  Only a well-formed hash can become a
 * path (it is hex we computed ourselves, but the check keeps this function safe
 * to call with anything).  A missing file is `null`, not an error: the renderer
 * turns it into the `no_ir` fallback.
 */
export function cachedEnvelopes(io: Pick<RepoIo, "read">): MermaidIrSource {
  return {
    envelopeFor(_source, sourceSha256) {
      if (!/^[0-9a-f]{64}$/.test(sourceSha256)) return null;
      try {
        return io.read(envelopePath(sourceSha256));
      } catch {
        return null;
      }
    },
  };
}

/** The provider this site builds with.  `requireDiagrams`: an undrawable fence fails the build. */
export function createSiteDiagrams(io: Pick<RepoIo, "read">, requireDiagrams = true, requireAccessibleDiagrams = true): DiagramProvider {
  return createDiagramProvider({
    irSource: cachedEnvelopes(io),
    assetBase: `${BASE}${DIAGRAM_ROUTE_DIR}`,
    requireDiagrams,
    requireAccessibleDiagrams,
  });
}

/** Routes of every image the provider has produced, sorted (for route inventories). */
export function diagramAssetRoutes(provider: DiagramProvider): string[] {
  return provider.assets().map(asset => diagramRoute(asset.fileName)).sort();
}
