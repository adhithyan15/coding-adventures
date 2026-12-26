"""aplus2018.py -- train and collect the A+2018 arm under its own file names (README 19.5, 19.21).

WHY THIS EXISTS
---------------
A+2018 is the 2019 recipe run again on 2018 train (19.5), so it must use the 2019 trainer,
``extractor/train.py``, byte for byte (it is pinned, 19.15). That trainer names a checkpoint
after its variant, seed and step only::

    A+frozen  (2019 data, seed 0)   adj107_s0.step1000.npz
    A+2018    (2018 data, seed 0)   adj107_s0.step1000.npz     <- the same name, other weights

The evaluator reads every A arm's file from one folder, so one would overwrite the other.
This program runs the pinned trainer into a private staging folder and moves each checkpoint
to ``aplus2018-<name>``. Nothing about the training changes.

WHAT ELSE IT IS USED WITH
-------------------------
Scoring and selection are the existing commands, unchanged (``extractor/evaluate.py cands``
on dev for each checkpoint, then ``evaluate.py plus``, the 16.3 rule). Per seed::

    train (v1), train --neg-mask (v2)        3 checkpoints each
    evaluate.py cands --split dev            once per checkpoint: 6
    evaluate.py plus                         picks 1 of 48 settings (6 checkpoints x 8 tau)

``collect`` then checks, for all three seeds, that the training records, weights files and dev
candidate logs agree, and writes the ``A+2018`` entry of the freeze record, so that nobody
copies a digest by hand. It does not recompute the selection: it cannot tell that
``dev-s<s>.json`` was made from those candidates. The run script sees to that by running
``plus`` again every time.

    python3 -I e1/aplus2018.py train   --reports R --out WEIGHTS --meta RECORDS/meta-v1-s0.json --seed 0 [--neg-mask]
    python3 -I e1/aplus2018.py collect --weights WEIGHTS --records RECORDS --out RECORDS/e1_aplus2018_dev.json

``RECORDS`` holds, for seeds s in 0..2, variants v in v1, v2 and steps n in 1000, 2000, 3000:
``meta-<v>-s<s>.json`` (from ``train``), ``cands-<v>-s<s>-step<n>.log`` (the printed output of
``evaluate.py cands``) and ``dev-s<s>.json`` (from ``evaluate.py plus``). None holds narrative text.
"""

from __future__ import annotations

import argparse
import json
import os
import platform
import sys
from importlib import metadata
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))  # python -I does not add the script's directory

import e1_freeze as FZ  # first: it puts builder/, extractor/ and arms/ on the path

# isort: split
import e1_pins as P
import evaluate as EV
import paths

HERE = Path(__file__).resolve().parent
SEEDS = (0, 1, 2)
STEPS = 3000                                        # 12.1; train.py's default, never passed
CKPTS = EV.CKPTS
#: variant -> (the flags train.py takes for it, what train.py records as "variant")
VARIANTS = {"v1": ((), "v1"), "v2": (("--neg-mask",), "v2-neg-mask")}
# 19.21: one interpreter and one JAX stack train, select and score the A arms
PYTHON = ("3", "12")
PINNED = {"jax": "0.12.1", "jaxlib": "0.12.1", "optax": "0.2.9", "numpy": "2.5.5"}


def check_environment(version=metadata.version, python=None) -> None:
    python = platform.python_version_tuple() if python is None else python
    FZ.need(tuple(python[:2]) == PYTHON, "19.21 pins Python 3.12")
    for name, want in PINNED.items():
        try:
            got = version(name)
        except metadata.PackageNotFoundError:
            raise FZ.Refused(f"{name} is not installed; 19.21 pins {want}") from None
        FZ.need(got == want, f"{name} {got} is installed; 19.21 pins {want}")


def check_carried_code(pins: P.Pins) -> None:
    for rel, want in sorted(pins.code_sha256.items()):
        FZ.check_digest(HERE.parent / rel, want, f"carried-over file {rel}")


def pinned_trainer(argv: list[str]) -> int:
    import train  # extractor/train.py; imports JAX

    return train.main(argv)


def private_dir(path: Path, what: str) -> Path:
    path = Path(path)
    paths.refuse_inside_repo(path, what)
    path.mkdir(mode=0o700, parents=True, exist_ok=True)
    return path


def read_json(path: Path, what: str) -> dict:
    return FZ.parse_json(FZ.read_bytes(path, what), what)


# ---------------------------------------------------------------------------------------
# train: the pinned trainer, then the rename.
# ---------------------------------------------------------------------------------------
def cmd_train(a, *, pins: P.Pins = P.PRODUCTION, trainer=pinned_trainer, environment=check_environment) -> int:
    environment()
    FZ.need(a.seed in SEEDS, f"--seed must be one of {SEEDS}")
    check_carried_code(pins)
    FZ.check_digest(a.reports, pins.reports_sha256, "reports")
    out = private_dir(a.out, "--out")
    private_dir(a.meta.parent, "--meta directory")
    variant = "v2" if a.neg_mask else "v1"
    flags, _ = VARIANTS[variant]
    stem = f"{'adj107v2' if a.neg_mask else 'adj107'}_s{a.seed}"
    FZ.need(not list(out.glob(f"aplus2018-{stem}.step*.npz")),
            f"{out} already holds checkpoints of this run; nothing is overwritten")
    staging = private_dir(out / f".staging-{stem}", "staging directory")

    status = trainer(["--reports", str(a.reports), "--out", str(staging), "--meta", str(a.meta),
                      "--seed", str(a.seed), *flags])
    FZ.need(status == 0, f"train.py exited {status}")
    meta = read_json(a.meta, "training record")
    FZ.need(meta.get("reports_sha256") == pins.reports_sha256, "training record: other reports")
    for step in sorted(int(k) for k in meta["checkpoints"]):
        made = staging / f"{stem}.step{step}.npz"
        FZ.need(made.is_file() and not made.is_symlink(), f"train.py did not write {made.name}")
        os.replace(made, out / FZ.aplus2018_name(variant, str(a.seed), step))
    staging.rmdir()
    print(f"trained {variant} seed {a.seed}")
    return 0


