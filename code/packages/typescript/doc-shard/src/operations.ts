// operations.ts — the four things the CLI does: shard, unshard, check, and
// allocate a backlog id. Spec: HL21, extended by HL22/HL23; moved into its own
// package by REPO01 1a.
//
// Every function takes the `DocShardFiles` port it may use, and
// `runDocShardCli` takes its arguments, repository root, port and output
// streams as parameters. Nothing here reads `process`, imports `node:fs`, or
// decides for itself where the repository is. `cli.ts` is the application
// boundary that supplies all of them.
//
// SCOPE. `runDocShardCli` does not hand the library the port it was given. For
// each document it narrows the port with `scopeForPlan` to exactly the paths
// that one document's operations need: the document, its `.d/` directory and
// the entries directly inside it, plus `realpath` on the repository root and
// the document's parent directory (which `safeDocumentPath` canonicalises).
// A bug that computes any other path fails with "outside the granted scope"
// instead of touching it. CLAUDE.md rule 18: the smallest authority the
// operation needs, granted per binding.

import { basename, dirname, isAbsolute, join, normalize, relative as pathRelative, resolve, sep } from "node:path";
import { BACKLOG_PATH, backlogIdentityErrors, nextBacklogIdFrom } from "./backlog.js";
import {
  type DocShardPlan,
  assertRealDocFile,
  docShardContents,
  docShardDirectoryFor,
  docSplitAt,
  isDocSharded,
  isValidDocShardName,
  joinDocShards,
  listDocShardNames,
  readDocShards,
  readDocumentFile,
} from "./doc-shard.js";
import { type DocShardFiles, scopeDocShardFiles } from "./files.js";
import { appendOnlyShardGlobs, DOC_SHARD_PLANS, renderTargets } from "./plans.js";
import { assertRelativeManifestPath, reportableFilename } from "./report.js";

/** Somewhere to write a line of output: `process.stdout`, or a test's buffer. */
export interface TextSink {
  write(text: string): unknown;
}

export type DocShardCommand =
  | { readonly mode: "check"; readonly operand?: string }
  | { readonly mode: "shard" | "unshard" | "backlog-id"; readonly operand: string }
  | { readonly mode: "list"; readonly operand: "append-only-globs" | "render-targets" };

/** An invalid invocation returns undefined. Operations do not parse argv. */
export type DocShardArgumentParser = (args: readonly string[]) => DocShardCommand | undefined;

/** The application selects which documents it authorizes inside one checkout. */
export interface DocShardCheckout {
  readonly root: string;
  readonly plans: readonly DocShardPlan[];
}

/** Everything `runDocShardCli` needs from its host, passed in explicitly. */
export interface DocShardCliHost extends DocShardCheckout {
  /** The arguments after the program name. */
  readonly args: readonly string[];
  readonly parseCommand: DocShardArgumentParser;
  /** File access. Narrowed per document before the library sees it. */
  readonly files: DocShardFiles;
  readonly stdout: TextSink;
  readonly stderr: TextSink;
}

/**
 * Narrow `files` to what operating on `plan` may touch.
 *
 * The allowed set is computed from the lexical document path and from the
 * canonical parent the operation will actually use, because `safeDocumentPath`
 * returns the canonical form and every later call uses it. Canonicalising the
 * parent here is done through the UNSCOPED port, which is the caller's
 * authority, before the narrowed port exists.
 *
 *   realpath  the repository root, and the document's lexical parent
 *   any op    the document (lexical or canonical), its `.d/` directory, and
 *             any path whose parent is that `.d/` directory
 */
/** A Windows device name, which no extension makes an ordinary file. */
const WINDOWS_DEVICE_NAME =
  /^(?:CON|PRN|AUX|NUL|COM[0-9¹²³]|LPT[0-9¹²³]|CONIN\$|CONOUT\$|CLOCK\$)[ .]*(?:\..*)?$/isu;

