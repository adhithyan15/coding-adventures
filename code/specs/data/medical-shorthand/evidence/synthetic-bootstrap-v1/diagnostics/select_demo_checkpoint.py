"""Select demonstration feasibility on fixed DEVELOPMENT checks, never test scores."""
import json
from pathlib import Path
import core
from pointer.contract import ATTRIBUTES,scores
from synthetic_reader.normalization import make_table,normalize
root=Path('/workspace/medical-extractor-design');v=root/'synthetic-bootstrap-validation'
table=make_table(json.loads((root/'assistant-corpus-v3/catalog.json').read_bytes()))
variants=[(500,'diagnostics-update500.json'),(1000,'diagnostics-update1000.json'),(1500,'diagnostics-final-raw.json'),(2000,'diagnostics-update2000.json')]
reports=[]
for step,name in variants:
 saved=json.loads((v/name).read_bytes());results=[]
 for row in saved['results']:
  source=row['record']['text'].encode();expected=[]
  for item in row['record']['reference_items']:
   start=source.index(item['quote'].encode());expected.append({**{k:item[k] for k in ATTRIBUTES},'start':start,'end':start+len(item['quote'].encode())})
  grounded,resolution=normalize(source,row['completion'],table)
  results.append({'id':row['record']['id'],'raw':row['score'],'cpu_grounded':scores(source,expected,grounded),'completion':grounded,'normalization':resolution})
 dev=json.loads((root/f'assistant-student-v3/dev-{step:09d}.json').read_bytes())['dev']
 reports.append({'step':step,'weights_sha256':saved['weights_sha256'],'dev_f1':dev['f1'],'raw_exact':sum(r['raw']['exact'] for r in results),'cpu_grounded_exact':sum(r['cpu_grounded']['exact'] for r in results),'results':results})
chosen=max((r for r in reports if r['cpu_grounded_exact']==6),key=lambda r:r['dev_f1'])
report={'policy':'Demonstrator requires all six fixed hybrid DEVELOPMENT controls, then maximizes recorded dev F1. Not independent medical validation.','selected_after_general_evaluation':True,'prospective_scores_used_for_selection':False,'global_dev_winner_preserved':1500,'selected_step':chosen['step'],'selected_weights_sha256':chosen['weights_sha256'],'candidates':reports,'clinical_validation':False}
(v/'demo-checkpoint-selection.json').write_bytes(core.canonical(report))
print(json.dumps({'selected_step':chosen['step'],'candidates':[{k:r[k] for k in ('step','dev_f1','raw_exact','cpu_grounded_exact')} for r in reports]},indent=2))
