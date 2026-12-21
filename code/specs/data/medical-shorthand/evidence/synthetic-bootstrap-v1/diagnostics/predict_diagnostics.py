"""Record all six fixed diagnostics without substituting reference labels."""
import hashlib
import json
import sys
from pathlib import Path
import core
from pointer.contract import ATTRIBUTES, scores
from pointer.experiment import extract, load_student
student, inputs, output = map(Path, sys.argv[1:])
parameters, config, vocabulary, manifest = load_student(student)
records = json.loads(inputs.read_bytes())
results = []
for record in records:
    source = record['text'].encode()
    completion, withheld = extract(parameters, config, vocabulary, source, manifest['training']['selected_threshold'])
    expected = []
    for reference in record['reference_items']:
        start = source.index(reference['quote'].encode())
        expected.append({**{key:reference[key] for key in ATTRIBUTES}, 'start':start,'end':start+len(reference['quote'].encode())})
    results.append({'record':record,'completion':completion,'withheld':withheld,'score':scores(source,expected,completion)})
report = {'weights_sha256':manifest['weights_sha256'],'input_sha256':hashlib.sha256(inputs.read_bytes()).hexdigest(),'driver_sha256':hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),'selection':'all six fixed diagnostics; not a blind benchmark','results':results}
with output.open('x') as stream:
    json.dump(report,stream,indent=2)
    stream.write('\n')
print(json.dumps([{ 'id':r['record']['id'], 'score':r['score']} for r in results],indent=2))
