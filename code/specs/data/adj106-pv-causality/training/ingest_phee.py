"""ingest_phee.py -- convert PHEE (human-annotated PubMed case-report sentences) to ADJ106 facts.

    python3 ingest_phee.py --raw raw/phee --out data

Input : ``raw/phee/{train,validation,test}.jsonl`` from huggingface.co/datasets/mneb/phee
        (MIT on HF; upstream github.com/ZhaoyueSun/PHEE is MIT, Copyright (c) 2025 Sun Zhaoyue).
Output: ``data/phee_<split>.jsonl.gz`` + ``data/phee_stats.json`` (counts, unmapped-role log,
        sha256 of every input file).

PHEE offsets are *character* offsets into ``input`` (half-open).  Our spans are UTF-8
*byte* offsets, so every span is converted and then re-checked with the strict
``verify_span`` against the encoded text; a record with any failing span is dropped and
counted, never repaired.

Role mapping (anything not listed is *logged* in ``unmapped``, never silently dropped):

    adverse event / Treatment.Drug      -> drug_mention  value=suspect
    adverse event / Combination.Drug    -> drug_mention  value=concomitant
    adverse event / Effect              -> ae_mention
    adverse event trigger               -> drug_ae_link  (span = trigger; args = the event's drugs + effects)
    potential therapeutic event / Treatment.Drug, Combination.Drug -> drug_mention value=therapeutic
    Subject.Age / Subject.Gender        -> subject_age / subject_sex
    Subject.Disorder                    -> subject_disorder  role=subject
    Treatment.Disorder                  -> subject_disorder  role=indication
    Treatment.Dosage / Treatment.Freq   -> dose  aspect=amount / frequency
    Treatment.Route / Treatment.Duration-> route / duration
    Treatment.Time_elapsed              -> time_to_onset
    unmapped: Subject.Race, Subject.Population, the wrappers Subject and Treatment (a span
    that merely encloses the finer roles), potential-therapeutic Effect and trigger.

PHEE annotates only asserted content and has no negation or Naranjo-item labels, so every
fact here is ``present`` and no item predicate (dechallenge, ...) appears in this tier.
"""

from __future__ import annotations

import argparse
import collections
import gzip
import json
import re
from pathlib import Path

from common import DataError, char_to_byte_offsets, dumps, sha256_hex, verify_record, verify_span

AE, PTE = "adverse event", "potential therapeutic event"

ROLE_MAP: dict[tuple[str, str], tuple[str, str | None, dict | None]] = {
    # (event label or "*", role) -> (predicate, value, attrs)
    (AE, "Treatment.Drug"): ("drug_mention", "suspect", None),
    (AE, "Combination.Drug"): ("drug_mention", "concomitant", None),
    (AE, "Effect"): ("ae_mention", None, None),
    (PTE, "Treatment.Drug"): ("drug_mention", "therapeutic", None),
    (PTE, "Combination.Drug"): ("drug_mention", "therapeutic", None),
    ("*", "Subject.Age"): ("subject_age", None, None),
    ("*", "Subject.Gender"): ("subject_sex", None, None),
    ("*", "Subject.Disorder"): ("subject_disorder", None, {"role": "subject"}),
    ("*", "Treatment.Disorder"): ("subject_disorder", None, {"role": "indication"}),
    ("*", "Treatment.Dosage"): ("dose", None, {"aspect": "amount"}),
    ("*", "Treatment.Freq"): ("dose", None, {"aspect": "frequency"}),
    ("*", "Treatment.Route"): ("route", None, None),
    ("*", "Treatment.Duration"): ("duration", None, None),
    ("*", "Treatment.Time_elapsed"): ("time_to_onset", None, None),
}
UNMAPPED_NOTE = {
    "Subject.Race": "no race predicate in the closed vocabulary",
    "Subject.Population": "no population-count predicate",
    "Subject": "structural wrapper around finer Subject.* roles",
    "Treatment": "structural wrapper around finer Treatment.* roles",
    f"{PTE}/Effect": "a therapeutic effect is not an adverse event",
    f"{PTE}/trigger": "a therapeutic-event trigger is not a drug->harm link",
}