export function scopeForPlan(files: DocShardFiles, root: string, plan: DocShardPlan): DocShardFiles {
  const lexical = resolve(root, plan.path);
  const lexicalParent = dirname(lexical);
  const documents = new Set([lexical]);
  // The canonical form joins the scope only when it is still inside the
  // canonical repository root. A committed parent that links OUT of the
  // checkout must not widen the scope to the place it points at: then the
  // scope and `safeDocumentPath` refuse independently, instead of the scope
  // quietly agreeing and leaving `safeDocumentPath` as the only check.
  try {
    const canonicalParent = files.realpath(lexicalParent);
    const inside = pathRelative(files.realpath(resolve(root)), canonicalParent);
    // `""` (the parent IS the root, as for the root `CHANGELOG.md`) is inside,
    // exactly as `safeDocumentPath` decides. `..foo` is a name, not a step up.
    if (inside !== ".." && !inside.startsWith(`..${sep}`) && !isAbsolute(inside)) {
      documents.add(join(canonicalParent, basename(lexical)));
    }
  } catch {
    // A missing parent fails inside `safeDocumentPath` with its own message;
    // the scope just keeps the lexical form.
  }
  const shardDirectories = new Set([...documents].map(docShardDirectoryFor));
  const realpathTargets = new Set([root, resolve(root), lexicalParent]);
  // An entry of a shard directory: a normalised path one step below it.
  // `dirname("X.d/..")` is `X.d`, so without the normalisation and dot-name
  // test `X.d/..` (the document's parent) and `X.d/.` (the directory itself)
  // would pass as if they were shards. The exact-match clauses need no such
  // test, and must not get one: the caller's own root may legitimately be
  // spelled `.` or `./repo`.
  //
  // The name must also mean the same thing on every file system. Windows
  // drops a trailing dot or space (`X.d\...` opens `X.d`), opens a device for
  // `CON`, `NUL`, `COM1`... whatever the extension, and reads `a:b` as stream
  // `b` of file `a`, and `a\\b` as a nested path. A trailing separator makes
  // `lstat` follow a final link.
  const isShardEntry = (path: string): boolean => {
    const name = basename(path);
    return (
      path === normalize(path) &&
      !/[\\/]$/u.test(path) &&
      name !== "." &&
      name !== ".." &&
      !/[. ]$/u.test(name) &&
      !name.includes(":") &&
      !name.includes("\\") &&
      !WINDOWS_DEVICE_NAME.test(name) &&
      shardDirectories.has(dirname(path))
    );
  };
  const allowed = (operation: keyof DocShardFiles, path: string): boolean =>
    (operation === "realpath" && realpathTargets.has(path)) ||
    documents.has(path) ||
    shardDirectories.has(path) ||
    isShardEntry(path);
  return scopeDocShardFiles(files, allowed, `the files of ${plan.path}`);
}

/**
 * Resolve a document path inside the repository root, or throw.
 *
 * Lifted from `shard-cli`'s `safeLedgerPath`, for the same reason and with the
 * same shape. Containment is decided AFTER `resolve`, never by inspecting the
 * input string for `..` — `a/b/../../../etc` contains no leading `..` and still
 * escapes.
 *
 * `assertRelativeManifestPath` runs FIRST and is the part that is easy to think
 * unnecessary. `path.relative()` is not a containment check on Windows: when the
 * two paths sit on different roots it cannot express the journey as `..` steps,
 * so it returns the target unchanged. `relative('C:\\repo', 'D:\\evil.md')` is
 * `'D:\\evil.md'`, which is neither `".."` nor `"../"`-prefixed and sails
 * through the lexical test below. UNC paths (`\\server\share\evil.md`) do the
 * same, and turn a build step into an outbound write.
 *
 * `isAbsolute` alone cannot express that rule either, because it is
 * PLATFORM-DEPENDENT: on POSIX `D:\evil.md` is an ordinary relative filename, so
 * the check silently does nothing. The shared helper applies the drive-letter
 * and UNC patterns on EVERY platform, so the rule a document path must satisfy
 * is the same wherever it is read, and the seven CLIs in this package now share
 * one definition of it rather than seven.
 */
export function safeDocumentPath(files: DocShardFiles, root: string, relative: string): string {
  assertRelativeManifestPath(
    relative,
    `doc-shard-cli: document path must be relative to the repository root, got '${relative}'`,
  );
  const output = resolve(root, relative);
  const fromRoot = normalize(pathRelative(resolve(root), output)).replaceAll("\\", "/");
  if (
    fromRoot === "" ||
    fromRoot === ".." ||
    fromRoot.startsWith("../") ||
    !fromRoot.endsWith(".md")
  ) {
    throw new Error(`doc-shard-cli: unsafe document path '${relative}'`);
  }

  // And now the part that lexical containment cannot see.
  //
  // `lstat` does not follow the FINAL component — which is what every other
  // guard in this feature checks — but it follows every component BEFORE it. So
  // `BACKLOG.d` committed as a link is refused, and `human-languages` committed
  // as a link sails through: a file removal deletes out-of-tree files and a
  // write overwrites them, with every earlier guard satisfied.
  //
  // Only `realpath` can see this. Resolving the PARENT closes every intermediate
  // component at once, and returning the resolved path means the downstream
  // operations act on the real location rather than re-walking the links.
  //
  // Comparing realpath to realpath, not realpath to `root`, matters: on macOS
  // `/var` is a link to `/private/var`, so a checkout under a symlinked path
  // would otherwise fail this check for no reason. This repository is routinely
  // checked out under OneDrive on Windows and under `/tmp` worktrees on CI,
  // both of which are exactly that situation.
  const realParent = files.realpath(dirname(output));
  assertResolvedDocumentParent(pathRelative(files.realpath(root), realParent), relative);
  return join(realParent, basename(output));
}

