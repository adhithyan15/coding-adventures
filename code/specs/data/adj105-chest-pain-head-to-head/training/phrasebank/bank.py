"""bank.py -- load the mined phrase banks: the only source of natural language for the template tier.

``Bank.load(dir)`` reads the gzip JSON-lines files ``mine.py`` wrote and indexes them so that the
generator can *select* sentences; nothing here writes language.

* ``facts``        -- real sentences that state at least one fact (with character spans);
* ``by_cell``      -- (predicate, polarity) -> the fact sentences that state it;
* ``traps``        -- real sentences that name a test (ECG, troponin) with no result;
* ``distractors``  -- real sentences with no chest-pain concept;
* ``headers``      -- case-presentation headings several articles use;
* ``abbreviations``-- "full form (ABBR)" pairs the articles themselves define.

Every row carries ``id`` and (sentences) ``source`` = {pmcid, doi, licence, byte span, sha256}.
"""

from __future__ import annotations

import collections
import gzip
import hashlib
import json
from pathlib import Path

DEFAULT_DIR = Path(__file__).resolve().parent.parent / "data" / "phrasebank"
FILES = {"facts": "fact_sentences.jsonl.gz", "traps": "traps.jsonl.gz", "distractors": "distractors.jsonl.gz",
         "headers": "headers.jsonl.gz", "abbreviations": "abbreviations.jsonl.gz"}

#: a (predicate, polarity) with fewer mined sentences than this is *not generated* (ADJ106's rule):
#: every record that used it would be a near-copy of one or two sentences.  The shortfall is in
#: ``stats.json`` and the dataset card, and nothing is invented to fill it (``synth.py --min-bank 1``
#: generates the thin cells too, if the owner prefers coverage to variety).
MIN_BANK = 3


def read_gz(path: Path) -> list[dict]:
    with gzip.open(path, "rt", encoding="utf-8") as fh:
        return [json.loads(line) for line in fh]


def cell_of(f: dict) -> tuple[str, str]:
    return f["predicate"], f["polarity"]


class Bank:
    def __init__(self, d: Path):
        self.dir = d
        for attr, name in FILES.items():
            setattr(self, attr, read_gz(d / name))
        self.by_id: dict[str, dict] = {}
        for attr in FILES:
            for r in getattr(self, attr):
                if r["id"] in self.by_id:
                    raise ValueError(f"duplicate bank id {r['id']}")
                self.by_id[r["id"]] = r
        # lower-cased full form -> its abbreviations: what ``noise.edit_problem`` accepts as an abbrev edit
        self.abbrev_map: dict[str, set[str]] = collections.defaultdict(set)
        for r in self.abbreviations:
            self.abbrev_map[r["full"].lower()].add(r["abbr"])
        self.by_cell: dict[tuple[str, str], list[dict]] = collections.defaultdict(list)
        for r in self.facts:
            for c in sorted({cell_of(f) for f in r["facts"]}):
                self.by_cell[c].append(r)
        # sha256 of the uncompressed bank files: identifies the exact banks a record was made from
        h = hashlib.sha256()
        for name in sorted(FILES.values()):
            with gzip.open(d / name, "rb") as fh:
                h.update(hashlib.sha256(fh.read()).digest())
        self.sha256 = h.hexdigest()

    @classmethod
    def load(cls, d: Path | str | None = None) -> Bank:
        return cls(Path(d) if d else DEFAULT_DIR)

    def cell_counts(self) -> dict[tuple[str, str], int]:
        return {c: len(rows) for c, rows in self.by_cell.items()}
