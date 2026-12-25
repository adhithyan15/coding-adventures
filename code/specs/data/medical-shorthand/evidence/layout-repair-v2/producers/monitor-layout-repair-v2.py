"""Read-only progress probe; never loads a model or changes experiment state."""
import json
import subprocess
from pathlib import Path

WORK = Path('/workspace/medical-extractor-design')
TRAIN = WORK / 'layout-repair-reader-v2'
lines = (WORK / 'layout-repair-training-v2.log').read_text().splitlines()
latest = None
for line in reversed(lines):
    if line.startswith('{"step":'):
        latest = json.loads(line)
        break
dev_files = sorted(TRAIN.glob('dev-*.json'))
development = json.loads(dev_files[-1].read_bytes())['checkpoint'] if dev_files else None
states = {}
for task in ('train', 'finish', 'package', 'benchmark', 'collector', 'offline', 'figures'):
    path = WORK / f'layout-worker-{task}-v2-attempt1.json'
    receipt = json.loads(path.read_bytes())
    status = Path(receipt['exit_status_file'])
    states[task] = status.read_text().strip() if status.exists() else 'active_or_waiting'
process = subprocess.run(['ps', '-p', '111877', '-o', 'etimes=,pcpu=,rss=,stat='], capture_output=True, text=True)
result = {'last_training_step': latest['step'] if latest else 0, 'total_steps': 43750,
          'last_training_seconds': latest['seconds'] if latest else None,
          'loss': latest['loss'] if latest else None,
          'latest_dev': None if development is None else {'step': development['step'],
              'f1': development['dev']['f1'], 'exact_note_accuracy': development['dev']['exact_record_accuracy'],
              'threshold': development['dev']['threshold'], 'eligible': development['exposure']['eligible']},
          'worker_exit_states': states, 'process_elapsed_cpu_rssKiB_state': process.stdout.strip(),
          'any_failure': any(v not in {'0', 'active_or_waiting'} for v in states.values()),
          'all_complete': all(v == '0' for v in states.values()), 'model_calls': 0}
print(json.dumps(result))
