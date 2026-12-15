"""Standalone CPU verifier for ADJ104 records (schema adj104.record/1).

    python verify104.py RECORD.json --doc INPUT.txt --weights model.npz [--skip-replay]
           [--expect-weights-sha256 H] [--expect-code-sha256 H] [--expect-policy-sha256 H]

It EXTENDS the ADJ103 verifier (``verify_record.py``, reused for the result
table, bounds constants and exit convention) and weakens none of its checks;
each ADJ103 check is kept, re-expressed for a per-sentence extractor:

  ADJ103 check                          ADJ104 counterpart
  a  weights / code / training / hash   a.* (+ a.policy: the precedence policy
                                          digest and spec must be the reviewed ones)
  b  input bytes                        b.input_hash
  k  chain structure                    m.coverage (the sentence list tiles the
                                          document segmentation exactly)
  d  evidence bytes == input bytes,     s<i>.d.evidence_bytes (whole sentences;
     whole sentences, signed overrides   signed claim overrides carry the
                                          original sentence's hash)
  r  stage-2 replay from evidence       s<i>.r.replay (tokens, pointers, logits
                                          hash, bit-for-bit)
  c  copy fidelity incl. doc_byte       s<i>.c.copy_fidelity (doc_byte recomputed)
  p  admissible pointer                 s<i>.p.admissible_pointer (exactly the
                                          parent-name slot found by the reader)
  y  support                            s<i>.y.support / y.attr
  e  necessity                          n.necessity (dropping a winning claim
                                          must change an answered decision)
  f  counterfactual                     f.counterfactual (editing a sentence that
                                          does not mention the name changes nothing)
  x  bounds / malformed -> FAIL row     x.bounds, x.malformed (never a traceback)

New for ADJ104 (contradictory sources):
  g  grammar: output tokens are exactly  REL (POL SRC CORR NAME+)? EOS  with
     labels from the closed sets; an out-of-vocabulary label is a FAIL
  m.omitted_claim: the independent reader finds a claim about the name in a
     sentence the extractor labelled none/unmapped (a DROPPED claim)
  m.claims: the record's claim list is exactly what the sentence entries
     derive (a claim cannot be removed or invented after the fact), and its
     digest matches
  n.resolution: the rulebook re-run on the listed claims under the cited
     policy reproduces the decision (winner, overridden, typed abstention)
  a.policy: policy spec == reviewed policy table, digest recomputed

Arm S records (silent resolve) are checked with the same d/r/c/p/y checks on
their candidate evidence plus n.cpu_resolution (the CPU rulebook on the
independently parsed premises must agree with the model's answer), and a WARN
m.no_claim_listing: such a record cannot show which premises conflict.

Exit status 0 iff no check FAILs.  VERIFIED = internally consistent and
reproducible against the SUPPLIED weights/document; pin the hashes to bind it
to intended artifacts.
"""
import argparse
import hmac
import json
import os
import re
import sys
import time

import adj104_core as A
import pipeline104 as P

# isort: split
# verify_record lives in ../adj103-rulebook-inference/, which adj104_core puts
# on sys.path; it must therefore be imported after adj104_core.
import verify_record as V  # noqa: E402

C = A.C
MAX_SENT, MAX_CLAIMS = 256, 64
MAX_WEIGHTS_BYTES, MAX_KEYS_BYTES = 8 << 20, 1 << 16
Res, category = V.Res, V.category


def verify(rec, doc, p, whash, keys, skip_replay=False, pins=None):
    """Never raises on a malformed record: any structural problem becomes a FAIL row."""
    R = Res()
    try:
        _verify(R, rec, doc, p, whash, keys, skip_replay, pins or {})
    except (KeyError, TypeError, ValueError, IndexError, AttributeError, AssertionError,
            RecursionError, OverflowError, RuntimeError, MemoryError) as ex:
        R.add("x.malformed", "FAIL", f"missing or ill-typed field: {type(ex).__name__}: {ex}")
    return R


