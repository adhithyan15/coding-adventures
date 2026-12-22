/**
 * gitexec.ts -- the build tool's one way to start git
 * =====================================================
 *
 * ## Why one door
 *
 * A repository's own configuration file, `.git/config`, can name programs
 * for git to run while it only *reads*:
 *
 * ```
 * diff.external, diff.<driver>.command   an external diff program
 * diff.<driver>.textconv                 a filter run on each file's
 *                                        content (also by "diff -G")
 * core.fsmonitor                         a file-system monitor program
 * remote.<name>.uploadpack, core.sshCommand, credential helpers,
 * core.alternateRefsCommand              run by a fetch; a partial clone
 *                                        fetches a missing object on
 *                                        demand during a diff
 * ```
 *
 * An earlier build step with write access to the checkout could plant any
 * of these, and the build tool's next `git diff` would run it with the build
 * tool's authority (issues #21793 and #21847). This module closes those
 * doors for every git command the build tool runs, so no call site can
 * forget. The Go, Python and Ruby build tools use the same argument lists,
 * byte for byte.
 *
 * ## How
 *
 * Every command gets, before the subcommand:
 *
 * ```
 * --no-pager
 * --work-tree=.                     the command's directory is the work
 *                                   tree: core.worktree in the repository's
 *                                   config cannot move it to a parent, which
 *                                   would make every path a subdirectory
 *                                   path and empty every answer (callers
 *                                   always pass the repository root)
 * -c core.fsmonitor=false           no file-system monitor program
 * -c core.hooksPath=/dev/null       no hooks
 * -c diff.submodule=short           a submodule diff never starts a child
 *                                   "git diff" inside the submodule, which
 *                                   would not inherit --no-ext-diff and
 *                                   would read the submodule's own config
 * -c core.alternateRefsCommand=     blanked fetch-time programs: a second
 * -c credential.helper=             layer, should a fetch ever get through
 * -c core.askPass=
 * -c core.commitGraph=false         a planted .git/objects/info/commit-graph
 *                                   cannot swap the root tree (or the
 *                                   parents) git uses for a commit, which
 *                                   would make the diff between two commit
 *                                   ids list fewer files
 * -c advice.graftFileDeprecated=false
 *                                   GIT_GRAFT_FILE (below) makes git print
 *                                   a deprecation hint on every call
 * ```
 *
 * Command-line `-c` settings take precedence over every configuration file,
 * so the repository cannot turn them back on; they also reach the child
 * processes git starts (through `GIT_CONFIG_PARAMETERS`). A diff also gets,
 * right after `diff`:
 *
 * ```
 * --no-ext-diff --no-textconv     no external diff, no content filter
 * --submodule=short               no child diff inside a submodule
 * --ignore-submodules=none        .gitmodules "ignore = all" or
 *                                 diff.ignoreSubmodules cannot hide a
 *                                 changed submodule from the change list
 * --no-color --text               color.diff=always or a "-diff" / binary
 *                                 attribute cannot turn a patch into text
 *                                 the caller reads as "no changed lines"
 * --no-relative                   diff.relative cannot cut the change
 *                                 list down to the current subdirectory
 * --inter-hunk-context=0          diff.interHunkContext cannot fuse nearby
 *                                 hunks, which would turn the unchanged
 *                                 lines between them into context a hunk
 *                                 classifier reads as the hunk's toolchain
 * ```
 *
 * The environment is built from nothing (issue #22382), not inherited from
 * `process.env`. Inheriting it let any variable the hardening did not name
 * reach git, and git reads many:
 *
 * ```
 * GIT_DIR, GIT_WORK_TREE          answer about another repository or
 * GIT_INDEX_FILE                  another work tree, or read (and write)
 * GIT_OBJECT_DIRECTORY            another index or object store
 * GIT_CONFIG_PARAMETERS           configuration that outranks every file,
 * GIT_CONFIG_COUNT/KEY_n/VALUE_n  core.fsmonitor or diff.external included
 * GIT_EXTERNAL_DIFF, GIT_EXEC_PATH  a program git starts
 * GIT_CEILING_DIRECTORIES         how far up git looks for a repository
 * HOME, XDG_CONFIG_HOME           where the global configuration lives
 * ```
 *
 * A deny list would miss the next variable git learns to read, so git gets
 * exactly:
 *
 * ```
 * GIT_CONFIG_NOSYSTEM=1      skip the system configuration (/etc/gitconfig)
 * GIT_CONFIG_GLOBAL=/dev/null
 *                            skip the global one (~/.gitconfig); without
 *                            HOME git would not find it anyway, but this
 *                            says so outright, as the other ports do
 * GIT_PAGER=cat              never start a pager (--no-pager already says
 *                            so; a second layer, as in the other ports)
 * GIT_CEILING_DIRECTORIES=<parent of the repository root>
 *                            git never walks above the root looking for a
 *                            repository: a root that is not one fails, and
 *                            the caller builds more
 * GIT_NO_LAZY_FETCH=1        never fetch a missing object (git 2.44+)
 * GIT_ALLOW_PROTOCOL=        (empty) no transport at all, which also stops
 *                            older gits; repository config cannot widen it
 * GIT_TERMINAL_PROMPT=0      never wait for a password
 * GIT_OPTIONAL_LOCKS=0       do not write the index while reading
 * GIT_NO_REPLACE_OBJECTS=1   refs/replace cannot swap what a diff sees
 * GIT_GRAFT_FILE=/dev/null   .git/info/grafts cannot rewrite ancestry,
 *                            which would move the merge base forward and
 *                            hide committed changes from the change list
 * GIT_TEST_COMMIT_GRAPH=0    the commit-graph stays off over
 *                            core.commitGraph
 * SYSTEMROOT                 on Windows only, copied from the build tool's
 *                            own environment: Windows sockets and crypto
 *                            need it, and Go's os/exec adds it the same way
 *                            for the Go build tool's git
 * ```
 *
 * PATH is not passed either. Git finds its own helpers through its built-in
 * exec path, and the build tool starts git by the absolute path resolveGit
 * chose, so nothing needs a search path.
 *
 * These cover what repository configuration and info files can do. They are
 * not a defence against someone who can rewrite `.git` outright: refs,
 * packed-refs and loose objects (git does not re-hash an object it reads)
 * can make any diff say less. What stays true even then is that git starts
 * no program and fetches nothing.
 *
 * No fetch at all, not even over https. A fetch's destination is chosen by
 * the repository (`remote.<name>.url`, `url.<base>.insteadOf`), and its
 * `http.*` keys steer the https session: `http.cookieFile` with
 * `http.saveCookies` overwrites any file the build tool can write, and
 * `http.curloptResolve` with `http.sslVerify=false` sends the operator's own
 * credentials to another host. A partial clone must therefore already hold
 * the blobs a patch diff needs (CI's detect job fetches them first). When a
 * blob is missing the diff fails, and every caller falls back to building
 * more, never less.
 *
 * Neither the system nor the user's global configuration is read, so the
 * operator's `safe.directory` is not either: a checkout owned by another
 * user makes git refuse, and the caller builds more. This matches the Go
 * and Python build tools (#22197, #22381, #22382).
 *
 * Diffs go only through `diffCommits`, never `runGit`: a diff against the
 * working tree or the index runs `filter.<driver>.clean` for files whose
 * cached stat looks stale, and no `-c` setting can blank every driver name.
 * `diffCommits` resolves each side to a commit id first
 * (`git rev-parse --verify --end-of-options <rev>^{commit}`), takes the
 * merge base itself when asked, and passes git exactly two object ids, so no
 * spelling of a revision or option can turn it into a working-tree diff. Its
 * options come from a fixed list. Standard input is closed, so a
 * configuration include of `/dev/stdin` cannot read the build tool's input.
 *
 * ```
 * gitArgs("diff", "--name-only", "a", "b")
 * -> ["--no-pager", "--work-tree=.", "-c", "core.fsmonitor=false", ...,
 *     "diff", "--no-ext-diff", "--no-textconv", "--submodule=short",
 *     "--ignore-submodules=none", "--no-color", "--text", "--no-relative",
 *     "--inter-hunk-context=0", "--name-only", "a", "b"]
 * ```
 */

