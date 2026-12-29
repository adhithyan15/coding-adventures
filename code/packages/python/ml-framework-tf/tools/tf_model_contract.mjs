// A deliberately small, source-unbound integer model admission boundary.
// Source text and two trusted compiler functions are supplied by the caller;
// importing this helper performs no filesystem, process or other host access.
const expected = [
  ['lookup_row_zero', 'example'], ['lookup_row_one', 'example'],
  ['scatter_no_hit', 'example'], ['scatter_single_hit', 'example'],
  ['scatter_duplicate_rows_sum', 'example'], ['scatter_distinct_rows', 'example'],
  ['lookup_component_matches_model', 'claim'], ['scatter_component_matches_model', 'claim'],
];
const lastFailures = ['scatter_duplicate_rows_sum', 'scatter_component_matches_model'];
const rowFailures = ['lookup_row_zero', 'lookup_row_one', 'lookup_component_matches_model'];
function requireCondition(ok, detail) {
  if (!ok) throw new Error(`TF Warrant admission: ${detail}`);
}
function admit(results, failures) {
  requireCondition(Array.isArray(results) && results.length === expected.length, 'expected exactly eight results');
  for (const [index, [name, kind]] of expected.entries()) {
    const result = results[index];
    requireCondition(result !== null && typeof result === 'object' && !Array.isArray(result)
      && result.name === name && result.kind === kind, `result ${index} identity/kind differs`);
    const verdict = result.verdict;
    requireCondition(verdict !== null && typeof verdict === 'object' && !Array.isArray(verdict), `${name}: missing verdict`);
    const witness = failures.includes(name);
    const status = witness ? 'fail' : 'pass';
    requireCondition(result.passed === !witness && verdict.outcome === status
      && verdict.status === status, `${name}: unexpected or contradictory verdict`);
    if (witness) requireCondition(verdict.code === (kind === 'example' ? 'example-mismatch' : 'claim-counterexample'),
      `${name}: not the intended semantic counterexample`);
  }
}

// Selection uses a two-entry array, independently of the model conditional.
// Scatter uses a small procedural fold rather than copying its model equation.
const correctHost = Object.freeze({
  lookup_component: (zero, one, chooseOne) => [zero, one][Number(chooseOne)],
  scatter_component: (first, second, target, firstGradient, secondGradient) => {
    let total = 0n;
    for (const [row, gradient] of [[first, firstGradient], [second, secondGradient]]) {
      if (row === target) total += gradient;
    }
    return total;
  },
});
const lastWriteHost = Object.freeze({
  ...correctHost,
  scatter_component: (first, second, target, firstGradient, secondGradient) => {
    let last = 0n;
    for (const [row, gradient] of [[first, firstGradient], [second, secondGradient]]) {
      if (row === target) last = gradient;
    }
    return last;
  },
});
const wrongRowHost = Object.freeze({
  ...correctHost,
  lookup_component: (zero, one, chooseOne) => [zero, one][Number(!chooseOne)],
});

export function validateTFWarrant(source, parseWarrant, executeWarrantModule) {
  requireCondition(typeof source === 'string', 'model source must be text');
  requireCondition(typeof parseWarrant === 'function' && typeof executeWarrantModule === 'function',
    'parser and evaluator functions are required');
  const options = Object.freeze({ seed: 20261212, claimSamples: 128 });
  // Exceptions propagate. The evaluator's parse/setup errors cannot stand in
  // for the exact named semantic failures required from the two faulty hosts.
  const good = executeWarrantModule(parseWarrant(source), correctHost, options);
  admit(good, []);
  const lastWrite = executeWarrantModule(parseWarrant(source), lastWriteHost, options);
  admit(lastWrite, lastFailures);
  const wrongRow = executeWarrantModule(parseWarrant(source), wrongRowHost, options);
  admit(wrongRow, rowFailures);
  return { options, good, lastWrite, wrongRow };
}