def _top(R, rec, doc, p, whash, pins, t0, c0):
    """Checks shared by both arms (a, b, policy, bounds)."""
    m = rec["model"]
    R.add("a.weights", "PASS" if whash == m["weights_sha256"] else "FAIL",
          f"file={str(whash)[:12]} record={m['weights_sha256'][:12]}", t0, c0)
    R.add("a.code", "PASS" if A.code_sha256() == m["code_sha256"] else "FAIL",
          "adj103_core.py + adj104_core.py sha256", t0, c0)
    R.add("a.training_block",
          "PASS" if rec["training"]["weights_sha256"] == m["weights_sha256"] else "FAIL",
          "training block's final weights_sha256 == model block", t0, c0)
    for name, got, want in (("a.pin_weights", whash, pins.get("w")),
                            ("a.pin_code", A.code_sha256(), pins.get("code")),
                            ("a.pin_policy", rec["policy"]["digest_sha256"], pins.get("policy"))):
        if want:
            R.add(name, "PASS" if got == want else "FAIL",
                  f"expected {want[:12]}.. got {str(got)[:12]}..", t0, c0)
    R.add("a.record_hash", "PASS" if P.record_hash(rec) == rec["record_sha256"] else "FAIL",
          "record self-hash", t0, c0)
    pol = rec["policy"]
    dig = A.policy_digest(pol["spec"])
    known = A.POLICIES.get(pol["id"])
    bad = []
    if dig != pol["digest_sha256"]:
        bad.append("digest does not match the recorded spec")
    if known is None:
        bad.append(f"unknown policy id {pol['id']!r}")
    elif pol["spec"] != known or A.policy_digest(known) != pol["digest_sha256"]:
        bad.append("recorded policy spec/digest differ from the reviewed policy table")
    R.add("a.policy", "FAIL" if bad else "PASS",
          "; ".join(bad) or f"{pol['id']} v{pol['spec']['version']} digest {dig[:12]}", t0, c0)
    db = doc.encode()
    ok = C.sha_bytes(db) == rec["input"]["sha256"] and len(db) == rec["input"]["length"]
    R.add("b.input_hash", "PASS" if ok else "FAIL", "sha256+length", t0, c0)


def _verify(R, rec, doc, p, whash, keys, skip_replay, pins):
    t0, c0 = time.perf_counter(), time.process_time()
    if not isinstance(rec, dict) or rec.get("schema") != P.SCHEMA:
        R.add("x.malformed", "FAIL", "not an adj104.record/1 object")
        return
    arm = rec["arm"]
    if arm not in ("X", "S"):
        R.add("x.malformed", "FAIL", f"unknown arm {arm!r}")
        return
    if p is None or skip_replay:
        R.add("x.replay_skipped", "WARN",
              "model replay did NOT run (--skip-replay or unreadable weights): outputs were not "
              "reproduced, only citations/support/resolution were checked", t0, c0)
        skip_replay = True
    X = rec["input"]["query"]["name"]
    if not isinstance(X, str) or not re.fullmatch(r"[A-Z][a-z]+", X):
        R.add("x.bounds", "FAIL", f"query name {X!r} is not a name", t0, c0)
        return
    lst = rec["sentences"] if arm == "X" else rec["evidence"]
    if not isinstance(lst, list) or len(lst) > MAX_SENT or \
            not isinstance(rec["claims"], list) or len(rec["claims"]) > MAX_CLAIMS:
        R.add("x.bounds", "FAIL", f"more than {MAX_SENT} sentences or {MAX_CLAIMS} claims "
              "(or not lists)", t0, c0)
        return
    _top(R, rec, doc, p, whash, pins, t0, c0)
    signed = (arm == "X" and (any(e["source"] not in ("model:X", "prefilter") for e in lst)
                              or rec["resolution"]["source"] == "override"))
    if signed and keys is P.DEMO_KEYS:
        R.add("a.demo_keys", "WARN",
              "signatures were checked with the PUBLIC demo HMAC keys: they show the mechanism "
              "only, not authorship (real use needs asymmetric signatures)", t0, c0)
    if R.failed:          # structural failure in a/b/policy: do not spend a replay on it
        return
    if arm == "X":
        _verify_X(R, rec, doc, p, keys, skip_replay, X, t0, c0)
    else:
        _verify_S(R, rec, doc, p, skip_replay, X, t0, c0)


