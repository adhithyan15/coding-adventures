"""e1_run.py -- the E1 evaluator: the 2018 test split, read once, under the freeze (19.9).

    python3 -I e1/e1_run.py --zip Z --reports R.jsonl --excluded crossyear-excluded.ids.json \\
        --audit-dir AUDIT --weights-dir W --models-dir M --out-private RUN_DIR [--reports-2019 R19]

The order is the whole point::

    1  checks     freeze committed; pins; code; zip; prompts; exclusion list; reports digest;
                  label gate (train rows only); arms; encoder files          -- any failure: stop
    2  preflight  every arm loads, is digest-checked and answers a made-up sentence
    3  CLAIM      the ledger file and results/2018/test_read.json are created with O_EXCL
    4  read       the test rows; counts must equal 19.14
    5  arms       each sees (id, shown text) only
    6  score      counts, criteria, curves, blinded adjudication sheet

Nothing before step 3 touches a test row. After step 3 the read is **used**, whatever happens:
a crash does not give it back, because "no result was written" cannot be told apart from "a
result was seen and discarded". A rerun needs a new dated pre-registration (19.9), and both
results are reported. The raw arm outputs are saved in RUN_DIR as soon as each arm finishes,
so a crash in scoring loses no model output.

``--freeze``, the ledger and the results path are not options: they are fixed places, so
that nobody can obtain a second read by pointing somewhere else. Tests inject them through
``Paths``.

What this does NOT guard: ``evaluate.py``, ``llm_arm.py`` and ``crossyear.py`` are frozen by
digest and still accept a test split if run by hand (19.15), and someone with write access to
this machine can delete the ledger. The committed marker is the second record. Neither is
visible from another machine until it is committed and pushed, so the run procedure has the
owner push the tag ``e1-test-run-started`` before the run (19.22). This program does not check
the tag.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import sys
from collections import Counter
from dataclasses import dataclass
from importlib import metadata
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))  # python -I does not add the script's directory

import e1_freeze as FZ  # first: it puts builder/, extractor/ and arms/ on the path

# isort: split
import e1_adjudicate as AD
import e1_arms as AR
import e1_pins as P
import e1_score as SC
import groups
import paths
import score as S

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent


@dataclass(frozen=True)
class Paths:
    """The fixed places. Production values; only tests pass others."""

    freeze: Path = ROOT / "phase_freeze_2018.json"
    manifest: Path = ROOT / "data" / "MANIFEST.json"
    marker: Path = ROOT / "results" / "2018" / "test_read.json"
    results: Path = ROOT / "results" / "2018" / "test_e1.json"
    ledger_dir: Path = Path.home() / "src" / "medical-data" / "e1-2018" / "ledger"
    encoder: Path = Path.home() / "src" / "medical-data" / "weights" / "modernbert-base"


@dataclass(frozen=True)
class Inputs:
    zip: Path
    reports: Path
    excluded: Path
    audit_dir: Path
    weights_dir: Path
    models_dir: Path
    out_private: Path
    reports_2019: Path | None = None


def ledger_file(where: Paths, pins: P.Pins) -> Path:
    return where.ledger_dir / f"{pins.preregistration}.test-read.json"


def refuse_second_read(where: Paths, pins: P.Pins) -> None:
    for p in (ledger_file(where, pins), where.marker, where.results):
        FZ.need(not os.path.lexists(p),
                f"the 2018 test split has already been read under {pins.preregistration} ({p} exists). "
                "A rerun needs a new dated pre-registration (README 19.9); both results are reported.")


def sync_dir(directory: Path, fsync) -> None:
    """Flush a directory: a new file's *name* is not on disk until its directory is."""
    fd = os.open(directory, os.O_RDONLY)
    try:
        fsync(fd)
    finally:
        os.close(fd)


