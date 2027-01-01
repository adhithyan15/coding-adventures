// Tests for the CLI's behaviour (`runDocShardCli`) and its process boundary.
//
// Every test runs the CLI against a THROWAWAY repository root that holds a
// copy of one registered document's shard directory, never against the real
// checkout, because `--shard` and `--unshard` write. Each check the CLI makes
// has a negative control here: the broken input is built, and the test proves
// the check fails on it with the message a reader can act on.

import { spawnSync } from "node:child_process";
import { appendFileSync, mkdirSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { basename, dirname, join, resolve, win32 } from "node:path";
import { fileURLToPath } from "node:url";
import { afterAll, describe, expect, it } from "@coding-adventures/test-bootstrap";
import { BACKLOG_PATH, backlogIdForSubject } from "../src/backlog.js";
import { parseDocShardCommand } from "../src/cli-builder.js";
import { defaultRepoRoot } from "../src/cli.js";
import { headingDigest } from "../src/doc-shard.js";
import { nodeDocShardFiles as files } from "../src/node-files.js";
import {
  assertResolvedDocumentParent,
  nextBacklogId,
  runDocShardCli,
  safeDocumentPath,
  scopeForPlan,
  unshardDocContents,
} from "../src/operations.js";
import { DOC_SHARD_PLANS } from "../src/plans.js";
import { captureSink, copyShardDirectory, recordingFiles, tempRoot } from "./support.js";

const REAL_ROOT = defaultRepoRoot();
const STORE = "code/packages/go/storage-lsm-run-store/CHANGELOG.md";
const STORE_PLAN = DOC_SHARD_PLANS.find((plan) => plan.path === STORE)!;
const isWindows = process.platform === "win32";
const PACKAGE_DIR = resolve(dirname(fileURLToPath(import.meta.url)), "..");

describe("resolved document parent containment", () => {
  it("accepts canonical in-checkout parents and refuses paths across roots", () => {
    for (const inside of ["", "docs/language", "..notes"]) {
      expect(() => assertResolvedDocumentParent(inside, STORE)).not.toThrow();
    }
    for (const outside of [
      win32.relative("C:/checkout", "D:/documents"),
      win32.relative("//server/project/checkout", "//server/other/docs"),
      win32.relative("C:/checkout", "C:/documents"),
      "..",
      "../docs",
    ]) {
      expect(() => assertResolvedDocumentParent(outside, STORE)).toThrow(/resolves outside the repository root/);
    }
  });
});

const roots: Array<() => void> = [];
afterAll(() => {
  for (const cleanup of roots) cleanup();
});

/** A throwaway repository root holding a copy of the Store changelog's shards. */
function storeRoot(): { root: string; directory: string } {
  const { root, cleanup } = tempRoot("doc-shard-cli-");
  roots.push(cleanup);
  const directory = copyShardDirectory(REAL_ROOT, root, STORE);
  return { root, directory };
}

/** Run the CLI with captured output. */
function run(args: readonly string[], root: string, port = files, plans = DOC_SHARD_PLANS) {
  const stdout = captureSink();
  const stderr = captureSink();
  const code = runDocShardCli({ args, parseCommand: parseDocShardCommand, root, plans, files: port, stdout, stderr });
  return { code, stdout: stdout.text(), stderr: stderr.text() };
}

describe("usage", () => {
  const { root } = storeRoot();
  const usageCases: ReadonlyArray<readonly string[]> = [
    [],
    ["--frobnicate"],
    ["--check=README.md"],
    ["--shard", ""],
    ["--unshard", ""],
    ["--check", ""],
    ["--backlog-id", ""],
    ["--shard"],
    ["--unshard", "a", "b"],
    ["--check", STORE, "extra"],
    ["--backlog-id"],
  ];
  for (const args of usageCases) {
    it(`exits 2 with the usage line for ${JSON.stringify(args)}`, () => {
      const result = run(args, root);
      expect(result.code).toBe(2);
      expect(result.stderr).toMatch(/^usage: doc-shard-cli/);
    });
  }

  it("refuses a path that is not a registered document, listing the known ones", () => {
    const result = run(["--check", "README.md"], root);
    expect(result.code).toBe(2);
    expect(result.stderr).toMatch(/'README\.md' is not a sharded document\. Known: /);
  });

  it("uses a flag-like operand as data instead of a second option", () => {
    const result = run(["--check", "--shard"], root);
    expect(result.code).toBe(2);
    expect(result.stderr).toMatch(/'--shard' is not a sharded document/);
    expect(parseDocShardCommand(["--backlog-id", "--help"])).toEqual({
      mode: "backlog-id",
      operand: "--help",
    });
  });

  it("accepts a Windows-separated spelling of a registered path", () => {
    expect(run(["--check", STORE.replaceAll("/", "\\")], root).code).toBe(0);
  });
});

describe("--check", () => {
  it("passes a clean copy of a registered document", () => {
    const { root } = storeRoot();
    const result = run(["--check", STORE], root);
    expect(result).toEqual({ code: 0, stdout: "", stderr: "" });
  });

  it("fails when the shard directory is missing (negative control)", () => {
    const { root, directory } = storeRoot();
    rmSync(directory, { recursive: true });
    const result = run(["--check", STORE], root);
    expect(result.code).toBe(1);
    expect(result.stderr).toMatch(/CHANGELOG\.d is missing/);
  });

  it("fails on a shard holding two entries (negative control)", () => {
    const { root, directory } = storeRoot();
    const name = readdirSync(directory).find((entry) => entry !== "_meta.md")!;
    appendFileSync(join(directory, name), "- A second entry smuggled into one shard.\n");
    const result = run(["--check", STORE], root);
    expect(result.code).toBe(1);
    expect(result.stderr).toMatch(/section shard\(s\) rebuild as .* section\(s\)\. Each non-meta shard must contain exactly one top-level bullet entry/);
  });

  it("fails on a file the join ignores, such as a merge leftover (negative control)", () => {
    const { root, directory } = storeRoot();
    writeFileSync(join(directory, "00015-LEFTOVER-0a0b0c0d.md.orig"), "- leftover\n");
    const result = run(["--check", STORE], root);
    expect(result.code).toBe(1);
    expect(result.stderr).toMatch(/"00015-LEFTOVER-0a0b0c0d\.md\.orig" is in .* but is not a \*\.md shard/);
  });

  it("fails on a malformed shard filename (negative control)", () => {
    const { root, directory } = storeRoot();
    writeFileSync(join(directory, "Added things.md"), "- x\n");
    const result = run(["--check", STORE], root);
    expect(result.code).toBe(1);
    expect(result.stderr).toMatch(/^doc-shard-cli: .*malformed filename/);
    // One line, and no stack: REPO01 1b replaced the uncaught exception, whose
    // source excerpt and `at ...` frames buried the message.
    expect(result.stderr.split("\n")).toEqual([expect.stringMatching(/malformed filename/), ""]);
    expect(result.stderr).not.toMatch(/\bat .*\.ts:\d+/);
  });

  it("keeps a refusal on one line even when its message carries newlines", () => {
    // A port is the only way to make a refusal's text contain a newline here,
    // and a contributor-written name could reach a message the same way. The
    // report must stay one line, so it cannot forge a second report line.
    const { root } = storeRoot();
    const port = { ...files, list: () => { throw new Error("first\nSTORE: forged\r"); } };
    const result = run(["--check", STORE], root, port);
    expect(result.code).toBe(1);
    expect(result.stderr).toBe("doc-shard-cli: first\\nSTORE: forged\\r\n");
  });

  it("reports a thrown non-Error value as text", () => {
    const { root } = storeRoot();
    const port = { ...files, list: () => { throw "plain text"; } };
    expect(run(["--check", STORE], root, port)).toEqual({ code: 1, stdout: "", stderr: "doc-shard-cli: plain text\n" });
  });

  it("fails on a stale local rendered view, and passes a current one (negative control)", () => {
    const { root } = storeRoot();
    const view = join(root, STORE);
    writeFileSync(view, "stale\n");
    const stale = run(["--check", STORE], root);
    expect(stale.code).toBe(1);
    expect(stale.stderr).toMatch(/local rendered monolith is stale/);
    writeFileSync(view, unshardDocContents(files, root, STORE_PLAN));
    expect(run(["--check", STORE], root).code).toBe(0);
  });

  it.skipIf(isWindows)("refuses a rendered view that is a link", () => {
    const { root } = storeRoot();
    symlinkSync(join(root, "elsewhere.md"), join(root, STORE));
    const result = run(["--check", STORE], root);
    expect(result.code).toBe(1);
    expect(result.stderr).toMatch(/^doc-shard-cli: .*is a symbolic link/);
  });

  it("checks every plan when no path is given, and one failure does not hide the rest", () => {
    // A document whose PARENT directory is absent cannot be canonicalised, so
    // its check is refused with ENOENT rather than reporting it missing; a
    // registered document's parent always exists in a real checkout. Since
    // REPO01 1b each refusal is one line and the run goes on to the next
    // document, so the Store changelog copied into this root is still checked.
    const { root } = storeRoot();
    const result = run(["--check"], root);
    expect(result.code).toBe(1);
    const lines = result.stderr.trimEnd().split("\n");
    expect(lines).toHaveLength(DOC_SHARD_PLANS.length - 1);
    // The repository-root CHANGELOG.md has its parent (the root itself), so it
    // is reported missing in the ordinary way; every other absent document is
    // a one-line ENOENT refusal.
    expect(lines.filter((line) => !/^doc-shard-cli: .*ENOENT/.test(line))).toEqual(["CHANGELOG.md: CHANGELOG.d is missing"]);
    expect(result.stderr).not.toMatch(/storage-lsm-run-store/);
  });

  it("reports a document whose directory is absent but whose parent exists as missing", () => {
    const { root, directory } = storeRoot();
    rmSync(directory, { recursive: true });
    const result = run(["--check", STORE], root);
    expect(result.stderr).toBe(`${STORE}: ${STORE.slice(0, -3)}.d is missing\n`);
  });
});

describe("--unshard and --shard", () => {
  it("renders the view, refreshes it, and re-shards it back to identical files", () => {
    const { root, directory } = storeRoot();
    const before = Object.fromEntries(readdirSync(directory).map((name) => [name, readFileSync(join(directory, name), "utf8")]));

    const first = run(["--unshard", STORE], root);
    expect(first).toEqual({ code: 0, stdout: `rebuilt ${STORE}\n`, stderr: "" });
    const rendered = readFileSync(join(root, STORE), "utf8");
    // A second render replaces the existing real file rather than creating it.
    writeFileSync(join(root, STORE), "out of date\n");
    expect(run(["--unshard", STORE], root).code).toBe(0);
    expect(readFileSync(join(root, STORE), "utf8")).toBe(rendered);

    const shard = run(["--shard", STORE], root);
    expect(shard.code).toBe(0);
    expect(shard.stdout).toBe(`sharded ${STORE} into ${Object.keys(before).length} files\n`);
    const after = Object.fromEntries(readdirSync(directory).map((name) => [name, readFileSync(join(directory, name), "utf8")]));
    expect(after).toEqual(before);
    expect(run(["--check", STORE], root).code).toBe(0);
  });

  it("shards a document whose directory does not exist yet", () => {
    const { root, directory } = storeRoot();
    run(["--unshard", STORE], root);
    rmSync(directory, { recursive: true });
    expect(run(["--shard", STORE], root).code).toBe(0);
    expect(readdirSync(directory).length).toBeGreaterThan(1);
  });

  it("refuses to shard when a FILE occupies the directory's name", () => {
    const { root, directory } = storeRoot();
    run(["--unshard", STORE], root);
    rmSync(directory, { recursive: true });
    writeFileSync(directory, "squatter");
    const result = run(["--shard", STORE], root);
    expect(result.code).toBe(1);
    expect(result.stderr).toMatch(/^doc-shard-cli: .*exists but is not a directory[^\n]*\n$/);
  });

  it("refuses to render from a document with no shard directory", () => {
    const { root, directory } = storeRoot();
    rmSync(directory, { recursive: true });
    const result = run(["--unshard", STORE], root);
    expect(result.code).toBe(1);
    expect(result.stderr).toMatch(/^doc-shard-cli: .*no .*CHANGELOG\.d to rebuild from\n$/);
  });
});

describe("scope", () => {
  it("touches nothing outside the one document, its directory and its entries", () => {
    const { root } = storeRoot();
    const { files: recorder, calls } = recordingFiles(files);
    run(["--unshard", STORE], root, recorder);
    run(["--shard", STORE], root, recorder);
    run(["--check", STORE], root, recorder);
    const document = files.realpath(join(root, dirname(STORE)));
    const allowedPrefixes = [join(document, "CHANGELOG.md"), join(document, "CHANGELOG.d")];
    for (const call of calls) {
      const ok =
        allowedPrefixes.some((prefix) => call.path === prefix || call.path.startsWith(prefix)) ||
        (call.operation === "realpath" && (call.path === root || call.path === join(root, dirname(STORE))));
      expect(ok ? "" : `${call.operation} ${call.path}`).toBe("");
    }
    expect(calls.some((call) => call.operation === "createText")).toBe(true);
    expect(calls.some((call) => call.operation === "removeFile")).toBe(true);
  });

  it("refuses a path the operation was never granted, before the port sees it", () => {
    const { root } = storeRoot();
    const { files: recorder, calls } = recordingFiles(files);
    const scoped = scopeForPlan(recorder, root, STORE_PLAN);
    const before = calls.length;
    expect(() => scoped.readText(join(root, "README.md"))).toThrow(/outside the granted scope \(the files of/);
    expect(() => scoped.kind(root)).toThrow(/outside the granted scope/);
    expect(calls.length).toBe(before);
  });

  it("refuses '.', '..' and unnormalised paths under the shard directory", () => {
    const { root, directory } = storeRoot();
    const scoped = scopeForPlan(files, root, STORE_PLAN);
    // Negative control: a real entry of the directory is in scope.
    expect(scoped.list(directory).length).toBeGreaterThan(0);
    expect(() => scoped.list(`${directory}/..`)).toThrow(/outside the granted scope/);
    expect(() => scoped.kind(`${directory}/.`)).toThrow(/outside the granted scope/);
    expect(() => scoped.removeFile(`${directory}//_meta.md`)).toThrow(/outside the granted scope/);
    expect(() => scoped.readText(`${directory}/x/../_meta.md`)).toThrow(/outside the granted scope/);
  });

  it("refuses entry names that mean something else on some file system", () => {
    const { root, directory } = storeRoot();
    const scoped = scopeForPlan(files, root, STORE_PLAN);
    for (const name of [
      "x.md.", "x.md ", "...", "CON", "nul.md", "Com1.txt", "lpt9", "a.md:stream",
      "CONIN$", "conout$.md", "CLOCK$", "NUL .md", "COM1 .txt", "NUL.a\nb", "a\\b.md",
    ]) {
      expect(() => scoped.kind(join(directory, name))).toThrow(/outside the granted scope/);
    }
    expect(() => scoped.kind(`${join(directory, "_meta.md")}/`)).toThrow(/outside the granted scope/);
    // Negative controls: ordinary names, including ones that merely start
    // like a device name, are still entries.
    for (const name of ["_meta.md", "CONSOLE.md", "00010-NUL-12345678.md", "notes.txt"]) {
      expect(() => scoped.kind(join(directory, name))).not.toThrow();
    }
  });

  it.skipIf(isWindows)("does not widen the scope to where a linked parent points", () => {
    const { root } = storeRoot();
    const outside = tempRoot("doc-shard-widen-");
    roots.push(outside.cleanup);
    const linked = join(root, "code/packages/go/storage-lsm-run-store");
    rmSync(linked, { recursive: true });
    symlinkSync(outside.root, linked);
    const scoped = scopeForPlan(files, root, STORE_PLAN);
    const real = files.realpath(outside.root);
    expect(() => scoped.kind(join(real, "CHANGELOG.md"))).toThrow(/outside the granted scope/);
    expect(() => scoped.list(join(real, "CHANGELOG.d"))).toThrow(/outside the granted scope/);
    // The lexical document stays in scope; `safeDocumentPath` then refuses it.
    expect(() => safeDocumentPath(scoped, root, STORE)).toThrow(/resolves outside the repository root/);
  });

  it.skipIf(isWindows)("keeps the root-level document in scope when the root is reached through a link", () => {
    const real = tempRoot("doc-shard-rootlink-");
    roots.push(real.cleanup);
    copyShardDirectory(REAL_ROOT, real.root, "CHANGELOG.md");
    const holder = tempRoot("doc-shard-rootlink-holder-");
    roots.push(holder.cleanup);
    const linkedRoot = join(holder.root, "link");
    symlinkSync(real.root, linkedRoot);
    expect(run(["--unshard", "CHANGELOG.md"], linkedRoot).code).toBe(0);
    expect(run(["--check", "CHANGELOG.md"], linkedRoot).code).toBe(0);
  });

  it("accepts the caller's root however it is spelled", () => {
    const { root } = storeRoot();
    const spelled = `${root}/../${basename(root)}`;
    const scoped = scopeForPlan(files, spelled, STORE_PLAN);
    expect(scoped.realpath(spelled)).toBe(files.realpath(root));
    expect(safeDocumentPath(scoped, spelled, STORE)).toBe(join(files.realpath(root), STORE));
    const dotted = scopeForPlan(files, ".", STORE_PLAN);
    expect(dotted.realpath(".")).toBe(files.realpath("."));
  });

  it("still scopes a plan whose parent directory does not exist", () => {
    const { root, cleanup } = tempRoot("doc-shard-noparent-");
    roots.push(cleanup);
    const scoped = scopeForPlan(files, root, STORE_PLAN);
    expect(() => safeDocumentPath(scoped, root, STORE)).toThrow();
  });

  it.skipIf(isWindows)("refuses a document whose parent directory is a link out of the repository", () => {
    const { root } = storeRoot();
    const outside = tempRoot("doc-shard-outside-");
    roots.push(outside.cleanup);
    const linked = join(root, "code/packages/go/storage-lsm-run-store");
    rmSync(linked, { recursive: true });
    symlinkSync(outside.root, linked);
    const result = run(["--check", STORE], root);
    expect(result.code).toBe(1);
    expect(result.stderr).toMatch(/^doc-shard-cli: .*resolves outside the repository root/);
  });

  it("refuses unsafe document paths before resolving them", () => {
    const { root } = storeRoot();
    expect(() => safeDocumentPath(files, root, "../escape.md")).toThrow(/unsafe document path/);
    expect(() => safeDocumentPath(files, root, "D:\\evil.md")).toThrow(/must be relative/);
    expect(() => safeDocumentPath(files, root, "notes.txt")).toThrow(/unsafe document path/);
  });
});

describe("legacy shards", () => {
  it("refuses to re-shard a document holding content-pinned legacy shards", () => {
    const { root, cleanup } = tempRoot("doc-shard-legacy-");
    roots.push(cleanup);
    copyShardDirectory(REAL_ROOT, root, BACKLOG_PATH);
    expect(run(["--unshard", BACKLOG_PATH], root).code).toBe(0);
    const result = run(["--shard", BACKLOG_PATH], root);
    expect(result.code).toBe(1);
    expect(result.stderr).toMatch(/^doc-shard-cli: .*cannot reshard \d+ append-only legacy fragment/);
  });
});

describe("--backlog-id and the backlog identity check", () => {
  it("refuses a sequence that is not a positive safe integer, or an empty subject", () => {
    for (const sequence of [0, -1, 1.5, Number.NaN, 2 ** 53]) {
      expect(() => backlogIdForSubject(sequence, "subject")).toThrow(/positive safe integer/);
    }
    expect(() => backlogIdForSubject(1, "  \t ")).toThrow(/must not be empty/);
  });

  const BACKLOG_PLAN = DOC_SHARD_PLANS.find((plan) => plan.path === BACKLOG_PATH)!;

  it("allocates one more than the highest id, fingerprinted by subject", () => {
    const { root, cleanup } = tempRoot("doc-shard-backlog-");
    roots.push(cleanup);
    const directory = copyShardDirectory(REAL_ROOT, root, BACKLOG_PATH);
    const highest = Math.max(
      ...readdirSync(directory).map((name) => {
        const match = /^## HL-C([0-9]+)/u.exec(readFileSync(join(directory, name), "utf8"));
        return match === null ? 0 : Number(match[1]);
      }),
    );
    const result = run(["--backlog-id", "A new subject"], root);
    expect(result.code).toBe(0);
    expect(result.stdout).toBe(`${backlogIdForSubject(highest + 1, "A new subject")}\n`);
    expect(nextBacklogId(files, root, "A new subject")).toBe(result.stdout.trim());
  });

  it("fails without the backlog's shard directory", () => {
    const { root, cleanup } = tempRoot("doc-shard-nobacklog-");
    roots.push(cleanup);
    mkdirSync(join(root, dirname(BACKLOG_PATH)), { recursive: true });
    expect(() => nextBacklogId(files, root, "subject")).toThrow(/shard directory is missing/);
  });

  it("fails --check on a post-cutover entry with a hand-written id (negative control)", () => {
    const { root, cleanup } = tempRoot("doc-shard-badid-");
    roots.push(cleanup);
    const directory = copyShardDirectory(REAL_ROOT, root, BACKLOG_PATH);
    expect(run(["--check", BACKLOG_PATH], root).code).toBe(0);
    const heading = "## HL-C99999 — a hand-numbered entry";
    writeFileSync(join(directory, `99990-HL-C99999-A-HAND-NUMBERED-ENTRY-${headingDigest(heading)}.md`), `${heading}\n`);
    const result = run(["--check", BACKLOG_PLAN.path], root);
    expect(result.code).toBe(1);
    expect(result.stderr).toMatch(/new backlog headings must use/);
  });
});

describe("checkout bindings", () => {
  it("refuses an unbound plan set without opening the filesystem", () => {
    const port = new Proxy(files, {
      get(_target, name) { throw new Error(`unexpected file access: ${String(name)}`); },
    });
    expect(run(["--check"], "/fixture", port, [])).toEqual({
      code: 1, stdout: "", stderr: "doc-shard-cli: the checkout has no registered documents\n",
    });
  });

  it("checks and lists only the registered plans for the selected checkout", () => {
    const { root } = storeRoot();
    const selected = [STORE_PLAN];
    expect(run(["--check"], root, files, selected)).toEqual({ code: 0, stdout: "", stderr: "" });
    expect(run(["--list", "render-targets"], root, files, selected)).toEqual({
      code: 0, stdout: STORE + "\n", stderr: "",
    });

    const port = new Proxy(files, {
      get(_target, name) { throw new Error(`unexpected file access: ${String(name)}`); },
    });
    const result = run(["--unshard", "CHANGELOG.md"], root, port, selected);
    expect(result.code).toBe(2);
    expect(result.stderr).toMatch(/Known: code\/packages\/go\/storage-lsm-run-store\/CHANGELOG\.md/);
    expect(run(["--backlog-id", "next"], root, port, selected).stderr).toMatch(/not a registered document/);
  });
});

describe("the process boundary", () => {
  it("runs the npm entry point through a symlink", () => {
    if (isWindows) return;
    const { root, cleanup } = tempRoot("doc-shard-launcher-");
    roots.push(cleanup);
    const launcher = join(root, "doc-shard-cli");
    symlinkSync(join(PACKAGE_DIR, "src", "bin.ts"), launcher);
    const child = spawnSync(
      process.execPath,
      ["--experimental-transform-types", "--import", join(PACKAGE_DIR, "tests", "resolve-ts.mjs"),
        launcher, "--list", "render-targets"],
      { cwd: root, encoding: "utf8" },
    );
    expect(child.status).toBe(0);
    expect(child.stdout).toMatch(/storage-lsm-run-store\/CHANGELOG\.md/);
  });


  it("finds the repository root from its own location", () => {
    expect(readFileSync(join(defaultRepoRoot(), "code/packages/typescript/doc-shard/package.json"), "utf8")).toMatch(
      /"name": "@coding-adventures\/doc-shard"/,
    );
  });

  it("runs as a program: exit code and output come from the real process", () => {
    const child = spawnSync(
      process.execPath,
      ["--experimental-transform-types", "--import", "./tests/resolve-ts.mjs", "src/cli.ts", "--check", STORE],
      { cwd: PACKAGE_DIR, encoding: "utf8" },
    );
    expect(child.status).toBe(0);
    const usage = spawnSync(
      process.execPath,
      ["--experimental-transform-types", "--import", "./tests/resolve-ts.mjs", "src/cli.ts"],
      { cwd: PACKAGE_DIR, encoding: "utf8" },
    );
    expect(usage.status).toBe(2);
    expect(usage.stderr).toMatch(/usage: doc-shard-cli/);
  });
});

describe("defaultRepoRoot", () => {
  it("finds the checkout this package sits in", () => {
    expect(defaultRepoRoot(join(REAL_ROOT, "code/packages/typescript/doc-shard/dist"))).toBe(REAL_ROOT);
  });

  it("refuses to guess a root when installed somewhere else", () => {
    // Installed from a tarball, five steps up is the consuming project's
    // parent, not a repository.
    const installed = join(REAL_ROOT, "app/node_modules/@coding-adventures/doc-shard/dist");
    expect(() => defaultRepoRoot(installed)).toThrow(/is not code\/packages\/typescript\/doc-shard inside a repository checkout/);
  });
});
