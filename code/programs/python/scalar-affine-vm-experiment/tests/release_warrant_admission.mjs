/** Four-result integer-model admission. No imports, I/O or ambient services.
 * Explicit compiler functions remain trusted inputs; this does not bind the
 * projection to Python or prove that an arbitrary evaluator obeys its budget.
 */
const expected=[['exact_ten_assets','example'],['oversized_descriptor_rejected','example'],['admitted_descriptor_is_bounded','claim'],['admitted_total_is_bounded','claim']];
const controls=[
 ['model assets_admitted(count: Int) -> Bool = count == 10','model assets_admitted(count: Int) -> Bool = count == 11',0],
 ['model descriptor_admitted(size: Int) -> Bool = size > 0 and size <= 8192','model descriptor_admitted(size: Int) -> Bool = size > 0 and size <= 8193',1],
];
function requireCondition(condition,message) {if(!condition)throw new Error(`release Warrant admission: ${message}`);}
function keys(value,names) {
 requireCondition(value!==null && typeof value==='object' && !Array.isArray(value)
  && Object.keys(value).join('|')===names.join('|'),'malformed result/verdict keys');
}
export function admitReleaseResults(results,witness=-1) {
 requireCondition(witness===-1 || witness===0 || witness===1,'invalid witness stage');
 requireCondition(Array.isArray(results) && results.length===4,'expected exactly four results');
 for(let index=0;index<4;index++) {
  const result=results[index];keys(result,['name','kind','passed','verdict']);
  const [name,kind]=expected[index];
  requireCondition(result.name===name && result.kind===kind,`result ${index} identity/kind differs`);
  const failed=index===witness;
  keys(result.verdict,failed?['outcome','status','code','detail']:['outcome','status']);
  const status=failed?'fail':'pass';
  requireCondition(result.passed===!failed && result.verdict.outcome===status && result.verdict.status===status,`${name}: contradictory or wrong verdict`);
  if(failed)requireCondition(result.verdict.code==='example-mismatch' && result.verdict.detail==='expected true, got false',`${name}: wrong semantic failure`);
 }
}
export function validateReleaseWarrant(source,parseWarrant,executeWarrantModule) {
 requireCondition(typeof source==='string','source must be text');
 requireCondition(typeof parseWarrant==='function' && typeof executeWarrantModule==='function','explicit parser/evaluator required');
 for(const [anchor]of controls)requireCondition(source.split(anchor).length===2,'mutation anchor must occur exactly once');
 const options=Object.freeze({seed:590060,claimSamples:128});
 const good=executeWarrantModule(parseWarrant(source),{},options);admitReleaseResults(good);
 const mutants=controls.map(([anchor,replacement,witness])=>{
  const results=executeWarrantModule(parseWarrant(source.replace(anchor,replacement)),{},options);
  admitReleaseResults(results,witness);return results;
 });
 return {options,good,mutants};
}
