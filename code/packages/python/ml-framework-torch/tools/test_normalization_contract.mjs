/** Direct collaborator-boundary probes complement the actual CLI regressions.
 * NN60_WARRANT_COMPILER is explicit test configuration, never a runtime grant.
 */
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { validateNormalizationModel } from './normalization_model_contract.mjs';
assert(process.env.NN60_WARRANT_COMPILER, 'supply NN60_WARRANT_COMPILER for these tests');
const real = await import(pathToFileURL(resolve(process.env.NN60_WARRANT_COMPILER)).href);
const source = await readFile(new URL('../ml_framework_torch_normalization.warrant', import.meta.url), 'utf8');
const alter = change => ({ parseWarrant: real.parseWarrant, executeWarrantModule(m, h, o) { return change(real.executeWarrantModule(m, h, o)); } });
test('actual compiler yields admitted model and two arithmetic mutants', () => {
  const result = validateNormalizationModel(real, source);
  assert.equal(result.results.length, 12);
  assert.equal(result.negativeControls.length, 2);
  assert.deepEqual(result.options, { seed: 20261213, claimSamples: 128 });
});
for (const [name, compiler, model] of [
  ['missing compiler', null, source],
  ['missing evaluator', { parseWarrant: real.parseWarrant }, source],
  ['non-text model', real, []],
]) test(name, () => assert.throws(() => validateNormalizationModel(compiler, model)));
for (const [name, change] of [
  ['not an array', () => ({})],
  ['null check', results => [null, ...results.slice(1)]],
  ['primitive check', results => [7, ...results.slice(1)]],
  ['duplicate identity', results => [results[1], ...results.slice(1)]],
  ['inconsistent verdict', results => results.map(r => ({ ...r, verdict: { outcome: 'fail', status: 'fail' } }))],
  ['absent verdict', results => results.map(r => ({ ...r, verdict: null }))],
  ['wrong status', results => results.map(r => ({ ...r, verdict: { outcome: 'pass', status: 'fail' } }))],
  ['wrong passing flag', results => results.map(r => ({ ...r, passed: 1 }))],
  ['failed original model', results => results.map(r => ({ ...r, passed: false, verdict: { outcome: 'fail', status: 'fail', code: r.kind === 'example' ? 'example-mismatch' : 'claim-counterexample' } }))],
]) test(name, () => assert.throws(() => validateNormalizationModel(alter(change), source)));
