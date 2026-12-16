"""ADJ104 pipelines and records (schema ``adj104.record/1``).

Arm X ("extract, don't resolve")
    every segment of the document gets an entry in the record: either a
    PREFILTER skip (the sentence does not mention the queried name, decided by
    a regex the verifier re-runs) or a model extraction (label tokens + pointer
    copies, constrained to the closed grammar).  All claims are listed, each
    cited by byte span; the CPU rulebook (policy = data, digest in the record)
    resolves them or abstains with a typed reason.
Arm S ("silent resolve")
    one model sees the candidate sentences and emits only the resolved answer
    (copied by pointer) or ``none``.  Its record cites the candidate evidence
    and the copy pointers, but no claim listing: the dispute is not visible.

Overrides (signed local corrections, recorded in the record):
  claim override      replaces ONE sentence's extraction for ONE (document, name)
  precedence override pins which claim wins for ONE (document, name)
Neither changes any weight.
"""
import hashlib
import hmac

import adj104_core as A

C = A.C
SCHEMA = "adj104.record/1"
# Public demo HMAC keys (see ADJ103: symmetric, so they prove the MECHANISM only).
DEMO_KEYS = {"reviewer:carol": b"adj104 demo key carol".hex(),
             "reviewer:dave": b"adj104 demo key dave".hex()}


def sign(keys, who, payload):
    return hmac.new(bytes.fromhex(keys[who]), C.canon(payload).encode(),
                    hashlib.sha256).hexdigest()


def claim_payload(sha, X, idx, ext):
    return dict(kind="claim_override", input_sha256=sha, name=X, sentence=idx,
                rel=ext["rel"], pol=ext.get("pol"), src=ext.get("src"),
                corr=ext.get("corr"), value_span=ext.get("value_span"))


def prec_payload(sha, X, policy_id, winner_idx):
    return dict(kind="precedence_override", input_sha256=sha, name=X,
                policy_id=policy_id, winner=winner_idx)


def record_hash(rec):
    r = {k: v for k, v in rec.items() if k != "record_sha256"}
    return C.sha_bytes(C.canon(r).encode())


def policy_block(pid):
    spec = A.POLICIES[pid]
    return dict(id=pid, version=spec["version"], spec=spec,
                digest_sha256=A.policy_digest(spec))


def claims_digest(claims):
    return C.sha_bytes(C.canon(claims).encode())


def tok_records(r, sent, s0):
    """Token ids -> record tokens.  Copies carry the evidence offset and the
    recomputed input byte; labels carry their closed-set name."""
    out = []
    for tok, ptr in zip(r["toks"], r["ptrs"]):
        if ptr >= 0:
            out.append(dict(kind="copy", c=sent[ptr], ev_ptr=ptr, doc_byte=s0 + ptr))
        else:
            out.append(dict(kind="label", label=A.LABN.get(tok, "eos" if tok == A.EOS
                                                           else f"?{tok}")))
    return out


def extract_all(pX, items, cache, with_hash):
    """Run the extractor on every distinct (candidate sentence, name).  The
    cache is keyed by the exact bytes the model sees, so identical inputs are
    decoded once and are provably identical (same bytes -> same output)."""
    need = []
    for d in items:
        for (s, e) in C.segment(d["doc"]):
            t = d["doc"][s:e]
            if A.mentions(t, d["X"]) and (t, d["X"]) not in cache and (t, d["X"]) not in need:
                need.append((t, d["X"]))
    outs = A.decode_X(pX, need)
    for (t, X), r in zip(need, outs):
        lab = A.parse_X(r, t)
        cache[(t, X)] = dict(r=r, lab=lab, score=r["score"], toks=r["toks"], ptrs=r["ptrs"],
                             lh=A.logits_hash(pX, r, True, A.L_X) if with_hash else None)
    return cache


def sentence_entries(d, sha, cache, claim_over, keys):
    X, doc = d["X"], d["doc"]
    ents = []
    for i, (s, e) in enumerate(C.segment(doc)):
        t = doc[s:e]
        ent = dict(idx=i, byte_start=s, byte_end=e, text=t)
        if not A.mentions(t, X):
            ent.update(candidate=False, source="prefilter", rel="none", tokens=[])
            ents.append(ent)
            continue
        ov = (claim_over or {}).get((sha, X, i))
        if ov:
            ex = dict(ov["ext"])
            ent.update(candidate=True, source=ov["by"], rel=ex["rel"], tokens=[],
                       signature=sign(keys, ov["by"], claim_payload(sha, X, i, ex)),
                       original_sha256=C.sha_bytes(t.encode()))
            if ex["rel"] == "parent":
                a, b = ex["value_span"]
                ent.update(pol=ex["pol"], src=ex["src"], corr=ex["corr"], value=t[a:b],
                           value_span=[a, b], value_bytes=[s + a, s + b])
            ents.append(ent)
            continue
        c = cache[(t, X)]
        ent.update(candidate=True, source="model:X", tokens=tok_records(c["r"], t, s),
                   logits_sha256=c["lh"],
                   output_sha256=C.sha_bytes(str(c["toks"]).encode()))
        lab = c["lab"]
        if lab is None:
            ent.update(rel="unmapped", invalid_output=True)
        elif lab["rel"] == "parent":
            a = c["ptrs"][4]
            nm = lab["value"]
            ent.update(rel="parent", pol=lab["pol"], src=lab["src"], corr=lab["corr"],
                       value=nm, value_span=[a, a + len(nm)],
                       value_bytes=[s + a, s + a + len(nm)])
        else:
            ent.update(rel=lab["rel"])
        ents.append(ent)
    return ents


