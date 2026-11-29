#!/usr/bin/env python3
"""Run separate clean controls and anchored workload mutations."""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile

PACKAGE = Path(__file__).resolve().parents[1]
ROOT = PACKAGE.parent
GO = Path('/workspace/scratch/db-go.09H7UF/go/bin/go')
ENV = os.environ.copy()
ENV.update({
    'GOTOOLCHAIN': 'local', 'GOWORK': 'off', 'GOPROXY': 'off',
    'GOMAXPROCS': '2', 'GOFLAGS': '-p=1',
    'GOCACHE': '/workspace/scratch/db-shared-go-compiler-cache.KMKqYD',
    'GOTMPDIR': '/tmp',
})


def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(name: str, test: str, overlay_file: Path | None = None, mutant: bool = False) -> None:
    args = [str(GO), 'test', '-count=1', '-v', '-run', f'^{test}$']
    if overlay_file is not None:
        args += ['-overlay', str(overlay_file)]
    args.append('.')
    result = subprocess.run(args, cwd=PACKAGE, env=ENV, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    marker = ('--- FAIL: ' if mutant else '--- PASS: ') + test
    if mutant:
        good = result.returncode != 0 and marker in result.stdout and 'shortest' in result.stdout.lower()
    else:
        good = result.returncode == 0 and marker in result.stdout
    if not good:
        raise SystemExit(f'{name}: expected {marker!r}, status={result.returncode}\n{result.stdout}')
    print(f'{name}: PASS ({marker}; exit {result.returncode})')


anchors = {
    PACKAGE / 'workload.go': digest(PACKAGE / 'workload.go'),
    ROOT / 'hdd-dispatch-selection' / 'selection.go': digest(ROOT / 'hdd-dispatch-selection' / 'selection.go'),
}
with tempfile.TemporaryDirectory(prefix='hdd-workload-mut-') as temp:
    tmp = Path(temp)
    run('clean-selected-index', 'TestShortestServiceDispatchesChosenIndexControl')
    source = (PACKAGE / 'workload.go').read_text()
    old = 'storageioqueuestate.DispatchAt(queue, decision.Index)'
    new = 'storageioqueuestate.DispatchAt(queue, 0)'
    if source.count(old) != 1:
        raise SystemExit('selected-index mutation anchor count mismatch')
    replacement = tmp / 'workload-mut.go'
    replacement.write_text(source.replace(old, new))
    overlay = tmp / 'overlay.json'
    overlay.write_text(json.dumps({'Replace': {str(PACKAGE / 'workload.go'): str(replacement)}}))
    run('mutant-selected-index', 'TestShortestServiceDispatchesChosenIndexControl', overlay, mutant=True)

    run('clean-rotation-cost', 'TestShortestServiceUsesRotationControl')
    source_path = ROOT / 'hdd-dispatch-selection' / 'selection.go'
    source = source_path.read_text()
    old = 'plan.TotalTicks < selected.Timing.TotalTicks'
    new = 'plan.SeekTicks < selected.Timing.SeekTicks'
    if source.count(old) != 1:
        raise SystemExit('rotation-cost mutation anchor count mismatch')
    replacement = tmp / 'selection-mut.go'
    replacement.write_text(source.replace(old, new))
    overlay = tmp / 'overlay-lower.json'
    overlay.write_text(json.dumps({'Replace': {str(source_path): str(replacement)}}))
    run('mutant-rotation-cost', 'TestShortestServiceUsesRotationControl', overlay, mutant=True)

for path, expected in anchors.items():
    if digest(path) != expected:
        raise SystemExit(f'production source changed during controls: {path}')
print('restored-production-digests: PASS')
