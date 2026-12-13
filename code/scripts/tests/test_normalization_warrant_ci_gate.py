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

# Own names are the dispatch boundary. Unrelated model steps can share the
# compiler job without changing this lane's failure witnesses or admission.
COMMANDS = {
    'Validate normalization Warrant model':
        'node code/packages/python/ml-framework-torch/tools/check_normalization_models.mjs code/packages/typescript/warrant-compiler/dist/index.js',
    'Test normalization model CLI admission':
        'node code/packages/python/ml-framework-torch/tools/test_normalization_models.mjs code/packages/typescript/warrant-compiler/dist/index.js',
    'Test normalization model helper admission':
        "node --test --experimental-test-coverage --test-coverage-include='**/normalization_model_contract.mjs' code/packages/python/ml-framework-torch/tools/test_normalization_contract.mjs",
}
HELPER_ENV = {
    'NN60_WARRANT_COMPILER': '${{ github.workspace }}/code/packages/typescript/warrant-compiler/dist/index.js',
}


class NormalizationWarrantCI(unittest.TestCase):
    def check_workflow(self, source, oracle):
        """Give the real checker a private, successfully parsed workflow input."""
        global ROOT
        self.assertIsInstance(yaml.safe_load(source)['jobs'], dict)
        original = ROOT
        with tempfile.TemporaryDirectory(prefix='nn62-workflow-input-') as temp:
            ROOT = Path(temp)
            target = ROOT / '.github/workflows/ci.yml'
            target.parent.mkdir(parents=True)
            target.write_text(source)
            try:
                oracle()
            finally:
                ROOT = original

    def test_command_dispatch_allows_an_additional_independent_model(self):
        source = (ROOT / '.github/workflows/ci.yml').read_text()
        marker = '      - name: Validate normalization Warrant model\n'
        source = source.replace(marker,
            '      - name: Independent compatibility model\n'
            '        run: node independent-compatibility-model.mjs\n' + marker)
        self.check_workflow(source, self.test_real_validation_commands_propagate_each_failure)

    def test_owned_payload_oracle_rejects_altered_steps(self):
        source = (ROOT / '.github/workflows/ci.yml').read_text()
        steps = yaml.safe_load(source)['jobs']['torch-embedding-warrant-model']['steps']
        for step in steps:
            if step.get('name') not in ('Validate normalization Warrant model',
                'Test normalization model CLI admission', 'Test normalization model helper admission'):
                continue
            marker = '      - name: ' + step['name'] + '\n'
            command = '        run: ' + step['run'] + '\n'
            block = marker
            if 'env' in step:
                block += '        env:\n          NN60_WARRANT_COMPILER: ' + step['env']['NN60_WARRANT_COMPILER'] + '\n'
            block += command
            self.assertIn(block, source)
            variants = [
                ('missing named payload', source.replace(marker, marker.replace(step['name'], 'Removed payload'))),
                ('duplicate payload', source.replace(block, block + block)),
                ('wrong command', source.replace(command, command.rstrip() + ' --unexpected\n')),
                ('masked failure', source.replace(command, command.rstrip() + ' || true\n')),
                ('conditional', source.replace(marker, marker + '        if: false\n')),
            ]
            if 'env' in step:
                variants.append(('extra compiler environment', source.replace(marker + '        env:\n',
                    marker + '        env:\n          EXTRA_COMPILER: elsewhere.js\n')))
            for label, altered in variants:
                with self.subTest(step=step['name'], case=label):
                    with self.assertRaises(AssertionError):
                        self.check_workflow(altered, self.test_actual_selected_job_runs_both_models_and_admission_suite)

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
        for name, command in COMMANDS.items():
            found = [s for s in steps if s.get('name') == name]
            self.assertEqual(len(found), 1, name)
            owned = found[0]
            self.assertEqual(owned.get('run'), command, 'owned command must be plain and exact')
            expected_keys = {'name', 'run'}
            if name == 'Test normalization model helper admission':
                expected_keys.add('env')
                self.assertEqual(owned.get('env'), HELPER_ENV)
            self.assertEqual(set(owned), expected_keys,
                             'owned payload cannot be conditional, masked or redirected')
        self.assertEqual(sum('npm run build' in s['run'] for s in command_steps), 1)
        self.assertEqual(sum('npm ci --ignore-scripts' in s['run'] for s in command_steps), 1)
        # NN57's independently registered guard validates the Torch step's
        # exact root command. Preserve its named presence here too.
        self.assertEqual(sum(s.get('name') == 'Validate Torch embedding Warrant model' for s in steps), 1)

    def test_real_validation_commands_propagate_each_failure(self):
        job = yaml.safe_load((ROOT / '.github/workflows/ci.yml').read_text())['jobs']['torch-embedding-warrant-model']
        required = ['Validate Torch embedding Warrant model', *COMMANDS]
        selected = [s for s in job['steps'] if s.get('name') in required]
        self.assertEqual([s['name'] for s in selected], required,
                         'required named payloads must be unique and ordered')
        commands = [s['run'] for s in selected]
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
