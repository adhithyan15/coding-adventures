"""NN62 extends the existing selected job; no unobserved second workflow."""
from __future__ import annotations

import json
import os
import random
import re
import subprocess
import tempfile
import unittest
from pathlib import Path

from test_ci_metadata_consumer_split import job as workflow_job
from test_ci_metadata_consumer_split import step as workflow_step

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
    'code/scripts/tests/test_ci_metadata_consumer_split.py',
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


class UnsupportedNormalizationProfile(AssertionError):
    """A representation outside this closed CI profile, not a YAML decoder."""


def _supported(condition, reason):
    if not condition:
        raise UnsupportedNormalizationProfile(reason)


def _scalar(raw):
    """Decode only one-line plain/single/double-quoted CI scalar fields.

    Quotes preserve YAML's string value, including doubled single quotes and
    bounded double-quote escapes. No alias, tag, flow map, block or merge loader
    is linked. Unsupported syntax never counts as a semantic compiler mutant.
    """
    raw = raw.strip()
    _supported(len(raw) <= 4096, 'scalar size')
    if not raw:
        return ''
    if raw[0] == "'":
        _supported(len(raw) >= 2 and raw[-1:] == "'", 'single quote')
        body = raw[1:-1]
        _supported("'" not in body.replace("''", ''), 'unescaped single quote')
        return body.replace("''", "'")
    if raw[0] == '"':
        _supported(len(raw) >= 2 and raw[-1:] == '"', 'double quote')
        body, result, index = raw[1:-1], [], 0
        escapes = {'0': chr(0), 'a': chr(7), 'b': chr(8), 't': chr(9), 'n': chr(10),
                   'v': chr(11), 'f': chr(12), 'r': chr(13), 'e': chr(27), ' ': ' ',
                   '"': '"', '/': '/', chr(92): chr(92), 'N': chr(133), '_': chr(160),
                   'L': chr(0x2028), 'P': chr(0x2029)}
        while index < len(body):
            char = body[index]
            _supported(char != '"', 'unescaped double quote')
            if char != chr(92):
                result.append(char)
            else:
                index += 1
                _supported(index < len(body), 'truncated escape')
                escape = body[index]
                if escape in 'xuU':
                    size = {'x': 2, 'u': 4, 'U': 8}[escape]
                    digits = body[index + 1:index + 1 + size]
                    _supported(len(digits) == size and re.fullmatch('[0-9A-Fa-f]+', digits), 'hex escape')
                    point = int(digits, 16)
                    _supported(point <= 0x10FFFF and not 0xD800 <= point <= 0xDFFF, 'unicode scalar')
                    result.append(chr(point))
                    index += size
                else:
                    _supported(escape in escapes, 'unsupported escape')
                    result.append(escapes[escape])
            index += 1
        return ''.join(result)
    _supported(raw[0] not in '*&!{[|>' and raw not in ('~',), 'unsupported scalar representation')
    return raw


def _field(raw):
    """Find the mapping colon outside a quoted key; values are not executed."""
    quote, escaped, index = None, False, 0
    while index < len(raw):
        char = raw[index]
        if quote == '"':
            if escaped:
                escaped = False
            elif char == chr(92):
                escaped = True
            elif char == quote:
                quote = None
        elif quote == "'":
            if char == quote:
                if index + 1 < len(raw) and raw[index + 1] == quote:
                    index += 1
                else:
                    quote = None
        elif char in "'\"":
            quote = char
        elif char == ':':
            key = _scalar(raw[:index])
            _supported(bool(key), 'empty key')
            return key, raw[index + 1:].strip()
        index += 1
    raise UnsupportedNormalizationProfile('mapping field required')


