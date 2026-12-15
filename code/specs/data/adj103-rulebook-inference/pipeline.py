"""ADJ103 arm I pipeline: per hop, stage 1 (evidence selection) -> stage 2
(parent name by pointer from the evidence only); a k-hop query is answered by
a deterministic CPU loop of k such hops (the composition is code, the hop is
the model).  Output: one replayable JSON record per answer, with a sub-record
per hop.

Also hosts the reviewer-override machinery (signed local corrections that are
recorded in the audit trail) and the dependency index used to predict, from
records alone, which outputs a correction can change.
"""

import hashlib
import hmac
import json

import adj103_core as C

SCHEMA = "adj103.record/2"
# Demo HMAC keys (hex).  Public on purpose: this experiment demonstrates the
# *mechanism* of reviewer-signed overrides only.  HMAC is SYMMETRIC: whoever can
# verify a signature can also forge it, so these signatures prove nothing about
# authorship.  Real use needs asymmetric signatures (e.g. Ed25519: reviewers hold
# private keys in an HSM/keyring, the verifier holds only public keys).  The
# verifier emits a WARN row `a.demo_keys` whenever these keys check an override.
DEMO_KEYS = {"reviewer:alice": "61646a3130332064656d6f206b657920616c696365",
             "reviewer:bob": "61646a3130332064656d6f206b657920626f62"}


def sign(keys, who, payload):
    return hmac.new(bytes.fromhex(keys[who]), C.canon(payload).encode(),
                    hashlib.sha256).hexdigest()


def sel_payload(sha, k, X, spans):
    return dict(kind="selection", input_sha256=sha, k=k, name=X,
                spans=[list(s) for s in spans])


def text_payload(sha, s, e, text):
    return dict(kind="text", input_sha256=sha, byte_start=s, byte_end=e,
                text=text)


def model_block(p1, m1, p2, m2):
    return dict(
        stage1=dict(weights_sha256=m1["weights_sha256"],
                    param_count=m1["param_count"], arch=m1["arch"]),
        stage2=dict(weights_sha256=m2["weights_sha256"],
                    param_count=m2["param_count"], arch=m2["arch"]),
        code_sha256=C.code_sha256())


def build_evidence(doc, sha, spans, text_over, keys):
    ev, off = [], 0
    for (s, e) in spans:
        orig = doc[s:e]
        ent = dict(byte_start=s, byte_end=e, text=orig, source="model:stage1",
                   ev_offset=off)
        ov = text_over.get((sha, s, e)) if text_over else None
        if ov:
            ent.update(text=ov["text"], source=ov["by"],
                       original_sha256=C.sha_bytes(orig.encode()),
                       signature=sign(keys, ov["by"],
                                      text_payload(sha, s, e, ov["text"])))
        ev.append(ent)
        off += len(ent["text"]) + 1
    return ev


def evidence_string(ev):
    return " ".join(e["text"] for e in ev)


