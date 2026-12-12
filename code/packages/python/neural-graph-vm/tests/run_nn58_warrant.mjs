import { readFile } from "node:fs/promises";
import { fileURLToPath, pathToFileURL } from "node:url";
import { dirname, resolve } from "node:path";

const packageRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const compilerEntry = process.env.WARRANT_COMPILER_ENTRY;
if (!compilerEntry) {
  throw new Error("set WARRANT_COMPILER_ENTRY to the built warrant-compiler dist/index.js");
}

const { executeWarrantModule, parseWarrant } = await import(pathToFileURL(compilerEntry).href);
const warrantPath = resolve(packageRoot, "neural-graph-vm.warrant");
const module = parseWarrant(await readFile(warrantPath, "utf8"));
const results = executeWarrantModule(module, {}, { seed: 58, claimSamples: 128 });
for (const result of results) {
  console.log(`${result.kind} ${result.name}: ${result.passed ? "PASS" : "FAIL"}`);
}
const failures = results.filter((result) => !result.passed);
console.log(`TOTAL=${results.length} FAILED=${failures.length}`);
if (failures.length > 0) process.exitCode = 1;
