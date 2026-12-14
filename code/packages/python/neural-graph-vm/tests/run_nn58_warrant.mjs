/** Development boundary: one model read, explicit trusted compiler import, stdout.
 * Reusable admission logic is pure; this CLI is not an adversarial JS sandbox. */
import { readFile } from 'node:fs/promises';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { dirname, resolve } from 'node:path';
import { validateNN58Warrant } from './nn58_warrant_contract.mjs';
const packageRoot = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const compilerEntry = process.env.WARRANT_COMPILER_ENTRY;
if (!compilerEntry) throw new Error('set WARRANT_COMPILER_ENTRY to the trusted compiler dist/index.js');
const { parseWarrant, executeWarrantModule } = await import(pathToFileURL(compilerEntry).href);
const source = await readFile(resolve(packageRoot, 'neural-graph-vm.warrant'), 'utf8');
const report = validateNN58Warrant(source, parseWarrant, executeWarrantModule);
for (const result of report.good) console.log(`${result.kind} ${result.name}: PASS`);
console.log(`TOTAL=${report.good.length} FAILED=0 MUTANTS=2 SEED=${report.options.seed} SAMPLES=${report.options.claimSamples}`);
