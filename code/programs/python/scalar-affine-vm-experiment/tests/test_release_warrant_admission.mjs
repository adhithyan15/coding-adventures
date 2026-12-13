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
