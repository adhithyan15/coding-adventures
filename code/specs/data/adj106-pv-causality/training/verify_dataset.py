"""verify_dataset.py -- re-check dataset files with no model and no network.

    python3 verify_dataset.py data/*.jsonl.gz [--xml-dir raw/epmc]

Per record: sha256 of the text; every fact's byte range equals its quote under the STRICT
check (``common.verify_span``: int offsets, not bool, 0 <= start < end <= len, non-empty
quote); every predicate/value/polarity in the closed vocabulary; item predicates only
``present``; ``not_reported`` never stored; link args point at drug / event facts; ids unique.

``llm_synth`` records (tier written from renderer prose, see llm_synth/ingest.py) are
additionally re-checked on the stored record alone by ``llm_synth/ls_checks.record_problems``:
provenance shape (renderer_model, prompt/spec/raw-output sha256), split bound to ``sha256(id)``,
no leakage words, every item quote classifies to its value, ``not_reported`` items never
mentioned, literals/age/sex consistent, gold recomputed from the facts.  With ``--llm-specs
specs.jsonl`` each record must also match its spec (hash, fact ids, predicates, values, polarity).

``real_naranjo`` records (any record with ``provenance.pmcid``, a ``real-`` id, or tier
``real_naranjo``) are additionally re-derived from the source when ``--xml-dir`` (a
directory of ``PMC<id>.xml``) is given:
  * the PMCID matches ``PMC[0-9]{1,10}`` *before* it is used in a path;
  * the XML has no ``<!ENTITY``, its sha256 equals the record, its ``<license>`` is cc by /
    cc by-sa and its date is before 2026-07-01;
  * ``canon_tables.canonicalize(xml)`` hashes to ``canonical_text_sha256`` and is the record's text;
  * every fact range is re-checked (strict) and the facts are recomputed from the XML by
    ``extract_real.extract_doc`` and must equal the stored facts exactly.
Without ``--xml-dir`` such records are listed in a WARN: they were NOT checked against the
source.  I/O errors fail the record, they do not abort the run.  Exit 1 on any failure.
"""

from __future__ import annotations

import gzip
import json
import sys
import zlib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent / "llm_synth"))
import ls_checks  # noqa: E402
from common import PMCID_RE, sha256_hex, verify_record, verify_span, xml_reject_reason  # noqa: E402

MAX_LINE = 8 * 1024 * 1024  # one record; the largest genuine record is ~0.2 MB
MAX_TOTAL = 512 * 1024 * 1024  # decompressed bytes per run (a gzip bomb stops here)


def is_real(r: dict) -> bool:
    prov = r.get("provenance") if isinstance(r.get("provenance"), dict) else {}
    return (r.get("tier") == "real_naranjo" or str(r.get("id", "")).startswith("real-")
            or prov.get("kind") == "real_report" or "pmcid" in prov or "canonical_text_sha256" in r)


def verify_source(r: dict, xml_dir: Path) -> list[str]:
    import canon_tables
    import extract_real as ex

    prov = r.get("provenance", {})
    pm = prov.get("pmcid")
    if not isinstance(pm, str) or not PMCID_RE.fullmatch(pm):
        return ["bad_pmcid"]
    try:
        xml = (xml_dir / f"{pm}.xml").read_bytes()
    except OSError as e:
        return [f"io:{e.__class__.__name__}"]
    why = xml_reject_reason(xml)
    if why:
        return [why]
    if sha256_hex(xml) != prov.get("xml_sha256"):
        return ["xml_sha256"]
    import xml.etree.ElementTree as ET
    try:
        text = canon_tables.canonicalize(xml)
        lic = __import__("canon").license_of(xml)
    except (ET.ParseError, RecursionError):
        return ["xml_parse_error"]
    if not ex.licence_ok(lic):
        return ["licence"]
    if not (prov.get("firstPublicationDate") or "9999") < ex.CUTOFF:
        return ["date_not_before_cutoff"]
    if text != r.get("text") or sha256_hex(text.encode()) != r.get("canonical_text_sha256", prov.get("canonical_text_sha256")):
        return ["canonical_text"]
    bad = []
    raw = text.encode()
    for f in r["facts"]:
        if not verify_span(raw, f.get("byte_start"), f.get("byte_end"), f.get("quote")):
            bad.append(f"canon_range:{f.get('predicate')}")
    # The core is recomputed: run the deterministic extractor again on the source XML and
    # require the stored facts to be exactly what it produces (same rows, items, values, bytes).
    import collections

    again = ex.extract_doc(pm, xml, {k: prov.get(k) for k in ("firstPublicationDate", "pubType", "title", "doi", "journal")},
                           collections.Counter())
    if again is None:
        bad.append("not_reproducible")
    elif again["facts"] != r["facts"]:
        bad.append("facts_differ_from_recomputation")
    elif again != r:
        # Facts match, so something else was edited: the id, the split (moving a document
        # into or out of test) or meta (stated totals).  These are functions of the PMCID
        # and the source XML, so the whole record must recompute.  Limit: doi, title,
        # journal and pubType come from Europe PMC search metadata, not the XML, and are
        # fed back in from the record itself above, so they are not bound here.
        bad.append("record_differs_from_recomputation:" + ",".join(sorted(
            k for k in set(again) | set(r) if again.get(k) != r.get(k))))
    return bad


