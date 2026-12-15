"""Negative controls for the verifier: tamper with a good record / weights /
input and show the verifier REJECTS each, and which checks fire.

    python negative_controls.py WEIGHTS_DIR SEED OUT.json [SAMPLE_DIR]
Writes sample (untampered) records + their input documents to SAMPLE_DIR."""
import copy
import json
import os
import shutil
import sys
import tempfile

import numpy as np

import adj103_core as C
import evaluate as EV
import pipeline as P
import verify_record as V


def run_verify(rec, doc, w1, w2, skip=False, keys=None):
    ws = []
    for path, kind in ((w1, "cls"), (w2, "ptr")):
        try:
            p = C.load_weights(path, kind)
            ws.append((p, C.weights_sha256(p)))
        except Exception as ex:
            ws.append((None, f"UNREADABLE({type(ex).__name__})"))
    R = V.verify(rec, doc, ws[0][0], ws[1][0], keys or P.DEMO_KEYS,
                 ws[0][1], ws[1][1], skip)
    if any(w[0] is None for w in ws):
        R.add("a.weights_file", "FAIL", "weights file unreadable")
    return R


def refresh(rec):
    rec["record_sha256"] = P.record_hash(rec)
    return rec


def main():
    with tempfile.TemporaryDirectory() as tmp:
        run_all(tmp)


