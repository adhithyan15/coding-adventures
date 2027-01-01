import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { execFileSync, spawn, spawnSync } from "node:child_process";
import * as fs from "node:fs";
import * as path from "node:path";
import { pathToFileURL } from "node:url";
import {
  DIFF_ARGS,
  GLOBAL_ARGS,
  HARDENED_ENV,
  diffCommits,
  gitArgs,
  gitEnv,
  runGit,
} from "../src/gitexec.js";
import {
  packageRoot,
  posixOnly,
  Hostile,
  tempDir,
  plainSync,
  restore,
  withEnv,
  builtEnv,
  tsxCli,
} from "./gitexec-fixtures.js";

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