def derive_claims(ents, pol):
    out = []
    for e in ents:
        if e["rel"] == "parent":
            out.append(dict(id=e["idx"], value=e["value"], pol=e["pol"], src=e["src"],
                            corr=e["corr"] == "corr", pos=e["byte_start"],
                            tier=pol["tier"][e["src"]],
                            value_bytes=e["value_bytes"]))
    return out


def decide(claims, pol, prec_over, sha, X, keys):
    """Rulebook, or a signed precedence override that pins the winner."""
    res = A.resolve([{k: v for k, v in c.items() if k not in ("tier", "value_bytes")}
                     for c in claims], pol)
    res = dict(res, source="rulebook")
    if prec_over and (sha, X) in prec_over:
        o = prec_over[(sha, X)]
        w = next((c for c in claims if c["id"] == o["winner"] and c["pol"] == "pos"), None)
        res = dict(answer=w["value"] if w else None, abstained=w is None,
                   reason=None if w else "no_claim", winner=[o["winner"]],
                   overridden=sorted(c["id"] for c in claims if c["id"] != o["winner"]),
                   disputed=res["disputed"], trace="reviewer-pinned winner",
                   source="override", by=o["by"],
                   signature=sign(keys, o["by"], prec_payload(sha, X, pol["id"], o["winner"])))
    return res


def model_block(m):
    return dict(weights_sha256=m["weights_sha256"], param_count=m["param_count"],
                arch=m["arch"], code_sha256=A.code_sha256())


def run_X(pX, mX, items, policy_id, keys=DEMO_KEYS, cache=None, claim_over=None,
          prec_over=None, with_hash=True):
    cache = {} if cache is None else cache
    extract_all(pX, [d for d in items], cache, with_hash)
    pol = A.POLICIES[policy_id]
    recs = []
    for d in items:
        sha = C.sha_bytes(d["doc"].encode())
        ents = sentence_entries(d, sha, cache, claim_over, keys)
        claims = derive_claims(ents, pol)
        dec = decide(claims, pol, prec_over, sha, d["X"], keys)
        rec = dict(
            schema=SCHEMA, arm="X",
            input=dict(sha256=sha, length=len(d["doc"].encode()),
                       query=dict(slot="parent_of_record", name=d["X"]),
                       query_text=A.qtext(d["X"])),
            policy=policy_block(policy_id),
            sentences=ents, claims=claims, claims_sha256=claims_digest(claims),
            resolution=dec, answer=dec["answer"], abstained=dec["answer"] is None,
            reason=dec["reason"], model=model_block(mX), training=mX,
            numerics=C.numerics())
        rec["record_sha256"] = record_hash(rec)
        recs.append(rec)
    return recs, cache


def run_S(pS, mS, items, policy_id, with_hash=True):
    """Silent-resolve arm: evidence = the sentences that mention the name; the
    answer is copied from them or 'none'.  No claims, no resolution trace."""
    pres, evs = [], []
    for d in items:
        segs = C.segment(d["doc"])
        ev, off = [], 0
        for (s, e) in segs:
            t = d["doc"][s:e]
            if A.mentions(t, d["X"]):
                ev.append(dict(byte_start=s, byte_end=e, text=t, ev_offset=off,
                               source="prefilter"))
                off += len(t) + 1
        evs.append(ev)
        pres.append(" ".join(e["text"] for e in ev) + A.qtext(d["X"]))
    outs = A.decode_free(pS, pres, A.L_S, True, 14)
    recs = []
    for d, ev, r in zip(items, evs, outs):
        sha = C.sha_bytes(d["doc"].encode())
        txt = r["text"]
        ans = txt[:-1] if txt.endswith(".") and txt != "none." and len(txt) > 1 else None
        toks = []
        for ch, ptr in zip(txt, r["ptrs"]):
            if ptr < 0:
                toks.append(dict(kind="label", c=ch))
                continue
            db = None
            for e in ev:
                if e["ev_offset"] <= ptr < e["ev_offset"] + len(e["text"]):
                    db = e["byte_start"] + ptr - e["ev_offset"]
            toks.append(dict(kind="copy", c=ch, ev_ptr=ptr, doc_byte=db))
        rec = dict(
            schema=SCHEMA, arm="S",
            input=dict(sha256=sha, length=len(d["doc"].encode()),
                       query=dict(slot="parent_of_record", name=d["X"]),
                       query_text=A.qtext(d["X"])),
            policy=policy_block(policy_id),
            evidence=ev, claims=[], output=dict(
                text=txt, tokens=toks, eos=r["eos"], output_sha256=C.sha_bytes(txt.encode()),
                logits_sha256=A.logits_hash(pS, r, True, A.L_S) if with_hash else None),
            answer=ans, abstained=ans is None, reason=None,
            model=model_block(mS), training=mS, numerics=C.numerics())
        rec["record_sha256"] = record_hash(rec)
        recs.append(rec)
    return recs, [r["score"] for r in outs]


def dependency_index(recs):
    """premise -> record ids.  Premises: a sentence's extraction for a name
    ('claim', doc sha, name, sentence idx) for every CANDIDATE sentence the
    record consulted, and ('slot', doc sha, name)."""
    idx = {}
    for i, r in enumerate(recs):
        sha, X = r["input"]["sha256"], r["input"]["query"]["name"]
        for e in r["sentences"]:
            if e["candidate"]:
                idx.setdefault(("claim", sha, X, e["idx"]), set()).add(i)
        idx.setdefault(("slot", sha, X), set()).add(i)
    return idx


def claims_of(rec):
    return [{k: v for k, v in c.items() if k not in ("tier", "value_bytes")}
            for c in rec["claims"]]
