"""Rescore saved development-only predictions and expose family/attribute errors."""
import gzip
import json
from collections import Counter, defaultdict
from pathlib import Path

import core
from pointer.contract import ATTRIBUTES, scores
from runtime import read, write_files
from source_synth.app import check_code
from synthetic_reader.evaluate import summarize

ROOT = Path('/workspace/medical-extractor-design/layout-threshold-diagnostic-v2')
SELF = read(Path(__file__))
report_raw = read(ROOT / 'report.json')
report = json.loads(report_raw)
CODE = check_code()
if report['semantic_code'] != CODE:
    raise core.Invalid('threshold diagnostic software epoch differs')
result = {}
for filename, expected in report['predictions'].items():
    path = ROOT / filename
    if path.parent != ROOT or path.is_symlink():
        raise core.Invalid('unsafe prediction artifact')
    raw = read(path)
    if len(raw) != expected['bytes'] or core.digest(raw) != expected['sha256']:
        raise core.Invalid('threshold prediction differs')
    decoded = gzip.decompress(raw)
    if len(decoded) > 32 * 1024 * 1024:
        raise core.Invalid('decoded prediction budget exceeded')
    records = json.loads(decoded)
    mode = 'grounded' if '-grounded.' in filename else 'raw'
    groups, frames, all_scores = defaultdict(list), defaultdict(Counter), []
    for p in records:
        row = p['record']
        source = row['text'].encode()
        prediction = p['grounded'] if mode == 'grounded' else p['prediction']
        measured = scores(source, row['items'], prediction)
        if p['score'] != measured:
            raise core.Invalid('saved threshold score does not reproduce')
        all_scores.append(measured)
        group = ','.join(sorted(set(row['families'])))
        groups[group].append(measured)
        actual = {(i['span']['start'], i['span']['end']): i for i in core.validate(source, prediction)['items']}
        for item, family in zip(row['items'], row['families'], strict=True):
            counter = frames[family]
            counter['gold'] += 1
            span = item['start'], item['end']
            found = actual.get(span)
            if found is None:
                counter['missing_exact_span'] += 1
            else:
                counter['exact_span'] += 1
                counter['fully_correct'] += all(item[k] == found[k] for k in ATTRIBUTES)
                for key in ATTRIBUTES:
                    counter[key + '_correct_at_exact_span'] += item[key] == found[key]
            counter['fragment_predictions_inside_gold'] += sum(item['start'] <= a < b <= item['end'] and (a, b) != span
                                                               for a, b in actual)
    label = filename.split('-raw.')[0].split('-grounded.')[0]
    aggregate = summarize(all_scores)
    if any(report['comparisons'][label][mode][k] != v for k, v in aggregate.items()):
        raise core.Invalid('threshold aggregate differs')
    result[filename] = {'aggregate': aggregate, 'note_family_groups': {k: summarize(v) for k, v in groups.items()},
                        'frame_family_errors': {k: dict(v) for k, v in frames.items()}}
if check_code() != CODE or read(ROOT / 'report.json') != report_raw or read(Path(__file__)) != SELF:
    raise core.Invalid('threshold summary epoch changed')
summary = {'source_report_sha256': core.digest(report_raw), 'producer_sha256': core.digest(SELF),
           'semantic_code': CODE, 'model_calls': 0, 'clinical_validation': False, 'predictions': result}
write_files(ROOT, {'family-analysis.json': core.canonical(summary), 'family-analysis-producer.py': SELF})
print(json.dumps({'model_calls': 0, 'files_rescored': len(result)}))
