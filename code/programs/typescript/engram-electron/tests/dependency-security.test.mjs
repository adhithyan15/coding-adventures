// dependency-security.test.mjs — pin safe minimatch and Electron floors.
//
// Advisory databases and CI alerts are operational evidence, not the source of
// truth inside a checkout. These tests read both checked-in manifests so a
// future lockfile regeneration cannot silently restore:
//   - minimatch >=7.0.0 <11.0.10 (GHSA-g3hv-75wg-m249, GHSA-3924-r96c-gp9w)
//   - electron <43.8.1 on the reviewed 43.x line (GHSA-jr5w-w6x2-84p9)
//   - tar <8.0.0, cross-spawn <7.1.2, minimatch 11.x <11.0.10 and
//     unzipper <0.12.5 (GHSA-25mm, GHSA-ghv9, GHSA-3924-r96c-gp9w,
//     GHSA-2756-j7rr-9464)

import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";

const MIN_SAFE_ELECTRON = [43, 8, 1];
const REVIEWED_ELECTRON_MAJOR = 43;
const MIN_SAFE_MINIMATCH_11 = [11, 0, 10];
const EXPECTED_MINIMATCH_OVERRIDE_KEY = "minimatch@>=7.0.0 <11.0.10";

function parseSemverTuple(value) {
  const match = String(value).match(/^(?:\^|~)?(\d+)\.(\d+)\.(\d+)$/u);
  assert.ok(match, `expected a strict x.y.z version, received ${value}`);
  return match.slice(1).map(Number);
}

function atLeast(left, right) {
  for (let index = 0; index < right.length; index += 1) {
    if (left[index] !== right[index]) return left[index] > right[index];
  }
  return true;
}

function isReviewedSafeElectron(value) {
  const version = parseSemverTuple(value);
  return version[0] === REVIEWED_ELECTRON_MAJOR && atLeast(version, MIN_SAFE_ELECTRON);
}

function isOutsideMinimatchAdvisoryRange(value) {
  const version = parseSemverTuple(value);
  // The override selector covers >=7.0.0 <11.0.10.
  // Legacy <7.0.0 branches (e.g. 3.x/5.x under old tools) are unaffected;
  // anything >=7.0.0 must be at least the patched 11.0.10 override floor.
  if (version[0] < 7) return true;
  return atLeast(version, MIN_SAFE_MINIMATCH_11);
}

const packageJson = JSON.parse(await readFile(
  new URL("../package.json", import.meta.url),
  "utf8",
));
const packageLock = JSON.parse(await readFile(
  new URL("../package-lock.json", import.meta.url),
  "utf8",
));

test("package.json declares the minimatch override excluding GHSA-3924-r96c-gp9w", () => {
  const overrideSpec = packageJson.overrides?.[EXPECTED_MINIMATCH_OVERRIDE_KEY];
  assert.ok(overrideSpec, "missing minimatch override in package.json");
  const version = parseSemverTuple(overrideSpec);
  assert.equal(version[0], 11);
  assert.ok(atLeast(version, MIN_SAFE_MINIMATCH_11));
});

test("every minimatch entry in package-lock.json excludes >=7.0.0 <11.0.10", () => {
  const minimatchEntries = Object.entries(packageLock.packages ?? {})
    .filter(([key]) => key === "node_modules/minimatch" || key.endsWith("/node_modules/minimatch"));
  assert.ok(minimatchEntries.length > 0, "expected at least one minimatch entry in lockfile");

  for (const [key, entry] of minimatchEntries) {
    assert.ok(
      isOutsideMinimatchAdvisoryRange(entry.version),
      `${key} resolved vulnerable minimatch@${entry.version}`,
    );
  }
});

test("top-level minimatch resolves to >=11.0.10", () => {
  const topLevel = packageLock.packages?.["node_modules/minimatch"];
  assert.ok(topLevel, "expected top-level node_modules/minimatch in lockfile");
  const version = parseSemverTuple(topLevel.version);
  assert.ok(version[0] >= 11 && atLeast(version, MIN_SAFE_MINIMATCH_11));
});

test("the declared Electron floor and lockfile exclude GHSA-jr5w-w6x2-84p9", () => {
  assert.ok(isReviewedSafeElectron(packageJson.devDependencies.electron));
  assert.ok(isReviewedSafeElectron(packageLock.packages["node_modules/electron"].version));
  assert.equal(isReviewedSafeElectron("44.0.0"), false);
});

// Lockfile floors: every copy of each package, however deeply nested, must be
// at or above the first release outside its advisory. An empty match fails too,
// so a renamed or removed dependency cannot make the check pass vacuously.
const LOCKFILE_FLOORS = {
  "tar": [8, 0, 0],
  "cross-spawn": [7, 1, 2],
  "unzipper": [0, 12, 5],
};

test("package.json declares the tar and cross-spawn overrides", () => {
  assert.equal(packageJson.overrides?.tar, ">=8.0.0");
  assert.equal(packageJson.overrides?.["cross-spawn@>=7.0.0 <7.1.2"], "^7.1.2");
});

test("every tar, cross-spawn and unzipper lockfile entry meets its patched floor", () => {
  for (const [name, floor] of Object.entries(LOCKFILE_FLOORS)) {
    const entries = Object.entries(packageLock.packages ?? {})
      .filter(([key]) => key.endsWith(`node_modules/${name}`));
    assert.ok(entries.length > 0, `expected a ${name} entry in lockfile`);
    for (const [key, entry] of entries) {
      assert.ok(
        atLeast(parseSemverTuple(entry.version), floor),
        `${key} resolved vulnerable ${name}@${entry.version}`,
      );
    }
  }
});

test("every 11.x minimatch lockfile entry is past GHSA-3924-r96c-gp9w", () => {
  const entries = Object.entries(packageLock.packages ?? {})
    .filter(([key]) => key.endsWith("node_modules/minimatch"))
    .map(([key, entry]) => [key, parseSemverTuple(entry.version)])
    .filter(([, version]) => version[0] === 11);
  assert.ok(entries.length > 0, "expected an 11.x minimatch entry in lockfile");
  for (const [key, version] of entries) {
    assert.ok(atLeast(version, [11, 0, 10]), `${key} resolved vulnerable minimatch@${version.join(".")}`);
  }
});

test("package-lock.json only downloads external packages from registry.npmjs.org with integrity", () => {
  for (const [key, entry] of Object.entries(packageLock.packages ?? {})) {
    if (!key || !entry.resolved) continue;
    if (entry.resolved.startsWith("https://registry.npmjs.org/")) {
      assert.ok(entry.integrity, `${key} is missing an integrity hash`);
    } else {
      assert.ok(!entry.resolved.includes("://"), `${key} resolves to non-registry URL ${entry.resolved}`);
    }
  }
});

// The nested override applies to @electron/universal's whole subtree, so the
// two dependencies that need the minimatch 3 API are pinned back.
test("package.json declares the nested @electron/universal minimatch override", () => {
  assert.deepEqual(packageJson.overrides?.["@electron/universal"], {
    "minimatch": "^11.0.10",
    "@electron/asar": { "minimatch": "^3.1.5" },
    "dir-compare": { "minimatch": "^3.1.5" },
  });
});
