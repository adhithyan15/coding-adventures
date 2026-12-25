// Tests exercise the real evaluator through an invocation-owned CLI fixture.
// A working positive baseline is required before any negative result is credited.
import assert from 'node:assert/strict';
import { mkdtempSync, mkdirSync, readFileSync, writeFileSync, existsSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { spawnSync } from 'node:child_process';
import test from 'node:test';

const compiler = resolve(process.argv[2]);
const packageDir = resolve(import.meta.dirname, '..');
const original = readFileSync(join(packageDir, 'ml_framework_tf.warrant'), 'utf8');
const actualCompiler = await import(pathToFileURL(compiler).href);

function invoke({ source = original, adapter = '', helperTransform = value => value } = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'tf-warrant-'));
  try {
    mkdirSync(join(dir, 'tools'));
    for (const file of ['validate_warrant.mjs', 'tf_model_contract.mjs']) {
      const from = join(packageDir, 'tools', file);
      if (existsSync(from)) writeFileSync(join(dir, 'tools', file), file === 'tf_model_contract.mjs' ? helperTransform(readFileSync(from, 'utf8')) : readFileSync(from));
    }
    writeFileSync(join(dir, 'ml_framework_tf.warrant'), source);
    let entry = compiler;
    if (adapter) {
      entry = join(dir, 'adapter.mjs');
      writeFileSync(entry, `import {parseWarrant,executeWarrantModule as actual} from ${JSON.stringify(pathToFileURL(compiler).href)};
export {parseWarrant};let calls=0;
export function executeWarrantModule(m,h,o){calls++;${adapter}}
`);
    }
    return spawnSync(process.execPath, [join(dir, 'tools/validate_warrant.mjs'), entry], { encoding: 'utf8' });
  } finally { rmSync(dir, { recursive: true }); }
}
function success() {
  const run = invoke();
  assert.equal(run.status, 0, `baseline runner missing or broken: ${run.stderr}`);
  const report = JSON.parse(run.stdout);
  assert.equal(report.good.length, 8);
  assert.equal(report.lastWrite.length, 8);
  assert.equal(report.wrongRow.length, 8);
  assert.deepEqual(report.options, { seed: 20261212, claimSamples: 128 });
  return report;
}
function reject(options) {
  success();
  const run = invoke(options);
  assert.notEqual(run.status, 0, 'actual runner accepted a weakened suite/control');
  assert.equal(run.stdout, '', 'a rejected invocation must not emit an accepted report');
}

test('actual model and both independent host controls are admitted', success);
for (const [name, change] of [
  ['removed example', s => s.replace(/  example lookup_row_zero:\n    [^\n]+\n/, '')],
  ['removed claim', s => s.replace(/  claim lookup_component_matches_model:\n    [^\n]+\n/, '')],
  ['renamed example', s => s.replace('example lookup_row_zero:', 'example renamed:')],
  ['duplicate identity', s => s.replace('example lookup_row_one:', 'example lookup_row_zero:')],
  ['claim downgrade', s => s.replace(/  claim lookup_component_matches_model:\n    [^\n]+/, '  example lookup_component_matches_model:\n    1 == 1')],
  ['extra example', s => s + '\n  example extra:\n    1 == 1\n'],
  ['parser error', () => 'not a warrant'],
]) {
  test(name + ' fails closed through the actual parser/evaluator', () => {
    const source = change(original);
    if (name !== 'parser error') actualCompiler.parseWarrant(source);
    reject({ source });
  });
}
for (const [name, adapter] of [
  ['empty result', 'return [];'],
  ['nonarray result', 'return null;'],
  ['missing result record', 'const r=actual(m,h,o);r[0]=null;return r;'],
  ['missing verdict', 'const r=actual(m,h,o);delete r[0].verdict;return r;'],
  ['contradictory result', 'const r=actual(m,h,o);r[0].passed=false;return r;'],
  ['contradictory verdict', "const r=actual(m,h,o);r[0].verdict.status='fail';return r;"],
  ['wrong semantic failure code', "const r=actual(m,h,o);if(calls>1)for(const x of r)if(!x.passed)x.verdict.code='unknown-operation';return r;"],
  ['wrong failure identity', "const r=actual(m,h,o);if(calls===2){r[4]={...r[4],passed:true,verdict:{outcome:'pass',status:'pass'}};r[0]={...r[0],passed:false,verdict:{outcome:'fail',status:'fail',code:'example-mismatch'}};}return r;"],
  ['unexpected secondary failure', "const r=actual(m,h,o);if(calls===2)r[0]={...r[0],passed:false,verdict:{outcome:'fail',status:'fail',code:'example-mismatch'}};return r;"],
  ['last-write host escaped', 'if(calls===2)h={...h,scatter_component:(a,b,t,x,y)=>(a===t?x:0n)+(b===t?y:0n)};return actual(m,h,o);'],
  ['wrong-row host escaped', 'if(calls===3)h={...h,lookup_component:(a,b,c)=>c?b:a};return actual(m,h,o);'],
  ['evaluator exception', "throw new Error('independent evaluator sentinel');"],
  ['sampling policy mismatch observer', "if(o.seed!==20261212||o.claimSamples!==128)throw new Error('budget differs');return actual(m,h,o);"],
]) {
  if (name === 'sampling policy mismatch observer') {
    test('every real evaluation receives the specified frozen sampling policy', () => {
      success();const run=invoke({adapter});assert.equal(run.status,0,run.stderr);
    });
  } else test(name + ' is not accepted as model evidence', () => reject({ adapter }));
}

