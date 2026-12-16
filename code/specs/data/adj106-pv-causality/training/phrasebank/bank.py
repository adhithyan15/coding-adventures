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
"""

from __future__ import annotations

import collections
import gzip
import json
from pathlib import Path

DEFAULT_DIR = Path(__file__).resolve().parent.parent / "data" / "phrasebank"

#: a (predicate, value) with fewer than this many mined sentences is *not generated*: a bank that
#: thin would make every record that uses it a near-copy.  The shortfall is reported, not filled.
MIN_BANK = 3


def _read(path: Path) -> list[dict]:
    with gzip.open(path, "rt", encoding="utf-8") as fh:
        return [json.loads(line) for line in fh]


class Bank:
    def __init__(self, d: Path):
        self.dir = d
        self.item_rows = _read(d / "item_sentences.jsonl.gz")
        self.structural = _read(d / "structural.jsonl.gz")
        self.traps = _read(d / "traps.jsonl.gz")
        self.distractors = _read(d / "distractors.jsonl.gz")
        self.value_rows = _read(d / "values.jsonl.gz")
        self.pairs = _read(d / "pairs.jsonl.gz")
        self.headers = _read(d / "headers.jsonl.gz")
        self.abbreviations = _read(d / "abbreviations.jsonl.gz")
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