# Cue families for the "how often do Naranjo-item cues even appear" count.  Deliberately
# crude keyword regexes: they measure whether the *text* ever talks about the item, which
# bounds what any extractor trained on PHEE-like text could learn about it.
CUES = {
    "dechallenge": r"discontinu|withdr[ae]w|withdrawal of|stopp(?:ed|ing) (?:the )?(?:drug|treatment|therapy|medication)|cessation|ceas(?:ed|ing)",
    "dechallenge_outcome": r"resolv|improv|recover|disappear|subsid|remitt",
    "rechallenge": r"re-?challenge|re-?introduc|re-?administ|re-?expos|re-?start|resum(?:ed|ption)|re-?institut",
    "recurrence": r"recurr|reappear|relaps",
    "placebo": r"placebo",
    "drug_level": r"(?:serum|plasma|blood|trough|peak)\s+(?:drug\s+)?(?:level|concentration)|toxic (?:level|concentration)|supratherapeutic",
    "dose_response": r"dose[- ]dependent|dose[- ]related|dose (?:reduction|increase|decrease)|(?:reduc|increas|decreas)(?:ed|ing|tion of) (?:the )?dos",
    "alternative_cause": r"other causes?|alternative (?:cause|explanation|etiolog)|ruled out|excluded|differential diagnosis|underlying (?:disease|condition)",
    "causality_scale": r"naranjo|who-umc|causality|probab(?:le|ly) (?:related|caused)|possibl[ey] (?:related|caused)|temporal(?:ly)? (?:relationship|associat)",
    "previous_reaction": r"previous(?:ly)? (?:episode|reaction|exposure)|history of (?:similar|previous)|prior (?:episode|reaction)",
}
CUE_RE = {k: re.compile(v, re.I) for k, v in CUES.items()}