def run_all(tmp):
    wd, seed, outp = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    sample_dir = sys.argv[4] if len(sys.argv) > 4 else None
    M = EV.load(wd, seed)
    (p1, m1), (p2, m2) = M["stage1"], M["stage2"]
    w1, w2 = f"{wd}/stage1_s{seed}.npz", f"{wd}/stage2_s{seed}.npz"
    rng = np.random.default_rng(31)
    items = [C.gen_doc(rng, 2, "present", int(rng.integers(5, 8))) for _ in range(300)]
    recs, _, _ = P.run_I(p1, m1, p2, m2, items, P.DEMO_KEYS)
    good = None
    for d, r in zip(items, recs):
        if r["answer"] == d["answer"] and r["answer"]:
            segs = C.segment(d["doc"])
            cited = {(e["byte_start"], e["byte_end"]) for h in r["hops"] for e in h["evidence"]}
            other = [i for i, (s, e) in enumerate(segs)
                     if (s, e) not in cited and r["answer"] in d["doc"][s:e]]
            if other:
                good = (d, r, other[0])
                break
    if good is None:        # force an identical-substring decoy sentence
        for d, r in zip(items, recs):
            if r["answer"] == d["answer"] and r["answer"]:
                d = dict(d, doc=d["doc"] + f" {r['answer']} likes tea.")
                r = P.run_I(p1, m1, p2, m2, [d], P.DEMO_KEYS)[0][0]
                good = (d, r, len(C.segment(d["doc"])) - 1)
                break
    d, r, other = good
    doc = d["doc"]
    print("sample:", doc, "->", r["chain"])
    out = {}

    def case(name, rec, doc_=doc, wf1=w1, wf2=w2, skip=False):
        R = run_verify(rec, doc_, wf1, wf2, skip)
        out[name] = dict(verdict="REJECTED" if R.failed else "VERIFIED",
                         skip_replay=skip,
                         failing=sorted({x["check"] for x in R.failed}),
                         warns=[x["check"] for x in R.rows if x["status"] == "WARN"],
                         detail={x["check"]: x["detail"] for x in R.failed})
        print(f"{name:36} {out[name]['verdict']:9} {out[name]['failing']}", flush=True)
    case("N0_untampered", r)
    case("N0b_untampered_citation_only", r, skip=True)
    bad = os.path.join(tmp, "stage2_flip.npz")           # N1 raw byte flip
    shutil.copy(w2, bad)
    raw = bytearray(open(bad, "rb").read())
    raw[len(raw) // 2] ^= 0x01
    open(bad, "wb").write(bytes(raw))
    case("N1_weights_file_byte_flipped", r, wf2=bad)
    z = dict(np.load(w2))                                 # N1b valid file, tiny nudge
    k0 = sorted(z)[3]
    z[k0] = z[k0].copy()
    z[k0].flat[0] += 1e-3
    bad2 = os.path.join(tmp, "stage2_nudge.npz")
    np.savez(bad2, **z)
    case("N1b_weight_nudged_by_1e-3", r, wf2=bad2)
    t = copy.deepcopy(r)                                  # N2 shifted range
    e = t["hops"][0]["evidence"][0]
    e["byte_start"] += 1
    e["byte_end"] += 1
    case("N2_evidence_range_shifted", refresh(t))
    t = copy.deepcopy(r)                                  # N2b other real sentence
    s, e_ = C.segment(doc)[other]
    t["hops"][-1]["evidence"][-1].update(byte_start=s, byte_end=e_, text=doc[s:e_])
    case("N2b_evidence_other_real_sentence", refresh(t))
    t = copy.deepcopy(r)                                  # N3 edited output
    h = t["hops"][-1]
    h["output"].update(text="Zzz.", answer="Zzz",
                       tokens=[dict(c=c_, kind="label") for c_ in "Zzz."])
    t["answer"] = "Zzz"
    case("N3_output_edited_stale_hash", t)
    case("N3b_output_edited_hash_refreshed", refresh(t))
    t = copy.deepcopy(r)                                  # N4 identical substring
    h = t["hops"][-1]
    ans = h["output"]["answer"]
    s, e_ = C.segment(doc)[other]
    off = sum(len(x["text"]) + 1 for x in h["evidence"])
    h["evidence"].append(dict(byte_start=s, byte_end=e_, text=doc[s:e_],
                              source="model:stage1", ev_offset=off))
    j = doc[s:e_].index(ans)
    for i, tk in enumerate(h["output"]["tokens"][:len(ans)]):
        tk["ev_ptr"] = off + j + i
        tk["doc_byte"] = s + j + i
    case("N4_pointers_on_identical_substring", refresh(t), skip=True)
    case("N4b_same_with_full_replay", refresh(t))
    s, e_ = r["hops"][0]["evidence"][0]["byte_start"], r["hops"][0]["evidence"][0]["byte_end"]
    doc2 = doc[:s] + doc[s:e_].replace("is", "as", 1) + doc[e_:]
    case("N5_input_bytes_edited", r, doc_=doc2)
    t = copy.deepcopy(r)                                  # N6 unsupportive evidence
    s, e_ = C.segment(doc)[other]
    t["hops"][-1]["evidence"] = [dict(byte_start=s, byte_end=e_, text=doc[s:e_],
                                      source="model:stage1", ev_offset=0)]
    case("N6_evidence_does_not_support_answer", refresh(t), skip=True)
    t = copy.deepcopy(r)                                  # N7 broken chain link
    t["hops"][-1]["query"]["name"] = "Nobody"
    case("N7_chain_link_broken", refresh(t), skip=True)
    # N8: misleading doc_byte that points at the SAME character elsewhere in the input
    t = copy.deepcopy(r)
    tk = next(x for x in t["hops"][-1]["output"]["tokens"] if x["kind"] == "copy")
    alt = next(j for j, ch in enumerate(doc) if ch == tk["c"] and j != tk["doc_byte"])
    tk["doc_byte"] = alt
    case("N8_doc_byte_misleading_same_char", refresh(t), skip=True)
    # N9: a required field is missing -> clean REJECTED, not a traceback
    t = copy.deepcopy(r)
    del t["hops"][0]["output"]["tokens"]
    case("N9_missing_field", refresh(t))
    # N10: more hops than the query's k (and a replay would be wasted on it)
    t = copy.deepcopy(r)
    t["hops"].append(copy.deepcopy(t["hops"][-1]))
    case("N10_too_many_hops", refresh(t))
    # N11: output.answer / abstained contradict output.text (skip-replay must not be fooled)
    t = copy.deepcopy(r)
    t["hops"][-1]["output"]["answer"] = None
    t["hops"][-1]["output"]["abstained"] = True
    t["answer"], t["abstained"] = None, True       # keep the chain structurally consistent
    case("N11_answer_field_contradicts_text", refresh(t), skip=True)
    with open(outp, "w", encoding="utf-8") as f:
        json.dump(out, f, indent=1)
    if sample_dir:
        os.makedirs(sample_dir, exist_ok=True)
        picks = []
        for dd, rr in zip(items, recs):
            if len(picks) < 2 and rr["answer"] == dd["answer"] and dd["answer"]:
                picks.append((dd, rr))
        rng2 = np.random.default_rng(32)
        ab = [C.gen_doc(rng2, 2, kd, 6) for kd in ("hop_missing", "sibling", "noX")]
        for dd, rr in zip(ab, P.run_I(p1, m1, p2, m2, ab, P.DEMO_KEYS)[0]):
            picks.append((dd, rr))
        for n_, (dd, rr) in enumerate(picks):
            json.dump(rr, open(f"{sample_dir}/record_{n_}.json", "w"), indent=1, sort_keys=True)
            open(f"{sample_dir}/record_{n_}.doc.txt", "w").write(dd["doc"])


if __name__ == "__main__":
    main()
