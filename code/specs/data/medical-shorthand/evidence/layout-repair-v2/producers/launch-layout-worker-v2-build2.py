"""Launch an authorized local experiment independently of tool-session lifetime.

Only fixed experiment commands are selectable. Each attempt reserves a fresh
receipt, runs in its own process session, records Bash wall/CPU resources and
an explicit exit status. Source/data artifacts retain their separate guards.
"""
import argparse
import hashlib
import json
import os
import shlex
import subprocess
from datetime import datetime, timezone
from pathlib import Path

WORK = Path('/workspace/medical-extractor-design')
BASE = Path('/workspace/coding-adventures/code/specs/data/medical-shorthand')
SELF = Path(__file__).read_bytes()
PYTHON = WORK / '.tools/pointer-venv/bin/python'
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('task', choices=('generate', 'threshold', 'train', 'finish', 'package', 'benchmark', 'collector', 'offline', 'figures'))
parser.add_argument('--attempt', type=int, required=True)
parser.add_argument('--after-pid', type=int, action='append', default=[])
parser.add_argument('--after-receipt', type=Path, action='append', default=[])
args = parser.parse_args()
if args.attempt < 1 or any(pid <= 1 for pid in args.after_pid):
    raise RuntimeError('invalid worker attempt or bound process')
commands = {
    'generate': [str(PYTHON), '-u', '-m', 'layout_repair.app', str(WORK / 'source-million-corpus-v1'),
                 str(WORK / 'full-million-targets-v1'), str(WORK / 'layout-repair-targets-v2'),
                 '--count', '200000', '--eval-count', '2048', '--test-count', '4096', '--seed', '91673'],
    'threshold': [str(PYTHON), '-u', str(WORK / 'audit-layout-thresholds-v2.py')],
    'train': [str(PYTHON), '-u', '-m', 'layout_repair.train', str(WORK / 'source-million-corpus-v1'),
              str(WORK / 'layout-repair-targets-v2'), str(WORK / 'source-million-reader-v1'),
              str(BASE / 'evidence/full-million-curriculum-v1/reader'), str(WORK / 'layout-repair-reader-v2'),
              '--seed', '104729', '--checkpoint-every', '5000', '--allow-assistant-synthetic'],
}
scripts = {'finish': 'finish-layout-repair-v2.py', 'package': 'package-layout-repair-training-v2.py',
           'benchmark': 'benchmark-layout-repair-reader-v2.py', 'collector': 'collect-layout-repair-evidence-v2.py',
           'offline': 'check-layout-repair-offline-inference-v2.py', 'figures': 'plot-layout-repair-results-v2.py'}
for task, script in scripts.items():
    commands[task] = ['python3' if task == 'figures' else str(PYTHON), '-u', str(WORK / script)]
if args.after_pid and args.task not in {'finish', 'collector', 'offline'}:
    raise RuntimeError('this task does not accept PID dependencies; use honored receipt dependencies')
if args.after_receipt and args.task in {'generate', 'threshold', 'train'}:
    raise RuntimeError('this task does not accept receipt dependencies')
if any(p.parent != WORK or p.is_symlink() for p in args.after_receipt):
    raise RuntimeError('receipt dependencies must be explicit owned workspace files')
command = commands[args.task]
for pid in args.after_pid:
    command.extend(('--after-pid', str(pid)))
for receipt_path in args.after_receipt:
    command.extend(('--after-receipt', str(receipt_path)))
names = {'generate': 'generation', 'train': 'training', 'threshold': 'threshold-diagnostic',
         'finish': 'postprocess', 'package': 'package', 'benchmark': 'benchmark',
         'collector': 'evidence-collection', 'offline': 'offline-inference', 'figures': 'figures'}
stem = 'layout-repair-' + names[args.task] + '-v2'
log, resources = WORK / (stem + '.log'), WORK / (stem + '.resources')
receipt = WORK / f'layout-worker-{args.task}-v2-attempt{args.attempt}.json'
status = WORK / f'layout-worker-{args.task}-v2-attempt{args.attempt}.exit'
if any(p.exists() for p in (log, resources, receipt, status)):
    raise RuntimeError('worker output already exists; preserve it and use a fresh attempt')
settings = os.environ.copy()
settings.update(PYTHONPATH=str(BASE), OPENBLAS_NUM_THREADS='1')
if args.task == 'train':
    settings.update(JAX_PLATFORMS='cpu', OMP_NUM_THREADS='4',
                    XLA_FLAGS='--xla_cpu_multi_thread_eigen=false intra_op_parallelism_threads=4')
if args.task == 'figures':
    settings['MPLCONFIGDIR'] = str(WORK / 'layout-repair-plot-cache-v2')
shell = ('umask 077\nset -o noclobber\n{ time ' + shlex.join(command) + ' > ' + shlex.quote(str(log))
         + ' 2>&1; } 2> ' + shlex.quote(str(resources)) + '\nlayout_worker_exit=$?\nprintf "%s\\n" "$layout_worker_exit" > '
         + shlex.quote(str(status)) + '\nexit "$layout_worker_exit"\n')
with receipt.open('x') as stream:
    process = subprocess.Popen(['/bin/bash', '-c', shell], cwd=BASE, env=settings, stdin=subprocess.DEVNULL,
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                               start_new_session=True, close_fds=True)
    record = {'task': args.task, 'attempt': args.attempt, 'supervisor_pid': process.pid,
              'started_at_utc': datetime.now(timezone.utc).isoformat(), 'command': command,
              'shell': shell, 'log': str(log), 'resources': str(resources), 'exit_status_file': str(status),
              'launcher_sha256': hashlib.sha256(SELF).hexdigest(),
              'numeric_environment': {k: settings.get(k) for k in ('JAX_PLATFORMS', 'OPENBLAS_NUM_THREADS', 'OMP_NUM_THREADS', 'XLA_FLAGS')},
              'clinical_validation': False}
    json.dump(record, stream, indent=2)
print(json.dumps(record))
