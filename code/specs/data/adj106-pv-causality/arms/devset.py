"""devset.py -- the ONLY door through which phase 3 reaches the benchmark, and it opens on dev only.

Why this file exists
--------------------
Phase 4 is a one-shot run on the benchmark's ``test`` split.  A one-shot test is worth something
only if nothing about the test cases leaked into the choices made before it: prompts, decoding,
thresholds, even which model to keep.  So phase 3 must never run an arm on, look at the gold of,
or print anything about a test case.  "Be careful" is not a mechanism; this module is.

The guard, in the order things happen::

    MANIFEST.json (one file: hashes, ranges, gold for all 165 cases)
          |
          |  1. parse it, then IMMEDIATELY keep only entries whose PMCID hashes to dev:
          |        dev  <=>  int(sha256(PMCID)[:8], 16) % 100 < 30
          |     (recomputed here from the PMCID string; the manifest's own "split" field is
          |      only cross-checked, never trusted -- a test case mislabelled "dev" is dropped
          |      and reported as a manifest error, not admitted)
          |  2. the parsed list is replaced by the dev-only list before ANY per-case file
          |     (XML, cases_open JSON) is opened; test entries are never indexed, printed
          |     or returned
          v
    read_xml(pmcid)   <- injected reader; called for dev PMCIDs only (tested by a spy reader)
          |
          v  sha256(xml) == manifest.xml_sha256          (else the case is refused)
    canon.canonicalize(xml)                               (benchmark/canon.py: read once, hashed,
          |                                                checked against the manifest's
          |                                                canonicalizer pin, THEN executed)
          v  sha256(text) == manifest.canonical_text_sha256
    join_ranges(text, presentation.ranges)                 (ranges strictly checked first)
          |
          v  sha256(presentation) == manifest.presentation.text_sha256
    DevCase(pmcid, text=presentation, suspect_drug, adverse_event)

The arms see ``DevCase`` only: the presentation text and the question (which drug, which event).
The gold category lives in a separate ``DevGold`` that only ``evaluate_dev.py`` asks for.

Dependency injection (CLAUDE.md rules 16-17): the reader of XML bytes is passed in by the
application boundary (``xml_dir_reader`` builds the one used by the CLI scripts); nothing here
picks a directory on its own.
"""

from __future__ import annotations

import hashlib
import importlib.util
import json
import os
from collections.abc import Callable
from dataclasses import dataclass

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
BENCH = os.path.join(ROOT, "benchmark")
MANIFEST_PATH = os.path.join(BENCH, "MANIFEST.json")
CANON_PATH = os.path.join(BENCH, "canon.py")

DEV_MODULUS = 100
DEV_BELOW = 30


class SplitViolation(RuntimeError):
    """Raised when anything would put a test case on the dev path."""


