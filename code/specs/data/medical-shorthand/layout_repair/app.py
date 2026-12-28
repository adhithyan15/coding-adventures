"""Filesystem boundary for repair data, rehearsal and excluded old holdouts.

The original million and v1 target TRAIN remain intact. The v1 dev/test bytes
are copied as explicit exclusions/regressions, never as training rows. A single
SQLite index sees every original, previous and new clause before acceptance.
"""
import argparse
import gzip
import json
import tempfile
from collections import Counter
from pathlib import Path

import core
from pointer.contract import checked_record
from runtime import read, write_files
from source_curriculum import app as previous
from source_synth import app as original
from source_synth import render as source_render
from . import render

HERE = Path(__file__).resolve().parent


def identity():
    return {**previous.check_code(), **{'layout_repair/' + n: core.digest(read(HERE / n)) for n in
            ('__init__.py', 'render.py', 'app.py', 'train.py', 'required_capabilities.json')}}


def check_code():
    if identity() != LOADED:
        raise core.Invalid('layout repair code changed')
    return LOADED


def selected_record(catalog, cues, split, index, seed, *, aliases=None):
    if split != 'train' and index % 4 == 3:
        row = source_render.record(catalog, cues, split, index, seed + 8117)
        return {**row, 'evaluation_stratum': 'fresh_original_grammar'}
    novel = split != 'train' and index % 4 == 2
    row = render.record(catalog, split, index, seed, novel=novel, aliases=aliases)
    return {**row, 'evaluation_stratum': 'repair_composed_layout' if novel else 'repair_seen_layout'}


def captured(path, entry):
    raw = read(path)
    if len(raw) != entry['bytes'] or core.digest(raw) != entry['sha256']:
        raise core.Invalid('captured prior shard differs')
    return raw


def generate(base, prior, output, *, count=200000, eval_count=2048, test_count=4096, seed=91673):
    if (any(type(v) is not int for v in (count, eval_count, test_count, seed))
            or not 16 <= count <= 500000 or not 16 <= eval_count <= 4096
            or not 16 <= test_count <= 4096 or not 0 <= seed < 2**31):
        raise core.Invalid('invalid repair generation budget')
    check_code()
    base_raw, prior_raw = read(base / 'manifest.json'), read(prior / 'manifest.json')
    bm, catalog, cues = original.load(base, manifest_raw=base_raw)
    pm, _, _ = previous.load(prior, base, manifest_raw=prior_raw, base_raw=base_raw)
    aliases = render.alias_index(catalog)
    output.mkdir(parents=True, mode=0o700)
    assets = {'catalog.json': read(base / 'catalog.json'), 'profile.json': read(base / 'profile.json')}
    write_files(output, assets)
    write_files(output / 'prior-holdouts', {**assets, 'manifest.json': prior_raw})
    counts, files = Counter(), {}

    def tally(row):
        counts[row['split']] += 1
        counts['stratum:' + row.get('evaluation_stratum', 'retained_target_train')] += 1
        counts['generator:' + row['generator']] += 1
        counts['multi_clause'] += len(row['items']) > 1
        for layout in row.get('layouts', []):
            counts['layout:' + layout] += 1
        for item in row['items']:
            for key in ('kind', 'subject', 'time', 'polarity'):
                counts[key + ':' + item[key]] += 1

    with tempfile.TemporaryDirectory(prefix='owned-layout-audit-', dir=output) as temp:
        index = original.Unique(Path(temp) / 'unique.sqlite3')
        try:
            scanned = 0
            for split in ('train', 'dev', 'test'):
                for row in original.rows(base, bm, catalog, cues, split):
                    if not index.accept(row):
                        raise core.Invalid('original uniqueness changed')
                    scanned += 1
                    if scanned % 100000 == 0:
                        print(json.dumps({'indexed_original': scanned}), flush=True)
            for split in ('train', 'dev', 'test'):
                for row in previous.rows(prior, pm, catalog, cues, split):
                    if not index.accept(row):
                        raise core.Invalid('prior target uniqueness changed')
                    if split == 'train':
                        tally(row)
            if index.counts() != pm['combined_uniqueness']:
                raise core.Invalid('prior combined index differs')
            # Exact retained TRAIN shard bytes avoid silently relabelling old
            # examples. The separate directory contains only dev/test payloads.
            for name, entry in pm['files'].items():
                if entry['split'] == 'train':
                    write_files(output, {name: captured(prior / name, entry)})
                    files[name] = entry
                else:
                    write_files(output / 'prior-holdouts', {name: captured(prior / name, entry)})
            for split, wanted in (('train', count), ('dev', eval_count), ('test', test_count)):
                accepted, candidate = 0, 0
                shard = sum(e['split'] == split for e in files.values())
                while accepted < wanted:
                    name = f'{split}_{shard:05d}.jsonl.gz'
                    written, size = 0, 0
                    with original.open_new(output / name) as stream:
                        with gzip.GzipFile(filename='', mode='wb', fileobj=stream, mtime=0, compresslevel=5) as zipped:
                            while written < min(50000, wanted - accepted):
                                if candidate > wanted * 1000:
                                    raise core.Invalid('repair uniqueness budget exhausted')
                                current, candidate = candidate, candidate + 1
                                try:
                                    row = selected_record(catalog, cues, split, current, seed, aliases=aliases)
                                except core.Invalid as error:
                                    if str(error) not in {'no repair clause fits', 'no source-informed clause fits context'}:
                                        raise
                                    counts['overlength_rejected'] += 1
                                    continue
                                if source_render.semantic_split(row['items']) != split:
                                    continue
                                if not index.accept(row):
                                    counts['duplicate_conflict_cross_split_rejected'] += 1
                                    continue
                                raw = core.canonical(row)
                                if len(raw) > 32768:
                                    raise core.Invalid('repair row exceeds budget')
                                zipped.write(raw)
                                written, size = written + 1, size + len(raw)
                                tally(row)
                    files[name] = {'sha256': original.file_hash(output / name), 'bytes': (output / name).stat().st_size,
                                   'raw_bytes': size, 'rows': written, 'split': split}
                    accepted, shard = accepted + written, shard + 1
                    check_code()
                    print(json.dumps({'repair_split': split, 'new_written': accepted, 'wanted': wanted}), flush=True)
            uniqueness = index.counts()
        finally:
            index.close()
    if read(base / 'manifest.json') != base_raw or read(prior / 'manifest.json') != prior_raw:
        raise core.Invalid('repair authorities changed during generation')
    manifest = {'format': 'layout_repair_v2', 'tier': 'assistant_synthetic_unreviewed', 'clinical_validation': False,
                'base_manifest_sha256': core.digest(base_raw), 'prior_manifest_sha256': core.digest(prior_raw),
                'prior_seed': pm['seed'], 'retained_train_count': pm['counts']['train'], 'new_train_count': count,
                'catalog_sha256': core.digest(assets['catalog.json']), 'profile_sha256': core.digest(assets['profile.json']),
                'seed': seed, 'context': 128, 'code': check_code(), 'files': files, 'counts': dict(counts),
                'combined_uniqueness': uniqueness,
                'evaluation_scope': 'new controlled scenarios; seen and novel composed layouts; all previous endpoints exposed',
                'independent_label_check': 'finished repair clause regex fields and alias/state recovery; no clinical validation'}
    write_files(output, {'manifest.json': core.canonical(manifest)})
    return manifest


