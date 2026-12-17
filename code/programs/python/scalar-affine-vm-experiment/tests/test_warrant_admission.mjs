/** Black-box NN59 qualification tests. Every fixture executes the real CLI and
 * real compiler. Only declared forwarding controls alter evaluator responses;
 * they are not a replacement implementation or a claimed source proof.
 */
import assert from 'node:assert/strict';
import { readFile, mkdtemp, writeFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { spawnSync } from 'node:child_process';
import { test } from 'node:test';

const entry = process.argv[2];
assert(entry, 'pass the qualified compiler entrypoint');
const compilerURL = pathToFileURL(path.resolve(entry)).href;
const modelURL = new URL('../scalar-affine-vm-experiment.warrant', import.meta.url);
const model = await readFile(modelURL, 'utf8');
const runner = await readFile(new URL('./validate_warrant.mjs', import.meta.url), 'utf8');

// Each fixture owns all of its temporary files. The actual runner continues to
// resolve its model relative to itself, exactly as the source-checkout CLI does.
async function fixture({ source = model, transform = '', runnerSource = runner, helperTransform = s => s } = {}) {
  const dir = await mkdtemp(path.join(tmpdir(), 'nn59-admission-'));
  try {
    const testsDir = path.join(dir, 'tests');
    const { mkdir } = await import('node:fs/promises');
    await mkdir(testsDir);
    await writeFile(path.join(dir, 'scalar-affine-vm-experiment.warrant'), source);
    await writeFile(path.join(testsDir, 'validate_warrant.mjs'), runnerSource);
    // After the specified refactor the pure helper is part of the actual CLI
    // closure. Before it exists the RED fixtures still exercise the old CLI.
    const helper = new URL('./warrant_admission.mjs', import.meta.url);
    try { await writeFile(path.join(testsDir, 'warrant_admission.mjs'), helperTransform(await readFile(helper, 'utf8'))); }
    catch (error) { if (error.code !== 'ENOENT') throw error; }
    const adapter = `import assert from 'node:assert/strict';
import { parseWarrant, executeWarrantModule as actual } from ${JSON.stringify(compilerURL)};
export { parseWarrant };
let calls = 0;
export function executeWarrantModule(module, hosts, options) {
 assert.deepEqual(options, { seed: 590059, claimSamples: 128 }, 'admitted evaluation budget');
 calls += 1;
 const results = actual(module, hosts, options);
 ${transform}
 return results;
}`;
    const compiler = path.join(dir, 'compiler.mjs');
    await writeFile(compiler, adapter);
    return spawnSync(process.execPath, [path.join(testsDir, 'validate_warrant.mjs'), compiler],
      { encoding: 'utf8', timeout: 10000 });
  } finally {
    await rm(dir, { recursive: true });
  }
}
function rejected(result, marker = 'NN59 Warrant admission') {
  assert.equal(result.signal, null, result.stderr);
  assert.notEqual(result.status, 0, 'the actual runner incorrectly accepted the altered suite');
  assert(!result.error, `setup/timeout error is not a semantic rejection: ${result.error}`);
  assert(result.stderr.includes(marker), `expected ${marker}, received ${result.stderr}`);
}
function replaceOnce(source, before, after) {
  assert.equal(source.split(before).length, 2, 'test mutation anchor is unique');
  return source.replace(before, after);
}

test('unmodified CLI executes nineteen actual model checks and its wrong-target control', async () => {
  const result = await fixture();
  assert.equal(result.status, 0, result.stderr);
  const report = JSON.parse(result.stdout);
  assert.equal(report.good.length, 19);
  assert.equal(report.good.filter(r => r.kind === 'claim').length, 7);
  assert.equal(report.mutant.find(r => r.name === 'known_negative_target').passed, false);
});

test('real model example rename cannot replace its admitted identity', async () => {
  rejected(await fixture({ source: replaceOnce(model, 'example first_train_row:', 'example renamed_row:') }));
});
test('real model duplicate identity is not an admitted nineteen-result suite', async () => {
  rejected(await fixture({ source: replaceOnce(model, 'example second_train_row:', 'example first_train_row:') }));
});
test('real claim-to-example downgrade cannot preserve admission merely by count', async () => {
  rejected(await fixture({ source: replaceOnce(model, 'claim threshold_tie_is_positive:', 'example threshold_tie_is_positive:') }));
});
test('real removed claim is rejected', async () => {
  rejected(await fixture({ source: replaceOnce(model, '  claim threshold_tie_is_positive:\n    threshold(0) == 1\n', '') }));
});
test('real failing good example is rejected', async () => {
  rejected(await fixture({ source: replaceOnce(model, 'train_x(0) == -2', 'train_x(0) == -3') }));
});
test('repeated wrong-target anchor is rejected even when second occurrence is a comment', async () => {
  const anchor = 'model train_target(index: Int) -> Int = if train_x(index) < 0 then -1 else 1';
  rejected(await fixture({ source: `${model}\n-- ${anchor}\n` }));
});
test('missing wrong-target anchor is rejected', async () => {
  rejected(await fixture({ source: replaceOnce(model, 'model train_target(index: Int)', 'model train_target( index: Int)') }));
});

const resultControls = [
  ['empty good results', 'if (calls === 1) return [];'],
  ['null good results', 'if (calls === 1) return null;'],
  ['malformed result entry', 'if (calls === 1) results[0] = null;'],
  ['extra result', 'if (calls === 1) results.push({...results[0]});'],
  ['truthy passed flag', "if (calls === 1) results[0].passed = 'true';"],
  ['missing pass verdict', 'if (calls === 1) delete results[0].verdict;'],
  ['contradictory pass verdict', "if (calls === 1) results[0].verdict = {outcome:'fail',status:'fail'};"],
  ['wrong result kind', "if (calls === 1) results[0].kind = 'claim';"],
  ['reordered result', 'if (calls === 1) [results[0],results[1]] = [results[1],results[0]];'],
  ['mutant missing result', 'if (calls === 2) results.pop();'],
  ['escaped mutant', "if (calls === 2) for(const r of results) {r.passed=true;r.verdict={outcome:'pass',status:'pass'};}"],
  ['wrong mutant witness', "if (calls === 2) {const target=results.find(r=>r.name==='known_negative_target');target.passed=true;target.verdict={outcome:'pass',status:'pass'};results[0].passed=false;results[0].verdict={outcome:'fail',status:'fail',code:'example-mismatch'};}"],
  ['mutant parser error masquerading as mismatch', "if (calls === 2) results.find(r=>r.name==='known_negative_target').verdict.code='parse-error';"],
  ['mutant contradictory verdict', "if (calls === 2) results.find(r=>r.name==='known_negative_target').verdict={outcome:'pass',status:'pass'};"],
];
for (const [name, transform] of resultControls) {
  test(`forwarded actual evaluator control: ${name}`, async () => rejected(await fixture({ transform })));
}

test('actual compiler parse error propagates without mutant credit', async () => {
  rejected(await fixture({ source: replaceOnce(model, 'warrant scalar_affine_vm_experiment', 'invalid scalar_affine_vm_experiment') }), 'WarrantParserError');
});
test('actual evaluator exception is not mutant rejection evidence', async () => {
  rejected(await fixture({ transform: "if (calls === 2) throw new Error('qualification setup failed');" }), 'qualification setup failed');
});
test('budget observer rejects an actual runner seed downgrade', async () => {
  rejected(await fixture({ helperTransform: s => replaceOnce(s, 'seed: 590059', 'seed: 1') }), 'admitted evaluation budget');
});

test('budget observer rejects an actual helper sample-budget downgrade', async () => {
  rejected(await fixture({ helperTransform: s => replaceOnce(s, 'claimSamples: 128', 'claimSamples: 1') }), 'admitted evaluation budget');
});

test('pure admission rejects nontext source and missing evaluator functions before use', async () => {
  const { validateNN59Warrant } = await import('./warrant_admission.mjs');
  assert.throws(() => validateNN59Warrant(null, () => {}, () => {}), /source must be text/);
  assert.throws(() => validateNN59Warrant(model, null, () => {}), /parser and evaluator functions/);
  assert.throws(() => validateNN59Warrant(model, () => {}, null), /parser and evaluator functions/);
});

test('each admitted result position rejects identity/kind substitution through the real evaluator', async () => {
  const { validateNN59Warrant } = await import('./warrant_admission.mjs');
  const { parseWarrant, executeWarrantModule } = await import(compilerURL);
  // Exhaust the finite admission positions, without substituting a fake
  // evaluator for the actual algebra. These controls change only its results.
  validateNN59Warrant(model, parseWarrant, executeWarrantModule);
  for (let index = 0; index < 19; index += 1) {
    for (const field of ['name', 'kind']) {
      let calls = 0;
      const altered = (...args) => {
        calls += 1;
        const results = executeWarrantModule(...args);
        if (calls === 1) results[index][field] = 'unadmitted';
        return results;
      };
      assert.throws(() => validateNN59Warrant(model, parseWarrant, altered), /identity\/kind differs/);
    }
  }
});
