"""Replay fixed raw neural diagnostics through alias grounding and native ADJ.
Reference interpretations are used only for scoring, never as engine inputs.
"""
import json
import sys
from pathlib import Path
import core
from runtime import Native, read, write_files
from pointer.assets import Store, create_case, replay_case
from pointer.contract import ATTRIBUTES, scores
from synthetic_reader.app import check_loaded_code
from synthetic_reader.normalization import normalize
predictions_path, demo, output, cli, verify = map(Path,sys.argv[1:])
raw_bytes=read(predictions_path)
predictions=json.loads(raw_bytes)
summary=json.loads(read(demo/'summary.json'))
store=Store(demo/'cas')
reader=json.loads(store.get(summary['reader']))
assert reader['weights']==predictions['weights_sha256']
table=json.loads(store.get(summary['alias_asset']))
native=Native(cli,verify)
output.mkdir(parents=True,exist_ok=False,mode=0o700)
results=[]
for saved in predictions['results']:
 record=saved['record']; source=record['text'].encode()
 raw=core.canonical(saved['completion'])
 completion,resolution=normalize(source,saved['completion'],table)
 raw_asset=store.put(raw); resolution_asset=store.put(core.canonical(resolution))
 producer={'kind':'actual_compact_reader_plus_cpu_alias_grounding','reader_asset':summary['reader'],
           'weights_sha256':predictions['weights_sha256'],'raw_completion_asset':raw_asset,
           'alias_asset':summary['alias_asset'],'normalization_asset':resolution_asset,
           'source_record_sha256':core.digest(raw_bytes),'driver_sha256':core.digest(read(Path(__file__))),
           'code':check_loaded_code(),'selection':'all six fixed development diagnostics; no success filtering',
           'reference_substitutions':0,'training_eligible':False}
 case=output/record['id']
 create_case(case,store,summary['medical_assets'],source,core.canonical(completion),native,producer,allow_candidate=True)
 replay=replay_case(case,store,native)
 repeated,proof=normalize(source,json.loads(store.get(raw_asset)),json.loads(store.get(summary['alias_asset'])))
 assert core.canonical(repeated)==read(case/'completion.json')
 assert core.canonical(proof)==store.get(resolution_asset)
 expected=[]
 for item in record['reference_items']:
  start=source.index(item['quote'].encode())
  expected.append({**{k:item[k] for k in ATTRIBUTES},'start':start,'end':start+len(item['quote'].encode())})
 result=json.loads(read(case/'result.json'))
 flags=[{'query':q['query'],'bindings':a['bindings']} for q in result['recall'] if q['query'].startswith('abx_') and 'review_flag(' in q['query'] for a in q['answers']]
 clarification=[a['bindings'] for q in result['recall'] if q['query'].startswith('needs_clarification(') for a in q['answers']]
 results.append({'id':record['id'],'raw_score':saved['score'],'grounded_score':scores(source,expected,completion),
                 'flags':flags,'clarification':clarification,'cpu_normalization_replayed':True,'replay':replay})
check_loaded_code()
report={'reader':summary['reader'],'alias_asset':summary['alias_asset'],'cases':results,'clinical_validation':False,
        'scope':'fixed development checks; no blind/general medical accuracy claim','reference_substitutions':0}
write_files(output,{'summary.json':core.canonical(report)})
print(json.dumps(report),flush=True)
