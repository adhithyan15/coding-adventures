// dependency-security.test.mjs — pin safe minimatch and Electron floors.
//
// Advisory databases and CI alerts are operational evidence, not the source of
// truth inside a checkout. These tests read both checked-in manifests so a
// future lockfile regeneration cannot silently restore:
//   - minimatch >=7.0.0 <11.0.1 (GHSA-g3hv-75wg-m249)
//   - electron <43.8.1 on the reviewed 43.x line (GHSA-jr5w-w6x2-84p9)
//   - tar <8.2.1: every older major has advisories with no fix in that major

import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";

const MIN_SAFE_ELECTRON = [43, 8, 1];
const REVIEWED_ELECTRON_MAJOR = 43;
const MIN_SAFE_MINIMATCH_11 = [11, 0, 9];
const EXPECTED_MINIMATCH_OVERRIDE_KEY = "minimatch@>=7.0.0 <11.0.1";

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
  // GHSA-g3hv-75wg-m249 affects >=7.0.0 <11.0.1.
  // Legacy <7.0.0 branches (e.g. 3.x/5.x under old tools) are unaffected;
  // anything >=7.0.0 must be at least the patched 11.0.9 override floor.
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

test("package.json declares the minimatch override excluding GHSA-g3hv-75wg-m249", () => {
  const overrideSpec = packageJson.overrides?.[EXPECTED_MINIMATCH_OVERRIDE_KEY];
  assert.ok(overrideSpec, "missing minimatch override in package.json");
  const version = parseSemverTuple(overrideSpec);
  assert.equal(version[0], 11);
  assert.ok(atLeast(version, MIN_SAFE_MINIMATCH_11));
});

test("every minimatch entry in package-lock.json excludes >=7.0.0 <11.0.1", () => {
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

test("top-level minimatch resolves to >=11.0.9", () => {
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

// node-tar below 8 carries extraction and denial-of-service advisories that are
// fixed only in 8.x, so the override crosses a major on purpose (CWE-1395,
// dependency on a vulnerable third-party component).
const MIN_SAFE_TAR = [8, 2, 1];

function isSafeTar(value) {
  return atLeast(parseSemverTuple(value), MIN_SAFE_TAR);
}

test("CWE-1395: package.json and every locked tar exclude tar <8.2.1", () => {
  // Negative controls: what this lock used to carry, and the last bad 8.x.
  assert.equal(isSafeTar("7.5.24"), false);
  assert.equal(isSafeTar("8.0.1"), false);
  assert.equal(isSafeTar("8.2.0"), false);
  assert.equal(isSafeTar("8.2.1"), true);

  assert.equal(packageJson.overrides?.tar, "^8.2.1");

  const tarEntries = Object.entries(packageLock.packages ?? {})
    .filter(([key]) => key === "node_modules/tar" || key.endsWith("/node_modules/tar"));
  assert.ok(tarEntries.length > 0, "expected at least one tar entry in lockfile");
  for (const [key, entry] of tarEntries) {
    assert.ok(isSafeTar(entry.version), `${key} resolved vulnerable tar@${entry.version}`);
  }
});
