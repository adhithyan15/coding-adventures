"""Archive and retain the completed showcase without rewriting captured bytes."""
import hashlib
import json
import zipfile
from pathlib import Path

WORK = Path('/workspace/medical-extractor-design')
ROOT = WORK / 'mycin-v2-showcase-001'
DEST = Path('/workspace/coding-adventures/code/specs/data/medical-shorthand/evidence/showcase-v2')
SELF = Path(__file__).read_bytes()


def identity(data):
    return {'bytes': len(data), 'sha256': hashlib.sha256(data).hexdigest()}


def read(path):
    if path.is_symlink() or any(p.is_symlink() for p in path.parents) or not path.is_file():
        raise RuntimeError('expected owned regular showcase file')
    return path.read_bytes()


sources = json.loads(read(ROOT / 'source-archives.json'))
for prefix, pins in [('runtime', sources['runtime_pins']), ('clinical-assets', sources['clinical_pins'])]:
    for name, digest in pins.items():
        if identity(read(ROOT / prefix / name))['sha256'] != digest:
            raise RuntimeError('frozen runtime or clinical asset changed')
summary = json.loads(read(ROOT / 'run/summary.json'))
browser = json.loads(read(ROOT / 'browser-check.json'))
if summary['fresh_model_calls'] != 3 or len(summary['cold_replays']) != 5 or len(browser['results']) != 6:
    raise RuntimeError('showcase execution is incomplete')
for value in summary['cold_replays'].values():
    replay = value['result']
    if value['exit_code'] or not replay['replayed'] or replay['model_calls'] or replay['neural_runtime_loaded']:
        raise RuntimeError('cold replay did not verify')
command = ['PYTHONPATH=.', 'OPENBLAS_NUM_THREADS=1', str(WORK / '.tools/pointer-venv/bin/python'),
           '../produce_showcase.py', '--reader', '../reader', '--clinical-root', '../clinical-assets',
           '--output', '../run', '--cli', '/workspace/coding-adventures/code/packages/rust/target/debug/adj-lang-cli',
           '--verify', '/workspace/coding-adventures/code/packages/rust/target/debug/adj-verify']
run = {'purpose': 'fresh local execution of previously exposed synthetic showcase controls',
       'cwd': str(ROOT / 'runtime'), 'command': command, 'exit_code': 0,
       'producer': identity(read(ROOT / 'produce_showcase.py')), 'summary': identity(read(ROOT / 'run/summary.json')),
       'render_producer': identity(read(ROOT / 'render_showcase.py')),
       'native_binaries': summary['native_binaries'], 'clinical_validation': False,
       'model_calls': 3, 'cold_replay_model_calls': 0, 'new_dependencies': 0,
       'effects': 'owned local application filesystem/NumPy/native subprocess effects; optional headless check uses existing browser and report-only loopback listener',
       'capability_gaps': 'existing runtime profiles are declarations; generated scoped interfaces and full transitive-effect analysis remain gaps; no OS confinement claim'}