def claim_read(where: Paths, pins: P.Pins, freeze_sha: str, *, fsync=os.fsync) -> None:
    """Create both records atomically. O_EXCL: of two runs started together, one loses.

    Both records and the directories that name them are fsynced before this returns, so a
    machine that loses power after test rows are read still shows that they were."""
    paths.refuse_inside_repo(where.ledger_dir, "ledger directory")
    where.ledger_dir.mkdir(mode=0o700, parents=True, exist_ok=True)
    body = json.dumps(dict(preregistration=pins.preregistration, freeze_sha256=freeze_sha,
                           note="The 2018 test split was opened under this freeze (README 19.9)."),
                      indent=1, sort_keys=True) + "\n"
    records = ((ledger_file(where, pins), (where.ledger_dir, where.ledger_dir.parent)),  # parent: ledger/ may be new
               (where.marker, (where.marker.parent,)))
    for p, directories in records:
        try:
            fd = os.open(p, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        except OSError as e:
            raise FZ.Refused(f"cannot record the read at {p} ({e.strerror}); not reading. If the other record was "
                             "already created, the read now counts as used") from None
        try:
            with os.fdopen(fd, "w", encoding="utf-8") as fh:
                fh.write(body)
                fh.flush()
                fsync(fh.fileno())
            for d in directories:
                sync_dir(d, fsync)
        except OSError as e:
            raise FZ.Refused(f"cannot make the record at {p} durable ({e.strerror}); not reading. The read now "
                             "counts as used") from None


def write_private(path: Path, text: str) -> str:
    with paths.open_private(path, "run output", "wb") as fh:
        fh.write(text.encode("utf-8"))
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def check_retrained(runner, inputs: Inputs, pins: P.Pins) -> dict:
    """19.5/19.15: a retrained model is scored only if it reproduces the 2019 dev bar within
    0.5 points on both halves. Recomputed here from the pinned 2019 file, not taken on trust."""
    FZ.need(inputs.reports_2019 is not None, "A+2019-retrained needs --reports-2019 to show it reproduces 2019 dev")
    dev = FZ.read_split(inputs.reports_2019, pins.reports_2019_sha256, ("dev",))
    pall = [r for r in dev if r["numdays"] is not None]
    dec = runner.run([(r["id"], SC.shown_of(r)) for r in pall])
    t = SC.phrase_counts(pall, dec)
    answered = t["right"] + t["wrong"]
    FZ.need(t["n"] > 0 and answered > 0, "A+2019-retrained: no phrase-answerable 2019 dev answers")
    got = (t["abstain"] / t["n"], t["wrong"] / answered)
    FZ.need(all(abs(g - w) <= 0.005 for g, w in zip(got, pins.dev_2019_bar, strict=True)),
            f"A+2019-retrained does not reproduce 2019 dev within 0.5 points (abstain {got[0]:.4f}, wrong "
            f"{got[1]:.4f}); it may not be scored on 2018 test (19.15): state it as not run")
    return dict(dev_2019_phrase_abstain=round(got[0], 4), dev_2019_phrase_wrong=round(got[1], 4))


def check_counts(test: list[dict], excluded: set[str], all_ids: set[str], pins: P.Pins) -> None:
    FZ.need(all(groups.split_of(r["group"]) == r["split"] for r in test), "a test row is not in the test bucket (5.2)")
    FZ.need(len({r["id"] for r in test}) == len(test), "duplicate row ids in test")
    FZ.need(excluded <= all_ids, "the exclusion list names rows that are not in the 2018 reports")
    got = dict(test_rows=len(test), p_all=sum(r["numdays"] is not None for r in test),
               labels=sum(r["label"] is not None for r in test),
               excluded_rows=sum(r["id"] in excluded for r in test),
               excluded_p_all=sum(r["id"] in excluded and r["numdays"] is not None for r in test))
    FZ.need(got == pins.counts, f"test counts {got} differ from 19.14's {pins.counts}")


def environment() -> dict:
    """The interpreter and library versions of the run, recorded because the freeze pins none."""
    out = {"python": platform.python_version(), "platform": platform.platform()}
    for name in ("jax", "numpy", "llama-cpp-python", "torch", "transformers", "tokenizers", "safetensors"):
        try:
            out[name] = metadata.version(name)
        except metadata.PackageNotFoundError:
            out[name] = None
    return out


def evaluate_e1(inputs: Inputs, *, pins: P.Pins = P.PRODUCTION, where: Paths = Paths(),
                committed=FZ.committed_at_head, runners_factory=AR.build_runners, code_root: Path = ROOT,
                n_shared: int = S.DEV_N, gate_n: int = FZ.GATE_N, fsync=os.fsync) -> dict:
    """Run E1. Every keyword argument exists for the tests; ``main`` passes none of them."""
    # ---- 1. checks ----------------------------------------------------------------------
    refuse_second_read(where, pins)
    fz, freeze_sha = FZ.load_freeze(where.freeze, committed)
    FZ.check_pins(fz, pins)
    FZ.check_code(fz, pins, code_root)
    FZ.check_zip(inputs.zip, where.manifest, pins)
    FZ.check_prompts(pins)
    excluded = FZ.load_excluded(inputs.excluded, pins)
    arms = FZ.check_arms(fz, pins)
    train_dev = FZ.read_split(inputs.reports, pins.reports_sha256, ("train", "dev"))
    train = [r for r in train_dev if r["split"] == "train"]
    gate = FZ.check_label_gate(fz, inputs.audit_dir, train, gate_n)

    private = Path(inputs.out_private)
    paths.refuse_inside_repo(private, "--out-private")
    FZ.need(not os.path.lexists(private), f"--out-private {private} already exists")
    for p in (where.results.parent, where.marker.parent):     # a claim that cannot be finished burns the read
        FZ.need(p.is_dir() and os.access(p, os.W_OK | os.X_OK), f"results directory is missing or not writable: {p}")

    # ---- 2. preflight -------------------------------------------------------------------
    if arms["E"]["status"] == "pinned":
        FZ.verify_encoder_files(where.encoder, pins.encoder_files)
    runners = runners_factory(arms, inputs.weights_dir, inputs.models_dir, encoder_dir=where.encoder,
                              encoder_files=pins.encoder_files)
    for runner in runners.values():
        runner.preflight()
        runner.release()
    retrained = None
    if "A+2019-retrained" in runners:
        retrained = check_retrained(runners["A+2019-retrained"], inputs, pins)
    private.mkdir(mode=0o700, parents=False)

    # ---- 3. claim, 4. read --------------------------------------------------------------
    refuse_second_read(where, pins)
    claim_read(where, pins, freeze_sha, fsync=fsync)
    test = FZ.read_split(inputs.reports, pins.reports_sha256, ("test",))
    all_ids = {r["id"] for r in test} | {r["id"] for r in train_dev}
    check_counts(test, excluded, all_ids, pins)

    populations = {"primary": SC.scopes([r for r in test if r["id"] not in excluded], n_shared),
                   "with_crossyear_rows": SC.scopes(test, n_shared)}
    shown = {r["id"]: SC.shown_of(r) for r in test if r["numdays"] is not None}
    texts = {r["id"]: r["text"] for r in test}
    full_ids = [r["id"] for r in populations["with_crossyear_rows"]["full"]]
    llm_ids = sorted({r["id"] for sc in populations.values() for r in sc["extended"]}, key=S._row_key)
    cut = {i for i in shown if S.truncate(texts[i])[1]}                       # 6.2a
    mode = Counter(r["numdays"] for r in train if r["numdays"] is not None).most_common(1)[0][0]
    lens = sorted(len(SC.shown_of(r).encode("utf-8")) for r in train_dev if r["split"] == "dev" and r["numdays"] is not None)
    terciles = (lens[len(lens) // 3], lens[2 * len(lens) // 3])

    # ---- 5. arms ------------------------------------------------------------------------
    decisions, cost, replay, llm_replay = {}, {}, {}, {}
    for name in sorted(runners, key=lambda n: n in FZ.LLM_ARMS):      # our arms first, one LLM at a time
        runner, is_llm = runners[name], name in FZ.LLM_ARMS
        rows = [(i, shown[i]) for i in (llm_ids if is_llm else full_ids)]
        runner.load()
        decisions[name], cost[name] = AR.timed(runner, rows, private / f"decisions.{name.replace('/', '-')}.jsonl",
                                               chunk=1 if is_llm else 200, truncated=cut)
        FZ.need(set(decisions[name]) == {i for i, _ in rows}, f"arm {name} did not answer exactly the rows asked")
        if is_llm:      # 18.3: the shared 400 a second time, share of identical completions
            again_ids = [r["id"] for r in populations["primary"]["shared_400"]]
            again, _ = AR.timed(runner, [(i, shown[i]) for i in again_ids],
                                private / f"decisions.{name}.replay.jsonl", chunk=1, truncated=cut)
            llm_replay[name] = dict(rows=len(again_ids), identical_completions=sum(
                again[i]["raw"] == decisions[name][i]["raw"] for i in again_ids))
        else:
            replay[name] = runner.replay(rows, decisions[name])
        runner.release()
    decisions["M"] = {i: dict(answer=[mode, mode], why="majority", cites=[]) for i in full_ids}

    # ---- 6. score -----------------------------------------------------------------------
    report: dict = {"preregistration": pins.preregistration, "freeze_sha256": freeze_sha, "label_gate": gate,
                    "arms_not_run": {n: e for n, e in arms.items() if e["status"] != "pinned"},
                    "majority_numdays": mode, "length_terciles_bytes": list(terciles), "cost": cost,
                    "replay_identical": replay, "llm_replay": llm_replay, "environment": environment(), "populations": {}}
    if retrained:
        report["retrained_reproduction"] = retrained
        report["retrained_note"] = "A+2019-retrained is not the frozen arm and enters no criterion (19.15)."
    for pname, sc in populations.items():
        arms_rep = {}
        stand_in = None
        for name, dec in decisions.items():
            names = ("shared_400", "extended") if name in FZ.LLM_ARMS else ("full", "shared_400", "extended")
            arms_rep[name] = {s: SC.arm_scope(sc[s], dec, terciles) for s in names}
            four = sc["shared_400"]
            if name == "M":      # no score: one point
                ranked = [(1.0, SC.outcome(dec[r["id"]], r)) for r in four]
            else:
                ranked = [(dec[r["id"]].get("confidence"), SC.outcome(dec[r["id"]], r)) for r in four]
            if name in FZ.LLM_ARMS:
                pts = SC.curve_from_confidence(ranked)
                arms_rep[name]["confidence_quantiles_shared_400"] = SC.confidence_quantiles(ranked)
            elif hasattr(runners.get(name), "decide"):      # A+ and its seeds
                pts = SC.curve_from_tau(four, runners[name], dec)
                # its confidence is the cited candidate's score; a date-reader answer has none
                arms_rep[name]["confidence_quantiles_shared_400"] = SC.confidence_quantiles(
                    [(dec[r["id"]]["cites"][0]["score"] if dec[r["id"]].get("source") == "cand" else None,
                      SC.outcome(dec[r["id"]], r)) for r in four])
            else:       # A0 and M have no score: one point each
                pts = SC.curve_from_confidence([(1.0, SC.outcome(dec[r["id"]], r)) for r in four])
            arms_rep[name]["risk_coverage_shared_400"] = SC.risk_coverage(pts)
        for s in arms_rep["M"].values():       # the majority answer cites nothing: not 0% valid, not applicable
            if "p_all" in s:
                s["p_all"]["citation_validity"] = s["p_all"]["citations_valid"] = None
        if "A+2019-retrained" in arms_rep:      # 19.15: shown apart, never as meeting or failing
            stand_in = arms_rep.pop("A+2019-retrained")
            for scope in stand_in.values():
                for b in scope.get("bar", {}).values():
                    del b["meets_bar"]
        report["populations"][pname] = dict(
            rows={s: len(v) for s, v in sc.items()}, arms=arms_rep,
            truncated_rows={s: sum(r["id"] in cut for r in v) for s, v in sc.items()},
            criteria=SC.criteria(sc, decisions, replay), a_plus_2018_seeds=SC.seed_summary(arms_rep))
        if stand_in:
            report["populations"][pname]["retrained_stand_in"] = stand_in

    primary = populations["primary"]
    wrong = {}
    for name in AD.ADJUDICATED:
        if name in decisions:
            rows = primary["extended" if name in FZ.LLM_ARMS else "full"]
            wrong[name] = [r["id"] for r in rows if SC.outcome(decisions[name][r["id"]], r) == "wrong"]
    sheet, key = AD.make_sheet(wrong, shown, decisions)
    sheet_sha = write_private(private / "adjudication.sheet.txt", sheet)
    write_private(private / "adjudication.verdicts.json", json.dumps(
        dict(sheet_sha256=sheet_sha, verdicts={str(k["item"]): "" for k in key}), indent=1) + "\n")
    report["adjudication"] = dict(
        items=len(key), sheet_sha256=sheet_sha,
        key_sha256=write_private(private / "adjudication.key.ids.json", json.dumps(key) + "\n"),
        per_arm=dict(sorted(Counter(k["arm"] for k in key).items())))

    fd = os.open(where.results, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o644)
    with os.fdopen(fd, "w", encoding="utf-8") as fh:
        fh.write(json.dumps(report, indent=1, sort_keys=True) + "\n")
    return report


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0], allow_abbrev=False)
    for name in ("zip", "reports", "excluded", "audit-dir", "weights-dir", "models-dir", "out-private"):
        ap.add_argument(f"--{name}", required=True, type=Path)
    ap.add_argument("--reports-2019", type=Path)
    a = ap.parse_args(argv)
    try:
        report = evaluate_e1(Inputs(**vars(a)))
    except FZ.Refused as e:
        raise SystemExit(f"E1 evaluator refused: {e}") from None
    print(json.dumps(report["populations"]["primary"]["criteria"], indent=1, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
