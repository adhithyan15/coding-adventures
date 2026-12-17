"""leakage.py -- the wall between the silver tier and the ADJ106 benchmark (README 12.2).

The silver tier is training data.  The benchmark is the exam.  A case report that is *in* the
benchmark (dev or test), or is the same case published twice (a preprint before the cut-off and
the journal version after it, a translation, an erratum that reprints the text), must never reach
the local model or the extractor's training set.  Four independent tests, any one of which
excludes a candidate:

    test  what is compared                                      where the benchmark side comes from
    ----  ----------------------------------------------------  -------------------------------------------
    (a)   PMCID                                                 MANIFEST.json ``pmcid`` + cache file names
    (b)   DOI, case-folded, ``https://doi.org/`` stripped       MANIFEST.json ``doi`` + each cache XML's DOI
    (c)   title, as lower-case alphanumeric words               each cache XML's ``<article-title>``
    (d)   near-duplicate text: word 8-gram shingles; a          each cache XML, canonicalised by the same
          candidate sharing >= 5 % of EITHER side's shingles    ``canon.canonicalize`` the benchmark uses
          with one benchmark document is excluded

Only the ``pmcid`` and ``doi`` fields of the manifest are read (``manifest_keys``); no gold,
presentation or curation field is touched.  Nothing derived from the cache is printed or written,
except counts and the sha256 of the sorted exclusion sets (``fingerprint``), so a reviewer can
confirm two runs used the same wall without the wall's contents entering the repository.

Shingles are hashed with BLAKE2b (8 bytes), never with Python's ``hash`` (salted per process), so
the decision is the same in every run.

Dependency injection: the cache is read through a ``read(name) -> bytes`` callable and a list of
names, both supplied by the caller (``dir_reader`` builds the CLI's); nothing here picks a path.
"""

from __future__ import annotations

import hashlib
import json
import re
import sys
import xml.etree.ElementTree as ET
from collections.abc import Callable, Iterable
from dataclasses import dataclass, field
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import canon  # noqa: E402
from common import PMCID_RE, xml_reject_reason  # noqa: E402

SHINGLE_WORDS = 8
NEAR_DUP_FRACTION = 0.05
_WORD = re.compile(r"[a-z0-9]+")


def norm_doi(doi: object) -> str | None:
    """``10.1000/ABC`` and ``https://doi.org/10.1000/abc`` are the same DOI."""
    if not isinstance(doi, str):
        return None
    d = doi.strip().lower()
    for pre in ("https://doi.org/", "http://doi.org/", "https://dx.doi.org/", "http://dx.doi.org/", "doi:"):
        if d.startswith(pre):
            d = d[len(pre):]
    return d or None


def norm_title(title: object) -> str | None:
    """A title as its lower-case alphanumeric words joined by one space (punctuation, markup and case ignored)."""
    if not isinstance(title, str):
        return None
    t = " ".join(_WORD.findall(title.lower()))
    return t or None


def shingles(text: str, k: int = SHINGLE_WORDS) -> set[bytes]:
    """The set of hashed k-word windows of ``text`` (lower-case alphanumeric words)."""
    w = _WORD.findall(text.lower())
    return {hashlib.blake2b(" ".join(w[i:i + k]).encode(), digest_size=8).digest() for i in range(len(w) - k + 1)}


def manifest_keys(manifest_bytes: bytes) -> tuple[set[str], set[str]]:
    """(PMCIDs, normalised DOIs) of every benchmark case, dev and test.  Only these two fields are read."""
    m = json.loads(manifest_bytes.decode("utf-8"))
    cases = m["cases"]
    if not isinstance(cases, list) or not cases:
        raise ValueError("benchmark manifest has no cases")
    pmcids, dois = set(), set()
    for c in cases:
        pm = c.get("pmcid")
        if not (isinstance(pm, str) and PMCID_RE.fullmatch(pm)):
            raise ValueError("benchmark manifest entry without a valid pmcid")
        pmcids.add(pm)
        d = norm_doi(c.get("doi"))
        if d:
            dois.add(d)
    return pmcids, dois


def xml_title_doi(xml: bytes) -> tuple[str | None, str | None]:
    """(article title, DOI) of a JATS document, or (None, None) if it cannot be read safely."""
    if xml_reject_reason(xml):
        return None, None
    try:
        root = ET.fromstring(xml)
    except (ET.ParseError, RecursionError):
        return None, None
    t = root.find(".//front//article-title")
    title = canon._inline_text(t) if t is not None else None
    doi = None
    for aid in root.iter("article-id"):
        if aid.get("pub-id-type") == "doi" and aid.text:
            doi = aid.text
            break
    return title, doi


