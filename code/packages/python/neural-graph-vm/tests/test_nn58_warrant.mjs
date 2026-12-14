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
const { validateNN58Warrant, PROFILE } = await import('./nn58_warrant_contract.mjs');

async function invoke(text, transform = 'return results;', helperChange = null) {
  compiler.parseWarrant(text); // Valid weakened fixtures must really parse.
  const temp = await mkdtemp(join(tmpdir(), 'nn58-admission-'));
  try {
    await cp(here, join(temp, 'tests'), { recursive: true });
    if (helperChange) {
      const helper = join(temp, 'tests/nn58_warrant_contract.mjs');
      await writeFile(helper, helperChange(await readFile(helper, 'utf8')));
    }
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

test('pure helper rejects invalid collaborators and ambiguous mutation anchors', () => {
  for (const args of [[null, compiler.parseWarrant, compiler.executeWarrantModule],
    [source, null, compiler.executeWarrantModule], [source, compiler.parseWarrant, null]]) {
    assert.throws(() => validateNN58Warrant(...args), /NN58 Warrant admission/);
  }
  assert.throws(() => validateNN58Warrant(source.replace('model weight_gradient', 'model renamed_gradient'),
    compiler.parseWarrant, compiler.executeWarrantModule), /anchor/);
  assert.throws(() => validateNN58Warrant(source + '\n' + source, compiler.parseWarrant,
    compiler.executeWarrantModule), /anchor/);
});
test('all twelve identities and kinds are guarded in all three actual evaluator stages', () => {
  for (const stage of [0, 1, 2]) for (const index of PROFILE.keys()) for (const field of ['name', 'kind']) {
    let call = 0;
    assert.throws(() => validateNN58Warrant(source, compiler.parseWarrant, (...args) => {
      const values = compiler.executeWarrantModule(...args);
      return call++ === stage ? values.map((value, i) => i === index
        ? { ...value, [field]: 'substituted' } : value) : values;
    }), /identity\/kind/);
  }
});
test('malformed and contradictory transcript guards are live in the pure helper', () => {
  for (const transform of [() => null, values => values.map((v, i) => i === 0 ? null : v),
    values => values.map((v, i) => i === 0 ? { ...v, verdict: null } : v),
    values => values.map((v, i) => i === 0 ? { ...v, passed: 1 } : v),
    values => values.map((v, i) => i === 0 ? { ...v, verdict: { ...v.verdict, outcome: 'fail' } } : v),
    values => values.map((v, i) => i === 0 ? { ...v, verdict: { ...v.verdict, code: 'setup-error' } } : v)]) {
    assert.throws(() => validateNN58Warrant(source, compiler.parseWarrant,
      (...args) => transform(compiler.executeWarrantModule(...args))), /NN58 Warrant admission/);
  }
  let call = 0;
  assert.throws(() => validateNN58Warrant(source, compiler.parseWarrant, (...args) => {
    const values = compiler.executeWarrantModule(...args);
    return call++ === 1 ? values.map(v => !v.passed
      ? { ...v, verdict: { ...v.verdict, code: 'setup-error' } } : v) : values;
  }), /intended semantic/);
});
test('actual fixed sampler options are frozen at every evaluator call', () => {
  let calls = 0;
  validateNN58Warrant(source, compiler.parseWarrant, (module, hosts, options) => {
    assert.deepEqual(options, { seed: 58, claimSamples: 128 });
    assert.equal(Object.isFrozen(options), true);
    assert.throws(() => { options.claimSamples = 1; }, TypeError);
    calls++;
    return compiler.executeWarrantModule(module, hosts, options);
  });
  assert.equal(calls, 3);
});
test('parser and evaluator exceptions propagate without mutant credit', () => {
  assert.throws(() => validateNN58Warrant(source, () => { throw Error('parser sentinel'); },
    compiler.executeWarrantModule), /parser sentinel/);
  assert.throws(() => validateNN58Warrant(source, compiler.parseWarrant,
    () => { throw Error('evaluator sentinel'); }), /evaluator sentinel/);
});
test('actual disabled-guard control is killed by the renamed-model assertion', async () => {
  const result = await invoke(source.replace('example affine_prediction:', 'example renamed_prediction:'),
    'return results;', helper => {
      assert.equal(helper.split('if (!condition)').length, 2);
      return helper.replace('if (!condition)', 'if (false)');
    });
  assert.equal(result.status, 0, result.stderr);
  assert.throws(() => assert.notEqual(result.status, 0, 'renamed model was accepted'),
    /renamed model was accepted/);
});
for (const [from, to] of [['seed: 58', 'seed: 59'], ['claimSamples: 128', 'claimSamples: 1']]) {
  test(`actual budget observer rejects helper drift ${from}`, async () => {
    const result = await invoke(source, 'return results;', helper => helper.replace(from, to));
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, /budget drift/);
  });
}