def _model_profile(source):
    """Reuse public block helpers after normalizing supported scalar keys.

    Root/jobs uniqueness is checked before selecting the model job. We admit
    this workflow's block mappings, not arbitrary YAML. Owned-step semantics
    below still compare decoded values and reject bad commands/cwd/compiler.
    """
    lines, roots, jobs, in_jobs = source.splitlines(), set(), set(), False
    normalized = []
    for line in lines:
        if line and not line[0].isspace() and not line.startswith('#'):
            key, raw = _field(line)
            _supported(key in {'name', 'on', 'concurrency', 'permissions', 'env', 'jobs'} and key not in roots, 'root mapping/duplicate root key')
            roots.add(key)
            in_jobs = key == 'jobs'
            if in_jobs:
                _supported(not raw, 'jobs must be a block mapping')
                line = 'jobs:'
        elif in_jobs and re.match(r'^  \S', line) and not line.lstrip().startswith('#'):
            key, raw = _field(line[2:])
            _supported(re.fullmatch('[A-Za-z_][A-Za-z0-9_-]*', key) and key not in jobs and not raw, 'job mapping/duplicate job')
            jobs.add(key)
            line = '  ' + key + ':'
        normalized.append(line)
    _supported('jobs' in roots and 'torch-embedding-warrant-model' in jobs, 'model job missing')
    block = workflow_job('\n'.join(normalized) + '\n', 'torch-embedding-warrant-model')
    headers, names, normalized = {}, [], []
    for line in block.splitlines():
        if re.match(r'^    \S', line) and not line.lstrip().startswith('#'):
            key, raw = _field(line[4:])
            _supported(key in {'name', 'needs', 'if', 'runs-on', 'timeout-minutes', 'permissions', 'steps'} and key not in headers, 'job header/duplicate key')
            headers[key] = raw
            if key == 'steps':
                _supported(not raw, 'steps must be a block sequence')
        elif re.match(r'^      -', line):
            _supported(line.startswith('      - '), 'step sequence representation')
            key, raw = _field(line[8:])
            name = _scalar(raw)
            _supported(key == 'name' and '\n' not in name and name not in names, 'step name/duplicate step')
            names.append(name)
            line = '      - name: ' + name
        normalized.append(line)
    _supported('steps' in headers, 'steps missing')
    block = '\n'.join(normalized) + '\n'
    steps = []
    for name in names:
        body = workflow_step(block, name)
        record, nested = {'name': name}, None
        for line in body.splitlines()[1:]:
            if not line.strip() or line.lstrip().startswith('#'):
                continue
            if re.match(r'^        \S', line):
                key, raw = _field(line[8:])
                _supported(key not in record and key != '<<', 'step mapping/duplicate key')
                if key in ('env', 'with'):
                    _supported(not raw, 'nested mapping representation')
                    record[key], nested = {}, key
                else:
                    record[key], nested = _scalar(raw), None
            elif re.match(r'^          \S', line):
                _supported(nested is not None, 'unexpected nested field')
                key, raw = _field(line[10:])
                _supported(key not in record[nested] and key != '<<', 'nested mapping/duplicate key')
                record[nested][key] = _scalar(raw)
            else:
                raise UnsupportedNormalizationProfile('unrecognized step representation')
        steps.append(record)
    return headers, steps


