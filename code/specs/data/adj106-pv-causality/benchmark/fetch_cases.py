#!/usr/bin/env python3
"""fetch_cases.py -- collect, fetch and verify the ADJ106 pharmacovigilance case reports.

Adapted from ADJ105 phase 0 (code/specs/data/adj105-chest-pain-head-to-head/fetch_cases.py),
same design, new queries.

Why this file exists
--------------------
ADJ106 asks whether a model can judge *drug -> adverse event causality* for a
real published case narrative, scored against the **authors' own** published
Naranjo score / category (and WHO-UMC category where stated).  "The model cannot
have seen the paper" is only an argument if the data is pinned: this script pins it.

Sub-commands, all standard-library only, all polite to the server
(<= 2 requests/second, exponential back-off, generic User-Agent):

    counts   Run each query below and print/record Europe PMC's hit count.
    search   Run the queries and write ``candidates.json`` (PMCID, DOI,
             first-publication date, journal, licence, title, abstract).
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
public, so a later edit cannot smuggle an old paper in.  CUTOFF is later than
the stated training cut-off of the models under test (assumption recorded in
the README).  A case first public after the cut-off cannot be in pre-training
data.  (Preprints or conference abstracts of the same case could pre-date it;
see README limitations.)
"""

from __future__ import annotations

import argparse
import hashlib
import http.client
import json
import re
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

import canon  # noqa: E402

HERE = Path(__file__).resolve().parent
BASE = "https://www.ebi.ac.uk/europepmc/webservices/rest"
USER_AGENT = "Mozilla/5.0 (compatible; case-benchmark-fetcher/1.0)"
CUTOFF = "2026-07-01"  # first-publication date must be >= this
MIN_INTERVAL = 0.55  # seconds between requests => < 2 requests/second
MAX_RESPONSE = 64 * 2**20  # one JATS article is ~0.1-2 MB; refuse anything absurd
MAX_SEARCH_RESPONSE = 32 * 2**20

# A PMCID goes into a URL path and a cache filename, so it must be exactly
# "PMC" + digits: no "/", no "..", nothing an API response or a hand-edited
# JSON file could use to point the request or the write somewhere else.  The
# check lives in canon.py so that curate.py and leakage_audit.py share it.
PMCID_RE = canon.PMCID_RE
checked_pmcid = canon.checked_pmcid

# --------------------------------------------------------------------------
# Search strategy.  Two causality-assessment clauses; each is ANDed with: open
# access, case report, first published >= CUTOFF.  The union is the candidate
# pool.  "Naranjo" also matches authors called Naranjo and reference lists; the
# deterministic screen in curate.py therefore requires the word in the BODY text.
# --------------------------------------------------------------------------
CLAUSES = {
    "naranjo": "Naranjo",
    "who_umc": '("WHO-UMC" OR "WHO UMC" OR "Uppsala Monitoring Centre")',
}


def common(start: str, end: str) -> str:
    """Filter shared by every query: open access + a first-publication window.

    ADJ105 also put "case report" into the query.  Here the case-report test is applied
    *afterwards* and recorded per candidate (``case_report_flag``), because the pool of
    Naranjo-scored open-access case reports after the cut-off is small and Europe PMC's
    PUB_TYPE label is applied inconsistently (many genuine single-patient reports lack it).
    The deterministic screen in curate.py then decides what is a single-patient narrative.
    """
    return f"OPEN_ACCESS:y AND FIRST_PDATE:[{start} TO {end}]"


CASE_REPORT_RE = re.compile(r"case report|case series|we report|we describe|we present|a case of", re.I)



def _allowed_host(url: str) -> bool:
    """True only for https URLs on ebi.ac.uk or one of its subdomains."""
    u = urllib.parse.urlsplit(url)
    host = (u.hostname or "").lower()
    return u.scheme == "https" and (host == "ebi.ac.uk" or host.endswith(".ebi.ac.uk"))


class _EbiOnlyRedirects(urllib.request.HTTPRedirectHandler):
    """Follow redirects only to https hosts under ebi.ac.uk (no open redirect to elsewhere)."""

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        if not _allowed_host(urllib.parse.urljoin(req.full_url, newurl)):
            raise urllib.error.HTTPError(req.full_url, code, f"redirect to disallowed URL {newurl!r}", headers, fp)
        return super().redirect_request(req, fp, code, msg, headers, newurl)


_OPENER = urllib.request.build_opener(_EbiOnlyRedirects)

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
            with _OPENER.open(req, timeout=60) as resp:
                body = resp.read(MAX_RESPONSE + 1)  # bounded: never buffer more
                if len(body) > MAX_RESPONSE:
                    raise ValueError(f"response over {MAX_RESPONSE} bytes: {url}")
                return body
        except urllib.error.HTTPError as e:
            if e.code == 404:
                raise
            err = e
        except (urllib.error.URLError, TimeoutError, ConnectionError, http.client.HTTPException,
                OSError) as e:  # IncompleteRead etc. are retried, not fatal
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
    counts: dict[str, int] = {}
    for i, clause in CLAUSES.items():
        recs = search_all(CLAUSES[i], args.start, args.end, args.max_per_clause)
        counts[i] = len(recs)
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
                "pub_types": (r.get("pubTypeList") or {}).get("pubType", []),
                "case_report_flag": bool(
                    "Case Reports" in ((r.get("pubTypeList") or {}).get("pubType", []))
                    or CASE_REPORT_RE.search((r.get("title") or "") + " " + (r.get("abstractText") or ""))),
            })
            e["clauses"].append(i)
    cands = sorted(pool.values(), key=lambda e: e["pmcid"])
    Path(args.out).write_text(json.dumps(cands, indent=1, ensure_ascii=False) + "\n")
    print(f"{len(cands)} unique candidates -> {args.out}")
    print(json.dumps({"per_clause_records": counts, "unique_with_pmcid": len(cands)}))


