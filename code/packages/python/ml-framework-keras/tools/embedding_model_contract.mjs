/** NN56 development-tool admission. No files, imports, clocks or process access.
 * The explicit compiler is trusted and separately qualified. Transcript checks
 * establish this bounded model/host contract, not compiler honesty or Python
 * source equivalence. Results may reorder; their identity/kind set may not.
 */
const expected = new Map([
  ['selected_row_receives_gradient', 'example'],
  ['unselected_row_receives_zero', 'example'],
  ['negative_upstream_is_preserved', 'example'],
  ['zero_upstream_stays_zero', 'example'],
  ['repeated_lookup_contributions_sum', 'example'],
  ['empty_lookup_has_no_contribution', 'example'],
  ['contribution_matches_model', 'claim'],
]);
const witnesses = new Set([
  'selected_row_receives_gradient', 'negative_upstream_is_preserved',
  'repeated_lookup_contributions_sum', 'contribution_matches_model',
]);
function requireValue(condition, message) {
  if (!condition) throw new Error(`Keras model admission: ${message}`);
}
function admit(results, faulty) {
  requireValue(Array.isArray(results) && results.length === expected.size, 'expected exactly seven checks');
  const seen = new Set();
  for (const result of results) {
    requireValue(result !== null && typeof result === 'object' && !Array.isArray(result), 'malformed check');
    requireValue(expected.has(result.name) && !seen.has(result.name), 'missing, extra, renamed or duplicate check');
    requireValue(result.kind === expected.get(result.name), 'changed example/claim kind');
    const fail = faulty && witnesses.has(result.name);
    const status = fail ? 'fail' : 'pass';
    const verdict = result.verdict;
    requireValue(verdict !== null && typeof verdict === 'object' && !Array.isArray(verdict), 'missing verdict');
    requireValue(result.passed === !fail && verdict.outcome === status && verdict.status === status,
      `${result.name}: wrong or contradictory verdict`);
    if (fail) {
      const code = result.kind === 'claim' ? 'claim-counterexample' : 'example-mismatch';
      requireValue(verdict.code === code, `${result.name}: not the intended semantic failure`);
    }
    seen.add(result.name);
  }
  return results;
}
export function validateKerasEmbeddingModel(source, compiler) {
  requireValue(typeof source === 'string', 'model text required');
  requireValue(typeof compiler?.parseWarrant === 'function' && typeof compiler?.executeWarrantModule === 'function',
    'parser and evaluator functions required');
  const options = Object.freeze({ seed: 20261213, claimSamples: 128 });
  // This host routes an event into one of two buckets. Its implementation is
  // independent of the Warrant model's conditional contribution expression.
  const contribution = (selected, requested, upstream) => {
    const buckets = [0n, 0n];
    buckets[Number(selected)] += upstream;
    return buckets[Number(requested)];
  };
  const goodHosts = Object.freeze({ row_contribution_op: contribution });
  const zeroHosts = Object.freeze({ row_contribution_op: () => 0n });
  const evaluate = hosts => compiler.executeWarrantModule(compiler.parseWarrant(source), hosts, options);
  // Exceptions propagate: import, parser, host or evaluator failure cannot be
  // counted as a successful negative control. Both runs use the actual source.
  const results = admit(evaluate(goodHosts), false);
  const mutant = admit(evaluate(zeroHosts), true);
  return { options, results, negativeControl: { name: 'zero_operation_host', failed: mutant.filter(r => !r.passed).map(r => r.name) } };
}
