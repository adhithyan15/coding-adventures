"""NN61 extends the existing selected job; no unobserved second workflow."""
from __future__ import annotations

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[3]
PREFIX = 'code/packages/python/neural-graph-vm/'
INPUTS = (
    PREFIX + 'neural-graph-vm.warrant',
    PREFIX + 'tests/run_nn58_warrant.mjs',
    PREFIX + 'tests/nn58_warrant_contract.mjs',
    PREFIX + 'tests/test_nn58_warrant.mjs',
    PREFIX + 'required_capabilities.json',
    'code/specs/NN58-vm-scalar-affine-training-step.md',
    'code/specs/NN61-neural-vm-warrant-model-ci.md',
    'code/scripts/tests/test_nn58_warrant_ci_gate.py',
    'code/scripts/portfolio_checks.d/nn58-warrant-ci-guard.json',
    'code/scripts/tests/test_portfolio_checks.py',
    'code/programs/go/build-tool/internal/cigates/nn58_warrant_test.go',
)


class NN58WarrantCI(unittest.TestCase):
    def test_consumed_paths_select_existing_gate(self):
        data = json.loads((ROOT / 'code/specs/data/ci-gates.json').read_text())
        paths = data['gates']['torch-embedding-warrant-model']['paths']
        for path in INPUTS:
            with self.subTest(path=path):
                self.assertIn(path, paths)

    def test_actual_selected_job_runs_both_models_and_admission_suite(self):
        jobs = yaml.safe_load((ROOT / '.github/workflows/ci.yml').read_text())['jobs']
        job = jobs['torch-embedding-warrant-model']
        self.assertNotIn('continue-on-error', job)
        steps = job['steps']
        command_steps = [s for s in steps if 'run' in s]
        for needle in ['validate_torch_embedding_warrant.mjs',
                       'tests/test_nn58_warrant.mjs', 'tests/run_nn58_warrant.mjs']:
            found = [s for s in command_steps if needle in s['run']]
            self.assertEqual(len(found), 1, needle)
            self.assertNotIn('if', found[0])
            self.assertNotIn('continue-on-error', found[0])
        self.assertEqual(sum('npm run build' in s['run'] for s in command_steps), 1)
        self.assertEqual(sum('npm ci --ignore-scripts' in s['run'] for s in command_steps), 1)
        for step in command_steps:
            if 'tests/test_nn58_warrant.mjs' in step['run'] or 'tests/run_nn58_warrant.mjs' in step['run']:
                self.assertEqual(step['env']['WARRANT_COMPILER_ENTRY'],
                                 '${{ github.workspace }}/code/packages/typescript/warrant-compiler/dist/index.js')

    def test_real_validation_commands_propagate_each_failure(self):
        job = yaml.safe_load((ROOT / '.github/workflows/ci.yml').read_text())['jobs']['torch-embedding-warrant-model']
        commands = [s['run'] for s in job['steps'] if 'run' in s and 'node ' in s['run']]
        self.assertEqual(len(commands), 3)
        script = 'set -e\n' + '\n'.join(commands)
        with tempfile.TemporaryDirectory(prefix='nn58-job-') as temp:
            directory = Path(temp)
            node = directory / 'node'
            node.write_text('#!/bin/sh\nprintf "%s\\n" "$*" >> "$TRACE"\ncase "$*" in *"$REJECT"*) test "$REJECT" = NONE || exit 17;; esac\n')
            node.chmod(0o755)
            for reject in ['NONE', 'validate_torch_embedding_warrant.mjs', 'test_nn58_warrant.mjs', 'run_nn58_warrant.mjs']:
                trace = directory / 'trace'
                trace.write_text('')
                env = {**os.environ, 'PATH': str(directory) + os.pathsep + os.environ['PATH'],
                       'TRACE': str(trace), 'REJECT': reject,
                       'WARRANT_COMPILER_ENTRY': str(directory / 'compiler.js')}
                result = subprocess.run(['bash', '--noprofile', '--norc', '-c', script], env=env, check=False,
                                        capture_output=True, text=True, timeout=10)
                self.assertEqual(result.returncode == 0, reject == 'NONE', result.stderr)
                self.assertEqual(len(trace.read_text().splitlines()), 3 if reject == 'NONE' else
                                 ['validate_torch_embedding_warrant.mjs', 'test_nn58_warrant.mjs', 'run_nn58_warrant.mjs'].index(reject) + 1)


if __name__ == '__main__':
    unittest.main()
