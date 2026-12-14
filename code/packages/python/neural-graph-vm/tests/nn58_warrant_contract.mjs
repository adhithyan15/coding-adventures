/** Pure NN61 admission: injected source/parser/evaluator, no host services.
 * Finite integer checks do not bind Python or binary64 execution. */
export const PROFILE = Object.freeze([
  ['affine_prediction', 'example'], ['squared_error', 'example'],
  ['active_weight_contribution', 'example'], ['active_bias_contribution', 'example'],
  ['weight_accumulation', 'example'], ['bias_accumulation', 'example'],
  ['weight_sgd_projection', 'example'], ['disabled_parameter_has_no_contribution', 'example'],
  ['bias_derivative_is_twice_residual', 'claim'], ['weight_derivative_scales_by_input', 'claim'],
  ['disabled_contribution_is_zero', 'claim'], ['bounded_integer_weight_contribution', 'claim'],
].map(pair => Object.freeze(pair)));
function requireCondition(condition, message) {
  if (!condition) throw new Error(`NN58 Warrant admission: ${message}`);
}
function admit(results, failedNames) {
  requireCondition(Array.isArray(results) && results.length === PROFILE.length, 'expected exactly twelve results');
  for (const [i, [name, kind]] of PROFILE.entries()) {
    const result = results[i];
    requireCondition(result !== null && typeof result === 'object' && result.name === name
      && result.kind === kind, `result ${i} identity/kind differs`);
    const verdict = result.verdict;
    requireCondition(verdict !== null && typeof verdict === 'object', `${name}: missing verdict`);
    const failed = failedNames.includes(name), status = failed ? 'fail' : 'pass';
    requireCondition(result.passed === !failed && verdict.outcome === status
      && verdict.status === status, `${name}: incorrect or contradictory verdict`);
    const code = kind === 'example' ? 'example-mismatch' : 'claim-counterexample';
    requireCondition(failed ? verdict.code === code : verdict.code === undefined,
      `${name}: not the intended semantic verdict`);
  }
}
function editOnce(source, from, to) {
  requireCondition(source.split(from).length === 2, 'mutation anchor must occur exactly once');
  return source.replace(from, to);
}
export function validateNN58Warrant(source, parseWarrant, executeWarrantModule) {
  requireCondition(typeof source === 'string', 'source must be text');
  requireCondition(typeof parseWarrant === 'function' && typeof executeWarrantModule === 'function',
    'parser and evaluator functions are required');
  const weight = editOnce(source,
    'model weight_gradient(w: Int, b: Int, x: Int, target: Int) -> Int = 2 * residual(w, b, x, target) * x',
    'model weight_gradient(w: Int, b: Int, x: Int, target: Int) -> Int = residual(w, b, x, target) * x');
  const sgd = editOnce(source,
    'model apply_sgd(parameter: Int, rate: Int, accumulated_gradient: Int) -> Int = parameter - rate * accumulated_gradient',
    'model apply_sgd(parameter: Int, rate: Int, accumulated_gradient: Int) -> Int = parameter + rate * accumulated_gradient');
  const options = Object.freeze({ seed: 58, claimSamples: 128 });
  const execute = text => executeWarrantModule(parseWarrant(text), {}, options);
  // Exceptions propagate; setup errors cannot be counted as semantic controls.
  const good = execute(source); admit(good, []);
  const badWeight = execute(weight);
  admit(badWeight, ['active_weight_contribution', 'weight_derivative_scales_by_input',
    'bounded_integer_weight_contribution']);
  const badSgd = execute(sgd); admit(badSgd, ['weight_sgd_projection']);
  return { options, good, badWeight, badSgd };
}
