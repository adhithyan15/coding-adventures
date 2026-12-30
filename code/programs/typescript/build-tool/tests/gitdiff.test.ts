import { afterAll, describe, expect, it } from "@coding-adventures/test-bootstrap";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { execFileSync } from "node:child_process";

import {
  getChangedFiles,
  mapFilesToPackages,
  parseNulPaths,
} from "../src/gitdiff.js";
import { GlobPatternError } from "../src/glob-match.js";

// Helper: create a tiny git repo on disk with a couple of commits so that
// `git diff` actually has something to talk about.  We return the repo
// root path; the caller is responsible for cleaning it up.
function makeRepo(): string {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "gitdiff-test-"));
  execFileSync("git", ["init", "-q", "-b", "main"], { cwd: root });
  execFileSync("git", ["config", "user.email", "a@b"], { cwd: root });
  execFileSync("git", ["config", "user.name", "x"], { cwd: root });
  execFileSync("git", ["config", "core.autocrlf", "false"], { cwd: root });
  fs.writeFileSync(path.join(root, "base.txt"), "base\n");
  execFileSync("git", ["add", "base.txt"], { cwd: root });
  execFileSync("git", ["commit", "-q", "-m", "base"], { cwd: root });
  // Tag the base commit so we have a stable ref to diff against.
  execFileSync("git", ["tag", "base"], { cwd: root });
  fs.writeFileSync(path.join(root, "changed.txt"), "changed\n");
  fs.mkdirSync(path.join(root, "code/packages/python/foo/src"), { recursive: true });
  fs.writeFileSync(path.join(root, "code/packages/python/foo/src/gates.py"), "x = 1\n");
  fs.writeFileSync(path.join(root, "code/packages/python/foo/README.md"), "# foo\n");
  execFileSync("git", ["add", "-A"], { cwd: root });
  execFileSync("git", ["commit", "-q", "-m", "changes"], { cwd: root });
  return root;
}

describe("getChangedFiles", () => {
  it("lists files changed between base and HEAD via three-dot diff", () => {
    const root = makeRepo();
    try {
      const files = getChangedFiles(root, "base");
      expect(files).toContain("changed.txt");
      expect(files).toContain("code/packages/python/foo/src/gates.py");
      expect(files).toContain("code/packages/python/foo/README.md");
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  });

  it("returns [] when the diff base does not exist (both attempts fail)", () => {
    const root = makeRepo();
    try {
      expect(getChangedFiles(root, "definitely-not-a-ref-here")).toEqual([]);
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  });

  it("returns [] when the repo root is not a git repo", () => {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "gitdiff-test-"));
    try {
      expect(getChangedFiles(tmp, "origin/main")).toEqual([]);
    } finally {
      fs.rmSync(tmp, { recursive: true, force: true });
    }
  });
});

// Raw paths from git (issue #20999).
//
// The repository is described as a `git fast-import` stream. The odd paths are
// C-quoted inside the stream, so they live only in git's object database and
// never have to exist on disk (NTFS cannot hold a newline or a double quote).
//
//   commit 1:  mover-src/src/moved.py
//   commit 2:  + umlaut/src/<u-umlaut>.py
//              + newline/src/line<LF>break.py
//              + quoted/src/q"u\o.py
//              mover-src/src/moved.py  ->  mover-dst/src/moved.py
const ODD_PATHS_STREAM = String.raw`commit refs/heads/main
committer t <t@example.invalid> 0 +0000
data 4
base
M 100644 inline code/packages/python/mover-src/src/moved.py
data 2
x

commit refs/heads/main
committer t <t@example.invalid> 1 +0000
data 6
change
M 100644 inline "code/packages/python/umlaut/src/\303\274.py"
data 2
x

M 100644 inline "code/packages/python/newline/src/line\nbreak.py"
data 2
x

M 100644 inline "code/packages/python/quoted/src/q\"u\\o.py"
data 2
x

D code/packages/python/mover-src/src/moved.py
M 100644 inline code/packages/python/mover-dst/src/moved.py
data 2
x

`;

const ODD_PACKAGES = ["umlaut", "newline", "quoted", "mover-src", "mover-dst"];

function makeOddPathsRepo(): string {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "gitdiff-odd-"));
  for (const args of [
    ["init", "-q"],
    ["symbolic-ref", "HEAD", "refs/heads/main"],
    // Let git store names Windows could not check out.
    ["config", "core.protectNTFS", "false"],
    // Git's default, pinned so a developer's own config cannot hide the bug.
    ["config", "core.quotePath", "true"],
  ]) {
    execFileSync("git", args, { cwd: root });
  }
  // A CRLF checkout of this file must not leak into the stream.
  execFileSync("git", ["fast-import", "--quiet"], {
    cwd: root,
    input: ODD_PATHS_STREAM.replace(/\r\n/g, "\n"),
  });
  // Files named like the revisions must not make git refuse to answer.
  for (const decoy of ["HEAD~1", "HEAD~1...HEAD", "HEAD~1..HEAD"]) {
    fs.writeFileSync(path.join(root, decoy), "");
  }
  return root;
}

