"""e1_freeze.py -- the checks that must all pass before the 2018 test split may be read.

README 19.9 and 19.15. Everything here runs *before* the read is claimed, and every check
fails closed: anything missing, extra, malformed or different raises ``Refused``. Nothing
here computes an arm's outcome.

The freeze record, ``phase_freeze_2018.json``, holds digests and settings only::

    preregistration     "E1-2018"
    zip                 {sha256, bytes}          the manifest entry
    reports_sha256      the builder's output
    excluded_sha256     the cross-year exclusion list
    prompt_bundle       the LLM prompts, schema and decoding parameters
    code_sha256         the carried-over files of 19.15
    evaluator_sha256    the evaluator's own files
    label_gate          {sheet_sha256, ids_sha256, verdicts_sha256, n, clean, partial, wrong}
    arms                one entry per arm: "pinned" with digests, or a stated reason not to

An arm can be left out only by saying so, and only some arms may say so::

    arm                 pinned   not_scored   cannot_finish
    A+frozen             yes        yes             -
    A+2018               yes         -              -
    E                    yes         -             yes        (19.13)
    A0, M, B1, B2        yes         -              -
    F                    yes        yes             -         (19.5: optional)
    A+2019-retrained     yes         -              -         (only if A+frozen is not scored)
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
for _d in (HERE, ROOT / "builder", ROOT / "extractor", ROOT / "arms"):
    if str(_d) not in sys.path:
        sys.path.insert(0, str(_d))

import audit  # noqa: E402
import e1_pins as P  # noqa: E402
import evaluate as EV  # noqa: E402  (CKPTS and TAUS15: the 16.3 grid)
import llm_arm as LA  # noqa: E402  (model pins and the prompt bundle)


class Refused(Exception):
    """A check failed. The message says which; nothing is scored."""


HEX64 = re.compile(r"[0-9a-f]{64}")
FILE_NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9._+-]*\.npz")
TOP_KEYS = {"preregistration", "zip", "reports_sha256", "excluded_sha256", "prompt_bundle", "code_sha256",
            "evaluator_sha256", "label_gate", "arms"}
ARMS = ("A+frozen", "A+2018", "E", "A0", "M", "B1", "B2", "F")
OPTIONAL_ARMS = ("A+2019-retrained",)
MAY_SKIP = {"A+frozen": "not_scored", "E": "cannot_finish", "F": "not_scored"}
LLM_ARMS = {"B1": "qwen", "B2": "phi"}
SEEDS = ("0", "1", "2")
WEIGHT_KEYS = {"file", "file_sha256", "weights_sha256", "variant", "checkpoint", "tau"}
ENCODER_NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9._+-]*\.safetensors")
ENCODER_KEYS = {"file", "file_sha256", "lr", "checkpoint", "tau"}
ENCODER_LRS = (2e-5, 3e-5, 5e-5)             # 19.13
ENCODER_CKPTS = (500, 1000, 2000)
FROZEN_SETTING = ("v1", 1000, 0.05)          # 16.6
GATE_N = 200
GATE_BOUND = 0.85                            # 4.4
VERDICTS = ("clean", "partial", "wrong")


def aplus2018_name(variant: str, seed: str, checkpoint: int) -> str:
    """The file name of an A+2018 checkpoint (19.21). ``extractor/train.py`` names the 2019 and
    the 2018 weights alike (``adj107_s0.step1000.npz``), and every A arm's file sits in one
    weights folder, so ``e1/aplus2018.py`` gives the 2018 ones their own prefix."""
    tag = {"v1": "adj107", "v2": "adj107v2"}[variant]
    return f"aplus2018-{tag}_s{seed}.step{checkpoint}.npz"


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        while chunk := fh.read(1 << 20):
            h.update(chunk)
    return h.hexdigest()


def need(cond: bool, why: str) -> None:
    if not cond:
        raise Refused(why)


def read_bytes(path: Path, what: str) -> bytes:
    try:
        return Path(path).read_bytes()
    except OSError as e:
        raise Refused(f"{what} is missing or unreadable: {path} ({e.strerror})") from None


def check_digest(path: Path, want: str, what: str) -> None:
    need(isinstance(want, str) and HEX64.fullmatch(want) is not None, f"{what}: no valid pinned sha256")
    data_sha = hashlib.sha256(read_bytes(path, what)).hexdigest()
    need(data_sha == want, f"{what}: sha256 {data_sha} != pinned {want}")


def _no_dupes(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError(f"duplicate key {k!r}")
        d[k] = v
    return d


def parse_json(data: bytes, what: str):
    """Strict: a repeated key would let one reader see one value and another the other."""
    try:
        return json.loads(data.decode("utf-8"), object_pairs_hook=_no_dupes)
    except (ValueError, RecursionError) as e:
        raise Refused(f"{what} is not valid JSON ({type(e).__name__}: {e})") from None


def committed_at_head(path: Path) -> bytes | None:
    """The bytes of ``path`` in the HEAD commit, or None. The test run follows the freeze
    *commit* (19.9), so an uncommitted or edited freeze record is no freeze."""
    try:
        r = subprocess.run(["git", "-C", str(path.parent), "show", f"HEAD:./{path.name}"],
                           capture_output=True, check=False)
    except OSError:
        return None
    return r.stdout if r.returncode == 0 else None


# ---------------------------------------------------------------------------------------
# The record itself.
# ---------------------------------------------------------------------------------------
def load_freeze(path: Path, committed=committed_at_head) -> tuple[dict, str]:
    """(record, sha256 of its bytes), only if it exists and equals the committed copy."""
    path = Path(path)
    need(path.is_file() and not path.is_symlink(), f"no freeze record at {path}: the 2018 test split stays closed")
    data = read_bytes(path, "freeze record")
    need(committed(path) == data, f"freeze record {path.name} is not committed at HEAD exactly as on disk")
    fz = parse_json(data, "freeze record")
    need(isinstance(fz, dict) and set(fz) == TOP_KEYS,
         f"freeze record keys must be exactly {sorted(TOP_KEYS)}")
    return fz, hashlib.sha256(data).hexdigest()


def check_pins(fz: dict, pins: P.Pins) -> None:
    """The record must repeat every pinned value."""
    need(fz["preregistration"] == pins.preregistration,
         f"freeze is for pre-registration {fz['preregistration']!r}, not {pins.preregistration!r}")
    need(fz["zip"] == {"sha256": pins.zip_sha256, "bytes": pins.zip_bytes}, "freeze: zip entry differs from the manifest")
    need(fz["reports_sha256"] == pins.reports_sha256, "freeze: reports_sha256 differs from 19.14")
    need(fz["excluded_sha256"] == pins.excluded_sha256, "freeze: cross-year exclusion digest differs from 19.14")
    need(fz["prompt_bundle"] == pins.prompt_bundle, "freeze: prompt bundle differs from 19.2")
    need(fz["code_sha256"] == pins.code_sha256, "freeze: code_sha256 differs from the 19.15 table")


def check_code(fz: dict, pins: P.Pins, root: Path = ROOT) -> None:
    """The files on disk are the pinned ones, the evaluator included."""
    for rel, want in sorted(pins.code_sha256.items()):
        check_digest(root / rel, want, f"carried-over file {rel}")
    ev = fz["evaluator_sha256"]
    need(isinstance(ev, dict) and set(ev) == set(P.EVALUATOR_FILES),
         f"freeze: evaluator_sha256 must cover exactly {list(P.EVALUATOR_FILES)}")
    for name in P.EVALUATOR_FILES:
        check_digest(root / "e1" / name, ev[name], f"evaluator file {name}")


def check_zip(zip_path: Path, manifest_path: Path, pins: P.Pins) -> None:
    manifest = parse_json(read_bytes(manifest_path, "manifest"), "manifest")
    entry = manifest.get("zips", {}).get("2018VAERSData.zip", {})
    need((entry.get("sha256"), entry.get("bytes")) == (pins.zip_sha256, pins.zip_bytes),
         "data/MANIFEST.json's 2018 entry differs from the pinned one")
    check_digest(zip_path, pins.zip_sha256, "2018 zip")
    need(Path(zip_path).stat().st_size == pins.zip_bytes, "2018 zip: wrong size")


def check_prompts(pins: P.Pins) -> None:
    need(LA.prompt_shas()["bundle"] == pins.prompt_bundle and LA.frozen_bundle() == pins.prompt_bundle,
         "the prompt bundle on disk differs from the pinned one")


def load_excluded(path: Path, pins: P.Pins) -> set[str]:
    """The cross-year exclusion list, by its digest (19.14). Without it there is no run."""
    check_digest(path, pins.excluded_sha256, "cross-year exclusion list")
    ids = parse_json(read_bytes(path, "cross-year exclusion list"), "cross-year exclusion list")
    need(isinstance(ids, list) and len(ids) > 0 and all(isinstance(x, str) for x in ids)
         and len(set(ids)) == len(ids), "cross-year exclusion list must be a non-empty list of distinct strings")
    return set(ids)


def read_split(reports: Path, want_sha: str, splits: tuple[str, ...]) -> list[dict]:
    """The records of the named splits, from a file with exactly the pinned bytes. A record of
    any other split is parsed only far enough to see its split, then dropped."""
    data = read_bytes(reports, "reports")
    got = hashlib.sha256(data).hexdigest()
    need(got == want_sha, f"reports: sha256 {got} != pinned {want_sha}")
    out = []
    for line in data.decode("utf-8").split("\n"):        # "\n" only: narratives hold U+2028
        if line:
            r = json.loads(line)
            need(r.get("split") in ("train", "dev", "test"), "reports: a row has no valid split")
            if r["split"] in splits:
                out.append(r)
    return out


# ---------------------------------------------------------------------------------------
# The label gate (4.4, 19.3 item 3, 19.15).
# ---------------------------------------------------------------------------------------
def sheet_text(items: list[dict]) -> str:
    """The reviewer sheet, byte for byte as ``audit.py sample`` writes it (a test compares)."""
    lines = []
    for i, r in enumerate(items, 1):
        lab = r["label"]
        lines.append(f"#{i} family={lab['family']} mfr={int(r['manufacturer'])} varzos={int(r['varzos'])} "
                     f"stated=[{lab['lo']},{lab['hi']}] NUMDAYS={r['numdays']}\n   "
                     + audit.excerpt(r["text"], lab["byte_start"], lab["byte_end"]))
    return "\n".join(lines) + "\n"


def tally_verdicts(doc: dict, sheet_sha: str, n: int = GATE_N) -> dict:
    """Exactly items "1".."200", one verdict each, for this sheet -> counts. A missing,
    extra, repeated or blank item refuses; ``audit.py tally`` checks none of that (19.15)."""
    need(isinstance(doc, dict) and set(doc) == {"reviewer", "sheet_sha256", "verdicts"},
         "verdicts file must hold exactly reviewer, sheet_sha256 and verdicts")
    need(isinstance(doc["reviewer"], str) and bool(doc["reviewer"].strip()), "verdicts file names no reviewer")
    need(doc["sheet_sha256"] == sheet_sha, "verdicts were written for a different sheet")
    v = doc["verdicts"]
    need(isinstance(v, dict) and set(v) == {str(i) for i in range(1, n + 1)},
         f"verdicts must be exactly items 1 to {n}")
    need(all(x in VERDICTS for x in v.values()), f"every verdict must be one of {VERDICTS}")
    return {k: sum(x == k for x in v.values()) for k in VERDICTS}


def check_label_gate(fz: dict, audit_dir: Path, train: list[dict], n: int = GATE_N) -> dict:
    """The gate is recomputed, not believed: the sample is drawn again from the pinned reports
    with the pinned seed, and the sheet, ids and verdicts must be the frozen files."""
    g = fz["label_gate"]
    keys = {"sheet_sha256", "ids_sha256", "verdicts_sha256", "n", *VERDICTS}
    need(isinstance(g, dict) and set(g) == keys, f"label gate: freeze must record exactly {sorted(keys)}")
    d = Path(audit_dir)
    for name, key in (("round1.txt", "sheet_sha256"), ("round1.ids.json", "ids_sha256"),
                      ("round1.verdicts.json", "verdicts_sha256")):
        check_digest(d / name, g[key], f"label gate file {name}")
    need(all(r["split"] == "train" for r in train), "label gate: only train rows may be sampled")
    items = audit.sample_labels(train, n, 1, set())
    need(len(items) == n, f"label gate: the sample has {len(items)} items, not {n}")
    need(parse_json(read_bytes(d / "round1.ids.json", "ids"), "ids") == [r["id"] for r in items],
         "label gate: the audited ids are not the pre-registered sample")
    need(read_bytes(d / "round1.txt", "sheet") == sheet_text(items).encode("utf-8"),
         "label gate: the audited sheet is not the pre-registered sample's sheet")
    counts = tally_verdicts(parse_json(read_bytes(d / "round1.verdicts.json", "verdicts"), "verdicts"),
                            g["sheet_sha256"], n)
    need(g["n"] == n and all(g[k] == counts[k] for k in VERDICTS), "label gate: frozen counts differ from the verdicts")
    lo, hi = audit.wilson(counts["clean"], n)
    need(lo >= GATE_BOUND, f"label gate FAILED: lower Wilson bound {lo:.4f} < {GATE_BOUND}; E1 stops at phase 1 (19.3)")
    return dict(n=n, **counts, clean_wilson95=[round(lo, 4), round(hi, 4)], passed=True)


# ---------------------------------------------------------------------------------------
# Arms.
# ---------------------------------------------------------------------------------------
def _weights_entry(e: dict, what: str) -> None:
    need(isinstance(e, dict) and set(e) == WEIGHT_KEYS, f"{what}: need exactly {sorted(WEIGHT_KEYS)}")
    need(isinstance(e["file"], str) and FILE_NAME.fullmatch(e["file"]) is not None,
         f"{what}: file must be a bare .npz name")
    need(all(isinstance(e[k], str) and HEX64.fullmatch(e[k]) for k in ("file_sha256", "weights_sha256")),
         f"{what}: digests must be sha256 hex")
    need(e["variant"] in ("v1", "v2") and type(e["checkpoint"]) is int and e["checkpoint"] in EV.CKPTS
         and e["tau"] in EV.TAUS15, f"{what}: setting is not one of the 48 of 16.3")


def _encoder_arm(e: dict) -> None:
    """19.13: three seeds at one learning rate, each with its own checkpoint and tau."""
    need(set(e) == {"status", "seeds"} and isinstance(e["seeds"], dict) and set(e["seeds"]) == set(SEEDS),
         "arm E: needs seeds 0, 1 and 2")
    for s, w in e["seeds"].items():
        what = f"arm E seed {s}"
        need(isinstance(w, dict) and set(w) == ENCODER_KEYS, f"{what}: need exactly {sorted(ENCODER_KEYS)}")
        need(isinstance(w["file"], str) and ENCODER_NAME.fullmatch(w["file"]) is not None,
             f"{what}: file must be a bare .safetensors name")
        need(isinstance(w["file_sha256"], str) and HEX64.fullmatch(w["file_sha256"]) is not None,
             f"{what}: file_sha256 must be sha256 hex")
        need(type(w["lr"]) is float and w["lr"] in ENCODER_LRS and type(w["checkpoint"]) is int
             and w["checkpoint"] in ENCODER_CKPTS and w["tau"] in EV.TAUS15, f"{what}: setting is not in 19.13's budget")
    # the name carries seed, rate and step (encoder_arm.ckpt_name): an entry cannot point at another run's file
    need(all(w["file"] == f"e-s{s}-lr{w['lr']:g}-step{w['checkpoint']}.safetensors" for s, w in e["seeds"].items()),
         "arm E: a file name does not match its seed, rate and checkpoint")
    need(len({w["lr"] for w in e["seeds"].values()}) == 1, "arm E: the three seeds must share one learning rate")
    need(len({w["file_sha256"] for w in e["seeds"].values()}) == len(SEEDS), "arm E: two seeds have the same weights")


def check_arms(fz: dict, pins: P.Pins) -> dict:
    """Every arm has a digest or a stated, permitted reason (19.15)."""
    arms = fz["arms"]
    need(isinstance(arms, dict) and set(ARMS) <= set(arms) <= set(ARMS) | set(OPTIONAL_ARMS),
         f"freeze: arms must list exactly {list(ARMS)} (plus optionally {list(OPTIONAL_ARMS)})")
    for name, e in arms.items():
        need(isinstance(e, dict), f"arm {name}: not an object")
        status = e.get("status")
        if status != "pinned":
            need(name in MAY_SKIP and status == MAY_SKIP[name] and set(e) == {"status", "reason"}
                 and isinstance(e["reason"], str) and bool(e["reason"].strip()),
                 f"arm {name}: must be pinned" + (f" or {MAY_SKIP[name]} with a reason" if name in MAY_SKIP else ""))
            continue
        if name in ("A+frozen", "A+2019-retrained"):
            w = {k: v for k, v in e.items() if k != "status"}
            _weights_entry(w, f"arm {name}")
            need((w["variant"], w["checkpoint"], w["tau"]) == FROZEN_SETTING, f"arm {name}: setting differs from 16.6")
            if name == "A+frozen":
                need(w["weights_sha256"] == pins.frozen_weights_sha256,
                     "arm A+frozen: weights are not the frozen 2019 weights (19.5); a retrain is A+2019-retrained")
            else:
                need(w["weights_sha256"] != pins.frozen_weights_sha256, "arm A+2019-retrained: these ARE the frozen weights")
        elif name == "A+2018":
            need(set(e) == {"status", "seeds"} and isinstance(e["seeds"], dict) and set(e["seeds"]) == set(SEEDS),
                 "arm A+2018: needs seeds 0, 1 and 2")
            for s, w in e["seeds"].items():
                _weights_entry(w, f"arm A+2018 seed {s}")
            need(all(w["weights_sha256"] != pins.frozen_weights_sha256 for w in e["seeds"].values()),
                 "arm A+2018: a seed is the frozen 2019 model")
            need(len({w["weights_sha256"] for w in e["seeds"].values()}) == len(SEEDS),
                 "arm A+2018: two seeds have the same weights")
            # like E's: the name carries variant, seed and step, so it cannot collide with A+frozen's
            need(all(w["file"] == aplus2018_name(w["variant"], s, w["checkpoint"]) for s, w in e["seeds"].items()),
                 "arm A+2018: a file name does not match its variant, seed and checkpoint (19.21)")
        elif name in LLM_ARMS:
            need(e == {"status": "pinned", "gguf_sha256": LA.MODELS[LLM_ARMS[name]].sha256},
                 f"arm {name}: the GGUF digest must be the pinned one (12.4)")
        elif name in ("A0", "M"):
            need(e == {"status": "pinned"}, f"arm {name}: takes no settings")
        elif name == "E":
            _encoder_arm(e)
        else:       # F: a pinned entry needs a runner, which e1_arms checks
            need(len(e) > 1, f"arm {name}: a pinned entry must record what is pinned")
    if "A+2019-retrained" in arms:
        need(arms["A+frozen"]["status"] == "not_scored", "A+2019-retrained is scored only in place of A+frozen (19.15)")
    return arms


def verify_encoder_files(directory: Path, files: dict = P.ENCODER_FILES) -> None:
    """19.13/19.15: every pinned file with its size and sha256, and nothing else in the
    directory, so that no pickle or ONNX file can be picked up by a loader."""
    d = Path(directory)
    need(d.is_dir() and not d.is_symlink(), f"encoder directory missing: {d}")
    present = set(os.listdir(d))
    need(present == set(files), f"encoder directory holds {sorted(present)}, expected {sorted(files)}")
    for name, (size, sha) in sorted(files.items()):
        p = d / name
        need(p.is_file() and not p.is_symlink() and p.stat().st_size == size, f"encoder file {name}: wrong size or type")
        need(sha256_file(p) == sha, f"encoder file {name}: sha256 mismatch")