import { spawnSync } from "node:child_process";
import * as fs from "node:fs";
import * as path from "node:path";

// The empty hooks directory. Git for Windows maps this spelling to NUL, so
// one spelling serves every platform and matches the other build tools.
const NULL_DEVICE = "/dev/null";

export const GLOBAL_ARGS: readonly string[] = Object.freeze([
  "--no-pager",
  "--work-tree=.",
  "-c", "core.fsmonitor=false",
  "-c", `core.hooksPath=${NULL_DEVICE}`,
  "-c", "diff.submodule=short",
  "-c", "core.alternateRefsCommand=",
  "-c", "credential.helper=",
  "-c", "core.askPass=",
  "-c", "core.commitGraph=false",
  "-c", "advice.graftFileDeprecated=false",
]);

export const DIFF_ARGS: readonly string[] = Object.freeze([
  "--no-ext-diff",
  "--no-textconv",
  "--submodule=short",
  "--ignore-submodules=none",
  "--no-color",
  "--text",
  "--no-relative",
  "--inter-hunk-context=0",
]);

export const HARDENED_ENV: Readonly<Record<string, string>> = Object.freeze({
  GIT_CONFIG_NOSYSTEM: "1",
  GIT_CONFIG_GLOBAL: NULL_DEVICE,
  GIT_PAGER: "cat",
  GIT_NO_LAZY_FETCH: "1",
  GIT_ALLOW_PROTOCOL: "",
  GIT_TERMINAL_PROMPT: "0",
  GIT_OPTIONAL_LOCKS: "0",
  GIT_NO_REPLACE_OBJECTS: "1",
  GIT_GRAFT_FILE: NULL_DEVICE,
  GIT_TEST_COMMIT_GRAPH: "0",
});