@dataclass
class BenchmarkWall:
    """Everything the four tests compare against.  Build with ``from_sources``; query with ``reason``."""

    pmcids: set[str]
    dois: set[str]
    titles: set[str]
    #: shingle -> indexes of the benchmark documents that contain it (an inverted index: one pass per candidate)
    index: dict[bytes, list[int]] = field(default_factory=dict)
    sizes: list[int] = field(default_factory=list)
    unreadable: int = 0

    @classmethod
    def from_sources(cls, manifest_bytes: bytes, cache_names: Iterable[str], read: Callable[[str], bytes]) -> BenchmarkWall:
        pmcids, dois = manifest_keys(manifest_bytes)
        titles: set[str] = set()
        wall = cls(pmcids=set(pmcids), dois=set(dois), titles=titles)
        for name in sorted(cache_names):
            stem = name[:-4] if name.endswith(".xml") else name
            if not PMCID_RE.fullmatch(stem):
                raise ValueError(f"benchmark cache file is not named PMC<digits>.xml: {name!r}")
            wall.pmcids.add(stem)
            xml = read(name)
            if xml_reject_reason(xml):
                wall.unreadable += 1          # still excluded by PMCID; counted, and refused below
                continue
            # The text is shingled whether or not a title or DOI parsed: the near-duplicate test must not
            # depend on the metadata being present.
            title, doi = xml_title_doi(xml)
            if norm_title(title):
                titles.add(norm_title(title))
            if norm_doi(doi):
                wall.dois.add(norm_doi(doi))
            try:
                sh = shingles(canon.canonicalize(xml))
            except (ET.ParseError, RecursionError):
                wall.unreadable += 1
                continue
            j = len(wall.sizes)
            wall.sizes.append(len(sh))
            for s in sh:
                wall.index.setdefault(s, []).append(j)
        # Fail closed (security review, phase 2c): a missing, mistyped or partial cache used to leave the title
        # and near-duplicate tests comparing against nothing, with no error. Every benchmark case must have a
        # readable cache XML that was shingled; otherwise no wall is built at all.
        stems = {n[:-4] if n.endswith(".xml") else n for n in cache_names}
        missing = set(pmcids) - stems
        if missing or wall.unreadable or len(wall.sizes) != len(stems):
            raise ValueError(f"benchmark wall incomplete: {len(missing)} manifest case(s) without a cache XML, "
                             f"{wall.unreadable} unreadable cache file(s); refusing to build a weakened wall")
        return wall

    def max_overlap(self, text: str) -> float:
        """The largest shared-shingle fraction between ``text`` and any one benchmark document, where the
        fraction of a pair is the larger of shared / |candidate| and shared / |benchmark document|; 0.0 when
        nothing is shared."""
        sh = shingles(text)
        if not sh:
            return 0.0
        hits: dict[int, int] = {}
        for s in sh:
            for j in self.index.get(s, ()):
                hits[j] = hits.get(j, 0) + 1
        best = 0.0
        for j, n in hits.items():
            best = max(best, n / len(sh), n / max(self.sizes[j], 1))
        return best

    def reason(self, pmcid: str, doi: object, title: object, text: str | None) -> str | None:
        """Why this candidate is excluded (``benchmark_pmcid`` / ``_doi`` / ``_title`` / ``_near_duplicate``), or None."""
        if pmcid in self.pmcids:
            return "benchmark_pmcid"
        if norm_doi(doi) and norm_doi(doi) in self.dois:
            return "benchmark_doi"
        if norm_title(title) and norm_title(title) in self.titles:
            return "benchmark_title"
        if text is not None and self.max_overlap(text) >= NEAR_DUP_FRACTION:
            return "benchmark_near_duplicate"
        return None

    def fingerprint(self) -> dict:
        """sha256 of each sorted exclusion set (never the sets themselves) and the cache size."""
        def h(xs: Iterable[str]) -> str:
            return hashlib.sha256("\n".join(sorted(xs)).encode()).hexdigest()
        return {"pmcids_sha256": h(self.pmcids), "dois_sha256": h(self.dois), "titles_sha256": h(self.titles),
                "n_pmcids": len(self.pmcids), "n_dois": len(self.dois), "n_titles": len(self.titles),
                "n_texts": len(self.sizes), "unreadable": self.unreadable,
                "shingle_words": SHINGLE_WORDS, "near_dup_fraction": NEAR_DUP_FRACTION}


def dir_reader(cache_dir: str | Path) -> tuple[list[str], Callable[[str], bytes]]:
    """The CLI's reader of the benchmark XML cache: the ``*.xml`` names and a reader that refuses other names."""
    d = Path(cache_dir)
    if not d.is_dir():                        # a mistyped path must not read as an empty cache
        raise FileNotFoundError(f"benchmark XML cache is not a directory: {cache_dir}")
    names = sorted(p.name for p in d.glob("*.xml"))
    allowed = set(names)

    def read(name: str) -> bytes:
        if name not in allowed:
            raise ValueError(f"not a cache file: {name!r}")
        return (d / name).read_bytes()

    return names, read
