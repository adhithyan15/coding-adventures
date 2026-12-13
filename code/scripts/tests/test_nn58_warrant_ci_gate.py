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


COMPILER_ENTRY = '${{ github.workspace }}/code/packages/typescript/warrant-compiler/dist/index.js'
NN58_COMMANDS = {
    'Test NN58 model admission':
        "node --experimental-test-coverage --test-coverage-include='**/nn58_warrant_contract.mjs' --test code/packages/python/neural-graph-vm/tests/test_nn58_warrant.mjs",
    'Validate NN58 scalar VM Warrant model':
        'node code/packages/python/neural-graph-vm/tests/run_nn58_warrant.mjs',
}
NORM_HELPER_NAME = 'Test normalization model helper admission'
NORM_HELPER_COMMAND = (
    "node --test --experimental-test-coverage --test-coverage-include='**/normalization_model_contract.mjs' "
    'code/packages/python/ml-framework-torch/tools/test_normalization_contract.mjs'
)


def model_command_steps(source: str) -> list[dict]:
    """Admit the reviewed named scalar profile, not arbitrary YAML semantics.

    The production YAML parser is GitHub's responsibility. This independent
    standard-library observer rejects every unreviewed mapping representation.
    Environment authority is scoped to one named model's exact compiler input.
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
        name_match = re.match(r'      - name: ([^\n]+)\n', part)
        if name_match is None:
            raise AssertionError('run step needs a canonical plain name')
        name = name_match[1]
        if len(runs) != 1 or not runs[0].strip() or runs[0].strip() in ('|', '>'):
            raise AssertionError('model job run must use the reviewed scalar profile')
        mapping = {}
        environment = {}
        context = None
        for line in part.splitlines()[1:]:
            if not line.strip() or line.lstrip().startswith('#'):
                continue
            field = re.fullmatch(r'        ([a-z-]+):(?: (.*))?', line)
            if field is not None:
                key, value = field[1], field[2] or ''
                if key not in allowed_step or key in mapping:
                    raise AssertionError('duplicate or unreviewed scalar step field')
                mapping[key] = value
                context = key
                continue
            child = re.fullmatch(r'          ([A-Z][A-Z0-9_]*): (.+)', line)
            if context != 'env' or child is None or child[1] in environment:
                raise AssertionError('unreviewed nested run-step mapping')
            environment[child[1]] = child[2]

        command = runs[0].strip()
        if name in NN58_COMMANDS:
            if (set(mapping) != {'env', 'run'} or command != NN58_COMMANDS[name]
                    or environment != {'WARRANT_COMPILER_ENTRY': COMPILER_ENTRY}):
                raise AssertionError('NN58 requires its exact own command and compiler binding')
        elif name == NORM_HELPER_NAME:
            if (set(mapping) != {'env', 'run'} or command != NORM_HELPER_COMMAND
                    or environment != {'NN60_WARRANT_COMPILER': COMPILER_ENTRY}):
                raise AssertionError('foreign Norm helper requires its exact canonical binding')
        elif environment or 'env' in mapping:
            raise AssertionError('unreviewed foreign model environment')
        entry = {'name': name, 'run': command, 'env': environment}
        if 'working-directory' in mapping:
            entry['working-directory'] = mapping['working-directory']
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
            canonical = (marker + '        env:\n          WARRANT_COMPILER_ENTRY: '
                         + COMPILER_ENTRY + '\n' + command + '\n')
            self.assertIn(canonical, source)
            variants = {
                'missing': source.replace(canonical, ''),
                'duplicate': source.replace(canonical, canonical + canonical),
                'renamed': source.replace(marker, marker.replace(name, 'Removed own payload')),
                'masked': source.replace(command, command + ' || true'),
                'wrong argv': source.replace(command, command + ' --unexpected'),
                'wrong compiler': source.replace(canonical, canonical.replace(COMPILER_ENTRY, 'elsewhere.js')),
                'redirected cwd': source.replace(marker, marker + '        working-directory: elsewhere\n'),
                'conditional': source.replace(marker, marker + '        if: false\n'),
                'merged conditional': source.replace(marker, marker + '        <<: {if: false}\n'),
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

    def test_composed_consumed_paths_are_unique(self):
        data = json.loads((ROOT / 'code/specs/data/ci-gates.json').read_text())
        paths = data['gates']['torch-embedding-warrant-model']['paths']
        self.assertEqual(len(paths), len(set(paths)), 'duplicate consumed path glob')

    def test_consumed_paths_select_existing_gate(self):
        data = json.loads((ROOT / 'code/specs/data/ci-gates.json').read_text())
        paths = data['gates']['torch-embedding-warrant-model']['paths']
        for path in INPUTS:
            with self.subTest(path=path):
                self.assertIn(path, paths)

    def test_actual_selected_job_runs_both_models_and_admission_suite(self):
        command_steps = model_command_steps((ROOT / '.github/workflows/ci.yml').read_text())
        for name in ['Validate Torch embedding Warrant model', *NN58_COMMANDS]:
            found = [step for step in command_steps if step['name'] == name]
            self.assertEqual(len(found), 1, name)
        self.assertEqual(sum('npm run build' in s['run'] for s in command_steps), 1)
        self.assertEqual(sum('npm ci --ignore-scripts' in s['run'] for s in command_steps), 1)
        for step in command_steps:
            if 'tests/test_nn58_warrant.mjs' in step['run'] or 'tests/run_nn58_warrant.mjs' in step['run']:
                self.assertEqual(step['env']['WARRANT_COMPILER_ENTRY'],
                                 '${{ github.workspace }}/code/packages/typescript/warrant-compiler/dist/index.js')

    def test_real_validation_commands_propagate_each_failure(self):
        steps = model_command_steps((ROOT / '.github/workflows/ci.yml').read_text())
        required_names = ['Validate Torch embedding Warrant model', *NN58_COMMANDS]
        owned = [step for step in steps if step['name'] in required_names]
        self.assertEqual([step['name'] for step in owned], required_names,
                         'required named payloads must be unique and ordered')
        # Norm and other models still run in production; this oracle injects
        # one failure at a time only into the three required owned payloads.
        commands = [step['run'] for step in owned]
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