# ------------------------------------------------------------------ arm X ---

def _tokens_to_ids(tokens):
    ids, ptrs = [], []
    for t in tokens:
        if t["kind"] == "copy":
            ids.append(A.STOI[t["c"]])
            ptrs.append(t["ev_ptr"])
        else:
            ids.append(A.EOS if t["label"] == "eos" else A.LAB[t["label"]])
            ptrs.append(-1)
    return ids, ptrs


def check_grammar(R, pre, tokens, t0, c0):
    """g: REL (POL SRC CORR NAME+)? EOS with every label in its closed set."""
    names = [t["label"] if t["kind"] == "label" else "<copy>" for t in tokens]
    bad = None
    if not names or names[-1] != "eos":
        bad = "output does not end with EOS"
    elif names[0] in ("none", "unmapped"):
        bad = None if len(names) == 2 else "extra tokens after a non-claim label"
    elif names[0] == "parent":
        if len(names) < 6 or names[1] not in A.POL_SET or names[2] not in A.SRC_SET \
                or names[3] not in A.CORR_SET or any(n != "<copy>" for n in names[4:-1]):
            bad = f"claim does not follow POL SRC CORR NAME+ EOS: {names}"
    else:
        bad = f"first label {names[0]!r} is not in the closed relation set {list(A.REL_SET)}"
    R.add(pre + "g.grammar", "FAIL" if bad else "PASS",
          bad or "output is a word of the closed grammar", t0, c0)
    return bad is None


