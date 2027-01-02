import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

import { describe, expect, it } from "@coding-adventures/test-bootstrap";

const packageRoot = path.dirname(
  path.dirname(fileURLToPath(import.meta.url)),
);

describe("TypeScript build front", () => {
  it("pins the compiler and Node declarations behind an explicit typecheck script", () => {
    const packageJson = JSON.parse(
      fs.readFileSync(path.join(packageRoot, "package.json"), "utf-8"),
    ) as {
      scripts?: Record<string, string>;
      devDependencies?: Record<string, string>;
    };
    const tsconfig = JSON.parse(
      fs.readFileSync(path.join(packageRoot, "tsconfig.json"), "utf-8"),
    ) as {
      compilerOptions?: { types?: string[] };
    };

    expect(packageJson.scripts?.typecheck).toBe(
      "tsc --noEmit -p tsconfig.json",
    );
    expect(packageJson.devDependencies?.typescript).toBe("7.0.2");
    expect(packageJson.devDependencies?.["@types/node"]).toBe("22.20.1");
    expect(tsconfig.compilerOptions?.types).toEqual(["node"]);
  });

  it("runs typechecking before coverage in the generic cross-platform BUILD front", () => {
    const commands = fs
      .readFileSync(path.join(packageRoot, "BUILD"), "utf-8")
      .split(/\r?\n/u)
      .map((line) => line.trim())
      .filter(Boolean);

    expect(commands).toEqual([
      "npm ci --prefix ../../../packages/typescript/test-bootstrap --silent",
      "npm run build --prefix ../../../packages/typescript/test-bootstrap",
      "npm ci --silent",
      "node scripts/sync-source-input-registry.mjs --check",
      "npm run typecheck",
      "npm run test:coverage",
    ]);
  });

  it("loads every library module, so the coverage gate counts all of them", async () => {
    // Node's coverage report lists only the files some test loaded. Loading
    // each module here keeps a new, untested one in the denominator.
    // index.ts is the CLI entry point: it runs on import and is left out.
    const modules = fs
      .readdirSync(path.join(packageRoot, "src"))
      .filter((name) => name.endsWith(".ts") && name !== "index.ts");

    expect(modules.length).toBeGreaterThan(10);
    for (const name of modules) {
      await import(pathToFileURL(path.join(packageRoot, "src", name)).href);
    }
  });
});
