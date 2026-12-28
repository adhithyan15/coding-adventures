# Historical bounded oracle collector

This is application-boundary development code, not linked library code or an
approved reusable benchmark/runner package. See PROTOCOL.md for resource and
authority limits. It collected official compiler outputs, not match results.

```python
#!/usr/bin/env python3
"""Host-only finite official compiler observations. No matcher or sandbox claim."""
import hashlib
import json
import os
from pathlib import Path
import resource
import selectors
import signal
import subprocess
import tempfile
import time

HERE = Path(__file__).resolve().parent
ACQUISITION = Path('/workspace/safex-research/pomsky-official-v0.12.0/acquisition.json')
EXE = Path('/workspace/safex-research/pomsky-official-v0.12.0/pomsky-bin-x86_64-unknown-linux-gnu/pomsky')
EXE_SHA = 'afe0362508ec10ff0952c494273dd7f799a9979533dd401d0a78dd349998f2e9'
LIMITS = dict(input_bytes=65536, stdout_bytes=262144, stderr_bytes=65536,
              wall_seconds=3, cpu_seconds=2, address_space_bytes=536870912,
              stack_bytes=8388608, open_files=32, file_bytes=1048576, core_bytes=0)
ENV = {'LANG': 'C.UTF-8', 'LC_ALL': 'C.UTF-8'}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def caps():
    for name, amount in [('RLIMIT_CPU', LIMITS['cpu_seconds']),
                         ('RLIMIT_AS', LIMITS['address_space_bytes']),
                         ('RLIMIT_STACK', LIMITS['stack_bytes']),
                         ('RLIMIT_NOFILE', LIMITS['open_files']),
                         ('RLIMIT_FSIZE', LIMITS['file_bytes']),
                         ('RLIMIT_CORE', LIMITS['core_bytes'])]:
        resource.setrlimit(getattr(resource, name), (amount, amount))


def invoke(args, source):
    """Pinned process with finite stdin, bounded concurrent drains and deadline."""
    if not EXE.is_absolute() or sha(EXE.read_bytes()) != EXE_SHA:
        raise RuntimeError('compiler identity failure; process not started')
    if len(source) > LIMITS['input_bytes']:
        raise RuntimeError('input limit; process not started')
    # A controlled regular file avoids stdin-write/stdout-read pipe deadlock.
    with tempfile.TemporaryFile(dir=HERE) as inp:
        inp.write(source)
        inp.seek(0)
        proc = subprocess.Popen([str(EXE), *args], stdin=inp,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, cwd=HERE, env=ENV,
            shell=False, close_fds=True, start_new_session=True, preexec_fn=caps)
        buffers = {'stdout': bytearray(), 'stderr': bytearray()}
        deadline = time.monotonic() + LIMITS['wall_seconds']
        try:
            with selectors.DefaultSelector() as sel:
                for name in buffers:
                    stream = getattr(proc, name)
                    os.set_blocking(stream.fileno(), False)
                    sel.register(stream, selectors.EVENT_READ, name)
                while sel.get_map():
                    remaining = deadline - time.monotonic()
                    if remaining <= 0:
                        raise RuntimeError('deadline exceeded; incomplete observation')
                    for key, _ in sel.select(min(remaining, 0.05)):
                        name = key.data
                        room = LIMITS[name + '_bytes'] - len(buffers[name])
                        chunk = os.read(key.fd, min(8192, room + 1))
                        if not chunk:
                            sel.unregister(key.fileobj)
                        else:
                            buffers[name].extend(chunk)
                            if len(buffers[name]) > LIMITS[name + '_bytes']:
                                raise RuntimeError(name + ' limit; incomplete observation')
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise RuntimeError('deadline exceeded; incomplete observation')
            status = proc.wait(timeout=remaining)
            return status, bytes(buffers['stdout']), bytes(buffers['stderr'])
        finally:
            # Also kills any descendants still holding pipes on exceptional exit.
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            proc.wait()
            proc.stdout.close()
            proc.stderr.close()


def unique_object(pairs):
    out = {}
    for key, value in pairs:
        if key in out:
            raise ValueError('duplicate JSON key')
        out[key] = value
    return out


def decode(status, stdout):
    value = json.loads(stdout.decode('utf-8'), object_pairs_hook=unique_object)
    if not isinstance(value, dict) or value.get('version') != '1':
        raise ValueError('unexpected schema version')
    if type(value.get('success')) is not bool or not isinstance(value.get('diagnostics'), list):
        raise ValueError('unexpected result fields')
    if set(value) != ({'version', 'success', 'path', 'diagnostics', 'timings'} |
                      ({'output'} if value['success'] else set())):
        raise ValueError('unexpected result schema')
    if value['path'] is not None or set(value['timings']) != {'all', 'tests'}:
        raise ValueError('unexpected path/timings')
    if not all(type(n) is int and n >= 0 for n in value['timings'].values()):
        raise ValueError('unexpected timing types')
    if value['success']:
        if status != 0 or not isinstance(value.get('output'), str):
            raise ValueError('success/status/output disagreement')
    elif status != 1 or not value['diagnostics']:
        raise ValueError('refusal/status/diagnostics disagreement')
    return value


def cases():
    out = []
    def add(identity, source, literals):
        assert literals and all(literals)
        out.append(dict(id=identity, source=source, literals=literals,
                        expected_literal=''.join(literals)))
    def cooked(value):
        return '"' + value.replace('\\', '\\\\').replace('"', '\\"') + '"'
    for number in range(1, 128):
        value = chr(number)
        add(f'ascii-{number:03}', cooked(value), [value])
    for name, value in [('accent', 'é'), ('greek', 'λ'), ('emoji', '🙂'),
                        ('nel', '\u0085'), ('nbsp', '\u00a0'),
                        ('line-separator', '\u2028'), ('max-scalar', '\U0010ffff'),
                        ('han', '漢')]:
        add('unicode-' + name, cooked(value), [value])
    for name, value in [('backslash-n', r'\n'), ('hash', 'a#b'),
                        ('multiline', 'a\r\nb'), ('backslash', 'a\\b')]:
        add('raw-' + name, "'" + value + "'", [value])
    for name, source, literals in [
        ('space', "'ab' \"cd\"", ['ab', 'cd']),
        ('adjacent', "'ab'\"cd\"", ['ab', 'cd']),
        ('line-comment', "'ab' # ignored\n\"cd\"", ['ab', 'cd']),
        ('crlf-comment', "# head\r\n'a'\r\n# end", ['a']),
        ('unicode-trivia', "'a'\u0085'λ'\u3000'🙂'", ['a', 'λ', '🙂']),
        ('escape-and-raw', '"a\\\"b" \'\\n\'', ['a"b', r'\n']),
        ('escaped-slash', '"a\\\\b"\'c\'', ['a\\b', 'c']),
        ('hash-in-literal', "'#not a comment' 'z'", ['#not a comment', 'z']),
        ('multiline', '"a\nb"\t\'é\'', ['a\nb', 'é']),
    ]:
        add('sequence-' + name, source, literals)
    assert len(out) == 148 and len({x['id'] for x in out}) == len(out)
    return out


def main():
    acquisition = json.loads(ACQUISITION.read_text())
    assert acquisition['upstream_commit'] == '7ae27085cf6e2e1ec016c7d5dd9cab10ee99cfe3'
    assert acquisition['executable'] == str(EXE)
    assert acquisition['files'][0]['sha256'] == EXE_SHA
    raw = HERE / 'raw'
    raw.mkdir(exist_ok=True)
    status, stdout, stderr = invoke(['--version'], b'')
    if status != 0 or stdout.strip() != b'pomsky 0.12.0' or stderr:
        raise RuntimeError('unexpected compiler version response: ' + repr((status, stdout, stderr)))
    for name, data in [('version.stdout', stdout), ('version.stderr', stderr)]:
        (raw / name).write_bytes(data)
    argv = ['--flavor', 'rust', '--json']
    records = []
    for case in cases():
        source = case['source'].encode('utf-8')
        status, stdout, stderr = invoke(argv, source)
        value = decode(status, stdout)
        for suffix, data in [('source', source), ('stdout', stdout), ('stderr', stderr)]:
            (raw / (case['id'] + '.' + suffix)).write_bytes(data)
        record = dict(case, source_sha256=sha(source), status=status,
                      stdout_sha256=sha(stdout), stderr_sha256=sha(stderr),
                      response=value, observation='compiled' if value['success'] else 'compiler-refusal')
        if value['success']:
            record['rust_regex'] = value['output']
            record['rust_regex_sha256'] = sha(value['output'].encode('utf-8'))
        else:
            print('COMPILER REFUSAL', case['id'], flush=True)
        records.append(record)
    libraries = []
    for original in ['/lib64/ld-linux-x86-64.so.2', '/lib/x86_64-linux-gnu/libpcre2-8.so.0',
                     '/lib/x86_64-linux-gnu/libgcc_s.so.1', '/lib/x86_64-linux-gnu/libc.so.6']:
        resolved = Path(original).resolve()
        libraries.append(dict(path=original, resolved=str(resolved), bytes=resolved.stat().st_size,
                              sha256=sha(resolved.read_bytes())))
    result = dict(schema_version=1, profile='pomsky-v0.12.0-p0b-nonempty-literal-sequence',
        provenance=dict(upstream_commit=acquisition['upstream_commit'], release=acquisition['release'],
            executable=str(EXE), executable_sha256=EXE_SHA, archive_sha256=acquisition['archive_sha256'],
            acquisition_sha256=sha(ACQUISITION.read_bytes()), runner_sha256=sha(Path(__file__).read_bytes()),
            argv=[str(EXE), *argv], environment=ENV, cwd=str(HERE),
            version_stdout=(raw / 'version.stdout').read_text(),
            version_stdout_sha256=sha((raw / 'version.stdout').read_bytes()),
            limits=LIMITS, dynamic_library_files=libraries,
            build_caveat='Official GNU release artifact; local compiler/flags not reproduced. Dynamic ELF NEEDED entries name PCRE2, libgcc and libc. These are host resolved library files, not an exhaustive loader audit. No filesystem/network sandbox.',
            expected_values='Independently authored literal values concatenated directly; no safex parser invoked.',
            scope='148 finite official Rust-flavor compiler outputs. Nonempty literals only; ASCII U+0000 intentionally excluded. No matcher executed, upstream test engine run, full compatibility, speed or archival artifact claim.'),
        case_count=len(records), compiled=sum(r['observation']=='compiled' for r in records),
        compiler_refusals=sum(r['observation']=='compiler-refusal' for r in records), cases=records)
    output = HERE / 'p0b-oracle.json'
    output.write_text(json.dumps(result, ensure_ascii=True, indent=2) + '\n')
    print(json.dumps(dict(path=str(output), sha256=sha(output.read_bytes()), cases=len(records),
                          compiled=result['compiled'], refusals=result['compiler_refusals'])), flush=True)


if __name__ == '__main__':
    main()

```
