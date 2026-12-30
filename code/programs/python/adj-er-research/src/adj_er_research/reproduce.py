"""Rebuild the selected compact and prose export from fixed synthetic seeds."""

import shutil
import subprocess
import sys
from argparse import ArgumentParser
from pathlib import Path

from .compose_prose import compose
from .schema import GROUPS


def run_module(module, *args):
    subprocess.run(
        [sys.executable, "-B", "-m", f"adj_er_research.{module}", *map(str, args)],
        check=True,
    )


def reproduce(root: Path):
    root.mkdir(parents=True)
    base, curriculum, frozen = (
        root / name for name in ("baseline", "curriculum", "frozen")
    )
    run_module("train", "--skip-test", "--output", base)
    run_module("train", "--skip-test", "--extra-train", 36000, "--output", curriculum)
    frozen.mkdir()
    shutil.copyfile(base / "router.json", frozen / "router.json")
    for group in GROUPS:
        shutil.copyfile(curriculum / f"{group}.json", frozen / f"{group}.json")

    dev, train = curriculum / "dev.jsonl", curriculum / "train.jsonl"
    selective, refit = root / "selective", root / "refit"
    run_module(
        "calibrate", "--model-root", frozen, "--dev", dev, "--output-dir", selective
    )
    run_module(
        "refine",
        "--base",
        selective / "model",
        "--train",
        train,
        "--dev",
        dev,
        "--out",
        refit,
    )
    assertion = root / "assertion"
    run_module(
        "train_assertion",
        "--balanced",
        "--train",
        train,
        "--contrast",
        refit / "contrast.jsonl",
        "--base",
        refit / "model",
        "--output",
        assertion,
    )

    prose_input = root / "prose-data"
    run_module("prose_data", "--train", train, "--dev", dev, "--output", prose_input)
    prose_train, prose_dev = (
        prose_input / "train-long.jsonl",
        prose_input / "dev-long.jsonl",
    )
    prose_router, prose_readers = root / "prose-router.json", root / "prose-readers"
    run_module(
        "train_prose_router",
        "--train",
        train,
        "--train-long",
        prose_train,
        "--dev",
        dev,
        "--dev-long",
        prose_dev,
        "--output",
        prose_router,
    )
    run_module(
        "train_prose",
        "--require-cue",
        "--train",
        prose_train,
        "--base",
        assertion / "model",
        "--out",
        prose_readers,
    )
    compose(assertion / "model", prose_readers / "model", prose_router, root / "model")

    with (root / "train.jsonl").open("wb") as out:
        for path in (train, refit / "contrast.jsonl", prose_train):
            with path.open("rb") as data:
                shutil.copyfileobj(data, out)


def main(argv=None):
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    reproduce(parser.parse_args(argv).output)


if __name__ == "__main__":
    main()
