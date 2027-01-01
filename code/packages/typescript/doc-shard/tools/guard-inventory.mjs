// Serialize policy as inert data so required CI can read it directly from Git.
// Compiled plans retain entry shapes and rendering options. The guard needs
// only a portable path and the existing append-only decision for each owner.
import { mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { DOC_SHARD_PLANS } from "../dist/plans.js";

const pathname = fileURLToPath(new URL("../guard-inventory.json", import.meta.url));
const rows = DOC_SHARD_PLANS.map(({ path, appendOnly }) => ({
  path,
  appendOnly: appendOnly !== false,
})).sort((left, right) => Buffer.compare(Buffer.from(left.path), Buffer.from(right.path)));
const entries = rows.map((row) => `    ${JSON.stringify(row)}`).join(",\n");
const expected = `{\n  "version": 1,\n  "documents": [\n${entries}\n  ]\n}\n`;

// Checks compare exact bytes, including ordering, explicit policy, and the
// newline. A writer publishes a complete file in one rename so an interrupted
// generation never leaves a partial inventory for the next build.
const args = process.argv.slice(2);
if (args.length === 1 && args[0] === "--check") {
  if (readFileSync(pathname, "utf8") !== expected) {
    throw new Error("The shard guard inventory is stale. Run npm run sync:guard-inventory.");
  }
} else if (args.length === 0) {
  const staging = mkdtempSync(join(dirname(pathname), ".guard-inventory-"));
  try {
    const generated = join(staging, "guard-inventory.json");
    writeFileSync(generated, expected, "utf8");
    renameSync(generated, pathname);
  } finally {
    rmSync(staging, { recursive: true, force: true });
  }
} else {
  throw new Error("Usage: node tools/guard-inventory.mjs [--check]");
}
