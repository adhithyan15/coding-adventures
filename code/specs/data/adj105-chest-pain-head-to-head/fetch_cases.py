#!/usr/bin/env python3
"""fetch_cases.py -- collect, fetch and verify the ADJ105 chest-pain case reports.

Why this file exists
--------------------
ADJ105 compares a small model + the ADJ rule engine against a frontier LLM on
*real published* chest-pain cases the models cannot have seen.  "Cannot have
seen" is only an argument if the data is pinned: this script pins it.

Three sub-commands, all standard-library only, all polite to the server
(<= 2 requests/second, exponential back-off, generic User-Agent):

    search   Run the Europe PMC queries below and write ``candidates.json``
             (PMCID, DOI, first-publication date, journal, licence, title).
    fetch    Download the full-text XML of every candidate into a cache
             directory and write ``xml_hashes.json`` (PMCID -> sha256 of the
             exact bytes received).
    verify   Re-download every case in MANIFEST.json and check that the XML
             sha256 matches, that the canonical text (see ``canon.py``) matches
             its recorded sha256, and that every recorded byte range still
             yields the recorded text.  This is how the ND / unknown-licence
             cases, whose text we do NOT redistribute, remain auditable.

Contamination argument in one paragraph
---------------------------------------
Only records whose *first publication date* is on or after CUTOFF are
collected.  Europe PMC's ``FIRST_PDATE`` is the date the record first became
public, so a later edit cannot smuggle an old paper in.  CUTOFF is chosen to be
later than the stated training cut-off of the frontier models under test
(assumption recorded in the README; this agent's own knowledge cut-off is June
2026).  A case first public after the cut-off cannot be in pre-training data.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
BASE = "https://www.ebi.ac.uk/europepmc/webservices/rest"
USER_AGENT = "Mozilla/5.0 (compatible; case-benchmark-fetcher/1.0)"
CUTOFF = "2026-07-01"  # first-publication date must be >= this
MIN_INTERVAL = 0.55  # seconds between requests => < 2 requests/second
MAX_RESPONSE = 64 * 2**20  # one JATS article is ~0.1-2 MB; refuse anything absurd

# A PMCID goes into a URL path and a cache filename, so it must be exactly
# "PMC" + digits: no "/", no "..", nothing an API response or a hand-edited
# JSON file could use to point the request or the write somewhere else.
PMCID_RE = re.compile(r"PMC[0-9]{1,10}")


def checked_pmcid(pmcid: object) -> str:
    """Return *pmcid* unchanged if it is a well-formed PMCID, else raise."""
    if not isinstance(pmcid, str) or not PMCID_RE.fullmatch(pmcid):
        raise ValueError(f"malformed PMCID: {pmcid!r}")
    return pmcid

# --------------------------------------------------------------------------
# Search strategy.  Each clause is ANDed with: open access, case report,
# first published >= CUTOFF.  The union of the clauses is the candidate pool.
# The mix is deliberately wider than ACS: differential diagnoses are included
# so the benchmark contains realistic ACS-negative cases.
# --------------------------------------------------------------------------
CLAUSES = [
    '(TITLE_ABS:"chest pain" OR TITLE_ABS:"chest discomfort" OR TITLE_ABS:"chest tightness")',
    '(TITLE_ABS:"myocardial infarction" OR TITLE_ABS:"acute coronary" OR TITLE_ABS:"STEMI"'
    ' OR TITLE_ABS:"NSTEMI" OR TITLE_ABS:"unstable angina" OR TITLE_ABS:"MINOCA"'
    ' OR TITLE_ABS:"Wellens" OR TITLE_ABS:"troponin")',
    '(TITLE_ABS:"aortic dissection" OR TITLE_ABS:"pulmonary embolism" OR TITLE_ABS:"pericarditis"'
    ' OR TITLE_ABS:"myocarditis" OR TITLE_ABS:"Takotsubo" OR TITLE_ABS:"stress cardiomyopathy"'
    ' OR TITLE_ABS:"coronary artery dissection" OR TITLE_ABS:"SCAD" OR TITLE_ABS:"vasospasm"'
    ' OR TITLE_ABS:"Prinzmetal" OR TITLE_ABS:"pneumothorax" OR TITLE_ABS:"esophageal rupture"'
    ' OR TITLE_ABS:"Boerhaave" OR TITLE_ABS:"pneumomediastinum")',
    '(TITLE_ABS:"epigastric pain" OR TITLE_ABS:"dyspnea" OR TITLE_ABS:"dyspnoea"'
    ' OR TITLE_ABS:"shortness of breath" OR TITLE_ABS:"angina" OR TITLE_ABS:"coronary")',
    '(TITLE_ABS:"ST-segment elevation" OR TITLE_ABS:"ST elevation" OR TITLE_ABS:"electrocardiogram"'
    ' OR TITLE_ABS:"emergency department" OR TITLE_ABS:"thoracic pain" OR TITLE_ABS:"syncope")',
]
TRAIN_START, TRAIN_END = "2015-01-01", "2026-06-30"  # training pool window (disjoint in time)


def common(start: str, end: str) -> str:
    """Filter shared by the benchmark pool and the training pool; only dates differ."""
    return (
        'OPEN_ACCESS:y AND (PUB_TYPE:"Case Reports" OR TITLE_ABS:"case report")'
        f" AND FIRST_PDATE:[{start} TO {end}]"
    )

_last_request = 0.0
_lock = threading.Lock()  # serialises the *start* of requests, not their duration


def http_get(url: str, retries: int = 12) -> bytes:
    """GET with rate limiting and exponential back-off."""
    global _last_request
    delay = 1.0
    for attempt in range(retries):
        with _lock:  # global pacing: request starts are >= MIN_INTERVAL apart across all threads
            wait = MIN_INTERVAL - (time.monotonic() - _last_request)
            if wait > 0:
                time.sleep(wait)
            _last_request = time.monotonic()
        try:
            req = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
            with urllib.request.urlopen(req, timeout=60) as resp:
                body = resp.read(MAX_RESPONSE + 1)  # bounded: never buffer more
                if len(body) > MAX_RESPONSE:
                    raise ValueError(f"response over {MAX_RESPONSE} bytes: {url}")
                return body
        except urllib.error.HTTPError as e:
            if e.code == 404:
                raise
            err = e
        except (urllib.error.URLError, TimeoutError, ConnectionError) as e:
            err = e
        print(f"  retry {attempt + 1}/{retries} after {err}", file=sys.stderr)
        time.sleep(delay)
        delay = min(delay * 2, 60.0)
    raise RuntimeError(f"giving up on {url}")


def sha256(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def search_all(clause: str, start: str, end: str, max_records: int = 10**9) -> list[dict]:
    """Page through one query with cursorMark; returns Europe PMC 'core' records."""
    out, cursor = [], "*"
    query = f"({clause}) AND {common(start, end)}"
    while True:
        params = {
            "query": query, "format": "json", "pageSize": "100",
            "resultType": "core", "cursorMark": cursor,
        }
        url = f"{BASE}/search?" + urllib.parse.urlencode(params)
        data = json.loads(http_get(url))
        out.extend(data["resultList"]["result"])
        if len(out) >= max_records:
            return out
        nxt = data.get("nextCursorMark")
        if not nxt or nxt == cursor or not data["resultList"]["result"]:
            return out
        print(f"    {len(out)} records so far", file=sys.stderr, flush=True)
        cursor = nxt


def cmd_search(args: argparse.Namespace) -> None:
    pool: dict[str, dict] = {}
    for i, clause in enumerate(CLAUSES):
        recs = search_all(clause, args.start, args.end, args.max_per_clause)
        print(f"clause {i}: {len(recs)} records")
        for r in recs:
            pmcid = r.get("pmcid")
            if not pmcid:
                continue
            checked_pmcid(pmcid)  # reject at ingest, before it reaches any file
            first = r.get("firstPublicationDate", "")
            if not (args.start <= first <= args.end):
                continue
            e = pool.setdefault(pmcid, {
                "pmcid": pmcid, "doi": r.get("doi"), "pmid": r.get("pmid"),
                "first_publication_date": first, "journal": r.get("journalInfo", {})
                .get("journal", {}).get("title") or r.get("journalTitle"),
                "license": r.get("license"), "title": r.get("title"),
                "abstract": r.get("abstractText"), "clauses": [],
            })
            e["clauses"].append(i)
    cands = sorted(pool.values(), key=lambda e: e["pmcid"])
    Path(args.out).write_text(json.dumps(cands, indent=1, ensure_ascii=False) + "\n")
    print(f"{len(cands)} unique candidates -> {args.out}")


def fetch_xml(pmcid: str) -> bytes:
    return http_get(f"{BASE}/{checked_pmcid(pmcid)}/fullTextXML")


def cmd_fetch(args: argparse.Namespace) -> None:
    cands = json.loads(Path(args.candidates).read_text())
    cache = Path(args.cache)
    cache.mkdir(parents=True, exist_ok=True)
    hashes_path = Path(args.hashes)
    hashes = json.loads(hashes_path.read_text()) if hashes_path.exists() else {}
    todo = [
        checked_pmcid(c["pmcid"]) for c in cands
        if not (c["pmcid"] in hashes and (cache / f"{c['pmcid']}.xml").exists())
    ]

    def one(pm: str) -> tuple[str, bytes | None]:
        try:
            return pm, fetch_xml(pm)
        except (urllib.error.HTTPError, RuntimeError):
            # 404, or the server kept answering 5xx/timeouts after every retry: either way
            # no full text could be retrieved. Recorded as null, so the candidate is simply
            # not screened; a later run with a healthy server can delete the null and retry.
            return pm, None

    # The server is slow (10-20 s per full text), so a few requests are in flight at once;
    # pacing in http_get() keeps the *rate* far below 2 requests/second regardless.
    from concurrent.futures import ThreadPoolExecutor

    with ThreadPoolExecutor(max_workers=args.workers) as pool:
        for n, (pm, body) in enumerate(pool.map(one, todo)):
            if body is None:
                hashes[pm] = None
            else:
                (cache / f"{pm}.xml").write_bytes(body)
                hashes[pm] = sha256(body)
            if n % 20 == 0:
                print(f"  fetched {n}/{len(todo)}", flush=True)
                hashes_path.write_text(json.dumps(hashes, indent=1, sort_keys=True) + "\n")
            if sum(x.stat().st_size for x in cache.glob("*.xml")) > args.max_bytes:
                print("disk budget reached; stopping early", flush=True)
                pool.shutdown(wait=False, cancel_futures=True)
                break
    hashes_path.write_text(json.dumps(hashes, indent=1, sort_keys=True) + "\n")
    print(f"{sum(1 for v in hashes.values() if v)} XML files cached")


def cmd_verify(args: argparse.Namespace) -> None:
    """Re-fetch every manifest case and check hashes + byte ranges."""
    sys.path.insert(0, str(HERE))
    import canon  # local module; see canon.py

    manifest = json.loads(Path(args.manifest).read_text())
    bad = 0
    cases = [c for c in manifest["cases"] if not args.only or c["pmcid"] in args.only]
    for case in cases:
        pm = case["pmcid"]
        xml = fetch_xml(pm)
        ok_xml = sha256(xml) == case["xml_sha256"]
        text = canon.canonicalize(xml)
        raw = text.encode("utf-8")
        ok_txt = sha256(raw) == case["canonical_text_sha256"]
        ok_rng = ok_txt
        if ok_txt:
            fields = [case["presentation"]["ranges"]]
            fields += [g["ranges"] for g in case["ground_truth"]["citations"].values()]
            for rngs in fields:
                for a, b in rngs:
                    ok_rng &= 0 <= a < b <= len(raw)
            joined = canon.join_ranges(raw, case["presentation"]["ranges"])
            ok_rng &= sha256(joined.encode("utf-8")) == case["presentation"]["text_sha256"]
        status = "OK " if (ok_xml and ok_txt and ok_rng) else "BAD"
        if status == "BAD":
            bad += 1
        print(f"{status} {pm} xml={ok_xml} canon={ok_txt} ranges={ok_rng}")
    print(f"{len(cases) - bad}/{len(cases)} verified")
    sys.exit(1 if bad else 0)


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("search")
    s.add_argument("--out", default="candidates.json")
    s.add_argument("--start", default=CUTOFF, help="first-publication date >=")
    s.add_argument("--end", default="2026-12-31", help="first-publication date <=")
    s.add_argument("--max-per-clause", type=int, default=10**9)
    s.set_defaults(fn=cmd_search)
    f = sub.add_parser("fetch")
    f.add_argument("--candidates", default="candidates.json")
    f.add_argument("--cache", required=True)
    f.add_argument("--hashes", default="xml_hashes.json")
    f.add_argument("--workers", type=int, default=6)
    f.add_argument(
        "--max-bytes", type=int, default=20 * 2**30, help="stop once the cache exceeds this"
    )
    f.set_defaults(fn=cmd_fetch)
    v = sub.add_parser("verify")
    v.add_argument("--manifest", default=str(HERE / "MANIFEST.json"))
    v.add_argument("--only", nargs="*", help="verify just these PMCIDs")
    v.set_defaults(fn=cmd_verify)
    args = ap.parse_args()
    args.fn(args)


if __name__ == "__main__":
    main()