def verify_against_spec(r: dict, spec: dict | None) -> list[str]:
    """A ``llm_synth`` record must be exactly what its spec asked for (hash, fact list, labels)."""
    import make_specs

    if spec is None:
        return ["no_spec_for_record"]
    stored = spec.get("spec_sha256")
    if make_specs.spec_hash(spec) != stored or r.get("provenance", {}).get("spec_sha256") != stored:
        return ["spec_sha256"]
    want = [(f["id"], f["predicate"], f["polarity"], f["value"], f.get("attrs"), f.get("args")) for f in spec["facts"]]
    have = [(f["id"], f["predicate"], f["polarity"], f["value"], f.get("attrs"), f.get("args")) for f in r["facts"]]
    out = [] if want == have else ["facts_differ_from_spec"]
    # The record's own meta drives the silence / literal / patient checks in ls_checks, so it
    # must be the spec's, not whatever a hand-edited record claims.
    meta, prov = r.get("meta", {}), r.get("provenance", {})
    if prov.get("spec_id") != spec.get("spec_id") or r.get("id") != spec.get("spec_id"):
        out.append("spec_id_not_bound")
    for k in ("not_reported", "patient", "bucket"):
        if meta.get(k) != spec.get(k):
            out.append(f"meta_{k}_differs_from_spec")
    want_must = {f["id"]: f["must_contain"] for f in spec["facts"] if "must_contain" in f}
    if meta.get("must_contain") != want_must:
        out.append("meta_must_contain_differs_from_spec")
    return out


def check_record(r: dict, xml_dir: Path | None, specs: dict[str, dict] | None = None) -> tuple[list[str], bool]:
    """Returns (problems, was_real_but_unchecked)."""
    try:
        p = verify_record(r)
        unchecked = False
        # Run the llm_synth checks on anything that looks like one, whatever its stated tier,
        # so relabelling an ls- record as "template" does not skip them.
        rid, gen = r.get("id"), (r.get("provenance") or {}).get("generator")
        if r.get("tier") == "llm_synth" or (type(rid) is str and rid.startswith("ls-")) or gen == "llm_synth/ingest.py":
            p += ls_checks.record_problems(r)
            if specs is not None:
                p += verify_against_spec(r, specs.get(r.get("id")))
        if is_real(r):
            if xml_dir is None:
                unchecked = True
            else:
                p += verify_source(r, xml_dir)
        return p, unchecked
    except (KeyError, TypeError, AttributeError, ValueError, OSError) as e:
        return [f"malformed:{e.__class__.__name__}"], False


def open_text(path: str):
    return gzip.open(path, "rt", encoding="utf-8") if path.endswith(".gz") else open(path, encoding="utf-8")


def main(argv: list[str]) -> int:
    args = list(argv)
    xml_dir = None
    if "--xml-dir" in args:
        i = args.index("--xml-dir")
        xml_dir = Path(args[i + 1])
        del args[i:i + 2]
    specs = None
    if "--llm-specs" in args:
        i = args.index("--llm-specs")
        specs = {}
        for ln in Path(args[i + 1]).read_text(encoding="utf-8").splitlines():
            if ln.strip():
                sp = json.loads(ln)
                specs[sp["spec_id"]] = sp
        del args[i:i + 2]
    bad = n = nreal = unchecked = total = 0
    real_ids: set[str] = set()
    for path in args:
        try:
            fh = open_text(path)
        except OSError as e:
            bad += 1
            print(path, [f"io:{e.__class__.__name__}"])
            continue
        with fh:
            while True:
                try:
                    ln = fh.readline(MAX_LINE + 1)
                except (OSError, EOFError, UnicodeDecodeError, zlib.error) as e:
                    bad += 1
                    print(path, [f"read_error:{e.__class__.__name__}"])
                    break
                if not ln:
                    break
                total += len(ln)
                if total > MAX_TOTAL:
                    bad += 1
                    print(path, ["total_size_limit"])
                    return 1
                if len(ln) > MAX_LINE:
                    bad += 1
                    print(path, ["line_too_long"])
                    break  # the rest of the file cannot be framed reliably
                if not ln.strip():
                    continue
                n += 1
                try:
                    r = json.loads(ln)
                except (json.JSONDecodeError, RecursionError):  # deep nesting fails the line
                    bad += 1
                    print(f"{path}:{n}", ["json"])
                    continue
                if not isinstance(r, dict):
                    bad += 1
                    print(f"{path}:{n}", ["not_an_object"])
                    continue
                p, unc = check_record(r, xml_dir, specs)
                nreal += is_real(r)
                if str(r.get("id", "")).startswith("real-"):
                    real_ids.add(r["id"])
                unchecked += unc
                if p:
                    bad += 1
                    print(repr(r.get("id")), p)  # repr: a tampered id cannot emit terminal escapes
    manifest = Path(__file__).resolve().parent / "data" / "real_naranjo_stats.json"
    if any(Path(p).name == "real_naranjo.jsonl.gz" for p in args):
        # Checked even when no real record was seen (all deleted) and when the stats file
        # is missing: either way the real tier is not what was committed.
        try:
            expected = set(json.loads(manifest.read_text()).get("ids", []))
        except (OSError, ValueError, AttributeError):
            expected = None
        if expected is None:
            bad += 1
            print("real ids: data/real_naranjo_stats.json missing or unreadable")
        elif real_ids != expected:  # a real record cannot silently disappear, appear or be renamed
            bad += 1
            print("real ids differ from data/real_naranjo_stats.json:", sorted(real_ids ^ expected)[:5])
    if unchecked:
        print(f"WARN: {unchecked} real_naranjo record(s) were NOT checked against the source XML (pass --xml-dir)",
              file=sys.stderr)
    print(f"{n} examples ({nreal} real; {nreal - unchecked} checked against source), {bad} failing")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