def cmd_counts(args: argparse.Namespace) -> None:
    """Hit counts straight from Europe PMC (one cheap request per query)."""
    out = {}
    for name, clause in CLAUSES.items():
        cr = '(PUB_TYPE:"Case Reports" OR TITLE_ABS:"case report")'
        for label, extra in (("oa_case_report_label", f"{common(args.start, args.end)} AND {cr}"),
                             ("oa_any_type", common(args.start, args.end)),
                             ("any_access", f"FIRST_PDATE:[{args.start} TO {args.end}]")):
            q = f"({clause}) AND {extra}"
            params = {"query": q, "format": "json", "pageSize": "1"}
            data = json.loads(http_get(f"{BASE}/search?" + urllib.parse.urlencode(params)))
            out[f"{name}/{label}"] = {"query": q, "hitCount": data["hitCount"]}
    print(json.dumps(out, indent=1))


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
            body = fetch_xml(pm)
            canon.reject_entities(body)  # a hostile DTD is never written to the cache
            return pm, body
        except (urllib.error.HTTPError, RuntimeError, ValueError):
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


def _check_case(case: dict, args: argparse.Namespace) -> tuple[bool, bool, bool]:
    """All checks for one manifest entry; raises on any malformed field (caller prints BAD)."""
    pm = checked_pmcid(case["pmcid"])
    # --xml-dir re-checks against a local cache instead of the network (offline mode)
    xml = (Path(args.xml_dir) / f"{pm}.xml").read_bytes() if args.xml_dir else fetch_xml(pm)
    ok_xml = sha256(xml) == case["xml_sha256"]
    raw = canon.canonicalize(xml).encode("utf-8")  # raises UnparseableDocument on hostile input
    ok_txt = sha256(raw) == case["canonical_text_sha256"]
    ok_rng = ok_txt
    if ok_txt:
        # Validate EVERY range strictly before joining anything: a vacuous entry (empty list,
        # bool/float offsets, split UTF-8) must never verify just because sha256("") matches.
        pres = case["presentation"]
        canon.checked_ranges(pres["ranges"], raw, "presentation")
        cites = case["ground_truth"]["citations"]
        if not isinstance(cites, dict) or "naranjo" not in cites:
            raise ValueError("ground_truth.citations must contain a 'naranjo' citation")
        for name, g in cites.items():
            canon.checked_ranges(g["ranges"], raw, f"citation {name}")
        ok_rng &= sha256(canon.join_ranges(raw, pres["ranges"]).encode("utf-8")) == pres["text_sha256"]
        # every ground-truth citation must also still yield its recorded text hash
        for g in cites.values():
            ok_rng &= sha256(canon.join_ranges(raw, g["ranges"]).encode("utf-8")) == g["text_sha256"]
    return ok_xml, ok_txt, ok_rng


def cmd_verify(args: argparse.Namespace) -> None:
    """Re-fetch every manifest case and check hashes + byte ranges (strictly)."""
    manifest = json.loads(Path(args.manifest).read_text())
    bad = ok = 0
    # the manifest is only meaningful relative to the canonicalizer that produced it
    want = manifest.get("canonicalizer", {}).get("sha256")
    have = sha256((HERE / "canon.py").read_bytes())
    if want != have:
        bad += 1
        print(f"BAD manifest canonicalizer sha256 {want!r} != canon.py {have!r}")
    cases = [c for c in manifest["cases"] if not args.only or (isinstance(c, dict) and c.get("pmcid") in args.only)]
    for case in cases:
        label = case.get("pmcid") if isinstance(case, dict) else repr(case)
        try:
            ok_xml, ok_txt, ok_rng = _check_case(case, args)
            status = "OK " if (ok_xml and ok_txt and ok_rng) else "BAD"
            detail = f"xml={ok_xml} canon={ok_txt} ranges={ok_rng}"
        except (ValueError, KeyError, TypeError, AttributeError, OSError, RecursionError,
                UnicodeError, urllib.error.URLError) as e:  # malformed entry: report, keep going
            status, detail = "BAD", f"{type(e).__name__}: {str(e)[:120]}"
        if status == "BAD":
            bad += 1
        else:
            ok += 1
        print(f"{status} {label} {detail}")
    print(f"{ok}/{len(cases)} verified" + ("" if want == have else " (canonicalizer hash mismatch)"))
    sys.exit(1 if bad else 0)


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    c = sub.add_parser("counts")
    c.add_argument("--start", default=CUTOFF)
    c.add_argument("--end", default="2026-12-31")
    c.set_defaults(fn=cmd_counts)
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
    v.add_argument("--xml-dir", help="check against cached <PMCID>.xml files instead of re-downloading")
    v.set_defaults(fn=cmd_verify)
    args = ap.parse_args()
    args.fn(args)


if __name__ == "__main__":
    main()
