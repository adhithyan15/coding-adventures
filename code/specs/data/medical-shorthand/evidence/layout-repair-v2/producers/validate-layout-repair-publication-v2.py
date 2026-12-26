"""Final saved-artifact audit and complete publication inventory; no models.

This does not regenerate trained or native artifacts. It verifies the completed
collector/supplement, all downloadable-kit members and the selected reader,
then inventories the reviewed documentation together with captured bytes.
"""
import hashlib
import json
import zipfile
from pathlib import Path

WORK = Path('/workspace/medical-extractor-design')
ROOT = Path('/workspace/coding-adventures/code/specs/data/medical-shorthand/evidence/layout-repair-v2')
SELF = Path(__file__).read_bytes()


def identity(data):
    return {'bytes': len(data), 'sha256': hashlib.sha256(data).hexdigest()}


def read(path):
    if path.is_symlink() or any(p.is_symlink() for p in path.parents) or not path.is_file():
        raise RuntimeError('expected regular publication input')
    return path.read_bytes()


records = {}
for filename in ('COLLECTION.json', 'SUPPLEMENT.json'):
    data = read(ROOT / filename)
    record = json.loads(data)
    for name, expected in record['files'].items():
        if identity(read(ROOT / name)) != expected:
            raise RuntimeError('captured evidence changed: ' + name)
    records[filename] = {'identity': identity(data), 'verified_files': len(record['files'])}
report_raw = read(ROOT / 'training/report.json')
report = json.loads(report_raw)
if (report['stage'] != 'complete' or report['last_step'] != 43750
        or report['selected_checkpoint']['step'] != 43750
        or not report['selected_exposure']['eligible']
        or report['selected_exposure']['original_unique'] != 1000000
        or report['selected_exposure']['target_unique'] != 300000
        or report['selected_exposure']['draws'] != 1400000):
    raise RuntimeError('completed training coverage differs')
for filename, key in [('manifest.json', 'manifest_sha256'), ('weights.npz', 'weights_sha256')]:
    if identity(read(ROOT / 'reader' / filename))['sha256'] != report['evaluated_reader'][key]:
        raise RuntimeError('published reader differs')
kit_record = json.loads(read(ROOT / 'training-kit.json'))
archive = WORK / 'layout-repair-cpu-training-kit-v2.zip'
with archive.open('rb') as stream:
    if hashlib.file_digest(stream, 'sha256').hexdigest() != kit_record['sha256']:
        raise RuntimeError('downloadable kit identity differs')
with zipfile.ZipFile(archive) as z:
    if len(z.namelist()) != len(set(z.namelist())) or z.testzip() is not None:
        raise RuntimeError('archive CRC or uniqueness check failed')
    inventory = json.loads(z.read('provenance/training-kit-inventory.json'))
    if set(z.namelist()) != set(inventory) | {'provenance/training-kit-inventory.json'}:
        raise RuntimeError('archive inventory coverage differs')
    for name, expected in inventory.items():
        if identity(z.read(name)) != expected:
            raise RuntimeError('kit member hash differs: ' + name)
    if z.read('training/report.json') != report_raw:
        raise RuntimeError('kit report differs from publication')
benchmark = json.loads(read(ROOT / 'validation/inference-benchmark.json'))
offline = json.loads(read(ROOT / 'validation/offline-inference/report.json'))
if (benchmark['model_calls'] != 248 or benchmark['jax_loaded']
        or offline['cold_create']['new_model_calls'] != 1 or offline['cold_create']['jax_loaded']
        or offline['cold_stdlib_replay']['model_calls']
        or offline['cold_stdlib_replay']['neural_runtime_loaded']):
    raise RuntimeError('inference or replay evidence differs')
for filename in ('development.csv', 'fresh-holdout.csv'):
    final = read(ROOT / 'figures' / filename)
    if any(read(ROOT / 'figures' / earlier / filename) != final
           for earlier in ('initial-build', 'intermediate-build2')):
        raise RuntimeError('presentation fix changed numerical data')
for role in ('train', 'finish', 'package', 'benchmark', 'collector', 'offline', 'figures'):
    if read(ROOT / f'workers/layout-worker-{role}-v2-attempt1.exit') != b'0\n':
        raise RuntimeError('worker did not finish successfully')
if Path(__file__).read_bytes() != SELF:
    raise RuntimeError('publication validator changed during audit')
with (ROOT / 'producers/validate-layout-repair-publication-v2.py').open('xb') as stream:
    stream.write(SELF)
result = {'producer': identity(SELF), 'captured': records,
          'training_report': identity(report_raw), 'kit_sha256': kit_record['sha256'],
          'kit_members_verified': len(inventory), 'native_case_directories': len(list((ROOT / 'native').iterdir())),
          'successful_pipeline_workers': 7, 'model_calls': 0, 'clinical_validation': False}
with (ROOT / 'validation/publication.json').open('x') as stream:
    json.dump(result, stream, indent=2, sort_keys=True)
files = {}
for path in sorted(ROOT.rglob('*')):
    if path.is_symlink():
        raise RuntimeError('publication contains a link')
    if path.is_file():
        name = str(path.relative_to(ROOT))
        if name == 'INVENTORY.json':
            raise RuntimeError('refusing to replace a completed inventory')
        files[name] = identity(read(path))
with (ROOT / 'INVENTORY.json').open('x') as stream:
    json.dump({'role': 'complete published v2 evidence excluding this inventory',
               'clinical_validation': False, 'files': files}, stream, sort_keys=True, indent=2)
print(json.dumps({**result, 'inventoried_files': len(files)}))
