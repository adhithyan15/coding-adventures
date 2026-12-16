"""Negative controls for the verifier: tamper with a good record, the input, the weights and the
rulebook, and show verify_record REJECTS each, naming the checks that fire.

    python negative_controls.py WEIGHTS.npz SELECT.json META.json OUT.json [SAMPLE_DIR]

Every control that edits the record also refreshes ``record_sha256`` (a forger would), so the
self-hash is not what catches it.  The one control that does not refresh is the self-hash control.
Also written: the untampered sample records and their input texts, so
``verify_record.py`` can be run on them by hand.
"""

from __future__ import annotations

import copy
import json
import os
import shutil
import sys
import tempfile

import adj106_core as C
import evaluate as EV
import numpy as np
import pipeline as P
import verify_record as V


def refresh(rec: dict) -> dict:
    rec["record_sha256"] = P.record_hash(rec)
    return rec


def main():
    wpath, selp, metap, outp = sys.argv[1:5]
    sample_dir = sys.argv[5] if len(sys.argv) > 5 else None
    thr = json.load(open(selp))["selected"]["thresholds"]
    ex = EV.make_extractor(wpath, thr, json.load(open(metap)))
    tests = {t: C.load_split(t, "test") for t in ("template", "real_naranjo")}
    recs = [(r, P.run_case(ex, r["text"])) for r in tests["template"]]
    ans = next((r, o) for r, o in recs if o["decision"]["category"] and len(o["facts"]) > 6)
    abst = next(((r, o) for r, o in recs if o["decision"]["abstain"] == "contradiction"), None)
    real = next(((r, P.run_case(ex, r["text"])) for r in tests["real_naranjo"]), None)
    raw = ans[0]["text"].encode()
    rec = ans[1]
    p = ex.p

    def run(rec_, raw_=raw, params=p, wsha=ex.weights_sha256, skip=False, rulebook=None, pins=None):
        return V.verify(rec_, raw_, params, wsha, P.DEMO_KEYS, skip, pins, rulebook)

    base = run(rec)
    out = dict(baseline=dict(verdict="REJECTED" if base.failed else "VERIFIED", rows=base.rows),
               sample=dict(doc_id=ans[0]["id"], decision=rec["decision"], n_facts=len(rec["facts"])), controls={})
    if sample_dir:
        os.makedirs(sample_dir, exist_ok=True)
        for tag, pair in (("answered", ans), ("abstained", abst), ("real", real)):
            if pair is None:
                continue
            json.dump(pair[1], open(f"{sample_dir}/record_{tag}.json", "w"), indent=1, sort_keys=True)
            open(f"{sample_dir}/record_{tag}.txt", "wb").write(pair[0]["text"].encode())
    extra = {}
    for tag, pair in (("abstained", abst), ("real", real)):
        if pair is not None:
            R = run(pair[1], pair[0]["text"].encode())
            extra[tag] = "REJECTED" if R.failed else "VERIFIED"
    out["other_untampered_records"] = extra

    def case(name, R, expect="REJECTED", note=""):
        verdict = "REJECTED" if R.failed else "VERIFIED"
        out["controls"][name] = dict(verdict=verdict, expected=expect, ok=verdict == expect,
                                     failing=[r["check"] for r in R.failed], note=note)
        print(f"{name:34} {verdict:9} {[r['check'] for r in R.failed][:5]}", flush=True)

    def tampered(fn, **kw):
        r = copy.deepcopy(rec)
        fn(r)
        return run(refresh(r), **kw)

    item_idx = next(i for i, f in enumerate(rec["facts"]) if f["predicate"] in P.COMMON.ITEM_PREDICATES)

    def both(r, fn):
        """apply fn to a fact in facts AND in candidates (so the gate re-run sees the same)."""
        fid = r["facts"][item_idx]["id"]
        fn(r["facts"][item_idx])
        for c in r["extraction"]["candidates"]:
            if c["id"] == fid:
                fn(c)

    # ------------------------------------------------------------- spans and vocabulary
    case("span_shifted_by_one", tampered(lambda r: both(r, lambda f: f.update(byte_start=f["byte_start"] + 1))))
    case("quote_changed", tampered(lambda r: both(r, lambda f: f.update(quote=f["quote"][:-1] + "!"))))
    case("span_past_end_of_input", tampered(lambda r: both(r, lambda f: f.update(byte_end=len(raw) + 40))))
    case("offsets_are_booleans", tampered(lambda r: both(r, lambda f: f.update(byte_start=True, byte_end=True))))
    case("negative_offset", tampered(lambda r: both(r, lambda f: f.update(byte_start=-3))))
    case("predicate_outside_vocabulary", tampered(lambda r: both(r, lambda f: f.update(predicate="hepatotoxicity"))))
    case("value_outside_vocabulary", tampered(lambda r: both(r, lambda f: f.update(value="probably"))))
    case("item_polarity_negated", tampered(lambda r: both(r, lambda f: f.update(polarity="negated"))))

    # ------------------------------------------------------------- contradiction / key facts / decision
    def add_contradiction(r):
        f = r["facts"][item_idx]
        spec = P.RB.ITEM_PREDICATES[f["predicate"]][1]
        other = next(v for v, a in spec.items() if a != spec[f["value"]])
        g = dict(f, id="forged", value=other)
        r["extraction"]["candidates"].append(g)
        r["facts"].append(g)
        r["gate"]["admitted"].append("forged")
    case("contradiction_admitted_and_answered", tampered(add_contradiction))

    def drop_key_fact(r):
        keep = [f for f in r["facts"] if f["predicate"] != "temporal_sequence"]
        ids = {f["id"] for f in keep}
        r["facts"] = keep
        r["gate"]["admitted"] = [i for i in r["gate"]["admitted"] if i in ids]
        r["extraction"]["candidates"] = [c for c in r["extraction"]["candidates"] if c["id"] in ids]
    kd = copy.deepcopy(rec)
    has_t = any(f["predicate"] == "temporal_sequence" for f in kd["facts"])
    if has_t:
        case("key_fact_removed_still_answered", tampered(drop_key_fact),
             note="temporal_sequence deleted from facts, candidates and gate; trace and decision left as recorded")
    case("category_flipped", tampered(lambda r: r["decision"].update(category="definite" if rec["decision"]["category"] != "definite" else "doubtful")))
    if abst is not None:       # an abstained record whose abstention is deleted and replaced by the forced category
        ra = copy.deepcopy(abst[1])
        ra["decision"].update(abstain=None, category=ra["decision"]["category_if_forced"])
        case("abstention_removed", run(refresh(ra), abst[0]["text"].encode()))
    case("answer_turned_into_abstention", tampered(lambda r: r["decision"].update(abstain="key_fact_not_reported", category=None)))
    case("rulebook_score_edited", tampered(lambda r: r["rulebook"]["naranjo"].update(score=r["rulebook"]["naranjo"]["score"] + 1)))
    case("item_answer_edited", tampered(lambda r: r["rulebook"]["naranjo"]["answers"].update({"2": "no"})))
    case("self_hash_not_refreshed", run(_edit(copy.deepcopy(rec), lambda r: r["decision"].update(confidence=0.0))))
    case("candidate_class_changed_replay", tampered(lambda r: _flip_candidate(r)))

    # ------------------------------------------------------------- input / artifacts
    case("input_edited_one_byte", run(rec, raw[:20] + b"X" + raw[21:]))
    case("record_for_another_document", run(rec, tests["template"][1]["text"].encode()))
    tmp = tempfile.mkdtemp()
    try:
        z = dict(np.load(wpath))
        k = sorted(z)[0]
        z[k] = z[k].copy()
        z[k].flat[0] += 1e-3
        np.savez(f"{tmp}/w.npz", **z)
        p2 = C.load_weights(f"{tmp}/w.npz")
        case("weights_perturbed_1e-3", run(rec, params=p2, wsha=C.weights_sha256(p2)))
        other = sorted(x for x in os.listdir(os.path.dirname(wpath) or ".") if x.endswith(".npz") and x != os.path.basename(wpath))
        if other:
            p3 = C.load_weights(os.path.join(os.path.dirname(wpath) or ".", other[0]))
            case("weights_from_another_checkpoint", run(rec, params=p3, wsha=C.weights_sha256(p3)))
        case("replay_skipped_but_weights_wrong", run(rec, params=p2, wsha=C.weights_sha256(p2), skip=True),
             note="even with --skip-replay the weights hash must match")
        src = open(C.RULEBOOK_PATH).read()
        assert "2: (2, -1)" in src
        open(f"{tmp}/naranjo.py", "w").write(src.replace("2: (2, -1)", "2: (3, -1)"))
        case("rulebook_file_modified", run(rec, rulebook=f"{tmp}/naranjo.py"))
        case("pinned_weights_hash_mismatch", run(rec, pins=dict(weights="0" * 64)))
        case("pinned_code_hash_mismatch", run(rec, pins=dict(code="0" * 64)))
    finally:
        shutil.rmtree(tmp)
    case("record_code_hash_forged", tampered(lambda r: r["model"]["extractor"].update(code_sha256="0" * 64)))
    case("record_pipeline_hash_forged", tampered(lambda r: r["model"].update(pipeline_sha256="0" * 64)))
    case("record_rulebook_hash_forged", tampered(lambda r: r["model"].update(rulebook_sha256="0" * 64)))
    case("record_weights_hash_forged", tampered(lambda r: r["model"]["extractor"].update(weights_sha256="0" * 64)))

    # ------------------------------------------------------------- overrides
    def forged_override(r):
        o = P.sign(P.DEMO_KEYS, dict(kind="phrase_rule", by="reviewer:alice", pattern=r["facts"][item_idx]["quote"],
                                     predicate=r["facts"][item_idx]["predicate"], value=r["facts"][item_idx]["value"]))
        o["value"] = "x"
        r["overrides"]["applied"] = [dict(index=0, kind="phrase_rule", by="reviewer:alice", effect="rule", override=o)]
    case("override_signature_forged", tampered(forged_override))

    def unknown_signer(r):
        o = dict(kind="phrase_rule", by="reviewer:mallory", pattern="x", predicate="route", value=None, signature="00")
        r["overrides"]["applied"] = [dict(index=0, kind="phrase_rule", by="reviewer:mallory", effect="rule", override=o)]
    case("override_unknown_signer", tampered(unknown_signer))

    # ------------------------------------------------------------- malformed
    for name, mut in (("record_missing_fields", lambda r: r.pop("rulebook")),
                      ("facts_not_a_list_of_objects", lambda r: r.update(facts=[1, 2])),
                      ("schema_wrong", lambda r: r.update(schema="adj106.record/999"))):
        r = copy.deepcopy(rec)
        mut(r)
        case(name, V.verify(r, raw, p, ex.weights_sha256, P.DEMO_KEYS, True))
    # ------------------------------------------------------------- positive controls
    case("untampered_record", run(rec), expect="VERIFIED")
    case("untampered_record_skip_replay", run(rec, skip=True), expect="VERIFIED")
    # a lying PRODUCER, not a lying record: the gate must drop its misquote and the record verifies
    liar = LyingExtractor()
    lr = P.run_case(liar, ans[0]["text"])
    out["lying_producer"] = dict(candidates=len(lr["extraction"]["candidates"]), admitted=len(lr["facts"]),
                                 rejected=[x["reason"] for x in lr["gate"]["rejected"]],
                                 verdict="VERIFIED" if not V.verify(lr, raw, None, None, P.DEMO_KEYS, True).failed else "REJECTED")
    out["all_ok"] = all(c["ok"] for c in out["controls"].values()) and out["baseline"]["verdict"] == "VERIFIED"
    json.dump(out, open(outp, "w"), indent=1, sort_keys=True)
    print("ALL CONTROLS AS EXPECTED" if out["all_ok"] else "SOME CONTROL FAILED", flush=True)
    sys.exit(0 if out["all_ok"] else 1)


class LyingExtractor:
    """An injected extractor that misquotes (one wrong offset, one invented quote, one unknown predicate)."""

    kind = "lying-fake"

    def extract(self, text):
        raw = text.encode()
        return P.ExtractionResult([
            dict(id="l0", predicate="drug_mention", polarity="present", value="suspect", byte_start=3, byte_end=9, quote="zzzzzz"),
            dict(id="l1", predicate="ae_mention", polarity="present", value=None, byte_start=0, byte_end=4, quote=raw[:4].decode()),
            dict(id="l2", predicate="mortality", polarity="present", value=None, byte_start=0, byte_end=4, quote=raw[:4].decode()),
        ], {})

    def model_block(self):
        return dict(kind=self.kind)


def _edit(rec, fn):
    fn(rec)
    return rec


def _flip_candidate(r):
    c = next(c for c in r["extraction"]["candidates"] if c["predicate"] in P.COMMON.ITEM_PREDICATES)
    for f in r["facts"]:
        if f["id"] == c["id"]:
            f["score"] = 0.123456
    c["score"] = 0.123456


if __name__ == "__main__":
    main()