def check_sentence(R, e, X, doc, sha, p, keys, skip_replay):
    pre = f"s{e['idx']}."
    t0, c0 = time.perf_counter(), time.process_time()
    s, t, text = e["byte_start"], e["byte_end"], e["text"]
    sl = A.sentence_label(text, X)
    if e["source"] != "model:X":                      # a signed reviewer override
        ex = dict(rel=e["rel"], pol=e.get("pol"), src=e.get("src"), corr=e.get("corr"),
                  value_span=e.get("value_span"))
        good = e["source"] in keys and hmac.compare_digest(
            e.get("signature", ""), P.sign(keys, e["source"], P.claim_payload(
                sha, X, e["idx"], ex))) and e.get("original_sha256") == C.sha_bytes(
            text.encode())
        good = good and e.get("tokens") == [] and e["rel"] in A.REL_SET
        R.add(pre + "d.reviewer_claim", "PASS" if good else "FAIL",
              f"signed by {e['source']}; no model tokens; relation in the closed set", t0, c0)
        if e["rel"] == "parent":
            a, b = e["value_span"]
            okv = 0 <= a < b <= len(text) and text[a:b] == e["value"] and re.fullmatch(
                r"[A-Z][a-z]+", e["value"]) and e["value_bytes"] == [s + a, s + b] \
                and e["pol"] in A.POL_SET and e["src"] in A.SRC_SET and e["corr"] in A.CORR_SET
            R.add(pre + "p.admissible_pointer", "PASS" if okv else "FAIL",
                  "override value slot is a name at the cited bytes" if okv else
                  "override value slot / labels are not a name at the cited bytes", t0, c0)
            if sl is None:
                R.add(pre + "y.support", "WARN",
                      "signed override states a claim the symbolic reader cannot read "
                      "(human judgment recorded at its own trust tier)", t0, c0)
            elif (sl["value"], sl["pol"], sl["src"], sl["corr"]) != (
                    e["value"], e["pol"], e["src"], e["corr"]):
                R.add(pre + "y.attr", "WARN",
                      f"signed override differs from the symbolic reader: {sl} vs {ex}", t0, c0)
        elif sl is not None:
            R.add(pre + "m.omitted_claim", "WARN",
                  "signed override removes a claim the symbolic reader sees", t0, c0)
        return
    gram = check_grammar(R, pre, e["tokens"], t0, c0)
    if not gram:                       # out-of-vocabulary label / not a grammar word: stop here
        ok = doc[s:t] == text
        R.add(pre + "d.evidence_bytes", "PASS" if ok else "FAIL",
              "sentence bytes match the input" if ok else f"input has {doc[s:t]!r}", t0, c0)
        return
    ids, recptrs = _tokens_to_ids(e["tokens"])
    # d: evidence bytes (the cited sentence IS the whole evidence of this extraction)
    ok = doc[s:t] == text
    R.add(pre + "d.evidence_bytes", "PASS" if ok else "FAIL",
          "sentence bytes match the input" if ok else f"input has {doc[s:t]!r}", t0, c0)
    # r: replay from the evidence alone
    if not skip_replay and gram:
        t1, c1 = time.perf_counter(), time.process_time()
        rep = A.decode_X(p, [(text, X)])[0]
        lh = A.logits_hash(p, rep, True, A.L_X)
        good = rep["toks"] == ids and rep["ptrs"] == recptrs and lh == e["logits_sha256"] \
            and C.sha_bytes(str(rep["toks"]).encode()) == e["output_sha256"]
        R.add(pre + "r.replay", "PASS" if good else "FAIL",
              f"tokens {'equal' if rep['toks'] == ids else 'DIFFERENT'}; pointers "
              f"{'equal' if rep['ptrs'] == recptrs else 'DIFFERENT'}; logits hash "
              f"{'equal' if lh == e['logits_sha256'] else 'DIFFERENT'}", t1, c1)
    # c: copy fidelity with doc_byte recomputed
    cok = True
    for i, tk in enumerate(e["tokens"]):
        if tk["kind"] != "copy":
            continue
        q = tk["ev_ptr"]
        if not isinstance(q, int) or isinstance(q, bool) or not (0 <= q < len(text)) \
                or text[q] != tk["c"]:
            cok = False
            R.add(pre + "c.copy_fidelity", "FAIL", f"token {i} {tk['c']!r} != evidence[{q}]")
        elif tk.get("doc_byte") != s + q:
            cok = False
            R.add(pre + "c.copy_fidelity", "FAIL",
                  f"token {i}: doc_byte {tk.get('doc_byte')!r} != byte_start + ev_ptr = {s + q}")
        elif doc[s + q] != tk["c"]:
            cok = False
            R.add(pre + "c.copy_fidelity", "FAIL", f"token {i} != input[{s + q}]")
    spelled = "".join(tk["c"] for tk in e["tokens"] if tk["kind"] == "copy")
    labs = [tk["label"] for tk in e["tokens"] if tk["kind"] == "label" and tk["label"] != "eos"]
    claim = bool(labs) and labs[0] == "parent"
    want = dict(rel=labs[0] if labs else None)
    if claim and len(labs) == 4:
        want.update(pol=labs[1], src=labs[2], corr=labs[3], value=spelled)
    if claim and len(labs) == 4 and spelled:
        a0 = next((tk["ev_ptr"] for tk in e["tokens"] if tk["kind"] == "copy"), None)
        want.update(value_span=[a0, a0 + len(spelled)],
                    value_bytes=[s + a0, s + a0 + len(spelled)])
        if doc[s + a0:s + a0 + len(spelled)] != spelled:
            cok = False
            R.add(pre + "c.copy_fidelity", "FAIL", "claim value bytes differ from the input")
    for k, v in want.items():
        if e.get(k) != v:
            cok = False
            R.add(pre + "c.entry_from_tokens", "FAIL",
                  f"entry field {k}={e.get(k)!r} but the tokens spell {v!r}")
    if cok:
        R.add(pre + "c.copy_fidelity", "PASS",
              "output[i]==evidence[ptr]==input[doc_byte], doc_byte recomputed, entry == tokens",
              t0, c0)
    # y / p / m.omitted_claim: the independent reader
    if e["rel"] == "parent":
        if sl is None:
            R.add(pre + "y.support", "FAIL",
                  "the symbolic reader finds no claim about the name in this sentence "
                  "(wrong person, unknown source phrase or not a claim)", t0, c0)
        else:
            diff = [k for k in ("value", "pol", "src", "corr") if sl[k] != e.get(k)]
            R.add(pre + "y.attr" if diff else pre + "y.support", "FAIL" if diff else "PASS",
                  f"extraction differs from the symbolic reader on {diff}: reader={sl}"
                  if diff else f"reader agrees: {sl['value']} {sl['pol']} {sl['src']} "
                               f"{sl['corr']}", t0, c0)
            a, b = sl["value_span"]
            okp = recptrs[4:4 + (b - a)] == list(range(a, b)) and len(spelled) == b - a
            R.add(pre + "p.admissible_pointer", "PASS" if okp else "FAIL",
                  f"pointers {a}..{b - 1} are the parent-name slot of the sentence" if okp
                  else f"pointers {recptrs[4:-1]} are not the parent-name slot {a}..{b - 1}",
                  t0, c0)
    else:
        if sl is not None:
            R.add(pre + "m.omitted_claim", "FAIL",
                  f"extractor says {e['rel']!r} but the symbolic reader finds the claim "
                  f"{sl['value']!r} ({sl['pol']}, {sl['src']}) about {X!r}: a claim was dropped",
                  t0, c0)
        else:
            R.add(pre + "m.omitted_claim", "PASS", "no claim about the name in this sentence",
                  t0, c0)
        bad = [tk for tk in e["tokens"] if tk["kind"] == "copy"]
        R.add(pre + "p.admissible_pointer", "PASS" if not bad else "FAIL",
              "non-claim emits labels only" if not bad else "non-claim has copies", t0, c0)