// The only subcommands runGit runs: they read refs and objects, never the
// working tree or the index.
const OBJECT_ONLY_SUBCOMMANDS: ReadonlySet<string> = new Set(["rev-parse", "merge-base"]);

// The only options diffCommits passes on. Anything else could take a
// separate value (-G x, -O file, --output file) and change how git reads the
// arguments after it. JavaScript's `$` without the `m` flag matches only at
// the very end, so these are whole-string matches.
const DIFF_OPTIONS: ReadonlySet<string> = new Set([
  "--no-renames", "--name-only", "--name-status", "-z",
]);
const UNIFIED = /^--unified=[0-9]{1,4}$/;
const OBJECT_ID = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/;

// A very large change list must not fail for want of buffer (Node's default
// is 1 MiB).
const MAX_OUTPUT_BYTES = 64 * 1024 * 1024;

/** One git run. `stdout` is raw bytes: no newline translation, no locale. */
export type GitResult = {
  stdout: Buffer;
  stderr: string;
  ok: boolean;
  timedOut: boolean;
};

/**
 * The argument list for one hardened git command (everything after
 * "git").
 */
export function gitArgs(subcommand: string, ...args: string[]): string[] {
  const diff = subcommand === "diff" ? DIFF_ARGS : [];
  return [...GLOBAL_ARGS, subcommand, ...diff, ...args];
}

// Git splits GIT_CEILING_DIRECTORIES into a list at ":" (";" on Windows).
const CEILING = "GIT_CEILING_DIRECTORIES";
const CEILING_SEPARATORS = /[:;]/;

