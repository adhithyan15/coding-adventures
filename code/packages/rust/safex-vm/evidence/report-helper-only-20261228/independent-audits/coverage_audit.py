"""Reconstruct the retained line diagnostic and bound native coverage identities."""
from pathlib import Path
import gzip
import hashlib
import json
import re
import subprocess

ROOT=Path('/workspace/safex-research/cpu-kernel-probe/report-helper-only-20261228')
OUT=Path(__file__).resolve().parent
COV=ROOT/'coverage'
SHA=lambda p:hashlib.sha256(p.read_bytes()).hexdigest()
m=json.loads((COV/'manifest.json').read_text())
assert m['source_commit']=='bdf6f657dd3f8be9e4e6f21702edc8ede6525269'
assert m['repository_tree']=='16536daf582dd184345f6afe08b7c36a742e5dd4'
assert (COV/'build.log').read_bytes()==b''
assert all(p.read_bytes()==b'' for p in COV.glob('*.stderr'))
for name,value in m['binaries'].items(): assert SHA(COV/name)==value
for name,value in m['raw_profiles'].items(): assert SHA(COV/'profiles'/name)==value
assert SHA(COV/'coverage.profdata')==m['profile_sha256']
assert '--cfg' in m['commands']['build'] and 'feature="trace"' in m['commands']['build']
assert 'cfg(feature,values("trace"))' in m['commands']['build']
assert m['commands']['run'][1:]==['--test-threads=4','--skip','checker_agrees_with_brute_force','--nocapture']
unitlog=(COV/'unit.log').read_text()
assert '173 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out' in unitlog
files={}
for filename,diagnostic in m['source_line_diagnostic'].items():
    source=ROOT/'helper-only/source/src'/filename
    assert SHA(source)==diagnostic['source_sha256']
    lines=source.read_text().splitlines()
    cutoff=len(lines)+1
    for i,line in enumerate(lines[:-1]):
        if line=='#[cfg(test)]' and re.fullmatch(r'mod \w+\s*\{',lines[i+1]):
            cutoff=i+1
            break
    assert cutoff==diagnostic['line_cutoff_exclusive']
    show=gzip.decompress((COV/(filename.replace('/','_')+'-lines.txt.gz')).read_bytes()).decode()
    observed={}
    for line in show.splitlines():
        fields=line.split('|',2)
        if len(fields)<3: continue
        number,counter=fields[0].strip(),fields[1].strip()
        if not number.isdigit() or not re.fullmatch(r'[0-9.]+[kMG]?',counter): continue
        number=int(number)
        if number>=cutoff: continue
        hit=float(counter.rstrip('kMG'))>0
        observed[number]=observed.get(number,False) or hit
    assert len(observed)==diagnostic['count_bearing_lines']
    assert sum(observed.values())==diagnostic['covered_lines']
    assert sorted(n for n,hit in observed.items() if not hit)==sorted(diagnostic['uncovered_lines'])
    files[filename]=observed
new_rows={}
for filename in ['checked.rs','literal.rs']:
    patch=subprocess.check_output(['git','diff','--unified=0','40bd392b4f67fb31944404b062a1cf8d62d88a33',m['source_commit'],'--','code/packages/rust/safex-vm/src/'+filename],cwd='/workspace/coding-adventures').decode()
    added=set()
    for hunk in re.finditer(r'^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@',patch,re.M):
        begin=int(hunk[1]);count=int(hunk[2]) if hunk[2] is not None else 1
        added.update(range(begin,begin+count))
    bearing={n:hit for n,hit in files[filename].items() if n in added}
    assert bearing
    if filename=='literal.rs': assert all(bearing.values())
    else: assert {n for n,hit in bearing.items() if not hit} == {939,940,941,942}
    new_rows[filename]={'covered':sorted(n for n,hit in bearing.items() if hit),'uncovered_reformatted_existing_visitor_body':sorted(n for n,hit in bearing.items() if not hit)}
cap=json.loads((ROOT/'capability-manifest.json').read_text())
assert SHA(Path(cap['tool']))==cap['tool_sha256']
for run in cap['runs']:
    assert run['exit_code']==1
    for stream in ['stdout','stderr']:
        assert SHA(ROOT/run['variant']/('capability.'+stream+'.txt'))==run[stream+'_sha256']
assert (ROOT/'control/capability.stdout.txt').read_bytes()==(ROOT/'helper-only/capability.stdout.txt').read_bytes()
assert b'FAIL' in (ROOT/'control/capability.stdout.txt').read_bytes()
result={'status':'PASS','source_commit':m['source_commit'],'coverage_manifest_sha256':SHA(COV/'manifest.json'),'unit_log_sha256':SHA(COV/'unit.log'),'coverage_binary_sha256':SHA(COV/'unit-tests'),'files':len(files),'unique_rows':[sum(sum(v.values()) for v in files.values()),sum(len(v) for v in files.values())],'added_hunk_count_bearing_rows':new_rows,'capability':'baseline and candidate FAIL retained with byte-identical complete output; not clean pass or waiver','scope':'Independent offline reconstruction of retained native unit-only line evidence including interleaved cfg(test) hooks. Full file LLVM summary may include test bodies; two unchanged costly cases excluded only in this diagnostic. The four uncovered checked.rs rows are the reformatted existing each_match visitor body, not omitted from this diagnostic. Literal Record/Omit selector and optional metadata rows are covered. No blanket added-row coverage claim. Not branch coverage, transitive certificate or safety proof.'}
(OUT/'coverage-audit.json').write_text(json.dumps(result,indent=2)+'\n')
print(json.dumps(result,indent=2))