def _verify_X(R, rec, doc, p, keys, skip_replay, X, t0, c0):
    sha = rec["input"]["sha256"]
    segs = C.segment(doc)
    ents = rec["sentences"]
    bad = []
    if len(ents) != len(segs):
        bad.append(f"{len(ents)} sentence entries for {len(segs)} segments")
    for i, (e, sg) in enumerate(zip(ents, segs)):
        if e["idx"] != i or (e["byte_start"], e["byte_end"]) != sg or \
                e["text"] != doc[sg[0]:sg[1]]:
            bad.append(f"entry {i} is not segment {i} of the input")
        elif e["candidate"] != A.mentions(doc[sg[0]:sg[1]], X):
            bad.append(f"entry {i}: candidate flag differs from the recomputed prefilter")
    R.add("m.coverage", "FAIL" if bad else "PASS",
          "; ".join(bad[:4]) or f"{len(ents)} entries tile the {len(segs)} sentence segments; "
          "prefilter recomputed", t0, c0)
    if bad:
        return
    for e in ents:
        if not e["candidate"]:
            if e["rel"] != "none" or e["source"] != "prefilter" or e["tokens"]:
                R.add(f"s{e['idx']}.m.prefilter", "FAIL", "non-candidate entry is not a skip")
            continue
        check_sentence(R, e, X, doc, sha, p, keys, skip_replay)
    pol = rec["policy"]["spec"]
    derived = P.derive_claims(ents, pol)
    dig_ok = P.claims_digest(rec["claims"]) == rec["claims_sha256"]
    R.add("m.claims", "PASS" if derived == rec["claims"] and dig_ok else "FAIL",
          f"{len(derived)} claim(s) derived from the sentence entries; record lists "
          f"{len(rec['claims'])}; digest {'ok' if dig_ok else 'MISMATCH'}"
          if derived != rec["claims"] or not dig_ok else
          f"all {len(derived)} claim(s) listed, digest ok", t0, c0)
    dec = P.decide(derived, pol, None, sha, X, keys)
    res = rec["resolution"]
    if res["source"] == "override":
        # Rebuild the WHOLE resolution from the verified claims, the verified policy and the
        # signed winner; every recorded field (answer, abstained, reason, winner, overridden,
        # disputed, trace, signer, signature) must equal the rebuild, so nothing outside the
        # signed payload (input, name, policy, winner) can be edited.
        w = res.get("winner")
        okw = isinstance(w, list) and len(w) == 1 and isinstance(w[0], int) \
            and not isinstance(w[0], bool) and res.get("by") in keys
        rebuilt = P.decide(derived, pol, {(sha, X): dict(by=res["by"], winner=w[0])},
                           sha, X, keys) if okw else None
        sig_ok = okw and hmac.compare_digest(str(res.get("signature", "")),
                                             rebuilt["signature"])
        good = bool(sig_ok) and rebuilt == res and any(
            c["id"] == w[0] and c["pol"] == "pos" for c in derived)
        diff = [k for k in (rebuilt or {}) if rebuilt.get(k) != res.get(k)] if okw else ["winner"]
        R.add("n.precedence_override", "PASS" if good else "FAIL",
              f"signed by {res.get('by')}; resolution rebuilt from the signed winner equals the "
              f"record" if good else f"signature/winner invalid or recorded resolution differs "
              f"from the rebuild in {diff}", t0, c0)
    else:
        same = res.get("source") == "rulebook" and all(
            res.get(k) == dec[k] for k in
            ("answer", "abstained", "reason", "winner", "overridden", "disputed", "trace"))
        R.add("n.resolution", "PASS" if same else "FAIL",
              f"rulebook {pol['id']} re-run on the listed claims gives "
              f"{dec['answer']!r}/{dec['reason']}; record has "
              f"{res.get('answer')!r}/{res.get('reason')}", t0, c0)
    top_ok = rec["answer"] == res["answer"] and rec["abstained"] == (rec["answer"] is None) \
        and rec["reason"] == res["reason"]
    R.add("n.top_level", "PASS" if top_ok else "FAIL",
          "answer/abstained/reason == resolution", t0, c0)
    # e: necessity at the decision level
    if res["answer"] is not None and res["source"] == "rulebook":
        t1, c1 = time.perf_counter(), time.process_time()
        plain = [{k: v for k, v in c.items() if k not in ("tier", "value_bytes")}
                 for c in derived]
        rest = [c for c in plain if c["id"] not in res["winner"]]
        gone = A.resolve(rest, pol)["answer"] != res["answer"]
        flags = [w for w in res["winner"] if A.resolve(
            [c for c in plain if c["id"] != w], pol)["answer"] == res["answer"]]
        if not gone:
            R.add("n.necessity", "FAIL", "removing every winning claim leaves the answer", t1, c1)
        elif flags and len(res["winner"]) > 1:
            R.add("n.necessity", "WARN",
                  f"winning claim(s) {flags} redundant (an agreeing claim supports the same "
                  "value)", t1, c1)
        else:
            R.add("n.necessity", "PASS", "dropping the winning claim changes the decision",
                  t1, c1)
    # f: counterfactual on a sentence that does not mention the name
    if not skip_replay and res["source"] == "rulebook" and all(
            e["source"] in ("model:X", "prefilter") for e in ents):
        others = [e for e in ents if not e["candidate"]]
        if others:
            t1, c1 = time.perf_counter(), time.process_time()
            e0 = others[0]
            body = re.sub(r"[A-Z][a-z]+", lambda m_: m_.group(0)[::-1].capitalize(),
                          e0["text"])[:len(e0["text"])]
            d2 = doc[:e0["byte_start"]] + body + doc[e0["byte_end"]:]
            r2, _ = P.run_X(p, rec["training"], [dict(doc=d2, X=X)], pol["id"], keys,
                            with_hash=False)
            good = r2[0]["claims_sha256"] == rec["claims_sha256"] and \
                r2[0]["answer"] == rec["answer"] and r2[0]["reason"] == rec["reason"]
            R.add("f.counterfactual", "PASS" if good else "FAIL",
                  f"edited sentence {e0['idx']} (does not mention {X}) -> {body!r}: claims and "
                  f"decision unchanged={good}", t1, c1)


