"""Verify immutable corpus/cache/model identities before the long CPU update."""
import json
from pathlib import Path

import numpy as np

import core
from layout_repair import app
from pointer.experiment import load_student_bytes
from runtime import read, write_files
from source_curriculum import schedule, train
from source_synth import app as original

WORK = Path('/workspace/medical-extractor-design')
BASE = Path('/workspace/coding-adventures/code/specs/data/medical-shorthand')
SELF = read(Path(__file__))
original_raw = read(WORK / 'source-million-corpus-v1/manifest.json')
target_raw = read(WORK / 'layout-repair-targets-v2/manifest.json')
bm, _, _ = original.load(WORK / 'source-million-corpus-v1', manifest_raw=original_raw)
tm, _, _ = app.load(WORK / 'layout-repair-targets-v2', WORK / 'source-million-corpus-v1',
                    manifest_raw=target_raw, base_raw=original_raw)
parent = BASE / 'evidence/full-million-curriculum-v1/reader'
model_raw, weights = read(parent / 'manifest.json'), read(parent / 'weights.npz')
_, config, schema, model = load_student_bytes(model_raw, weights)
arrays, authority = train.original_cache(WORK / 'source-million-reader-v1', original_raw, bm, config, schema)
order, plan = schedule.plan(np, bm['counts']['train'], tm['counts']['train'], 100000, 32, 104729)
for name, entry in tm['files'].items():
    if original.file_hash(WORK / 'layout-repair-targets-v2' / name) != entry['sha256']:
        raise core.Invalid('preflight corpus shard differs')
if (model['weights_sha256'] != '41519f002c26c7878f4944d4090d7d753b6da8a01d2e1e9b0aa59b16a1601908'
        or plan['steps'] != 43750 or plan['coverage_step'] != 40625 or len(arrays['x']) != 1000000):
    raise core.Invalid('preflight does not match authorized v2 plan')
result = {'plan': plan, 'final_exposure': schedule.exposure(np, order, len(order), 1000000, 300000),
          'parent_weights_sha256': core.digest(weights), 'parent_manifest_sha256': core.digest(model_raw),
          'base_manifest_sha256': core.digest(original_raw), 'target_manifest_sha256': core.digest(target_raw),
          'base_cache': authority, 'runtime': train.runtime_identity(),
          'code': {**train.check_code(), **app.check_code()}, 'producer_sha256': core.digest(SELF),
          'model_calls': 0, 'clinical_validation': False}
if read(Path(__file__)) != SELF or read(WORK / 'layout-repair-targets-v2/manifest.json') != target_raw:
    raise core.Invalid('preflight source/manifest changed')
write_files(WORK, {'layout-repair-preflight-v2.json': core.canonical(result)})
print(json.dumps(result), flush=True)
