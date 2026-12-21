"""Test-only sources exercise bounded sharding; fixtures are never training gold."""
import copy
import json
import tempfile
import unittest
from pathlib import Path

import core
from . import shards
from .dataset import family_split
from .test_contract import record


def bank():
    rows = []
    for split in ("train", "dev", "test"):
        family = next(str(i) for i in range(1000) if family_split(str(i)) == split)
        for index in range(5):
            row = record(f"{split} fixture {index}")
            row.update(split=split, origins=[{"id": f"{split}-{index}", "family": family}])
            rows.append(row)
    return rows


class ShardTests(unittest.TestCase):
    def test_shards_resume_identically_and_keep_source_groups(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "dataset"
            first = shards.generate(bank(), {"fixture": True}, output, count=10, eval_count=3, per_shard=4)
            self.assertEqual(first["counts"], {"train": 10, "dev": 3, "test": 3})
            self.assertEqual(first, shards.generate(bank(), {"fixture": True}, output, count=10, eval_count=3, per_shard=4))
            seen = set()
            for entry in first["shards"]:
                raw = (output / entry["name"]).read_bytes()
                self.assertEqual(core.digest(raw), entry["sha256"])
                for line in raw.splitlines():
                    row = json.loads(line)
                    digest = shards.normalized_digest(row["text"])
                    self.assertNotIn(digest, seen)
                    seen.add(digest)

    def test_changed_settings_and_existing_shard_labels_are_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory)
            manifest = shards.generate(bank(), {}, output, count=3, eval_count=1, per_shard=4)
            with self.assertRaises(core.Invalid):
                shards.generate(bank(), {}, output, count=4, eval_count=1, per_shard=4)
            path = output / manifest["shards"][0]["name"]
            rows = [json.loads(line) for line in path.read_bytes().splitlines()]
            rows[0]["items"][0]["polarity"] = "denied"
            path.write_bytes(b"".join(core.canonical(row) for row in rows))
            with self.assertRaises(core.Invalid):
                shards.generate(bank(), {}, output, count=3, eval_count=1, per_shard=4)

    def test_cross_split_source_collision_is_not_hidden_by_sharding(self):
        rows = bank()
        other = copy.deepcopy(rows[0])
        other["split"] = "test"
        rows.append(other)
        with tempfile.TemporaryDirectory() as directory:
            with self.assertRaises(core.Invalid):
                shards.generate(rows, {}, Path(directory), count=1, eval_count=1)


if __name__ == "__main__":
    unittest.main()