test('each of eight identities and kinds is independently required', () => {
  success();
  for(const call of [1,2,3])for(let i=0;i<8;i++)for(const field of ['name','kind'])reject({adapter:`const r=actual(m,h,o);if(calls===${call})r[${i}].${field}='substituted';return r;`});
});

test('pure helper validates collaborators and propagates actual evaluator exceptions', async () => {
  const {validateTFWarrant} = await import('../tools/tf_model_contract.mjs');
  const {parseWarrant,executeWarrantModule} = actualCompiler;
  assert.throws(()=>validateTFWarrant(null,parseWarrant,executeWarrantModule),/source/);
  assert.throws(()=>validateTFWarrant(original,null,executeWarrantModule),/parser/);
  assert.throws(()=>validateTFWarrant(original,parseWarrant,null),/parser/);
  assert.throws(()=>validateTFWarrant(original,parseWarrant,()=>{throw new Error('sentinel');}),/sentinel/);
});

// These collaborator-boundary checks use actual evaluator results before
// changing exactly one field. They also measure the pure helper directly;
// subprocess execution is not silently counted as helper coverage.
test('pure boundary rejects malformed records and altered controls', async () => {
  const { validateTFWarrant } = await import('../tools/tf_model_contract.mjs');
  const { parseWarrant, executeWarrantModule } = actualCompiler;
  const report = validateTFWarrant(original, parseWarrant, executeWarrantModule);
  assert.equal(report.good.length, 8);
  const transforms = [
    () => null, () => [], r => r.slice(1),
    r => { r[0] = null; return r; }, r => { r[0] = 4; return r; },
    r => { r[0] = []; return r; }, r => { r[0].name='wrong';return r; },
    r => { r[0].kind='claim';return r; }, r => { r[0].verdict=null;return r; },
    r => { r[0].verdict=4;return r; }, r => { r[0].verdict=[];return r; },
    r => { r[0].passed=false;return r; },
    r => { r[0].verdict.outcome='fail';return r; },
    r => { r[0].verdict.status='fail';return r; },
  ];
  for(const change of transforms) assert.throws(()=>validateTFWarrant(original,parseWarrant,
    (m,h,o)=>change(executeWarrantModule(m,h,o))),/TF Warrant admission/);
  for(const call of [2,3])for(const index of call===2?[4,7]:[0,1,6]) {
    let count=0;
    assert.throws(()=>validateTFWarrant(original,parseWarrant,(m,h,o)=>{
      const r=executeWarrantModule(m,h,o);
      if(++count===call)r[index].verdict.code='unknown-operation';
      return r;
    }),/intended semantic counterexample/);
  }
  for(const call of [2,3]) {
    let count=0;
    assert.throws(()=>validateTFWarrant(original,parseWarrant,(m,h,o)=>{
      const r=executeWarrantModule(m,h,o);
      if(++count===call)r[3].passed=false;
      return r;
    }),/unexpected or contradictory/);
  }
});

for(const [anchor, replacement] of [
  ['seed: 20261212', 'seed: 20261211'],
  ['claimSamples: 128', 'claimSamples: 1'],
])test('policy observer detects actual helper mutation: '+anchor,()=>{
  success();
  const run=invoke({
    helperTransform:s=>{assert.equal(s.split(anchor).length,2);return s.replace(anchor,replacement);},
    adapter:"if(o.seed!==20261212||o.claimSamples!==128)throw new Error('budget differs');return actual(m,h,o);",
  });
  assert.notEqual(run.status,0);assert.equal(run.stdout,'');assert.match(run.stderr,/budget differs/);
});

for(const missing of [false,true])test('CLI requires a loadable explicit compiler: '+missing,()=>{
  const dir=mkdtempSync(join(tmpdir(),'tf-missing-compiler-'));
  try {
    const args=missing?[join(dir,'absent-compiler.mjs')]:[];
    const run=spawnSync(process.execPath,[join(packageDir,'tools/validate_warrant.mjs'),...args],{encoding:'utf8'});
    assert.notEqual(run.status,0);assert.equal(run.stdout,'');
  } finally { rmSync(dir,{recursive:true}); }
});
