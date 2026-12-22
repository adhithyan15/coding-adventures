"""Owned completion adapter: bind producer receipts, exit status and source bytes.

The caller supplies its root and allowed roles/launcher identities. Optional
process/clock callbacks allow real failure controls without modifying imported
state. This observes local completion; it is not a sandbox or remote attestation.
"""
import hashlib
import json
import time
from pathlib import Path

SELF = Path(__file__).read_bytes()


def check_code():
    if Path(__file__).read_bytes() != SELF:
        raise RuntimeError('completion adapter source changed')
    return hashlib.sha256(SELF).hexdigest()


def process_running(pid):
    try:
        # Parse after the final ')' because process names may contain spaces.
        state = Path(f"/proc/{pid}/stat").read_text().rsplit(')', 1)[1].split()[0]
    except FileNotFoundError:
        return False
    return state != 'Z'


def completion_bytes(path):
    if path.is_symlink() or any(p.is_symlink() for p in path.parents) or not path.is_file():
        raise RuntimeError("completion record must be an owned regular file")
    with path.open('rb') as stream:
        data = stream.read(16385)
    if len(data) > 16384:
        raise RuntimeError("completion record exceeds budget")
    return data


def wait_dependencies(root, paths, expected_tasks, approved_launchers, *, process_alive=None, pause=None):
    check_code()
    process_alive = process_running if process_alive is None else process_alive
    pause = time.sleep if pause is None else pause
    captures = []
    for path in paths:
        payload = completion_bytes(path)
        receipt = json.loads(payload)
        task, attempt = receipt.get('task'), receipt.get('attempt')
        if (task not in expected_tasks or type(attempt) is not int or not 1 <= attempt <= 10000
                or path != root / f'layout-worker-{task}-v2-attempt{attempt}.json'
                or type(receipt.get('supervisor_pid')) is not int or receipt['supervisor_pid'] <= 1
                or receipt.get('launcher_sha256') not in approved_launchers):
            raise RuntimeError("unexpected producer completion binding")
        status = root / f'layout-worker-{task}-v2-attempt{attempt}.exit'
        stems = {'generate': 'generation', 'threshold': 'threshold-diagnostic', 'train': 'training', 'finish': 'postprocess', 'package': 'package',
                 'benchmark': 'benchmark', 'collector': 'evidence-collection'}
        stem = 'layout-repair-' + stems[task] + '-v2'
        if (receipt.get('exit_status_file') != str(status) or receipt.get('log') != str(root / (stem + '.log'))
                or receipt.get('resources') != str(root / (stem + '.resources'))):
            raise RuntimeError("producer completion paths differ")
        prefix = [str(root / '.tools/pointer-venv/bin/python'), '-u']
        expected = prefix + (['-m', 'layout_repair.train'] if task == 'train' else ['-m', 'layout_repair.app'] if task == 'generate' else [str(root / {
            'threshold': 'audit-layout-thresholds-v2.py',
            'finish': 'finish-layout-repair-v2.py', 'package': 'package-layout-repair-training-v2.py',
            'benchmark': 'benchmark-layout-repair-reader-v2.py', 'collector': 'collect-layout-repair-evidence-v2.py'}[task])])
        if not isinstance(receipt.get('command'), list) or receipt['command'][:len(expected)] != expected:
            raise RuntimeError("producer command identity differs")
        captures.append((path, payload, receipt, status))
    if len(captures) != len(expected_tasks) or {r['task'] for _, _, r, _ in captures} != expected_tasks:
        raise RuntimeError("missing or duplicate producer completion dependency")
    evidence = []
    for path, payload, receipt, status in captures:
        while True:
            done = completion_bytes(status) if status.exists() else b''
            if done:
                if done != b'0\n':
                    raise RuntimeError("upstream producer did not exit successfully")
                break
            if not process_alive(receipt['supervisor_pid']):
                raise RuntimeError("upstream producer ended without a successful completion record")
            pause(5)
        if completion_bytes(path) != payload:
            raise RuntimeError("producer receipt changed while waiting")
        evidence.append({'task': receipt['task'], 'receipt': path.name,
                         'receipt_sha256': hashlib.sha256(payload).hexdigest(),
                         'exit_status_sha256': hashlib.sha256(done).hexdigest(),
                         'supervisor_pid': receipt['supervisor_pid'],
                         'launcher_sha256': receipt['launcher_sha256'], 'waiter_sha256': check_code()})
    check_code()
    return evidence

