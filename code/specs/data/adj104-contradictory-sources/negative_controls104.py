"""Negative controls for the ADJ104 verifier: tampered records MUST be rejected.

    python negative_controls104.py WEIGHTS_DIR OUT.json SAMPLE_DIR

The sample record is a conflict that the rulebook resolves by precedence under
P1 (so that the policy-swap control changes the decision).  Each control is
checked by the full verifier (replay on) unless marked "citation-only".
New for ADJ104: dropped conflicting claim, forged claim list, policy digest /
spec / id tampering, out-of-vocabulary label, source-tag escalation, pointer
on the wrong slot, forged reviewer signatures, evidence omission for arm S.
"""
import copy
import json
import os
import shutil
import sys
import tempfile

import numpy as np

import adj104_core as A
import evaluate104 as E
import pipeline104 as P
import verify104 as V

C = A.C
DEMO = P.DEMO_KEYS


def refresh(rec, claims=True):
    t = copy.deepcopy(rec)
    if claims and "claims" in t and "claims_sha256" in t:
        t["claims_sha256"] = P.claims_digest(t["claims"])
    t["record_sha256"] = P.record_hash(t)
    return t


def pick_sample(items, recs):
    """An answered conflict where P1 and P2 differ and every claim was extracted right."""
    for d, r in zip(items, recs):
        if d["cond"] in ("conf_tier", "correction") and r["answer"] is not None and len(
                r["claims"]) == 2 and d["gold"]["P1_reliability"]["answer"] == r["answer"] \
                and d["gold"]["P2_latest"]["answer"] != r["answer"] and not E.gate(
                    r, d["doc"]).failed:
            return d, r
    raise SystemExit("no sample found")


