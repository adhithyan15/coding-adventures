// dependency-security.test.mjs — pin the safe minimatch floor.
//
// minimatch turns a glob pattern such as "src/**/*.ts" into a matcher. Some
// releases can be made to spend a very long time on a crafted pattern (ReDoS):
//
//   minimatch >=7.0.0 <11.0.10   GHSA-g3hv-75wg-m249, GHSA-3924-r96c-gp9w
//
// It reaches this app only through the Electron build tools, so package.json
// uses npm "overrides" to raise it. These tests read the two checked-in
// manifests, so that editing an override or regenerating the lockfile cannot
// silently bring an affected release back:
//
//   version   11.0.9     11.0.10    3.1.5 / 5.x (older line)
//   allowed   no         yes        yes

import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";

const FLOOR = [11, 0, 10];
const OVERRIDE_KEY = "minimatch@>=7.0.0 <11.0.10";

// "^11.0.10" or "11.0.11" -> [11, 0, 11]. Anything looser (">=11", "*") is
// rejected, because its lowest allowed version cannot be read off the text.
function parseVersion(value) {
  const match = String(value).match(/^(?:\^|~)?(\d+)\.(\d+)\.(\d+)$/u);
  assert.ok(match, `expected a strict x.y.z version, received ${value}`);
  return match.slice(1).map(Number);
}

// Compare left to right: major, then minor, then patch.
function atLeast(left, right) {
  for (let index = 0; index < right.length; index += 1) {
    if (left[index] !== right[index]) return left[index] > right[index];
  }
  return true;
}

async function readManifest(name) {
  return JSON.parse(await readFile(new URL(`../${name}`, import.meta.url), "utf8"));
}

const packageJson = await readManifest("package.json");
const packageLock = await readManifest("package-lock.json");

test("package.json overrides minimatch to at least 11.0.10", () => {
  const spec = packageJson.overrides?.[OVERRIDE_KEY];
  assert.ok(spec, `missing "${OVERRIDE_KEY}" override`);
  assert.ok(atLeast(parseVersion(spec), FLOOR), `override floor ${spec} is below 11.0.10`);
});

// @electron/universal pins its own minimatch, so it needs a nested override.
// The two dependencies under it that need the minimatch 3 API are pinned back.
test("package.json raises the @electron/universal minimatch override too", () => {
  const nested = packageJson.overrides?.["@electron/universal"];
  assert.ok(nested?.minimatch, "missing nested minimatch override");
  assert.ok(
    atLeast(parseVersion(nested.minimatch), FLOOR),
    `nested override floor ${nested.minimatch} is below 11.0.10`,
  );
});

// Every copy, however deeply nested. Releases below 7.0.0 are outside the
// advisory range. An empty list would pass the loop vacuously, so it fails.
test("package-lock.json resolves no affected minimatch", () => {
  const entries = Object.entries(packageLock.packages ?? {})
    .filter(([key]) => key.endsWith("node_modules/minimatch"));
  assert.ok(entries.length > 0, "expected a minimatch entry in the lockfile");

  for (const [key, entry] of entries) {
    const version = parseVersion(entry.version);
    assert.ok(
      version[0] < 7 || atLeast(version, FLOOR),
      `${key} resolved vulnerable minimatch@${entry.version}`,
    );
  }
});
