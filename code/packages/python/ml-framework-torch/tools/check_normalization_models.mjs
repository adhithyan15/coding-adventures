/** Bounded model checks; the compiler path is supplied by the caller.
 * No production Python source is imported or proved by this script.
 */
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const compilerPath = process.argv[2];
assert(compilerPath, 'usage: node tools/check_normalization_models.mjs /path/to/warrant-compiler/dist/index.js');
const { parseWarrant, executeWarrantModule } = await import(pathToFileURL(resolve(compilerPath)).href);
const options = { seed: 20261213, claimSamples: 128 };
const evaluate = source => executeWarrantModule(parseWarrant(source), {}, options);
const embedding = await readFile(new URL('../ml_framework_torch.warrant', import.meta.url), 'utf8');
const normalization = await readFile(new URL('../ml_framework_torch_normalization.warrant', import.meta.url), 'utf8');
for (const [name, source] of [['embedding', embedding], ['normalization', normalization]]) {
  const results = evaluate(source);
  assert(results.length > 0, `${name}: no checks`);
  assert(results.every(result => result.passed), JSON.stringify(results));
  console.log(JSON.stringify({ name, options, results }));
}

// Mutate the actual model definition in memory, leaving its oracle examples
// unchanged. Requiring named example failures avoids credit for parser errors.
const controls = [
  {
    name: 'layer_norm_weight_outside_reductions',
    before: 'inv_num * ((gamma0 * g0 - gamma1 * g1) * d * d - z0 * (gamma0 * g0 * z0 + gamma1 * g1 * z1))',
    after: 'inv_num * gamma0 * ((g0 - g1) * d * d - z0 * (g0 * z0 + g1 * z1))',
    expected: 'ln_nonuniform_row1_dx0_is_840_over_2197',
  },
  {
    name: 'batch_norm_missing_training_reductions',
    before: 'gamma * inv_num * (grad * n - sum_grad - z * sum_grad_z)',
    after: 'gamma * inv_num * grad * n',
    expected: 'bn_training_uses_mean_reduction_terms',
  },
];
for (const control of controls) {
  assert.equal(normalization.split(control.before).length, 2, 'mutation anchor must be unique');
  const results = evaluate(normalization.replace(control.before, control.after));
  const failure = results.find(result => result.name === control.expected);
  assert(failure && !failure.passed, `${control.name}: oracle did not reject mutant`);
  console.log(JSON.stringify({ negativeControl: control.name, rejectedBy: failure }));
}