class NormalizationWarrantCI(unittest.TestCase):
    def check_workflow(self, source, oracle):
        """Give the real checker a private, successfully parsed workflow input."""
        global ROOT
        _model_profile(source)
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


    def quoted_fixture(self, source, single=False):
        quote = (lambda value: "'" + value.replace("'", "''") + "'") if single else json.dumps
        source = source.replace('\njobs:\n', '\n' + quote('jobs') + ':\n')
        source = source.replace('\n  torch-embedding-warrant-model:\n', '\n  ' + quote('torch-embedding-warrant-model') + ':\n')
        for name, command in COMMANDS.items():
            source = source.replace('      - name: ' + name + '\n', '      - ' + quote('name') + ': ' + quote(name) + '\n')
            source = source.replace('        run: ' + command + '\n', '        ' + quote('run') + ': ' + quote(command) + '\n')
        source = source.replace('          NN60_WARRANT_COMPILER: ' + HELPER_ENV['NN60_WARRANT_COMPILER'] + '\n',
                                '          ' + quote('NN60_WARRANT_COMPILER') + ': ' + quote(HELPER_ENV['NN60_WARRANT_COMPILER']) + '\n')
        return source

    def test_supported_quoted_canonical_forms_remain_positive(self):
        source = (ROOT / '.github/workflows/ci.yml').read_text()
        for single in (False, True):
            quoted = self.quoted_fixture(source, single)
            self.check_workflow(quoted, self.test_actual_selected_job_runs_both_models_and_admission_suite)
            self.check_workflow(quoted, self.test_real_validation_commands_propagate_each_failure)
        self.assertEqual(_scalar(r'"\x72\u0075\U0000006e"'), 'run')

    def test_supported_quoted_bad_compiler_cwd_body_reach_semantic_oracle(self):
        source = self.quoted_fixture((ROOT / '.github/workflows/ci.yml').read_text())
        marker = '      - "name": "Test normalization model helper admission"\n'
        variants = {
            'compiler': source.replace(json.dumps(HELPER_ENV['NN60_WARRANT_COMPILER']), json.dumps('elsewhere/compiler.js')),
            'cwd': source.replace(marker, marker + '        "working-directory": "elsewhere"\n'),
            'body': source.replace(json.dumps(COMMANDS['Test normalization model helper admission']), json.dumps(COMMANDS['Test normalization model helper admission'] + ' --wrong')),
            'quoted condition': source.replace(marker, marker + '        "if": false\n'),
        }
        for label, altered in variants.items():
            _model_profile(altered)  # Supported representation; no decoder refusal earns credit.
            with self.subTest(control=label):
                try:
                    self.check_workflow(altered, self.test_actual_selected_job_runs_both_models_and_admission_suite)
                except UnsupportedNormalizationProfile:
                    self.fail('supported quoted control was rejected as unsupported')
                except AssertionError:
                    pass
                else:
                    self.fail('semantic owned-payload oracle admitted ' + label)

    def test_duplicate_and_unsupported_structures_fail_closed(self):
        source = (ROOT / '.github/workflows/ci.yml').read_text()
        marker = '      - name: Test normalization model helper admission\n'
        block = workflow_job(source, 'torch-embedding-warrant-model')
        variants = {
            'duplicate root jobs': source + '\n"jobs": {}\n',
            'duplicate job': source + '\n  torch-embedding-warrant-model:\n    steps: []\n',
            'duplicate job key': source.replace('    name: Torch embedding and normalization Warrant models', '    name: Torch embedding and normalization Warrant models'),
            'duplicate step key': source.replace(marker, marker + '        "name": second-name\n'),
            'duplicate run key': source.replace(marker, marker + '        "run": node other.js\n'),
            'merge': source.replace(marker, marker + '        <<: {if: false}\n'),
            'alias': source.replace('        run: ' + COMMANDS['Test normalization model helper admission'], '        run: *foreign'),
            'flow jobs': source.replace('\njobs:\n', '\njobs: {other: anything}\n'),
        }
        # Deliberately duplicate a real selected-job header regardless of its label.
        name_header = next(line for line in block.splitlines() if line.startswith('    name:'))
        variants['duplicate job key'] = source.replace(name_header, name_header + '\n    "name": another')
        for label, altered in variants.items():
            with self.subTest(control=label), self.assertRaises(UnsupportedNormalizationProfile):
                _model_profile(altered)
        # Unsupported representations are tracked separately from wrong-compiler
        # and numeric semantic failures; no general YAML equivalence is claimed.

    def test_scalar_roundtrip_property_and_unsupported_profile_fuzz(self):
        rng = random.Random(62021362)
        alphabet = "abc XYZ012:#/_-" + chr(92) + chr(34) + chr(39)
        for _ in range(64):
            value = ''.join(rng.choice(alphabet) for _ in range(rng.randrange(25)))
            self.assertEqual(_scalar(json.dumps(value)), value)
            self.assertEqual(_scalar("'" + value.replace("'", "''") + "'"), value)
            with self.assertRaises(UnsupportedNormalizationProfile):
                _scalar('*alias' + str(rng.randrange(10000)))
        for raw in (chr(34), chr(39)):
            with self.subTest(raw=raw), self.assertRaises(UnsupportedNormalizationProfile):
                _scalar(raw)

    def test_command_dispatch_allows_an_additional_independent_model(self):
        source = (ROOT / '.github/workflows/ci.yml').read_text()
        marker = '      - name: Validate normalization Warrant model\n'
        source = source.replace(marker,
            '      - name: Independent compatibility model\n'
            '        run: node independent-compatibility-model.mjs\n' + marker)
        self.check_workflow(source, self.test_real_validation_commands_propagate_each_failure)

    def test_owned_payload_oracle_rejects_altered_steps(self):
        source = (ROOT / '.github/workflows/ci.yml').read_text()
        _, steps = _model_profile(source)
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
                with self.subTest(step=step['name'], case=label), self.assertRaises(AssertionError):
                    self.check_workflow(altered, self.test_actual_selected_job_runs_both_models_and_admission_suite)

    def test_consumed_paths_select_existing_gate(self):
        data = json.loads((ROOT / 'code/specs/data/ci-gates.json').read_text())
        paths = data['gates']['torch-embedding-warrant-model']['paths']
        for path in INPUTS:
            with self.subTest(path=path):
                self.assertIn(path, paths)

    def test_actual_selected_job_runs_both_models_and_admission_suite(self):
        job, steps = _model_profile((ROOT / '.github/workflows/ci.yml').read_text())
        self.assertNotIn('continue-on-error', job)
        self.assertEqual(_scalar(job.get('if', '')), "needs.detect.outputs.run_torch_embedding_warrant_model == 'true'")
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
        _, job_steps = _model_profile((ROOT / '.github/workflows/ci.yml').read_text())
        required = ['Validate Torch embedding Warrant model', *COMMANDS]
        selected = [s for s in job_steps if s.get('name') in required]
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
