/**
 * Drift guard: every TypeScript manifest in the repository must still load.
 *
 * The loader rejects a whole manifest for one unknown `category:action` pair,
 * but nothing else runs it over the repository. So a manifest can drift to a
 * string outside the Spec 13 table and stay unnoticed until an analyzer gates
 * that package (issue #24242). This test loads each of:
 *
 *   code/packages/typescript/<name>/required_capabilities.json
 *   code/programs/typescript/<name>/required_capabilities.json
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import * as fs from "node:fs";
import * as path from "node:path";
import { fileURLToPath } from "node:url";
import { loadManifest } from "../src/manifest.js";

// dist-test/tests -> dist-test -> ca-capability-analyzer -> typescript -> packages -> code
const CODE = path.resolve(fileURLToPath(import.meta.url), "../../../../../..");

function manifestDirs(): string[] {
  return ["packages", "programs"].flatMap((kind) => {
    const root = path.join(CODE, kind, "typescript");
    if (!fs.existsSync(root)) return [];
    return fs
      .readdirSync(root)
      .map((name) => path.join(root, name))
      .filter((dir) => fs.existsSync(path.join(dir, "required_capabilities.json")));
  });
}

describe("repository manifests", () => {
  it("every TypeScript manifest uses the closed table", () => {
    const dirs = manifestDirs();
    // A wrong root would find nothing and pass, so name one that must be there.
    expect(dirs.map((dir) => path.basename(dir)).includes("forme-cli")).toBe(true);

    const rejected: string[] = [];
    for (const dir of dirs) {
      try {
        loadManifest(dir);
      } catch (error) {
        rejected.push(`${path.relative(CODE, dir)}: ${(error as Error).message}`);
      }
    }
    expect(rejected).toEqual([]);
  });
});
