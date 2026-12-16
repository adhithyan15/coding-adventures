"""Standalone verifier for ADJ106 case records (schema adj106.record/1).

    python verify_record.py RECORD.json --text INPUT.txt --weights W.npz [--skip-replay]
        [--rulebook PATH] [--keys KEYS.json]
        [--expect-weights-sha256 H] [--expect-code-sha256 H] [--expect-rulebook-sha256 H]

Exit status 0 iff no check FAILs.  VERIFIED means: the record is internally consistent and
reproducible against the SUPPLIED input, weights and rulebook.  It is not proof that those are
the intended artifacts: pin them with the --expect-* flags.  It trusts nothing the record
says about itself: every number is recomputed.

Checks
  x  well-formed, bounded size; a malformed record is REJECTED, never a traceback
  a  record self-hash
  b  input bytes: sha256 and length equal the record's
  c  artifacts: SHA-256 of the supplied weights, of adj106_core.py, of pipeline.py, of
     the rulebook and of the vocabulary file equal the record's (and any --expect pins)
  d  every admitted fact: closed vocabulary AND the strict byte check against the input
  e  gate: re-running the gate on the recorded candidates (after re-verifying and re-applying
     signed overrides) admits exactly the recorded facts and rejects exactly the recorded ones
  f  no contradiction among admitted item facts unless the case abstained as such
  g  rulebook: the SUPPLIED rulebook, run on the admitted facts, reproduces the recorded
     trace; the decision is the rulebook's category or the typed abstention it implies
  h  replay: the model re-run on the input reproduces every candidate (class, span, score) and
     the logits hash
  i  locality: editing one lowercase letter inside a window that holds no admitted fact leaves
     every other window's spans unchanged
"""

from __future__ import annotations

import argparse
import hashlib
import hmac
import importlib.util
import json
import os
import sys

import adj106_core as C
import pipeline as P

HERE = os.path.dirname(os.path.abspath(__file__))
MAX_RECORD_BYTES, MAX_DOC_BYTES = 8 << 20, 1 << 20


class Res:
    def __init__(self):
        self.rows = []

    def add(self, name, status, detail=""):
        self.rows.append(dict(check=name, status=status, detail=detail))

    @property
    def failed(self):
        return [r for r in self.rows if r["status"] == "FAIL"]


def strict_span(raw: bytes, s, e, q) -> bool:
    """Independent re-implementation of the strict check (README section 5)."""
    if type(s) is not int or type(e) is not int or type(q) is not str or not q:
        return False
    return 0 <= s < e <= len(raw) and raw[s:e] == q.encode("utf-8")