def run_I(p1, m1, p2, m2, items, keys, cache=None, sel_over=None,
          text_over=None, with_hash=True):
    """items: dicts with doc,k,X.  Hop h asks 'who is <current name>\'s
    parent?' of stage 1 (select evidence) then stage 2 (copy the name, or
    'none').  Returns (records, cache, per-item min-confidence scores).
    cache: stage-1 results keyed (input sha, hop name); stage 1 never sees
    overrides, so it can be reused across counterfactual re-runs."""
    cache = {} if cache is None else cache
    n = len(items)
    shas = [C.sha_bytes(d["doc"].encode()) for d in items]
    cur = [d["X"] for d in items]
    hops = [[] for _ in range(n)]
    alive = [True] * n
    scores = [1.0] * n
    for h in range(max(d["k"] for d in items)):
        act = [i for i in range(n) if alive[i] and h < items[i]["k"]]
        if not act:
            break
        uniq = {}
        for i in act:
            if (shas[i], cur[i]) not in cache:
                uniq.setdefault((shas[i], cur[i]), i)
        if uniq:
            ks = list(uniq)
            its = [dict(doc=items[uniq[k_]]["doc"], k=1, X=k_[1]) for k_ in ks]
            sels, hs = C.select_sentences(p1, its, with_hash=True)
            for k_, s_, h_ in zip(ks, sels, hs):
                cache[k_] = (s_, h_)
        evs, ovs, prefixes = [], [], []
        for i in act:
            d = items[i]
            sel, _ = cache[(shas[i], cur[i])]
            sp = C.segment(d["doc"])
            o = (sel_over or {}).get((shas[i], cur[i]))
            use = [tuple(x) for x in o["spans"]] if o else [sp[j] for j in sel]
            ev = build_evidence(d["doc"], shas[i], use, text_over, keys)
            evs.append(ev)
            ovs.append(o)
            prefixes.append(evidence_string(ev) + C.qtext(1, cur[i]))
        outs = C.decode(p2, prefixes, "ptr")
        for i, ev, o, r in zip(act, evs, ovs, outs):
            hops[i].append(hop_record(items[i], shas[i], cur[i], ev, o, r,
                                      cache[(shas[i], cur[i])][1], p2, keys,
                                      with_hash))
            scores[i] = min(scores[i], r["score"])
            a = C.parse_answer(r["text"])
            if a is None:
                alive[i] = False
            else:
                cur[i] = a
    recs = []
    mb = model_block(p1, m1, p2, m2)
    for i, d in enumerate(items):
        hs_ = hops[i]
        full = len(hs_) == d["k"] and hs_[-1]["output"]["answer"] is not None
        ans = hs_[-1]["output"]["answer"] if full else None
        rec = dict(
            schema=SCHEMA,
            input=dict(sha256=shas[i], length=len(d["doc"].encode()),
                       query=dict(k=d["k"], name=d["X"]),
                       query_text=C.qtext(d["k"], d["X"])),
            hops=hs_, chain=[x["output"]["answer"] for x in hs_],
            answer=ans, abstained=ans is None, model=mb,
            training=dict(stage1=m1, stage2=m2), numerics=C.numerics())
        rec["record_sha256"] = record_hash(rec)
        recs.append(rec)
    return recs, cache, scores


def hop_record(d, sha, name, ev, o, r, s1hash, p2, keys, with_hash):
    ans = C.parse_answer(r["text"])
    toks = []
    for ch, ptr in zip(r["text"], r["ptrs"]):
        if ptr < 0:
            toks.append(dict(c=ch, kind="label"))
            continue
        db = None
        for e in ev:
            if e["ev_offset"] <= ptr < e["ev_offset"] + len(e["text"]) \
                    and e["source"] == "model:stage1":
                db = e["byte_start"] + ptr - e["ev_offset"]
        toks.append(dict(c=ch, kind="copy", ev_ptr=ptr, doc_byte=db))
    sel = dict(source="model:stage1", stage1_logits_sha256=s1hash)
    if o:
        sel = dict(source="override", by=o["by"],
                   spans=[list(x) for x in o["spans"]],
                   signature=sign(keys, o["by"], sel_payload(
                       sha, 1, name, o["spans"])))
    return dict(
        query=dict(k=1, name=name), selection=sel, evidence=ev,
        output=dict(text=r["text"], answer=ans, abstained=ans is None,
                    tokens=toks,
                    output_sha256=C.sha_bytes(r["text"].encode()),
                    logits_sha256=C.logits_hash(p2, r, "ptr")
                    if with_hash else None))


def record_hash(rec):
    r = {k: v for k, v in rec.items() if k != "record_sha256"}
    return C.sha_bytes(C.canon(r).encode())


def dependency_index(recs):
    """premise -> set of record ids that cite it in any hop.  Premises:
    evidence spans (input hash + byte range) and per-hop selection
    decisions (input hash + the name asked about)."""
    idx = {}
    for i, r in enumerate(recs):
        sha = r["input"]["sha256"]
        for h in r["hops"]:
            for e in h["evidence"]:
                idx.setdefault(("span", sha, e["byte_start"], e["byte_end"]),
                               set()).add(i)
            idx.setdefault(("selection", sha, h["query"]["name"]),
                           set()).add(i)
    return idx


def dump(o, path):
    json.dump(o, open(path, "w"), indent=1, sort_keys=True)
