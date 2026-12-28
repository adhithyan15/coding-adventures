"""Text-derived meaning, metadata boundaries, rehearsal and split corruption."""
import copy
import gzip
import json
import random
import tempfile
import unittest
from pathlib import Path

import core
from pointer.contract import ATTRIBUTES
from source_curriculum import app as prior
from source_synth import app as original
from . import app, render


class DataTests(unittest.TestCase):
    def test_every_alias_state_and_full_metadata_span(self):
        catalog = json.loads((original.HERE / 'catalog.json').read_bytes())
        rng, aliases = random.Random(53), render.alias_index(catalog)
        for concept in catalog['concepts']:
            for axis in render.AXES:
                for alias in concept['aliases']:
                    item = render.intended(concept, rng, axis, subject='patient')
                    item['time'] = 'historical'
                    for form, expression in (render.TRAIN[0], render.TRAIN[1]):
                        quote = form.format(s='patient', t='prior', p=render.phrase(alias, item, rng))
                        self.assertEqual(render.recover(quote, expression, catalog, aliases=aliases), item)
        for form, expression in (*render.TRAIN, *render.DEV, *render.TEST):
            quote = form.format(s='mom', t='last year', p='possible fever')
            found = render.recover(quote, expression, catalog, aliases=aliases)
            self.assertEqual((found['subject'], found['time'], found['kind']), ('mother', 'historical', 'uncertainty'))
        for quote in ('not metadata', 'patient | time=now | nonexistent concept'):
            with self.assertRaises(core.Invalid):
                render.recover(quote, render.TRAIN[0][1], catalog)
        layouts, axes, multibyte = set(), set(), False
        for split in ('train', 'dev', 'test'):
            for i in range(256):
                row = render.record(catalog, split, i, 119, novel=split != 'train' and i % 2 == 0)
                self.assertLessEqual(len(row['text'].encode()), 128)
                layouts.update(row['layouts'])
                axes.add(row['axis'])
                multibyte |= '–' in row['text']
                for item in row['items']:
                    self.assertNotIn('age_band', item['value'])
                    self.assertEqual(set(item), {*ATTRIBUTES, 'start', 'end'})
                    if item['value'].endswith(('_negative', '_absent', '_normal', '_none_seen')):
                        self.assertNotEqual(item['polarity'], 'denied')
        self.assertTrue(multibyte)
        self.assertEqual(axes, set(render.AXES))
        self.assertTrue({'seen_0', 'seen_1', 'novel_dev_0', 'novel_test_0'} <= layouts)
        for args in ((catalog, 'bogus', 0, 3), (catalog, 'train', -1, 3), ({'concepts': []}, 'train', 0, 3)):
            with self.assertRaises(core.Invalid):
                render.record(*args)

    def test_rehearsal_exclusions_unique_generation_and_corruption(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            original.generate(root / 'base', count=128, eval_count=16, seed=127)
            old = prior.generate(root / 'base', root / 'old', count=16, eval_count=16, seed=229)
            made = app.generate(root / 'base', root / 'old', root / 'new', count=32, eval_count=16, test_count=16, seed=331)
            loaded, catalog, cues = app.load(root / 'new', root / 'base')
            self.assertEqual(made, loaded)
            self.assertEqual(loaded['counts']['train'], 48)
            self.assertEqual(loaded['retained_train_count'], 16)
            self.assertEqual(loaded['new_train_count'], 32)
            rows = {s: list(app.rows(root / 'new', loaded, catalog, cues, s)) for s in ('train', 'dev', 'test')}
            old_train = list(prior.rows(root / 'old', old, catalog, cues, 'train'))
            self.assertEqual(rows['train'][:16], old_train)
            excluded = list(app.exclusions(root / 'new', loaded, catalog, cues))
            self.assertEqual(len(excluded), 32)
            self.assertFalse({r['id'] for r in excluded} & {r['id'] for r in rows['train']})
            self.assertEqual([label for label, _ in app.regressions(root / 'new', loaded, catalog, cues)],
                             ['exposed_target_dev', 'exposed_target_test'])
            cli = app.main([str(root / 'base'), str(root / 'old'), str(root / 'cli'), '--count', '16',
                            '--eval-count', '16', '--test-count', '16', '--seed', '733'])
            self.assertEqual(cli['counts']['train'], 32)
            for key, value in [('format', 'bad'), ('base_manifest_sha256', '0' * 64), ('retained_train_count', 17),
                               ('prior_manifest_sha256', '0' * 64)]:
                bad = {**loaded, key: value}
                with self.assertRaises(core.Invalid):
                    app.load(root / 'new', root / 'base', manifest_raw=core.canonical(bad))
            with self.assertRaises(core.Invalid):
                app.load(root / 'new', root / 'base', manifest_raw=b'x' * (128 * 1024 + 1))
            with self.assertRaises(core.Invalid):
                app.prior_manifest(root / 'new', loaded, raw=core.canonical({'format': 'bad'}))
            bad = {**loaded, 'counts': {**loaded['counts'], 'dev': 17}}
            with self.assertRaises(core.Invalid):
                app.load(root / 'new', root / 'base', manifest_raw=core.canonical(bad))
            for key, value in [('bytes', -1), ('rows', True), ('sha256', 'invalid')]:
                bad = copy.deepcopy(loaded)
                bad['files'][next(iter(bad['files']))][key] = value
                with self.assertRaises(core.Invalid):
                    app.load(root / 'new', root / 'base', manifest_raw=core.canonical(bad))
            # Count-preserving, syntactically valid identities must still fail:
            # arbitrary prior-seed rows do not prove exact old-shard retention.
            bad = copy.deepcopy(loaded)
            retained_name = next(n for n, e in old['files'].items() if e['split'] == 'train')
            from source_synth.render import semantic_split
            candidate = 1000000
            while True:
                alternate = prior.selected_record(catalog, cues, 'train', candidate, old['seed'])
                candidate += 1
                if semantic_split(alternate['items']) == 'train':
                    break
            changed = b''.join(core.canonical(r) for r in [*old_train[:-1], alternate])
            compressed = gzip.compress(changed, mtime=0)
            bad['files'][retained_name].update(sha256=core.digest(compressed), bytes=len(compressed), raw_bytes=len(changed))
            shard = root / 'new' / retained_name
            exact = shard.read_bytes()
            try:
                shard.write_bytes(compressed)
                with self.assertRaisesRegex(core.Invalid, 'retained TRAIN shard'):
                    app.load(root / 'new', root / 'base', manifest_raw=core.canonical(bad))
            finally:
                shard.write_bytes(exact)
            bad = copy.deepcopy(loaded)
            name = next(iter(bad['files']))
            bad['files']['../' + name] = bad['files'].pop(name)
            with self.assertRaises(core.Invalid):
                app.load(root / 'new', root / 'base', manifest_raw=core.canonical(bad))
            file = root / 'new' / next(n for n in loaded['files'] if n.startswith('dev'))
            file.write_bytes(file.read_bytes()[:-1])
            with self.assertRaises(core.Invalid):
                list(app.rows(root / 'new', loaded, catalog, cues, 'dev'))
            with self.assertRaises(FileExistsError):
                app.generate(root / 'base', root / 'old', root / 'new', count=32, eval_count=16, test_count=16)
            with self.assertRaises(core.Invalid):
                app.generate(root / 'base', root / 'old', root / 'bad', count=True)