// The one variable copied from the build tool's own environment, on Windows
// only (see the module comment).
const WINDOWS_KEPT = "SYSTEMROOT";

/**
 * The environment git runs with in `repoRoot`, or undefined when there is
 * none git can safely run with. Built from nothing: HARDENED_ENV, the
 * ceiling above the resolved root, and on Windows SYSTEMROOT. Nothing else
 * in process.env reaches git, whatever it holds.
 *
 * ```
 * gitEnv("/work/repo")
 * -> { GIT_CONFIG_NOSYSTEM: "1", ..., GIT_CEILING_DIRECTORIES: "/work" }
 * ```
 *
 * The ceiling is the parent of the root itself, with every symlink resolved
 * (git compares the ceiling with the directories it walks through, which
 * it has resolved too). It is not the work tree resolveGit finds by walking
 * up for a `.git` entry: the point is that git must not walk up. Callers
 * always pass the repository root, and a root that is not a repository
 * then fails instead of borrowing an enclosing one.
 *
 * Undefined, and so no git, when the root
 *
 * ```
 * cannot be resolved        missing, or a dangling link: nothing to
 *                           measure a ceiling from
 * is a file-system root     / or C:\ has no parent to stop at
 * has a parent holding      /work/a:b reads as the two entries "/work/a"
 *   ":" or ";" after the    and "b"; git drops the relative "b", so the
 *   drive                   real parent silently stops being a ceiling
 * ```
 *
 * Both separators are refused on every platform, after the drive ("C:"),
 * as the Go and Python ports do. `windows` is a parameter so tests can check
 * the SYSTEMROOT rule on any platform.
 *
 * The hardening guards against a hostile *repository*, and keeps a
 * caller's git variables from steering git. It does not guard against code
 * in this process: PATH (read by resolveGit) and SYSTEMROOT are still read
 * from process.env at call time. So no other module may write process.env;
 * the launch ratchet in tests/gitexec.test.ts allows only exactly listed
 * uses of process outside gitexec.ts and executor.ts.
 */
export function gitEnv(
  repoRoot: string,
  windows: boolean = process.platform === "win32",
): Record<string, string> | undefined {
  const root = realPath(path.resolve(repoRoot));
  if (root === undefined) return undefined;
  const parent = path.dirname(root);
  if (parent === root) return undefined;
  // path.parse(...).root is the part before the first name: / on POSIX,
  // C:\ or \\server\share\ on Windows. Its colon is the drive's, not a
  // list separator.
  if (CEILING_SEPARATORS.test(parent.slice(path.parse(parent).root.length))) {
    return undefined;
  }
  const env: Record<string, string> = { ...HARDENED_ENV, [CEILING]: parent };
  if (windows) {
    const kept = process.env[WINDOWS_KEPT];
    if (kept) env[WINDOWS_KEPT] = kept;
  }
  return env;
}

/**
 * The real path of `file`, or undefined when it cannot be resolved. The
 * native realpath folds letter case on case-insensitive filesystems and
 * expands Windows 8.3 names (NODE_M~1), so one directory has one spelling.
 * resolveGit and gitEnv share it, so the root git is checked against and
 * the root its ceiling is measured from are the same directory.
 */
function realPath(file: string): string | undefined {
  try {
    return fs.realpathSync.native(file);
  } catch {
    return undefined;
  }
}

