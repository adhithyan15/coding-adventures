"""Paired, development-only format intervention with the two published readers."""
import gzip
import json
import re
from collections import Counter, defaultdict
from pathlib import Path

import core
from pointer.contract import ATTRIBUTES
from pointer.experiment import evaluate, load_student_bytes
from runtime import read, write_files
from synthetic_reader.evaluate import summarize
from source_synth.app import check_code

WORK = Path('/workspace/medical-extractor-design')
EVIDENCE = Path('/workspace/coding-adventures/code/specs/data/medical-shorthand/evidence')
ROOT = EVIDENCE / 'full-million-curriculum-v1'
SELF = read(Path(__file__))
CODE = check_code()
payloads = {name: read(ROOT / f'development/{name}-raw-predictions.json.gz') for name in ('new', 'parent')}
saved = {name: json.loads(gzip.decompress(raw)) for name, raw in payloads.items()}
grouped = {}
for name, predictions in saved.items():
    groups = defaultdict(list)
    for p in predictions:
        family = ','.join(sorted(set(p['record'].get('families', [])))) or p['record']['evaluation_stratum']
        groups[family].append(p['score'])
    grouped[name] = {family: summarize(scores) for family, scores in groups.items()}

probes, picked = [], Counter()
for p in saved['new']:
    row = p['record']
    if row['evaluation_stratum'] != 'targeted':
        continue
    for item, family in zip(row['items'], row['families'], strict=True):
        if picked[family] >= 32:
            continue
        quote = row['text'].encode()[item['start']:item['end']].decode()
        if family == 'target_dev_0':
            match = re.fullmatch(r'(.+?) \| time=(.+?) \| (.+)', quote)
            subject, when, phrase = match.groups()
        else:
            match = re.fullmatch(r'Chart of (.+?): (.+); timing: (.+)', quote)
            subject, phrase, when = match.groups()
        templates = {'original_hard': quote, 'canonical_control': f'{subject} {when}: {phrase}',
                     'new_metadata_control': f'subject={subject}; when={when}; {phrase}'}
        for layout, text in templates.items():
            probes.append({'id': f'paired-{family}-{picked[family]}-{layout}', 'text': text,
                           'items': [{**{k: item[k] for k in ATTRIBUTES}, 'start': 0, 'end': len(text.encode())}],
                           'original_family': family, 'layout': layout,
                           'tier': 'assistant_synthetic_unreviewed', 'split': 'dev', 'clinical_validation': False})
        picked[family] += 1
    if len(picked) == 2 and min(picked.values()) == 32:
        break

result = {'role': 'development-only paired syntax diagnostic; no training/test selection',
          'producer_sha256': core.digest(SELF), 'clinical_validation': False, 'semantic_code': CODE,
          'saved_prediction_groups': grouped, 'source_payloads': {k: core.digest(v) for k, v in payloads.items()},
          'paired_cases_per_original_family': dict(picked), 'readers': {}}
outputs = {'producer.py': SELF, 'paired-inputs.json': core.canonical(probes)}
for name, path in [('new', ROOT / 'reader'), ('parent', EVIDENCE / 'source-million-v1/reader')]:
    manifest_raw, weights = read(path / 'manifest.json'), read(path / 'weights.npz')
    parameters, config, vocabulary, manifest = load_student_bytes(manifest_raw, weights)
    threshold = manifest['training']['selected_threshold']
    aggregate, predictions = evaluate(parameters, config, vocabulary, probes, threshold)
    result['readers'][name] = {'manifest_sha256': core.digest(manifest_raw), 'weights_sha256': core.digest(weights),
        'threshold': threshold, 'aggregate': aggregate, 'model_calls': len(probes),
        'layouts': {layout: summarize([p['score'] for p in predictions if p['record']['layout'] == layout])
                    for layout in sorted({p['layout'] for p in probes})}}
    outputs[name + '-paired-predictions.json'] = core.canonical(predictions)
    if read(path / 'manifest.json') != manifest_raw or read(path / 'weights.npz') != weights:
        raise core.Invalid('diagnostic reader changed')
if check_code() != CODE or read(Path(__file__)) != SELF or any(read(ROOT / f'development/{n}-raw-predictions.json.gz') != raw
                                     for n, raw in payloads.items()):
    raise core.Invalid('diagnostic inputs changed')
outputs['report.json'] = core.canonical(result)
write_files(WORK / 'layout-regression-diagnostic-v2-guarded', outputs)
print(json.dumps(result), flush=True)