describe("getChangedFiles with unusual path bytes", () => {
  it("still selects the packages that own non-ASCII, newline and quoted paths", () => {
    const root = makeOddPathsRepo();
    try {
      const changed = getChangedFiles(root, "HEAD~1");

      expect([...changed].sort()).toEqual(
        [
          "code/packages/python/mover-dst/src/moved.py",
          "code/packages/python/mover-src/src/moved.py",
          "code/packages/python/newline/src/line\nbreak.py",
          'code/packages/python/quoted/src/q"u\\o.py',
          "code/packages/python/umlaut/src/ü.py",
        ].sort(),
      );
      const packagePaths = new Map(
        ODD_PACKAGES.map((name) => [
          name,
          path.join(root, "code", "packages", "python", name),
        ]),
      );
      expect(mapFilesToPackages(changed, packagePaths, root)).toEqual(
        new Set(ODD_PACKAGES),
      );
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  });

  it("treats truncated git output as a failed diff", () => {
    expect(parseNulPaths("a/x.ts\0b/y")).toEqual([]);
    expect(parseNulPaths("")).toEqual([]);
    expect(parseNulPaths("a/x.ts\0b/y.ts\0")).toEqual(["a/x.ts", "b/y.ts"]);
  });

  it("passes the diff base to git as one argument, never through a shell", () => {
    const root = makeOddPathsRepo();
    try {
      expect(getChangedFiles(root, "HEAD~1; git init injected #")).toEqual([]);
      expect(fs.existsSync(path.join(root, "injected"))).toBe(false);
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  });
});

describe("mapFilesToPackages", () => {
  // Common setup used by the variants below.
  const repoRoot = fs.mkdtempSync(path.join(os.tmpdir(), "gitdiff-map-test-"));
  const pkgPaths = new Map([
    ["python/foo", path.join(repoRoot, "code", "packages", "python", "foo")],
    ["python/bar", path.join(repoRoot, "code", "packages", "python", "bar")],
  ]);

  afterAll(() => {
    fs.rmSync(repoRoot, { recursive: true, force: true });
  });

  it("maps a file under a package directory to that package", () => {
    const out = mapFilesToPackages(
      ["code/packages/python/foo/src/gates.py"],
      pkgPaths,
      repoRoot,
    );
    expect(out).toEqual(new Set(["python/foo"]));
  });

  it("ignores files that aren't under any package", () => {
    expect(mapFilesToPackages(["README.md"], pkgPaths, repoRoot).size).toBe(0);
  });

  it("handles a file equal to the package path (no trailing slash)", () => {
    // Equality-only branch on line 155.
    const out = mapFilesToPackages(
      ["code/packages/python/foo"],
      pkgPaths,
      repoRoot,
    );
    expect(out).toEqual(new Set(["python/foo"]));
  });

  it("applies declared-srcs filter and rejects non-matching files", () => {
    const declared = new Map([["python/foo", ["src/**/*.py"]]]);
    const out = mapFilesToPackages(
      ["code/packages/python/foo/README.md"],
      pkgPaths,
      repoRoot,
      declared,
    );
    expect(out.size).toBe(0); // README doesn't match `src/**/*.py`.
  });

  it("accepts matching files when declared srcs are present", () => {
    const declared = new Map([["python/foo", ["src/**/*.py"]]]);
    const out = mapFilesToPackages(
      ["code/packages/python/foo/src/gates.py"],
      pkgPaths,
      repoRoot,
      declared,
    );
    expect(out).toEqual(new Set(["python/foo"]));
  });

  it("treats BUILD files as always-counted regardless of declared srcs", () => {
    const declared = new Map([["python/foo", ["src/**/*.py"]]]);
    for (const buildName of ["BUILD", "BUILD_mac", "BUILD_linux", "BUILD_windows", "BUILD_mac_and_linux"]) {
      const out = mapFilesToPackages(
        [`code/packages/python/foo/${buildName}`],
        pkgPaths,
        repoRoot,
        declared,
      );
      expect(out).toEqual(new Set(["python/foo"]));
    }
  });

  it("respects empty declaredSrcs (falls through to default behaviour)", () => {
    // patterns?.length === 0 → skips the strict check, defaults to under-path inclusion.
    const declared = new Map([["python/foo", [] as string[]]]);
    const out = mapFilesToPackages(
      ["code/packages/python/foo/anything.txt"],
      pkgPaths,
      repoRoot,
      declared,
    );
    expect(out).toEqual(new Set(["python/foo"]));
  });

  it.each([
    ["an earlier matching pattern", ["src/gates.py", "[z-a].py"], ["code/packages/python/foo/src/gates.py"]],
    ["an empty changed-file list", ["[z-a].py"], []],
    ["the BUILD-file shortcut", ["[z-a].py"], ["code/packages/python/foo/BUILD"]],
  ] as const)(
    "validates every declared pattern before %s can short-circuit",
    (_label, patterns, changedFiles) => {
      expect(() =>
        mapFilesToPackages(
          [...changedFiles],
          pkgPaths,
          repoRoot,
          new Map([["python/foo", [...patterns]]]),
        ),
      ).toThrow(GlobPatternError);
    },
  );
});
