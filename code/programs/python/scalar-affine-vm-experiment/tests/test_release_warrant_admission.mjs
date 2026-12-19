/** Actual CLI/evaluator controls for the separate release-size projection. */
import assert from 'node:assert/strict';
import { existsSync } from 'node:fs';
import { readFile, mkdtemp, mkdir, writeFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { spawnSync } from 'node:child_process';
import { test } from 'node:test';
const entry=process.argv[2];
assert(entry,'explicit qualified compiler entry required');
const runnerURL=new URL('./validate_release_warrant.mjs',import.meta.url);
const helperURL=new URL('./release_warrant_admission.mjs',import.meta.url);
const modelURL=new URL('../release-descriptor.warrant',import.meta.url);
const model=await readFile(modelURL,'utf8');
const compilerURL=pathToFileURL(path.resolve(entry)).href;

async function fixture({source=model,transform='',helperTransform=s=>s}={}) {
  assert(existsSync(runnerURL) && existsSync(helperURL),'new public release Warrant CLI/helper are not implemented');
  const dir=await mkdtemp(path.join(tmpdir(),'nn59-release-warrant-'));
  try {
    await mkdir(path.join(dir,'tests'));
    await writeFile(path.join(dir,'release-descriptor.warrant'),source);
    await writeFile(path.join(dir,'tests/validate_release_warrant.mjs'),await readFile(runnerURL,'utf8'));
    await writeFile(path.join(dir,'tests/release_warrant_admission.mjs'),helperTransform(await readFile(helperURL,'utf8')));
    const adapter=`import assert from 'node:assert/strict';
import {parseWarrant,executeWarrantModule as actual} from ${JSON.stringify(compilerURL)};
export {parseWarrant}; let calls=0;
export function executeWarrantModule(module,hosts,options) {
 assert.deepEqual(options,{seed:590060,claimSamples:128},'release evaluation budget');
 calls++; const results=actual(module,hosts,options); ${transform}; return results;
}`;
    await writeFile(path.join(dir,'compiler.mjs'),adapter);
    return spawnSync(process.execPath,[path.join(dir,'tests/validate_release_warrant.mjs'),path.join(dir,'compiler.mjs')],{encoding:'utf8',timeout:10000});
  } finally { await rm(dir,{recursive:true}); }
}
function reject(result,marker='release Warrant admission') {
 assert.equal(result.signal,null,result.stderr); assert(!result.error,String(result.error));
 assert.notEqual(result.status,0,'altered real runner unexpectedly succeeded');
 assert(result.stderr.includes(marker),result.stderr);
}

test('new CLI actually evaluates four exact results and both named semantic controls',async()=>{
 const result=await fixture();assert.equal(result.status,0,result.stderr);
 const report=JSON.parse(result.stdout);assert.deepEqual(report.options,{seed:590060,claimSamples:128});
 assert.equal(report.good.length,4);assert.equal(report.mutants.length,2);
 assert.equal(report.mutants[0][0].name,'exact_ten_assets');assert.equal(report.mutants[0][0].passed,false);
 assert.equal(report.mutants[1][1].name,'oversized_descriptor_rejected');assert.equal(report.mutants[1][1].passed,false);
});

test('actual evaluator responses reject missing/extra/duplicate/renamed/kind/verdict weakening',async()=>{
 const transforms=[`return [];`,`return null;`,`return {};`,`results.pop();`,`results.push(structuredClone(results[0]));`];
 for(let i=0;i<4;i++)for(const change of [
  `results[${i}].name='renamed';`, `results[${i}]=structuredClone(results[0]);`,
  `results[${i}].kind=${i<2?"'claim'":"'example'"};`, `results[${i}].passed=NaN;`,
  `results[${i}].verdict.status='unknown';`, `results[${i}].extra=Infinity;`,
  `results[${i}].verdict=null;`,
 ]) {if(change===`results[0]=structuredClone(results[0]);`)continue;transforms.push(change);}
 for(const transform of transforms)reject(await fixture({transform}));
});

test('actual semantic mutants cannot be escaped, redirected or confused with setup failure',async()=>{
 for(const transform of [
  `if(calls===2)results[0].verdict.code='parse-error';`,
  `if(calls===3)results[1].verdict.detail='wrong failure';`,
  `if(calls===2){results[0].passed=true;results[0].verdict={outcome:'pass',status:'pass'};}`,
  `if(calls===3){results[1].passed=true;results[1].verdict={outcome:'pass',status:'pass'};}`,
  `if(calls===2){results[0].passed=true;results[0].verdict={outcome:'pass',status:'pass'};results[1].passed=false;results[1].verdict={outcome:'fail',status:'fail',code:'example-mismatch',detail:'expected true, got false'};}`,
 ])reject(await fixture({transform}));
 for(const source of [model.replace('count == 10','count == 9'),model+'\n  model assets_admitted(count: Int) -> Bool = count == 10\n'])reject(await fixture({source}));
 for(const needle of ['seed:590060','claimSamples:128'])reject(await fixture({helperTransform:s=>s.replace(needle,needle.startsWith('seed')?'seed:1':'claimSamples:1')}),'release evaluation budget');
});

test('pure admission guards handle real results and explicit parser/evaluator errors',async()=>{
 const {admitReleaseResults,validateReleaseWarrant}=await import(helperURL);
 const api=await import(compilerURL);
 const report=validateReleaseWarrant(model,api.parseWarrant,api.executeWarrantModule);
 for(const witness of [2,NaN,null])assert.throws(()=>admitReleaseResults(report.good,witness),/invalid witness/);
 for(const bad of [null,[],{},undefined,Infinity])assert.throws(()=>admitReleaseResults(bad),/four results/);
 for(const bad of [null,[],{},'result']) {const data=structuredClone(report.good);data[0]=bad;assert.throws(()=>admitReleaseResults(data),/keys/);}
 for(const source of [null,42])assert.throws(()=>validateReleaseWarrant(source,api.parseWarrant,api.executeWarrantModule),/text/);
 assert.throws(()=>validateReleaseWarrant(model,null,api.executeWarrantModule),/parser/);
 assert.throws(()=>validateReleaseWarrant(model,api.parseWarrant,null),/evaluator/);
 assert.throws(()=>validateReleaseWarrant(model,()=>{throw Error('parse diagnostic');},api.executeWarrantModule),/parse diagnostic/);
 assert.throws(()=>validateReleaseWarrant(model,api.parseWarrant,()=>{throw Error('evaluation diagnostic');}),/evaluation diagnostic/);
 // Deterministic result-position/property corpus: all wrong result identities
 // must reject, and the caller's original actual report remains unchanged.
 const before=JSON.stringify(report);let seed=590060;
 for(let i=0;i<128;i++){seed=(Math.imul(seed,1664525)+1013904223)>>>0;const rows=structuredClone(report.good);rows[seed%4].name+='_'+seed;assert.throws(()=>admitReleaseResults(rows),/identity/);}
 assert.equal(JSON.stringify(report),before);
 for(const rows of [report.mutants[0],report.mutants[1]])assert.throws(()=>admitReleaseResults(rows),/keys|verdict/);
});
