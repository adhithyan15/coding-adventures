import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { spawnSync } from "node:child_process";
import * as fs from "node:fs";
import * as path from "node:path";
import {
  diffCommits,
  controlledBy,
  resolveGit,
  runGit,
  sharesDirWith,
  walksOutside,
} from "../src/gitexec.js";
import { packageRoot, posixOnly, Hostile, tempDir, restore } from "./gitexec-fixtures.js";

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
