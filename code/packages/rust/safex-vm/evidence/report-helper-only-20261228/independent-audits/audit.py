"""Independent offline reconstruction: no producer imports or native execution."""
from collections import defaultdict
from pathlib import Path
import hashlib
import json
import math
import statistics

ROOT = Path('/workspace/safex-research/cpu-kernel-probe/report-helper-only-20261228')
OUT = Path(__file__).resolve().parent
PAIR = ROOT / 'paired-20261228T115946Z'
KEYS = ('kind', 'length', 'case', 'api', 'backend')
APIS = ('find', 'is_match', 'find_usage', 'find_reported', 'is_match_usage', 'is_match_reported')
SHA = lambda path: hashlib.sha256(path.read_bytes()).hexdigest()
manifest = json.loads((ROOT/'build-manifest.json').read_text())
info = json.loads((PAIR/'run-manifest.json').read_text())
assert SHA(ROOT/'build-manifest.json') == info['build_manifest_sha256']
assert SHA(ROOT/'run.py') == info['runner_sha256']
assert SHA(ROOT/'prepared.json') == manifest['prepared_sha256']
assert info['source_commit'] == 'bdf6f657dd3f8be9e4e6f21702edc8ede6525269'
assert info['base_commit'] == '40bd392b4f67fb31944404b062a1cf8d62d88a33'
assert info['cpu_affinity'] == [0]
assert [(r['run'], r['variant']) for r in info['order']] == [('b1','helper-only'),('a1','control'),('a2','control'),('b2','helper-only')]
assert manifest['functional_snapshots_byte_identical'] is True
hashes = {}
def check(path, expected):
    actual = SHA(path)
    assert actual == expected, path
    hashes[str(path.relative_to(ROOT))] = actual
for dep in manifest['preparation']['dependencies']:
    check(ROOT/dep['path'], dep['sha256'])
variants = {v['name']:v for v in manifest['variants']}
for name, variant in variants.items():
    work = Path(variant['cwd'])
    for filename, expected in variant['artifacts'].items():
        check(work/filename, expected)
    for filename, expected in variant['source_files'].items():
        check(work/'source'/filename, expected)
    for filename, expected in manifest['preparation']['harnesses'].items():
        check(work/filename, expected)
assert (ROOT/'control/differential.txt').read_bytes() == (ROOT/'helper-only/differential.txt').read_bytes()
expected = set()
for kind, lengths, backends in [('k1',(1,2,4,8,1024),('reference','scalar','regex')),('class',(1,),('reference','regex')),('alternation',(2,),('reference','regex'))]:
    for length in lengths:
        for case in ('hit','empty','early','long'):
            for api in APIS:
                for backend in backends:
                    if backend == 'regex' and api not in APIS[:2]:
                        continue
                    expected.add((kind,length,case,api,backend))
assert len(expected) == 344
measurements = defaultdict(lambda:defaultdict(list))
inputs = {}
for run in info['order']:
    label, variant = run['run'], run['variant']
    path = PAIR/(label+'.jsonl')
    rows = [json.loads(line) for line in path.read_text().splitlines()]
    assert len(rows) == run['rows'] == 2408
    cells = defaultdict(list)
    for row in rows:
        assert set(row) == set(KEYS) | {'sample','iterations','elapsed_ns','separate_detailed_scalar_tests'}
        key = tuple(row[k] for k in KEYS)
        assert key in expected
        assert type(row['sample']) is int and 0 <= row['sample'] < 7
        assert type(row['iterations']) is int and 64 <= row['iterations'] <= 500000
        assert type(row['elapsed_ns']) is int and row['elapsed_ns'] > 0
        scalar = 0 if row['backend'] != 'scalar' or row['case'] == 'empty' else (1 if row['case'] == 'early' else row['length'])
        assert row['separate_detailed_scalar_tests'] == scalar
        cells[key].append(row['sample'])
        measurements[key][variant].append((label,row['elapsed_ns']/row['iterations']))
    assert set(cells) == expected
    assert all(sorted(samples) == list(range(7)) for samples in cells.values())
    assert 0 < run['child_stage_wall_seconds'] <= run['run_stage_wall_seconds']
    assert (PAIR/(label+'.log')).read_bytes() == b''
    inputs[path.name] = SHA(path)
summary = json.loads((PAIR/'summary.json').read_text())
assert len(summary) == 344
seen = set()
for cell in summary:
    key = tuple(cell[k] for k in KEYS)
    assert key not in seen and key in expected
    seen.add(key)
    for variant in ('control','helper-only'):
        entries = measurements[key][variant]
        assert len(entries) == 14
        values = [v for _,v in entries]
        expected_stats = {'median_ns':statistics.median(values),'min_ns':min(values),'max_ns':max(values),'run_medians_ns':{label:statistics.median(v for run,v in entries if run==label) for label in sorted({run for run,_ in entries})}}
        assert cell[variant] == expected_stats, (key,variant)
    assert cell['candidate_over_control'] == cell['helper-only']['median_ns']/cell['control']['median_ns']
assert seen == expected
ratios = []
for kind,backend in [('k1','scalar'),('k1','reference'),('k1','regex'),('class','reference'),('class','regex'),('alternation','reference'),('alternation','regex')]:
    cells = [c for c in summary if c['kind']==kind and c['backend']==backend]
    data = {'kind':kind,'backend':backend,'cells':len(cells)}
    for field, vals in [('candidate_over_control',[c['candidate_over_control'] for c in cells]),('control_a2_over_a1',[c['control']['run_medians_ns']['a2']/c['control']['run_medians_ns']['a1'] for c in cells]),('candidate_b2_over_b1',[c['helper-only']['run_medians_ns']['b2']/c['helper-only']['run_medians_ns']['b1'] for c in cells])]:
        data[field] = {'median':statistics.median(vals),'min':min(vals),'max':max(vals)}
    ratios.append(data)
selected = [c for c in summary if c['kind']=='k1' and c['backend']=='scalar' and ((c['length']==1024 and c['case']=='hit') or (c['length']==1 and c['case']=='empty'))]
report = {'status':'PASS','source_commit':info['source_commit'],'base_commit':info['base_commit'],'pair':str(PAIR),'rows':9632,'cells':344,'samples_per_variant_per_cell':14,'artifact_hashes_checked':len(hashes),'artifact_hashes':hashes,'raw_inputs':inputs,'timing_manifest_sha256':SHA(PAIR/'run-manifest.json'),'summary_sha256':SHA(PAIR/'summary.json'),'audit_script_sha256':SHA(Path(__file__)),'child_stage_wall_seconds':sum(r['child_stage_wall_seconds'] for r in info['order']),'run_stage_wall_seconds':sum(r['run_stage_wall_seconds'] for r in info['order']),'diagnostic_groups':ratios,'selected_cells':selected,'scope':'Independent offline identity/schema/cell-completeness/report reconstruction. All raw samples and controls retained. No native rerun, significance test, release approval, population ranking or proof of safety. Separate receipt observations do not trace timed calls.'}
(OUT/'timing-audit.json').write_text(json.dumps(report,indent=2)+'\n')
print(json.dumps({k:report[k] for k in ('status','rows','cells','artifact_hashes_checked','child_stage_wall_seconds','run_stage_wall_seconds','diagnostic_groups')},indent=2))
print('Selected', json.dumps([{'length':c['length'],'case':c['case'],'api':c['api'],'control':round(c['control']['median_ns'],2),'candidate':round(c['helper-only']['median_ns'],2),'ratio':round(c['candidate_over_control'],3)} for c in selected]))
