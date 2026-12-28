"""One pinned B-A-A-B pair; invoke only in a coordinator-approved quiet slot."""
import argparse,hashlib,json,os,statistics,subprocess,time
from collections import defaultdict
from datetime import datetime,timezone
from pathlib import Path
OUT=Path(__file__).resolve().parent
parser=argparse.ArgumentParser();parser.add_argument('--run',action='store_true');parser.add_argument('--cpu',type=int,default=0);args=parser.parse_args()
if not args.run:
    print('No timings. After native preflight and quiet approval: python3 '+str(__file__)+' --run --cpu 0');print('Expected45-65seconds,9632rawrows; all six APIs plus class/alternation/reference/regex controls.');raise SystemExit(0)
assert args.cpu in os.sched_getaffinity(0)
sha=lambda p:hashlib.sha256(p.read_bytes()).hexdigest()
manifest_path=OUT/'build-manifest.json';manifest_bytes=manifest_path.read_bytes();manifest=json.loads(manifest_bytes);assert manifest['functional_snapshots_byte_identical']
for item in manifest['preparation']['dependencies']:assert sha(OUT/item['path'])==item['sha256']
variants={v['name']:v for v in manifest['variants']}
for v in variants.values():
    work=Path(v['cwd'])
    for name,value in v['artifacts'].items():assert sha(work/name)==value
    for name,value in v['source_files'].items():assert sha(work/'source'/name)==value
    for name,value in manifest['preparation']['harnesses'].items():assert sha(work/name)==value
out=OUT/('paired-'+datetime.now(timezone.utc).strftime('%Y%m%dT%H%M%SZ'));out.mkdir()
order=[('b1','helper-only'),('a1','control'),('a2','control'),('b2','helper-only')];grouped=defaultdict(lambda:defaultdict(list));completed=[]
for label,name in order:
    work=Path(variants[name]['cwd']);(out/(label+'-processes.txt')).write_bytes(subprocess.check_output(['ps','-eo','pid,pcpu,comm,args']))
    start=datetime.now(timezone.utc).isoformat();load=os.getloadavg();before=time.monotonic()
    with(out/(label+'.jsonl')).open('wb')as output,(out/(label+'.log')).open('wb')as log:subprocess.run([str(work/'benchmark')],cwd=work,stdout=output,stderr=log,check=True,preexec_fn=lambda:os.sched_setaffinity(0,{args.cpu}))
    child_stage_wall_seconds=time.monotonic()-before
    rows=[json.loads(row)for row in(out/(label+'.jsonl')).read_text().splitlines()];assert len(rows)==2408
    for row in rows:
        key=tuple(row[k]for k in ['kind','length','case','api','backend']);grouped[key][name].append((label,row['elapsed_ns']/row['iterations']))
    record={'run':label,'variant':name,'begin':start,'end':datetime.now(timezone.utc).isoformat(),'child_stage_wall_seconds':child_stage_wall_seconds,'run_stage_wall_seconds':time.monotonic()-before,'rows':len(rows),'host_load_before':load,'host_load_after':os.getloadavg()};completed.append(record);print(json.dumps(record),flush=True)
summary=[]
for key,data in sorted(grouped.items()):
    record=dict(zip(['kind','length','case','api','backend'],key))
    for name,entries in data.items():
        values=[v for _,v in entries];record[name]={'median_ns':statistics.median(values),'min_ns':min(values),'max_ns':max(values),'run_medians_ns':{r:statistics.median(v for label,v in entries if label==r)for r in sorted({label for label,_ in entries})}}
    record['candidate_over_control']=record['helper-only']['median_ns']/record['control']['median_ns'];summary.append(record)
(out/'summary.json').write_text(json.dumps(summary,indent=2)+'\n')
info={'source_commit':manifest['preparation']['source_commit'],'base_commit':manifest['preparation']['base_commit'],'build_manifest_sha256':hashlib.sha256(manifest_bytes).hexdigest(),'runner_sha256':sha(Path(__file__)),'cpu_affinity':[args.cpu],'coordinator_affinity':sorted(os.sched_getaffinity(0)),'order':completed,'scope':'Local paired native diagnostic. child_stage_wall_seconds spans output-file setup, subprocess launch/execution/wait and stream close; run_stage_wall_seconds additionally includes JSON read/grouping, excluding later record serialization and summary output. Per-call elapsed_ns is measured inside the child timed loop. Separate untimed reported queries do not trace timed ordinary queries. Raw medians/ranges and per-run controls retained. No controlled frequency, hardware counters, significance, universal rank, broad speedup or release approval.'}
(out/'run-manifest.json').write_text(json.dumps(info,indent=2)+'\n');print(json.dumps({'status':'quiet timing ended','directory':str(out)}),flush=True)
