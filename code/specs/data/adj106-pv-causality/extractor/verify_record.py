"""Standalone verifier for ADJ106 case records (schema adj106.record/1).

    python verify_record.py RECORD.json --text INPUT.txt --weights W.npz
        --thresholds THR.json [--overrides OVERRIDES.json --keys KEYS.json]
        [--expect-kind pointer-tagger] [--expect-weights-sha256 H] [--expect-code-sha256 H]
        [--expect-rulebook-sha256 H] [--rulebook PATH] [--train-meta META.json | --allow-unpinned-training]
        [--skip-replay | --allow-unreplayable] [--allow-demo-keys] [--json]

Exit status 0 iff no check FAILs, the record was fully replayed with real keys and its training
metadata was pinned (or --allow-unpinned-training).
VERIFIED means: internally consistent and reproduced against the SUPPLIED input, weights,
thresholds, overrides, keys and rulebook.  It is not proof that those are the intended artifacts:
pin them with the --expect-* flags.  The verifier takes NOTHING that controls what it checks from
the record: not the extractor kind, not the thresholds, not the override set, not the keys.

Operator-supplied trust anchors
  --expect-kind          what the record must be (default: pointer-tagger when any replay input
                         or pin is given, otherwise whatever the record says, but then it cannot be
                         replayed and the run exits non-zero unless --allow-unreplayable)
  --thresholds FILE      {"item": x, "other": y}: the thresholds the extractor ran with
  --overrides FILE       the AUTHORITATIVE list of signed overrides; the record's `overrides` section
                         must equal exactly what applying this list to the recorded candidates gives
  --keys FILE            HMAC keys of reviewers; without it any override is ignored (and an
                         override-bearing record FAILs).  --allow-demo-keys uses the PUBLIC demo keys
                         and forces a non-zero exit.
  --min-conf X           the abstention threshold the record must have been made with (default 0.0); a record
                         with another value FAILs, so min_conf is never taken from the record
  --train-meta FILE      the training meta json; pins model.extractor (training, arch) exactly.  Without it
                         those fields are printed as not covered and the run exits 4, unless
                         --allow-unpinned-training (then exit 0 with the disclosure on the verdict line)
  --rulebook PATH        an alternative rulebook; read once, hashed, and EXECUTED ONLY if its hash
                         equals the pin (--expect-rulebook-sha256) or the checkout's own rulebook

Exit codes: 0 verified; 1 rejected; 2 verified but not replayed (unreplayable kind / --skip-replay);
3 verified only with the public demo keys; 4 verified and replayed, but the training metadata was not
pinned (no --train-meta and no --allow-unpinned-training).

`numerics` (dtype, backend, XLA flags, library versions, devices) is machine-dependent and is never
replayed: it is KNOWN-EXCLUDED, by design, from what VERIFIED covers.  It must still be a closed set of
short printable ASCII strings (at most NUMERICS_MAX_CHARS each), so it cannot carry a payload; with
every anchor supplied the verdict is a plain VERIFIED.

Every JSON file is read strictly: duplicate keys, NaN / Infinity and numbers that overflow to infinity
(``1e400``) are errors.  ``--json`` prints exactly one JSON object on stdout (rows, verdict, exit code).

Checks
  x  well-formed (every nested type checked) and bounded size; malformed -> REJECTED, never a traceback
  a  record self-hash;  b  input bytes;  c  artifact hashes (weights, code, pipeline, rulebook, vocabulary)
  d  every admitted fact: closed vocabulary AND strict byte check against the input
  e  overrides + gate: applying the operator's overrides to the recorded candidates and gating
     reproduces the recorded `overrides`, `gate`, `facts` and `item_states`
  f  no contradiction among admitted item facts unless the case abstained as such
  g  rulebook: the (hash-checked) rulebook run on the admitted facts reproduces the trace and decision
  h  replay: the WHOLE record is rebuilt with the pinned weights and operator thresholds and the
     extraction (candidates, withheld, info), item states, facts, gate, trace and decision must be equal,
     field for field, in order
  i  locality: editing one lowercase letter inside a window that holds no admitted fact leaves every
     other window's spans unchanged
"""

from __future__ import annotations

import argparse
import hashlib
import hmac
import json
import math
import os
import re
import sys
import types

