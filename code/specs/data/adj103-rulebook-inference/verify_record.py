"""Standalone CPU verifier for ADJ103 records (schema adj103.record/2).

    python verify_record.py RECORD.json --doc INPUT.txt \
        --stage1 stage1.npz --stage2 stage2.npz [--skip-replay]

Exit status 0 iff no check FAILs.  VERIFIED means: internally consistent and reproducible
against the SUPPLIED weights and document.  It is not proof that those are the intended
artifacts; pin them with --expect-weights-sha256 STAGE1,STAGE2 and
--expect-code-sha256.  WARN = flagged, not disqualifying.

Top-level checks
  a  weights SHA-256 of the supplied .npz files == record; adj103_core.py
     SHA-256 == record's code hash; the record's self-hash
  b  input bytes: SHA-256 and length
  k  chain structure: hop i asks about hop i-1's answer; k hops or an
     abstention that stops the chain; final answer == last hop's answer
  f  counterfactual: editing a sentence NO hop cites leaves every stage-2
     input, output and logits hash identical (stage 1's reaction reported)
Per hop h<i> (every output, including abstentions, is checked)
  d  evidence bytes == input bytes at the cited offsets, and each span is a
     whole sentence (a reviewer replacement must be signed and cite the
     original bytes' hash)
  s  stage 1 replay reproduces the cited selection and logits hash (or a
     signed reviewer selection override is valid)
  r  stage 2 replay FROM THE EVIDENCE ALONE reproduces text, pointers and
     logits hash bit-for-bit
  c  every copied token equals evidence[ptr] (and input[doc_byte])
  p  ADMISSIBLE POINTER: pointers must be exactly the parent-name slot of
     the evidence sentence that states "<name> has parent <answer>", found
     by an independent symbolic parser.  A right character cited from the
     wrong place (an identical name elsewhere, the query, a decoy) FAILS.
  y  SUPPORT: the symbolic parent of the asked name, derived from the cited
     evidence alone, must equal the answer; an abstention whose evidence
     does derive a parent is flagged (coverage loss)
  x  structure/bounds: well-formed fields, at most min(k, 64) hops, at most 32 evidence
     spans per hop; a malformed record is REJECTED with a FAIL row, never a traceback.
     Structural failures in a/b/k return early, before any model replay.
  e  necessity: dropping the supporting span must change an answered hop's
     output (else FAIL); other spans that are unnecessary are flagged
"""
import argparse
import hmac
import json
import os
import re
import sys
import time

import adj103_core as C
import pipeline as P

MAX_HOPS, MAX_SPANS = 64, 32
MAX_DOC_BYTES, MAX_RECORD_BYTES = 1 << 20, 4 << 20


class Res:
    def __init__(self):
        self.rows = []

    def add(self, name, status, detail="", t0=None, c0=None):
        self.rows.append(dict(
            check=name, status=status, detail=detail,
            wall_s=None if t0 is None else round(time.perf_counter() - t0, 4),
            cpu_s=None if c0 is None else round(time.process_time() - c0, 4)))

    @property
    def failed(self):
        return [r for r in self.rows if r["status"] == "FAIL"]


def category(check):
    """'h0.y.support' -> 'y', 'a.code' -> 'a'."""
    p = check.split(".")
    return p[1] if re.fullmatch(r"h\d+", p[0]) else p[0]


def symbolic_parent(texts, name):
    """Independent derivation of `name`'s parent from evidence sentences:
    (parent|None, span index, (a,b) parent-name slot, ambiguous?)."""
    found = []
    for i, t in enumerate(texts):
        pf = C.parse_fact(t)
        if pf and pf[1] == name:
            found.append((pf[0], i, pf[2]))
    if len({f[0] for f in found}) > 1:
        return None, None, None, True
    if not found:
        return None, None, None, False
    return found[0][0], found[0][1], found[0][2], False


