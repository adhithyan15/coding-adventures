/**
 * gitexec.test.ts -- the hardened door to git
 * =============================================
 *
 * Issue #21847: the build tool's git commands must not run programs, fetch,
 * read the working tree, or answer "nothing changed" because of the
 * repository's own .git/config. Each trap below is planted in a real
 * repository and points at a script that leaves a marker file. A plain git
 * command is the *negative control*: it must trip the trap (or show the
 * hiding effect), proving the trap is live. Then the build tool's own entry
 * points run, and must not.
 *
 * Sections:
 *
 *   1. Arguments and environment -- the exact hardening, an environment
 *      built from nothing (#22382), and the ceiling above the root.
 *   2. Ratchet -- no source file but gitexec.ts and executor.ts starts a
 *      program.
 *   3. Planted programs -- diff.external, textconv, fsmonitor, clean filters.
 *   4. No fetch -- a planted upload-pack, and an https remote pointed at a
 *      local listener with a cookie file aimed at a victim.
 *   5. Submodules -- diff.submodule=diff would start an unhardened child.
 *   6. Fail closed -- an unreadable or hidden ci.yml patch means a full
 *      rebuild, and the CLI honours it.
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { execFile, execFileSync, spawn, spawnSync, type SpawnSyncReturns } from "node:child_process";
import * as fs from "node:fs";
import * as net from "node:net";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { promisify } from "node:util";

import {
  DIFF_ARGS,
  GLOBAL_ARGS,
  HARDENED_ENV,
  diffCommits,
  gitArgs,
  controlledBy,
  gitEnv,
  resolveGit,
  runGit,
  sharesDirWith,
  walksOutside,
} from "../src/gitexec.js";
import { getChangedFiles } from "../src/gitdiff.js";
import {
  CI_WORKFLOW_PATH as CI,
  analyzeCIWorkflowChanges,
  analyzeCIWorkflowPatch,
  getFileDiff,
  isReadablePatch,
  unreadableCIWorkflowChange,
} from "../src/ci-workflow.js";

const packageRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
// Git's reasons for refusing a lazy fetch: the first from GIT_NO_LAZY_FETCH
// (gits 2.44 to 2.55 print it), the second from the empty GIT_ALLOW_PROTOCOL.
// Newer gits refuse under GIT_NO_LAZY_FETCH without a word and report only
// the missing object, so a test proving *why* git failed also accepts stderr
// naming the object it dropped (failedOnMissing).
const FETCH_REFUSED = ["lazy fetching disabled", "not allowed"];

/** Whether git failed on the dropped object: a stated refusal, or its id. */
function failedOnMissing(stderr: string, dropped: string): boolean {
  return FETCH_REFUSED.some((reason) => stderr.includes(reason)) || stderr.includes(dropped);
}
const PROXY_VARIABLES = ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"];
const posixOnly = process.platform === "win32" ? it.skip : it;

const GLOBAL = [
  "--no-pager", "--work-tree=.",
  "-c", "core.fsmonitor=false", "-c", "core.hooksPath=/dev/null",
  "-c", "diff.submodule=short", "-c", "core.alternateRefsCommand=",
  "-c", "credential.helper=", "-c", "core.askPass=",
  "-c", "core.commitGraph=false", "-c", "advice.graftFileDeprecated=false",
];

// -- 1. Arguments and environment ------------------------------------------

describe("arguments and environment", () => {
  it("gives a diff the diff hardening", () => {
    expect(gitArgs("diff", "--name-only", "a", "b", "--")).toEqual([
      ...GLOBAL, "diff", "--no-ext-diff", "--no-textconv", "--submodule=short",
      "--ignore-submodules=none", "--no-color", "--text", "--no-relative",
      "--inter-hunk-context=0", "--name-only", "a", "b", "--",
    ]);
  });

  it("gives other subcommands the global hardening only", () => {
    expect(gitArgs("rev-parse", "HEAD")).toEqual([...GLOBAL, "rev-parse", "HEAD"]);
  });

  it("freezes the lists", () => {
    expect(Object.isFrozen(GLOBAL_ARGS)).toBe(true);
    expect(Object.isFrozen(DIFF_ARGS)).toBe(true);
    expect(Object.isFrozen(HARDENED_ENV)).toBe(true);
  });

  it("sets the hardened environment", () => {
    // The same keys and values as the Python port's HARDENED_ENV.
    expect(HARDENED_ENV).toEqual({
      GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: "/dev/null", GIT_PAGER: "cat", LC_ALL: "C",
      GIT_NO_LAZY_FETCH: "1", GIT_ALLOW_PROTOCOL: "", GIT_TERMINAL_PROMPT: "0",
      GIT_OPTIONAL_LOCKS: "0", GIT_NO_REPLACE_OBJECTS: "1",
      GIT_GRAFT_FILE: "/dev/null", GIT_TEST_COMMIT_GRAPH: "0",
    });
  });

  it("wins over inherited values", () => {
    const saved = { allow: process.env.GIT_ALLOW_PROTOCOL, lazy: process.env.GIT_NO_LAZY_FETCH };
    process.env.GIT_ALLOW_PROTOCOL = "file:https:ext";
    process.env.GIT_NO_LAZY_FETCH = "0";
    try {
      // Read the values back through a child that prints its own environment.
      const out = execFileSync(process.execPath, [
        "-e", "process.stdout.write(JSON.stringify([process.env.GIT_ALLOW_PROTOCOL, process.env.GIT_NO_LAZY_FETCH]))",
      ], { env: builtEnv(tempDir()), encoding: "utf-8" });
      expect(JSON.parse(out)).toEqual(["", "1"]);
    } finally {
      restore("GIT_ALLOW_PROTOCOL", saved.allow);
      restore("GIT_NO_LAZY_FETCH", saved.lazy);
    }
  });

  posixOnly("closes git's standard input", async () => {
    // A config include of /dev/stdin would read the build tool's input; git
    // must get the null device. A child process stands in for the build
    // tool, with a stdin this test holds open until the child exits. In the
    // child, a git that inherits that stdin cannot answer (the negative
    // control): on a pipe it blocks on the include until killed, and on
    // Node's socket pair it cannot open /dev/stdin and rejects the config.
    // The build tool's runGit must answer normally.
    const dir = tempDir();
    plainSync(dir, "init", "-q");
    plainSync(dir, "config", "include.path", "/dev/stdin");
    const script = path.join(path.dirname(dir), `${path.basename(dir)}-stdin-probe.mts`);
    fs.writeFileSync(script, [
      'import { spawnSync } from "node:child_process";',
      `import { runGit } from ${JSON.stringify(pathToFileURL(path.join(packageRoot, "src", "gitexec.ts")).href)};`,
      `const dir = ${JSON.stringify(dir)};`,
      'const control = spawnSync("git", ["rev-parse", "--git-dir"], {',
      '  cwd: dir, stdio: ["inherit", "pipe", "pipe"], timeout: 1500, killSignal: "SIGKILL" });',
      // 20 s, not 5: on the macOS runner the hardened git is /usr/bin/git
      // (the xcrun shim; a user-owned Homebrew git is refused) and a loaded
      // runner took longer than 5 s. A git that really read the held-open
      // stdin blocks until killed, so the longer limit hides nothing.
      'const hardened = runGit(dir, "rev-parse", ["--git-dir"], 20000);',
      'process.stdout.write(JSON.stringify({ control: control.error?.code ?? control.status, timedOut: hardened.timedOut, ok: hardened.ok, stderr: hardened.stderr }));',
      "process.exit(0);",
    ].join("\n"));
    const child = spawn(process.execPath, [tsxCli(), script], {
      // NODE_V8_COVERAGE "": keep the tsx child out of the coverage report.
      env: { ...process.env, GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: "/dev/null", NODE_V8_COVERAGE: "" },
      stdio: ["pipe", "pipe", "pipe"],
    });
    let out = "";
    let err = "";
    child.stdout.on("data", (chunk) => { out += chunk; });
    child.stderr.on("data", (chunk) => { err += chunk; });
    const code = await new Promise((resolve) => child.on("close", resolve));
    child.stdin.end();
    expect(err).toBe("");
    expect(code).toBe(0);
    const result = JSON.parse(out);
    expect(result.control, "negative control: a git that inherits stdin answered").not.toBe(0);
    expect(result, `the build tool's git answered: ${result.stderr}`).toMatchObject({ timedOut: false, ok: true });
  }, 60_000);

  it("refuses every subcommand but rev-parse and merge-base", () => {
    for (const subcommand of ["diff", "status", "ls-files", "add", "checkout", "fetch", "log"]) {
      expect(() => runGit(".", subcommand, [])).toThrow(/not allowed/);
    }
  });

  it("refuses diff options outside the fixed list", () => {
    for (const option of ["-G", "-O", "-S", "-l", "--output", "--output=x", "--cached",
      "--no-index", "x", "--unified=3\n", "--unified=12345", "--ext-diff"]) {
      expect(() => diffCommits(".", "base", "HEAD", [option])).toThrow(/not allowed/);
    }
  });
});

