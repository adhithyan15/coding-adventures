/** Per-test fixture ownership in the shared v2 test helpers. */

import assert from "node:assert/strict";
import { accessSync, constants, existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { spawnSync } from "node:child_process";
import { test } from "@coding-adventures/test-bootstrap";

const HERE = dirname(fileURLToPath(import.meta.url));
const SUPPORT_URL = pathToFileURL(join(HERE, "support.ts")).href;
const RESOLVER = join(HERE, "..", "resolve-ts.mjs");

test("v2 tempDir cleanup belongs to its test, including failure and concurrent children", () => {
  const root = mkdtempSync(join(tmpdir(), "warrant-v2-helper-lifecycle-"));
  try {
    const fixtures = join(root, "fixtures");
    mkdirSync(fixtures, { mode: 0o700 });
    const child = join(root, "lifecycle.test.mjs");
    const report = join(root, "paths.json");
    const childEnv: NodeJS.ProcessEnv = {
      ...process.env,
      TMPDIR: fixtures,
      TEMP: fixtures,
      TMP: fixtures,
      LIFECYCLE_REPORT: report,
    };
    delete childEnv.NODE_TEST_CONTEXT;
    const cwd = join(HERE, "..", "..");
    const bootstrapPackage = join(cwd, "node_modules", "@coding-adventures", "test-bootstrap", "package.json");
    const bootstrap = JSON.parse(readFileSync(bootstrapPackage, "utf8")) as { main: string };
    const bootstrapEntry = join(join(cwd, "node_modules", "@coding-adventures", "test-bootstrap"), bootstrap.main);
    const childArgs = ["--experimental-transform-types", "--import", pathToFileURL(RESOLVER).href, "--test", child];
    const fixtureRoot = realpathSync(fixtures);
    const source = `
      import assert from "node:assert/strict";
      import { existsSync, realpathSync, writeFileSync } from "node:fs";
      import { dirname } from "node:path";
      import test from "node:test";
      import { tempDir } from ${JSON.stringify(SUPPORT_URL)};
      const paths = [];
      const report = process.env.LIFECYCLE_REPORT;
      function fixture(label) {
        const path = tempDir("actual-helper-" + label + "-");
        paths.push({ path, physicalParent: dirname(realpathSync(path)) });
        writeFileSync(report, JSON.stringify(paths));
        return path;
      }
      test("passing owner", () => {
        assert.equal(existsSync(fixture("pass")), true);
      });
      test("nested owner preserves parent fixture", async (t) => {
        const parent = fixture("parent");
        let nested = "";
        await t.test("nested fixture owner", () => { nested = fixture("nested"); });
        assert.equal(existsSync(parent), true);
        assert.equal(existsSync(nested), false);
      });
      test("concurrent sibling owners remain isolated", { concurrency: true }, async (t) => {
        let ready = 0;
        let release;
        const gate = new Promise((resolve) => { release = resolve; });
        const peers = [];
        const keepalive = setInterval(() => {}, 10);
        const run = (label) => t.test(label, { concurrency: true }, async () => {
          const path = fixture(label);
          peers.push(path);
          ready += 1;
          if (ready === 2) release();
          await gate;
          assert.equal(peers.length, 2);
          assert.equal(peers.every(existsSync), true);
        });
        try { await Promise.all([run("peer-a"), run("peer-b")]); }
        finally { clearInterval(keepalive); }
      });
      test("expected failing owner cleanup", () => {
        assert.equal(existsSync(fixture("fail")), true);
        assert.fail("intentional cleanup control");
      });
    `;
    writeFileSync(child, source);
    const fixtureInfo = lstatSync(fixtures);
    assert.equal(fixtureInfo.isDirectory(), true);
    assert.equal(fixtureInfo.isSymbolicLink(), false);
    if (process.platform !== "win32") {
      assert.equal(fixtureInfo.mode & 0o077, 0, "child TMPDIR is private to this probe");
    }
    for (const path of [realpathSync(process.execPath), RESOLVER, join(HERE, "support.ts"), bootstrapEntry, child]) {
      assert.doesNotThrow(() => accessSync(path, constants.R_OK));
    }
    assert.doesNotThrow(() => accessSync(process.execPath, constants.X_OK));
    assert.equal(childEnv.NODE_TEST_CONTEXT, undefined);
    const result = spawnSync(process.execPath, childArgs, {
      cwd,
      env: childEnv,
      encoding: "utf8",
      timeout: 30_000,
    });
    assert.equal(result.error, undefined);
    assert.equal(result.signal, null);
    assert.equal(result.status, 1, result.stderr);
    assert.equal(typeof result.pid, "number");
    assert.match(result.stdout, /^# tests 7$/m);
    assert.match(result.stdout, /^# pass 6$/m);
    assert.match(result.stdout, /^# fail 1$/m);
    assert.match(result.stdout, /^# cancelled 0$/m);
    assert.deepEqual(result.stdout.match(/^not ok .*$/gm), ["not ok 4 - expected failing owner cleanup"]);
    assert.match(result.stdout, /error: 'intentional cleanup control'/);
    assert.doesNotMatch(result.stdout + result.stderr, /ENOENT|being called recursively|skipping running files|cancelledByParent/);
    assert.match(result.stdout, /ok 1 - passing owner/);
    assert.match(result.stdout, /ok 2 - nested owner preserves parent fixture/);
    assert.match(result.stdout, /ok 3 - concurrent sibling owners remain isolated/);
    assert.match(result.stdout, /not ok 4 - expected failing owner cleanup/);
    const paths = JSON.parse(readFileSync(report, "utf8")) as { path: string; physicalParent: string }[];
    assert.equal(paths.length, 6);
    assert.equal(new Set(paths.map((row) => row.path)).size, 6);
    const allOwnedByProbe = paths.every((row) => row.physicalParent === fixtureRoot);
    assert.equal(allOwnedByProbe, true);
    assert.equal(paths.every((row) => !existsSync(row.path)), true);
    console.log(JSON.stringify({ childPid: result.pid, childStatus: result.status, childSignal: result.signal, childCwd: cwd, childArgv: childArgs, childEnvDelta: ["TMPDIR", "TEMP", "TMP", "LIFECYCLE_REPORT"].map((key) => `${key}=probe path`), removedEnv: ["NODE_TEST_CONTEXT"], ownedFixtureCount: paths.length, allOwnedByPrivateTmp: allOwnedByProbe, allAbsentAfterExit: true }));
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