def verify_hop(R, h, hop, doc, sha, seg, p1, p2, keys, skip_replay):
    pre = f"h{h}."
    t0, c0 = time.perf_counter(), time.process_time()
    name = hop["query"]["name"]
    ev, out, sel = hop["evidence"], hop["output"], hop["selection"]
    dok, off = True, 0
    for e in ev:
        s, t = e["byte_start"], e["byte_end"]
        if not (0 <= s < t <= len(doc)) or (s, t) not in seg:
            dok = False
            R.add(pre + "d.evidence_span", "FAIL",
                  f"[{s},{t}) is not a whole sentence of the input")
            continue
        if e["ev_offset"] != off:
            dok = False
            R.add(pre + "d.ev_offset", "FAIL", f"bad ev_offset {e['ev_offset']}!={off}")
        off += len(e["text"]) + 1
        if e["source"] == "model:stage1":
            if doc[s:t] != e["text"]:
                dok = False
                R.add(pre + "d.evidence_bytes", "FAIL",
                      f"[{s},{t}) input has {doc[s:t]!r}, record cites {e['text']!r}")
        else:
            body = P.text_payload(sha, s, t, e["text"])
            good = e["source"] in keys and hmac.compare_digest(
                e.get("signature", ""), P.sign(keys, e["source"], body)) \
                and e.get("original_sha256") == C.sha_bytes(doc[s:t].encode())
            if not good:
                dok = False
                R.add(pre + "d.reviewer_text", "FAIL",
                      f"bad signature/original for {e['source']}")
    if dok:
        R.add(pre + "d.evidence_bytes", "PASS",
              f"{len(ev)} span(s) match the input bytes (or are signed overrides)", t0, c0)
    texts = [e["text"] for e in ev]
    if sel["source"] == "override":
        body = P.sel_payload(sha, 1, name, sel["spans"])
        good = sel["by"] in keys and hmac.compare_digest(
            sel["signature"], P.sign(keys, sel["by"], body)) and \
            [[e["byte_start"], e["byte_end"]] for e in ev] == sel["spans"]
        R.add(pre + "s.selection_override", "PASS" if good else "FAIL",
              f"signed by {sel['by']}", t0, c0)
    elif not skip_replay:
        t1, c1 = time.perf_counter(), time.process_time()
        idx, hs = C.select_sentences(p1, [dict(doc=doc, k=1, X=name)], True)
        got = [list(seg[j]) for j in idx[0]]
        cited = [[e["byte_start"], e["byte_end"]] for e in ev]
        good = got == cited and hs[0] == sel["stage1_logits_sha256"]
        R.add(pre + "s.stage1_replay", "PASS" if good else "FAIL",
              f"replayed selection {got} vs cited {cited}; logits hash "
              f"{'equal' if hs[0] == sel['stage1_logits_sha256'] else 'DIFFERENT'}", t1, c1)
    if not skip_replay:
        t1, c1 = time.perf_counter(), time.process_time()
        rep = C.decode(p2, [C.ev_prefix(texts, 1, name)[0]], "ptr")[0]
        lh = C.logits_hash(p2, rep, "ptr")
        recptrs = [t.get("ev_ptr", -1) for t in out["tokens"]]
        good = (rep["text"] == out["text"] and rep["ptrs"] == recptrs
                and lh == out["logits_sha256"]
                and C.sha_bytes(rep["text"].encode()) == out["output_sha256"])
        R.add(pre + "r.stage2_replay", "PASS" if good else "FAIL",
              f"text {rep['text']!r} vs {out['text']!r}; ptrs "
              f"{'equal' if rep['ptrs'] == recptrs else 'DIFFERENT'}; logits hash "
              f"{'equal' if lh == out['logits_sha256'] else 'DIFFERENT'}", t1, c1)
    evs = " ".join(texts)
    cok = True
    for i, tk in enumerate(out["tokens"]):
        if tk["kind"] != "copy":
            continue
        p_ = tk["ev_ptr"]
        if not isinstance(p_, int) or isinstance(p_, bool) or not (0 <= p_ < len(evs)) \
                or evs[p_] != tk["c"]:
            cok = False
            R.add(pre + "c.copy_fidelity", "FAIL", f"token {i} {tk['c']!r} != evidence[{p_}]")
            continue
        # recompute where in the INPUT this evidence byte lives and require equality
        want = None
        for e in ev:
            if e["ev_offset"] <= p_ < e["ev_offset"] + len(e["text"]) \
                    and e["source"] == "model:stage1":
                want = e["byte_start"] + (p_ - e["ev_offset"])
        if tk.get("doc_byte") != want:
            cok = False
            R.add(pre + "c.copy_fidelity", "FAIL",
                  f"token {i}: doc_byte {tk.get('doc_byte')!r} != byte_start + (ev_ptr - "
                  f"ev_offset) = {want!r}")
        elif want is not None and doc[want] != tk["c"]:
            cok = False
            R.add(pre + "c.copy_fidelity", "FAIL", f"token {i} != input[{want}]")
    if "".join(t["c"] for t in out["tokens"]) != out["text"]:
        cok = False
        R.add(pre + "c.text", "FAIL", "tokens do not spell output.text")
    pa = C.parse_answer(out["text"])
    if out["answer"] != pa or out["abstained"] != (pa is None):
        cok = False
        R.add(pre + "c.answer_from_text", "FAIL",
              f"answer/abstained {out['answer']!r}/{out['abstained']!r} != recomputed "
              f"{pa!r}/{pa is None} from output.text")
    if cok:
        R.add(pre + "c.copy_fidelity", "PASS",
              "output[i]==evidence[ptr[i]]==input[doc_byte], doc_byte recomputed, "
              "answer recomputed from text", t0, c0)
    par, last, slot, amb = symbolic_parent(texts, name)
    answered = out["answer"] is not None
    if answered:
        if par != out["answer"]:
            R.add(pre + "y.support", "FAIL",
                  f"symbolic derivation from the cited evidence gives {par!r}, "
                  f"record answers {out['answer']!r}: evidence does not support the answer")
        else:
            R.add(pre + "y.support", "PASS",
                  f"span {last} states {name}'s parent is {par!r}", t0, c0)
        if par is not None:
            base = ev[last]["ev_offset"] + slot[0]
            want = list(range(base, base + len(out["answer"])))
            have = [t.get("ev_ptr", -1) for t in out["tokens"]][:len(want)]
            kinds = [t["kind"] for t in out["tokens"]]
            okp = (have == want and kinds[:len(want)] == ["copy"] * len(want)
                   and out["text"][:len(want)] == out["answer"])
            R.add(pre + "p.admissible_pointer", "PASS" if okp else "FAIL",
                  f"pointers {have[0]}..{have[-1]} = parent-name slot of the "
                  f"supporting sentence" if okp else
                  f"pointers {have} are not the parent-name slot {want} of the "
                  f"sentence that states the parent", t0, c0)
        else:
            R.add(pre + "p.admissible_pointer", "FAIL", "no derivation, nothing admissible")
    else:
        if par is not None:
            R.add(pre + "y.support", "WARN",
                  f"abstained but the cited evidence derives parent {par!r} "
                  "(coverage loss)", t0, c0)
        else:
            R.add(pre + "y.support", "PASS", "abstention: evidence states no parent", t0, c0)
        bad = [t for t in out["tokens"] if t["kind"] != "label"]
        R.add(pre + "p.admissible_pointer", "PASS" if not bad else "FAIL",
              "abstention emits labels only" if not bad else "abstention has copies", t0, c0)
    if not skip_replay:
        t1, c1 = time.perf_counter(), time.process_time()
        bad, flags = [], []
        for i in range(len(ev)):
            rest = texts[:i] + texts[i + 1:]
            r2 = C.decode(p2, [C.ev_prefix(rest, 1, name)[0]], "ptr")[0]
            changed = r2["text"] != out["text"]
            if answered and i == last and not changed:
                bad.append(i)
            elif not changed:
                flags.append(i)
        if bad:
            R.add(pre + "e.necessity", "FAIL", f"supporting span {bad} dropped, output unchanged")
        elif flags:
            R.add(pre + "e.necessity", "WARN",
                  f"span(s) {flags} unnecessary (output unchanged without them)", t1, c1)
        else:
            R.add(pre + "e.necessity", "PASS",
                  "every span is necessary (dropping it changes the output)", t1, c1)