/**
 * The git program to start, as an absolute path, or undefined when no PATH
 * entry holds a git this module trusts.
 *
 * Starting "git" by name runs the first git on PATH, and the repository
 * being built can put one there: `npm run`, `npm exec` and `npx` put
 * `node_modules/.bin` first, a checkout can ship its own
 * `node_modules/.bin/git`, and a relative entry (`""`, `.`, `bin`) is read
 * against the working directory. So each entry is checked, and skipped when
 * it is
 *
 * ```
 * relative                not absolute, so the repository picks it
 * under node_modules      any segment, before or after symlinks
 * inside the repository   the work tree holding cwd, after symlinks
 * ```
 *
 * A git found in a kept entry is refused, too, when its own real path (a
 * symlink in /usr/local/bin pointing into the repository) lands under
 * node_modules or in the repository. The first git left is the answer.
 *
 * When the process is not root, a directory or git file it controls is
 * skipped as well: one it owns, or can write, or whose ancestor it owns or
 * can write (controlledBy). Code running in this process could have put a
 * git there, then cleared the write bits. That covers the node toolchain
 * directory (actions/setup-node's toolcache, nvm, volta, fnm), which comes
 * before /usr/bin and belongs to the build user; node's own directory is
 * skipped on every platform. Root can write everywhere, so that rule would
 * refuse every git; as root, and on Windows (no uid), a write-then-run
 * inside this process is left to the runtime layer (#21879). A repository is a
 * work tree with a `.git` entry at or above cwd (cwd itself when there is
 * none); a repository nested in another refuses both trees.
 *
 * The answer is the git's real path, not the PATH spelling, so a symlink
 * cannot be repointed between the check and the start.
 *
 * ```
 * resolveGit("/repo/code", "/repo/node_modules/.bin:.:/repo/bin:/usr/bin")
 * -> "/usr/bin/git"
 * ```
 */
export function resolveGit(
  cwd: string,
  searchPath: string,
  uid: number | undefined = process.getuid?.(),
): string | undefined {
  const windows = process.platform === "win32";
  const program = windows ? "git.exe" : "git";
  // One spelling per directory (realPath); comparisons also ignore case
  // where the filesystem usually does.
  const fold = (file: string): string =>
    windows || process.platform === "darwin" ? file.toLowerCase() : file;
  const repositories = repositoriesAbove(realPath(cwd) ?? path.resolve(cwd)).map(fold);
  const untrusted = (file: string): boolean => {
    const folded = fold(file);
    return folded.split(/[\\/]/).some((segment) => segment.toLowerCase() === "node_modules") ||
      repositories.some((top) => {
        const relative = path.relative(top, folded);
        return relative === "" ||
          (relative !== ".." && !relative.startsWith(`..${path.sep}`) && !path.isAbsolute(relative));
      });
  };
  // Anyone but root (Windows has no uid): a path this process controls is
  // one that code in this process could have put a git into. Control is
  // ownership, not today's permission bits, which an owner can clear with a
  // chmod after planting (security review round 10).
  const controlled = (file: string): boolean =>
    uid !== undefined && uid !== 0 && controlledBy(file, uid);
  // Node's own directory (setup-node's toolcache, nvm, volta, fnm) comes
  // before the system directories and belongs to the build user. On
  // Windows, where there is no uid, this is the one such directory skipped;
  // the rest of that case is left to the runtime layer (#21879).
  const nodeDir = realPath(path.dirname(process.execPath));
  const besideNode = (dir: string): boolean =>
    nodeDir !== undefined && fold(dir) === fold(nodeDir);
  for (const entry of searchPath.split(path.delimiter)) {
    // On Windows `\\bin` counts as absolute: the root of the current drive,
    // which the repository does not choose.
    if (entry === "" || !path.isAbsolute(entry)) continue;
    const dir = realPath(entry);
    if (dir === undefined || untrusted(entry) || untrusted(dir) || besideNode(dir) || controlled(dir)) {
      continue;
    }
    const target = realPath(path.join(dir, program));
    if (target === undefined || untrusted(target) || !executableFile(target, windows)) continue;
    if (besideNode(path.dirname(target)) || controlled(target)) continue;
    // The real path, so the file checked is the file started: a symlink
    // repointed between this check and the spawn changes nothing.
    return target;
  }
  return undefined;
}