import adj106_core as C
import pipeline as P

MAX_RECORD_BYTES, MAX_DOC_BYTES, MAX_SMALL_BYTES = 8 << 20, 1 << 20, 1 << 20
SECTIONS = ("input", "extraction", "overrides", "gate", "facts", "item_states", "rulebook", "decision")


class Res:
    def __init__(self):
        self.rows = []
        self.unreplayed = False
        self.demo_keys_used = False
        self.training_unpinned = False       # replayed, but no --train-meta pinned model.extractor.training / arch
        self.unverified: list[str] = []      # fields VERIFIED does not cover

    def add(self, name, status, detail=""):
        self.rows.append(dict(check=name, status=status, detail=detail))

    @property
    def failed(self):
        return [r for r in self.rows if r["status"] == "FAIL"]

    def verdict(self, allow_unreplayable=False, allow_demo_keys=False, allow_unpinned_training=False) -> tuple[str, int]:
        if self.failed:
            return f"REJECTED ({len(self.failed)} failing check(s))", 1
        if self.demo_keys_used:
            return "VERIFIED ONLY WITH THE PUBLIC DEMO KEYS (signatures prove nothing)", 3
        if self.unreplayed and not allow_unreplayable:
            return "NOT REPLAYED (exit 2; pass --allow-unreplayable to accept)", 2
        if self.training_unpinned and not allow_unpinned_training:
            return ("TRAINING NOT PINNED (exit 4): replayed, but model.extractor.training / arch were not checked; pass "
                    "--train-meta FILE, or --allow-unpinned-training to accept"), 4
        if self.unverified:
            return "VERIFIED, except these fields which VERIFIED does not cover: " + ", ".join(self.unverified), 0
        return "VERIFIED", 0


def read_capped(path: str, cap: int) -> bytes:
    """Read at most ``cap`` bytes; a file (or FIFO, or /dev/zero) with more is an error.
    ``os.path.getsize`` is useless for special files, so the bound is on the bytes actually read."""
    with open(path, "rb") as fh:
        data = fh.read(cap + 1)
    if len(data) > cap:
        raise ValueError(f"{path}: more than {cap} bytes")
    return data


