/** Black-box admission regressions use the real parser/evaluator first. A
 * forwarding adapter changes only the transcript under test; parser failures
 * never substitute for successful semantic mutant rejection. */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtemp, readFile, writeFile, cp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, dirname, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { spawnSync } from 'node:child_process';

const here = dirname(fileURLToPath(import.meta.url));
const source = await readFile(resolve(here, '../neural-graph-vm.warrant'), 'utf8');
const entry = process.env.WARRANT_COMPILER_ENTRY;
assert.ok(entry, 'explicit trusted compiler input is required');
const compiler = await import(pathToFileURL(entry).href);

async function invoke(text, transform = 'return results;') {
  compiler.parseWarrant(text); // Valid weakened fixtures must really parse.
  const temp = await mkdtemp(join(tmpdir(), 'nn58-admission-'));
  try {
    await cp(here, join(temp, 'tests'), { recursive: true });
    await writeFile(join(temp, 'neural-graph-vm.warrant'), text);
    const adapter = `import * as real from ${JSON.stringify(pathToFileURL(entry).href)};
export const parseWarrant = real.parseWarrant;
export function executeWarrantModule(module, hosts, options) {
 if (options.seed !== 58 || options.claimSamples !== 128) throw Error('budget drift');
 const results = real.executeWarrantModule(module, hosts, options);
 ${transform}
}`;
    await writeFile(join(temp, 'adapter.mjs'), adapter);
    return spawnSync(process.execPath, [join(temp, 'tests/run_nn58_warrant.mjs')], {
      env: { ...process.env, WARRANT_COMPILER_ENTRY: join(temp, 'adapter.mjs') },
      encoding: 'utf8', timeout: 10000,
    });
  } finally { await rm(temp, { recursive: true }); }
}
test('actual baseline and named arithmetic mutants pass admission', async () => {
  const result = await invoke(source);
  assert.equal(result.status, 0, result.stdout + result.stderr);
});
for (const [name, change] of [
  ['empty transcript', 'return [];'],
  ['missing result', 'return results.slice(1);'],
  ['extra result', 'return [...results, results[0]];'],
  ['duplicate identity', 'return results.map((r,i) => i===1 ? {...r,name:results[0].name} : r);'],
  ['renamed identity', 'return results.map((r,i) => i===0 ? {...r,name:"renamed"} : r);'],
  ['claim downgraded', 'return results.map(r => r.kind==="claim" ? {...r,kind:"example"} : r);'],
  ['contradictory passed flag', 'return results.map((r,i) => i===0 ? {...r,passed:1} : r);'],
  ['contradictory status', 'return results.map((r,i) => i===0 ? {...r,verdict:{...r.verdict,status:"fail"}} : r);'],
  ['wrong semantic failure code', 'return results.map(r => !r.passed ? {...r,verdict:{...r.verdict,code:"setup-error"}} : r);'],
]) test(`reject ${name}`, async () => {
  const result = await invoke(source, change);
  assert.notEqual(result.status, 0, `actual runner accepted ${name}: ${result.stdout}`);
});
test('renamed actual example is rejected', async () => {
  const result = await invoke(source.replace('example affine_prediction:', 'example renamed_prediction:'));
  assert.notEqual(result.status, 0, 'actual renamed model was accepted');
});
test('removed actual claim is rejected', async () => {
  const weakened = source.replace(/\n  claim bias_derivative_is_twice_residual:\n[^\n]+\n/, '\n');
  assert.notEqual(weakened, source);
  const result = await invoke(weakened);
  assert.notEqual(result.status, 0, 'actual reduced model was accepted');
});
