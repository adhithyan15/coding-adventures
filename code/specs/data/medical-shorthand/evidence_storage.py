"""Verify historical logical payloads before restoring captured runtime bytes.

The original inventory describes logical files. Only its runtime subtree moved
into a ZIP. Validation takes a narrow byte source; the CLI owns host access.
Nothing here imports or executes captured code.
"""
from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
import re
import stat
import zipfile
from pathlib import Path, PurePosixPath
from typing import Protocol

EPOCHS = {
    'source-million-v1': ('frozen-runtime', 'ARTIFACTS.json'),
    'full-million-curriculum-v1': ('frozen-runtime', 'INVENTORY.json'),
    'layout-repair-v2': ('frozen-runtime', 'INVENTORY.json'),
    'showcase-v2': ('runtime', 'INVENTORY.json'),
}
INDEX = 'RUNTIME_STORAGE.json'
ARCHIVE = 'runtime-snapshot.zip'
MAX_FILE = 16 * 1024 * 1024
MAX_ARCHIVE = 8 * 1024 * 1024
MAX_JSON = 2 * 1024 * 1024
MAX_MEMBERS = 256
MAX_RUNTIME = 8 * 1024 * 1024
MAX_PAYLOAD = 256 * 1024 * 1024
MAX_FILES = 4096


class Source(Protocol):
    """The caller binds one evidence root, not an unrestricted filesystem."""
    def read(self, name: str, limit: int) -> bytes: ...
    def names(self) -> set[str]: ...


def safe_name(name: str) -> str:
    """Reject ambiguous cross-platform paths before lookup or restoration."""
    if (not isinstance(name, str) or not name or len(name) > 512
            or any(c in name for c in '\\:\x00<>"|?*') or name.startswith('/')
            or any(p in ('', '.', '..') for p in name.split('/'))
            or any(ord(c) < 32 for c in name)):
        raise ValueError('unsafe logical path')
    for part in name.split('/'):
        stem = part.split('.')[0].upper()
        if (part.endswith((' ', '.')) or stem in {'CON', 'PRN', 'AUX', 'NUL'}
                or re.fullmatch(r'(COM|LPT)[1-9]', stem)):
            raise ValueError('unsafe platform path')
    return name