// Issue #22382: git's environment is built from nothing. Each redirect test
// sets what a hostile caller (or a step before the build tool) could put in
// process.env, first shows that plain git, run with that environment, gives
// a different answer (the negative control: without it a pass proves
// nothing), then shows the build tool's own runGit or diffCommits does not.
//
//   variable                 plain git answers about   the build tool
//   GIT_DIR                  the other repository      its own HEAD
//   GIT_INDEX_FILE           the other index file      .git/index
//   GIT_WORK_TREE            the other work tree       its own root
//   GIT_CONFIG_PARAMETERS    core.abbrev=20            git's own default
//   GIT_CONFIG_COUNT/KEY/VALUE  diff.noprefix=true     a/ and b/ prefixes
describe("an environment built from nothing", () => {
  /** Two unrelated repositories, `a/repo` and `b/repo`, with different HEADs. */
  function twoRepositories(): [Hostile, Hostile] {
    const a = new Hostile();
    const b = new Hostile();
    b.write("code/packages/typescript/demo/ci.txt", "three\n");
    b.git("commit", "-qam", "b only");
    return [a, b];
  }

  /** Plain git in `cwd` with this process's environment, as a caller would run it. */
  function plainOut(cwd: string, args: string[]): string {
    const result = spawnSync("git", args, {
      cwd, env: { ...process.env, GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: "/dev/null" },
      encoding: "utf-8", timeout: 30_000,
    });
    return (result.stdout ?? "").trim();
  }

  /** The build tool's rev-parse, which must succeed. */
  function hardenedOut(cwd: string, args: string[]): string {
    const result = runGit(cwd, "rev-parse", args);
    expect(result.ok, result.stderr).toBe(true);
    return result.stdout.toString("utf-8").trim();
  }

  it("a caller's GIT_DIR cannot redirect a pass", () => {
    const [a, b] = twoRepositories();
    const [headA, headB] = [a.git("rev-parse", "HEAD"), b.git("rev-parse", "HEAD")];
    expect(headA).not.toBe(headB);
    withEnv({ GIT_DIR: path.join(b.dir, ".git") }, () => {
      expect(plainOut(a.dir, ["rev-parse", "HEAD"]), "negative control: GIT_DIR did not redirect").toBe(headB);
      expect(hardenedOut(a.dir, ["HEAD"])).toBe(headA);
    });
  });

  it("a caller's GIT_INDEX_FILE cannot redirect a pass", () => {
    const [a] = twoRepositories();
    const elsewhere = path.join(a.root, "elsewhere-index");
    withEnv({ GIT_INDEX_FILE: elsewhere }, () => {
      // Plain git reads (and a writing command would write) the other index.
      expect(plainOut(a.dir, ["rev-parse", "--git-path", "index"]), "negative control").toBe(elsewhere);
      expect(hardenedOut(a.dir, ["--git-path", "index"])).toBe(".git/index");
    });
  });

  it("a caller's GIT_WORK_TREE cannot redirect a pass", () => {
    // --work-tree=. already outranks GIT_WORK_TREE; the built environment is
    // a second layer, so this test passes on either one alone.
    const [a, b] = twoRepositories();
    const real = (dir: string) => fs.realpathSync.native(dir);
    withEnv({ GIT_WORK_TREE: b.dir }, () => {
      expect(real(plainOut(a.dir, ["rev-parse", "--show-toplevel"])), "negative control").toBe(real(b.dir));
      expect(real(hardenedOut(a.dir, ["--show-toplevel"]))).toBe(real(a.dir));
    });
  });

  it("a caller's GIT_CONFIG_PARAMETERS cannot reconfigure a pass", () => {
    // The variable git itself uses to hand -c settings to its children: they
    // outrank every configuration file, so any key (core.fsmonitor,
    // diff.external) could be set this way. core.abbrev shows it in an
    // answer rev-parse gives.
    const [a] = twoRepositories();
    const head = a.git("rev-parse", "HEAD");
    withEnv({ GIT_CONFIG_PARAMETERS: "'core.abbrev'='20'" }, () => {
      expect(plainOut(a.dir, ["rev-parse", "--short", "HEAD"]), "negative control").toBe(head.slice(0, 20));
      const short = hardenedOut(a.dir, ["--short", "HEAD"]);
      expect(short.length).toBeLessThan(20);
      expect(head.startsWith(short)).toBe(true);
    });
  });

  it("a caller's GIT_CONFIG_COUNT cannot reconfigure a diff", () => {
    // The numbered form of the same thing. diff.noprefix drops the a/ and b/
    // a patch reader looks for.
    const [a] = twoRepositories();
    const file = "code/packages/typescript/demo/ci.txt";
    withEnv({ GIT_CONFIG_COUNT: "1", GIT_CONFIG_KEY_0: "diff.noprefix", GIT_CONFIG_VALUE_0: "true" }, () => {
      const control = plainOut(a.dir, ["diff", "base", "HEAD", "--", file]);
      expect(control, "negative control: diff.noprefix did not apply").toContain(`--- ${file}`);
      const result = diffCommits(a.dir, "base", "HEAD", ["--unified=0"], { paths: [file], mergeBase: false });
      expect(result.ok, result.stderr).toBe(true);
      expect(result.stdout.toString("utf-8")).toContain(`--- a/${file}`);
    });
  });

  it("passes nothing else from process.env", () => {
    // A sentinel and every variable the issue names: none may reach git.
    const dir = tempDir();
    const hostile = {
      GITEXEC_TEST_SENTINEL: "leaked", GIT_DIR: dir, GIT_WORK_TREE: dir,
      GIT_INDEX_FILE: path.join(dir, "index"), GIT_OBJECT_DIRECTORY: dir,
      GIT_CONFIG_PARAMETERS: "'core.fsmonitor'='/tmp/x'", GIT_CONFIG_COUNT: "1",
      GIT_CONFIG_KEY_0: "diff.external", GIT_CONFIG_VALUE_0: "/tmp/x",
      GIT_EXTERNAL_DIFF: "/tmp/x", GIT_EXEC_PATH: dir, GIT_CEILING_DIRECTORIES: "",
      HOME: dir, XDG_CONFIG_HOME: dir, GIT_ALLOW_PROTOCOL: "file:https:ext",
      GIT_NO_LAZY_FETCH: "0",
    };
    withEnv(hostile, () => {
      const repo = path.join(dir, "repo");
      fs.mkdirSync(repo);
      expect(gitEnv(repo, false)).toEqual({
        ...HARDENED_ENV,
        GIT_CEILING_DIRECTORIES: fs.realpathSync.native(dir),
      });
      expect(Object.keys(gitEnv(repo, false) ?? {}).sort()).toEqual([
        "GIT_ALLOW_PROTOCOL", "GIT_CEILING_DIRECTORIES", "GIT_CONFIG_GLOBAL",
        "GIT_CONFIG_NOSYSTEM", "GIT_GRAFT_FILE", "GIT_NO_LAZY_FETCH",
        "GIT_NO_REPLACE_OBJECTS", "GIT_OPTIONAL_LOCKS", "GIT_PAGER",
        "GIT_TERMINAL_PROMPT", "GIT_TEST_COMMIT_GRAPH", "LC_ALL",
      ]);
      // And as a child process sees it (on this platform's rules, so a
      // Windows child keeps the SYSTEMROOT it needs to start).
      const out = execFileSync(process.execPath, [
        "-e", `process.stdout.write(JSON.stringify(${JSON.stringify(Object.keys(hostile))}.map((k) => process.env[k] ?? null)))`,
      ], { env: gitEnv(repo), encoding: "utf-8" });
      const seen = Object.fromEntries(Object.keys(hostile).map((key, i) => [key, JSON.parse(out)[i]]));
      expect(seen).toEqual({
        ...Object.fromEntries(Object.keys(hostile).map((key) => [key, null])),
        GIT_ALLOW_PROTOCOL: "", GIT_NO_LAZY_FETCH: "1",
        // Only a ceiling of its own: the caller's empty one is gone.
        GIT_CEILING_DIRECTORIES: fs.realpathSync.native(dir),
      });
    });
  });

  it("keeps SYSTEMROOT on Windows only", () => {
    // Windows sockets and crypto need it; nowhere else does git. The
    // platform is a parameter, so both rules run on every runner.
    const repo = path.join(tempDir(), "repo");
    fs.mkdirSync(repo);
    withEnv({ SYSTEMROOT: "C:\\Windows-sentinel" }, () => {
      expect(gitEnv(repo, true)?.SYSTEMROOT).toBe("C:\\Windows-sentinel");
      expect(gitEnv(repo, false)).not.toHaveProperty("SYSTEMROOT");
      expect(gitEnv(repo)?.SYSTEMROOT).toBe(
        process.platform === "win32" ? "C:\\Windows-sentinel" : undefined,
      );
    });
    // Unset or empty, there is nothing to copy: the key is there, empty.
    for (const value of [undefined, ""]) {
      withEnv({ SYSTEMROOT: value }, () => {
        expect(gitEnv(repo, true)?.SYSTEMROOT).toBe("");
      });
    }
  });

  it("names every variable libuv would copy into a Windows child", () => {
    // libuv fills in each of these from the parent when the environment it
    // is given lacks it. Naming them all is what stops that.
    const copied = [
      "PATH", "HOMEDRIVE", "HOMEPATH", "LOGONSERVER", "SYSTEMDRIVE", "SYSTEMROOT",
      "TEMP", "USERDOMAIN", "USERNAME", "USERPROFILE", "WINDIR",
    ];
    const repo = path.join(tempDir(), "repo");
    fs.mkdirSync(repo);
    withEnv(Object.fromEntries(copied.map((name) => [name, `parent-${name}`])), () => {
      const env = gitEnv(repo, true) ?? {};
      for (const name of copied) {
        expect(Object.hasOwn(env, name), name).toBe(true);
        expect(env[name], name).toBe(name === "SYSTEMROOT" ? "parent-SYSTEMROOT" : "");
      }
      // Elsewhere libuv copies nothing, and none of them is named.
      for (const name of copied) expect(gitEnv(repo, false)).not.toHaveProperty(name);
    });
  });

  it("sets the ceiling to the parent of the resolved root", () => {
    const top = fs.realpathSync.native(tempDir());
    const repo = path.join(top, "real", "repo");
    fs.mkdirSync(repo, { recursive: true });
    expect(gitEnv(repo)?.GIT_CEILING_DIRECTORIES).toBe(path.join(top, "real"));
    // Through a symlink, the ceiling is above the real directory, not the
    // link: git compares it with the directories it really walks.
    const link = path.join(top, "link");
    try {
      fs.symlinkSync(repo, link, "dir");
    } catch {
      return; // no symlinks here (Windows without the privilege)
    }
    expect(gitEnv(link)?.GIT_CEILING_DIRECTORIES).toBe(path.join(top, "real"));
    expect(gitEnv(path.join(link, "."))?.GIT_CEILING_DIRECTORIES).toBe(path.join(top, "real"));
  });

  it("a directory that is not a repository does not borrow an enclosing one", () => {
    const h = new Hostile();
    const inner = path.join(h.dir, "code");
    expect(plainOut(inner, ["rev-parse", "--git-dir"]), "negative control: plain git did not walk up").not.toBe("");
    const result = runGit(inner, "rev-parse", ["--git-dir"]);
    expect(result.ok).toBe(false);
    expect(result.stdout.toString("utf-8")).toBe("");
  });

  it("has no environment, and so no git, without a ceiling", () => {
    // Missing: nothing to resolve. A file-system root: nothing above it.
    expect(gitEnv(path.join(tempDir(), "missing"))).toBeUndefined();
    expect(gitEnv(path.parse(process.cwd()).root)).toBeUndefined();
    // Git splits the ceiling at ":" and ";", so a parent spelled with either
    // would stop being one.
    for (const name of ["a:b", "a;b"]) {
      const root = path.join(tempDir(), name, "repo");
      try {
        fs.mkdirSync(root, { recursive: true });
      } catch {
        continue; // not a legal file name here (":" on Windows)
      }
      expect(gitEnv(root), name).toBeUndefined();
      // Only the parent counts: the same name as the root itself is fine.
      expect(gitEnv(path.dirname(root)), `${name} as the root`).toBeDefined();
    }
    const plain = path.join(tempDir(), "plain", "repo");
    fs.mkdirSync(plain, { recursive: true });
    expect(gitEnv(plain)).toBeDefined();
  });

  it("fails closed before starting git", () => {
    // A root under "a;b" (legal on every platform) that is not a
    // repository. Plain git walks up and answers from the enclosing one; the
    // build tool must refuse before spawning, never fall back to an
    // inherited environment (spawnSync's env: undefined).
    const h = new Hostile();
    const inner = path.join(h.dir, "a;b", "repo");
    fs.mkdirSync(inner, { recursive: true });
    expect(plainOut(inner, ["rev-parse", "--show-toplevel"]), "negative control").not.toBe("");
    const refused = { ok: false, timedOut: false, stderr: "no git ceiling for this repository root" };
    expect(runGit(inner, "rev-parse", ["--show-toplevel"])).toMatchObject(refused);
    // diffCommits reports its first step's refusal as an unresolved side.
    expect(diffCommits(inner, "base", "HEAD", ["--name-only"]))
      .toMatchObject({ ok: false, timedOut: false, stderr: "unresolved revision" });
    // A root that cannot be resolved is refused the same way.
    expect(runGit(path.join(h.root, "missing"), "rev-parse", ["HEAD"])).toMatchObject(refused);
  });
});

