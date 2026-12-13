"""NN61 extends the existing selected job; no unobserved second workflow."""
from __future__ import annotations

import json
import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from test_torch_embedding_warrant_ci_gate import job as workflow_job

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
    'code/scripts/portfolio_checks.py',
    'code/scripts/tests/test_ci_metadata_consumer_split.py',
    'code/programs/go/build-tool/internal/cigates/nn58_warrant_test.go',
)


def model_command_steps(source: str) -> list[dict]:
    """Read the existing plain-scalar run-step profile with stdlib helpers.

    GitHub validates YAML syntax. This independent guard deliberately pins the
    reviewed scalar profile rather than acquiring an undeclared YAML package.
    A different run representation is rejected until its contract is reviewed.
    """
    block = workflow_job(source, 'torch-embedding-warrant-model')
    allowed_job = {'name', 'needs', 'if', 'runs-on', 'timeout-minutes', 'permissions', 'steps'}
    allowed_step = {'uses', 'with', 'working-directory', 'env', 'run'}
    for line in block.splitlines()[1:]:
        if re.match(r'^    [^ ]', line):
            key = re.fullmatch(r'    ([a-z-]+):.*', line)
            if key is None or key[1] not in allowed_job:
                raise AssertionError('unreviewed model job mapping key')
        if line.startswith('      - ') and not line.startswith('      - name: '):
            raise AssertionError('model job uses only explicitly named steps')
        if re.match(r'^        [^ ]', line):
            key = re.fullmatch(r'        ([a-z-]+):.*', line)
            if key is None or key[1] not in allowed_step:
                raise AssertionError('unreviewed or conditional model step key')
    steps = []
    for part in re.split(r'(?m)(?=^      - name: )', block):
        runs = re.findall(r'^        run:(.*)$', part, re.MULTILINE)
        if not runs:
            continue
        if len(runs) != 1 or not runs[0].strip() or runs[0].strip() in ('|', '>'):
            raise AssertionError('model job run must use the reviewed scalar profile')
        entry = {'run': runs[0].strip(), 'env': {}}
        for key in ('if', 'continue-on-error'):
            if re.search(r'^        ' + key + ':', part, re.MULTILINE):
                entry[key] = True
        paths = re.findall(r'^          WARRANT_COMPILER_ENTRY: (.+)$', part, re.MULTILINE)
        if len(paths) == 1:
            entry['env']['WARRANT_COMPILER_ENTRY'] = paths[0]
        steps.append(entry)
    return steps


class NN58WarrantCI(unittest.TestCase):
    def check_workflow(self, source, oracle):
        """Run the existing oracle on an invocation-owned workflow fixture."""
        with tempfile.TemporaryDirectory(prefix='nn58-composition-') as temp:
            root = Path(temp)
            target = root / '.github/workflows/ci.yml'
            target.parent.mkdir(parents=True)
            target.write_text(source)
            with patch(__name__ + '.ROOT', root):
                oracle()

    def test_named_dispatch_allows_public_norm_and_additional_models(self):
        source = (ROOT / '.github/workflows/ci.yml').read_text()
        anchor = '      - name: Validate NN58 scalar VM Warrant model\n'
        extra = ('      - name: Additional compatibility model\n'
                 '        run: node independent-compatibility-model.mjs\n')
        self.check_workflow(source.replace(anchor, extra + anchor),
                            self.test_real_validation_commands_propagate_each_failure)

    def test_owned_payload_oracle_rejects_renaming_masking_and_extra_fields(self):
        source = (ROOT / '.github/workflows/ci.yml').read_text()
        for name in ('Test NN58 model admission', 'Validate NN58 scalar VM Warrant model'):
            marker = '      - name: ' + name + '\n'
            body = source.split(marker, 1)[1].split('\n      - name:', 1)[0]
            command = re.search(r'^        run: .+$', body, re.MULTILINE)[0]
            variants = {
                'renamed': source.replace(marker, marker.replace(name, 'Removed own payload')),
                'masked': source.replace(command, command + ' || true'),
                'wrong argv': source.replace(command, command + ' --unexpected'),
                'redirected cwd': source.replace(marker, marker + '        working-directory: elsewhere\n'),
                'extra env': source.replace(marker + '        env:\n',
                    marker + '        env:\n          EXTRA_COMPILER: elsewhere.js\n'),
            }
            for label, altered in variants.items():
                with self.subTest(step=name, case=label), self.assertRaises(AssertionError):
                    self.check_workflow(altered,
                        self.test_actual_selected_job_runs_both_models_and_admission_suite)

    def test_foreign_norm_environment_requires_its_exact_binding(self):
        source = (ROOT / '.github/workflows/ci.yml').read_text()
        anchor = '      - name: Test normalization model helper admission\n'
        body = source.split(anchor, 1)[1].split('\n      - name:', 1)[0]
        variants = {
            'wrong compiler': body.replace('NN60_WARRANT_COMPILER: ${{ github.workspace }}',
                                            'NN60_WARRANT_COMPILER: elsewhere/${{ github.workspace }}'),
            'extra env': body.replace('        env:\n', '        env:\n          EXTRA_COMPILER: elsewhere.js\n'),
            'wrong command': body.replace('        run: node ', '        run: node --unexpected '),
        }
        for label, altered in variants.items():
            with self.subTest(case=label), self.assertRaises(AssertionError):
                model_command_steps(source.replace(body, altered))

    def test_scalar_profile_rejects_quoted_conditions_merges_and_unnamed_steps(self):
        source = (ROOT / '.github/workflows/ci.yml').read_text()
        anchor = '      - name: Validate NN58 scalar VM Warrant model\n'
        self.assertEqual(source.count(anchor), 1)
        for replacement in (
            anchor + '        "if": false\n',
            anchor + "        'continue-on-error': true\n",
            anchor + '        <<: *hidden_step_fields\n',
            '      - run: node hidden.mjs\n' + anchor,
        ):
            with self.subTest(replacement=replacement), self.assertRaises(AssertionError):
                model_command_steps(source.replace(anchor, replacement))

    def test_consumed_paths_select_existing_gate(self):
        data = json.loads((ROOT / 'code/specs/data/ci-gates.json').read_text())
        paths = data['gates']['torch-embedding-warrant-model']['paths']
        for path in INPUTS:
            with self.subTest(path=path):
                self.assertIn(path, paths)

    def test_actual_selected_job_runs_both_models_and_admission_suite(self):
        command_steps = model_command_steps((ROOT / '.github/workflows/ci.yml').read_text())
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
        steps = model_command_steps((ROOT / '.github/workflows/ci.yml').read_text())
        commands = [s['run'] for s in steps if 'node ' in s['run']]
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
