"""Publish completed saved evidence only; no inference or source mutation.

The original collector inventory remains immutable. This adjacent inventory
records offline inference, development diagnostics, figures and final worker
receipts that completed after or outside that collector's dependency graph.
Existing paths may be reused only when their bytes are already identical.
"""

import hashlib
import json
from pathlib import Path

WORK = Path('/workspace/medical-extractor-design')
ROOT = Path('/workspace/coding-adventures/code/specs/data/medical-shorthand/evidence/layout-repair-v2')
SELF = Path(__file__).read_bytes()


def read(path):
    if path.is_symlink() or any(p.is_symlink() for p in path.parents) or not path.is_file():
        raise RuntimeError('expected owned regular evidence file')
    with path.open('rb') as stream:
        data = stream.read(32 * 1024 * 1024 + 1)
    if len(data) > 32 * 1024 * 1024:
        raise RuntimeError('evidence exceeds publication budget')
    return data


def identity(data):
    return {'bytes': len(data), 'sha256': hashlib.sha256(data).hexdigest()}


collection_raw = read(ROOT / 'COLLECTION.json')
collection = json.loads(collection_raw)
if collection['producer_sha256'] != '622f926c716db0e4bae5b69ba9ab367bf156a662b753c5b357a4e685678184af':
    raise RuntimeError('unexpected completed collector')
for name, expected in collection['files'].items():
    if identity(read(ROOT / name)) != expected:
        raise RuntimeError('collected bytes differ: ' + name)
for role in ('train', 'finish', 'package', 'benchmark', 'collector', 'offline', 'figures'):
    if read(WORK / f'layout-worker-{role}-v2-attempt1.exit') != b'0\n':
        raise RuntimeError('pipeline did not complete successfully: ' + role)

files = {}


def capture(name, data):
    if name in files:
        raise RuntimeError('duplicate publication destination')
    files[name] = data


def tree(source, destination):
    for path in sorted(source.rglob('*')):
        if path.is_symlink():
            raise RuntimeError('source link rejected')
        if path.is_file():
            capture(destination + '/' + str(path.relative_to(source)), read(path))


tree(WORK / 'layout-repair-cold-inference-v2/case', 'native/cold-bacteremia')
for path in sorted((WORK / 'layout-repair-cold-inference-v2').iterdir()):
    if path.is_file():
        capture('validation/offline-inference/' + path.name, read(path))
tree(WORK / 'layout-repair-figures-v2-build3', 'figures')
tree(WORK / 'layout-repair-figures-v2', 'figures/initial-build')
tree(WORK / 'layout-repair-figures-v2-build2', 'figures/intermediate-build2')
tree(WORK / 'layout-repair-regression-analysis-v2', 'validation/matched-threshold-regressions')
tree(WORK / 'layout-repair-dev-step20000-v2', 'diagnostic-step20000')
metadata = read(WORK / 'layout-repair-reader-v2/dev-000020000.json')
checkpoint = json.loads(metadata)['checkpoint']
manifest = read(WORK / 'layout-repair-reader-v2/step-000020000/manifest.json')
weights = read(WORK / 'layout-repair-reader-v2/step-000020000/weights.npz')
diagnostic = json.loads(files['diagnostic-step20000/report.json'])
if (checkpoint['step'] != 20000 or checkpoint['path'] != 'step-000020000'
        or checkpoint['exposure']['eligible'] or json.loads(manifest)['training']['steps'] != 20000
        or identity(metadata)['sha256'] != diagnostic['checkpoint_metadata_sha256']
        or identity(manifest)['sha256'] != checkpoint['manifest_sha256']
        or identity(weights)['sha256'] != checkpoint['weights_sha256']
        or identity(manifest)['sha256'] != diagnostic['manifest_sha256']
        or identity(weights)['sha256'] != diagnostic['weights_sha256']):
    raise RuntimeError('ineligible diagnostic checkpoint identity differs')
capture('diagnostic-step20000/checkpoint/dev-000020000.json', metadata)
capture('diagnostic-step20000/checkpoint/manifest.json', manifest)
capture('diagnostic-step20000/checkpoint/weights.npz', weights)
for path in sorted(WORK.glob('layout-worker-*-v2-attempt*')):
    if path.suffix not in ('.json', '.exit'):
        raise RuntimeError('unexpected worker receipt type')
    capture('workers/' + path.name, read(path))
for name in ('check-layout-repair-offline-inference-v2.py', 'plot-layout-repair-results-v2.py',
             'plot-layout-repair-results-v2-build2.py', 'plot-layout-repair-results-v2-build3.py',
             'analyze-layout-repair-regressions-v2.py', 'diagnose-layout-repair-dev-step20000-v2.py',
             'launch-layout-worker-v2-build2.py', 'monitor-layout-repair-v2.py'):
    capture('producers/' + name, read(WORK / name))
for role in ('postprocess', 'package', 'benchmark', 'evidence-collection', 'offline-inference', 'figures'):
    for suffix in ('log', 'resources'):
        name = f'layout-repair-{role}-v2.{suffix}'
        capture('logs/' + name, read(WORK / name))
capture('producers/supplement-layout-repair-evidence-v2.py', SELF)
if read(ROOT / 'COLLECTION.json') != collection_raw or Path(__file__).read_bytes() != SELF:
    raise RuntimeError('supplement authority changed')
for name, data in files.items():
    path = ROOT / name
    path.parent.mkdir(parents=True, mode=0o700, exist_ok=True)
    if any(p.is_symlink() for p in path.parents):
        raise RuntimeError('destination parent link rejected')
    if path.exists():
        if read(path) != data:
            raise RuntimeError('refusing to replace existing evidence: ' + name)
    else:
        with path.open('xb') as stream:
            stream.write(data)
record = {'producer': identity(SELF), 'collection': identity(collection_raw),
          'model_calls': 0, 'clinical_validation': False,
          'files': {name: identity(data) for name, data in files.items()}}
with (ROOT / 'SUPPLEMENT.json').open('x') as stream:
    json.dump(record, stream, sort_keys=True, indent=2)
print(json.dumps({'stage': 'supplement_collected', 'files': len(files), 'model_calls': 0}))