def sha256_hex(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def is_dev(pmcid: str) -> bool:
    """The benchmark's split rule, recomputed from the PMCID string alone.

    Truth table (worked examples are in test_arms.py)::

        sha256("PMC...")[:8] as int  % 100   ->  split
        ----------------------------------------------
                                0 .. 29       ->  dev
                               30 .. 99       ->  test
    """
    if not isinstance(pmcid, str):
        raise SplitViolation(f"PMCID must be a str, got {type(pmcid).__name__}")
    return int(sha256_hex(pmcid.encode("ascii", "strict"))[:8], 16) % DEV_MODULUS < DEV_BELOW


def _manifest_canon_sha(path: str = MANIFEST_PATH) -> str:
    """The canonicalizer sha256 pinned by the manifest (only that field is kept)."""
    with open(path, encoding="utf-8") as fh:
        pin = json.load(fh).get("canonicalizer", {}).get("sha256")
    if not isinstance(pin, str):
        raise SplitViolation("manifest pins no canonicalizer sha256")
    return pin


def _load_canon(path: str = CANON_PATH, pin: str | None = None):
    """Import ``benchmark/canon.py`` from bytes that were hashed first.

    The file is read ONCE; those bytes are hashed, compared with the manifest's pin, and only then
    compiled and executed.  (Executing the file and hashing it in a second read would let the two
    differ.)  Returns (module, sha256 of the executed bytes)."""
    with open(path, "rb") as fh:
        src = fh.read()
    sha = sha256_hex(src)
    if sha != (pin if pin is not None else _manifest_canon_sha()):
        raise SplitViolation("benchmark/canon.py does not match the manifest's canonicalizer sha256")
    spec = importlib.util.spec_from_file_location("adj106_bench_canon", path)
    mod = importlib.util.module_from_spec(spec)
    exec(compile(src, path, "exec"), mod.__dict__)   # the pinned, hashed bytes only
    return mod, sha


CANON, CANON_SHA256 = _load_canon()


@dataclass(frozen=True)
class DevCase:
    """What an arm is allowed to see."""

    pmcid: str
    text: str                 # the presentation (narrative only; no title, abstract, discussion)
    text_sha256: str
    suspect_drug: str         # the question: which drug ...
    adverse_event: str        # ... and which event


@dataclass(frozen=True)
class DevGold:
    """What only the scorer sees."""

    pmcid: str
    category: str
    total: int | None


def dev_entries(manifest: dict) -> tuple[list[dict], list[str]]:
    """Filter a parsed manifest to dev entries.  Returns (dev entries, manifest problems).

    Problems never name a test PMCID: a test entry that claims to be dev is counted, not shown.
    """
    if not isinstance(manifest, dict) or not isinstance(manifest.get("cases"), list):
        raise SplitViolation("manifest has no case list")
    dev, problems, mislabelled = [], [], 0
    for c in manifest["cases"]:
        pm = c.get("pmcid") if isinstance(c, dict) else None
        try:
            pm = CANON.checked_pmcid(pm)
        except ValueError:
            problems.append("malformed_pmcid")
            continue
        if not is_dev(pm):
            if c.get("split") == "dev":
                mislabelled += 1
            continue                      # dropped here, before any per-case file exists for it
        if c.get("split") != "dev":
            problems.append(f"{pm}:manifest_split_field_disagrees")
        dev.append(c)
    if mislabelled:
        problems.append(f"{mislabelled}_test_case(s)_labelled_dev_were_dropped")
    return dev, problems


def load_manifest_dev(path: str = MANIFEST_PATH) -> tuple[list[dict], list[str]]:
    """Parse the manifest and return dev entries only; the full list goes out of scope here."""
    with open(path, encoding="utf-8") as fh:
        m = json.load(fh)
    if m.get("canonicalizer", {}).get("sha256") != CANON_SHA256:     # the bytes actually executed
        raise SplitViolation("benchmark/canon.py does not match the manifest's canonicalizer sha256")
    dev, problems = dev_entries(m)
    del m
    return dev, problems


def xml_dir_reader(xml_dir: str) -> Callable[[str], bytes]:
    """Reader of cached benchmark XML: ``<xml_dir>/<PMCID>.xml``.  The PMCID is validated first,
    so no path component can be smuggled in, and the file is capped at 20 MB."""
    def read(pmcid: str) -> bytes:
        pm = CANON.checked_pmcid(pmcid)
        if not is_dev(pm):
            raise SplitViolation("reader asked for a non-dev PMCID")
        p = os.path.join(xml_dir, pm + ".xml")
        with open(p, "rb") as fh:
            b = fh.read(20_000_001)
        if len(b) > 20_000_000:
            raise ValueError("XML over 20 MB")
        return b
    return read


def presentation_of(entry: dict, xml: bytes) -> str:
    """Rebuild the presentation from XML and check every hash on the way (raises on mismatch)."""
    if sha256_hex(xml) != entry["xml_sha256"]:
        raise ValueError(f"{entry['pmcid']}: XML sha256 mismatch")
    raw = CANON.canonicalize(xml).encode("utf-8")
    if sha256_hex(raw) != entry["canonical_text_sha256"]:
        raise ValueError(f"{entry['pmcid']}: canonical text sha256 mismatch")
    pres = entry["presentation"]
    CANON.checked_ranges(pres["ranges"], raw, "presentation")
    text = CANON.join_ranges(raw, pres["ranges"])
    if sha256_hex(text.encode("utf-8")) != pres["text_sha256"]:
        raise ValueError(f"{entry['pmcid']}: presentation sha256 mismatch")
    return text


def load_dev_cases(read_xml: Callable[[str], bytes], manifest_path: str = MANIFEST_PATH,
                   only: list[str] | None = None) -> list[DevCase]:
    """All dev cases (or the dev PMCIDs in ``only``), in manifest order.  ``read_xml`` is called
    for dev PMCIDs only.  A PMCID in ``only`` that is not dev raises SplitViolation."""
    if only is not None:
        for pm in only:
            if not is_dev(CANON.checked_pmcid(pm)):
                raise SplitViolation("a requested PMCID is not in the dev split")
    entries, _ = load_manifest_dev(manifest_path)
    out = []
    for e in entries:
        if only is not None and e["pmcid"] not in only:
            continue
        text = presentation_of(e, read_xml(e["pmcid"]))
        gt = e["ground_truth"]
        out.append(DevCase(e["pmcid"], text, sha256_hex(text.encode("utf-8")),
                           str(gt["suspect_drug"]), str(gt["adverse_event"])))
    return out


def load_dev_gold(manifest_path: str = MANIFEST_PATH) -> dict[str, DevGold]:
    """Gold category / total for dev cases only (the scorer's view)."""
    entries, _ = load_manifest_dev(manifest_path)
    out = {}
    for e in entries:
        gt = e["ground_truth"]
        tot = gt.get("naranjo_total")
        out[e["pmcid"]] = DevGold(e["pmcid"], gt["naranjo_category"], tot if type(tot) is int else None)
    return out


def redistributable_dev(manifest_path: str = MANIFEST_PATH) -> dict[str, bool]:
    """PMCID -> may the text (and so quotes from it) be redistributed?  Dev cases only."""
    entries, _ = load_manifest_dev(manifest_path)
    return {e["pmcid"]: e.get("text_redistributable") is True for e in entries}