/**
 * Every work tree holding `start`: each ancestor (itself included) with a
 * `.git` entry, or `start` alone when none has one. Nested repositories
 * (submodules, a checkout inside another) refuse every enclosing tree.
 */
function repositoriesAbove(start: string): string[] {
  const found: string[] = [];
  for (let dir = start; ; dir = path.dirname(dir)) {
    if (fs.existsSync(path.join(dir, ".git"))) found.push(dir);
    if (path.dirname(dir) === dir) break;
  }
  return found.length === 0 ? [start] : found;
}

/**
 * Whether user `uid` controls `file`: it, or a directory above it, is
 * owned by or writable to that user. A writable directory lets its child be
 * renamed away and replaced, except under the sticky bit (/tmp), where only
 * the child's owner may, and ownership is checked on the child already.
 * A path that cannot be read counts as controlled. `writable` is the
 * process's own write check (access(2)); tests replace it to check the
 * ownership rule apart from it.
 *
 * ```
 * /usr/bin/git                       root:root 755 all the way -> false
 * /opt/hostedtoolcache/node/x/bin    runner owns it            -> true
 * /tmp/x/git, /tmp/x owned by root   /tmp writable but sticky  -> false
 * ```
 */
export function controlledBy(
  file: string,
  uid: number,
  writable: (file: string) => boolean = writableBy,
): boolean {
  const STICKY = 0o1000;
  for (let at = file; ; at = path.dirname(at)) {
    try {
      const stat = fs.statSync(at);
      if (stat.uid === uid) return true;
      if (writable(at) && (at === file || (stat.mode & STICKY) === 0)) return true;
    } catch {
      return true;
    }
    if (path.dirname(at) === at) return false;
  }
}

function writableBy(file: string): boolean {
  try {
    fs.accessSync(file, fs.constants.W_OK);
    return true;
  } catch {
    return false;
  }
}

function executableFile(file: string, windows: boolean): boolean {
  try {
    if (!fs.statSync(file).isFile()) return false;
    if (!windows) fs.accessSync(file, fs.constants.X_OK);
    return true;
  } catch {
    return false;
  }
}

/**
 * Run rev-parse or merge-base, hardened. Any other subcommand throws (diffs
 * use diffCommits).
 */
export function runGit(
  cwd: string,
  subcommand: string,
  args: readonly string[],
  timeoutMs?: number,
): GitResult {
  if (!OBJECT_ONLY_SUBCOMMANDS.has(subcommand)) {
    throw new Error(`runGit: ${JSON.stringify(subcommand)} is not allowed; diffs use diffCommits`);
  }
  return capture(cwd, subcommand, args, timeoutMs);
}

export type DiffCommitsOptions = {
  /** Paths after the closing `--`. */
  paths?: readonly string[];
  /** true is "git diff base...head"; false is "git diff base head". */
  mergeBase?: boolean;
  timeoutMs?: number;
};

/**
 * Diff two commits, from `base` (or its merge base with `head`).
 *
 * Each side is resolved to a commit id first, so git sees
 * `diff <options> <id> <id> -- <paths>` and nothing else. When a side does
 * not resolve, the result is a failure and no diff runs. Options outside
 * the fixed list throw.
 *
 * A step that times out ends the call at once with `timedOut` set, so a git
 * that blocks (a FIFO include, say) costs one timeout, not one per step;
 * callers should not retry a timed-out result either.
 *
 * ```
 * diffCommits(root, "origin/main", "HEAD", ["--name-only", "-z"])
 * -> git ... diff ... --name-only -z <merge-base id> <HEAD id> --
 * ```
 */