def prior_manifest(root, manifest, *, raw=None):
    raw = read(root / 'prior-holdouts/manifest.json') if raw is None else raw
    if core.digest(raw) != manifest['prior_manifest_sha256']:
        raise core.Invalid('prior holdout manifest changed')
    pm = json.loads(raw)
    if pm.get('format') != 'source_curriculum_v1' or pm.get('seed') != manifest['prior_seed']:
        raise core.Invalid('prior holdout lineage differs')
    return pm


def load(root, base, *, manifest_raw=None, base_raw=None):
    check_code()
    raw = read(root / 'manifest.json') if manifest_raw is None else manifest_raw
    base_raw = read(base / 'manifest.json') if base_raw is None else base_raw
    if not isinstance(raw, bytes) or len(raw) > 128 * 1024:
        raise core.Invalid('repair manifest exceeds budget')
    m = json.loads(raw)
    _, catalog, cues = original.load(base, manifest_raw=base_raw)
    if (m.get('format') != 'layout_repair_v2' or m.get('tier') != 'assistant_synthetic_unreviewed'
            or m.get('clinical_validation') is not False or m.get('code') != LOADED
            or m.get('base_manifest_sha256') != core.digest(base_raw) or m.get('context') != 128
            or type(m.get('seed')) is not int or not 0 <= m['seed'] < 2**31
            or not isinstance(m.get('files'), dict) or not 3 <= len(m['files']) <= 128):
        raise core.Invalid('repair provenance differs')
    # Pass the SAME verified manifest capture into the previous loader. A second
    # read must never quietly select a different source epoch with the same seed.
    prior_raw = read(root / 'prior-holdouts/manifest.json')
    prior_manifest(root, m, raw=prior_raw)
    pm, _, _ = previous.load(root / 'prior-holdouts', base, manifest_raw=prior_raw, base_raw=base_raw)
    if (pm['counts']['train'] != m.get('retained_train_count') or pm['seed'] != m.get('prior_seed')
            or type(m.get('new_train_count')) is not int or not 16 <= m['new_train_count'] <= 500000
            or m['counts']['train'] != m['retained_train_count'] + m['new_train_count']):
        raise core.Invalid('retained/new repair counts differ')
    for name in ('catalog.json', 'profile.json'):
        if read(root / name) != read(base / name) or core.digest(read(root / name)) != m[name.replace('.json', '_sha256')]:
            raise core.Invalid('repair catalog/profile differs')
    for name, e in m['files'].items():
        if (not original.SHARD.fullmatch(name) or e.get('split') != name.split('_')[0]
                or any(type(e.get(k)) is not int for k in ('rows', 'bytes', 'raw_bytes'))
                or not isinstance(e.get('sha256'), str) or not re_hash(e['sha256'])
                or not 1 <= e['rows'] <= 50000 or not 1 <= e['bytes'] <= 32 * 1024 * 1024
                or not 1 <= e['raw_bytes'] <= 256 * 1024 * 1024):
            raise core.Invalid('repair shard path or budget differs')
    for split, maximum in (('train', 1000000), ('dev', 4096), ('test', 4096)):
        count = sum(e['rows'] for e in m['files'].values() if e['split'] == split)
        if not 16 <= count <= maximum or m['counts'].get(split) != count:
            raise core.Invalid('repair split count differs')
    for name, entry in pm['files'].items():
        if entry['split'] == 'train':
            if m['files'].get(name) != entry:
                raise core.Invalid('retained TRAIN shard differs from pinned prior manifest')
            captured(root / name, entry)
    return m, catalog, cues


