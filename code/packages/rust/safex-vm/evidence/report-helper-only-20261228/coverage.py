"""Fresh direct-rustc native unit coverage; no timings or source mutation."""
import gzip,hashlib,json,re,shutil,subprocess,os
from pathlib import Path
OUT=Path(__file__).resolve().parent
RUSTC=Path('/workspace/task-tools/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin/rustc')
LLVM=RUSTC.parent.parent/'lib/rustlib/x86_64-unknown-linux-gnu/bin'
sha=lambda p:hashlib.sha256(p.read_bytes()).hexdigest()
assert shutil.disk_usage(OUT).free>=1024**3,'Stop before coverage below1GiBfree'
work=OUT/'helper-only';source=work/'source';dest=OUT/'coverage';dest.mkdir();profiles=dest/'profiles';profiles.mkdir()
regex=next((OUT/'deps').glob('libregex-*.rlib'));bootstrap=next((OUT/'deps').glob('libcoding_adventures_test_bootstrap-*.rlib'))
flags=['--edition=2021','-C','opt-level=2','-C','debug-assertions=yes','-C','overflow-checks=yes','-C','instrument-coverage','--cfg','feature="trace"','--check-cfg','cfg(docsrs,test)','--check-cfg','cfg(feature,values("trace"))','--check-cfg','cfg(kani)','--check-cfg','cfg(safex_unoptimised)']
command=[str(RUSTC),'--test',str(source/'src/lib.rs'),'--crate-name','safex_vm',*flags,'-o',str(dest/'unit-tests'),'--extern','regex='+str(regex),'--extern','coding_adventures_test_bootstrap='+str(bootstrap),'-L','dependency='+str(OUT/'deps')]
with(dest/'build.log').open('wb')as log:subprocess.run(command,stdout=log,stderr=subprocess.STDOUT,check=True)
env=os.environ.copy();env['LLVM_PROFILE_FILE']=str(profiles/'%m-%p.profraw')
run=[str(dest/'unit-tests'),'--test-threads=4','--skip','checker_agrees_with_brute_force','--nocapture']
with(dest/'unit.log').open('wb')as log:subprocess.run(run,env=env,stdout=log,stderr=subprocess.STDOUT,check=True)
raw=sorted(profiles.glob('*.profraw'));assert raw
merge=[str(LLVM/'llvm-profdata'),'merge','-sparse',*map(str,raw),'-o',str(dest/'coverage.profdata')];subprocess.run(merge,check=True)
# Report complete src file records separately from the finite production-line diagnostic.
files=[p for p in sorted((source/'src').rglob('*.rs'))if not p.stem.endswith('_tests') and p.stem!='tests']
common=[str(dest/'unit-tests'),'-instr-profile='+str(dest/'coverage.profdata'),*map(str,files)]
commands={'build':command,'run':run,'merge':merge}
for name,operation in [('export-full.json',['export']),('export-summary.json',['export','--summary-only']),('report.txt',['report'])]:
    cmd=[str(LLVM/'llvm-cov'),*operation,*common];commands[name]=cmd
    result=subprocess.run(cmd,capture_output=True,check=True);(dest/(name+'.gz')).write_bytes(gzip.compress(result.stdout,mtime=0)) if name=='export-full.json' else (dest/name).write_bytes(result.stdout);(dest/(name+'.stderr')).write_bytes(result.stderr);assert not result.stderr
rows={}
for path in files:
    cmd=[str(LLVM/'llvm-cov'),'show',str(dest/'unit-tests'),'-instr-profile='+str(dest/'coverage.profdata'),str(path)];commands[str(path.relative_to(source/'src'))+'-show']=cmd
    result=subprocess.run(cmd,capture_output=True,check=True);assert not result.stderr
    (dest/(str(path.relative_to(source/'src')).replace('/','_')+'-lines.txt.gz')).write_bytes(gzip.compress(result.stdout,mtime=0))
    text=path.read_text();boundary=re.search(r'(?m)^#\[cfg\(test\)\]\nmod \w+\s*\{',text);cutoff=text[:boundary.start()].count('\n')+1 if boundary else len(text.splitlines())+1
    observed=[]
    for line in result.stdout.decode().splitlines():
        m=re.match(r'\s*(\d+)\|\s*([0-9.]+[kMG]?)\|',line)
        if m and int(m[1])<cutoff:observed.append((int(m[1]),m[2]!='0'))
    unique={line:any(hit for n,hit in observed if n==line)for line,_ in observed}
    rows[str(path.relative_to(source/'src'))]={'source_sha256':sha(path),'line_cutoff_exclusive':cutoff,'count_bearing_lines':len(unique),'covered_lines':sum(unique.values()),'uncovered_lines':[n for n,hit in unique.items()if not hit]}
manifest={'source_commit':'bdf6f657dd3f8be9e4e6f21702edc8ede6525269','repository_tree':'16536daf582dd184345f6afe08b7c36a742e5dd4','compiler':subprocess.check_output([str(RUSTC),'-Vv'],text=True),'commands':commands,'environment':{'LLVM_PROFILE_FILE':env['LLVM_PROFILE_FILE']},'binaries':{'unit-tests':sha(dest/'unit-tests')},'tools':{p:sha(LLVM/p)for p in ['llvm-cov','llvm-profdata']},'raw_profiles':{p.name:sha(p)for p in raw},'profile_sha256':sha(dest/'coverage.profdata'),'source_line_diagnostic':rows,'scope':'Finite native unit-only diagnostic including owned cfg(test) choices; the two expensive, unchanged checker_agrees_with_brute_force tests are filtered here and covered separately by the full BUILD. Complete LLVM file summary includes inline tests; separate unique count-bearing row diagnostic excludes each final inline cfg(test) module and separately named test files; cfg(test) hooks interleaved with production remain included. Not branch coverage, a safety proof or transitive capability certificate. Integration qualification is separate.'}
(dest/'manifest.json').write_text(json.dumps(manifest,indent=2)+'\n')
print(json.dumps({'changed_files':{p:rows[p]for p in ['checked.rs','literal.rs']},'all_source_covered':sum(v['covered_lines']for v in rows.values()),'all_source_count_bearing':sum(v['count_bearing_lines']for v in rows.values())},indent=2))