def _no_dups(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError(f"duplicate JSON key {k!r}")
        d[k] = v
    return d


def _no_const(name):
    raise ValueError(f"non-finite JSON constant {name}")


def _finite_float(text: str) -> float:
    """``parse_float``: a JSON number that overflows (``1e400`` -> inf) is an error, not infinity."""
    x = float(text)
    if not math.isfinite(x):
        raise ValueError(f"non-finite JSON number {text[:40]}")
    return x


def parse_json(data: bytes):
    """json.loads that rejects duplicate keys, NaN / Infinity and overflowing numbers such as 1e400 (used for
    every file the verifier reads).  Deeply nested input raises RecursionError, which callers report as unreadable."""
    return json.loads(data.decode("utf-8"), object_pairs_hook=_no_dups, parse_constant=_no_const,
                      parse_float=_finite_float)


def finite_number(x) -> bool:
    """An int or float that is not a bool and is finite."""
    return type(x) in (int, float) and math.isfinite(x)


def thresholds_problem(thr) -> str | None:
    """The operator's --thresholds must be exactly {"item": x, "other": y}, x and y finite numbers (bools refused:
    ``True`` is an int in Python and would silently mean 1)."""
    if not isinstance(thr, dict) or set(thr) != {"item", "other"}:
        return 'must be exactly {"item": x, "other": y}'
    bad = [k for k in ("item", "other") if not finite_number(thr[k])]
    return f"{bad} must be finite numbers (not bool, not string)" if bad else None


TOP_KEYS = {"schema", "input", "model", "extraction", "overrides", "gate", "facts", "item_states", "rulebook", "decision",
            "numerics", "record_sha256"}
FACT_KEYS = {"id", "predicate", "polarity", "value", "attrs", "args", "quote", "byte_start", "byte_end", "score", "source"}
POINTER_EXT_KEYS = {"kind", "weights_sha256", "param_count", "code_sha256", "thresholds", "arch", "training"}
POINTER_INFO_KEYS = {"logits_sha256", "n_windows", "thresholds"}
NUMERICS_KEYS = {"dtype", "backend", "xla_flags", "jax", "optax", "numpy", "devices"}
NUMERICS_MAX_CHARS = 200     # the longest genuine value is the XLA flag string (~65 characters)


# ``numerics`` is not replayed (it describes the machine), so it is known-excluded from VERIFIED.  To keep it
# from being a free-text channel ("devices": "independently audited ..."), every value must have the shape of
# what ``adj106_core.numerics()`` actually writes: a fixed dtype, a CPU backend, purely numeric version numbers
# (with an optional a/b/rc/dev/post suffix), a CPU device list, and XLA flags that are either unset or exactly
# the deterministic flag string ``adj106_core`` sets (``test_numerics_flags_match_the_producer`` keeps the two
# in step; it is duplicated rather than imported so this file does not change the hashed core).
PRODUCER_XLA_FLAGS = "--xla_cpu_multi_thread_eigen=false intra_op_parallelism_threads=1"
_VERSION = r"[0-9]{1,4}(?:\.[0-9]{1,4}){1,3}(?:(?:a|b|rc|\.dev|\.post)[0-9]{1,10})?"
NUMERICS_SHAPES = {
    "dtype": re.compile(r"float32"),
    "backend": re.compile(r"cpu"),
    "jax": re.compile(_VERSION), "optax": re.compile(_VERSION), "numpy": re.compile(_VERSION),
    "devices": re.compile(r"\[CpuDevice\(id=[0-9]{1,3}\)(?:, CpuDevice\(id=[0-9]{1,3}\)){0,63}\]"),
    "xla_flags": re.compile("(?:" + re.escape(PRODUCER_XLA_FLAGS) + ")?"),
}


def numerics_problem(num) -> str | None:
    """``numerics`` is known-excluded from VERIFIED, so it must not be a channel: a dict of the known keys whose
    values each match the exact shape the producer writes (``NUMERICS_SHAPES``)."""
    if not isinstance(num, dict):
        return "not an object"
    for k, v in num.items():
        if not isinstance(v, str):
            return f"{k}: not a string"
        if len(v) > NUMERICS_MAX_CHARS:
            return f"{k}: longer than {NUMERICS_MAX_CHARS} characters"
        shape = NUMERICS_SHAPES.get(k)
        if shape is None or not shape.fullmatch(v):
            return f"{k}: not the shape the producer writes"
    return None
CLOSED = [  # (path, allowed keys); every dict at these paths must have no other keys
    ("input", {"sha256", "length"}), ("model", {"extractor", "pipeline_sha256", "rulebook_sha256", "vocabulary_sha256"}),
    ("extraction", {"kind", "info", "candidates", "withheld"}), ("overrides", {"applied", "ignored"}),
    ("gate", {"admitted", "rejected"}), ("rulebook", {"naranjo", "who_umc"}),
    ("decision", {"category", "abstain", "category_if_forced", "confidence", "min_conf"}),
    ("numerics", NUMERICS_KEYS)]
LIST_CLOSED = [("extraction.candidates", FACT_KEYS), ("facts", FACT_KEYS),
               ("extraction.withheld", {"predicate", "value", "reason", "score", "byte_start", "byte_end", "occurrences"}),
               ("gate.rejected", {"id", "predicate", "reason"}), ("overrides.ignored", {"index", "kind", "reason"}),
               ("overrides.applied", {"index", "kind", "by", "effect", "override"})]


def _at(rec, path):
    for p in path.split("."):
        rec = rec[p]
    return rec


def unknown_keys(rec) -> str | None:
    """A closed schema: the first path holding a key the format does not define, or None."""
    if set(rec) - TOP_KEYS:
        return "top level: " + ", ".join(sorted(map(str, set(rec) - TOP_KEYS)))
    for path, allowed in CLOSED:
        x = _at(rec, path) if path != "numerics" else rec.get("numerics")
        if isinstance(x, dict) and set(x) - allowed:
            return f"{path}: " + ", ".join(sorted(map(str, set(x) - allowed)))
    for path, allowed in LIST_CLOSED:
        for i, x in enumerate(_at(rec, path)):
            if set(x) - allowed:
                return f"{path}[{i}]: " + ", ".join(sorted(map(str, set(x) - allowed)))
    for k, st in rec["item_states"].items():
        if not isinstance(st, dict) or set(st) - {"state", "facts", "best_withheld_score"}:
            return f"item_states.{k}"
    if rec["extraction"]["kind"] == "pointer-tagger":
        ext = rec["model"]["extractor"]
        if set(ext) - POINTER_EXT_KEYS:
            return "model.extractor: " + ", ".join(sorted(map(str, set(ext) - POINTER_EXT_KEYS)))
        if set(rec["extraction"]["info"]) - POINTER_INFO_KEYS:
            return "extraction.info: " + ", ".join(sorted(map(str, set(rec["extraction"]["info"]) - POINTER_INFO_KEYS)))
    return None


def strict_span(raw: bytes, s, e, q) -> bool:
    """Independent re-implementation of the strict check (README section 5)."""
    if type(s) is not int or type(e) is not int or type(q) is not str or not q:
        return False
    return 0 <= s < e <= len(raw) and raw[s:e] == q.encode("utf-8")


def is_hex64(x) -> bool:
    return isinstance(x, str) and len(x) == 64 and all(c in "0123456789abcdef" for c in x)


def printable(text: str) -> str:
    """Escape every non-printable character (newline, ESC, ...) so that record-controlled text in a
    detail string can never start a new report line or drive the terminal.  ``--json`` output is
    already safe: ``json.dumps`` escapes control characters itself."""
    return "".join(ch if ch.isprintable() else ch.encode("unicode_escape").decode("ascii") for ch in str(text))


def check_structure(rec) -> str | None:
    """Explicit validation of every field the checks below dereference; None if well formed."""
    def d(x):
        return isinstance(x, dict)

    def ld(x):
        return isinstance(x, list) and all(isinstance(i, dict) for i in x)
    if not d(rec) or rec.get("schema") != P.SCHEMA:
        return "not an adj106.record/1 object"
    inp, model, ext = rec.get("input"), rec.get("model"), rec.get("extraction")
    ov, gt, dec, rb = rec.get("overrides"), rec.get("gate"), rec.get("decision"), rec.get("rulebook")
    if not (d(inp) and is_hex64(inp.get("sha256")) and type(inp.get("length")) is int):
        return "input"
    if not (d(model) and d(model.get("extractor")) and all(is_hex64(model.get(k)) for k in
                                                           ("pipeline_sha256", "rulebook_sha256", "vocabulary_sha256"))):
        return "model"
    # The extractor's own hashes are printed in the verifier's report, so they must be 64-hex like every
    # other hash in the record: an unchecked string there could carry newlines or terminal escapes and
    # forge report lines.  (Absent is allowed: non-pointer extractors do not carry them.)
    if any(k in model["extractor"] and not is_hex64(model["extractor"][k]) for k in ("code_sha256", "weights_sha256")):
        return "model.extractor"
    if not (d(ext) and isinstance(ext.get("kind"), str) and d(ext.get("info")) and ld(ext.get("candidates"))
            and ld(ext.get("withheld"))):
        return "extraction"
    if not (d(ov) and ld(ov.get("applied")) and ld(ov.get("ignored"))):
        return "overrides"
    if not (d(gt) and isinstance(gt.get("admitted"), list) and ld(gt.get("rejected"))):
        return "gate"
    if not ld(rec.get("facts")) or not d(rec.get("item_states")):
        return "facts/item_states"
    if not (d(rb) and d(rb.get("naranjo")) and d(rb.get("who_umc"))):
        return "rulebook"
    if not (d(dec) and isinstance(dec.get("confidence"), (int, float)) and isinstance(dec.get("min_conf"), (int, float))
            and not isinstance(dec.get("min_conf"), bool)):
        return "decision"
    if not is_hex64(rec.get("record_sha256")):
        return "record_sha256"
    if "numerics" in rec and numerics_problem(rec["numerics"]):
        return "numerics (" + numerics_problem(rec["numerics"]) + ")"
    if not (finite_number(dec.get("min_conf")) and finite_number(dec.get("confidence"))):
        return "decision (min_conf / confidence must be finite numbers, not bool)"
    extra = unknown_keys(rec)
    if extra:
        return f"unknown key(s) in {extra}"
    return None


def load_rulebook(path: str | None, pin: str | None, claimed: str, R: Res):
    """Return the rulebook module to use, or None.  The bytes are read ONCE, hashed, and only
    code whose hash is trusted (the operator's pin, or the checkout's own rulebook) is executed."""
    if path is None or os.path.abspath(path) == os.path.abspath(C.RULEBOOK_PATH):
        have = P.rulebook_sha256()
        mod = P.RB                               # the module the pipeline already imported
    else:
        try:
            data = read_capped(path, MAX_SMALL_BYTES)
        except (OSError, ValueError) as ex:
            R.add("c.rulebook", "FAIL", f"rulebook unreadable: {ex}")
            return None, None
        have = hashlib.sha256(data).hexdigest()
        mod = None
    trusted = have == pin if pin else have == P.rulebook_sha256()
    good = have == claimed and (pin is None or have == pin) and trusted
    R.add("c.rulebook", "PASS" if good else "FAIL",
          f"rulebook {have} record {claimed}" + (f" pinned {pin}" if pin else "")
          + ("" if trusted else " (not executed: neither the pin nor the checkout's rulebook)"))
    if not good:
        return None, have
    if mod is None:
        mod = types.ModuleType("adj106_rb_verify")
        exec(compile(data, path, "exec"), mod.__dict__)   # noqa: S102 - hash-checked bytes, same bytes
    return mod, have


def verify(rec, raw: bytes, params, weights_sha: str | None, keys: dict | None, skip_replay: bool,
           pins: dict | None = None, rulebook_path: str | None = None, *, overrides: list | None = None,
           thresholds: dict | None = None, expect_kind: str | None = None, allow_demo_keys: bool = False,
           min_conf: float = 0.0, train_meta: dict | None = None) -> Res:
    R = Res()
    try:
        _verify(R, rec, raw, params, weights_sha, keys, skip_replay, pins or {}, rulebook_path, overrides or [],
                thresholds, expect_kind, allow_demo_keys, min_conf, train_meta)
    except Exception as ex:  # noqa: BLE001 - a hostile record must never produce a traceback
        R.add("x.exception", "FAIL", f"verifier could not process the record ({type(ex).__name__}: {str(ex)[:120]})")
    return R


def _verify(R, rec, raw, params, weights_sha, keys, skip_replay, pins, rulebook_path, ops, thresholds, expect_kind,
            allow_demo_keys, min_conf, train_meta):
    # ---------------------------------------------------------------- x structure
    bad = check_structure(rec)
    if bad:
        R.add("x.structure", "FAIL", f"malformed record: bad or missing `{bad}`")
        return
    R.add("x.structure", "PASS", "schema and every nested field present with the right type")
    mb = rec["model"]["extractor"]
    if not finite_number(min_conf):
        R.add("x.min_conf", "FAIL", "the --min-conf anchor must be a finite number")
        return
    if rec["decision"]["min_conf"] != min_conf:
        R.add("g.min_conf", "FAIL", f"record says min_conf={rec['decision']['min_conf']}, the operator anchor is {min_conf}: "
              "the abstention threshold is not taken from the record")
        return
    R.add("g.min_conf", "PASS", f"decision.min_conf equals the operator anchor ({min_conf})")
    # ---------------------------------------------------------------- a self hash
    ok = hmac.compare_digest(P.record_hash(rec), rec["record_sha256"])
    R.add("a.self_hash", "PASS" if ok else "FAIL", "record_sha256 " + ("matches" if ok else "does not match the contents"))
    # ---------------------------------------------------------------- b input
    sha = hashlib.sha256(raw).hexdigest()
    if sha != rec["input"]["sha256"] or len(raw) != rec["input"]["length"]:
        R.add("b.input", "FAIL", "supplied input differs from the input the record was made from")
        return
    R.add("b.input", "PASS", f"sha256 and length ({len(raw)} bytes) match")
    # ---------------------------------------------------------------- kind (the operator decides, not the record)
    claimed_kind = rec["extraction"]["kind"]
    wants_replay = bool(params is not None or any(pins.values()) or thresholds is not None
                        or expect_kind == "pointer-tagger")
    if expect_kind and claimed_kind != expect_kind:
        R.add("c.kind", "FAIL", f"record says extractor kind {claimed_kind!r}, operator expects {expect_kind!r}")
        return
    if claimed_kind != "pointer-tagger" and wants_replay:
        R.add("c.kind", "FAIL", f"record claims kind {claimed_kind!r}, which cannot be replayed, but a replay input or "
              "pin was supplied: refusing to drop the weights/code checks")
        return
    if mb.get("kind", claimed_kind) != claimed_kind:
        R.add("c.kind", "FAIL", "model.extractor.kind and extraction.kind disagree")
        return
    replayable = claimed_kind == "pointer-tagger"
    # ---------------------------------------------------------------- c artifacts
    arts = [("c.pipeline", P.pipeline_sha256(), rec["model"]["pipeline_sha256"], None),
            ("c.vocabulary", C.file_sha256(P.COMMON_PATH), rec["model"]["vocabulary_sha256"], None)]
    if replayable:
        arts.append(("c.code", C.code_sha256(), mb.get("code_sha256"), pins.get("code")))
        arts.append(("c.weights", weights_sha, mb.get("weights_sha256"), pins.get("weights")))
    for name, have, want, pin in arts:
        good = have is not None and have == want and (pin is None or have == pin)
        R.add(name, "PASS" if good else "FAIL", f"supplied {str(have)} record {str(want)}"
              + ("" if pin is None else f" pinned {pin}"))
    rb, rb_sha = load_rulebook(rulebook_path, pins.get("rulebook"), rec["model"]["rulebook_sha256"], R)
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
    # ---------------------------------------------------------------- e overrides + gate
    matching = [o for o in ops if P.override_matches(o, sha, raw)]
    if matching and not keys and not allow_demo_keys:
        R.add("e.keys", "FAIL", "the supplied override file has overrides for this input but no --keys were given")
    use_keys = keys if keys else (P.DEMO_KEYS if allow_demo_keys else {})
    cands, applied2, ignored2 = P.apply_overrides(raw, sha, rec["extraction"]["candidates"], ops, use_keys)
    ov_ok = C.canon(rec["overrides"]["applied"]) == C.canon(applied2) and C.canon(rec["overrides"]["ignored"]) == C.canon(ignored2)
    R.add("e.overrides", "PASS" if ov_ok else "FAIL",
          f"the record's overrides equal the operator's signed set applied to this input ({len(applied2)} applied, "
          f"{len(ignored2)} ignored)" if ov_ok else "recorded `overrides` differ from the operator's signed override set "
          "(an override was deleted, added, re-signed or never signed)")
    if applied2 and allow_demo_keys and not keys:
        R.demo_keys_used = True
        R.add("e.demo_keys", "WARN", "overrides were checked with the PUBLIC demo HMAC keys: signatures prove nothing about authorship")
    admitted2, rejected2 = P.gate(raw, cands)
    # Canonical-JSON comparison, not ``==``: in Python 1 == 1.0 == True, so ``==`` would let a type change ride
    # through when the record is not replayed (the replay below compares canonically too).
    cn = C.canon
    same = (cn(admitted2) == cn(rec["facts"]) and cn([f["id"] for f in admitted2]) == cn(rec["gate"]["admitted"])
            and cn(rejected2) == cn(rec["gate"]["rejected"])
            and cn(P.item_states(admitted2, rec["extraction"]["withheld"])) == cn(rec["item_states"]))
    R.add("e.gate", "PASS" if same else "FAIL",
          "gate re-run on the recorded candidates reproduces facts, admitted/rejected sets and item states" if same
          else "gate re-run differs from the recorded facts / admitted / rejected / item_states")
    # ---------------------------------------------------------------- f, g rulebook
    if rb is not None:
        ans, _ = rb.item_answers(rec["facts"])
        contra = [n for n, a in ans.items() if a == "contradiction"]
        d = rec["decision"]
        if contra and d.get("category") is not None:
            R.add("f.contradiction", "FAIL", f"items {contra} contradict each other but a category was answered")
        else:
            R.add("f.contradiction", "PASS", f"{len(contra)} contradictory item(s); " + ("abstained" if contra else "none"))
        ass = rb.assess_naranjo(rec["facts"])
        who = rb.assess_who_umc(rec["facts"])
        trace_ok = (json.dumps(ass, sort_keys=True) == json.dumps(rec["rulebook"]["naranjo"], sort_keys=True)
                    and json.dumps(who, sort_keys=True) == json.dumps(rec["rulebook"]["who_umc"], sort_keys=True))
        conf = P.confidence(rec["facts"])
        want_abs = ass["abstain"]
        if want_abs is None and conf < min_conf:
            want_abs = "low_confidence"
        dec_ok = (d.get("abstain") == want_abs and d.get("category") == (None if want_abs else ass["category"])
                  and d.get("category_if_forced") == ass["category_if_forced"] and d.get("confidence") == conf
                  and (want_abs is None or want_abs in P.ABSTAIN_REASONS))
        R.add("g.rulebook_trace", "PASS" if trace_ok else "FAIL",
              "score/answers/interval/WHO-UMC recomputed from the admitted facts" if trace_ok
              else "recorded trace differs from the rulebook's")
        R.add("g.decision", "PASS" if dec_ok else "FAIL",
              f"decision = {d.get('category') or 'abstain:' + str(d.get('abstain'))} is what the rulebook implies" if dec_ok
              else f"recorded decision {d.get('category')}/{d.get('abstain')} != implied {ass['category']}/{want_abs}")
    # ---------------------------------------------------------------- h replay
    if not replayable:
        R.unreplayed = True
        R.unverified.append("model.extractor block and extraction.info (producer-defined)")
        R.add("h.replay", "WARN", f"extractor kind {claimed_kind!r} is not replayable here; the candidates were gated and "
              "re-checked against the bytes (d, e) but their production was not reproduced")
        return
    if skip_replay or params is None:
        R.unreplayed = True
        R.add("h.replay", "WARN", "replay skipped (--skip-replay or no readable weights)")
        return
    if thresholds is None:
        R.add("h.replay", "FAIL", "no --thresholds supplied: the record's own thresholds are not trusted for replay")
        return
    why = thresholds_problem(thresholds)
    if why:
        R.add("h.thresholds", "FAIL", f"--thresholds {why}")
        return
    ex = P.PointerExtractor(params, weights_sha, {"item": thresholds["item"], "other": thresholds["other"]}, train_meta or {})
    try:
        text = raw.decode("utf-8")
    except UnicodeDecodeError:
        R.add("h.replay", "FAIL", "input is not UTF-8")
        return
    if rb is None:
        R.add("h.replay", "FAIL", "no trusted rulebook (see c.rulebook): replay needs the checked one")
        return
    new = P.run_case(ex, text, min_conf=min_conf, overrides=ops, keys=use_keys, rulebook=rb, rulebook_sha=rb_sha)
    diff = [k for k in SECTIONS if C.canon(new[k]) != C.canon(rec[k])]
    for k in ("pipeline_sha256", "rulebook_sha256", "vocabulary_sha256"):
        if new["model"][k] != rec["model"][k]:
            diff.append(f"model.{k}")
    if train_meta is not None:        # --train-meta pins training + arch: the whole extractor block must match
        if C.canon(new["model"]["extractor"]) != C.canon(mb):
            diff.append("model.extractor")
    else:
        for k in ("kind", "weights_sha256", "param_count", "code_sha256", "thresholds"):
            if C.canon(new["model"]["extractor"].get(k)) != C.canon(mb.get(k)):
                diff.append(f"model.extractor.{k}")
        R.training_unpinned = True
        R.unverified += ["model.extractor.training", "model.extractor.arch (pass --train-meta to pin)"]
    R.add("x.numerics", "PASS", "numerics: short printable strings; machine-dependent, known-excluded from replay by design")
    R.add("h.replay", "FAIL" if diff else "PASS",
          f"the whole record was rebuilt from the weights: sections {diff} differ" if diff else
          f"rebuilt record equals the recorded one in {len(SECTIONS)} sections (candidates, withheld, item states, facts, "
          f"gate, trace, decision, ...), incl. {len(rec['extraction']['candidates'])} candidate(s) and the logits hash")
    # ---------------------------------------------------------------- i locality
    spans, _ = ex.tag(raw)
    cited = [(f["byte_start"], f["byte_end"]) for f in rec["facts"] if type(f.get("byte_start")) is int and type(f.get("byte_end")) is int]
    free = [(s, e) for s, e in C.windows(raw) if not any(a < e and s < b for a, b in cited)]
    target = next(((s, e, i) for s, e in free for i in range(s, e) if 97 <= raw[i] <= 122), None)
    if target is None:
        R.add("i.locality", "WARN", "no window without admitted facts to edit")
    else:
        s, e, i = target
        raw2 = bytearray(raw)
        raw2[i] = ord("e") if raw[i] != ord("e") else ord("a")
        spans2, _ = C.tag_document(params, bytes(raw2))

        def keep(sps):
            return [(x["cls"], x["byte_start"], x["byte_end"], x["score"]) for x in sps if x["byte_end"] <= s or x["byte_start"] >= e]
        good = keep(spans) == keep(spans2)
        R.add("i.locality", "PASS" if good else "FAIL",
              f"editing byte {i} (window [{s},{e}), no admitted fact) changed no span outside that window"
              if good else "an edit in an unrelated window changed spans elsewhere")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("record")
    ap.add_argument("--text", required=True)
    ap.add_argument("--weights")
    ap.add_argument("--thresholds")
    ap.add_argument("--overrides")
    ap.add_argument("--keys")
    ap.add_argument("--rulebook")
    ap.add_argument("--min-conf", type=float, default=0.0)
    ap.add_argument("--train-meta")
    ap.add_argument("--allow-unpinned-training", action="store_true")
    ap.add_argument("--expect-kind")
    ap.add_argument("--skip-replay", action="store_true")
    ap.add_argument("--allow-unreplayable", action="store_true")
    ap.add_argument("--allow-demo-keys", action="store_true")
    ap.add_argument("--expect-weights-sha256")
    ap.add_argument("--expect-code-sha256")
    ap.add_argument("--expect-rulebook-sha256")
    ap.add_argument("--json", action="store_true")
    a = ap.parse_args()
    R = Res()
    rec = raw = params = wsha = thr = None
    keys, ops, tmeta = {}, [], None
    try:
        rec = parse_json(read_capped(a.record, MAX_RECORD_BYTES))
        raw = read_capped(a.text, MAX_DOC_BYTES)
        raw.decode("utf-8")
        if a.keys:
            keys = parse_json(read_capped(a.keys, MAX_SMALL_BYTES))
        if a.overrides:
            ops = parse_json(read_capped(a.overrides, MAX_SMALL_BYTES))
            if not isinstance(ops, list):
                raise ValueError("--overrides must be a JSON list")
        if a.thresholds:
            thr = parse_json(read_capped(a.thresholds, MAX_SMALL_BYTES))
        if a.train_meta:
            tmeta = parse_json(read_capped(a.train_meta, MAX_RECORD_BYTES))
    except (OSError, ValueError, RecursionError) as ex:
        R.add("x.unreadable", "FAIL", f"{type(ex).__name__}: {str(ex)[:160]}")
    if not R.failed:
        if a.weights:
            try:
                params = C.load_weights(a.weights)
                wsha = C.weights_sha256(params)
            except Exception as ex:  # noqa: BLE001 - any corrupt or tampered weights file
                R.add("c.weights_file", "FAIL", f"unreadable ({type(ex).__name__})")
        pins = dict(weights=a.expect_weights_sha256, code=a.expect_code_sha256, rulebook=a.expect_rulebook_sha256)
        keys = keys if isinstance(keys, dict) else {}
        sub = verify(rec, raw, params, wsha, keys, a.skip_replay, pins, a.rulebook, overrides=ops, thresholds=thr,
                     expect_kind=a.expect_kind, allow_demo_keys=a.allow_demo_keys, min_conf=a.min_conf, train_meta=tmeta)
        sub.rows = R.rows + sub.rows      # keep the whole result object: copying its flags one by one once dropped a new one
        R = sub
    msg, code = R.verdict(a.allow_unreplayable, a.allow_demo_keys, a.allow_unpinned_training)
    if a.json:                       # exactly one JSON document on stdout, nothing else
        print(json.dumps(dict(rows=R.rows, verdict=msg, exit_code=code, not_covered=R.unverified), indent=1))
    else:
        for r in R.rows:
            print(f"{r['status']:4} {r['check']:18} {printable(r['detail'])}")
        print(msg)
    sys.exit(code)


if __name__ == "__main__":
    main()
