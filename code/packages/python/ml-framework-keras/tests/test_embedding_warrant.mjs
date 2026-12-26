/** Real compiler/CLI admission regressions, kept separate from Python autograd. */
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readFileSync, existsSync, copyFileSync, mkdirSync, mkdtempSync, writeFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { spawnSync } from 'node:child_process';
const compilerPath = resolve(process.argv[2]);
const compilerURL = pathToFileURL(compilerPath).href;
const compiler = await import(compilerURL);
const source = readFileSync('ml_framework_keras.warrant', 'utf8');
function invoke(model = source, rewrite = '', observer = '', helperEdit = text => text) {
  compiler.parseWarrant(model); // Syntax errors are never admission evidence.
  const directory = mkdtempSync(join(tmpdir(), 'keras-warrant-'));
  try {
    mkdirSync(join(directory, 'tools'));
    for (const name of ['validate_embedding_model.mjs', 'embedding_model_contract.mjs']) {
      const original = join('tools', name);
      if (existsSync(original)) {
        copyFileSync(original, join(directory, original));
        if (name === 'embedding_model_contract.mjs') writeFileSync(join(directory, original), helperEdit(readFileSync(original, 'utf8')));
      }
    }
    writeFileSync(join(directory, 'ml_framework_keras.warrant'), model);
    let selected = compilerPath;
    if (rewrite || observer) {
      selected = join(directory, 'compiler.mjs');
      writeFileSync(selected, `import * as real from ${JSON.stringify(compilerURL)};
export const parseWarrant = real.parseWarrant;
let calls = 0;
export function executeWarrantModule(...args) {
 calls++; ${observer}
 const results = real.executeWarrantModule(...args);
 ${rewrite}
 return results;
}`);
    }
    return spawnSync(process.execPath, [join(directory, 'tools/validate_embedding_model.mjs'), selected], { cwd: directory, encoding: 'utf8' });
  } finally { rmSync(directory, { recursive: true }); }
}
function rejected(result) {
  assert.notEqual(result.status, 0, 'actual runner incorrectly accepted altered suite');
  assert.equal(result.stdout, '', 'rejected suite must not print a report');
  assert.match(result.stderr, /Keras model admission:/, 'failure must reach admission, not missing CLI/setup');
}
test('real CLI admits exact suite and named zero-host witness', () => {
  const result = invoke(); assert.equal(result.status, 0, result.stderr);
  const report = JSON.parse(result.stdout);
  assert.deepEqual(report.options, { seed: 20261213, claimSamples: 128 });
  assert.equal(report.results.length, 7);
  assert.deepEqual(report.negativeControl.failed.sort(), [
    'selected_row_receives_gradient', 'negative_upstream_is_preserved',
    'repeated_lookup_contributions_sum', 'contribution_matches_model',
  ].sort());
});
for (const [name, edit] of [
  ['renamed example', s => s.replace('example selected_row_receives_gradient:', 'example renamed_selected:')],
  ['missing example', s => s.replace(/  example empty_lookup_has_no_contribution:[^]*?== 0\n/, '')],
  ['extra example', s => s + '\n  example extra_check:\n    row_contribution_op(true, true, 2) == 2\n'],
  ['claim downgraded to passing example', s => s.replace(/  claim contribution_matches_model:[^]*/, '  example contribution_matches_model:\n    row_contribution_op(true, true, 1) == 1\n')],
]) test(name, () => rejected(invoke(edit(source))));
for (const [name, rewrite] of [
  ['empty transcript', 'return [];'],
  ['null transcript', 'return null;'],
  ['duplicate result', 'results[1] = results[0];'],
  ['renamed result', 'results[0].name = "forged";'],
  ['wrong kind', 'results[6].kind = "example";'],
  ['missing verdict', 'delete results[0].verdict;'],
  ['contradictory verdict', 'results[0].verdict.status = "unknown";'],
  ['wrong semantic failure', 'if (calls === 2) results[0].verdict.code = "panic";'],
  ['unexpected mutant failure', 'if(calls===2){ results[1].passed=false; results[1].verdict={outcome:"fail",status:"fail",code:"example-mismatch"};}'],
  ['escaped mutant', 'if(calls===2) return real.executeWarrantModule(args[0], {row_contribution_op:(a,b,g)=>a===b?g:0n},args[2]);'],
]) test(name, () => rejected(invoke(source, rewrite)));
test('real evaluator sees exact budget on both host runs', () => {
 const result=invoke(source, '', 'if(args[2].seed!==20261213||args[2].claimSamples!==128)throw Error("wrong budget");');
 assert.equal(result.status,0,result.stderr);
});
test('result order is irrelevant to exact identity admission', () => {
 const result=invoke(source, 'results.reverse();'); assert.equal(result.status,0,result.stderr);
});

