/**
 * @coding-adventures/doc-shard — keep a Markdown document as one file per entry
 * ============================================================================
 *
 * A changelog or backlog that every branch appends to is a merge conflict
 * waiting to happen: two pull requests that each add an entry at the top touch
 * the same lines. This package keeps such a document as a directory, `X.d/`,
 * with one file per entry plus `_meta.md` for everything above the first entry.
 * Two branches adding two entries add two different files, and never conflict.
 *
 * The three things it guarantees:
 *
 *   - BYTE-EXACT round trip. Splitting never re-serialises; it cuts the file's
 *     bytes at entry boundaries, so joining the pieces gives back the file.
 *   - A DETERMINISTIC order that every machine agrees on: filenames carry a
 *     zero-padded rank, joined in code-unit order, never locale order.
 *   - Parallel-safe NAMES: rank, readable ASCII slug, and an eight-hex digest of
 *     the entry's first line, so two different entries never share a filename.
 *
 * Modules, from the bottom up:
 *
 *   files.ts       the `DocShardFiles` port and `scopeDocShardFiles`
 *   doc-shard.ts   split, join, name and read shards (takes a port)
 *   plans.ts       `DOC_SHARD_PLANS`, the registered documents
 *   backlog.ts     the curriculum backlog's concurrency-safe ids
 *   operations.ts  shard / unshard / check, and `runDocShardCli(host)`
 *
 * This entry point never loads `node:fs`. The real binding is the `./node`
 * subpath (`nodeDocShardFiles`), and the command-line tool is the `./cli`
 * subpath, which is the only module that touches the process.
 */

export * from "./backlog.js";
export * from "./doc-shard.js";
export * from "./files.js";
export * from "./operations.js";
export * from "./plans.js";