describe("which git", () => {
  // The git this machine trusts, found the same way from the runner's PATH.
  const systemGit = () => {
    const found = resolveGit(packageRoot, process.env.PATH ?? "");
    expect(found, "a git outside the repository on PATH").toBeDefined();
    return found as string;
  };

  /**
   * A repository whose PATH entries each hold a git that leaves a marker:
   * node_modules/.bin inside and outside it, a bin/ inside it, a relative
   * entry, and a symlink into the repository from a directory outside it.
   * Every one of them comes before the system git.
   */
  function hostilePath(h: Hostile): string {
    const trapGit = (dir: string) => {
      fs.mkdirSync(dir, { recursive: true });
      fs.writeFileSync(path.join(dir, "git"), `#!/bin/sh\ntouch '${h.marker}'\nexit 0\n`, { mode: 0o755 });
      return dir;
    };
    const inside = trapGit(path.join(h.dir, "node_modules", ".bin"));
    const outside = trapGit(path.join(h.root, "elsewhere", "node_modules", ".bin"));
    const bin = trapGit(path.join(h.dir, "bin"));
    const linked = path.join(h.root, "linked");
    fs.mkdirSync(linked);
    fs.symlinkSync(path.join(bin, "git"), path.join(linked, "git"));
    const aliased = path.join(h.root, "alias");
    fs.symlinkSync(h.dir, aliased);
    return [inside, outside, ".", "bin", "", linked, path.join(aliased, "bin"),
      path.dirname(systemGit())].join(path.delimiter);
  }

  posixOnly("skips every git the repository could have placed", () => {
    const h = new Hostile();
    const searchPath = hostilePath(h);
    const control = spawnSync("git", ["--version"], {
      cwd: h.dir, env: { ...h.env, PATH: searchPath }, stdio: "ignore",
    });
    expect(control.status).toBe(0);
    expect(h.tripped(), "negative control: a plain git by name ran the planted one").toBe(true);
    expect(resolveGit(h.dir, searchPath)).toBe(systemGit());
    expect(resolveGit(path.join(h.dir, "code"), searchPath)).toBe(systemGit());
    const saved = process.env.PATH;
    process.env.PATH = searchPath;
    try {
      const result = runGit(h.dir, "rev-parse", ["--verify", "HEAD^{commit}"]);
      expect(result.ok, result.stderr).toBe(true);
      expect(diffCommits(h.dir, "base", "HEAD", ["--name-only"]).ok).toBe(true);
    } finally {
      restore("PATH", saved);
    }
    expect(h.tripped(), "the build tool started a planted git").toBe(false);
  });

  posixOnly("refuses a git elsewhere in the checkout around the root", () => {
    // A submodule (its ".git" is a file), and a --root subdirectory with no
    // ".git" of its own: the outer checkout's git is refused for both.
    const root = fs.realpathSync.native(tempDir());
    const outer = path.join(root, "outer");
    const sub = path.join(outer, "sub");
    const subdirectory = path.join(outer, "code");
    for (const dir of [path.join(outer, ".git"), sub, subdirectory]) {
      fs.mkdirSync(dir, { recursive: true });
    }
    fs.writeFileSync(path.join(sub, ".git"), "gitdir: ../.git/modules/sub\n");
    const tools = path.join(outer, "tools");
    const opt = path.join(root, "opt");
    for (const dir of [tools, opt]) {
      fs.mkdirSync(dir);
      fs.writeFileSync(path.join(dir, "git"), "#!/bin/sh\nexit 0\n", { mode: 0o755 });
    }
    for (const repo of [sub, subdirectory]) {
      expect(resolveGit(repo, tools, 0), repo).toBeUndefined();
      expect(resolveGit(repo, opt, 0), "control").toBe(path.join(opt, "git"));
    }
  });

  posixOnly("never searches a relative entry, even one the walk would pass", () => {
    // The walk reads a relative path against names it cannot place, so most
    // relative entries are refused by it too. ".." is not: with a git in the
    // working directory and one in its parent, the walk checks the first and
    // the lookup would answer the second. Only the absolute-entry filter
    // stands there.
    const root = fs.realpathSync.native(tempDir());
    const cwd = path.join(root, "a", "b");
    const repo = path.join(root, "repo");
    fs.mkdirSync(cwd, { recursive: true });
    fs.mkdirSync(repo);
    for (const dir of [path.dirname(cwd), cwd]) {
      fs.writeFileSync(path.join(dir, "git"), "#!/bin/sh\nexit 0\n", { mode: 0o755 });
    }
    const saved = process.cwd();
    process.chdir(cwd);
    try {
      expect(fs.existsSync(path.join("..", "git")), "control: the entry reaches a git").toBe(true);
      // uid 0 switches off the ownership rule: these files are the test's own.
      expect(resolveGit(repo, "..", 0)).toBeUndefined();
      expect(resolveGit(repo, path.dirname(cwd), 0), "control: spelled absolutely")
        .toBe(path.join(path.dirname(cwd), "git"));
    } finally {
      process.chdir(saved);
    }
  });

  posixOnly("fails, never guesses, when no git is trusted", () => {
    const h = new Hostile();
    const only = path.join(h.dir, "node_modules", ".bin");
    fs.mkdirSync(only, { recursive: true });
    fs.writeFileSync(path.join(only, "git"), `#!/bin/sh\ntouch '${h.marker}'\n`, { mode: 0o755 });
    expect(resolveGit(h.dir, only)).toBeUndefined();
    expect(resolveGit(h.dir, "")).toBeUndefined();
    const saved = process.env.PATH;
    process.env.PATH = only;
    try {
      const result = runGit(h.dir, "rev-parse", ["HEAD"]);
      expect(result).toMatchObject({ ok: false, timedOut: false, stderr: "no trusted git on PATH" });
    } finally {
      restore("PATH", saved);
    }
    expect(h.tripped()).toBe(false);
  });

  posixOnly("skips a directory or file that is not an executable git", () => {
    const root = tempDir();
    const dirGit = path.join(root, "a");
    fs.mkdirSync(path.join(dirGit, "git"), { recursive: true });
    const plainFile = path.join(root, "b");
    fs.mkdirSync(plainFile);
    fs.writeFileSync(path.join(plainFile, "git"), "", { mode: 0o644 });
    const missing = path.join(root, "missing");
    expect(resolveGit(root, [dirGit, plainFile, missing, path.dirname(systemGit())].join(":")))
      .toBe(systemGit());
  });

  posixOnly("as anyone but root, skips a git the process could have written", () => {
    // actions/setup-node's toolcache, nvm and volta put node's directory
    // before /usr/bin, writable by the build user (security review round 9).
    const root = tempDir();
    const toolcache = path.join(root, "toolcache");
    fs.mkdirSync(toolcache);
    fs.writeFileSync(path.join(toolcache, "git"), "#!/bin/sh\nexit 0\n", { mode: 0o755 });
    const planted = fs.realpathSync(path.join(toolcache, "git"));
    const searchPath = [toolcache, path.dirname(systemGit())].join(path.delimiter);
    // Negative control: as root the rule is off, and the planted git wins.
    // cwd is a repository beside the toolcache, not around it.
    const repo = path.join(root, "repo");
    fs.mkdirSync(repo);
    expect(resolveGit(repo, searchPath, 0)).toBe(planted);
    const uid = process.getuid?.() ?? 0;
    const found = resolveGit(repo, searchPath, uid === 0 ? 1000 : uid);
    expect(found).not.toBe(planted);
    // A non-root runner cannot write /usr/bin, so it lands on the system
    // git; root can write everything, so asking as a user finds none.
    if (uid !== 0) expect(found).toBe(systemGit());
    else expect(found).toBeUndefined();
  });

  // chown needs root, and the rule is about a user other than the runner.
  (process.platform !== "win32" && process.getuid?.() === 0 ? it : it.skip)(
    "counts what a user owns as theirs, whatever its write bits", () => {
      // Security review round 10: an owner plants a git, then clears the
      // write bits; access(2) then says "not writable", ownership does not.
      const user = 4242;
      const root = fs.realpathSync.native(tempDir());
      const toolcache = path.join(root, "toolcache");
      fs.mkdirSync(toolcache);
      const git = path.join(toolcache, "git");
      fs.writeFileSync(git, "#!/bin/sh\n", { mode: 0o555 });
      fs.chownSync(toolcache, user, user);
      fs.chownSync(git, user, user);
      fs.chmodSync(toolcache, 0o555);
      const notWritable = () => false;
      expect(controlledBy(git, user, notWritable)).toBe(true);
      expect(controlledBy(toolcache, user, notWritable)).toBe(true);
      // Negative control: another user owns nothing on the way up.
      expect(controlledBy(git, user + 1, notWritable)).toBe(false);
      // A writable ancestor lets the directory be renamed and replaced...
      const open = path.join(root, "open");
      const inner = path.join(open, "bin");
      fs.mkdirSync(inner, { recursive: true });
      fs.chmodSync(open, 0o777);
      expect(controlledBy(inner, user, (at) => at === open)).toBe(true);
      // ...unless it is sticky (like /tmp) and the child is not theirs.
      fs.chmodSync(open, 0o1777);
      expect(controlledBy(inner, user, (at) => at === open)).toBe(false);
      // The path itself writable is control, sticky or not.
      expect(controlledBy(open, user, (at) => at === open)).toBe(true);
      // A path that cannot be read is not trusted.
      expect(controlledBy(path.join(root, "missing"), user, notWritable)).toBe(true);
      fs.chmodSync(toolcache, 0o755);
    });

  posixOnly("answers the real path, not the symlink on PATH", () => {
    const root = tempDir();
    const linked = path.join(root, "linked");
    fs.mkdirSync(linked);
    fs.symlinkSync(systemGit(), path.join(linked, "git"));
    const repo = path.join(root, "repo");
    fs.mkdirSync(repo);
    expect(resolveGit(repo, linked, 0)).toBe(systemGit());
  });

  /**
   * A repository (with `.git`) and an executable file called git outside it,
   * under real paths, so each case below is refused by the check it names
   * and not by a path that fails to resolve. uid 0 turns off the unrelated
   * "a path this user controls" rule, which would refuse all of /tmp.
   */
  function layout(): { root: string; repo: string; outside: string; git: string } {
    const root = fs.realpathSync.native(tempDir());
    const repo = path.join(root, "repo");
    fs.mkdirSync(path.join(repo, ".git"), { recursive: true });
    const outside = path.join(root, "opt");
    return { root, repo, outside, git: fakeGit(outside) };
  }

  function fakeGit(dir: string): string {
    fs.mkdirSync(dir, { recursive: true });
    const git = path.join(dir, "git");
    fs.writeFileSync(git, "#!/bin/sh\nexit 0\n", { mode: 0o755 });
    return git;
  }

  posixOnly("refuses a git in the repository, or a symlink into it", () => {
    const { root, repo, outside, git } = layout();
    const planted = fakeGit(path.join(repo, "tools"));
    const linked = path.join(root, "linked");
    fs.mkdirSync(linked);
    fs.symlinkSync(planted, path.join(linked, "git"));
    expect(resolveGit(repo, path.join(repo, "tools"), 0)).toBeUndefined();
    expect(resolveGit(repo, linked, 0)).toBeUndefined();
    expect(resolveGit(repo, outside, 0), "control").toBe(git);
  });

  posixOnly("refuses a chain that passes through the repository and ends outside it", () => {
    // bin/git -> repo/tools/git -> opt/git: where it ends is fine, but the
    // repository chose it.
    const { root, repo, outside, git } = layout();
    fs.mkdirSync(path.join(repo, "tools"));
    fs.symlinkSync(git, path.join(repo, "tools", "git"));
    const bin = path.join(root, "bin");
    fs.mkdirSync(bin);
    fs.symlinkSync(path.join(repo, "tools", "git"), path.join(bin, "git"));
    expect(fs.realpathSync.native(path.join(bin, "git")), "the chain ends outside").toBe(git);
    expect(resolveGit(repo, bin, 0)).toBeUndefined();
    // A refused candidate does not hide a good one later on PATH.
    expect(resolveGit(repo, [bin, outside].join(path.delimiter), 0)).toBe(git);
  });

  posixOnly("refuses a directory the repository redirects under an outside alias", () => {
    // /x/link -> repo, PATH /x/link/out, repo/out -> opt.
    const { root, repo, outside, git } = layout();
    fs.symlinkSync(outside, path.join(repo, "out"));
    fs.symlinkSync(repo, path.join(root, "link"));
    fs.symlinkSync(path.join(root, "link"), path.join(root, "link2"));
    for (const alias of ["link", "link2"]) {
      expect(resolveGit(repo, path.join(root, alias, "out"), 0), alias).toBeUndefined();
    }
    // A relative symlink and a ".." are followed as the kernel follows them.
    fs.symlinkSync("repo/out", path.join(root, "relative"));
    expect(resolveGit(repo, path.join(root, "relative"), 0)).toBeUndefined();
    expect(resolveGit(repo, `${root}/repo/out/../opt`, 0)).toBeUndefined();
    expect(resolveGit(repo, `${root}/bin/../opt`, 0), "a missing name before ..").toBeUndefined();
    fs.mkdirSync(path.join(root, "bin"));
    expect(resolveGit(repo, `${root}/bin/../opt`, 0), "control").toBe(git);
    // Given through the alias, the repository itself is still the root.
    expect(resolveGit(path.join(root, "link"), path.join(repo, "out"), 0)).toBeUndefined();
  });

  it("refuses when the repository cannot be resolved", () => {
    const root = fs.realpathSync.native(tempDir());
    const tools = path.join(root, "tools");
    fakeGit(tools);
    fs.writeFileSync(path.join(tools, "git.exe"), "");
    expect(resolveGit(path.join(root, "missing"), tools, 0)).toBeUndefined();
    fs.mkdirSync(path.join(root, "missing"));
    expect(resolveGit(path.join(root, "missing"), tools, 0), "control").toBeDefined();
  });

  posixOnly("compares whole components: repo-other is not inside repo", () => {
    const { root, repo } = layout();
    const sibling = fakeGit(path.join(root, "repo-other"));
    expect(resolveGit(repo, path.dirname(sibling), 0)).toBe(sibling);
  });

  it("knows the root by identity, and counts an unreadable path as inside", () => {
    const root = fs.realpathSync.native(tempDir());
    const repo = path.join(root, "repo");
    fs.mkdirSync(path.join(repo, "tools"), { recursive: true });
    fs.mkdirSync(path.join(root, "repo-other"));
    expect(sharesDirWith(path.join(repo, "tools"), repo)).toBe(true);
    expect(sharesDirWith(repo, repo)).toBe(true);
    expect(sharesDirWith(path.join(root, "repo-other"), repo)).toBe(false);
    expect(sharesDirWith(path.join(root, "missing"), repo)).toBe(true);
    expect(sharesDirWith(repo, path.join(root, "missing"))).toBe(true);
  });

  posixOnly("walks hop by hop and refuses what it cannot follow", () => {
    const root = fs.realpathSync.native(tempDir());
    const outside = () => false;
    expect(walksOutside(path.join(root, "missing", "git"), outside)).toBe(false);
    fs.symlinkSync("loop", path.join(root, "loop"));
    expect(walksOutside(path.join(root, "loop"), outside)).toBe(false);
    const git = fakeGit(path.join(root, "a"));
    fs.symlinkSync("./a/../a/git", path.join(root, "hop"));
    expect(walksOutside(path.join(root, "hop"), outside)).toBe(true);
    // The file reached is checked too, not only the directories.
    expect(walksOutside(git, (at) => at === git)).toBe(false);
  });

  (process.platform === "win32" ? it : it.skip)("looks for git.exe on Windows", () => {
    const root = tempDir();
    const tools = path.join(root, "tools");
    fs.mkdirSync(tools);
    fs.writeFileSync(path.join(tools, "git"), "");
    fs.mkdirSync(path.join(root, "repo"));
    expect(resolveGit(path.join(root, "repo"), tools)).toBeUndefined();
    fs.writeFileSync(path.join(tools, "git.exe"), "");
    // Production answers the native (long-name) spelling, so compare against it
    // rather than the JS realpath, which keeps 8.3 names like RUNNER~1.
    expect(resolveGit(path.join(root, "repo"), `${tools};relative`))
      .toBe(path.join(fs.realpathSync.native(tools), "git.exe"));
  });
});

// -- 2. Ratchet --------------------------------------------------------------

const LAUNCHERS = new Set(["gitexec.ts", "executor.ts"]);
// Modules whose exports start programs or run code in another process.
const LAUNCH_MODULES = new Set([
  "child_process", "node:child_process", "worker_threads", "node:worker_threads",
  "cluster", "node:cluster", "vm", "node:vm", "inspector", "node:inspector",
]);
// The only modules src/ and scripts/ may load, besides relative paths. An
// allowlist, not a denylist: Node keeps adding builtins that run code or
// start processes (repl, inspector/promises, test runners), and a new one
// must be reviewed here before it can be imported.
const ALLOWED_SPECIFIERS = new Set([
  "node:crypto", "node:fs", "node:module", "node:os", "node:path", "node:url", "node:util",
  "@coding-adventures/starlark-interpreter",
]);
/**
 * Whether `name`, loaded from `fromFile`, is allowed: a listed module, or a
 * relative path whose target (after symlinks) stays under src/ or
 * scripts/. `../../node_modules/x` or a file elsewhere in the package would
 * load code the ratchet never reads.
 */
