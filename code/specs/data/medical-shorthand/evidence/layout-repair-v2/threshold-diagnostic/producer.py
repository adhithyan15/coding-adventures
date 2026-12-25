"""Exposed-development diagnostic of threshold versus syntax failures; no tuning."""
import gzip
import json
from pathlib import Path

import core
from pointer.contract import scores
from pointer.experiment import evaluate, load_student_bytes
from runtime import read, write_files
from source_synth.app import check_code
from synthetic_reader.evaluate import summarize
from synthetic_reader.normalization import make_table, normalize

BASE = Path('/workspace/coding-adventures/code/specs/data/medical-shorthand')
ROOT = BASE / 'evidence/full-million-curriculum-v1'
WORK = Path('/workspace/medical-extractor-design')
SELF, CODE = read(Path(__file__)), check_code()
source_raw = read(ROOT / 'development/new-raw-predictions.json.gz')
examples = [p['record'] for p in json.loads(gzip.decompress(source_raw)) if p['record']['evaluation_stratum'] == 'targeted']
catalog_raw = read(BASE / 'source_synth/catalog.json')
table = make_table(json.loads(catalog_raw))
files, comparisons = {}, {}
for name, path in [('v1', ROOT / 'reader'), ('parent', BASE / 'evidence/source-million-v1/reader')]:
    model_raw, weights = read(path / 'manifest.json'), read(path / 'weights.npz')
    params, config, vocabulary, manifest = load_student_bytes(model_raw, weights)
    for threshold in (0.0, .5, .7):
        raw_score, predictions = evaluate(params, config, vocabulary, examples, threshold)
        grounded_predictions = []
        for p in predictions:
            row = p['record']
            grounded, resolution = normalize(row['text'].encode(), p['prediction'], table)
            grounded_predictions.append({'record': row, 'raw': p['prediction'], 'grounded': grounded,
                'normalization': resolution, 'score': scores(row['text'].encode(), row['items'], grounded)})
        label = f'{name}-{threshold}'
        comparisons[label] = {'raw': raw_score, 'grounded': summarize([p['score'] for p in grounded_predictions]),
                             'manifest_sha256': core.digest(model_raw), 'weights_sha256': core.digest(weights),
                             'metadata_only_emissions': sum(i['quote'].startswith('timing:') for p in predictions for i in p['prediction']['items'])}
        for mode, payload in [('raw', predictions), ('grounded', grounded_predictions)]:
            files[label + '-' + mode + '.json.gz'] = gzip.compress(core.canonical(payload), mtime=0)
    if read(path / 'manifest.json') != model_raw or read(path / 'weights.npz') != weights:
        raise core.Invalid('threshold diagnostic reader changed')
if (read(Path(__file__)) != SELF or check_code() != CODE
        or read(ROOT / 'development/new-raw-predictions.json.gz') != source_raw
        or read(BASE / 'source_synth/catalog.json') != catalog_raw):
    raise core.Invalid('threshold diagnostic epoch changed')
result = {'role': 'exposed development-only threshold/syntax diagnostic; no model/method/test tuning',
          'source_sha256': core.digest(source_raw), 'catalog_sha256': core.digest(catalog_raw),
          'producer_sha256': core.digest(SELF), 'semantic_code': CODE, 'comparisons': comparisons,
          'model_calls': len(examples) * 6, 'clinical_validation': False,
          'predictions': {k: {'bytes': len(v), 'sha256': core.digest(v)} for k, v in files.items()}}
files.update({'report.json': core.canonical(result), 'producer.py': SELF})
write_files(WORK / 'layout-threshold-diagnostic-v2', files)
print(json.dumps(result), flush=True)
