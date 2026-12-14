/** Pure, bounded admission of the NN60 evaluator transcript.
 * The caller supplies compiler functions and model text. This module acquires
 * no files, processes, clocks, randomness, arguments or native capabilities.
 * Identities and kinds prevent passing examples from silently replacing claims.
 * A transcript validates this collaborator's outputs, not compiler honesty or
 * Python/source equivalence; the compiler has a separately qualified closure.
 */
import assert from 'node:assert/strict';
const examples = [
  'ln_nonuniform_row1_dx0_is_840_over_2197',
  'ln_nonuniform_row1_dx1_is_negative_840_over_2197',
  'ln_nonuniform_row2_dx0_is_210_over_1331',
  'ln_weight_outside_reduction_mutant_differs',
  'ln_weight_gradient_feature0_is_36_over_143',
  'ln_weight_gradient_feature1_is_negative_332_over_143',
  'ln_bias_gradient_sums_rows',
  'bn_training_uses_mean_reduction_terms',
  'bn_missing_reductions_mutant_differs',
  'bn_evaluation_uses_fixed_statistic_derivative',
];
const claims = [
  'layer_norm_bias_gradient_adds_rows',
  'layer_norm_scaled_input_gradient_sums_to_zero',
];
const expected = new Map([
  ...examples.map(name => [name, 'example']),
  ...claims.map(name => [name, 'claim']),
]);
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
function admit(results) {
  assert(Array.isArray(results) && results.length === expected.size, 'expected exactly twelve normalization checks');
  const seen = new Set();
  for (const result of results) {
    assert(result && typeof result === 'object', 'malformed check');
    assert(expected.has(result.name) && !seen.has(result.name), 'missing, extra, renamed or duplicate check');
    assert.equal(result.kind, expected.get(result.name), 'changed example/claim kind');
    assert.equal(typeof result.passed, 'boolean', 'malformed pass flag');
    const status = result.passed ? 'pass' : 'fail';
    assert.equal(result.verdict?.outcome, status, 'inconsistent verdict outcome');
    assert.equal(result.verdict?.status, status, 'inconsistent verdict status');
    if (!result.passed) {
      const code = result.kind === 'example' ? 'example-mismatch' : 'claim-counterexample';
      assert.equal(result.verdict.code, code, 'panic/setup is not an arithmetic counterexample');
    }
    seen.add(result.name);
  }
  return results;
}
export function validateNormalizationModel(compiler, source) {
  assert.equal(typeof compiler?.parseWarrant, 'function', 'missing parser');
  assert.equal(typeof compiler?.executeWarrantModule, 'function', 'missing evaluator');
  assert.equal(typeof source, 'string', 'model text required');
  const options = Object.freeze({ seed: 20261213, claimSamples: 128 });
  const evaluate = text => admit(compiler.executeWarrantModule(compiler.parseWarrant(text), {}, options));
  const results = evaluate(source);
  assert(results.every(result => result.passed), 'normalization model failed');
  const negativeControls = controls.map(control => {
    assert.equal(source.split(control.before).length, 2, 'mutation anchor must be unique');
    const mutant = source.replace(control.before, control.after);
    assert.notEqual(mutant, source, 'mutation was not applied');
    const failures = evaluate(mutant);
    const rejectedBy = failures.find(result => result.name === control.expected);
    assert(rejectedBy?.passed === false && rejectedBy.verdict.code === 'example-mismatch', `${control.name}: named arithmetic oracle did not reject mutant`);
    return { negativeControl: control.name, rejectedBy };
  });
  return { name: 'normalization', options, results, negativeControls };
}
