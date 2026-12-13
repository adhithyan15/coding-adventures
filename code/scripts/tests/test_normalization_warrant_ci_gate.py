"""NN62 extends the existing selected job; no unobserved second workflow."""
from __future__ import annotations

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[3]
PREFIX = 'code/packages/python/ml-framework-torch/'
INPUTS = (
    PREFIX + 'ml_framework_torch_normalization.warrant',
    PREFIX + 'tools/check_normalization_models.mjs',
    PREFIX + 'tools/normalization_model_contract.mjs',
    PREFIX + 'tools/test_normalization_models.mjs',
    PREFIX + 'tools/test_normalization_contract.mjs',
    'code/specs/NN60-torch-normalization-autograd.md',
    'code/specs/NN62-normalization-warrant-model-ci.md',
    'code/scripts/tests/test_normalization_warrant_ci_gate.py',
    'code/scripts/portfolio_checks.d/normalization-warrant-ci.json',
    'code/programs/go/build-tool/internal/cigates/normalization_warrant_test.go',
)


class NormalizationWarrantCI(unittest.TestCase):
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
                       'tools/test_normalization_models.mjs', 'tools/check_normalization_models.mjs',
                       'tools/test_normalization_contract.mjs']:
            found = [s for s in command_steps if needle in s['run']]
            self.assertEqual(len(found), 1, needle)
            self.assertNotIn('if', found[0])
            self.assertNotIn('continue-on-error', found[0])
        self.assertEqual(sum('npm run build' in s['run'] for s in command_steps), 1)
        self.assertEqual(sum('npm ci --ignore-scripts' in s['run'] for s in command_steps), 1)
        for step in command_steps:
            if 'tools/test_normalization_contract.mjs' in step['run']:
                self.assertEqual(step['env']['NN60_WARRANT_COMPILER'],
                                 '${{ github.workspace }}/code/packages/typescript/warrant-compiler/dist/index.js')
            elif any(name in step['run'] for name in ('tools/check_normalization_models.mjs', 'tools/test_normalization_models.mjs')):
                self.assertIn('code/packages/typescript/warrant-compiler/dist/index.js', step['run'])

    def test_real_validation_commands_propagate_each_failure(self):
        job = yaml.safe_load((ROOT / '.github/workflows/ci.yml').read_text())['jobs']['torch-embedding-warrant-model']
        commands = [s['run'] for s in job['steps'] if 'run' in s and 'node ' in s['run']]
        self.assertEqual(len(commands), 4)
        script = 'set -e\n' + '\n'.join(commands)
        with tempfile.TemporaryDirectory(prefix='nn62-job-') as temp:
            directory = Path(temp)
            node = directory / 'node'
            node.write_text('#!/bin/sh\nprintf "%s\\n" "$*" >> "$TRACE"\ncase "$*" in *"$REJECT"*) test "$REJECT" = NONE || exit 17;; esac\n')
            node.chmod(0o755)
            for reject in ['NONE', 'validate_torch_embedding_warrant.mjs', 'check_normalization_models.mjs', 'test_normalization_models.mjs', 'test_normalization_contract.mjs']:
                trace = directory / 'trace'
                trace.write_text('')
                env = {**os.environ, 'PATH': str(directory) + os.pathsep + os.environ['PATH'],
                       'TRACE': str(trace), 'REJECT': reject,
                       'NN60_WARRANT_COMPILER': str(directory / 'compiler.js')}
                result = subprocess.run(['bash', '--noprofile', '--norc', '-c', script], env=env, check=False,
                                        capture_output=True, text=True, timeout=10)
                self.assertEqual(result.returncode == 0, reject == 'NONE', result.stderr)
                self.assertEqual(len(trace.read_text().splitlines()), 4 if reject == 'NONE' else
                                 ['validate_torch_embedding_warrant.mjs', 'check_normalization_models.mjs', 'test_normalization_models.mjs', 'test_normalization_contract.mjs'].index(reject) + 1)


if __name__ == '__main__':
    unittest.main()
