// doc-shard-cli.ts — the curriculum's view of the document sharder.
//
// The sharder used to live here. It is now its own package,
// `@coding-adventures/doc-shard` (REPO01 1a), because 34 of the documents it
// keeps sharded are outside the curriculum and every contributor uses it.
//
// This file keeps the three names the curriculum's corpus tests import, so
// none of them had to change. `unshardDocContents` keeps its old two-argument
// shape: the package's version takes its file access as a parameter
// (CLAUDE.md rule 17), and this wrapper is where the curriculum binds the
// real one. To run the tool itself, use the package's CLI
// (`node ../doc-shard/dist/cli.js`), which this package's `shard:docs`,
// `unshard:docs`, `check:doc-shards` and `backlog:id` scripts do.

import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import {
  DOC_SHARD_PLANS,
  type DocShardPlan,
  scopeForPlan,
  unshardDocContents as unshardWith,
} from "@coding-adventures/doc-shard";
import { nodeDocShardFiles } from "@coding-adventures/doc-shard/node";

export { DOC_SHARD_PLANS };
export type { DocShardPlan };

/**
 * The repository root, found from this file's location.
 *
 * src|dist -> human-language-data -> typescript -> packages -> code -> repo.
 * The same depth from `src/` and `dist/`, because `tsc` emits `dist/` as a
 * sibling of `src/`.
 */
export function defaultRepoRoot(): string {
  const here = dirname(fileURLToPath(import.meta.url));
  return resolve(here, "..", "..", "..", "..", "..");
}

/**
 * The document a registered plan's shards currently mean, read through a port
 * scoped to that one document, exactly as the CLI reads it.
 */
export function unshardDocContents(root: string, plan: DocShardPlan): string {
  return unshardWith(scopeForPlan(nodeDocShardFiles, root, plan), root, plan);
}
