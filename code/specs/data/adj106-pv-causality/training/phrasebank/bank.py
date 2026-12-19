"""bank.py -- load the mined phrase banks (the only source of natural language for the generators).

``Bank.load(dir)`` reads the gzip-JSON-lines files ``mine.py`` wrote.  Nothing here writes
language; it indexes what was mined so the generator can *select* from it:

* ``items[(predicate, value)]``  -- real sentences stating one Naranjo item value, with slots;
* ``structural``                 -- PHEE sentences with labelled slots (drug, event, link, ...);
* ``values[slot]``               -- real strings for each slot type, indexed by *shape*;
* ``traps`` / ``distractors``    -- real sentences that carry no item label;
* ``pairs``, ``headers``, ``abbreviations`` -- real drug/event pairs, section headings, defined abbreviations.

Every entry carries ``id`` and ``source`` (corpus, document, licence, byte span, sentence sha256),
so a generated record can name exactly which mined entry each of its sentences came from.

``Bank.file_sha256`` holds the sha256 of the exact bytes each file was parsed from (and of ``stats.json``,
which is hashed but not parsed), so a checker comparing them with ``data/manifest.json`` checks the bank it
actually uses: there is no window between hashing a file and reading it again.
"""

from __future__ import annotations

import collections
import gzip
import hashlib
import json
from pathlib import Path

DEFAULT_DIR = Path(__file__).resolve().parent.parent / "data" / "phrasebank"

#: a (predicate, value) with fewer than this many mined sentences is *not generated*: a bank that
#: thin would make every record that uses it a near-copy.  The shortfall is reported, not filled.
MIN_BANK = 3


#: hashed alongside the tables (``Bank.file_sha256``) though nothing here parses it
HASHED_ONLY = ("stats.json",)


class Bank:
    def __init__(self, d: Path):
        self.dir = d
        self.file_sha256: dict[str, str] = {}
        for name in HASHED_ONLY:
            if (d / name).exists():
                self.file_sha256[name] = hashlib.sha256((d / name).read_bytes()).hexdigest()
        self.item_rows = self._read("item_sentences.jsonl.gz")
        self.structural = self._read("structural.jsonl.gz")
        self.traps = self._read("traps.jsonl.gz")
        self.distractors = self._read("distractors.jsonl.gz")
        self.value_rows = self._read("values.jsonl.gz")
        self.pairs = self._read("pairs.jsonl.gz")
        self.headers = self._read("headers.jsonl.gz")
        self.abbreviations = self._read("abbreviations.jsonl.gz")
        self.items: dict[tuple[str, str], list[dict]] = collections.defaultdict(list)
        for r in self.item_rows:
            self.items[(r["predicate"], r["value"])].append(r)
        self.values: dict[str, list[dict]] = collections.defaultdict(list)
        self.values_by_shape: dict[tuple[str, str], list[dict]] = collections.defaultdict(list)
        for r in self.value_rows:
            self.values[r["slot"]].append(r)
            self.values_by_shape[(r["slot"], r["shape"])].append(r)
        self.by_id: dict[str, dict] = {}
        for rows in (self.item_rows, self.structural, self.traps, self.distractors, self.value_rows, self.pairs,
                     self.headers, self.abbreviations):
            for r in rows:
                self.by_id[r["id"]] = r

    def _read(self, name: str) -> list[dict]:
        """Parse one table from the same bytes that are hashed into ``file_sha256``."""
        data = (self.dir / name).read_bytes()
        self.file_sha256[name] = hashlib.sha256(data).hexdigest()
        return [json.loads(line) for line in gzip.decompress(data).decode("utf-8").split("\n") if line.strip()]

    @classmethod
    def load(cls, d: Path | str | None = None) -> Bank:
        return cls(Path(d) if d else DEFAULT_DIR)

    def usable_item_values(self) -> dict[str, list[str]]:
        """predicate -> values whose bank has at least MIN_BANK sentences."""
        out: dict[str, list[str]] = collections.defaultdict(list)
        for (p, v), rows in sorted(self.items.items()):
            if len(rows) >= MIN_BANK:
                out[p].append(v)
        return dict(out)