def re_hash(value):
    return len(value) == 64 and all(c in '0123456789abcdef' for c in value)


def rows(root, manifest, catalog, cues, split):
    check_code()
    aliases = render.alias_index(catalog)
    pm = prior_manifest(root, manifest)
    retained_names = {name for name, e in pm['files'].items() if e['split'] == 'train'}
    retained = 0
    for name, entry in sorted(manifest['files'].items()):
        if entry['split'] != split:
            continue
        if name in retained_names and entry != pm['files'][name]:
            raise core.Invalid('retained TRAIN shard authority differs')
        if (root / name).stat().st_size != entry['bytes'] or original.file_hash(root / name) != entry['sha256']:
            raise core.Invalid('repair shard changed')
        count, size = 0, 0
        with gzip.open(root / name, 'rb') as stream:
            while raw := stream.readline(32769):
                count, size = count + 1, size + len(raw)
                if len(raw) > 32768 or count > entry['rows'] or size > entry['raw_bytes']:
                    raise core.Invalid('repair decompression budget exceeded')
                row = json.loads(raw)
                checked_record(row)
                number = int(row['id'].rsplit('-', 1)[1])
                if not 0 <= number <= 1000000000:
                    raise core.Invalid('repair row index exceeds budget')
                if row.get('generator') == 'target_curriculum_v1':
                    if split != 'train' or name not in retained_names:
                        raise core.Invalid('prior target holdout cannot become repair training')
                    expected = previous.selected_record(catalog, cues, split, number, manifest['prior_seed'])
                    retained += 1
                else:
                    if name in retained_names:
                        raise core.Invalid('new repair rows cannot replace retained TRAIN')
                    expected = selected_record(catalog, cues, split, number, manifest['seed'], aliases=aliases)
                if row != expected or source_render.semantic_split(row['items']) != split:
                    raise core.Invalid('repair labels or semantic ancestry changed')
                yield row
        if count != entry['rows'] or size != entry['raw_bytes'] or original.file_hash(root / name) != entry['sha256']:
            raise core.Invalid('repair shard incomplete or changed')
    if split == 'train' and retained != manifest['retained_train_count']:
        raise core.Invalid('retained target training count differs')


def exclusions(root, manifest, catalog, cues):
    pm = prior_manifest(root, manifest)
    for split in ('dev', 'test'):
        yield from previous.rows(root / 'prior-holdouts', pm, catalog, cues, split)


def regressions(root, manifest, catalog, cues):
    pm = prior_manifest(root, manifest)
    return [('exposed_target_' + split, list(previous.rows(root / 'prior-holdouts', pm, catalog, cues, split)))
            for split in ('dev', 'test')]


LOADED = identity()

def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('base', 'prior', 'output'):
        parser.add_argument(name, type=Path)
    parser.add_argument('--count', type=int, default=200000)
    parser.add_argument('--eval-count', type=int, default=2048)
    parser.add_argument('--test-count', type=int, default=4096)
    parser.add_argument('--seed', type=int, default=91673)
    result = generate(**vars(parser.parse_args(argv)))
    print(json.dumps(result))
    return result


if __name__ == '__main__':
    main()
