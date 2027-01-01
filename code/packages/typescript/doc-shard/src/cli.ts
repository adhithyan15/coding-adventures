// cli.ts — doc-shard-cli: split a Markdown document into `X.d/`, render a
// local aggregate, or validate the shards (spec: HL21, extended by HL22/HL23).
//
// This file is the APPLICATION BOUNDARY. It is the only place that reads
// `process.argv`, writes to the process's streams, decides where the
// repository is, and builds the real file port. Everything it does is in
// `operations.ts`, which takes all of those as parameters.
//
// ---------------------------------------------------------------------------
// What this is for
// ---------------------------------------------------------------------------
//
// `src/doc-shard.ts` teaches this package to split and rejoin a Markdown
// document. This is the other half: the tool that moves a document between the
// two forms and, more importantly, the `--check` that stops them drifting apart.
//
// The compromise is the same one `shard-cli` makes, and compromises rot when
// nobody remembers what they bought:
//
//   * `BACKLOG.d/` and `CHANGELOG.d/` are the SOURCE OF TRUTH. They are what
//     authors edit, and the reason they exist is that one file per entry means
//     five parallel level-authoring agents touch five different files.
//   * `BACKLOG.md` and `CHANGELOG.md` are optional LOCAL RENDERED VIEWS. They
//     are gitignored and must never be committed.
//
// Unlike `core/spine.json`, neither aggregate has a runtime consumer. Keeping
// them tracked therefore bought no delivery capability and preserved exactly
// the shared-file conflict the shards were meant to remove. HL23 deletes the
// tracked copies. Relative documentation links now point at the shard directory,
// and the repository policy recognises `CHANGELOG.d/_meta.md` as the package's
// changelog entry point. `--unshard` remains available when a reader wants one
// searchable file, but its output is local and ignored.
//
// ---------------------------------------------------------------------------
// Why the round trip is byte-exact, and why that is cheap here
// ---------------------------------------------------------------------------
//
// `unshard(shard(x))` must equal `x` byte for byte, or the two forms cannot both
// be trusted and `--check` becomes noise that people learn to ignore.
//
// On the JSON side that took work: `JSON.stringify(value, null, 2) + "\n"` had
// to be verified to reproduce the committed bytes, and the array had to be the
// last top-level key so it would land back where it started. None of that
// applies to prose. This tool never re-serializes anything — it slices the
// file's bytes at heading boundaries and writes the slices out verbatim, so the
// rebuild is `concat`, and `concat(split(x)) === x` for the same reason cutting
// a rope and taping it back together gives you the rope. `splitDocument`
// asserts it anyway, on every run.
//
// The migration therefore introduces NO normalization whatsoever. The
// regenerated monoliths are byte-identical to the pre-migration files, which was
// demonstrated by diffing them rather than by reasoning about them.
import { dirname, isAbsolute, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { parseCheckoutCommand, parseDocShardCommand } from "./cli-builder.js";
import { loadDocShardCheckout } from "./checkout-binding.js";
import { nodeDocShardFiles } from "./node-files.js";
import { type DocShardCheckout, oneLine, runDocShardCli } from "./operations.js";
import { DOC_SHARD_PLANS } from "./plans.js";
export type { DocShardCheckout } from "./operations.js";

/**
 * The repository root.
 *
 * Found from this file's own location, not the current directory (see the
 * lesson `doc-shard-cli-checks-the-checkout-it-is-installed-in-not-the`). The
 * registered documents live all over the repository, so there is no narrower
 * anchor that contains them all.
 *
 * Widening the root widens what a path could reach, so the CLI never accepts an
 * arbitrary path to operate on: `--shard <path>` FILTERS `DOC_SHARD_PLANS` by
 * exact match and refuses anything not already in the table. A path that is not
 * a plan cannot be written, whatever it says. `safeDocumentPath` is
 * belt-and-braces on top of that, applied to the table's own entries so that a
 * later edit to the table cannot quietly introduce an escape.
 *
 * The `..` count is the same from `src/` and from `dist/`, because `tsc` emits
 * `dist/` as a sibling of `src/` with `rootDir: "./src"`. That was checked
 * against `tsconfig.json`, not assumed — a CLI that resolves a different root
 * when compiled than when tested is a bug that only ever appears in CI.
 */
export function defaultRepoRoot(here: string = dirname(fileURLToPath(import.meta.url))): string {
  // src|dist -> doc-shard -> typescript -> packages -> code -> repo
  const root = resolve(here, "..", "..", "..", "..", "..");
  // Five steps up is only the repository root when the package sits at its
  // place in the repository. Installed from a tarball
  // (`node_modules/@coding-adventures/doc-shard/dist`), the same five steps
  // land on the parent of the consuming project, and the CLI would read and
  // write registered paths there. Refuse instead.
  if (resolve(root, "code", "packages", "typescript", "doc-shard") !== resolve(here, "..")) {
    throw new Error(
      `doc-shard-cli: '${resolve(here, "..")}' is not code/packages/typescript/doc-shard ` +
        "inside a repository checkout, so it has no repository root to check",
    );
  }
  return root;
}

/** Run with the process streams and an explicitly bound checkout if provided. */
export function main(
  args: readonly string[] = process.argv.slice(2),
  checkout?: DocShardCheckout,
): number {
  try {
    let target = checkout;
    let command = args;
    if (target === undefined && (args[0] === "--checkout" || args[0]?.startsWith("--checkout="))) {
      const bound = parseCheckoutCommand(args);
      if (bound === undefined) {
        process.stderr.write("usage: doc-shard-cli --checkout <plan.json> -- <command> [operand]\n");
        return 2;
      }
      target = loadDocShardCheckout(bound.path);
      command = bound.command;
    }
    target ??= { root: defaultRepoRoot(), plans: DOC_SHARD_PLANS };
    if (!isAbsolute(target.root)) throw new Error("the checkout root must be absolute");
    return runDocShardCli({
      ...target,
      args: command,
      parseCommand: parseDocShardCommand,
      files: nodeDocShardFiles,
      stdout: process.stdout,
      stderr: process.stderr,
    });
  } catch (cause) {
    // A launcher outside a configured checkout fails before opening a document.
    process.stderr.write(`doc-shard-cli: ${oneLine(cause)}\n`);
    return 1;
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  process.exitCode = main();
}