# ---------------------------------------------------------------------------------------
# collect: check the chain weights -> cands -> selection, and write the freeze entry.
# ---------------------------------------------------------------------------------------
def cands_digest(log: Path) -> str:
    """The parameter digest ``evaluate.py cands`` printed last, after its progress lines. A run
    that was cut off printed none."""
    lines = FZ.read_bytes(log, "cands log").decode("utf-8", "replace").strip().split("\n")
    last = FZ.parse_json(lines[-1].encode("utf-8"), f"last line of {log.name}")
    FZ.need(isinstance(last, dict) and isinstance(last.get("weights_sha256"), str), f"{log.name}: the run did not finish")
    return last["weights_sha256"]


def cmd_collect(a, *, pins: P.Pins = P.PRODUCTION, environment=check_environment) -> int:
    environment()
    check_carried_code(pins)
    import adj107_core as C  # JAX, to check each file's parameter digest

    records, weights = Path(a.records), Path(a.weights)
    seeds, selected, files = {}, {}, {}
    for s in SEEDS:
        digests = {}                                  # (variant, step) -> (name, file sha, parameter sha)
        for variant, (_, recorded) in VARIANTS.items():
            meta = read_json(records / f"meta-{variant}-s{s}.json", "training record")
            FZ.need(meta.get("seed") == s and meta.get("variant") == recorded
                    and meta.get("reports_sha256") == pins.reports_sha256
                    and meta.get("code_sha256") == meta.get("code_sha256_at_end") == C.code_sha256()
                    and meta.get("hparams", {}).get("steps") == STEPS
                    and set(meta.get("checkpoints", {})) == {str(c) for c in CKPTS},
                    f"meta-{variant}-s{s}.json: not this seed's full {variant} run on the pinned data and code")
            FZ.need(all(meta.get("numerics", {}).get(k) == PINNED[k] for k in ("jax", "optax", "numpy")),
                    f"meta-{variant}-s{s}.json: trained with other library versions")
            for step in CKPTS:
                name = FZ.aplus2018_name(variant, str(s), step)
                want = meta["checkpoints"][str(step)]["weights_sha256"]
                path = weights / name
                FZ.need(path.is_file() and not path.is_symlink(), f"checkpoint {name} is missing")
                FZ.need(C.weights_sha256(C.load_weights(str(path))) == want, f"checkpoint {name}: not the trained weights")
                FZ.need(cands_digest(records / f"cands-{variant}-s{s}-step{step}.log") == want,
                        f"cands-{variant}-s{s}-step{step}.log was made with other weights")
                digests[(variant, step)] = (name, FZ.sha256_file(path), want)
                files[name] = digests[(variant, step)][1]
        dev = read_json(records / f"dev-s{s}.json", "selection report")
        grid = {f"{v}:{c}@{t}" for v in VARIANTS for c in CKPTS for t in EV.TAUS15}
        FZ.need(set(dev.get("grid", {})) == grid, f"dev-s{s}.json does not cover the {len(grid)} settings of 16.3")
        sel = dev["selected"]
        name, file_sha, weights_sha = digests[(sel["variant"], sel["checkpoint"])]
        seeds[str(s)] = dict(file=name, file_sha256=file_sha, weights_sha256=weights_sha, variant=sel["variant"],
                             checkpoint=sel["checkpoint"], tau=sel["tau"])
        selected[str(s)] = sel
    entry = {"status": "pinned", "seeds": seeds}
    FZ.need(len({w["weights_sha256"] for w in seeds.values()}) == len(SEEDS), "two seeds have the same weights")
    FZ.need(all(w["weights_sha256"] != pins.frozen_weights_sha256 for w in seeds.values()),
            "a seed is the frozen 2019 model")
    doc = {"freeze_arm_A+2018": entry, "selected": selected, "checkpoints": files}
    paths.refuse_inside_repo(Path(a.out).parent, "--out directory")
    with paths.open_private(a.out, "--out") as fh:
        fh.write(json.dumps(doc, indent=1, sort_keys=True) + "\n")
    print(json.dumps(selected, sort_keys=True))
    return 0


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    t = sub.add_parser("train")
    t.add_argument("--reports", required=True, type=Path)
    t.add_argument("--out", required=True, type=Path)
    t.add_argument("--meta", required=True, type=Path)
    t.add_argument("--seed", required=True, type=int)
    t.add_argument("--neg-mask", action="store_true")
    c = sub.add_parser("collect")
    for name in ("weights", "records", "out"):
        c.add_argument(f"--{name}", required=True, type=Path)
    a = ap.parse_args(argv)
    try:
        return {"train": cmd_train, "collect": cmd_collect}[a.cmd](a)
    except FZ.Refused as e:
        print(f"aplus2018 refused: {e}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
