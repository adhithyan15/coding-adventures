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
import time

import adj106_core as C
import evaluate as EV
import forge as F
import numpy as np
import pipeline as P
import verify_record as V


def refresh(rec: dict) -> dict:
    rec["record_sha256"] = P.record_hash(rec)
    return rec


def _rec_with(rec, fn):
    r = copy.deepcopy(rec)
    fn(r)
    return refresh(r)


def main():
    wpath, selp, metap, outp = sys.argv[1:5]
    sample_dir = sys.argv[5] if len(sys.argv) > 5 else None
    thr = json.load(open(selp))["selected"]["thresholds"]
    meta = json.load(open(metap))
    ex = EV.make_extractor(wpath, thr, meta)
    tests = {t: C.load_split(t, "test") for t in ("template", "real_naranjo")}
    recs = [(r, P.run_case(ex, r["text"])) for r in tests["template"]]
    ans = next((r, o) for r, o in recs if o["decision"]["category"] and len(o["facts"]) > 6)
    abst = next(((r, o) for r, o in recs if o["decision"]["abstain"] == "contradiction"), None)
    real = next(((r, P.run_case(ex, r["text"])) for r in tests["real_naranjo"]), None)
    raw = ans[0]["text"].encode()
    rec = ans[1]
    p = ex.p

    # The operator normally holds the training meta (--train-meta); controls that test its absence pass None.
    def run(rec_, raw_=raw, params=p, wsha=ex.weights_sha256, skip=False, rulebook=None, pins=None, thresholds=thr,
            keys=None, overrides=None, expect_kind=None, allow_demo_keys=False, min_conf=0.0, train_meta=meta):
        return V.verify(rec_, raw_, params, wsha, keys or {}, skip, pins, rulebook, overrides=overrides,
                        thresholds=thresholds, expect_kind=expect_kind, allow_demo_keys=allow_demo_keys,
                        min_conf=min_conf, train_meta=train_meta)

    def vd(R):
        return ("REJECTED" if R.failed else "DEMO_KEYS" if R.demo_keys_used else "UNREPLAYED" if R.unreplayed
                else "UNPINNED_TRAINING" if R.training_unpinned else "VERIFIED")

    base = run(rec)
    out = dict(baseline=dict(verdict=vd(base), rows=base.rows),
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
            extra[tag] = vd(R)
    out["other_untampered_records"] = extra

    def case(name, R, expect="REJECTED", note=""):
        verdict = vd(R)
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
    case("candidate_score_changed_replay", tampered(lambda r: _flip_candidate(r)))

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
        for x in other:                      # the first other checkpoint of this architecture (v1 weights do not load)
            try:
                p3 = C.load_weights(os.path.join(os.path.dirname(wpath) or ".", x))
            except (KeyError, ValueError):
                continue
            case("weights_from_another_checkpoint", run(rec, params=p3, wsha=C.weights_sha256(p3)), note=x)
            break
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
        o = P.sign(P.DEMO_KEYS, dict(index=0, kind="phrase_rule", by="reviewer:alice", pattern=r["facts"][item_idx]["quote"],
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
        case(name, V.verify(r, raw, p, ex.weights_sha256, {}, True))
    # ------------------------------------------------------------- round-1 security review (PoCs)
    case("forged_unscored_candidate_inject", run(F.forge_inject(rec, raw)),
         note="PoC `inject`: candidate id x0 without a score; gate/trace/decision/hash all recomputed by the forger")
    forged_k = F.forge_kind(rec, raw)
    pins0 = dict(weights="0" * 64, code="0" * 64, rulebook="0" * 64)
    case("forged_kind_with_pins", run(forged_k, pins=pins0),
         note="PoC `kind`: extractor.kind relabelled; operator pins given -> FAIL, not a silent downgrade")
    case("forged_kind_expect_kind", run(forged_k, expect_kind="pointer-tagger"))
    case("forged_kind_no_pins_is_not_a_pass", run(forged_k, params=None, wsha=None, skip=True, thresholds=None), expect="UNREPLAYED",
         note="without any pin the record cannot be replayed: exit 2 unless --allow-unreplayable")

    def lower_thr(r):
        r["extraction"]["info"]["thresholds"] = {"item": 0.0, "other": 0.0}
        r["model"]["extractor"]["thresholds"] = {"item": 0.0, "other": 0.0}
    case("record_thresholds_lowered", tampered(lower_thr), note="replay uses the operator's thresholds, not the record's")
    case("no_operator_thresholds", run(rec, thresholds=None))
    case("withheld_edited", tampered(lambda r: r["extraction"]["withheld"].append(dict(predicate="route", reason="below_threshold", score=0.1))))
    case("item_states_edited", tampered(lambda r: r["item_states"].update(
        dechallenge=dict(state="reported", facts=["e0"]))))

    def flip_mention(r):
        c = next(c for c in r["extraction"]["candidates"] if c["predicate"] == "drug_mention")
        c["polarity"] = "negated" if c["polarity"] == "present" else "present"
    case("mention_polarity_flipped", tampered(flip_mention))
    tmp2 = tempfile.mkdtemp()
    try:
        marker_file = os.path.join(tmp2, "executed")
        with open(os.path.join(tmp2, "naranjo.py"), "w") as fh:
            fh.write(f"open({marker_file!r}, 'w').write('rulebook code ran inside the verifier')\n")
        case("evil_rulebook_not_executed", run(rec, rulebook=os.path.join(tmp2, "naranjo.py")),
             note="PoC evilrb: the file's hash matches neither the pin nor the checkout, so it is never exec'd")
        out["controls"]["evil_rulebook_not_executed"]["marker_file_created"] = os.path.exists(marker_file)
        out["controls"]["evil_rulebook_not_executed"]["ok"] &= not os.path.exists(marker_file)
    finally:
        shutil.rmtree(tmp2)
    # overrides: the operator's signed file is authoritative
    tgt = rec["facts"][item_idx]
    ov = P.sign(P.DEMO_KEYS, dict(index=7, kind="fact_drop", by="reviewer:alice", input_sha256=rec["input"]["sha256"],
                                  predicate=tgt["predicate"], byte_start=tgt["byte_start"], byte_end=tgt["byte_end"]))
    rec_ov = P.run_case(ex, ans[0]["text"], overrides=[ov], keys=P.DEMO_KEYS)
    case("override_record_with_operator_file_and_keys", run(rec_ov, keys=P.DEMO_KEYS, overrides=[ov]), expect="VERIFIED",
         note="the operator supplies the signed set and the reviewer keys")
    case("override_deleted_from_record", run(rec, keys=P.DEMO_KEYS, overrides=[ov]),
         note="the record without the reviewer's signed fact_drop, against the operator's override file")
    case("override_record_without_operator_file", run(rec_ov, keys=P.DEMO_KEYS))
    case("override_without_keys", run(rec_ov, overrides=[ov]), note="no --keys: an override-bearing record FAILs")
    case("override_with_demo_keys_never_exits_zero", run(rec_ov, overrides=[ov], allow_demo_keys=True), expect="DEMO_KEYS")
    case("override_index_resigned_differently", run(rec_ov, keys=P.DEMO_KEYS, overrides=[dict(ov, index=8)]),
         note="the signed index is part of the signature")
    t0 = time.time()
    dos = P.sign(P.DEMO_KEYS, dict(index=0, kind="phrase_rule", by="reviewer:alice", pattern="a", predicate="route", value=None))
    P.apply_overrides(b"a" * 400000, "0" * 64, [], [dos], P.DEMO_KEYS)
    dt = time.time() - t0
    out["controls"]["phrase_rule_one_byte_pattern_is_linear"] = dict(verdict="BOUNDED", expected="BOUNDED", ok=dt < 2.0,
                                                                       failing=[], note=f"400 KB of 'a': {dt:.3f}s (was quadratic)")
    # bounded reads and hostile shapes
    try:
        V.read_capped("/dev/zero", 1 << 16)
        capped = False
    except ValueError:
        capped = True
    out["controls"]["dev_zero_read_is_capped"] = dict(verdict="REJECTED" if capped else "VERIFIED", expected="REJECTED", ok=capped,
                                                     failing=["x.unreadable"], note="read(cap+1) instead of getsize")
    for name, mut in (("hostile_unhashable_predicate", lambda r: r["facts"].__setitem__(0, {"predicate": ["x"], "polarity": {}})),
                      ("hostile_nested_types", lambda r: r["gate"].update(admitted=5)),
                      ("hostile_decision_types", lambda r: r["decision"].update(min_conf="x"))):
        r = copy.deepcopy(rec)
        mut(r)
        case(name, run(refresh(r)))
    # ------------------------------------------------------------- round-2 security review
    conf = rec["decision"]["confidence"]
    mc_hi = min(1.0, round(conf + 0.01, 2))        # just above this record's confidence: it abstains
    rec_lc = P.run_case(ex, ans[0]["text"], min_conf=mc_hi)
    assert rec_lc["decision"]["abstain"] == "low_confidence", (conf, mc_hi, rec_lc["decision"])
    out["round2_sample"] = dict(confidence=conf, min_conf=mc_hi, decision=rec_lc["decision"])
    case("minconf_genuine_record_with_matching_anchor", run(rec_lc, min_conf=mc_hi), expect="VERIFIED",
         note="a record made with min_conf above its confidence verifies (as an abstention) when the operator says so")
    case("minconf_genuine_record_wrong_anchor", run(rec_lc), note="same record, operator anchor 0.0")

    def set_mc(r, mc, abstain, category):
        r["decision"].update(min_conf=mc, abstain=abstain, category=category)
    case("rec_minconf_up", tampered(lambda r: set_mc(r, 1.0, "low_confidence", None)),
         note="PoC: answered record turned into abstain:low_confidence by raising the record's min_conf")
    case("rec_minconf_inf", tampered(lambda r: set_mc(r, float("inf"), "low_confidence", None)), note="non-finite min_conf")
    forged_down = copy.deepcopy(rec_lc)
    set_mc(forged_down, 0.0, None, rec["decision"]["category"])
    case("rec_minconf_down", run(refresh(forged_down), min_conf=mc_hi),
         note="PoC: a genuinely abstained record made to answer by lowering its min_conf, operator expects the real min_conf")
    case("rec_minconf_nan_anchor", run(rec, min_conf=float("nan")))
    case("extra_key_top_level", tampered(lambda r: r.update(summary=dict(category="certain"))))
    case("extra_key_model", tampered(lambda r: r["model"].update(reviewer_signoff="Dr. X approved")))
    case("extra_key_extractor", tampered(lambda r: r["model"]["extractor"].update(extra="x")))
    case("extra_key_in_fact", tampered(lambda r: r["facts"][0].update(note="x")))
    case("extra_key_in_decision", tampered(lambda r: r["decision"].update(verdict="certain")))

    def forge_training(r):
        r["model"]["extractor"]["training"] = {"note": "FORGED: trained on 1M expert-annotated cases"}
        r["model"]["extractor"]["arch"] = {"forged": True}
        r["numerics"] = dict(r["numerics"], jax="9.9.9")   # well-formed but different: numerics is not replayed
    ftr = tampered(forge_training, train_meta=None)
    case("forged_training_arch_with_train_meta_anchor", run(_rec_with(rec, forge_training), train_meta=meta),
         note="--train-meta pins model.extractor (training, arch) exactly")
    case("forged_training_arch_without_anchor_exits_4", ftr, expect="UNPINNED_TRAINING",
         note="NOT covered without --train-meta: listed as not covered and exit 4 unless --allow-unpinned-training")
    out["controls"]["forged_training_arch_without_anchor_exits_4"]["unverified"] = ftr.unverified
    out["controls"]["forged_training_arch_without_anchor_exits_4"]["exit_codes"] = [ftr.verdict()[1], ftr.verdict(allow_unpinned_training=True)[1]]
    out["controls"]["forged_training_arch_without_anchor_exits_4"]["ok"] &= ftr.verdict()[1] == 4 and ftr.verdict(allow_unpinned_training=True)[1] == 0
    case("untampered_with_train_meta_anchor", run(rec, train_meta=meta), expect="VERIFIED")
    # files: duplicate keys, NaN/Infinity, deep nesting
    for name, data, exc in (("dupkey_json", b'{"decision": {"category": "definite"}, "decision": {"category": null}}', ValueError),
                            ("nan_json", b'{"a": NaN}', ValueError), ("infinity_json", b'{"a": [Infinity]}', ValueError),
                            ("deep_json", b"[" * 200000 + b"]" * 200000, RecursionError)):
        try:
            V.parse_json(data)
            got = False
        except exc:
            got = True
        out["controls"][name + "_rejected_at_read"] = dict(verdict="REJECTED" if got else "VERIFIED", expected="REJECTED", ok=got,
                                                          failing=["x.unreadable"], note="strict loader")
    # ------------------------------------------------------------- follow-ups (LOW, round-2 reviews)
    # numerics: known-excluded from VERIFIED, so it must not be a free channel
    for name, val in (("numerics_value_too_long", "A" * (V.NUMERICS_MAX_CHARS + 1)),
                      ("numerics_value_not_printable", "cpu\x1b[2J\x1b[31mVERIFIED"),
                      ("numerics_value_non_ascii", "cpu \u202e"),
                      ("numerics_value_not_a_string", {"nested": "payload"})):
        case(name, tampered(lambda r, v=val: r["numerics"].update(backend=v)), note="numerics values: short printable ASCII strings")
    case("numerics_not_an_object", tampered(lambda r: r.update(numerics=["x"])))
    # no --train-meta: a distinct exit code (4), unless --allow-unpinned-training
    nm = run(rec, train_meta=None)
    out["controls"]["no_train_meta_exits_4"] = dict(
        verdict=vd(nm), expected="UNPINNED_TRAINING", exit_codes=[nm.verdict()[1], nm.verdict(allow_unpinned_training=True)[1]],
        ok=vd(nm) == "UNPINNED_TRAINING" and nm.verdict()[1] == 4 and nm.verdict(allow_unpinned_training=True)[1] == 0,
        failing=[], note="untampered record, every anchor but --train-meta: exit 4; with --allow-unpinned-training exit 0 + disclosure")
    # with every anchor the verdict is a plain VERIFIED (numerics is known-excluded, not 'unverified')
    full = run(rec)
    out["controls"]["full_anchors_plain_verified"] = dict(
        verdict=vd(full), expected="VERIFIED", message=full.verdict()[0], ok=full.verdict() == ("VERIFIED", 0),
        failing=[r["check"] for r in full.failed], note="the verdict line is exactly VERIFIED, exit 0")
    # thresholds: bools, non-finite, extra keys
    for name, bad_thr in (("thresholds_bool", {"item": True, "other": thr["other"]}),
                          ("thresholds_both_bool", {"item": False, "other": False}),
                          ("thresholds_infinite", {"item": float("inf"), "other": thr["other"]}),
                          ("thresholds_string", {"item": "0.9", "other": thr["other"]}),
                          ("thresholds_extra_key", dict(thr, min_conf=0.0))):
        case(name, run(rec, thresholds=bad_thr), note="operator thresholds must be exactly {item, other}, finite, not bool")
    # strict parse: numbers that overflow to infinity are errors (parse_float)
    for name, data in (("overflow_float_1e400", b'{"item": 1e400, "other": 0.2}'),
                       ("overflow_negative_float", b'{"item": -1e400, "other": 0.2}'),
                       ("overflow_float_in_record", b'{"decision": {"min_conf": 1e999}}')):
        try:
            V.parse_json(data)
            got = False
        except ValueError:
            got = True
        out["controls"][name + "_rejected_at_read"] = dict(verdict="REJECTED" if got else "VERIFIED", expected="REJECTED", ok=got,
                                                          failing=["x.unreadable"], note="parse_float refuses non-finite values")
    # --json: stdout is exactly one JSON document; the command line exit codes 0 / 4 / 1
    out["controls"].update(cli_controls(rec, raw, wpath, thr, metap))
    # duplicate override indices are ignored, not applied twice
    dup = [ov, P.sign(P.DEMO_KEYS, dict(index=7, kind="fact_drop", by="reviewer:alice", input_sha256=rec["input"]["sha256"],
                                        predicate=tgt["predicate"], byte_start=0, byte_end=3))]
    _, ap, ig = P.apply_overrides(raw, rec["input"]["sha256"], [], dup, P.DEMO_KEYS)
    out["controls"]["duplicate_override_index_ignored"] = dict(verdict="REJECTED" if ig and ig[0]["reason"] == "duplicate_index" else "APPLIED",
                                                               expected="REJECTED", ok=bool(ig) and len(ap) <= 1 and ig[0]["reason"] == "duplicate_index", failing=[],
                                                               note="second override with the same signed index is ignored")
    # ------------------------------------------------------------- positive controls
    case("untampered_record", run(rec), expect="VERIFIED")
    case("untampered_record_skip_replay_is_not_a_pass", run(rec, skip=True), expect="UNREPLAYED",
         note="--skip-replay exits 2 unless --allow-unreplayable")
    # a lying PRODUCER, not a lying record: the gate must drop its misquote and the record verifies
    liar = LyingExtractor()
    lr = P.run_case(liar, ans[0]["text"])
    Rl = V.verify(lr, raw, None, None, {}, True)
    out["lying_producer"] = dict(candidates=len(lr["extraction"]["candidates"]), admitted=len(lr["facts"]),
                                 rejected=[x["reason"] for x in lr["gate"]["rejected"]], verdict=vd(Rl),
                                 verdict_with_allow_unreplayable="VERIFIED" if not Rl.failed else "REJECTED")
    out["all_ok"] = all(c["ok"] for c in out["controls"].values()) and out["baseline"]["verdict"] == "VERIFIED"
    json.dump(out, open(outp, "w"), indent=1, sort_keys=True)
    print("ALL CONTROLS AS EXPECTED" if out["all_ok"] else "SOME CONTROL FAILED", flush=True)
    sys.exit(0 if out["all_ok"] else 1)


def cli_controls(rec: dict, raw: bytes, wpath: str, thr: dict, metap: str) -> dict:
    """Run verify_record.py as the operator would (separate process) and check its stdout and exit codes."""
    import subprocess

    here = os.path.dirname(os.path.abspath(__file__))
    out = {}
    with tempfile.TemporaryDirectory() as d:
        json.dump(rec, open(f"{d}/rec.json", "w"))
        open(f"{d}/in.txt", "wb").write(raw)
        json.dump(thr, open(f"{d}/thr.json", "w"))
        open(f"{d}/thr_overflow.json", "w").write('{"item": 1e400, "other": 0.2}')
        base = [sys.executable, os.path.join(here, "verify_record.py"), f"{d}/rec.json", "--text", f"{d}/in.txt", "--weights", wpath,
                "--expect-kind", "pointer-tagger", "--min-conf", "0"]

        def go(*extra):
            r = subprocess.run(base + list(extra), capture_output=True, text=True, cwd=here)
            return r.returncode, r.stdout
        code, so = go("--thresholds", f"{d}/thr.json", "--train-meta", metap, "--json")
        try:
            doc = json.loads(so)
            pure = isinstance(doc, dict) and doc.get("verdict") == "VERIFIED" and doc.get("exit_code") == 0
        except ValueError:
            pure = False
        out["cli_json_stdout_is_one_json_document"] = dict(verdict="VERIFIED" if pure else "NOT_JSON", expected="VERIFIED", ok=pure and code == 0,
                                                            failing=[], note="--json: json.loads(stdout) succeeds; verdict and exit code inside")
        code, so = go("--thresholds", f"{d}/thr.json", "--train-meta", metap)
        last = so.strip().splitlines()[-1] if so.strip() else ""
        out["cli_full_anchors_plain_verified"] = dict(verdict=last, expected="VERIFIED", ok=code == 0 and last == "VERIFIED", failing=[],
                                                      note="every anchor supplied: the last line is exactly VERIFIED, exit 0")
        code, so = go("--thresholds", f"{d}/thr.json")
        code2, _ = go("--thresholds", f"{d}/thr.json", "--allow-unpinned-training")
        out["cli_missing_train_meta_exit_4"] = dict(verdict=f"exit {code}", expected="exit 4", ok=code == 4 and code2 == 0, failing=[],
                                                    note=f"no --train-meta: exit {code}; with --allow-unpinned-training: exit {code2}")
        code, so = go("--thresholds", f"{d}/thr_overflow.json", "--train-meta", metap)
        out["cli_thresholds_1e400_rejected"] = dict(verdict=f"exit {code}", expected="exit 1", ok=code == 1 and "x.unreadable" in so,
                                                    failing=["x.unreadable"], note="a thresholds file with 1e400 is unreadable, not infinity")
    for k, v in out.items():
        print(f"{k:34} {v['verdict']:9} ok={v['ok']}", flush=True)
    return out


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