/** Validate the path.relative result between canonical checkout paths. */
export function assertResolvedDocumentParent(relativeParent: string, document: string): void {
  const message = `doc-shard-cli: '${document}' resolves outside the repository root — ` +
    "a parent directory is a symbolic link";
  assertRelativeManifestPath(relativeParent, message);
  const inside = relativeParent.replaceAll("\\", "/");
  if (inside === ".." || inside.startsWith("../")) {
    throw new Error(message);
  }
}

/**
 * The document bytes that the shards on disk currently mean.
 *
 * Pure enough to be the shared definition: `--unshard` writes what this returns
 * and `--check` validates against what this returns, so the two cannot disagree
 * about what the shards say.
 */
export function unshardDocContents(files: DocShardFiles, root: string, plan: DocShardPlan): string {
  const monolith = safeDocumentPath(files, root, plan.path);
  const shards = readDocShards(files, monolith, plan);
  if (shards === null) {
    throw new Error(`${plan.path}: no ${docShardDirectoryFor(plan.path)} to rebuild from`);
  }
  return joinDocShards(shards, plan);
}

/**
 * Split a document into its `.d/` directory.
 *
 * THE GATE HERE IS `isDocSharded`, NOT `existsSync`, and the difference is the
 * whole security of this function. `existsSync` FOLLOWS symlinks, so with
 * `BACKLOG.d` committed as a symlink — which git tracks as a first-class object,
 * so a pull request can contain one — an `existsSync`-gated cleanup would delete
 * every `*.md` in the link's TARGET and then write shards there. Pointed at a
 * notes directory or a sibling checkout, `npm run shard:docs` on that branch is
 * arbitrary file deletion. `listDocShardNames`'s per-entry symlink check does
 * not help: entries reached THROUGH a symlinked parent are not links
 * themselves.
 *
 * `isDocSharded` asks the port's no-follow `kind` and throws on a link, so the whole branch is
 * refused before anything is unlinked. This is the JSON sharder's lesson applied
 * without having to relearn it: a guard that lives only in the reader is a guard
 * the writer forgets, and the writer is the dangerous one.
 */
export function shardDocument(files: DocShardFiles, root: string, plan: DocShardPlan): string[] {
  const monolith = safeDocumentPath(files, root, plan.path);
  const text = readDocumentFile(files, monolith);
  const contents = docShardContents(text, plan);
  const dir = docShardDirectoryFor(monolith);

  // Remove shards the document no longer produces. Leaving them behind would
  // make the next `--check` fail with an entry nobody can find in the source —
  // the "unexpected stale shard" case `modality-cli` already guards.
  if (isDocSharded(files, monolith)) {
    const existing = listDocShardNames(files, monolith, plan);
    const legacy = existing.filter((name) => !isValidDocShardName(name));
    if (legacy.length > 0) {
      throw new Error(
        `${plan.path}: cannot reshard ${legacy.length} append-only legacy fragment(s); ` +
          `add a strict rank/slug/digest shard instead`,
      );
    }
    for (const name of existing) files.removeFile(join(dir, name));
  } else if (files.kind(dir) !== "absent") {
    // `isDocSharded` returned false for a reason other than "absent" only if
    // something that is not a directory is squatting on the name. Refuse it
    // rather than letting a recursive `makeDirectory` no-op over it.
    //
    // Defensive, and unreachable today: `isDocSharded` already throws for a
    // squatter ("exists but is not a directory"; see the CLI tests), so this
    // only matters if that function is ever relaxed. Excluded from coverage.
    /* node:coverage ignore next 2 */
    throw new Error(`doc-shard-cli: '${dir}' exists and is not a directory`);
  }

  files.makeDirectory(dir);
  const written: string[] = [];
  for (const [name, body] of contents) {
    // `createText` is O_EXCL, which does not follow symlinks and fails if the
    // path exists. Between the removal above and this write, anyone able to write
    // into the shard directory could otherwise plant a symlink at a shard name
    // and have the write follow it. Every name was just removed, so a collision
    // here means someone else is writing concurrently — which should fail the
    // run, not be papered over.
    files.createText(join(dir, name), body);
    written.push(name);
  }
  return written;
}