def _pairs(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError('duplicate JSON key')
        result[key] = value
    return result


def _json(data: bytes):
    if len(data) > MAX_JSON:
        raise ValueError('JSON exceeds bound')
    try:
        value = json.loads(data, object_pairs_hook=_pairs)
    except RecursionError as error:
        # The byte bound does not bound nesting: a small run of '[' exhausts the
        # parser's stack. That is bad file content like any other, so report it
        # as ValueError, which callers already handle.
        raise ValueError('JSON nested too deeply') from error
    if not isinstance(value, dict):
        # The wrong type here is in the file's content, not in an argument a
        # programmer passed, so it is reported like every other bad record:
        # ValueError, which callers already handle. Hence no TypeError.
        raise ValueError('expected JSON object')  # noqa: TRY004
    return value


def _record(value, limit: int) -> None:
    if (not isinstance(value, dict) or set(value) != {'bytes', 'sha256'}
            or type(value['bytes']) is not int or not 0 <= value['bytes'] <= limit
            or not isinstance(value['sha256'], str)
            or not re.fullmatch('[0-9a-f]{64}', value['sha256'])):
        raise ValueError('invalid integrity record')


def _matches(data: bytes, record: dict, limit: int) -> None:
    _record(record, limit)
    if len(data) != record['bytes'] or hashlib.sha256(data).hexdigest() != record['sha256']:
        raise ValueError('payload integrity mismatch')


def verify(source: Source, epoch: str) -> dict[str, bytes]:
    """Return bounded verified bytes; no host access or extraction.

    The new index binds storage; the original inventory independently binds
    logical content. Omitted, extra and corrupt payloads all fail closed.
    """
    if epoch not in EPOCHS:
        raise ValueError('unsupported evidence epoch')
    prefix, inventory_name = EPOCHS[epoch]
    index = _json(source.read(INDEX, MAX_JSON))
    if (set(index) != {'version', 'epoch', 'runtime', 'inventory', 'archive', 'members'}
            or type(index['version']) is not int or index['version'] != 1
            or index['epoch'] != epoch or index['runtime'] != prefix):
        raise ValueError('invalid storage index')
    inventory_data = source.read(inventory_name, MAX_JSON)
    _matches(inventory_data, index['inventory'], MAX_JSON)
    inventory = _json(inventory_data).get('files')
    if not isinstance(inventory, dict) or not 0 < len(inventory) <= MAX_FILES:
        raise ValueError('invalid original inventory')
    total = 0
    for name, record in inventory.items():
        safe_name(name)
        _record(record, MAX_FILE)
        total += record['bytes']
    if total > MAX_PAYLOAD:
        raise ValueError('inventory exceeds total bound')
    members = index['members']
    expected = {n: r for n, r in inventory.items() if n.startswith(prefix + '/')}
    if not isinstance(members, dict) or not expected or members != expected:
        raise ValueError('runtime index differs from original inventory')
    if len(members) > MAX_MEMBERS or sum(r['bytes'] for r in members.values()) > MAX_RUNTIME:
        raise ValueError('runtime exceeds bound')
    seen = set()
    for name in members:
        folded = name.casefold()
        if folded in seen:
            raise ValueError('colliding runtime paths')
        seen.add(folded)
    if any(str(p).casefold() in seen for n in members for p in PurePosixPath(n).parents):
        raise ValueError('runtime file/directory conflict')
    archive_data = source.read(ARCHIVE, MAX_ARCHIVE)
    _matches(archive_data, index['archive'], MAX_ARCHIVE)
    runtime = {}
    with zipfile.ZipFile(io.BytesIO(archive_data)) as archive:
        entries = archive.infolist()
        if len(entries) != len(members):
            raise ValueError('archive member count differs')
        for entry in entries:
            name = safe_name(entry.filename)
            mode = entry.external_attr >> 16
            if (entry.orig_filename != name or name not in members or name in runtime or entry.is_dir()
                    or stat.S_IFMT(mode) not in (0, stat.S_IFREG)
                    or entry.flag_bits & 1
                    or entry.compress_type not in (zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED)
                    or entry.file_size != members[name]['bytes']):
                raise ValueError('unexpected or unsafe archive member')
            with archive.open(entry) as stream:
                data = stream.read(members[name]['bytes'] + 1)
            _matches(data, members[name], MAX_FILE)
            runtime[name] = data
    extras = {INDEX, ARCHIVE, inventory_name}
    if epoch == 'showcase-v2':
        extras.add('ARCHIVE.json')  # Explicitly excluded by original inventory.
    loose = set(inventory) - set(members)
    if source.names() != loose | extras:
        raise ValueError('unexpected or missing physical payload')
    for name in sorted(loose):
        _matches(source.read(name, MAX_FILE), inventory[name], MAX_FILE)
    return runtime


class DirectorySource:
    """CLI adapter: selected root, bounded regular files, no symlinks.

    Integrity tooling assumes a trusted local checkout, not a concurrently
    malicious filesystem writer. Generated interfaces and complete transitive
    effects analysis remain gaps in the parent application capability profile.
    """
    def __init__(self, root: Path):
        if root.is_symlink() or not root.is_dir():
            raise ValueError('evidence root must be a real directory')
        self.root = root

    def _path(self, name: str) -> Path:
        path = self.root
        for part in safe_name(name).split('/'):
            path = path / part
            if path.is_symlink():
                raise ValueError('symlink in evidence path')
        return path

    def read(self, name: str, limit: int) -> bytes:
        path = self._path(name)
        if not stat.S_ISREG(path.stat().st_mode):
            raise ValueError('payload must be a regular file')
        with path.open('rb') as stream:
            data = stream.read(limit + 1)
        if len(data) > limit:
            raise ValueError('input exceeds bound')
        return data

    def names(self) -> set[str]:
        result = set()
        for parent, directories, files in os.walk(self.root, followlinks=False):
            # Disposable Python caches were excluded from the original captures.
            directories[:] = [d for d in directories if d != '__pycache__']
            for name in directories + files:
                path = Path(parent) / name
                if path.is_symlink():
                    raise ValueError('symlink in evidence tree')
            result.update((Path(parent) / n).relative_to(self.root).as_posix() for n in files)
            if len(result) > MAX_FILES + 4:
                raise ValueError('too many physical files')
        return result


def restore(runtime: dict[str, bytes], destination: Path) -> None:
    """Restore verified bytes into a fresh private root without overwriting.

    The output retains original logical paths (runtime/ or frozen-runtime/).
    A failed write may leave private partial output for inspection. Existing
    destinations are never reused, removed or overwritten.
    """
    for name in runtime:
        safe_name(name)
    destination.mkdir(mode=0o700)
    for name, data in sorted(runtime.items()):
        path = destination
        for part in name.split('/')[:-1]:
            path = path / part
            if not path.exists():
                path.mkdir(mode=0o700)
            elif path.is_symlink() or not path.is_dir():
                raise ValueError('unsafe destination parent')
        fd = os.open(path / name.split('/')[-1], os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(fd, 'wb') as stream:
            stream.write(data)


def main(argv=None) -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--evidence', type=Path, required=True, help='selected evidence parent')
    parser.add_argument('--epoch', choices=tuple(EPOCHS))
    parser.add_argument('--restore', type=Path, help='fresh private output (requires one epoch)')
    args = parser.parse_args(argv)
    if args.restore is not None and args.epoch is None:
        parser.error('--restore requires --epoch')
    for epoch in ([args.epoch] if args.epoch else EPOCHS):
        runtime = verify(DirectorySource(args.evidence / epoch), epoch)
        if args.restore is not None:
            restore(runtime, args.restore)
        print(f'{epoch}: verified all logical payloads; {len(runtime)} historical runtime files')


if __name__ == '__main__':
    main()