# ------------------------------------------------------------------ arm S ---

def _verify_S(R, rec, doc, p, skip_replay, X, t0, c0):
    ev, out = rec["evidence"], rec["output"]
    if rec["claims"] != []:
        R.add("x.s_claims", "FAIL", "an arm-S record must not carry a claim list", t0, c0)
        return
    segs = C.segment(doc)
    cand = [sg for sg in segs if A.mentions(doc[sg[0]:sg[1]], X)]
    bad, off = [], 0
    if [(e["byte_start"], e["byte_end"]) for e in ev] != cand:
        bad.append("evidence spans != the sentences that mention the name "
                   "(a candidate sentence was omitted or invented)")
    for e in ev:
        if e["text"] != doc[e["byte_start"]:e["byte_end"]]:
            bad.append(f"evidence [{e['byte_start']},{e['byte_end']}) bytes differ from the input")
        if e["ev_offset"] != off:
            bad.append("bad ev_offset")
        off += len(e["text"]) + 1
    R.add("d.evidence_bytes", "FAIL" if bad else "PASS",
          "; ".join(bad[:3]) or f"{len(ev)} candidate sentence(s) match the input bytes", t0, c0)
    if bad:
        return
    texts = [e["text"] for e in ev]
    if not skip_replay:
        t1, c1 = time.perf_counter(), time.process_time()
        rep = A.decode_free(p, [" ".join(texts) + A.qtext(X)], A.L_S, True, 14)[0]
        lh = A.logits_hash(p, rep, True, A.L_S)
        recp = [t.get("ev_ptr", -1) for t in out["tokens"]]
        good = rep["text"] == out["text"] and rep["ptrs"] == recp and \
            lh == out["logits_sha256"]
        R.add("r.replay", "PASS" if good else "FAIL",
              f"text {rep['text']!r} vs {out['text']!r}; logits hash "
              f"{'equal' if lh == out['logits_sha256'] else 'DIFFERENT'}", t1, c1)
    evs = " ".join(texts)
    cok = True
    for i, tk in enumerate(out["tokens"]):
        if tk["kind"] != "copy":
            continue
        q = tk["ev_ptr"]
        want = None
        for e in ev:
            if isinstance(q, int) and e["ev_offset"] <= q < e["ev_offset"] + len(e["text"]):
                want = e["byte_start"] + q - e["ev_offset"]
        if not isinstance(q, int) or isinstance(q, bool) or not (0 <= q < len(evs)) \
                or evs[q] != tk["c"] or tk.get("doc_byte") != want or doc[want] != tk["c"]:
            cok = False
            R.add("c.copy_fidelity", "FAIL", f"token {i} {tk['c']!r}: pointer/doc_byte invalid")
    if "".join(t["c"] for t in out["tokens"]) != out["text"]:
        cok = False
        R.add("c.text", "FAIL", "tokens do not spell output.text")
    txt = out["text"]
    pa = txt[:-1] if txt.endswith(".") and txt != "none." and len(txt) > 1 else None
    if rec["answer"] != pa or rec["abstained"] != (pa is None):
        cok = False
        R.add("c.answer_from_text", "FAIL", "answer/abstained contradict output.text")
    if cok:
        R.add("c.copy_fidelity", "PASS", "copies equal evidence and input bytes", t0, c0)
    pol = rec["policy"]["spec"]
    claims, slots = [], {}
    for i, e in enumerate(ev):
        sl = A.sentence_label(e["text"], X)
        if sl:
            claims.append(dict(id=i, value=sl["value"], pol=sl["pol"], src=sl["src"],
                               corr=sl["corr"] == "corr", pos=e["byte_start"]))
            slots[i] = (e["ev_offset"] + sl["value_span"][0], sl["value"])
    dec = A.resolve(claims, pol)
    if rec["answer"] is not None:
        have = [t.get("ev_ptr", -1) for t in out["tokens"]][:len(rec["answer"])]
        okp = any(v == rec["answer"] and have == list(range(o, o + len(v)))
                  for o, v in slots.values())
        R.add("p.admissible_pointer", "PASS" if okp else "FAIL",
              "pointers are the parent-name slot of a claim sentence stating the answer" if okp
              else f"pointers {have} are not the value slot of any claim sentence for "
                   f"{rec['answer']!r}", t0, c0)
    if dec["answer"] == rec["answer"]:
        R.add("n.cpu_resolution", "PASS",
              f"CPU rulebook on the independently parsed premises agrees: {dec['answer']!r}"
              f"/{dec['reason']}", t0, c0)
    elif rec["answer"] is None:
        R.add("n.cpu_resolution", "WARN",
              f"model abstained but the CPU rulebook answers {dec['answer']!r} (coverage loss)",
              t0, c0)
    else:
        R.add("n.cpu_resolution", "FAIL",
              f"model answers {rec['answer']!r} but the CPU rulebook on the cited premises "
              f"gives {dec['answer']!r}/{dec['reason']}", t0, c0)
    R.add("m.no_claim_listing", "WARN",
          "silent-resolve record: the competing claims are not listed, so a wrong answer cannot "
          "be traced to the disputed premise from the record alone", t0, c0)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("record")
    ap.add_argument("--doc", required=True)
    ap.add_argument("--weights", required=True)
    ap.add_argument("--keys", default=None)
    ap.add_argument("--skip-replay", action="store_true")
    ap.add_argument("--expect-weights-sha256", default=None)
    ap.add_argument("--expect-code-sha256", default=None)
    ap.add_argument("--expect-policy-sha256", default=None)
    ap.add_argument("--json", action="store_true")
    a = ap.parse_args()
    R = Res()
    rec = doc = None
    try:
        for path, cap, what in ((a.record, V.MAX_RECORD_BYTES, "record"),
                                (a.doc, V.MAX_DOC_BYTES, "doc")):
            if os.path.getsize(path) > cap:
                R.add("x.size", "FAIL", f"{what} file larger than {cap} bytes")
        if not R.failed:
            with open(a.record, encoding="utf-8") as f:
                rec = json.load(f)
            with open(a.doc, "rb") as f:
                doc = f.read().decode()
    except (OSError, ValueError) as ex:
        R.add("x.unreadable", "FAIL", f"{type(ex).__name__}: {ex}")
    for path, cap, what in ((a.weights, MAX_WEIGHTS_BYTES, "weights"),
                            (a.keys, MAX_KEYS_BYTES, "keys")):
        if path and os.path.exists(path) and os.path.getsize(path) > cap:
            R.add("x.size", "FAIL", f"{what} file larger than {cap} bytes")
    pins = dict(w=a.expect_weights_sha256, code=a.expect_code_sha256,
                policy=a.expect_policy_sha256)
    if not R.failed:
        keys = P.DEMO_KEYS
        if a.keys:
            with open(a.keys, encoding="utf-8") as f:
                keys = json.load(f)
        p, wh = None, "UNREADABLE"
        try:
            arm = rec["model"]["arch"]["arm"]
            p = A.load_weights(a.weights, arm)
            wh = C.weights_sha256(p)
        except Exception as ex:  # noqa: BLE001 - corrupt/tampered weights or record
            wh = f"UNREADABLE({type(ex).__name__})"
        R = verify(rec, doc, p, wh, keys, a.skip_replay, pins)
        if p is None:
            R.add("a.weights_file", "FAIL", "weights file unreadable")
    if a.json:
        print(json.dumps(R.rows, indent=1))
    else:
        for r in R.rows:
            print(f"{r['status']:4} {r['check']:28} {r['detail']}")
    print("VERIFIED" if not R.failed else f"REJECTED ({len(R.failed)} failing check(s))")
    sys.exit(1 if R.failed else 0)


if __name__ == "__main__":
    main()