// Direct collaborators still run the real parser/evaluator; only returned
// transcripts are perturbed. This measures the pure helper separately from
// child-process CLI execution, whose coverage is not inferred.
const { validateKerasEmbeddingModel } = await import('../tools/embedding_model_contract.mjs');
function modified(change, when = 1) {
 let call = 0;
 return {
  parseWarrant: compiler.parseWarrant,
  executeWarrantModule(...args) {
   const result = compiler.executeWarrantModule(...args);
   call++;
   return call === when ? change(result) : result;
  },
 };
}
test('pure contract routes each independent event and pins policy on both calls', () => {
 let call=0;
 const wrapped={parseWarrant:compiler.parseWarrant,executeWarrantModule(...args){
  call++; assert.deepEqual(args[2],{seed:20261213,claimSamples:128}); assert(Object.isFrozen(args[2]));
  const host=args[1].row_contribution_op;
  for(const [selected,requested,match] of [[false,false,true],[false,true,false],[true,false,false],[true,true,true]]) {
   for(const upstream of [-9n,-1n,0n,1n,7n]) assert.equal(host(selected,requested,upstream),call===1&&match?upstream:0n);
  }
  return compiler.executeWarrantModule(...args);
 }};
 const result=validateKerasEmbeddingModel(source,wrapped);assert.equal(call,2);assert.equal(result.results.length,7);
});
test('pure boundary rejects missing text and compiler bindings',()=>{
 for(const value of [null,3,{}]) assert.throws(()=>validateKerasEmbeddingModel(value,compiler),/model text/);
 for(const value of [null,{}, {parseWarrant:compiler.parseWarrant},{executeWarrantModule:compiler.executeWarrantModule}]) assert.throws(()=>validateKerasEmbeddingModel(source,value),/parser and evaluator/);
});
for(const [name,change] of [
 ['nonobject check',r=>{r[0]=3;return r;}],
 ['null check',r=>{r[0]=null;return r;}],
 ['array check',r=>{r[0]=[];return r;}],
 ['null verdict',r=>{r[0].verdict=null;return r;}],
 ['array verdict',r=>{r[0].verdict=[];return r;}],
 ['string pass flag',r=>{r[0].passed='true';return r;}],
 ['wrong verdict outcome',r=>{r[0].verdict.outcome='unknown';return r;}],
 ['claim setup failure',r=>{r[6].verdict.code='panic';return r;}],
]) test(name,()=>assert.throws(()=>validateKerasEmbeddingModel(source,modified(change,name==='claim setup failure'?2:1)),/Keras model admission:/));
test('every name and kind is protected in correct and faulty transcripts',()=>{
 let controls=0;
 for(const call of [1,2]) for(let index=0;index<7;index++) for(const key of ['name','kind']) {
  const mutate=r=>{r[index][key]='replaced';return r;};
  assert.throws(()=>validateKerasEmbeddingModel(source,modified(mutate,call)),/Keras model admission:/); controls++;
 }
 assert.equal(controls,28);
});
test('parser and evaluator exceptions propagate without mutant credit',()=>{
 assert.throws(()=>validateKerasEmbeddingModel(source,{...compiler,parseWarrant(){throw Error('parse boundary');}}),/parse boundary/);
 for(const failCall of [1,2]) {
  let calls=0;const wrapped={...compiler,executeWarrantModule(...args){if(++calls===failCall)throw Error('evaluator boundary');return compiler.executeWarrantModule(...args);}};
  assert.throws(()=>validateKerasEmbeddingModel(source,wrapped),/evaluator boundary/);assert.equal(calls,failCall);
 }
});
test('CLI requires exactly one compiler argument and emits no partial report',()=>{
 const run=spawnSync(process.execPath,['tools/validate_embedding_model.mjs'],{encoding:'utf8'});
 assert.notEqual(run.status,0);assert.equal(run.stdout,'');assert.match(run.stderr,/usage:/);
 const missing=spawnSync(process.execPath,['tools/validate_embedding_model.mjs','./missing-compiler.mjs'],{encoding:'utf8'});
 assert.notEqual(missing.status,0);assert.equal(missing.stdout,'');assert.match(missing.stderr,/ERR_MODULE_NOT_FOUND/);
});

for(const [key,value] of [['seed',20261213],['claimSamples',128]]) test(`budget observer rejects actual helper ${key} drift`,()=>{
 const result=invoke(source,'','if(args[2].seed!==20261213||args[2].claimSamples!==128)throw Error("budget observer mismatch");',text=>{
  const anchor=`${key}: ${value}`;assert.equal(text.split(anchor).length,2);return text.replace(anchor,`${key}: 1`);
 });
 assert.notEqual(result.status,0);assert.equal(result.stdout,'');assert.match(result.stderr,/budget observer mismatch/);
});