export function diffCommits(
  cwd: string,
  base: string,
  head: string,
  options: readonly string[],
  { paths = [], mergeBase = true, timeoutMs }: DiffCommitsOptions = {},
): GitResult {
  for (const option of options) {
    if (!DIFF_OPTIONS.has(option) && !UNIFIED.test(option)) {
      throw new Error(`diffCommits: option ${JSON.stringify(option)} is not allowed`);
    }
  }
  const baseSide = resolveCommit(cwd, base, timeoutMs);
  if (typeof baseSide !== "string") {
    return baseSide;
  }
  const headId = resolveCommit(cwd, head, timeoutMs);
  if (typeof headId !== "string") {
    return headId;
  }
  let baseId = baseSide;
  if (mergeBase) {
    const found = runGit(cwd, "merge-base", [baseId, headId], timeoutMs);
    if (found.timedOut) {
      return found;
    }
    baseId = found.stdout.toString("latin1").trim();
    if (!found.ok || !OBJECT_ID.test(baseId)) {
      return failure("no merge base");
    }
  }
  return capture(cwd, "diff", [...options, baseId, headId, "--", ...paths], timeoutMs);
}

/**
 * The commit id a revision names, or a failed result (`timedOut` set when
 * git did not answer in time).
 *
 * The `^{commit}` suffix refuses anything but a commit and, appended to
 * every revision, already keeps one spelled like an option ("-G",
 * "--default=HEAD") from matching an option on git 2.43. `--end-of-options`
 * is a second layer for gits that parse differently.
 */
function resolveCommit(cwd: string, revision: string, timeoutMs?: number): string | GitResult {
  const result = runGit(
    cwd,
    "rev-parse",
    ["--verify", "--quiet", "--end-of-options", `${revision}^{commit}`],
    timeoutMs,
  );
  if (result.timedOut) {
    return result;
  }
  const oid = result.stdout.toString("latin1").trim();
  return result.ok && OBJECT_ID.test(oid) ? oid : failure("unresolved revision");
}

function failure(reason: string): GitResult {
  return { stdout: Buffer.alloc(0), stderr: reason, ok: false, timedOut: false };
}

/**
 * Start git with the hardening, standard input closed (`ignore` opens the
 * null device), both pipes read, and killed if `timeoutMs` passes. Git is
 * started by the absolute path resolveGit chose, directly with an argument
 * list; no shell sees any argument. With no trusted git the call fails, and
 * every caller then builds more, never less.
 */
function capture(
  cwd: string,
  subcommand: string,
  args: readonly string[],
  timeoutMs?: number,
): GitResult {
  const git = resolveGit(cwd, process.env.PATH ?? "");
  if (git === undefined) {
    return failure("no trusted git on PATH");
  }
  // One resolution of the directory serves both the ceiling and the
  // directory git starts in. Were git started in the spelling the caller
  // gave, the two could differ:
  //
  //   Windows junction   git keeps the junction spelling as its cwd, while
  //                      the ceiling is the real parent: not an ancestor of
  //                      where git walks up from, so it stops nothing
  //   a swapped symlink  a link in the path changed between the two reads
  //
  // Started in the resolved directory, git walks up from exactly the path
  // whose parent is the ceiling.
  const root = realPath(path.resolve(cwd));
  // Fail closed here too: spawnSync with `env: undefined` would hand git
  // the whole of process.env, the very thing gitEnv exists to prevent.
  const env = root === undefined ? undefined : gitEnv(root);
  if (root === undefined || env === undefined) {
    return failure("no git ceiling for this repository root");
  }
  const result = spawnSync(git, gitArgs(subcommand, ...args), {
    cwd: root,
    env,
    stdio: ["ignore", "pipe", "pipe"],
    timeout: timeoutMs,
    killSignal: "SIGKILL",
    maxBuffer: MAX_OUTPUT_BYTES,
    windowsHide: true,
    shell: false,
  });
  const code = (result.error as NodeJS.ErrnoException | undefined)?.code;
  return {
    stdout: result.stdout ?? Buffer.alloc(0),
    stderr: result.stderr?.toString("utf-8") ?? result.error?.message ?? "",
    ok: result.error === undefined && result.status === 0,
    timedOut: code === "ETIMEDOUT",
  };
}
