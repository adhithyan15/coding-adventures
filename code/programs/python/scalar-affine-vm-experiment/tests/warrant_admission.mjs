/** NN59's pure admission contract for its bounded integer model. The caller
 * supplies only parser/evaluator functions; this module acquires no host I/O.
 * Exact identities prevent an equal-sized collection of weaker checks from
 * replacing the agreed suite. This is evaluator admission, not source proof.
 */
const examples = [
  'first_train_row', 'second_train_row', 'third_train_row', 'fourth_train_row',
  'known_negative_target', 'known_positive_target', 'affine_integer_projection',
  'score_zero_is_positive', 'cursor_position', 'validation_partition',
  'test_partition', 'zero_is_outside_dataset',
];
const claims = [
  'train_fixture_targets_match_sign_rule', 'threshold_tie_is_positive',
  'affine_projection_matches_integer_arithmetic', 'epoch_row_cursor_projection',
  'train_rows_stay_in_train_partition', 'train_rows_never_equal_validation_rows',
  'train_rows_never_equal_test_rows',
];
const expected = [...examples.map(name => [name, 'example']), ...claims.map(name => [name, 'claim'])];
const anchor = 'model train_target(index: Int) -> Int = if train_x(index) < 0 then -1 else 1';
const wrongTarget = 'model train_target(index: Int) -> Int = if train_x(index) < 0 then 1 else 1';

function requireCondition(condition, message) {
  if (!condition) throw new Error(`NN59 Warrant admission: ${message}`);
}

function admit(results, mutated) {
  requireCondition(Array.isArray(results) && results.length === expected.length, 'expected exactly nineteen results');
  for (const [index, [name, kind]] of expected.entries()) {
    const result = results[index];
    requireCondition(result !== null && typeof result === 'object'
      && result.name === name && result.kind === kind, `result ${index} identity/kind differs`);
    const verdict = result.verdict;
    requireCondition(verdict !== null && typeof verdict === 'object', `${name}: missing verdict`);
    // With this fixed source, seed and budget the sole admitted mutant witness
    // is the independently specified negative-target example. Other failures
    // (including interpreter/setup failures) cannot substitute for it.
    const witness = mutated && name === 'known_negative_target';
    const status = witness ? 'fail' : 'pass';
    requireCondition(result.passed === !witness && verdict.outcome === status
      && verdict.status === status, `${name}: incorrect or contradictory verdict`);
    if (witness) requireCondition(verdict.code === 'example-mismatch', `${name}: not the target example mismatch`);
  }
}

export function validateNN59Warrant(source, parseWarrant, executeWarrantModule) {
  requireCondition(typeof source === 'string', 'model source must be text');
  requireCondition(typeof parseWarrant === 'function' && typeof executeWarrantModule === 'function',
    'parser and evaluator functions are required');
  requireCondition(source.split(anchor).length === 2, 'wrong-target mutation anchor must occur exactly once');
  const mutantSource = source.replace(anchor, wrongTarget);
  const options = Object.freeze({ seed: 590059, claimSamples: 128 });
  // Exceptions propagate; a thrown parser/evaluator error is not a mutant win.
  const good = executeWarrantModule(parseWarrant(source), {}, options);
  admit(good, false);
  const mutant = executeWarrantModule(parseWarrant(mutantSource), {}, options);
  admit(mutant, true);
  return { options, good, mutant };
}
