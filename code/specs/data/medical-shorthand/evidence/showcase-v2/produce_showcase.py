"""Owned local demonstration: saved reader, actual ADJ, typed update and replay.

Run from the bundled runtime with PYTHONPATH=. and an explicitly selected local
NumPy environment. No installer, remote request, oracle output or training is
used here. All outputs are fresh private case epochs; existing artifacts stay
unchanged. The extra adult profile and follow-up answer are supplied inputs.
"""
import argparse
import json
import subprocess
import sys
from pathlib import Path

import core
from runtime import Native, read, write_files
from mycin_session import app


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('reader', 'clinical-root', 'output', 'cli', 'verify'):
        parser.add_argument('--' + name, required=True, type=Path)
    args = parser.parse_args()
    output = args.output.resolve()
    reader = args.reader.resolve()
    source = Path(__file__).read_bytes()
    code = app.check_code()
    manifest, weights = read(reader / 'manifest.json'), read(reader / 'weights.npz')
    if (core.digest(manifest) != 'fcaf91ea1105686915b7675da577bd3f44594f85e93084abb3dbcb2a15c235b5'
            or core.digest(weights) != 'a2fa0166fd882f04ab1910c3229018a7a6fda6cf7e3ed8eb48274d1055b73173'):
        raise core.Invalid('showcase requires the completed v2 reader')
    native = Native(args.cli.resolve(), args.verify.resolve())
    output.mkdir(mode=0o700, parents=True, exist_ok=False)
    notes = {
        'metadata-scope': 'Chart of mom: fever; timing: prior | patient | time=now | CSF GS neg',
        'bacteremia': 'adult; urinary source; no neutropenia',
        'dependency-baseline': 'adult; CSF PMN pleocytosis high; CSF gluc low; CSF prot high; CSF lact high; CSF GPC pairs',
    }
    write_files(output, {**{name + '.txt': text.encode() for name, text in notes.items()},
                        'profile.json': core.canonical({'age_band': 'adult', 'exclusions_complete': True,
                         'exclusions': [], 'risks_complete': True, 'risks': [],
                         'resistance_complete': True, 'resistance': []}), 'answer.txt': b'absent',
                        'producer.py': source})
    reports = {}
    catalog = Path(app.HERE).parent / 'source_synth/catalog.json'
    for name in notes:
        reports[name] = app.create(output / (name + '.txt'), output / name, reader, native,
            clinical_root=args.clinical_root.resolve(),
            domain_name='bacteremia' if name == 'bacteremia' else 'meningitis',
            profile_path=output / 'profile.json' if name != 'metadata-scope' else None,
            corrected=name != 'dependency-baseline', catalog_path=catalog, reader_mode='single_pass')
        print(json.dumps({'stage': name, 'new_model_calls': reports[name]['new_model_calls'],
                          'accepted': list(reports[name]['projection']['accepted'])}), flush=True)
    question = next(q for q in reports['bacteremia']['questions'] if q['field'] == 'healthcare_associated')
    write_files(output, {'selected-question.json': core.canonical(question)})
    reports['typed-followup'] = app.extend(output / 'bacteremia', output / 'typed-followup', native,
                                          note=output / 'answer.txt', question_id=question['id'])
    reports['rule-update'] = app.extend(output / 'dependency-baseline', output / 'rule-update', native,
                                       revision='dependency-corrected')
    if any(reports[name]['new_model_calls'] for name in ('typed-followup', 'rule-update')):
        raise core.Invalid('supplied answer or rule revision unexpectedly called a model')
    print(json.dumps({'stage': 'typed answer and rule revision', 'new_model_calls': 0}), flush=True)
    replays = {}
    runtime = Path(app.HERE).parent
    for name in reports:
        command = ['/usr/bin/python3', str(runtime / 'offline.py'), '/usr/bin/python3', '-m',
                   'mycin_session.app', '--cli', str(native.paths['cli']), '--verify', str(native.paths['verify']),
                   'replay', str(output / name)]
        result = subprocess.run(command, cwd=runtime, capture_output=True, timeout=300)
        write_files(output, {name + '-replay.stdout': result.stdout, name + '-replay.stderr': result.stderr})
        if result.returncode:
            raise core.Invalid('cold replay failed for ' + name)
        replay = json.loads(result.stdout)
        if replay['model_calls'] or replay['neural_runtime_loaded'] or not replay['replayed']:
            raise core.Invalid('cold replay used a model or failed')
        replays[name] = {'argv': command, 'exit_code': result.returncode, 'result': replay}
        print(json.dumps({'stage': 'cold replay', 'case': name, 'model_calls': 0}), flush=True)
    if (app.check_code() != code or Path(__file__).read_bytes() != source
            or read(reader / 'manifest.json') != manifest or read(reader / 'weights.npz') != weights):
        raise core.Invalid('showcase software or reader changed')
    summary = {'role': 'actual local rerun of exposed synthetic showcase controls',
        'clinical_validation': False, 'reference_output_substitutions': 0,
        'producer_sha256': core.digest(source), 'reader_manifest_sha256': core.digest(manifest),
        'reader_weights_sha256': core.digest(weights), 'code': code, 'native_binaries': native.identity,
        'fresh_model_calls': sum(r['new_model_calls'] for r in reports.values()),
        'cases': {name: {'new_model_calls': r['new_model_calls'], 'registry': r['registry'],
                         'accepted': {k: v['value'] for k, v in r['projection']['accepted'].items()},
                         'decision': {k: v['decision'] for k, v in r['models'].items()},
                         'therapy_status': r['therapy']['status']} for name, r in reports.items()},
        'supplied_inputs': {'profile': 'explicit adult research profile, not inferred',
                            'typed_answer': 'absent, in response to healthcare_associated question'},
        'cold_replays': replays, 'jax_loaded': any(n == 'jax' or n.startswith('jax.') for n in sys.modules)}
    write_files(output, {'summary.json': core.canonical(summary)})
    print(json.dumps({'stage': 'complete', 'fresh_model_calls': summary['fresh_model_calls'],
                      'cold_replays': len(replays), 'jax_loaded': summary['jax_loaded']}), flush=True)


if __name__ == '__main__':
    main()