def verify(rec, doc, p1, p2, keys, w1_hash, w2_hash, skip_replay=False, pins=None):
    """Never raises on a malformed record: any structural problem becomes a FAIL row."""
    R = Res()
    try:
        _verify(R, rec, doc, p1, p2, keys, w1_hash, w2_hash, skip_replay, pins or {})
    except (KeyError, TypeError, ValueError, IndexError, AttributeError, AssertionError) as ex:
        R.add("x.malformed", "FAIL", f"missing or ill-typed field: {type(ex).__name__}: {ex}")
    return R


def _verify(R, rec, doc, p1, p2, keys, w1_hash, w2_hash, skip_replay, pins):
    t0, c0 = time.perf_counter(), time.process_time()
    if not isinstance(rec, dict) or not isinstance(rec.get("hops"), list):
        R.add("x.malformed", "FAIL", "record is not an adj103.record/2 object with a hops list")
        return
    if p1 is None or p2 is None:        # unreadable weights: nothing can be replayed
        skip_replay = True
    m = rec["model"]
    R.add("a.weights_stage1", "PASS" if w1_hash == m["stage1"]["weights_sha256"] else "FAIL",
          f"file={str(w1_hash)[:12]} record={m['stage1']['weights_sha256'][:12]}", t0, c0)
    R.add("a.weights_stage2", "PASS" if w2_hash == m["stage2"]["weights_sha256"] else "FAIL",
          f"file={str(w2_hash)[:12]} record={m['stage2']['weights_sha256'][:12]}", t0, c0)
    R.add("a.code", "PASS" if C.code_sha256() == m["code_sha256"] else "FAIL",
          "adj103_core.py sha256", t0, c0)
    tr = rec["training"]
    R.add("a.training_block", "PASS" if all(
        tr[k_]["weights_sha256"] == m[k_]["weights_sha256"] for k_ in ("stage1", "stage2"))
        else "FAIL", "training block's final weights_sha256 == model block", t0, c0)
    for name, got, want in (("a.pin_weights_stage1", w1_hash, pins.get("w1")),
                            ("a.pin_weights_stage2", w2_hash, pins.get("w2")),
                            ("a.pin_code", C.code_sha256(), pins.get("code"))):
        if want:
            R.add(name, "PASS" if got == want else "FAIL",
                  f"expected {want[:12]}.. got {str(got)[:12]}..", t0, c0)
    R.add("a.record_hash", "PASS" if P.record_hash(rec) == rec["record_sha256"] else "FAIL",
          "record self-hash", t0, c0)
    db = doc.encode()
    ok = C.sha_bytes(db) == rec["input"]["sha256"] and len(db) == rec["input"]["length"]
    R.add("b.input_hash", "PASS" if ok else "FAIL", "sha256+length", t0, c0)
    sha = rec["input"]["sha256"]
    k, X = rec["input"]["query"]["k"], rec["input"]["query"]["name"]
    hops = rec["hops"]
    structural = []
    if not isinstance(k, int) or isinstance(k, bool) or k < 1:
        structural.append(f"k={k!r} is not a positive integer")
    elif len(hops) > min(k, MAX_HOPS):
        structural.append(f"{len(hops)} hop(s) > min(k={k}, {MAX_HOPS})")
    if not hops:
        structural.append("no hops")
    for i, h in enumerate(hops if len(hops) <= MAX_HOPS else []):
        if not isinstance(h["evidence"], list) or len(h["evidence"]) > MAX_SPANS:
            structural.append(f"hop {i} has more than {MAX_SPANS} evidence spans")
    if structural:
        R.add("x.bounds", "FAIL", "; ".join(structural), t0, c0)
        return
    signed = any(h["selection"]["source"] == "override" or any(
        e["source"] != "model:stage1" for e in h["evidence"]) for h in hops)
    if signed and keys is P.DEMO_KEYS:
        R.add("a.demo_keys", "WARN",
              "signatures were checked with the PUBLIC demo HMAC keys: they show the mechanism "
              "only, not authorship (real use needs asymmetric signatures)", t0, c0)
    # ---- k: chain structure
    prev, bad = X, []
    for i, h in enumerate(hops):
        if h["query"]["name"] != prev:
            bad.append(f"hop {i} asks about {h['query']['name']!r}, expected {prev!r}")
        a = h["output"]["answer"]
        if a is None and i != len(hops) - 1:
            bad.append(f"hop {i} abstained but the chain continues")
        prev = a
    full = len(hops) == k and hops[-1]["output"]["answer"] is not None
    if len(hops) > k or (len(hops) < k and hops[-1]["output"]["answer"] is not None):
        bad.append(f"{len(hops)} hop(s) for a k={k} query")
    if rec["answer"] != (hops[-1]["output"]["answer"] if full else None):
        bad.append("top-level answer != last hop's answer")
    if rec.get("answer") is not None and not isinstance(rec["answer"], str):
        bad.append("top-level answer is not a string")
    if rec["abstained"] != (rec["answer"] is None):
        bad.append("top-level abstained != (answer is None)")
    R.add("k.chain", "FAIL" if bad else "PASS",
          "; ".join(bad) or f"{len(hops)} hop(s): {X} -> " + " -> ".join(
              str(h['output']['answer']) for h in hops), t0, c0)
    if R.failed:       # structural failure in a/b/k: do not spend a replay on it
        return
    seg = C.segment(doc)
    for i, h in enumerate(hops):
        verify_hop(R, i, h, doc, sha, seg, p1, p2, keys, skip_replay)
    # ---- f: counterfactual on a sentence no hop cites
    if not skip_replay and all(h["selection"]["source"] == "model:stage1" for h in hops):
        t1, c1 = time.perf_counter(), time.process_time()
        cited = {(e["byte_start"], e["byte_end"]) for h in hops for e in h["evidence"]}
        others = [s for s in seg if s not in cited]
        if others:
            s, t = others[0]
            body = re.sub(r"[A-Z][a-z]+", lambda m_: m_.group(0)[::-1].capitalize(),
                          doc[s:t])[:t - s]
            d2 = doc[:s] + body + doc[t:]
            good, sel_same = True, True
            for h in hops:
                texts2 = [d2[e["byte_start"]:e["byte_end"]] for e in h["evidence"]]
                good &= texts2 == [e["text"] for e in h["evidence"]]
                r2 = C.decode(p2, [C.ev_prefix(texts2, 1, h["query"]["name"])[0]], "ptr")[0]
                good &= r2["text"] == h["output"]["text"] and \
                    C.logits_hash(p2, r2, "ptr") == h["output"]["logits_sha256"]
                i2 = C.select_sentences(p1, [dict(doc=d2, k=1, X=h["query"]["name"])])[0]
                sel_same &= [list(seg[j]) for j in i2] == \
                    [[e["byte_start"], e["byte_end"]] for e in h["evidence"]]
            R.add("f.counterfactual", "PASS" if good else "FAIL",
                  f"edited uncited sentence [{s},{t}) -> {body!r}: every hop's stage-2 input, "
                  f"output and logits hash unchanged={good}; stage 1 would "
                  f"{'keep' if sel_same else 'CHANGE'} its selections", t1, c1)
    return R


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("record")
    ap.add_argument("--doc", required=True)
    ap.add_argument("--stage1", required=True)
    ap.add_argument("--stage2", required=True)
    ap.add_argument("--keys", default=None)
    ap.add_argument("--skip-replay", action="store_true",
                    help="citation/support checks only (no model replay)")
    ap.add_argument("--expect-weights-sha256", default=None, metavar="STAGE1,STAGE2",
                    help="pin the two weights hashes (otherwise VERIFIED only means "
                         "consistent with whatever weights were supplied)")
    ap.add_argument("--expect-code-sha256", default=None,
                    help="pin the sha256 of adj103_core.py")
    ap.add_argument("--json", action="store_true")
    a = ap.parse_args()
    R = Res()
    rec = doc = None
    try:
        for path, cap, what in ((a.record, MAX_RECORD_BYTES, "record"),
                                (a.doc, MAX_DOC_BYTES, "doc")):
            if os.path.getsize(path) > cap:
                R.add("x.size", "FAIL", f"{what} file larger than {cap} bytes")
        if not R.failed:
            with open(a.record, encoding="utf-8") as f:
                rec = json.load(f)
            with open(a.doc, "rb") as f:
                doc = f.read().decode()
    except (OSError, ValueError) as ex:      # includes JSON and UTF-8 decode errors
        R.add("x.unreadable", "FAIL", f"{type(ex).__name__}: {ex}")
    pins = {}
    if a.expect_weights_sha256:
        pins["w1"], _, pins["w2"] = a.expect_weights_sha256.partition(",")
    pins["code"] = a.expect_code_sha256
    if not R.failed:
        if a.keys:
            with open(a.keys, encoding="utf-8") as f:
                keys = json.load(f)
        else:
            keys = P.DEMO_KEYS
        ws = []
        for path, kind in ((a.stage1, "cls"), (a.stage2, "ptr")):
            try:
                p = C.load_weights(path, kind)
                ws.append((p, C.weights_sha256(p)))
            except Exception as ex:  # noqa: BLE001 - any corrupt/tampered weights file
                ws.append((None, f"UNREADABLE({type(ex).__name__})"))
        R = verify(rec, doc, ws[0][0], ws[1][0], keys, ws[0][1], ws[1][1], a.skip_replay, pins)
        if any(w[0] is None for w in ws):
            R.add("a.weights_file", "FAIL", "weights file unreadable")
    if a.json:
        print(json.dumps(R.rows, indent=1))
    else:
        for r in R.rows:
            print(f"{r['status']:4} {r['check']:26} {r['detail']}")
    print("VERIFIED" if not R.failed else f"REJECTED ({len(R.failed)} failing check(s))")
    sys.exit(1 if R.failed else 0)


if __name__ == "__main__":
    main()