def load_module(name: str, path: str):
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def verify(rec, raw: bytes, params, weights_sha: str | None, keys: dict, skip_replay: bool,
           pins: dict | None = None, rulebook_path: str | None = None) -> Res:
    R = Res()
    pins = pins or {}
    rulebook_path = rulebook_path or C.RULEBOOK_PATH
    # ---------------------------------------------------------------- x structure
    try:
        assert isinstance(rec, dict) and rec.get("schema") == P.SCHEMA
        mb = rec["model"]["extractor"]
        _ = (rec["input"]["sha256"], rec["input"]["length"], rec["extraction"]["candidates"], rec["facts"],
             rec["gate"]["admitted"], rec["gate"]["rejected"], rec["rulebook"]["naranjo"], rec["decision"],
             rec["overrides"]["applied"], rec["model"]["rulebook_sha256"], rec["model"]["pipeline_sha256"],
             rec["model"]["vocabulary_sha256"], rec["record_sha256"])
        assert all(isinstance(f, dict) for f in rec["facts"] + rec["extraction"]["candidates"])
        assert isinstance(mb, dict)
    except (AssertionError, KeyError, TypeError) as ex:
        R.add("x.structure", "FAIL", f"malformed record ({type(ex).__name__}: {ex})")
        return R
    R.add("x.structure", "PASS", "schema and required fields present")
    # ---------------------------------------------------------------- a self hash
    ok = hmac.compare_digest(P.record_hash(rec), rec["record_sha256"])
    R.add("a.self_hash", "PASS" if ok else "FAIL", "record_sha256 " + ("matches" if ok else "does not match the contents"))
    # ---------------------------------------------------------------- b input
    sha = hashlib.sha256(raw).hexdigest()
    if sha != rec["input"]["sha256"] or len(raw) != rec["input"]["length"]:
        R.add("b.input", "FAIL", "supplied input differs from the input the record was made from")
        return R
    R.add("b.input", "PASS", f"sha256 and length ({len(raw)} bytes) match")
    # ---------------------------------------------------------------- c artifacts
    arts = [("c.pipeline", P.pipeline_sha256(), rec["model"]["pipeline_sha256"], None),
            ("c.rulebook", C.file_sha256(rulebook_path), rec["model"]["rulebook_sha256"], pins.get("rulebook")),
            ("c.vocabulary", C.file_sha256(P.COMMON_PATH), rec["model"]["vocabulary_sha256"], None)]
    if mb.get("kind") == "pointer-tagger":
        arts.append(("c.code", C.code_sha256(), mb.get("code_sha256"), pins.get("code")))
        arts.append(("c.weights", weights_sha, mb.get("weights_sha256"), pins.get("weights")))
    for name, have, want, pin in arts:
        good = have is not None and have == want and (pin is None or have == pin)
        R.add(name, "PASS" if good else "FAIL", f"supplied {str(have)[:16]}.. record {str(want)[:16]}.."
              + ("" if pin is None else f" pinned {pin[:16]}.."))
    rb = load_module("adj106_rb_verify", rulebook_path)
    # ---------------------------------------------------------------- d facts
    bad = []
    for f in rec["facts"]:
        why = P.vocab_problem(f)
        if why is None and not strict_span(raw, f.get("byte_start"), f.get("byte_end"), f.get("quote")):
            why = "span_not_input_bytes"
        if why:
            bad.append(f"{f.get('id')}:{why}")
    R.add("d.facts", "FAIL" if bad else "PASS",
          f"{len(bad)} bad fact(s): {bad[:4]}" if bad else f"{len(rec['facts'])} admitted fact(s): vocabulary ok, span == input bytes")
    # ---------------------------------------------------------------- e gate (+ overrides)
    applied = rec["overrides"]["applied"]
    ov_ok = True
    ovs = []
    for a in applied:
        o = a.get("override", {})
        if not P.signature_ok(keys, o) or not P.override_matches(o, sha, raw):
            ov_ok = False
        ovs.append(o)
    used_demo = any(o.get("by") in P.DEMO_KEYS and keys.get(o.get("by")) == P.DEMO_KEYS[o["by"]] for o in ovs)
    if ovs:
        R.add("e.overrides", "PASS" if ov_ok else "FAIL",
              f"{len(ovs)} applied override(s) carry valid signatures and match this input")
        if ov_ok and used_demo:
            R.add("e.demo_keys", "WARN", "overrides checked with the PUBLIC demo HMAC keys: signatures prove nothing about authorship")
    cands, applied2, _ig = P.apply_overrides(raw, sha, rec["extraction"]["candidates"], ovs, keys)
    admitted2, rejected2 = P.gate(raw, cands)
    same = ([f["id"] for f in admitted2] == rec["gate"]["admitted"] == [f.get("id") for f in rec["facts"]]
            and rejected2 == rec["gate"]["rejected"] and admitted2 == rec["facts"])
    R.add("e.gate", "PASS" if same else "FAIL",
          "gate re-run admits exactly the recorded facts" if same else "gate re-run differs from the recorded admitted/rejected sets")
    del applied2
    # ---------------------------------------------------------------- f contradiction
    ans, problems = rb.item_answers(rec["facts"])
    contra = [n for n, a in ans.items() if a == "contradiction"]
    d = rec["decision"]
    if contra and d.get("category") is not None:
        R.add("f.contradiction", "FAIL", f"items {contra} contradict each other but a category was answered")
    else:
        R.add("f.contradiction", "PASS", f"{len(contra)} contradictory item(s); " + ("abstained" if contra else "none"))
    # ---------------------------------------------------------------- g rulebook + decision
    ass = rb.assess_naranjo(rec["facts"])
    who = rb.assess_who_umc(rec["facts"])
    trace_ok = (json.dumps(ass, sort_keys=True) == json.dumps(rec["rulebook"]["naranjo"], sort_keys=True)
                and json.dumps(who, sort_keys=True) == json.dumps(rec["rulebook"]["who_umc"], sort_keys=True))
    sc = [f["score"] for f in rec["facts"] if f["predicate"] in P.COMMON.ITEM_PREDICATES and "score" in f]
    conf = min(sc) if sc else 1.0
    want_abs = ass["abstain"]
    if want_abs is None and conf < d.get("min_conf", 0.0):
        want_abs = "low_confidence"
    dec_ok = (d.get("abstain") == want_abs and d.get("category") == (None if want_abs else ass["category"])
              and d.get("category_if_forced") == ass["category_if_forced"] and d.get("confidence") == conf
              and (want_abs is None or want_abs in P.ABSTAIN_REASONS))
    R.add("g.rulebook_trace", "PASS" if trace_ok else "FAIL",
          "score/answers/interval/WHO-UMC recomputed from the admitted facts" if trace_ok else "recorded trace differs from the rulebook's")
    R.add("g.decision", "PASS" if dec_ok else "FAIL",
          f"decision = {d.get('category') or 'abstain:' + str(d.get('abstain'))} is what the rulebook implies"
          if dec_ok else f"recorded decision {d.get('category')}/{d.get('abstain')} != implied {ass['category']}/{want_abs}")
    # ---------------------------------------------------------------- h replay
    if mb.get("kind") != "pointer-tagger":
        R.add("h.replay", "WARN", f"extractor kind {mb.get('kind')!r} is not replayable here; the recorded candidates were gated and "
              "re-checked against the bytes (d, e) but their production was not reproduced")
    elif skip_replay or params is None:
        R.add("h.replay", "WARN", "replay skipped (--skip-replay or weights unreadable)")
    else:
        spans, lh = C.tag_document(params, raw)
        thr = mb.get("thresholds", {})
        want = []
        for sp in spans:
            grp = "item" if sp["cls"] < C.N_ITEM_CLASSES else "other"
            if not sp["score"] < thr.get(grp, 0.0):
                want.append((sp["cls"], sp["byte_start"], sp["byte_end"], round(sp["score"], 6)))
        got = []
        for f in rec["extraction"]["candidates"]:
            if str(f.get("id", "")).startswith("e") and "score" in f:
                got.append((C.class_of_fact(f), f["byte_start"], f["byte_end"], f["score"]))
        # the model's withheld spans must be exactly the spans below the threshold
        ok = want == got and lh == rec["extraction"]["info"].get("logits_sha256")
        R.add("h.replay", "PASS" if ok else "FAIL",
              f"{len(got)} candidate span(s) and the logits hash reproduced" if ok else "replay differs from the recorded candidates / logits hash")
        # ---------------------------------------------------------- i locality
        cited = [(f["byte_start"], f["byte_end"]) for f in rec["facts"]]
        free = [(s, e) for s, e in C.windows(raw) if not any(a < e and s < b for a, b in cited)]
        target = next(((s, e, i) for s, e in free for i in range(s, e) if 97 <= raw[i] <= 122), None)
        if target is None:
            R.add("i.locality", "WARN", "no window without admitted facts to edit")
        else:
            s, e, i = target
            raw2 = bytearray(raw)
            raw2[i] = ord("e") if raw[i] != ord("e") else ord("a")
            spans2, _ = C.tag_document(params, bytes(raw2))
            keep = lambda sps: [(x["cls"], x["byte_start"], x["byte_end"], x["score"]) for x in sps  # noqa: E731
                                if x["byte_end"] <= s or x["byte_start"] >= e]
            good = keep(spans) == keep(spans2)
            R.add("i.locality", "PASS" if good else "FAIL",
                  f"editing byte {i} (window [{s},{e}), no admitted fact) changed no span outside that window"
                  if good else "an edit in an unrelated window changed spans elsewhere")
    return R


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("record")
    ap.add_argument("--text", required=True)
    ap.add_argument("--weights")
    ap.add_argument("--rulebook")
    ap.add_argument("--keys")
    ap.add_argument("--skip-replay", action="store_true")
    ap.add_argument("--expect-weights-sha256")
    ap.add_argument("--expect-code-sha256")
    ap.add_argument("--expect-rulebook-sha256")
    ap.add_argument("--json", action="store_true")
    a = ap.parse_args()
    R = Res()
    rec = raw = params = wsha = None
    try:
        for path, cap, what in ((a.record, MAX_RECORD_BYTES, "record"), (a.text, MAX_DOC_BYTES, "text")):
            if os.path.getsize(path) > cap:
                R.add("x.size", "FAIL", f"{what} file larger than {cap} bytes")
        if not R.failed:
            with open(a.record, encoding="utf-8") as fh:
                rec = json.load(fh)
            with open(a.text, "rb") as fh:
                raw = fh.read()
            raw.decode("utf-8")
    except (OSError, ValueError) as ex:
        R.add("x.unreadable", "FAIL", f"{type(ex).__name__}: {ex}")
    if not R.failed:
        keys = json.load(open(a.keys)) if a.keys else P.DEMO_KEYS
        if a.weights:
            try:
                params = C.load_weights(a.weights)
                wsha = C.weights_sha256(params)
            except Exception as ex:  # noqa: BLE001 - any corrupt or tampered weights file
                R.add("c.weights_file", "FAIL", f"unreadable ({type(ex).__name__})")
        pins = dict(weights=a.expect_weights_sha256, code=a.expect_code_sha256, rulebook=a.expect_rulebook_sha256)
        R.rows += verify(rec, raw, params, wsha, keys, a.skip_replay, pins, a.rulebook).rows
    if a.json:
        print(json.dumps(R.rows, indent=1))
    else:
        for r in R.rows:
            print(f"{r['status']:4} {r['check']:18} {r['detail']}")
    print("VERIFIED" if not R.failed else f"REJECTED ({len(R.failed)} failing check(s))")
    sys.exit(1 if R.failed else 0)


if __name__ == "__main__":
    main()
