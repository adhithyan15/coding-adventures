"""Integrity failure controls and byte-exact restoration; no numerical imports."""
import copy
import hashlib
import io
import json
import stat
import tempfile
import unittest
import warnings
import zipfile
from pathlib import Path

import evidence_storage as store


def record(data):
    return {'bytes': len(data), 'sha256': hashlib.sha256(data).hexdigest()}


def encoded(value):
    return json.dumps(value, sort_keys=True).encode()


class MemorySource:
    """Owned in-memory source; production modules are never patched."""
    def __init__(self):
        self.runtime = {'runtime/a.py': b'print("historical")\n',
                        'runtime/nested/required_capabilities.json': b'{"old":true}\n'}
        self.files = {'report.json': b'{"clinical_validation":false}\n', 'ARCHIVE.json': b'{}'}
        self.inventory = {n: record(b) for n, b in (self.runtime | self.files).items()
                          if n != 'ARCHIVE.json'}
        self.index = {'version': 1, 'epoch': 'showcase-v2', 'runtime': 'runtime',
                      'members': {n: record(b) for n, b in self.runtime.items()}}
        self.commit()

    def commit(self, entries=None):
        self.files['INVENTORY.json'] = encoded({'files': self.inventory})
        self.index['inventory'] = record(self.files['INVENTORY.json'])
        stream = io.BytesIO()
        with warnings.catch_warnings():
            warnings.simplefilter('ignore', UserWarning)  # Deliberate duplicate control.
            with zipfile.ZipFile(stream, 'w', compression=zipfile.ZIP_DEFLATED) as archive:
                for name, data, mode in (entries if entries is not None else
                                        [(n, b, 0o100600) for n, b in self.runtime.items()]):
                    info = zipfile.ZipInfo(name)
                    info.external_attr = mode << 16
                    archive.writestr(info, data)
        self.files[store.ARCHIVE] = stream.getvalue()
        self.index['archive'] = record(stream.getvalue())
        self.files[store.INDEX] = encoded(self.index)

    def read(self, name, limit):
        data = self.files[name]
        if len(data) > limit:
            raise ValueError('test source exceeds bound')
        return data

    def names(self):
        return set(self.files)