def convert_record(rec: dict, split: str, idx: int, log: collections.Counter) -> dict | None:
    text = rec["input"]
    raw = text.encode("utf-8")
    events = rec["output"].get("events", {})
    # Collect every (kind, char start, char end, text, ...) first, convert offsets in one pass.
    spans: list[tuple[int, int]] = []
    pending: list[dict] = []  # facts awaiting byte offsets, with char span index
    index: dict[tuple, int] = {}  # dedupe key -> position in pending
    links: list[dict] = []

    def add(pred: str, value, attrs, a: dict, ev: int) -> int | None:
        if a["text"] != text[a["start"]:a["end"]]:
            log["char_span_text_mismatch"] += 1
            return None
        key = (pred, value, tuple(sorted((attrs or {}).items())), a["start"], a["end"])
        if key in index:
            pending[index[key]]["events"].append(ev)
            return index[key]
        spans.append((a["start"], a["end"]))
        pending.append({"predicate": pred, "value": value, "attrs": attrs, "quote": a["text"], "events": [ev]})
        index[key] = len(pending) - 1
        return index[key]

    ev_no = 0
    for label, lst in events.items():
        for e in lst:
            ev_no += 1
            drugs, effects = [], []
            roles_seen = set()
            for a in e["arguments"]:
                role = a["role"]
                roles_seen.add(role)
                m = ROLE_MAP.get((label, role)) or ROLE_MAP.get(("*", role))
                if m is None:
                    key = role if role in UNMAPPED_NOTE else f"{label}/{role}"
                    log[f"unmapped:{key}"] += 1
                    if label == PTE and role == "Effect":
                        log[f"unmapped:{PTE}/Effect"] += 0
                    continue
                pred, value, attrs = m
                i = add(pred, value, attrs, a, ev_no)
                if i is None:
                    continue
                if pred == "drug_mention" and value == "suspect":
                    drugs.append(i)
                if pred == "ae_mention":
                    effects.append(i)
            if "Treatment" in roles_seen and "Treatment.Drug" not in roles_seen:
                log["event_with_Treatment_but_no_Treatment.Drug"] += 1
            if label == AE:
                if drugs and effects:
                    links.append({"trigger": e["trigger"], "drugs": drugs, "effects": effects, "ev": ev_no})
                else:
                    log["ae_event_without_drug_or_effect_no_link"] += 1
            else:
                log[f"unmapped:{PTE}/trigger"] += 1
    for lk in links:
        t = lk["trigger"]
        if t["text"] != text[t["start"]:t["end"]]:
            log["char_span_text_mismatch"] += 1
            continue
        spans.append((t["start"], t["end"]))
        pending.append({"predicate": "drug_ae_link", "value": None, "attrs": None, "quote": t["text"],
                        "events": [lk["ev"]], "_drugs": lk["drugs"], "_effects": lk["effects"]})
    if not pending:
        log["records_without_mappable_facts"] += 1
        return None
    bspans = char_to_byte_offsets(text, spans)
    facts = []
    for i, (p, (bs, be)) in enumerate(zip(pending, bspans, strict=True)):
        f = {"id": f"f{i}", "predicate": p["predicate"], "polarity": "present", "value": p["value"],
             "quote": p["quote"], "byte_start": bs, "byte_end": be}
        if p["attrs"]:
            f["attrs"] = p["attrs"]
        if "_drugs" in p:
            f["args"] = {"drugs": [f"f{j}" for j in sorted(set(p["_drugs"]))],
                         "events": [f"f{j}" for j in sorted(set(p["_effects"]))]}
        f["phee_events"] = sorted(set(p["events"]))
        if not verify_span(raw, bs, be, p["quote"]):
            log["byte_span_failed_record_dropped"] += 1
            return None
        facts.append(f)
    return {"id": f"phee-{split}-{idx:05d}", "tier": "phee", "split": split, "text": text,
            "text_sha256": sha256_hex(raw), "facts": facts,
            "meta": {"n_events": ev_no}, "provenance": {"source": "mneb/phee", "upstream": "ZhaoyueSun/PHEE",
                                                       "licence": "MIT", "row": idx}}


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--raw", required=True)
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    raw_dir, out = Path(a.raw), Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    stats: dict = {"input_sha256": {}, "splits": {}, "unmapped": {}, "cues": {}}
    for name in ("train.jsonl", "validation.jsonl", "test.jsonl", "LICENSE.upstream"):  # the pinned files only
        stats["input_sha256"][name] = sha256_hex((raw_dir / name).read_bytes())
    unmapped_total: collections.Counter = collections.Counter()
    cue_hits = {s: collections.Counter() for s in ("train", "validation", "test")}
    for split in ("train", "validation", "test"):
        log: collections.Counter = collections.Counter()
        pred_counts: collections.Counter = collections.Counter()
        n_in = n_out = 0
        recs = []
        with open(raw_dir / f"{split}.jsonl", encoding="utf-8") as fh:
            for idx, ln in enumerate(fh):
                if not ln.strip():
                    continue
                n_in += 1
                r = json.loads(ln)
                for k, rx in CUE_RE.items():
                    if rx.search(r["input"]):
                        cue_hits[split][k] += 1
                c = convert_record(r, split, idx, log)
                if c is None:
                    continue
                if verify_record(c):
                    raise DataError(f"{c['id']}: {verify_record(c)}")
                recs.append(c)
                n_out += 1
                pred_counts.update(f["predicate"] + (f"/{f['value']}" if f["value"] else "") for f in c["facts"])
        with gzip.GzipFile(out / f"phee_{split}.jsonl.gz", "wb", mtime=0) as gz:  # mtime=0: reproducible bytes
            for c in recs:
                gz.write((dumps(c) + "\n").encode("utf-8"))
        stats["splits"][split] = {"records_in": n_in, "records_out": n_out, "facts": sum(pred_counts.values()),
                                  "per_predicate": dict(sorted(pred_counts.items())),
                                  "dropped_or_logged": {k: v for k, v in sorted(log.items()) if not k.startswith("unmapped:")}}
        unmapped_total.update({k[9:]: v for k, v in log.items() if k.startswith("unmapped:")})
        stats["cues"][split] = {"records": n_in, "records_with_cue": dict(sorted(cue_hits[split].items()))}
    stats["unmapped"] = {"counts": dict(sorted(unmapped_total.items())),
                         "why": {k: v for k, v in UNMAPPED_NOTE.items()}}
    stats["cue_regexes"] = CUES
    (out / "phee_stats.json").write_text(json.dumps(stats, indent=1, sort_keys=True) + "\n", encoding="utf-8")
    print(json.dumps({s: v["records_out"] for s, v in stats["splits"].items()}), stats["unmapped"]["counts"])


if __name__ == "__main__":
    main()