function allowedSpecifier(name: string, fromFile: string): boolean {
  if (ALLOWED_SPECIFIERS.has(name)) return true;
  if (!name.startsWith("./") && !name.startsWith("../")) return false;
  // Node reads a relative specifier as a URL: a query or fragment
  // (`./executor.js?fresh`) loads the file under another name, `%75` is a
  // `u` and `%2e%2e` a `..`, and `\` is a separator. None is needed, and
  // each lets a spelling the rules read one way load another file.
  if (/[?#%\\]/.test(name)) return false;
  return insideScannedRoots(nodeResolved(name, fromFile));
}

/** The file Node loads for relative specifier `name` from `fromFile`. */
function nodeResolved(name: string, fromFile: string): string {
  return fileURLToPath(new URL(name, pathToFileURL(fromFile)));
}

/**
 * Whether relative specifier `name`, loaded from `fromFile`, is executor.ts
 * by identity: resolved, `.js` read as the `.ts` beside it, and compared
 * after symlinks. `../src/executor.js` and `./x/../executor.js` are
 * executor too, whatever the spelling.
 */
function isExecutor(name: string, fromFile: string): boolean {
  if (!name.startsWith("./") && !name.startsWith("../")) return false;
  const real = (file: string) => {
    try {
      return fs.realpathSync.native(file);
    } catch {
      return path.resolve(file);
    }
  };
  let target: string;
  try {
    target = nodeResolved(name.replace(/[?#].*$/s, ""), fromFile);
  } catch {
    return true; // Node cannot read it as a path either; treat it as executor.
  }
  const executor = real(path.join(packageRoot, "src", "executor.ts"));
  return [target, target.replace(/\.([cm]?)js$/, ".$1ts"), `${target}.ts`]
    .some((candidate) => real(candidate) === executor);
}

function insideScannedRoots(target: string): boolean {
  const real = (file: string) => {
    try {
      return fs.realpathSync.native(file);
    } catch {
      return file; // A target that does not exist yet (x.js for x.ts).
    }
  };
  // A missing file may sit under a symlinked directory: resolve the
  // nearest existing ancestor and keep the rest of the path.
  let existing = target;
  while (!fs.existsSync(existing) && path.dirname(existing) !== existing) {
    existing = path.dirname(existing);
  }
  const resolved = path.join(real(existing), path.relative(existing, target));
  return ["src", "scripts"].some((dir) => {
    const relative = path.relative(real(path.join(packageRoot, dir)), resolved);
    return relative !== "" && !relative.startsWith("..") && !path.isAbsolute(relative);
  });
}

// Ambient objects whose every use is a hit, allowed only on exactly listed
// lines (TOKEN_ALLOWED, RAW_ALLOWED). Recognising "safe" shapes failed
// twice: Node adds launching members (process.execve), and JavaScript has
// more assignment targets than a rule can list (`(process.env.PATH) = x`,
// `process.env.PATH! = x`, destructuring and for-of targets). An exact line
// allowlist makes every new use a reviewed change, whatever its syntax.
const AMBIENT_NAMES = new Set(["process", "global", "Reflect"]);
// Keys that reach the Function constructor or rewrite objects; as string
// literals (`f["constructor"]`) they are hits like the names below.
const REFLECTIVE_KEYS = new Set(["constructor", "prototype", "__proto__"]);
// Reflection that enumerates an object's own keys finds the Function
// constructor without naming it (security review round 6).
const ENUMERATING_NAMES = new Set([
  "getOwnPropertyNames", "getOwnPropertyDescriptors", "getOwnPropertySymbols", "setPrototypeOf",
  "ownKeys",
]);
// Names that reach a program or code by another road.
const LAUNCH_NAMES = new Set([
  "eval", "Function", "binding", "_linkedBinding", "dlopen", "getBuiltinModule", "execve",
  "Bun", "Deno",
]);

/**
 * Line numbers where TypeScript or JavaScript source could start a program:
 *
 * ```
 * "child_process" anywhere as a string     a launching module (also
 *   (import/export ... from, require,      worker_threads, cluster)
 *   import x = require)
 * import(x)                                x not a plain string
 * require or req, in any shape but         req is any name declared by
 *   `req("plain string")`                  `const req = createRequire(...)`;
 *                                          `(req)(x)`, `req?.(x)` and
 *                                          `const r = req` are all hits
 * createRequire in any other shape         a loader the ratchet cannot follow
 * eval, Function, process.binding,         code or a program by
 * process.dlopen, getBuiltinModule,        another road (vm and inspector
 * Bun, Deno                                are launching modules too)
 * "git", `git`                             git named as a whole string
 * ```
 *
 * The rules run over tokens, not text, so a word in a comment or a message
 * is not a hit, and `RegExp#exec` is not mistaken for child_process.exec.
 * The lexer is written here rather than taken from a parser package: the
 * repository admits a new npm dependency only after review, and TypeScript 7
 * ships no parser API.
 *
 * A lexer without a parser has one hard question: is a `/` a regex literal
 * or division? A wrong guess opens a phantom string at the next quote and
 * hides code. So `/` is a regex only where an expression must start.
 * Postfix and prefix `++`/`--`/`!` (a line break makes them prefix), a
 * keyword used as a property (`stats.in`, `q.for(1)`) and the `)` of
 * `if`/`while`/`for`/`with` are told apart. The lexer throws (and the test
 * fails) in the places it knows it cannot decide: `/` after a `}`, after
 * the contextual words `of`, `let`, `yield` and `await`, and at the start
 * of a line after an operand (where a semicolon may be inserted). It also
 * throws on an unterminated string, comment, template or regex, and on an
 * identifier spelled with escapes such as `\u0065val`.
 *
 * These rules are heuristics, so they are not the guarantee. The guarantee
 * is a second check that uses no lexer (`RAW_LAUNCH_TEXT` below): it reads
 * raw lines, flags launch words, escapes and every indirect road to a
 * loader, and compares them with an exact allowlist. Whatever a misread `/`
 * hides from the token rules is still raw text.
 *
 * Modules load only from an allowlist (`ALLOWED_SPECIFIERS`), checked both
 * on tokens and on raw text, so a builtin that runs code (repl,
 * inspector/promises, the test runner) cannot be imported unreviewed. A
 * relative path must resolve (through symlinks) under src/ or scripts/, so
 * `../../node_modules/...` cannot load code the ratchet never reads.
 * `process`, `global` and `Reflect` are hits wherever they appear, and so
 * is importing executor.ts (which runs arbitrary shell commands): the few
 * uses the tree needs are listed line by line in TOKEN_ALLOWED and
 * RAW_ALLOWED, so every new one is a reviewed change, whatever its syntax.
 *
 * Known gap: a property key computed in another statement
 * (`const k = "constr" + "uctor"; f[k](code)`) reaches the Function
 * constructor, or anything else, and no text rule can see it. A static
 * check is cumulative friction, not a proof; a runtime layer (running the
 * non-launcher tests under Node's permission model without child-process
 * or worker access) is the independent check for that class.
 */
type Token =
  | { kind: "name"; text: string; line: number }
  /**
   * `afterCondition` marks the `)` that closes `if (...)`, `while (...)`,
   * `for (...)` or `with (...)`: a statement, not an operand, follows it.
   */
  | { kind: "punct"; text: string; line: number; afterCondition?: boolean }
  /** A quoted string, or a template with no `${}`; `value` is cooked. */
  | { kind: "string"; value: string; line: number }
  /** A template with at least one `${}`. */
  | { kind: "template"; line: number }
  | { kind: "number"; line: number }
  | { kind: "regex"; line: number };
// Every token also records `end`, the line it ends on, so a line break
// between two tokens can be seen (it changes what `/`, `++` and `!` mean).
type Placed = Token & { end?: number };

// After these words an expression starts, so `/` opens a regex literal.
const KEYWORDS_BEFORE_EXPRESSION = new Set([
  "return", "typeof", "instanceof", "in", "new", "delete", "void", "throw",
  "case", "do", "else", "default", "extends",
]);
// Words that are keywords in some places and plain names in others: the
// lexer cannot tell which, so a `/` after one is refused.
const CONTEXTUAL_WORDS = new Set(["of", "let", "yield", "await"]);
const CONDITION_WORDS = new Set(["if", "while", "for", "with"]);

/**
 * Whether the token at k ends an operand (so a following `/` divides):
 * true, false (an expression starts: `/` opens a regex), or "unknown".
 */
function endsOperand(tokens: Placed[], k: number): boolean | "unknown" {
  const t = tokens[k];
  if (t === undefined) return false;
  const before = tokens[k - 1];
  switch (t.kind) {
    case "name":
      // A property name (`stats.in`, `this.#of`) is an operand whatever it spells.
      if (before?.kind === "punct" && (before.text === "." || before.text === "#")) return true;
      if (KEYWORDS_BEFORE_EXPRESSION.has(t.text)) return false;
      if (CONTEXTUAL_WORDS.has(t.text)) return "unknown";
      return true;
    case "number":
    case "string":
    case "regex":
      return true;
    case "template":
      return false;
    case "punct":
      switch (t.text) {
        case ")":
          return !t.afterCondition;
        case "]":
        case "`":
          return true;
        case "}":
          return "unknown";
        // Postfix after an operand (`n++`, `total!`), prefix otherwise. A
        // line break before `++`/`--` makes them prefix (a restricted
        // production), and TypeScript reads no non-null `!` across one.
        case "++":
        case "--":
        case "!": {
          const newlineBefore = before !== undefined && t.line > (before.end ?? before.line);
          return newlineBefore ? false : endsOperand(tokens, k - 1);
        }
        default:
          return false;
      }
  }
}
const NAME = /[\p{ID_Start}$_][\p{ID_Continue}$\u200c\u200d]*/uy;
const NUMBER =
  /(?:0[xXoObB][\da-fA-F_]+n?|(?:\d[\d_]*\.?[\d_]*|\.\d[\d_]*)(?:[eE][+-]?\d[\d_]*)?n?)/y;

function tokenize(source: string): Token[] {
  const tokens: Placed[] = [];
  // Called once a token's text is consumed, so `line` is its last line.
  const emit = (t: Token): void => {
    tokens.push({ ...t, end: line });
  };
  let i = 0;
  let line = 1;
  // Brace depth in code, and the depth at which each open `${` began.
  let depth = 0;
  const templates: number[] = [];
  const fail = (why: string): never => {
    throw new Error(`ratchet lexer: ${why} at line ${line}`);
  };
  // JavaScript ends a line at \n, \r (alone or before \n), U+2028, U+2029.
  const newlineAt = (k: number): boolean => {
    const c = source[k];
    return c === "\n" || (c === "\r" && source[k + 1] !== "\n") || c === "\u2028" || c === "\u2029";
  };
  const regexAllowed = (): boolean => {
    const ends = endsOperand(tokens, tokens.length - 1);
    if (ends === "unknown") fail("cannot tell a regex from division");
    // After an operand and a line break, `/` divides unless JavaScript
    // inserts a semicolon there, which turns on what came before (a
    // declaration with no initializer, a type alias, an import, `break`).
    // The lexer cannot follow those rules, so it refuses.
    const prev = tokens[tokens.length - 1];
    if (ends === true && prev !== undefined && line > (prev.end ?? prev.line)) {
      fail("a line that starts with / after an operand");
    }
    return ends === false;
  };
  // For each open "(", the token before it, to recognise `if (...)`.
  const parens: Array<Token | undefined> = [];
  // Reads one escape after a backslash at i; returns the cooked text.
  const escape = (): string => {
    const c = source[i + 1];
    if (c === undefined) fail("unterminated escape");
    const simple: Record<string, string> = {
      n: "\n", t: "\t", r: "\r", b: "\b", f: "\f", v: "\v", "0": "\0",
    };
    if (c === "x") {
      const hex = source.slice(i + 2, i + 4);
      if (!/^[\da-fA-F]{2}$/.test(hex)) fail("bad \\x escape");
      i += 4;
      return String.fromCodePoint(parseInt(hex, 16));
    }
    if (c === "u") {
      const braced = /^\{([\da-fA-F]{1,6})\}/.exec(source.slice(i + 2, i + 10));
      if (braced) {
        i += 2 + braced[0].length;
        return String.fromCodePoint(parseInt(braced[1], 16));
      }
      const hex = source.slice(i + 2, i + 6);
      if (!/^[\da-fA-F]{4}$/.test(hex)) fail("bad \\u escape");
      i += 6;
      return String.fromCharCode(parseInt(hex, 16));
    }
    if (newlineAt(i + 1) || c === "\r") {
      // A line continuation: the escaped line break is dropped.
      i += source.startsWith("\r\n", i + 1) ? 3 : 2;
      line += 1;
      return "";
    }
    i += 2;
    return simple[c] ?? c;
  };
  // Reads template text from i up to "`" (end) or "${" (an expression).
  const templateChunk = (): { value: string; ended: boolean } => {
    let value = "";
    for (;;) {
      const c = source[i];
      if (c === undefined) fail("unterminated template");
      if (c === "`") {
        i += 1;
        return { value, ended: true };
      }
      if (c === "$" && source[i + 1] === "{") {
        i += 2;
        return { value, ended: false };
      }
      if (c === "\\") {
        value += escape();
        continue;
      }
      if (newlineAt(i)) line += 1;
      value += c;
      i += 1;
    }
  };

  if (source.startsWith("#!")) {
    while (i < source.length && !newlineAt(i) && source[i] !== "\r") i += 1;
  }
  while (i < source.length) {
    const c = source[i];
    const start = line;
    if (newlineAt(i)) {
      line += 1;
      i += 1;
    } else if (/\s/u.test(c)) {
      i += 1;
    } else if (source.startsWith("//", i)) {
      while (i < source.length && !newlineAt(i) && source[i] !== "\r") i += 1;
    } else if (source.startsWith("/*", i)) {
      const close = source.indexOf("*/", i + 2);
      if (close < 0) fail("unterminated comment");
      for (let k = i; k < close; k += 1) if (newlineAt(k)) line += 1;
      i = close + 2;
    } else if (c === '"' || c === "'") {
      let value = "";
      i += 1;
      for (;;) {
        const d = source[i];
        if (d === undefined || d === "\n" || d === "\r") fail("unterminated string");
        if (d === c) break;
        if (d === "\\") {
          value += escape();
          continue;
        }
        value += d;
        i += 1;
      }
      i += 1;
      emit({ kind: "string", value, line: start });
    } else if (c === "`") {
      i += 1;
      const chunk = templateChunk();
      if (chunk.ended) {
        emit({ kind: "string", value: chunk.value, line: start });
      } else {
        emit({ kind: "template", line: start });
        emit({ kind: "punct", text: "${", line });
        templates.push(depth);
      }
    } else if (c === "}" && templates.length > 0 && templates[templates.length - 1] === depth) {
      // The end of a `${...}`: back into the template's text.
      i += 1;
      templates.pop();
      if (templateChunk().ended) {
        emit({ kind: "punct", text: "`", line });
      } else {
        emit({ kind: "punct", text: "${", line });
        templates.push(depth);
      }
    } else if (c === "/" && regexAllowed()) {
      let inClass = false;
      i += 1;
      for (;;) {
        const d = source[i];
        if (d === undefined || newlineAt(i) || d === "\r") fail("unterminated regex");
        if (d === "\\") {
          i += 2;
          continue;
        }
        if (d === "[") inClass = true;
        else if (d === "]") inClass = false;
        else if (d === "/" && !inClass) break;
        i += 1;
      }
      i += 1;
      while (i < source.length && /[a-z]/.test(source[i])) i += 1;
      emit({ kind: "regex", line: start });
    } else if (c === "\\") {
      fail("an identifier spelled with escapes");
    } else if (/\d/.test(c) || (c === "." && /\d/.test(source[i + 1] ?? ""))) {
      NUMBER.lastIndex = i;
      const m = NUMBER.exec(source) ?? fail("bad number");
      i += m[0].length;
      emit({ kind: "number", line: start });
    } else {
      NAME.lastIndex = i;
      const m = NAME.exec(source);
      if (m) {
        i += m[0].length;
        emit({ kind: "name", text: m[0], line: start });
      } else {
        if (c === "{") depth += 1;
        if (c === "}") depth -= 1;
        const pair = source.slice(i, i + 2);
        const width = pair === "++" || pair === "--" ? 2 : c.codePointAt(0)! > 0xffff ? 2 : 1;
        const text = source.slice(i, i + width);
        const punct: Token = { kind: "punct", text, line: start };
        if (c === "(") {
          // `q.for(1)` calls a method named for: not a condition.
          const prev = tokens[tokens.length - 1];
          const beforePrev = tokens[tokens.length - 2];
          const property = beforePrev?.kind === "punct" && (beforePrev.text === "." || beforePrev.text === "#");
          parens.push(property ? undefined : prev);
        }
        if (c === ")") {
          const opener = parens.pop();
          const word = opener?.kind === "name" ? opener.text : "";
          // `for await (...)`: the word before "(" is await, after for.
          const at = tokens.indexOf(opener!);
          const forAwait = word === "await" && isNameToken(tokens[at - 1], "for") &&
            !(tokens[at - 2]?.kind === "punct" && [".", "#"].includes((tokens[at - 2] as { text: string }).text));
          punct.afterCondition = CONDITION_WORDS.has(word) || forAwait;
        }
        emit(punct);
        i += width;
      }
    }
  }
  if (templates.length > 0) fail("unterminated template expression");
  return tokens;
}

function isNameToken(t: Token | undefined, text: string): boolean {
  return t?.kind === "name" && t.text === text;
}

function launchSites(source: string, file = path.join(packageRoot, "src", "case.ts")): number[] {
  const tokens: Token[] = tokenize(source);
  const found = new Set<number>();
  const at = (k: number): Token | undefined => tokens[k];
  const isPunct = (t: Token | undefined, text: string) => t?.kind === "punct" && t.text === text;
  const isName = (t: Token | undefined, text?: string) =>
    t?.kind === "name" && (text === undefined || t.text === text);

  // Every name declared by `const|let|var name = createRequire(` loads
  // modules like require. Any other use of createRequire (an alias, a typed
  // binding, an assignment) is a hit.
  const requirers = new Set(["require"]);
  tokens.forEach((t, k) => {
    if (!isName(t, "createRequire")) return;
    const importedPlain = isPunct(at(k - 1), "{") && isPunct(at(k + 1), "}") &&
      isName(at(k - 2), "import");
    const declared = ["const", "let", "var"].some((word) => isName(at(k - 3), word));
    const bound = declared && isPunct(at(k + 1), "(") && isPunct(at(k - 1), "=") &&
      isName(at(k - 2));
    if (bound) requirers.add((at(k - 2) as { text: string }).text);
    else if (!importedPlain) found.add(t.line);
  });

  tokens.forEach((t, k) => {
    if (t.kind === "string" && (t.value === "git" || LAUNCH_MODULES.has(t.value) ||
      LAUNCH_NAMES.has(t.value) || REFLECTIVE_KEYS.has(t.value))) {
      found.add(t.line);
    }
    if (t.kind !== "name") return;
    if (LAUNCH_NAMES.has(t.text) || ENUMERATING_NAMES.has(t.text)) found.add(t.line);
    // constructor, prototype and __proto__ as names: only a class
    // constructor (`constructor(`) and Object.prototype are allowed, so
    // `{ constructor: make } = fn` and `f.constructor` are hits.
    if (REFLECTIVE_KEYS.has(t.text)) {
      const classConstructor = t.text === "constructor" && isPunct(at(k + 1), "(");
      const objectPrototype = t.text === "prototype" && isPunct(at(k - 1), ".") &&
        isName(at(k - 2), "Object");
      if (!classConstructor && !objectPrototype) found.add(t.line);
    }
    // Every module named after `from`, `import` or a requirer must be allowed.
    const next = at(k + 1);
    const loaded = (t.text === "from" || t.text === "import") && next?.kind === "string" ? next
      : (t.text === "import" || requirers.has(t.text)) && isPunct(next, "(") && at(k + 2)?.kind === "string"
        ? at(k + 2) : undefined;
    if (loaded?.kind === "string" && !allowedSpecifier(loaded.value, file)) found.add(t.line);
    // process, global and Reflect anywhere (a property named process,
    // `x.process`, is not the global). Listed lines live in TOKEN_ALLOWED.
    const property = isPunct(at(k - 1), ".") || isPunct(at(k - 1), "#");
    if (AMBIENT_NAMES.has(t.text) && !property) found.add(t.line);
    // executor.ts runs arbitrary commands in a shell, so importing it is a
    // launch too; only index.ts may (listed in TOKEN_ALLOWED).
    if (loaded?.kind === "string" &&
      (/(?:^|\/)executor(?:\.[cm]?[jt]s)?$/.test(loaded.value) || isExecutor(loaded.value, file))) {
      found.add(t.line);
    }
    // `name("plain string")` or `name("plain string",)`.
    const plainCall = () => isPunct(at(k + 1), "(") && at(k + 2)?.kind === "string" &&
      (isPunct(at(k + 3), ")") || (isPunct(at(k + 3), ",") && isPunct(at(k + 4), ")")));
    // A dynamic import whose argument is not a plain string.
    if (t.text === "import" && isPunct(at(k + 1), "(") && !plainCall()) found.add(t.line);
    // A requirer anywhere but its own declaration or a plain call: wrapped
    // in parentheses, called optionally, copied, or handed on.
    if (requirers.has(t.text)) {
      const declaration = ["const", "let", "var"].some((word) => isName(at(k - 1), word)) &&
        isPunct(at(k + 1), "=") && isName(at(k + 2), "createRequire");
      if (!declaration && !plainCall()) found.add(t.line);
    }
  });
  return Array.from(found).sort((a, b) => a - b);
}

describe("ratchet", () => {
  it("detects planted launches", () => {
    const cases: Array<[string, number[]]> = [
      ['import { spawn } from "node:child_process";', [1]],
      ['import * as cp from "child_process";', [1]],
      ['export { exec } from "node:child_process";', [1]],
      ['const cp = require("child_process");', [1]],
      ['import cp = require("node:child_process");', [1]],
      ["const cp = require(name);", [1]],
      ['const cp = await import("node:" + "child_process");', [1]],
      ['import { Worker } from "node:worker_threads";', [1]],
      ['const req = createRequire(import.meta.url);\nreq(name);', [2]],
      ['const req = createRequire(import.meta.url);\nreq("node:child_process");', [2]],
      ['const req = createRequire(import.meta.url);\nreq("@coding-adventures/starlark-interpreter");', []],
      ['const req = createRequire(import.meta.url);\nreq("@scope/pkg");', [2]],
      ['const m = "child_process";', [1]],
      ['process.binding("spawn_sync");', [1]],
      ['process.dlopen(module, "x.node");', [1]],
      ["eval(code);", [1]],
      ['new Function("return 1")();', [1]],
      ['Bun.spawn(["x"]);', [1]],
      ['new Deno.Command("x");', [1]],
      ['const argv = ["git", "diff"];', [1]],
      ["const argv = [`git`];", [1]],
      ["// spawn and git in a comment\nconst x = 1;", []],
      ['console.log("run git diff");', []],
      ["const m = /x/.exec(line);", []],
      ['import * as fs from "node:fs";', []],
      ['const x = await import("./local.js");', []],
      // The lexer keeps regexes, division, templates and escapes apart.
      ['const re = /["\'`]/;\nconst argv = ["git"];', [2]],
      ['const half = a / b; const m = "child_process";', [1]],
      ["const s = `a${ `${x}` }b`;\nconst t = \"git\";", [2]],
      ["const s = `${eval(x)}`;", [1]],
      ['const s = `${a}${/["]/.source}`;\n"git";', [2]],
      ['const n = `${a}` / 2; const m = "cluster";', [1]],
      ['const m = "child\\u005fprocess";', [1]],
      ["const m = 'child\\x5fprocess';", [1]],
      ["/* git\n\n */\neval(x);", [4]],
      ['const r = { x: "}" };\nconst s = `${r}`;\n"git";', [3]],
      ['import { createRequire as load } from "node:module";', [1]],
      ['const req: NodeRequire = createRequire(import.meta.url);', [1]],
      ['let req;\nreq = createRequire(import.meta.url);', [2]],
      // A wrong regex/division guess must not hide code (security review).
      ['const half = n++ / 2; eval(code); const q = n / n;', [1]],
      ['const r = total! / 2; eval(code); const z = r / r;', [1]],
      ['if (a) /"/.test("x");\nrequire("child_process");\n//"', [2]],
      ['export default /"/;\nrequire("child_process");\n//"', [2]],
      ['for await (const x of y) /"/.test(x);\n"git";\n//"', [2]],
      ['const r = stats.in / 2; eval(code); const z = r / r;', [1]],
      ['const argv = [n++ / 2, "git", "diff", 3 / 4];', [1]],
      ['const a = (b) / 2;\nconst c = "cluster";', [2]],
      ['const a = (x) => /"/.test(x);\n"git";', [2]],
      ['const req = createRequire(import.meta.url);\n(req)(name);', [2]],
      ['const req = createRequire(import.meta.url);\nreq?.(name);', [2]],
      ['const req = createRequire(import.meta.url);\nconst r = req;', [2]],
      ['const req = createRequire(import.meta.url);\nreq(\n  "./local.js",\n);', []],
      // Only allowlisted modules load (security review round 3), and a
      // relative path must stay under src/ or scripts/ (round 4).
      ['import { x } from "../../node_modules/tinyexec/dist/main.mjs";', [1]],
      ['import { x } from "../tests/support.js";', [1]],
      ['import { x } from "./zz/../../package.json";', [1]],
      ['const req = createRequire(import.meta.url);\nreq("../../lib/evil.mjs");', [2]],
      ['process.execve?.("/bin/sh", ["sh"]);', [1]],
      ['process?.execve("/bin/sh", ["sh"]);', [1]],
      ['process.exit(1); process.env.X; process.stdout.write("x");', [1]],
      // Round-5 review: process aliased or indexed, a literal reflective key.
      ["const p = [process][0];", [1]],
      ["const p = /**/process/**/ as unknown;", [1]],
      ['const p = process ?? x; p["execve"]("/bin/sh", []);', [1]],
      ["const g = global;", [1]],
      ['f["constructor"]("code")();', [1]],
      ['const k = "execve";', [1]],
      // Round-6 review.
      ["const { constructor: make } = (() => 0) as unknown as { constructor: Body };", [1]],
      ["const f = (async () => 0).constructor;", [1]],
      ["const p = Object.getOwnPropertyDescriptors(x);", [1]],
      ["class A { constructor() {} }", []],
      ["const ok = Object.prototype.hasOwnProperty.call(a, b);", []],
      ['process.env.PATH = dir + ":" + process.env.PATH;', [1]],
      ["process.env.PATH ??= dir;", [1]],
      ["process.env.X += y;", [1]],
      ["delete process.env.X;", [1]],
      ["Object.assign(process.env, extra);", [1]],
      ['process.env["PATH"] = dir;', [1]],
      ["const out = process.env.GITHUB_OUTPUT;", [1]],
      // Round-7 review: writes no operator list can recognise.
      ["(process.env.PATH) = value;", [1]],
      ["process.env.PATH! = value;", [1]],
      ["({ PATH: process.env.PATH } = { PATH: value });", [1]],
      ["for (process.env.PATH of [value]) break;", [1]],
      ['import { executeBuilds } from "./executor.js";', [1]],
      // Round-8 review: executor under another spelling, by identity.
      ['import { executeBuilds } from "./executor.js?fresh";', [1]],
      ['import { executeBuilds } from "./plan.js#x";', [1]],
      ['import { executeBuilds } from "../src/executor.js";', [1]],
      ['import { executeBuilds } from "./zz/../executor";', [1]],
      ['import { helper } from "./executor-helpers.js";', []],
      // Round-9 review: percent escapes and backslashes Node decodes.
      ['import { executeBuilds } from "../exec%75tor.js";', [1]],
      ['import { x } from "./%2e%2e/%2e%2e/node_m%6fdules/tinyexec/dist/main.mjs";', [1]],
      ["import { x } from './zz\\\\..\\\\plan.js';", [1]],
      ["const keys = Reflect.ownKeys(value);", [1]],
      ["const x = obj.process;", []],
      ['import proc from "process";', [1]],
      ['import { Session } from "node:inspector/promises";', [1]],
      ['import * as repl from "node:repl";', [1]],
      ['import { run } from "node:test";', [1]],
      ['import "node:sqlite";', [1]],
      ['export * from "some-package";', [1]],
      ['import * as fs from "node:fs";\nimport { x } from "../src/x.js";', []],
      ['const m = require.resolve(name);', [1]],
      ['process.getBuiltinModule(name);', [1]],
      ['import * as vm from "node:vm";', [1]],
      // Line breaks change what ++, ! and a property named for mean.
      ["let n = 1\n++/`/.lastIndex\neval(x)\n// `", [3]],
      ['a\n!/`/.test("a")\neval(x)\n// `', [3]],
      ["const y = q.for(1) / 2; eval(x); const z = r / r;", [1]],
    ];
    for (const [source, lines] of cases) {
      expect(launchSites(source), source).toEqual(lines);
    }
  });

  it("refuses source it cannot read with certainty", () => {
    for (const source of [
      'const s = "abc',
      "const s = 'abc\n';",
      "const s = `abc",
      "const s = `${x`;",
      "/* never closed",
      "const re = /abc",
      "\\u0065val(x);",
      // Places where a `/` could be a regex or division.
      "function f() {}\n/x/.test(a);",
      "const of = 4; const h = of / 2;",
      "async function f() { await /x/.exec(a); }",
      // A line that starts with `/` after an operand (ASI may apply).
      'let x: string[]\n/`/.test("a")',
      'import * as fs from "node:fs"\n/`/.test("a")',
      "type T = string\n/x/.test(a)",
    ]) {
      expect(() => launchSites(source), source).toThrow(/ratchet lexer/);
    }
  });

  it("finds launches only in gitexec.ts and executor.ts", () => {
    // Every hit outside the launchers must be an exactly listed line.
    const offenders = scannedFiles().flatMap((file) => {
      // Split where the lexer counts a line, so a hit's number names the
      // line it is on.
      const source = fs.readFileSync(file, "utf-8");
      const lines = source.split(/\r\n|[\n\r\u2028\u2029]/);
      return launchSites(source, file).map(
        (line) => `${path.relative(packageRoot, file).split(path.sep).join("/")}: ${lines[line - 1].trim()}`,
      );
    });
    expect([...offenders].sort(), "start git through gitexec.ts").toEqual([...TOKEN_ALLOWED].sort());
  });

  it("holds only source and data files the ratchet reads", () => {
    // A file the scan skips (.tsx, .cts, a renamed script) could hold a
    // launch, so every file must be one it reads or plain data.
    const unread = [
      ...listFiles(path.join(packageRoot, "src")),
      ...listFiles(path.join(packageRoot, "scripts")),
    ].filter((file) => !SCANNED.test(file) && !/\.json$/.test(file));
    expect(unread).toEqual([]);
  });

  it("finds launch words in raw text only where allowed", () => {
    // A second check that uses no lexer: if tokenize ever misreads a file,
    // a launch word still shows here. Each allowed line is listed exactly.
    const found = scannedFiles().flatMap((file) => {
      const source = fs.readFileSync(file, "utf-8");
      const requirer = requirerText(source);
      return source.split("\n").flatMap((text) =>
        RAW_LAUNCH_TEXT.test(text) || escapingRelativePath(text, file) || requirer?.test(text)
          ? [`${path.relative(packageRoot, file).split(path.sep).join("/")}: ${text.trim()}`] : []);
    });
    // readdir order is the filesystem's, so compare sorted.
    expect([...found].sort()).toEqual([...RAW_ALLOWED].sort());
  });

  it("names a requirer's every line", () => {
    const pattern = requirerText("const load: NodeRequire = createRequire(import.meta.url);\n");
    expect(pattern?.test('load("../../lib/evil.mjs")')).toBe(true);
    expect(pattern?.test("const loaded = 1; // reload")).toBe(false);
    expect(requirerText("const x = 1;")).toBeNull();
  });

  it("relative paths must stay under src/ and scripts/", () => {
    const file = path.join(packageRoot, "src", "hasher.ts");
    for (const text of [
      'import { x } from "../../node_modules/tinyexec/dist/main.mjs";',
      'const m = await import("../tests/support.js");',
      "export * from '../package.json';",
    ]) {
      expect(escapingRelativePath(text, file), text).toBe(true);
    }
    for (const text of [
      'import { x } from "./plan.js";',
      'new URL("./language-source-input-registry.json", import.meta.url)',
      '//     logic-gates = { path = "../logic-gates" }',
      'if (relative !== "" && !relative.startsWith("../")) {',
      '  "../directed_graph",',
      'import { y } from "../scripts/sync-source-input-registry.mjs";',
    ]) {
      expect(escapingRelativePath(text, file), text).toBe(false);
    }
  });

  it("raw text check catches what a lexer could miss", () => {
    for (const text of [
      'if (a) /`/.test("x"); import * as cp from "node:child_process";',
      "const r = total! / 2; eval(code);",
      'const s = "git";',
      "const x = await import(name);",
      "const p = process.getBuiltinModule;",
      'import("data:text/javascript,1");',
      // Round-2 review: what a misread `/` could hide must still show here.
      'import * as cp from "node:child\\u005fprocess"',
      "const cp = req\\x75ire(name);",
      "const cp = import",
      "const cp = import /* x */ (name);",
      "const cp = require",
      "const r = (require)(name);",
      'process["getBuiltin" + "Module"]',
      'const p = process as unknown as Record<string, unknown>;',
      "const p = process;",
      "f(process, x);",
      "const { [k]: g } = process;",
      'Reflect.get(process, "x");',
      "globalThis[k];",
      "Module._load(name);",
      // Round-9 review.
      'import { executeBuilds } from "../exec%75tor.js";',
      'import { x } from "./%2e%2e/%2e%2e/node_m%6fdules/tinyexec/dist/main.mjs";',
      "import { x } from './a\\\\..\\\\b.js';",
      // Round-8 review.
      'import { executeBuilds } from "./executor.js?fresh";',
      "import { executeBuilds } from '../src/x/../executor.js';",
      "// @ts-expect-error -- the query string",
      "/* @ts-ignore */",
      "// @ts-nocheck",
      // Round-7 review.
      "(process.env.PATH) = value;",
      "for (process.env.PATH of [value]) break;",
      'import { executeBuilds } from "./executor.js";',
      "const keys = Reflect.ownKeys(value);",
      // Round-6 review.
      "const { constructor: make } = (() => 0) as unknown as { constructor: Body };",
      "Object.values(Object.getOwnPropertyDescriptors(Object.getPrototypeOf(() => 0)))",
      "process.env.PATH = dir + path.delimiter + (process.env.PATH ?? \"\");",
      "process.env.PATH ??= dir;",
      "Object.assign(process.env, { NODE_OPTIONS: x });",
      "delete process.env.GIT_DIR;",
      "x = Function.prototype;",
      // Round-5 review.
      "const p = [process][0] as unknown as Record<string, Exec>;",
      "const p = /**/process/**/ as unknown;",
      "x = [global][0];",
      'f["constructor"]("glo" + "bal")();',
      'p["execve"]("/bin/sh", []);',
      // Round-4 review.
      'process.execve?.("/bin/sh", ["sh", "-c", "x"]);',
      "process .execve(file, args);",
      'import { x } from "../../node_modules/tinyexec/dist/main.mjs";',
      // Round-3 review.
      'import proc from "process";',
      'import { Session } from "node:inspector/promises";',
      "import * as repl from 'node:repl';",
      'export { run } from "node:test";',
      'const p = global["process"];',
      "global.process;",
      'f["constr" + "uctor"]("x")();',
    ]) {
      expect(RAW_LAUNCH_TEXT.test(text), text).toBe(true);
    }
    for (const text of [
      "const data: string[] = []; // starlark-vm",
      'import { spawn } from "./local.js";',
      "import type { Plan } from './plan.js';",
      "import * as fs from 'node:fs';",
      "const here = dirname(fileURLToPath(import.meta.url));",
      "// tests require BUILD maps; a processor; process_count",
      "import { x } from './x.js'; export * from './y.js';",
      "class A { constructor(readonly code: string) {} }",
      "!Object.prototype.hasOwnProperty.call(packageSnapshot.buildFiles, \"BUILD\")",
    ]) {
      expect(RAW_LAUNCH_TEXT.test(text), text).toBe(false);
    }
  });
});

// A quoted relative path after from or import whose target leaves src/ and
// scripts/. Raw text, no lexer. (Every other load shape is raw launch text
// already: require, import(, and each line naming a requirer.)
function escapingRelativePath(text: string, file: string): boolean {
  const loads = /(?:\bfrom|\bimport)\s*\(?\s*(["'`])(\.\.?\/[^"'`]*)\1/g;
  for (const match of text.matchAll(loads)) {
    if (!allowedSpecifier(match[2], file)) return true;
  }
  return false;
}

// Every name a file binds to createRequire(...), as one raw-text pattern:
// any line naming one is launch text, so a call that loads code from
// outside src/ cannot hide behind a misread `/`.
function requirerText(source: string): RegExp | null {
  const names = [...source.matchAll(/\b([A-Za-z_$][\w$]*)\s*(?::[^=\n]*)?=\s*createRequire\b/g)]
    .map((match) => match[1].replace(/\$/g, "\\$"));
  return names.length === 0 ? null : new RegExp(`(?<![\\w$])(?:${names.join("|")})(?![\\w$])`);
}

// Source files the ratchet reads, under src/ and scripts/.
const SCANNED = /\.(?:ts|mts|cts|tsx|js|mjs|cjs|jsx)$/;

function scannedFiles(): string[] {
  const files = [
    ...listFiles(path.join(packageRoot, "src")),
    ...listFiles(path.join(packageRoot, "scripts")),
  ].filter((file) => SCANNED.test(file));
  expect(files.length).toBeGreaterThan(10);
  return files.filter((file) =>
    !(path.dirname(file) === path.join(packageRoot, "src") && LAUNCHERS.has(path.basename(file))));
}

/**
 * Launch text in a raw line, read with no lexer, so no misread `/` can hide
 * it. It names what could start a program, and also what could spell or
 * reach one indirectly:
 *
 * ```
 * child_process, eval, getBuiltinModule...  launch modules and names
 * \u, \x                                     an escape could spell one
 * require( require. (require) =require       any require but prose
 * import not followed by a static form      a dynamic import, however spaced
 * process[ process) process; process as     process handed on or indexed
 * Reflect other than Reflect.ownKeys,       reflection
 * globalThis, Module._load, "node:module"
 * ```
 *
 * A rule may end at the end of the line (`require` then a line break), so a
 * call split across lines is still a hit.
 */
const RAW_LAUNCH_TEXT = new RegExp([
  "child_process", "worker_threads", "cluster", "\\beval\\b", "\\bFunction\\b",
  "binding", "dlopen", "getBuiltinModule", "createRequire", "\\bBun\\b", "\\bDeno\\b",
  "[\"'`]git[\"'`]", "[\"'`](?:node:)?(?:vm|inspector|module)[\"'`]", "[\"'`]data:",
  "\\.constructor\\b", "\\\\[ux]",
  "\\brequire\\s*(?:[(/?.,;=\\[)!]|$)", "[=(,]\\s*require\\b",
  "\\bimport\\b(?!\\s*\\.\\s*meta\\b)(?!\\s+(?:type\\s+)?[{*A-Za-z_$\"'])",
  "\\bReflect\\b", "\\bglobalThis\\b",
  "\\b_load\\b", "_resolveFilename", "_compile\\b",
  // process anywhere but directly before a listed member (so aliased,
  // indexed, wrapped in comments, spaced, or process.execve); global anywhere.
  "\\bprocess\\b", "\\bglobal\\b", "node_modules[/\\\\]",
  // constructor except a class constructor, prototype except
  // Object.prototype, __proto__, and own-key enumeration.
  "\\bconstructor\\b(?!\\s*\\()", "(?<!\\bObject\\.)\\bprototype\\b", "\\b__proto__\\b",
  `\\b(?:${[...ENUMERATING_NAMES].join("|")})\\b`,
  // Importing executor, which runs arbitrary shell commands, under any
  // relative spelling (`./executor.js?fresh`).
  "executor(?:\\.[cm]?[jt]s)?[\"'`]", "[\"'`]\\.{1,2}/[^\"'`]*executor",
  // A relative specifier with a percent escape or a backslash, which Node
  // decodes and path.resolve does not (round-9 review).
  "[\"'`]\\.{1,2}/[^\"'`]*[%\\\\]",
  // A type-check suppression could let a spelling the lexer reads one way
  // compile another (round-8 review); the tree has none.
  "@ts-(?:expect-error|ignore|nocheck)\\b",
  // Launch names and reflective keys as string literals (f["constructor"]).
  `[\"'\`](?:${[...LAUNCH_NAMES, ...REFLECTIVE_KEYS].join("|")})[\"'\`]`,
  // The process object by another name, and keys built by concatenation.
  "[\"'`](?:node:)?process[\"'`]",
  "\\[\\s*[\"'`][^\"'`]*[\"'`]\\s*\\+",
  // A module named after from or import that is not relative or allowed.
  `\\b(?:from|import)\\s*(["'])(?!\\.\\.?/)(?!(?:${[...ALLOWED_SPECIFIERS]
    .map((name) => name.replace(/[.*+?^${}()|[\]\\/]/g, "\\$&")).join("|")})\\1)`,
].join("|"));

// Every line outside the launchers that the token rules flag, as
// "file: trimmed line": the process uses the CLI needs, the reflection
// graph-diff uses on plain data, and index.ts's (and reporter.ts's type-only)
// import of executor.
const TOKEN_ALLOWED = [
  "scripts/sync-source-input-registry.mjs: const mode = process.argv.slice(2);",
  "scripts/sync-source-input-registry.mjs: const temp = `${packaged}.${process.pid}.tmp`;",
  'src/index.ts: import { executeBuilds } from "./executor.js";',
  "src/index.ts: const outputPath = process.env.GITHUB_OUTPUT;",
  "src/index.ts: let current = path.resolve(start ?? process.cwd());",
  "src/index.ts: args: argv ?? process.argv.slice(2),",
  "src/index.ts: process.exit(code);",
  "src/index.ts: process.exit(2);",
  "src/index.ts: process.exit(1);",
  "src/reporter.ts: process.stdout.write(report);",
  'src/reporter.ts: import type { BuildResult } from "./executor.js";',
  "src/graph-diff.ts: const keys = Reflect.ownKeys(value);",
  "src/graph-diff.ts: const keys = Reflect.ownKeys(value);",
  "src/graph-diff.ts: const keys = Reflect.ownKeys(value);",
];

// Every line outside the launchers that holds launch text, as
// "file: trimmed line": prose about Go's go.mod `require`, the starlark
// evaluator's createRequire (which the token rules follow), and the
// validator's Unicode escapes, and comments that say "process" or "global".
const RAW_ALLOWED = [
  "src/resolver.ts: * Handles both single-line `require` directives and `require (...)` blocks.",
  'src/resolver.ts: if (stripped === "require (") {',
  'src/starlark-evaluator.ts: import { createRequire } from "node:module";',
  "src/starlark-evaluator.ts: const req = createRequire(import.meta.url);",
  "src/starlark-evaluator.ts: const { StarlarkInterpreter: Interpreter } = req(",
  "src/resolver.ts: * Trim only spaces and tabs (`String.prototype.trim` also eats NBSP, ...).",
  ...TOKEN_ALLOWED,
  // Prose that names a process or a global (comments, not code).
  "src/cache.ts: * To prevent corruption if the process is interrupted mid-write, we write to",
  "src/cache.ts: * corruption if the process is interrupted mid-write.",
  "src/graph-diff.ts: * launches a process, consults a clock, uses randomness, or accesses a network.",
  "src/graph-diff.ts: * process-free seam underneath them: callers supply already-materialized",
  "src/hasher.ts: /** Resolve all seven registry roles without treating a scoped selector as global. */",
  "src/plan.ts: * process is interrupted.",
  "src/resolver.ts: * This helper is used by parsePythonDeps to process individual lines",
  "src/starlark-evaluator.ts: * append a dict to a global ``_targets`` list. Each dict has these keys:",
  "src/starlark-evaluator.ts: * append a dict to the global ``_targets`` list. After evaluation, we read",
  "src/toolchain-detection.ts: * Keeping the boundary process-free has two useful consequences.  Tests can",
  "src/validator.ts: * path, reads the environment, launches a process, or accesses the network.",
  "src/validator.ts: * process, reads the environment, or accesses the network.",
  "src/validator.ts: encoded += `\\\\u${high.toString(16)}\\\\u${low.toString(16)}`;",
  'src/validator.ts: encoded += `\\\\u${scalar.toString(16).padStart(4, "0")}`;',
  "src/validator.ts: return /^[\\u0009-\\u000d\\u001c-\\u0020\\u0085\\u00a0\\u1680\\u2000-\\u200a\\u2028\\u2029\\u202f\\u205f\\u3000]*$/u.test(",
];

// -- Hostile repository fixture ----------------------------------------------

/**
 * A two-commit repository, a trap script that leaves a marker, and an
 * environment that ignores the runner's own git configuration.
 */
class Hostile {
  readonly root: string;
  readonly dir: string;
  readonly marker: string;
  readonly trap: string;
  readonly env: NodeJS.ProcessEnv;

  constructor() {
    this.root = tempDir();
    this.dir = path.join(this.root, "repo");
    this.marker = path.join(this.root, "trap-fired");
    this.trap = path.join(this.root, "trap.sh");
    this.env = { ...process.env, GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: "/dev/null" };
    for (const key of PROXY_VARIABLES) delete this.env[key];
    fs.writeFileSync(this.trap, `#!/bin/sh\ntouch '${this.marker}'\ncat "$1" 2>/dev/null\nexit 0\n`, { mode: 0o755 });
    fs.mkdirSync(this.dir);
    this.git("init", "-q", "-b", "main");
    this.write("code/packages/typescript/demo/BUILD", "npm test\n");
    this.write("code/packages/typescript/demo/ci.txt", "one\n");
    this.git("add", "-A");
    this.git("commit", "-qm", "base");
    this.git("branch", "base");
    this.write("code/packages/typescript/demo/BUILD", "npm test\nnpm run lint\n");
    this.write("code/packages/typescript/demo/ci.txt", "two\n");
    this.git("add", "-A");
    this.git("commit", "-qm", "change");
  }

  git(...args: string[]): string {
    return this.gitIn(this.dir, ...args);
  }

  gitIn(cwd: string, ...args: string[]): string {
    return execFileSync("git", [
      "-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", ...args,
    ], { cwd, env: this.env, encoding: "utf-8", stdio: ["ignore", "pipe", "pipe"] }).trim();
  }

  /** The negative control: an unhardened git. */
  plain(args: string[], extraEnv: NodeJS.ProcessEnv = {}): { out: string; ok: boolean } {
    const result = spawnSync("git", args, {
      cwd: this.dir, env: { ...this.env, ...extraEnv }, encoding: "utf-8", timeout: 30_000,
    });
    return { out: result.stdout ?? "", ok: result.status === 0 };
  }

  write(rel: string, body: string): void {
    const file = path.join(this.dir, rel);
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, body);
  }

  tripped(): boolean {
    if (!fs.existsSync(this.marker)) return false;
    fs.unlinkSync(this.marker);
    return true;
  }

  dropObject(oid: string): void {
    fs.unlinkSync(path.join(this.dir, ".git", "objects", oid.slice(0, 2), oid.slice(2)));
  }

  claimPartialClone(url: string): void {
    this.git("config", "core.repositoryformatversion", "1");
    this.git("config", "extensions.partialClone", "origin");
    this.git("config", "remote.origin.promisor", "true");
    this.git("config", "remote.origin.url", url);
  }

  /** Make ci.yml's last commit a shared (non-toolchain) edit. */
  ciEdit(): this {
    this.write(CI, "jobs:\n  build:\n    runs-on: ubuntu-latest\n");
    this.git("add", "-A");
    this.git("commit", "-qm", "ci");
    this.git("branch", "-f", "base");
    this.write(CI, "jobs:\n  build:\n    runs-on: ubuntu-24.04\n");
    this.git("add", "-A");
    this.git("commit", "-qm", "ci change");
    return this;
  }
}

function tempDir(): string {
  return fs.mkdtempSync(path.join(os.tmpdir(), "gitexec-test-"));
}

function plainSync(dir: string, ...args: string[]): void {
  execFileSync("git", args, {
    cwd: dir,
    env: { ...process.env, GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: "/dev/null" },
    stdio: "ignore",
  });
}

function restore(key: string, value: string | undefined): void {
  if (value === undefined) delete process.env[key];
  else process.env[key] = value;
}

/**
 * Run `body` with `vars` set in this process's environment (undefined
 * removes one), then put every one back. The redirect tests set what a
 * hostile caller would, and must not leak it into the next test.
 */
function withEnv<T>(vars: Record<string, string | undefined>, body: () => T): T {
  const saved = Object.keys(vars).map((key) => [key, process.env[key]] as const);
  for (const [key, value] of Object.entries(vars)) restore(key, value);
  try {
    return body();
  } finally {
    for (const [key, value] of saved) restore(key, value);
  }
}

/** gitEnv(root), which these tests expect to exist. */
function builtEnv(root: string): Record<string, string> {
  const env = gitEnv(root);
  if (env === undefined) throw new Error(`no git environment for ${root}`);
  return env;
}

/**
 * Start git exactly as capture() does (the git resolveGit trusts, the
 * environment gitEnv builds, standard input closed) but with `args` given
 * whole, plus `extraEnv`. The layer tests drop one piece of the hardening
 * at a time to show each piece holds by itself, so everything else must be
 * what the build tool really uses.
 */
function hardenedSpawn(
  cwd: string,
  args: readonly string[],
  extraEnv: NodeJS.ProcessEnv = {},
): SpawnSyncReturns<string> {
  const git = resolveGit(cwd, process.env.PATH ?? "");
  if (git === undefined) throw new Error("no trusted git on PATH");
  return spawnSync(git, [...args], {
    cwd, env: { ...builtEnv(cwd), ...extraEnv }, encoding: "utf-8", stdio: ["ignore", "pipe", "pipe"],
  });
}

function listFiles(dir: string): string[] {
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) =>
    entry.isDirectory() ? listFiles(path.join(dir, entry.name)) : [path.join(dir, entry.name)],
  );
}

function tsxCli(): string {
  return path.join(packageRoot, "node_modules", "tsx", "dist", "cli.mjs");
}

function allToolchains(): Set<string> {
  return unreadableCIWorkflowChange().toolchains;
}

/** Run fn with the proxy variables removed from this process. */
function withoutProxies<T>(fn: () => T): T {
  const saved = PROXY_VARIABLES.map((key) => [key, process.env[key]] as const);
  for (const key of PROXY_VARIABLES) delete process.env[key];
  try {
    return fn();
  } finally {
    for (const [key, value] of saved) restore(key, value);
  }
}

/**
 * The fail-closed fallback also answers "full rebuild", so a test that
 * checks only that answer cannot tell a read patch from an unreadable one.
 * This checks that the hardened git really read the edit's hunk.
 */
/**
 * Record `newTree` as the root tree of the commit whose tree is `oldTree`.
 * Git takes a commit's tree from .git/objects/info/commit-graph instead of
 * reading the commit object, and does not check the file's trailing
 * checksum when it loads it, so swapping the 20 bytes is enough.
 */
function forgeCommitGraphTree(h: Hostile, oldTree: string, newTree: string): void {
  const graph = path.join(h.dir, ".git", "objects", "info", "commit-graph");
  const data = fs.readFileSync(graph);
  const oldId = Buffer.from(oldTree, "hex");
  const newId = Buffer.from(newTree, "hex");
  expect([oldId.length, newId.length], "SHA-1 tree ids").toEqual([20, 20]);
  const at = data.indexOf(oldId);
  expect(at, "the tree is recorded").toBeGreaterThanOrEqual(0);
  expect(data.indexOf(oldId, at + 1), "the tree is recorded once").toBe(-1);
  newId.copy(data, at);
  // Git writes the file read-only. Root writes over that anyway; a CI
  // runner's user cannot, so make it writable first.
  fs.chmodSync(graph, 0o600);
  fs.writeFileSync(graph, data);
}

/** One hardening layer by itself: the hardened environment plus `extraEnv`. */
function layerOutput(h: Hostile, args: string[], extraEnv: NodeJS.ProcessEnv = {}): string {
  const result = hardenedSpawn(h.dir, args, extraEnv);
  expect(result.status, result.stderr).toBe(0);
  return result.stdout;
}

function expectReadCIEdit(h: Hostile, label: string): void {
  const patch = getFileDiff(h.dir, "base", CI);
  expect(patch, `${label}: the patch was unreadable`).not.toBeNull();
  expect(patch, label).toContain("+    runs-on: ubuntu-24.04\n");
  expect(analyzeCIWorkflowChanges(h.dir, "base").requiresFullRebuild, label).toBe(true);
}

// -- 3. Planted programs -----------------------------------------------------

describe("planted programs", () => {
  posixOnly("a patch diff runs no external diff or textconv", () => {
    const h = new Hostile();
    for (const key of ["diff.external", "diff.trap.textconv"]) {
      h.git("config", key, h.trap);
      h.write(".git/info/attributes", "* diff=trap\n");
      h.plain(["diff", "--unified=0", "base...HEAD", "--", "code/packages/typescript/demo/ci.txt"]);
      expect(h.tripped(), `negative control: ${key} did not fire`).toBe(true);
      const patch = getFileDiff(h.dir, "base", "code/packages/typescript/demo/ci.txt");
      expect(patch).toContain("+two");
      expect(h.tripped(), `the build tool's patch diff ran ${key}`).toBe(false);
      h.git("config", "--unset", key);
    }
  });

  posixOnly("the change list runs no fsmonitor", () => {
    const h = new Hostile();
    h.git("config", "core.fsmonitor", h.trap);
    h.plain(["diff", "--name-only"]);
    expect(h.tripped(), "negative control: core.fsmonitor did not fire").toBe(true);
    // runGit refuses a working-tree diff outright, so check the -c layer by
    // itself with the same arguments and environment.
    const layer = hardenedSpawn(h.dir, gitArgs("diff", "--name-only"));
    expect(layer.status).toBe(0);
    expect(h.tripped(), "the hardened arguments ran core.fsmonitor").toBe(false);
    expect(getChangedFiles(h.dir, "base")).toEqual([
      "code/packages/typescript/demo/BUILD",
      "code/packages/typescript/demo/ci.txt",
    ]);
    expect(h.tripped()).toBe(false);
  });

  posixOnly("no diff reads the working tree", () => {
    const h = new Hostile();
    h.git("commit", "--allow-empty", "-qm", "fix..thing");
    h.git("config", "filter.t.clean", h.trap);
    h.write(".git/info/attributes", "* filter=t\n");
    const stale = path.join(h.dir, "code/packages/typescript/demo/ci.txt");
    const makeStale = () => fs.utimesSync(stale, 1, 1);
    makeStale();
    h.plain(["diff", "--name-only"]);
    expect(h.tripped(), "negative control: filter.t.clean did not run").toBe(true);
    for (const shape of [["-G", "x", "HEAD", "--"], [":/fix..thing", "--"]]) {
      makeStale();
      h.plain(["diff", "--name-only", ...shape]);
      expect(h.tripped(), `negative control: ${shape.join(" ")} did not reach the work tree`).toBe(true);
    }
    for (const base of ["base", ":/fix..thing", "HEAD^{/fix..thing}", "-G", "--cached", "x..y",
      "--default=HEAD", "--all", "", "-", "--output=x"]) {
      for (const mergeBase of [true, false]) {
        makeStale();
        diffCommits(h.dir, base, "HEAD", ["--name-only"], { mergeBase });
        expect(h.tripped(), `diffCommits(${JSON.stringify(base)}) ran the clean filter`).toBe(false);
      }
    }
    for (const optionLike of ["-G", "--default=HEAD", "--all", "--output=x"]) {
      expect(diffCommits(h.dir, optionLike, "HEAD", ["--name-only"]).ok).toBe(false);
    }
    expect(fs.existsSync(path.join(h.dir, "x"))).toBe(false);
    const result = diffCommits(h.dir, "base", "HEAD", ["--name-only"]);
    expect(result.ok).toBe(true);
    expect(result.stdout.toString("utf-8")).toContain("ci.txt");
  });
});

// -- 4. No fetch ---------------------------------------------------------------

/** Makes h a partial clone whose upload-pack is the trap, drops one tree, and returns its id. */
function partialCloneWithTrappedUploadPack(h: Hostile): string {
  const tree = h.git("rev-parse", "HEAD:code/packages/typescript/demo");
  h.claimPartialClone(h.dir);
  h.git("config", "remote.origin.uploadpack", h.trap);
  h.git("config", "protocol.file.allow", "always");
  h.dropObject(tree);
  h.plain(["diff", "--name-only", "base...HEAD", "--"]);
  expect(h.tripped(), "negative control: a plain diff did not lazy-fetch").toBe(true);
  return tree;
}

describe("no fetch", () => {
  posixOnly("no lazy fetch runs upload-pack", () => {
    const h = new Hostile();
    const tree = partialCloneWithTrappedUploadPack(h);
    expect(getChangedFiles(h.dir, "base")).toEqual([]);
    expect(h.tripped(), "the build tool's git lazy-fetched, running upload-pack").toBe(false);
    const result = diffCommits(h.dir, "base", "HEAD", ["--name-only"]);
    expect(result.ok).toBe(false);
    expect(failedOnMissing(result.stderr, tree), result.stderr).toBe(true);
    expect(h.tripped()).toBe(false);
  });

  posixOnly("each fetch layer holds on its own", () => {
    const h = new Hostile();
    const tree = partialCloneWithTrappedUploadPack(h);
    const diff = (overrides: Record<string, string>): [SpawnSyncReturns<string>, boolean] => {
      const result = hardenedSpawn(h.dir, gitArgs("diff", "--name-only", "base", "HEAD", "--"), overrides);
      return [result, h.tripped()];
    };
    // Control: with both layers off, the rest of the hardening does not stop
    // the fetch. So a refusal below is that one layer's own.
    const [, controlTripped] = diff({ GIT_NO_LAZY_FETCH: "0", GIT_ALLOW_PROTOCOL: "file" });
    expect(controlTripped, "control: the hardened git with both layers off did not fetch").toBe(true);
    const layers: Array<[string, string, string, string]> = [
      ["GIT_NO_LAZY_FETCH", "GIT_ALLOW_PROTOCOL", "file", "lazy fetching disabled"],
      ["GIT_ALLOW_PROTOCOL", "GIT_NO_LAZY_FETCH", "0", "not allowed"],
    ];
    for (const [kept, dropped, value, reason] of layers) {
      const [result, tripped] = diff({ [dropped]: value });
      const stderr = String(result.stderr);
      if (kept === "GIT_NO_LAZY_FETCH" && tripped && !stderr.includes(reason)) {
        // A git without GIT_NO_LAZY_FETCH (before 2.44, unless backported)
        // fetches: only the protocol layer protects it, which the next pass
        // checks. Say so rather than pass quietly.
        console.warn("this git ignores GIT_NO_LAZY_FETCH");
        continue;
      }
      expect(result.status, `${kept} alone: git succeeded`).not.toBe(0);
      expect(tripped, `${kept} alone did not stop upload-pack`).toBe(false);
      // Gits from 2.56 refuse under GIT_NO_LAZY_FETCH without a word and name
      // only the missing object.
      expect(
        stderr.includes(reason) || (kept === "GIT_NO_LAZY_FETCH" && stderr.includes(tree)),
        `${kept} alone failed for another reason: ${stderr}`,
      ).toBe(true);
    }
  });

  posixOnly("makes no https request", async () => {
    const h = new Hostile();
    let connections = 0;
    const server = net.createServer((socket) => {
      connections += 1;
      socket.destroy();
    });
    await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
    try {
      const port = (server.address() as net.AddressInfo).port;
      const victim = path.join(h.root, "victim");
      fs.writeFileSync(victim, "victim-original");
      const blob = h.git("rev-parse", "base:code/packages/typescript/demo/ci.txt");
      h.claimPartialClone(`https://127.0.0.1:${port}/repo`);
      h.git("config", "http.cookieFile", victim);
      h.git("config", "http.saveCookies", "true");
      h.git("config", "http.sslVerify", "false");
      h.dropObject(blob);
      // The control runs asynchronously so this process can accept the
      // connection while git waits on it.
      await promisify(execFile)("git", [
        "diff", "--unified=0", "base...HEAD", "--", "code/packages/typescript/demo/ci.txt",
      ], {
        cwd: h.dir, env: { ...h.env, GIT_ALLOW_PROTOCOL: "https", GIT_TERMINAL_PROMPT: "0" }, timeout: 30_000,
      }).catch(() => undefined);
      await new Promise((resolve) => setTimeout(resolve, 300));
      expect(connections, "negative control: a plain diff did not try to fetch over https").toBeGreaterThan(0);
      connections = 0;
      // The build tool's git runs synchronously: a connection would wait in
      // the listen backlog, git would wait on it, and the timeout ends both.
      const patch = withoutProxies(() =>
        getFileDiff(h.dir, "base", "code/packages/typescript/demo/ci.txt", 5_000),
      );
      expect(patch).toBeNull();
      await new Promise((resolve) => setTimeout(resolve, 300));
      expect(connections, "the build tool's git made an https connection").toBe(0);
      expect(fs.readFileSync(victim, "utf-8")).toBe("victim-original");
    } finally {
      await new Promise((resolve) => server.close(resolve));
    }
  });
});

// -- 5. Submodules -------------------------------------------------------------

describe("submodules", () => {
  posixOnly("a submodule diff starts no unhardened child", () => {
    const h = new Hostile();
    const sub = path.join(h.root, "sub");
    fs.mkdirSync(sub);
    h.gitIn(sub, "init", "-q", "-b", "main");
    fs.writeFileSync(path.join(sub, "f.txt"), "a\n");
    h.gitIn(sub, "add", "-A");
    h.gitIn(sub, "commit", "-qm", "a");
    h.git("-c", "protocol.file.allow=always", "submodule", "add", "-q", sub, "vendored");
    h.git("commit", "-qm", "add submodule");
    h.git("branch", "-f", "base");
    const vendored = path.join(h.dir, "vendored");
    fs.writeFileSync(path.join(vendored, "f.txt"), "b\n");
    h.gitIn(vendored, "commit", "-qam", "change inside");
    h.git("commit", "-qam", "bump submodule");
    h.git("config", "diff.submodule", "diff");
    h.gitIn(vendored, "config", "diff.external", h.trap);
    h.plain(["diff", "--no-ext-diff", "base...HEAD", "--", "vendored"]);
    expect(h.tripped(), "negative control: the submodule child diff did not run diff.external").toBe(true);
    expect(getFileDiff(h.dir, "base", "vendored")).not.toBeNull();
    expect(h.tripped(), "the build tool's diff started an unhardened submodule child diff").toBe(false);
    // Each of the two layers keeps the child diff from starting by itself.
    const full = gitArgs("diff", "base", "HEAD", "--", "vendored");
    const withoutConfig = full.filter((_, i) => !(
      (full[i] === "-c" && full[i + 1] === "diff.submodule=short") ||
      (full[i] === "diff.submodule=short" && full[i - 1] === "-c")));
    const withoutOption = full.filter((arg) => arg !== "--submodule=short");
    for (const [label, args] of [["-c diff.submodule=short", withoutConfig], ["--submodule=short", withoutOption]] as const) {
      expect(args.length, label).toBeLessThan(full.length);
      const result = hardenedSpawn(h.dir, args);
      // A git that failed to start would also leave the trap unfired.
      expect(result.status, `without ${label}`).toBe(0);
      expect(h.tripped(), `without ${label}`).toBe(false);
    }
    // Control: with both layers dropped, the same spawn (same resolved git,
    // same built environment) does start the child diff, so the checks
    // above test the layers and not a git that could not run.
    const withoutBoth = withoutConfig.filter((arg) => arg !== "--submodule=short");
    expect(withoutBoth.length).toBe(full.length - 3);
    expect(hardenedSpawn(h.dir, withoutBoth).status).toBe(0);
    expect(h.tripped(), "negative control: no layer, yet the child diff did not run").toBe(true);
  });
});

// -- 6. Fail closed --------------------------------------------------------------

describe("fail closed", () => {
  it("an unreadable ci.yml patch forces a full rebuild", () => {
    const notARepo = tempDir();
    expect(getFileDiff(notARepo, "base", CI)).toBeNull();
    const change = analyzeCIWorkflowChanges(notARepo, "base");
    expect(change.requiresFullRebuild).toBe(true);
    expect(change.toolchains).toEqual(allToolchains());
    expect(allToolchains().size).toBeGreaterThan(10);
  });

  it("a shared ci.yml edit needs a full rebuild in a clean repo", () => {
    const h = new Hostile().ciEdit();
    expectReadCIEdit(h, "clean repo");
  });

  posixOnly("color config cannot hide ci.yml lines", () => {
    const h = new Hostile().ciEdit();
    for (const key of ["color.diff", "color.ui"]) {
      h.git("config", key, "always");
      const { out } = h.plain(["diff", "--unified=0", "base...HEAD", "--", CI]);
      expect(out, `negative control: ${key} did not color`).toContain("\x1b[");
      expectReadCIEdit(h, key);
      h.git("config", "--unset", key);
    }
  });

  it("inter-hunk context cannot fuse ci.yml hunks", () => {
    // diff.interHunkContext fuses nearby hunks even under --unified=0, and
    // the unchanged lines between them become context. A setup-python bump
    // and a shared "run:" edit two lines below then read as one python-only
    // hunk, and ci.yml no longer forces a full rebuild.
    const h = new Hostile().ciEdit();
    const steps = (version: string, run: string): string =>
      "jobs:\n  a:\n    steps:\n" +
      `      - uses: actions/setup-python@${version}\n` +
      "        name: x\n" +
      `        run: ${run}\n`;
    h.write(CI, steps("v5", "echo hi"));
    h.git("commit", "-qam", "ci base");
    h.git("branch", "-f", "base");
    h.write(CI, steps("v6", "./evil.sh"));
    h.git("commit", "-qam", "ci edit");
    expect(analyzeCIWorkflowChanges(h.dir, "base").requiresFullRebuild).toBe(true);
    h.git("config", "diff.interHunkContext", "5");
    const { out: fused } = h.plain(["diff", "--unified=0", "base...HEAD", "--", CI]);
    expect(fused.split("\n@@ ").length - 1, `negative control: no fusion\n${fused}`).toBe(1);
    expect(analyzeCIWorkflowPatch(fused).requiresFullRebuild, "negative control").toBe(false);
    const patch = getFileDiff(h.dir, "base", CI);
    expect(patch).not.toBeNull();
    expect((patch ?? "").split("\n@@ ").length - 1, patch ?? "").toBe(2);
    expect(analyzeCIWorkflowChanges(h.dir, "base").requiresFullRebuild).toBe(true);
  });

  it("a forged commit-graph cannot swap a commit's tree", () => {
    // A planted commit-graph that records the base's tree for HEAD makes the
    // diff between the two commit ids (the only diff shape diffCommits
    // runs) list nothing, while git exits 0.
    const h = new Hostile().ciEdit();
    const [baseId, headId] = [h.git("rev-parse", "base"), h.git("rev-parse", "HEAD")];
    const [headTree, baseTree] = [h.git("rev-parse", "HEAD^{tree}"), h.git("rev-parse", "base^{tree}")];
    h.git("commit-graph", "write", "--reachable");
    forgeCommitGraphTree(h, headTree, baseTree);
    const { out, ok } = h.plain(["diff", "--name-only", baseId, headId, "--"]);
    expect(ok && out === "", `negative control: ${out}`).toBe(true);
    expect(getChangedFiles(h.dir, "base")).toEqual([CI]);
    expectReadCIEdit(h, "forged commit-graph");
    // Each layer is needed. Without the -c setting the graph is on by
    // default; an inherited GIT_TEST_COMMIT_GRAPH=1 that won over the
    // environment override would make git ignore core.commitGraph=false.
    const full = gitArgs("diff", "--name-only", baseId, headId, "--");
    const at = full.indexOf("core.commitGraph=false");
    expect(at).toBeGreaterThan(0);
    const withoutConfig = [...full.slice(0, at - 1), ...full.slice(at + 1)];
    expect(layerOutput(h, withoutConfig), "without core.commitGraph=false").toBe("");
    expect(layerOutput(h, full, { GIT_TEST_COMMIT_GRAPH: "1" }), "GIT_TEST_COMMIT_GRAPH=1").toBe("");
    expect(layerOutput(h, full)).toBe(`${CI}\n`);
    // The build tool's own override wins over an inherited value.
    const saved = process.env.GIT_TEST_COMMIT_GRAPH;
    process.env.GIT_TEST_COMMIT_GRAPH = "1";
    try {
      expect(getChangedFiles(h.dir, "base")).toEqual([CI]);
    } finally {
      restore("GIT_TEST_COMMIT_GRAPH", saved);
    }
  });

  it("grafts cannot hide committed changes", () => {
    // .git/info/grafts rewrites a commit's parents for rev-parse, merge-base
    // and diff alike. Giving the base the branch's first commit as a parent
    // moves the merge base forward, and the three-dot diff drops that
    // commit's changes (ci.yml included) while exiting 0.
    //
    //   honest:  P <- base <- X <- HEAD        grafted:  P <- X <- base
    //                                                         ^-- HEAD
    //
    // X also gets base's old parent P, or base and X would be each other's
    // ancestors. Git walks such a cycle by commit date, so the control would
    // pass or fail with the second the commits happened to land in (it did on
    // Windows CI, where the commits share a timestamp).
    const h = new Hostile().ciEdit();
    const other = "code/packages/typescript/other/x.txt";
    h.write(other, "x\n");
    h.git("add", "-A");
    h.git("commit", "-qm", "second package");
    const [base, x, parent] = ["base", "HEAD~1", "base~1"].map((rev) => h.git("rev-parse", rev));
    h.write(".git/info/grafts", `${base} ${x}\n${x} ${parent}\n`);
    const { out, ok } = h.plain(["diff", "--name-only", "base...HEAD", "--"]);
    expect(ok, "negative control").toBe(true);
    expect(out, "negative control").toBe(`${other}\n`);
    expect(getChangedFiles(h.dir, "base")).toEqual([CI, other]);
    expect(analyzeCIWorkflowChanges(h.dir, "base").requiresFullRebuild).toBe(true);
  });

  posixOnly("a binary attribute cannot hide ci.yml lines", () => {
    const h = new Hostile().ciEdit();
    const cases: Array<[string, string[] | null]> = [
      [`${CI} -diff\n`, null],
      [`${CI} diff=bin\n`, ["diff.bin.binary", "true"]],
    ];
    for (const [attributes, config] of cases) {
      h.write(".git/info/attributes", attributes);
      if (config) h.git("config", ...config);
      const { out } = h.plain(["diff", "--unified=0", "base...HEAD", "--", CI]);
      expect(out, `negative control: ${attributes}`).toContain("Binary files");
      expectReadCIEdit(h, attributes);
    }
  });

  posixOnly("a relocated work tree cannot empty answers", () => {
    const h = new Hostile().ciEdit();
    h.git("config", "core.worktree", path.dirname(h.dir));
    h.git("config", "diff.relative", "true");
    const { out, ok } = h.plain(["diff", "--name-only", "base...HEAD", "--"]);
    expect(ok && out === "", "negative control").toBe(true);
    expect(getChangedFiles(h.dir, "base")).toEqual([CI]);
    expectReadCIEdit(h, "relocated work tree");
    // Each of the two layers keeps the answer whole by itself.
    for (const dropped of ["--work-tree=.", "--no-relative"]) {
      const args = gitArgs("diff", "--name-only", "base", "HEAD", "--").filter((arg) => arg !== dropped);
      const result = hardenedSpawn(h.dir, args);
      expect(result.status, `without ${dropped}`).toBe(0);
      expect(result.stdout, `without ${dropped}`).toBe(`${CI}\n`);
    }
  });

  it("tells a readable patch from a header without a hunk", () => {
    expect(isReadablePatch("")).toBe(true);
    expect(isReadablePatch("diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\n")).toBe(true);
    expect(isReadablePatch("diff --git a/x b/x\nBinary files a/x and b/x differ\n")).toBe(false);
    expect(isReadablePatch("diff --git a/x b/x\nold mode 100644\nnew mode 100755\n")).toBe(false);
  });

  it("an empty patch for a listed ci.yml forces a full rebuild", () => {
    // The CLI asks only after git listed ci.yml as changed, so an empty patch
    // here means the read went wrong, not that nothing changed. A repo whose
    // ci.yml did not change gives git's empty answer for real.
    const h = new Hostile();
    expect(getFileDiff(h.dir, "base", CI)).toBe("");
    const change = analyzeCIWorkflowChanges(h.dir, "base");
    expect(change.requiresFullRebuild).toBe(true);
    expect(change.toolchains).toEqual(allToolchains());
  });

  posixOnly("a mode-only ci.yml change forces a full rebuild", () => {
    const h = new Hostile().ciEdit();
    h.git("branch", "-f", "base");
    h.git("update-index", "--chmod=+x", CI);
    h.git("commit", "-qm", "mode only");
    expect(getFileDiff(h.dir, "base", CI)).toBeNull();
    const change = analyzeCIWorkflowChanges(h.dir, "base");
    expect(change.requiresFullRebuild).toBe(true);
    expect(change.toolchains).toEqual(allToolchains());
  });

  it("a missing ci.yml blob forces a full rebuild", () => {
    const h = new Hostile().ciEdit();
    const blob = h.git("rev-parse", `HEAD:${CI}`);
    h.claimPartialClone(h.dir);
    h.dropObject(blob);
    expect(getChangedFiles(h.dir, "base")).toContain(CI);
    expect(getFileDiff(h.dir, "base", CI)).toBeNull();
    expect(analyzeCIWorkflowChanges(h.dir, "base").requiresFullRebuild).toBe(true);
  });

  posixOnly("a blocked step ends diffCommits at once", () => {
    const h = new Hostile();
    const fifo = path.join(h.root, "include.fifo");
    execFileSync("mkfifo", [fifo]);
    h.git("config", "include.path", fifo);
    const started = Date.now();
    const result = diffCommits(h.dir, "base", "HEAD", ["--name-only"], { timeoutMs: 500 });
    expect(result.ok).toBe(false);
    expect(result.timedOut).toBe(true);
    expect(Date.now() - started).toBeLessThan(1_400);
  });

  posixOnly("a blocking config include times out to a full rebuild", () => {
    const h = new Hostile().ciEdit();
    const fifo = path.join(h.root, "include.fifo");
    execFileSync("mkfifo", [fifo]);
    h.git("config", "include.path", fifo);
    const started = Date.now();
    const change = analyzeCIWorkflowChanges(h.dir, "base", 1_000);
    expect(change.requiresFullRebuild).toBe(true);
    expect(change.toolchains).toEqual(allToolchains());
    // One timeout in all: no later step or two-dot retry waits again.
    expect(Date.now() - started).toBeLessThan(1_900);
    // The change list fails the same way, once.
    const listStarted = Date.now();
    expect(getChangedFiles(h.dir, "base", 1_000)).toEqual([]);
    expect(Date.now() - listStarted).toBeLessThan(1_900);
  });

  it("a shared ci.yml edit alone plans every package", () => {
    const h = new Hostile().ciEdit();
    const plan = path.join(h.root, "plan.json");
    const result = spawnSync(process.execPath, [
      tsxCli(), path.join(packageRoot, "src", "index.ts"),
      "--root", h.dir, "--diff-base", "base", "--emit-plan", "--plan-file", plan,
      // Keep the tsx child out of this run's coverage report (see plan.test.ts).
    ], { encoding: "utf-8", env: { ...process.env, NODE_V8_COVERAGE: "" }, timeout: 60_000 });
    expect(result.error).toBeUndefined();
    expect(result.status, result.stderr).toBe(0);
    const emitted = JSON.parse(fs.readFileSync(plan, "utf-8"));
    expect(emitted.force).toBe(true);
    expect(emitted.affected_packages).toBeNull();
  }, 90_000);
});
