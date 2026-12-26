"""Development-only diagnostic of an ineligible immutable checkpoint; no tuning."""
import gzip
import json
import sys
from collections import Counter, defaultdict
from pathlib import Path

import core
from layout_repair import app
from pointer.contract import ATTRIBUTES, scores
from pointer.experiment import evaluate, load_student_bytes
from runtime import read, write_files
from source_curriculum.train import check_code
from synthetic_reader.evaluate import summarize
from synthetic_reader.normalization import make_table, normalize

WORK = Path('/workspace/medical-extractor-design')
TRAIN = WORK / 'layout-repair-reader-v2'
SELF = read(Path(__file__))
CODE = {**check_code(), **app.check_code()}
checkpoint_raw = read(TRAIN / 'dev-000020000.json')
checkpoint = json.loads(checkpoint_raw)['checkpoint']
model_path = TRAIN / checkpoint['path']
model_raw, weights = read(model_path / 'manifest.json'), read(model_path / 'weights.npz')
if (core.digest(model_raw) != checkpoint['manifest_sha256'] or core.digest(weights) != checkpoint['weights_sha256']
        or checkpoint['exposure']['eligible']):
    raise core.Invalid('diagnostic is not the intended ineligible checkpoint')
parameters, config, vocabulary, model = load_student_bytes(model_raw, weights)
if model['training']['run_config']['code'] != CODE:
    raise core.Invalid('diagnostic checkpoint software epoch differs')
targets, base = WORK / 'layout-repair-targets-v2', WORK / 'source-million-corpus-v1'
target_raw = read(targets / 'manifest.json')
if core.digest(target_raw) != model['training']['run_config']['target_manifest_sha256']:
    raise core.Invalid('diagnostic corpus identity differs')
manifest, catalog, cues = app.load(targets, base, manifest_raw=target_raw)
examples = list(app.rows(targets, manifest, catalog, cues, 'dev'))
raw_score, predictions = evaluate(parameters, config, vocabulary, examples, checkpoint['dev']['threshold'])
if any(raw_score[k] != v for k, v in checkpoint['dev'].items() if k != 'seconds'):
    raise core.Invalid('saved development result does not reproduce')
table, grounded_predictions = make_table(catalog), []
families = defaultdict(Counter)
for p in predictions:
    row = p['record']
    source = row['text'].encode()
    grounded, resolution = normalize(source, p['prediction'], table)
    grounded_predictions.append({'record': row, 'raw': p['prediction'], 'grounded': grounded,
                                 'normalization': resolution, 'score': scores(source, row['items'], grounded)})
    actual = {(i['span']['start'], i['span']['end']): i for i in core.validate(source, p['prediction'])['items']}
    for item, family in zip(row['items'], row.get('layouts', ['original'] * len(row['items'])), strict=True):
        f = families[family]
        f['gold'] += 1
        found = actual.get((item['start'], item['end']))
        if found is None:
            f['missing_exact_span'] += 1
        else:
            f['exact_span'] += 1
            f['correct'] += all(item[k] == found[k] for k in ATTRIBUTES)
strata = {name: {'raw': summarize([p['score'] for p in predictions if p['record']['evaluation_stratum'] == name]),
                 'grounded': summarize([p['score'] for p in grounded_predictions if p['record']['evaluation_stratum'] == name])}
          for name in sorted({r['evaluation_stratum'] for r in examples})}
result = {'role': 'ineligible step20000 development diagnostic; no tuning or test evaluation',
          'producer_sha256': core.digest(SELF), 'checkpoint_metadata_sha256': core.digest(checkpoint_raw),
          'manifest_sha256': core.digest(model_raw), 'weights_sha256': core.digest(weights),
          'target_manifest_sha256': core.digest(target_raw), 'code': CODE, 'raw': raw_score,
          'grounded': summarize([p['score'] for p in grounded_predictions]), 'strata': strata,
          'raw_frame_families': {k: dict(v) for k, v in families.items()}, 'model_calls': len(examples),
          'jax_loaded': any(n == 'jax' or n.startswith('jax.') for n in sys.modules), 'clinical_validation': False,
          'first_twenty_grounded_failures_by_stratum': {s: [p for p in grounded_predictions
              if p['record']['evaluation_stratum'] == s and not p['score']['exact']][:20] for s in strata}}
if (result['jax_loaded'] or {**check_code(), **app.check_code()} != CODE or read(Path(__file__)) != SELF
        or read(model_path / 'manifest.json') != model_raw or read(model_path / 'weights.npz') != weights
        or read(TRAIN / 'dev-000020000.json') != checkpoint_raw or read(targets / 'manifest.json') != target_raw):
    raise core.Invalid('diagnostic epoch changed')
write_files(WORK / 'layout-repair-dev-step20000-v2', {'report.json': core.canonical(result), 'producer.py': SELF,
            'raw-predictions.json.gz': gzip.compress(core.canonical(predictions), mtime=0),
            'grounded-predictions.json.gz': gzip.compress(core.canonical(grounded_predictions), mtime=0)})
print(json.dumps({'raw': raw_score, 'strata': strata, 'raw_frame_families': result['raw_frame_families']}))