class IntegrityTests(unittest.TestCase):
    def test_exact_bytes_and_private_restore(self):
        source = MemorySource()
        runtime = store.verify(source, 'showcase-v2')
        self.assertEqual(runtime, source.runtime)
        with tempfile.TemporaryDirectory() as parent:
            output = Path(parent) / 'fresh'
            store.restore(runtime, output)
            self.assertEqual(stat.S_IMODE(output.stat().st_mode), 0o700)
            for name, data in runtime.items():
                self.assertEqual((output / name).read_bytes(), data)
                self.assertEqual(stat.S_IMODE((output / name).stat().st_mode), 0o600)
            with self.assertRaises(FileExistsError):
                store.restore(runtime, output)
            link = Path(parent) / 'link'
            link.symlink_to(output, target_is_directory=True)
            with self.assertRaises(FileExistsError):
                store.restore(runtime, link)

    def test_all_loose_payloads_are_verified(self):
        for mutation in ('corrupt', 'missing', 'extra'):
            with self.subTest(mutation=mutation):
                source = MemorySource()
                if mutation == 'corrupt':
                    source.files['report.json'] = b'wrong'
                elif mutation == 'missing':
                    del source.files['report.json']
                else:
                    source.files['unlisted.py'] = b'pass'
                with self.assertRaises(ValueError):
                    store.verify(source, 'showcase-v2')

    def test_archive_and_inventory_digest_bindings(self):
        for name in (store.ARCHIVE, 'INVENTORY.json'):
            source = MemorySource()
            source.files[name] += b'x'
            with self.assertRaisesRegex(ValueError, 'integrity'):
                store.verify(source, 'showcase-v2')

    def test_members_missing_extra_duplicate_corrupt_symlink_traversal(self):
        source = MemorySource()
        good = [(n, b, 0o100600) for n, b in source.runtime.items()]
        bad_sets = [good[:1], good + [('runtime/extra', b'x', 0o100600)],
                    [good[0], good[0]],
                    [(good[0][0], b'wrong', 0o100600), good[1]],
                    [(good[0][0], good[0][1], 0o120777), good[1]],
                    [('../escape', good[0][1], 0o100600), good[1]],
                    [('runtime/a.py/', b'', 0o040700), good[1]]]
        for entries in bad_sets:
            with self.subTest(entries=[e[0] for e in entries]):
                source = MemorySource()
                source.commit(entries)
                with self.assertRaises(ValueError):
                    store.verify(source, 'showcase-v2')

    def test_index_shape_and_original_member_agreement(self):
        for mutation in ('version', 'epoch', 'runtime', 'members', 'extra'):
            source = MemorySource()
            if mutation == 'extra':
                source.index['surprise'] = True
            else:
                source.index[mutation] = None
            source.files[store.INDEX] = encoded(source.index)
            with self.assertRaises(ValueError):
                store.verify(source, 'showcase-v2')
        with self.assertRaises(ValueError):
            store.verify(MemorySource(), 'unknown')

    def test_bad_json_and_duplicate_keys(self):
        for data in (b'[]', b'{"version":1,"version":1}', b'{', b'x' * (store.MAX_JSON + 1)):
            with self.subTest(length=len(data)):
                source = MemorySource()
                source.files[store.INDEX] = data
                with self.assertRaises(ValueError):
                    store.verify(source, 'showcase-v2')

    def test_over_deep_json_is_a_bad_record(self):
        # Far inside MAX_JSON, yet deeper than the parser's stack allows. Both the
        # unclosed and the well-formed spellings must be ordinary rejections.
        for data in (b'[' * 100000, b'[' * 100000 + b']' * 100000,
                     b'{"a":' * 100000 + b'1' + b'}' * 100000):
            with self.subTest(length=len(data)):
                source = MemorySource()
                source.files[store.INDEX] = data
                with self.assertRaises(ValueError):
                    store.verify(source, 'showcase-v2')

    def test_record_types_sizes_and_hash_format(self):
        for bad in ({}, {'bytes': True, 'sha256': '0' * 64},
                    {'bytes': -1, 'sha256': '0' * 64},
                    {'bytes': store.MAX_FILE + 1, 'sha256': '0' * 64},
                    {'bytes': 1, 'sha256': 'no'}, {'bytes': 1, 'sha256': 2}):
            source = MemorySource()
            source.inventory['report.json'] = bad
            source.commit()
            with self.assertRaises(ValueError):
                store.verify(source, 'showcase-v2')

    def test_runtime_collisions_and_total_limits(self):
        for names in (['runtime/A', 'runtime/a'], ['runtime/a', 'runtime/a/b']):
            source = MemorySource()
            source.runtime = dict.fromkeys(names, b'x')
            source.inventory = {n: record(b) for n, b in source.runtime.items()}
            source.index['members'] = copy.deepcopy(source.inventory)
            source.commit()
            with self.assertRaisesRegex(ValueError, 'collid|conflict'):
                store.verify(source, 'showcase-v2')
        for count, size, regex in ((257, 0, 'runtime exceeds'),
                                   (2, store.MAX_RUNTIME, 'runtime exceeds'),
                                   (17, store.MAX_FILE, 'total bound'),
                                   (4097, 0, 'original inventory')):
            source = MemorySource()
            source.inventory = {f'runtime/{i}': {'bytes': size, 'sha256': '0' * 64}
                                for i in range(count)}
            source.index['members'] = copy.deepcopy(source.inventory)
            source.commit()
            with self.assertRaisesRegex(ValueError, regex):
                store.verify(source, 'showcase-v2')

    def test_portable_paths(self):
        for name in ('', '/root', '../x', 'a/../x', 'a//b', 'a/./b', 'a\\b',
                     'C:x', 'a\x00b', 'a\nb', 'CON', 'a/LPT1.txt', 'a/space ', 'a/dot.', 'a?b', 'a*b', 'a|b'):
            with self.subTest(name=name), self.assertRaises(ValueError):
                store.safe_name(name)
        with tempfile.TemporaryDirectory() as parent:
            output = Path(parent) / 'no-output'
            with self.assertRaises(ValueError):
                store.restore({'../escape': b'bad'}, output)
            self.assertFalse(output.exists())


class DirectoryTests(unittest.TestCase):
    def test_selected_root_and_bounded_reads(self):
        with tempfile.TemporaryDirectory() as parent:
            root = Path(parent)
            (root / 'file').write_bytes(b'bytes')
            source = store.DirectorySource(root)
            self.assertEqual(source.names(), {'file'})
            self.assertEqual(source.read('file', 5), b'bytes')
            with self.assertRaises(ValueError):
                source.read('file', 4)
            with self.assertRaises(ValueError):
                source.read('.', 4)
            with self.assertRaises(ValueError):
                store.DirectorySource(root / 'file')
            (root / '__pycache__').mkdir()
            (root / '__pycache__' / 'ignored.pyc').write_bytes(b'x')
            self.assertEqual(source.names(), {'file'})
            (root / 'nested').mkdir()
            with self.assertRaises(ValueError):
                source.read('nested', 10)
            (root / 'link').symlink_to(root / 'file')
            with self.assertRaises(ValueError):
                source.read('link', 10)
            with self.assertRaises(ValueError):
                source.names()
            with self.assertRaises(ValueError):
                store.DirectorySource(root / 'link')

    def test_cli_verifies_and_restores_without_execution(self):
        with tempfile.TemporaryDirectory() as parent:
            parent = Path(parent)
            root = parent / 'showcase-v2'
            root.mkdir()
            source = MemorySource()
            for name, data in source.files.items():
                (root / name).write_bytes(data)
            output = parent / 'output'
            store.main(['--evidence', str(parent), '--epoch', 'showcase-v2',
                        '--restore', str(output)])
            self.assertEqual((output / 'runtime/a.py').read_bytes(), source.runtime['runtime/a.py'])

    def test_cli_restore_requires_epoch(self):
        with self.assertRaises(SystemExit):
            store.main(['--evidence', '.', '--restore', 'out'])


if __name__ == '__main__':
    unittest.main()