readme = '''# MYCIN v2 end-to-end showcase

Open **index.html** from the downloaded archive for a standalone recorded
walkthrough. It requires no server, scripts, numerical libraries or network.
The [presenter guide](WALKTHROUGH.md) includes commands to rerun actual inference
and CPU reasoning using an explicitly selected local environment and binaries.

This fresh execution uses the exact saved v2 reader: three neural calls, a
supplied typed answer, an existing CAS rulebook update and five cold stdlib
replays with zero neural calls. Exact source spans, raw/grounded frames,
actual emitted ADJ, CPU questions, all reports and CAS objects are retained.
The two supplemental uncertainty/query controls are recorded predictions from
the earlier completed experiment, separately labeled, not new showcase calls.

The HTML route passed six mobile/tablet/desktop theme checks (320/768/1280px),
keyboard expansion, all audit panels expanded, 200% zoom and no remote requests.
Screenshots were visually inspected. Browser automation is existing test tooling,
not an application dependency; the reader still requires local NumPy for new
inference. Native executables are not bundled. Saved replay pins their exact
Linux hashes; the producer's socket-denied cold replay is Linux-specific.
The static viewer can be shown on a Mac without running that Linux harness.

Synthetic controls and unreviewed draft clinical rules do not establish medical
accuracy. Scores are uncalibrated and treatment constraints illustrative. Profiles
and typed answers are supplied inputs. Updating a rule demonstrates localized
recomputation, not clinical correctness of the replacement. The socket filter
is an observed offline control, not complete OS confinement. Source capability
profiles and transitive analysis gaps remain explicit in RUN.json.

Original training results and archives remain unchanged under ../layout-repair-v2/.
Downloadable showcase identity is in ARCHIVE.json; INVENTORY.json binds all
showcase payloads except itself and the final archive receipt. Python bytecode
caches are excluded; all 89 frozen runtime source/assets and 14 clinical assets
are pinned to the already verified source archives.
'''
for name, data in [('RUN.json', json.dumps(run, sort_keys=True, indent=2).encode()),
                   ('README.md', readme.encode()), ('package_showcase.py', SELF)]:
    with (ROOT / name).open('xb') as stream:
        stream.write(data)
files = {}
for path in sorted(ROOT.rglob('*')):
    if '__pycache__' in path.parts:
        continue
    if path.is_symlink():
        raise RuntimeError('showcase link rejected')
    if path.is_file():
        name = str(path.relative_to(ROOT))
        if name.startswith(('runtime/', 'clinical-assets/')):
            continue
        files[name] = read(path)
for prefix, pins in [('runtime', sources['runtime_pins']), ('clinical-assets', sources['clinical_pins'])]:
    for name, digest in pins.items():
        data = read(ROOT / prefix / name)
        if identity(data)['sha256'] != digest:
            raise RuntimeError('frozen source changed while capturing')
        files[prefix + '/' + name] = data
inventory = {'files': {name: identity(data) for name, data in files.items()},
             'excluded': ['INVENTORY.json', 'ARCHIVE.json', '**/__pycache__/**'], 'clinical_validation': False}
inventory_raw = json.dumps(inventory, sort_keys=True, indent=2).encode()
with (ROOT / 'INVENTORY.json').open('xb') as stream:
    stream.write(inventory_raw)
files['INVENTORY.json'] = inventory_raw
archive = WORK / 'mycin-v2-end-to-end-showcase.zip'
with zipfile.ZipFile(archive, 'x', zipfile.ZIP_DEFLATED, compresslevel=6) as z:
    for name, data in files.items():
        z.writestr(name, data)
with zipfile.ZipFile(archive) as z:
    if len(z.namelist()) != len(files) or z.testzip() is not None:
        raise RuntimeError('archive inventory/CRC failed')
    for name, data in files.items():
        if z.read(name) != data:
            raise RuntimeError('archive bytes differ')
with archive.open('rb') as stream:
    digest = hashlib.file_digest(stream, 'sha256').hexdigest()
receipt = {'path': str(archive), 'sha256': digest, 'bytes': archive.stat().st_size,
           'members': len(files), 'producer_sha256': identity(SELF)['sha256'],
           'inventory': identity(inventory_raw), 'model_calls': 0, 'clinical_validation': False}
receipt_raw = json.dumps(receipt, sort_keys=True, indent=2).encode()
with (ROOT / 'ARCHIVE.json').open('xb') as stream:
    stream.write(receipt_raw)
files['ARCHIVE.json'] = receipt_raw
DEST.mkdir(mode=0o700, parents=True, exist_ok=False)
for name, data in files.items():
    path = DEST / name
    path.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
    with path.open('xb') as stream:
        stream.write(data)
    if read(path) != data:
        raise RuntimeError('published evidence differs')
if Path(__file__).read_bytes() != SELF:
    raise RuntimeError('packager source changed')
print(json.dumps(receipt))
