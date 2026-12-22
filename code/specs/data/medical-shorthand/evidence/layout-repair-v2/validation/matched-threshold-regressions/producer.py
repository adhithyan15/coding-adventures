"""Saved-data analysis: compare v2 at its chosen threshold with a matched v1.

All old development is exposed. This joins prior fixed threshold-sweep outputs
to selected-v2 saved predictions; it performs zero model calls and changes no
selection or method. Corpus record equality prevents comparing different notes.
"""
import gzip
import json
from collections import Counter, defaultdict
from pathlib import Path

import core
from pointer.contract import ATTRIBUTES, scores
from runtime import read, write_files
from source_synth.app import check_code
from synthetic_reader.evaluate import summarize

WORK = Path('/workspace/medical-extractor-design')
ROOT = Path('/workspace/coding-adventures/code/specs/data/medical-shorthand/evidence/layout-repair-v2')
SELF, CODE = read(Path(__file__)), check_code()
collection_raw, report_raw = read(ROOT / 'COLLECTION.json'), read(ROOT / 'training/report.json')
collection, report = json.loads(collection_raw), json.loads(report_raw)
if (collection['producer_sha256'] != '622f926c716db0e4bae5b69ba9ab367bf156a662b753c5b357a4e685678184af'
        or collection['files']['training/report.json'] != {'bytes': len(report_raw), 'sha256': core.digest(report_raw)}):
    raise core.Invalid('training report differs from the approved collector inventory')
if report['stage'] != 'complete' or any(report['run_config']['code'][k] != v for k, v in CODE.items()):
    raise core.Invalid('regression analysis source/run epoch differs')
prior_root = WORK / 'layout-threshold-diagnostic-v2'
prior_raw = read(prior_root / 'report.json')
prior = json.loads(prior_raw)
if prior['semantic_code'] != CODE:
    raise core.Invalid('threshold diagnostic software differs')
threshold = report['selected_threshold']
result, samples, captured = {}, [], {}


def measure(predictions, mode):
    values, families = [], defaultdict(Counter)
    for p in predictions:
        row = p['record']
        source = row['text'].encode()
        prediction = p['grounded'] if mode == 'grounded' else p['prediction']
        score = scores(source, row['items'], prediction)
        if score != p['score']:
            raise core.Invalid('saved regression score cannot be reproduced')
        values.append(score)
        actual = {(i['span']['start'], i['span']['end']): i for i in core.validate(source, prediction)['items']}
        for item, family in zip(row['items'], row['families'], strict=True):
            counter = families[family]
            counter['gold'] += 1
            found = actual.get((item['start'], item['end']))
            if found is None:
                counter['missing_exact_span'] += 1
            else:
                counter['exact_span'] += 1
                counter['fully_correct'] += all(found[k] == item[k] for k in ATTRIBUTES)
                for key in ATTRIBUTES:
                    counter[key + '_correct_at_exact_span'] += found[key] == item[key]
    return {'metrics': summarize(values), 'frame_families': {k: dict(v) for k, v in families.items()}}


for mode in ('raw', 'grounded'):
    name = f'training/exposed_target_dev-new-{mode}.json'
    payload = read(ROOT / name)
    if collection['files'][name] != {'bytes': len(payload), 'sha256': core.digest(payload)}:
        raise core.Invalid('collected v2 prediction identity differs')
    selected = [p for p in json.loads(payload) if p['record']['evaluation_stratum'] == 'targeted']
    prior_name = f'v1-{threshold}-{mode}.json.gz'
    baseline_raw = read(prior_root / prior_name)
    if prior['predictions'][prior_name] != {'bytes': len(baseline_raw), 'sha256': core.digest(baseline_raw)}:
        raise core.Invalid('prior threshold prediction identity differs')
    baseline = json.loads(gzip.decompress(baseline_raw))
    if [p['record'] for p in selected] != [p['record'] for p in baseline]:
        raise core.Invalid('matched-threshold comparators use different notes')
    if (prior['comparisons'][f'v1-{threshold}']['weights_sha256'] != report['run_config']['parent_weights_sha256']
            or prior['comparisons'][f'v1-{threshold}']['manifest_sha256'] != report['run_config']['parent_manifest_sha256']):
        raise core.Invalid('matched-threshold comparator reader differs')
    result[mode] = {'v1': measure(baseline, mode), 'v2': measure(selected, mode)}
    captured[name] = core.digest(payload)
    captured[prior_name] = core.digest(baseline_raw)
    if mode == 'grounded':
        samples = [{'record': a['record'], 'v1': a, 'v2': b} for a, b in zip(baseline, selected, strict=True)
                   if not a['score']['exact'] and b['score']['exact']][:20]
if (read(Path(__file__)) != SELF or check_code() != CODE or read(ROOT / 'COLLECTION.json') != collection_raw
        or read(ROOT / 'training/report.json') != report_raw or read(prior_root / 'report.json') != prior_raw):
    raise core.Invalid('regression analysis authority epoch changed')
analysis = {'role': 'exposed-development regression diagnostic; no tuning', 'selected_threshold': threshold,
            'training_report_sha256': core.digest(report_raw), 'prior_threshold_report_sha256': core.digest(prior_raw),
            'collection_sha256': core.digest(collection_raw), 'producer_sha256': core.digest(SELF),
            'semantic_code': CODE, 'captured_predictions': captured, 'comparisons': result,
            'model_calls': 0, 'clinical_validation': False, 'first_twenty_improved_grounded_notes': samples}
write_files(WORK / 'layout-repair-regression-analysis-v2', {'report.json': core.canonical(analysis), 'producer.py': SELF})
print(json.dumps({'selected_threshold': threshold, 'comparisons': result, 'model_calls': 0}))
