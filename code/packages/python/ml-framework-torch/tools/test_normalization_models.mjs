/** Actual CLI regressions. Fixtures copy the current runner, never a reimplementation. */
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readFileSync, writeFileSync, mkdtempSync, mkdirSync, existsSync, copyFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { spawnSync } from 'node:child_process';
const compiler = resolve(process.argv[2] ?? '');
assert(process.argv[2], 'supply compiler dist/index.js');
const { parseWarrant } = await import(pathToFileURL(compiler).href);
const source = readFileSync(new URL('../ml_framework_torch_normalization.warrant', import.meta.url), 'utf8');
const embedding = readFileSync(new URL('../ml_framework_torch.warrant', import.meta.url), 'utf8');
// A minimal valid historical model isolates admission failures from the separately
// reproduced merged-host integration failure; this is never installed as source.
const arithmeticEmbedding = 'warrant isolated_embedding\n  example arithmetic:\n    1 == 1\n';
function run(model = source, transform = '', embeddingFixture = arithmeticEmbedding) {
  // A fixture parser error must never masquerade as admission rejection.
  parseWarrant(model);
  parseWarrant(embeddingFixture);
  const dir = mkdtempSync(join(tmpdir(), 'nn60-admission-'));
  try {
    mkdirSync(join(dir, 'tools'));
    copyFileSync(new URL('./check_normalization_models.mjs', import.meta.url), join(dir, 'tools/check_normalization_models.mjs'));
    const helper = new URL('./normalization_model_contract.mjs', import.meta.url);
    if (existsSync(helper)) copyFileSync(helper, join(dir, 'tools/normalization_model_contract.mjs'));
    writeFileSync(join(dir, 'ml_framework_torch_normalization.warrant'), model);
    writeFileSync(join(dir, 'ml_framework_torch.warrant'), embeddingFixture);
    let entry = compiler;
    if (transform) {
      entry = join(dir, 'compiler.mjs');
      writeFileSync(entry, `import * as real from ${JSON.stringify(pathToFileURL(compiler).href)};\nexport const parseWarrant = real.parseWarrant;\nexport function executeWarrantModule(m,h,o) { const results=real.executeWarrantModule(m,h,o); ${transform} }\n`);
    }
    const result = spawnSync(process.execPath, [join(dir, 'tools/check_normalization_models.mjs'), entry], { encoding: 'utf8', timeout: 10000 });
    assert.ifError(result.error);
    return result;
  } finally { rmSync(dir, { recursive: true }); }
}
function refused(result) { assert.notEqual(result.status, 0, `unexpected admission:\n${result.stdout}`); }
test('merged embedding is validated separately; normalization CLI succeeds', () => {
  const result = run(source, '', embedding);
  assert.equal(result.status, 0, result.stderr);
});
test('missing example rejected', () => refused(run(source.replace(/  example ln_nonuniform_row2_dx0_is_210_over_1331:\n[^\n]*\n/, ''))));
test('missing claim rejected', () => refused(run(source.replace(/  claim layer_norm_bias_gradient_adds_rows:\n[^\n]*\n/, ''))));
test('renamed example rejected', () => refused(run(source.replace('example ln_bias_gradient_sums_rows:', 'example renamed_check:'))));
test('extra passing example rejected', () => refused(run(source + '\n  example extra_check:\n    2 == 2\n')));
test('duplicate example name rejected', () => refused(run(source.replace('example ln_bias_gradient_sums_rows:', 'example ln_weight_gradient_feature0_is_36_over_143:'))));
test('claim downgraded to passing example rejected', () => refused(run(source.replace(/  claim layer_norm_bias_gradient_adds_rows:\n[^\n]*\n/, '  example layer_norm_bias_gradient_adds_rows:\n    layer_norm_dbias(1, 2) == 3\n'))));
test('empty results rejected', () => refused(run(source, 'return [];')));
test('renamed compiler result rejected', () => refused(run(source, "return results.map(r=>r.name==='ln_bias_gradient_sums_rows'?{...r,name:'other'}:r);")));
test('compiler kind conversion rejected', () => refused(run(source, "return results.map(r=>r.name==='layer_norm_bias_gradient_adds_rows'?{...r,kind:'example'}:r);")));
test('malformed passed flag rejected', () => refused(run(source, "return results.map(r=>({...r,passed:'yes'}));")));
test('unexpected panic cannot count as a mutant oracle failure', () => refused(run(source, "return results.map(r=>r.passed?r:{...r,verdict:{outcome:'fail',status:'fail',code:'example-panic',detail:'setup'}});")));
test('escaped mutant is rejected', () => refused(run(source, "return results.map(r=>({...r,passed:true,verdict:{outcome:'pass',status:'pass'}}));")));
test('runner fixes actual compiler sample and seed options', () => {
  const result = run(source, "if(o.seed!==20261213||o.claimSamples!==128)throw Error('wrong budget');return results;");
  assert.equal(result.status, 0, result.stderr);
});
test('missing unique mutation anchor rejected', () => refused(run(source.replace('inv_num * ((gamma0 * g0 - gamma1 * g1) * d * d - z0 * (gamma0 * g0 * z0 + gamma1 * g1 * z1))', 'inv_num * ( (gamma0 * g0 - gamma1 * g1) * d * d - z0 * (gamma0 * g0 * z0 + gamma1 * g1 * z1))'))));