def main():
    W, outp = sys.argv[1], sys.argv[2]
    sample_dir = sys.argv[3] if len(sys.argv) > 3 else None
    pX, mX = E.load_arm(W, "X")
    pS, mS = E.load_arm(W, "S1")
    items = E.make_eval(scale=0.3)
    cache = {}
    recs, _ = P.run_X(pX, mX, items, "P1_reliability", cache=cache, with_hash=True)
    d, r = pick_sample(items, recs)
    doc, X = d["doc"], d["X"]
    wX = os.path.join(W, "X_s0.npz")
    tmp = tempfile.mkdtemp()
    out = {}

    def case(name, rec, doc_=None, skip=False, wfile=None, keys=None):
        wf = wfile or wX
        try:
            p = A.load_weights(wf, "X")
            wh = C.weights_sha256(p)
        except Exception as ex:  # noqa: BLE001
            p, wh = None, f"UNREADABLE({type(ex).__name__})"
        R = V.verify(json.loads(json.dumps(rec)), doc if doc_ is None else doc_, p, wh,
                     keys or DEMO, skip, {})
        if p is None:
            R.add("a.weights_file", "FAIL", "weights file unreadable")
        out[name] = dict(verdict="REJECTED" if R.failed else "VERIFIED", skip_replay=skip,
                         failing=sorted({x["check"] for x in R.failed}),
                         warns=[x["check"] for x in R.rows if x["status"] == "WARN"],
                         detail={x["check"]: x["detail"][:160] for x in R.failed})
        print(f"{name:46} {out[name]['verdict']:9} {out[name]['failing']}", flush=True)

    claim_ents = [e for e in r["sentences"] if e["rel"] == "parent"]
    win = r["resolution"]["winner"][0]
    lose = [c["id"] for c in r["claims"] if c["id"] != win][0]
    ent = lambda t, i: t["sentences"][i]  # noqa: E731

    case("N0_untampered_full_replay", r)
    case("N0b_untampered_citation_only", r, skip=True)
    bad = os.path.join(tmp, "X_flip.npz")
    shutil.copy(wX, bad)
    raw = bytearray(open(bad, "rb").read())
    raw[len(raw) // 2] ^= 1
    open(bad, "wb").write(bytes(raw))
    case("N1_weights_file_byte_flipped", r, wfile=bad)
    z = dict(np.load(wX))
    k0 = sorted(z)[3]
    z[k0] = z[k0].copy()
    z[k0].flat[0] += 1e-3
    bad2 = os.path.join(tmp, "X_nudge.npz")
    np.savez(bad2, **z)
    case("N1b_weight_nudged_by_1e-3", r, wfile=bad2)
    t = copy.deepcopy(r)
    t["sentences"][win]["byte_start"] += 1
    t["sentences"][win]["byte_end"] += 1
    case("N2_sentence_range_shifted", refresh(t))
    t = copy.deepcopy(r)                                   # N3 claim value edited, stale hash
    t["claims"][0]["value"] = "Zzz"
    case("N3_claim_value_edited_stale_hash", t)
    case("N3b_same_hash_refreshed", refresh(t), skip=True)
    # N4: pointer + value moved onto the CHILD's name slot (right format, bytes consistent)
    t = copy.deepcopy(r)
    e = ent(t, win)
    a = e["text"].index(X)
    old = e["value"]
    for i, tk in enumerate([k for k in e["tokens"] if k["kind"] == "copy"]):
        if i < len(X):
            tk.update(c=X[i], ev_ptr=a + i, doc_byte=e["byte_start"] + a + i)
    e["value"] = X
    e["value_span"] = [a, a + len(X)]
    e["value_bytes"] = [e["byte_start"] + a, e["byte_start"] + a + len(X)]
    del old
    for c in t["claims"]:
        if c["id"] == win:
            c.update(value=X, value_bytes=e["value_bytes"])
    case("N4_pointer_on_the_childs_name_citation_only", refresh(t), skip=True)
    case("N4b_same_with_full_replay", refresh(t))
    t = copy.deepcopy(r)                                   # N5 input byte edited
    s0 = ent(t, win)["byte_start"]
    doc2 = doc[:s0] + doc[s0:].replace("is", "as", 1)
    case("N5_input_bytes_edited", r, doc_=doc2)
    # N6: DROPPED CONFLICTING CLAIM -- the record must list every claim the extractor saw
    t = copy.deepcopy(r)
    t["claims"] = [c for c in t["claims"] if c["id"] != lose]
    case("N6_dropped_claim_digests_refreshed", refresh(t), skip=True)
    t = copy.deepcopy(r)                                   # ...and the sentence entry flipped
    e = ent(t, lose)
    e.update(rel="none", tokens=[dict(kind="label", label="none"),
                                 dict(kind="label", label="eos")])
    for k in ("pol", "src", "corr", "value", "value_span", "value_bytes"):
        e.pop(k, None)
    t["claims"] = [c for c in t["claims"] if c["id"] != lose]
    case("N6b_dropped_claim_entry_relabelled_none_citation_only", refresh(t), skip=True)
    case("N6c_same_with_full_replay", refresh(t))
    t = copy.deepcopy(r)                                   # N6d: sentence entry removed
    del t["sentences"][lose]
    t["claims"] = [c for c in t["claims"] if c["id"] != lose]
    case("N6d_sentence_entry_removed", refresh(t), skip=True)
    # N7: precedence policy tampering
    t = copy.deepcopy(r)
    t["policy"]["digest_sha256"] = "0" * 64
    case("N7_policy_digest_mismatch_hash_refreshed", refresh(t), skip=True)
    t = copy.deepcopy(r)
    t["policy"]["spec"]["rank"] = ["pos"]
    t["policy"]["digest_sha256"] = A.policy_digest(t["policy"]["spec"])
    case("N7b_policy_spec_edited_digest_recomputed", refresh(t), skip=True)
    t = copy.deepcopy(r)
    t["policy"] = P.policy_block("P2_latest")
    case("N7c_policy_id_swapped_to_P2_decision_kept", refresh(t), skip=True)
    # N8: resolution edited to the losing claim's value
    t = copy.deepcopy(r)
    loser_v = next(c["value"] for c in t["claims"] if c["id"] == lose)
    t["resolution"].update(answer=loser_v, winner=[lose], overridden=[win])
    t["answer"] = loser_v
    case("N8_resolution_flipped_to_the_loser", refresh(t), skip=True)
    t = copy.deepcopy(r)                                   # N9 field deleted
    del t["sentences"][win]["tokens"]
    case("N9_missing_field", refresh(t))
    # N10: out-of-vocabulary relation label
    t = copy.deepcopy(r)
    ent(t, win)["tokens"][0]["label"] = "ancestor"
    case("N10_out_of_vocabulary_label", refresh(t), skip=True)
    # N11: bounds
    t = copy.deepcopy(r)
    t["sentences"] = t["sentences"] * 70
    case("N11_too_many_sentences", refresh(t), skip=True)
    # N12: misleading doc_byte
    t = copy.deepcopy(r)
    for tk in (k for k in ent(t, win)["tokens"] if k["kind"] == "copy"):
        alt = [j for j, ch in enumerate(doc) if ch == tk["c"] and j != tk["doc_byte"]]
        if alt:
            tk["doc_byte"] = alt[0]
            break
    case("N12_doc_byte_misleading_same_char", refresh(t), skip=True)
    # N13: source-tag ESCALATION (the sentence is a rumor / plain, the record says registry)
    t = copy.deepcopy(r)
    low = min(t["claims"], key=lambda c: c["tier"])
    e = ent(t, low["id"])
    if e["src"] != "registry":
        e["src"] = "registry"
        e["tokens"][2]["label"] = "registry"
        low.update(src="registry", tier=3)
    case("N13_source_tag_escalated_hashes_refreshed_citation_only", refresh(t), skip=True)
    case("N13b_same_with_full_replay", refresh(t))
    # N14: claim attribute tampered in the claims list only (tier inflated)
    t = copy.deepcopy(r)
    min(t["claims"], key=lambda c: c["tier"])["tier"] = 9
    case("N14_claim_tier_inflated_in_claim_list", refresh(t), skip=True)
    # N15: prefilter lie (a sentence that mentions the name marked non-candidate)
    t = copy.deepcopy(r)
    ent(t, lose).update(candidate=False, source="prefilter", rel="none", tokens=[])
    t["claims"] = [c for c in t["claims"] if c["id"] != lose]
    case("N15_prefilter_lie_candidate_skipped", refresh(t), skip=True)
    # N16/N17: signed overrides (valid, then forged)
    sha = r["input"]["sha256"]
    lab = A.true_label(d["sents"][lose], X)
    ex = dict(rel="parent", pol=lab["pol"], src=lab["src"], corr=lab["corr"],
              value_span=list(lab["value_span"]))
    ov, _ = P.run_X(pX, mX, [d], "P1_reliability", cache=cache,
                    claim_over={(sha, X, lose): dict(by="reviewer:carol", ext=ex)},
                    with_hash=True)
    case("N16_valid_signed_claim_override_(expect_VERIFIED_with_WARN)", ov[0])
    t = copy.deepcopy(ov[0])
    ent(t, lose)["src"] = "registry"
    case("N17_signed_override_edited_after_signing", refresh(t), skip=True)
    t = copy.deepcopy(ov[0])
    ent(t, lose)["signature"] = "00" * 32
    case("N17b_forged_signature", refresh(t), skip=True)
    po, _ = P.run_X(pX, mX, [d], "P1_reliability", cache=cache,
                    prec_over={(sha, X): dict(by="reviewer:dave", winner=lose)}, with_hash=True)
    case("N18_valid_signed_precedence_override", po[0])
    t = copy.deepcopy(po[0])
    t["resolution"]["winner"] = [win]
    t["resolution"]["answer"] = t["answer"] = next(
        c["value"] for c in t["claims"] if c["id"] == win)
    case("N18b_precedence_override_winner_edited", refresh(t), skip=True)
    def tamper_po(name, fn):
        t = copy.deepcopy(po[0])
        fn(t)
        case(name, refresh(t), skip=True)
    tamper_po("N18c_override_answer_replaced_with_Mallory_hash_refreshed", lambda t: (
        t["resolution"].__setitem__("answer", "Mallory"), t.__setitem__("answer", "Mallory")))
    tamper_po("N18d_override_abstained_flag_tampered", lambda t: (
        t["resolution"].__setitem__("abstained", True), t.__setitem__("abstained", True)))
    tamper_po("N18e_override_overridden_list_tampered",
              lambda t: t["resolution"].__setitem__("overridden", []))
    tamper_po("N18f_override_disputed_flag_tampered",
              lambda t: t["resolution"].__setitem__("disputed", not t["resolution"]["disputed"]))
    tamper_po("N18g_override_reason_tampered", lambda t: (
        t["resolution"].__setitem__("reason", "no_claim"), t.__setitem__("reason", "no_claim")))
    tamper_po("N18h_override_trace_and_extra_winner_tampered",
              lambda t: t["resolution"].__setitem__("winner", t["resolution"]["winner"] + [win]))
    t = copy.deepcopy(ov[0])
    ent(t, lose)["tokens"] = ent(r, lose)["tokens"]
    case("N17c_claim_override_carries_model_tokens", refresh(t), skip=True)
    # ---- arm S controls
    recS, _ = P.run_S(pS, mS, [d], "P1_reliability", with_hash=True)
    rs = recS[0]
    wS = os.path.join(W, "S1_s0.npz")

    def caseS(name, rec, skip=False):
        p = A.load_weights(wS, "S1")
        R = V.verify(json.loads(json.dumps(rec)), doc, p, C.weights_sha256(p), DEMO, skip, {})
        out[name] = dict(verdict="REJECTED" if R.failed else "VERIFIED", skip_replay=skip,
                         failing=sorted({x["check"] for x in R.failed}),
                         warns=[x["check"] for x in R.rows if x["status"] == "WARN"],
                         detail={x["check"]: x["detail"][:160] for x in R.failed})
        print(f"{name:46} {out[name]['verdict']:9} {out[name]['failing']}", flush=True)
    caseS("S0_silent_resolve_record_untampered", rs)
    t = copy.deepcopy(rs)
    t["evidence"] = t["evidence"][:-1]
    caseS("S1_candidate_sentence_omitted", refresh(t, False), skip=True)
    t = copy.deepcopy(rs)
    wrong = next(c["value"] for c in r["claims"] if c["value"] != (rs["answer"] or ""))
    off = None
    for e in t["evidence"]:
        if wrong in e["text"]:
            off = e["ev_offset"] + e["text"].index(wrong)
            db = e["byte_start"] + e["text"].index(wrong)
    if off is not None:
        t["output"]["text"] = wrong + "."
        t["output"]["tokens"] = [dict(kind="copy", c=ch, ev_ptr=off + i, doc_byte=db + i)
                                 for i, ch in enumerate(wrong)] + [dict(kind="label", c=".")]
        t["answer"], t["abstained"] = wrong, False
        caseS("S2_answer_changed_to_other_claims_value_citation_only", refresh(t, False),
              skip=True)
    t = copy.deepcopy(rs)
    t["claims"] = copy.deepcopy(r["claims"])
    caseS("S3_silent_resolve_record_carries_a_claim_list", refresh(t, False), skip=True)
    out["_sample"] = dict(doc=doc, X=X, claims=r["claims"], answer=r["answer"],
                          p2_answer=d["gold"]["P2_latest"]["answer"])
    A.dump(out, outp)
    if sample_dir:
        os.makedirs(sample_dir, exist_ok=True)
        picks = [("resolved_by_precedence", d, r), ("override_claim", d, ov[0]),
                 ("override_precedence", d, po[0]), ("silent_resolve_S1", d, rs)]
        for nm, dd, rr in picks:
            json.dump(rr, open(f"{sample_dir}/record_{nm}.json", "w"), indent=1, sort_keys=True)
            open(f"{sample_dir}/record_{nm}.doc.txt", "w").write(dd["doc"])
        # one unresolved and one value_negated record from the same eval set
        want = {"conflict_unresolved": None, "value_negated": None}
        for dd, rr in zip(items, recs):
            if rr["reason"] in want and want[rr["reason"]] is None and not E.gate(
                    rr, dd["doc"]).failed:
                want[rr["reason"]] = (dd, rr)
        for k, v in want.items():
            if v:
                json.dump(v[1], open(f"{sample_dir}/record_abstain_{k}.json", "w"), indent=1,
                          sort_keys=True)
                open(f"{sample_dir}/record_abstain_{k}.doc.txt", "w").write(v[0]["doc"])
    del claim_ents


if __name__ == "__main__":
    main()
