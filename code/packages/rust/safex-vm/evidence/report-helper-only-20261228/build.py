"""Build exact-source native controls and functional checks, never run timings."""
import hashlib,json,shutil,subprocess,time
from pathlib import Path
OUT=Path(__file__).resolve().parent
RUSTC='/workspace/task-tools/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin/rustc'
FLAGS=['--edition=2021','-C','opt-level=3','-C','target-cpu=x86-64','-C','overflow-checks=yes','-C','debug-assertions=no']
sha=lambda p:hashlib.sha256(p.read_bytes()).hexdigest()
assert not (OUT/'build-manifest.json').exists(),'Preserve immutable completed build'
prepared=json.loads((OUT/'prepared.json').read_text())
for item in prepared['dependencies']:assert sha(OUT/item['path'])==item['sha256']
regex=next(p.name for p in (OUT/'deps').glob('libregex-*.rlib'))
variants=[];snapshots=[]
for item in prepared['variants']:
    work=OUT/item['name']
    for name,value in prepared['harnesses'].items():assert sha(OUT/name)==value;shutil.copy2(OUT/name,work/name)
    (work/'focused.rs').write_text('#[path="source/tests/scalar_literal.rs"] mod scalar_literal;\n#[path="source/tests/literal_plan.rs"] mod literal_plan;\n')
    commands=[
        [RUSTC,'source/src/lib.rs','--crate-name','safex_vm','--crate-type','rlib',*FLAGS,'-C','metadata=report_specialization_20261228','-o','libsafex_vm.rlib'],
        [RUSTC,'benchmark.rs','--crate-name','report_probe',*FLAGS,'-o','benchmark','--extern','safex_vm=libsafex_vm.rlib','--extern','regex=../deps/'+regex,'-L','dependency=../deps'],
        [RUSTC,'differential.rs','--crate-name','report_differential',*FLAGS,'-o','differential','--extern','safex_vm=libsafex_vm.rlib'],
        [RUSTC,'--test','focused.rs','--crate-name','report_focused',*FLAGS,'-o','focused-tests','--extern','safex_vm=libsafex_vm.rlib'],
    ]
    for i,command in enumerate(commands):
        start=time.monotonic()
        with(work/f'build-{i}.log').open('wb')as log:subprocess.run(command,cwd=work,stdout=log,stderr=subprocess.STDOUT,check=True)
        print(json.dumps({'variant':item['name'],'step':i,'seconds':time.monotonic()-start}),flush=True)
    with(work/'focused.log').open('wb')as log:subprocess.run([str(work/'focused-tests'),'--test-threads=1','--nocapture'],cwd=work,stdout=log,stderr=subprocess.STDOUT,check=True)
    with(work/'differential.txt').open('wb')as output,(work/'differential.log').open('wb')as log:subprocess.run([str(work/'differential')],cwd=work,stdout=output,stderr=log,check=True)
    snapshots.append((work/'differential.txt').read_bytes())
    symbols=subprocess.check_output(['nm','-S','-C',str(work/'benchmark')],text=True)
    selected=[row for row in symbols.splitlines()if any(s in row for s in ['safex_vm::literal::run','safex_vm::vm::workspace_bytes','CheckedPattern>::find','CheckedPattern>::is_match','CheckedPattern>::scan'])]
    (work/'symbols.txt').write_text('\n'.join(selected)+'\n')
    disassembly=[]
    for row in selected:
        fields=row.split(None,3)
        if len(fields)!=4 or fields[2].lower()!='t':continue
        start,size=int(fields[0],16),int(fields[1],16)
        disassembly.append(subprocess.check_output(['objdump','-d','-C','--start-address='+hex(start),'--stop-address='+hex(start+size),str(work/'benchmark')],text=True))
    (work/'selected-disassembly.txt').write_text('\n'.join(disassembly))
    variants.append({**item,'cwd':str(work),'commands':commands,'symbols':selected,'source_files':{str(p.relative_to(work/'source')):sha(p)for p in sorted((work/'source').rglob('*'))if p.is_file()},'artifacts':{name:sha(work/name)for name in ['libsafex_vm.rlib','benchmark','differential','focused-tests','differential.txt']}})
assert snapshots[0]==snapshots[1],'Do not time a failed functional comparison'
assert variants[0]['commands']==variants[1]['commands']
manifest={'preparation':prepared,'prepared_sha256':sha(OUT/'prepared.json'),'compiler':subprocess.check_output([RUSTC,'-Vv'],text=True),'variants':variants,'functional_snapshots_byte_identical':True,'build_script_sha256':sha(Path(__file__)),'scope':'Fresh main control and isolated report-specialization native candidate built with identical direct-rustc commands. All results/Usage/typed errors/reported receipts compared byte-for-byte. Not interchangeable with Cargo artifacts. Timings NOT RUN; quiet approval required.'}
(OUT/'build-manifest.json').write_text(json.dumps(manifest,indent=2)+'\n')
print('Native preflight complete; timings NOT RUN',flush=True)