/**
 * Render a local monolith from the shards. Returns the bytes written.
 *
 * An existing target must be a real file because truncation follows symlinks.
 * An absent target is created exclusively (`createText`): `safeDocumentPath` already proved its
 * parent remains inside the checkout, and exclusive creation closes the race in
 * which another process plants a symlink between the absence check and write.
 */
export function unshardDocument(files: DocShardFiles, root: string, plan: DocShardPlan): string {
  const body = unshardDocContents(files, root, plan);
  const monolith = safeDocumentPath(files, root, plan.path);
  if (files.kind(monolith) === "absent") {
    files.createText(monolith, body);
  } else {
    assertRealDocFile(files, monolith);
    files.replaceText(monolith, body);
  }
  return body;
}

/**
 * The next backlog id for `subject`, read through a port scoped to the backlog.
 */
export function nextBacklogId(
  files: DocShardFiles, root: string, subject: string, plans: readonly DocShardPlan[] = DOC_SHARD_PLANS,
): string {
  const plan = plans.find((candidate) => candidate.path === BACKLOG_PATH);
  if (plan === undefined) throw new Error(`${BACKLOG_PATH}: not a registered document`);
  const scoped = scopeForPlan(files, root, plan);
  const document = safeDocumentPath(scoped, root, plan.path);
  const shards = readDocShards(scoped, document, plan);
  if (shards === null) throw new Error(`${BACKLOG_PATH}: shard directory is missing`);
  return nextBacklogIdFrom(shards.values(), subject);
}

/**
 * The CLI's behaviour, as a function of its host. Returns the exit code:
 * 0 clean, 1 a check failed, 2 a usage error.
 */
export function runDocShardCli(host: DocShardCliHost): number {
  // A refusal is a sentence for the person who ran the tool, not a crash.
  // Before REPO01 1b a malformed shard escaped as an uncaught exception, and
  // Node printed a source excerpt and a stack around the one line that
  // mattered. Every failure now ends here as `doc-shard-cli: <message>` and
  // exit code 1. `--check` also catches per document (below), so one broken
  // document does not hide the state of the others.
  try {
    return runDocShardCliUnguarded(host);
  } catch (cause) {
    host.stderr.write(`doc-shard-cli: ${oneLine(cause)}\n`);
    return 1;
  }
}

/**
 * A thrown value reduced to one printable line.
 *
 * Only the message, never `stack`: the stack names this package's files and
 * line numbers, which helps nobody running `--check`, and a message is all a
 * caller may rely on. Newlines inside a message are kept as `\n` escapes so
 * the report stays one line per failure and cannot forge a second report
 * line from text that came out of a contributor-written file.
 */
export function oneLine(cause: unknown): string {
  const text = cause instanceof Error ? cause.message : String(cause);
  return text.replace(/\r/g, "\\r").replace(/\n/g, "\\n");
}

function runDocShardCliUnguarded(host: DocShardCliHost): number {
  const { args, root, plans, stdout, stderr } = host;
  const usage =
    "usage: doc-shard-cli (--shard <path> | --unshard <path> | --check [<path>] | --backlog-id <subject>" +
    " | --list append-only-globs|render-targets)\n";
  const command = host.parseCommand(args);
  if (command === undefined || command.operand === "") {
    stderr.write(usage);
    return 2;
  }

  if (plans.length === 0) throw new Error("the checkout has no registered documents");

  const { mode, operand } = command;
  if (mode === "list") {
    // These lists describe CI's inputs and require no file access.
    const list = operand === "append-only-globs" ? appendOnlyShardGlobs(plans) : renderTargets(plans);
    stdout.write(`${list.join("\n")}\n`);
    return 0;
  }
  if (mode === "backlog-id") {
    stdout.write(`${nextBacklogId(host.files, root, operand, plans)}\n`);
    return 0;
  }

  const requested = operand;
  const selected = requested !== undefined
    ? plans.filter((plan) => plan.path === requested.replaceAll("\\", "/"))
    : plans;
  if (requested !== undefined && selected.length === 0) {
    stderr.write(
      `doc-shard-cli: '${requested}' is not a sharded document. ` +
        `Known: ${plans.map((plan) => plan.path).join(", ")}\n`,
    );
    return 2;
  }

  let failed = false;
  for (const plan of selected) {
    if (mode === "check") {
      try {
        if (checkPlan(host, plan)) failed = true;
      } catch (cause) {
        stderr.write(`doc-shard-cli: ${oneLine(cause)}\n`);
        failed = true;
      }
      continue;
    }
    const files = scopeForPlan(host.files, root, plan);
    if (mode === "shard") {
      const written = shardDocument(files, root, plan);
      stdout.write(`sharded ${plan.path} into ${written.length} files\n`);
      continue;
    }
    unshardDocument(files, root, plan);
    stdout.write(`rebuilt ${plan.path}\n`);
  }
  return failed ? 1 : 0;
}

/**
 * `--check` for one document. Returns true when a check failed. A thrown
 * refusal (a malformed shard name, a symbolic link where a file belongs) is
 * caught by the caller and reported as one more failed check.
 */
function checkPlan(host: DocShardCliHost, plan: DocShardPlan): boolean {
  const { root, stderr } = host;
  const files = scopeForPlan(host.files, root, plan);
  let failed = false;
  // --check: can the committed shards produce one structurally complete
  // document? The rendered monolith is optional and deliberately untracked.
  const monolith = safeDocumentPath(files, root, plan.path);
  if (!isDocSharded(files, monolith)) {
    stderr.write(`${plan.path}: ${docShardDirectoryFor(plan.path)} is missing\n`);
    return true;
  }
  const expected = unshardDocContents(files, root, plan);
  if (plan.path === BACKLOG_PATH) {
    const shards = readDocShards(files, monolith, plan)!;
    for (const error of backlogIdentityErrors(shards)) {
      stderr.write(`${plan.path}: ${error}\n`);
      failed = true;
    }
  }
  const shardCount = listDocShardNames(files, monolith, plan).length - 1; // `_meta.md`
  const sectionCount = docShardContents(expected, plan).size - 1;
  if (sectionCount !== shardCount) {
    // `docSplitAt`, not `plan.headingLevel`: the gate above is already
    // shape-aware, so only the MESSAGE would lie. For a bullet plan it would
    // report "exactly one level-2 section" about a document that has no
    // level-2 sections, sending the reader to hunt for `##` headings in a
    // file with one. The last surviving `headingLevel` read outside
    // `docSplitAt`, and exactly the divergence `entryStartPattern` exists to
    // stop.
    const at = docSplitAt(plan);
    stderr.write(
      `${plan.path}: ${shardCount} section shard(s) rebuild as ${sectionCount} section(s). ` +
        `Each non-meta shard must contain exactly one ` +
        `${at === "bullet" ? "top-level bullet entry" : `level-${at} section`}.\n`,
    );
    failed = true;
  }

  // If a developer rendered a local aggregate, validate it rather than letting
  // a stale ignored file masquerade as current history. Its absence is the
  // normal state of a clean checkout and is not an error.
  //
  // The port's no-follow `kind`, not an `existsSync`-style probe: a dangling
  // link is invisible to `existsSync`, so the guard behind one never runs.
  if (files.kind(monolith) !== "absent") {
    assertRealDocFile(files, monolith);
    const actual = files.readText(monolith);
    if (actual !== expected) {
      stderr.write(
        `${plan.path}: local rendered monolith is stale. ` +
          `Run 'npm run unshard:docs -- ${plan.path}'. Do not commit the result.\n`,
      );
      failed = true;
    }
  }

  // And the reverse direction: a file in the shard directory that the join
  // silently ignored.
  //
  // This deliberately does NOT compare filenames against what `--shard` would
  // emit today, which is what the JSON `--check` does. Filenames here carry an
  // ordinal that authors are expected to choose by hand — an entry wedged in
  // as `00155-…` is a legitimate, conflict-free way to insert between two
  // others, and HL21 §2.2 explicitly promises that passes without a renumber.
  // Requiring canonical names would break that promise, and would also fail
  // any shard whose heading was edited without its file being renamed.
  //
  // A missing or corrupted `.md` shard needs no separate check: the rebuilt
  // document IS the shards, so losing one shows up immediately in the byte
  // comparison above. What that comparison cannot see is a file the join never
  // looked at. `listDocShardNames` takes only `*.md`, so an entry saved as
  // `.markdown`, `.txt` or `.md.orig` — the last being what a botched merge
  // leaves behind — sits in the directory looking like content and contributes
  // nothing. The document still rebuilds cleanly, which is exactly why nobody
  // would notice.
  const ignored = files.list(docShardDirectoryFor(monolith))
    .filter((entry) => entry.kind !== "directory" && !entry.name.endsWith(".md"))
    .map((entry) => entry.name);
  for (const name of ignored) {
    stderr.write(
      `${plan.path}: ${reportableFilename(name)} is in ${docShardDirectoryFor(plan.path)} but is not ` +
        `a *.md shard, so its contents are not in the document. Rename it or remove it.\n`,
    );
    failed = true;
  }
  return failed;
}
