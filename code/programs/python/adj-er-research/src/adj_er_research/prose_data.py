"""Build training and calibration variants only. Preserve original phrase bytes."""

import argparse
import json
import random
from pathlib import Path

from .prose_router import features, segments
from .schema import EXPERT, GROUPS

NAMES = list(GROUPS)


def read(path, prefixes=None):
    with path.open() as stream:
        for line in stream:
            row = json.loads(line)
            if prefixes is not None and not row["id"].startswith(prefixes):
                raise ValueError("Unexpected split identifier")
            yield row


def phrases(row):
    raw = row["input"].encode()
    for f in row["facts"]:
        a, b = f["span"]
        yield raw[a:b].decode(), f


def augment(rows, dev):
    rnd = random.Random(8402 if dev else 8401)
    pool = sorted({p for row in rows for p, _ in phrases(row)})
    starts = (
        [
            "After checking in at the desk, the patient went over today's concerns with the intake nurse.",
            "A relative helped with registration while the triage clerk reviewed contact details.",
        ]
        if dev
        else [
            "At the start of the visit the patient described the following issues to staff.",
            "An interpreter helped the nurse with today's interview at the intake station.",
        ]
    )
    lead = (
        [
            "As the patient tells it, ",
            "During review we noted ",
            "The bedside update includes ",
            "At this visit there is ",
        ]
        if dev
        else [
            "For this patient today, ",
            "In the current interview we heard ",
            "The nurse reports ",
            "At the bedside there was ",
        ]
    )
    history = (
        [
            "A prior chart describes ",
            "Family history from an aunt lists ",
            "For a previous illness only the record mentions ",
        ]
        if dev
        else [
            "During a prior admission the chart shows ",
            "In the family history a relative reported ",
            "Remote history includes ",
        ]
    )
    for row in rows:
        chunks = [(rnd.choice(lead) + p, f, p) for p, f in phrases(row)]
        for _ in range(rnd.randrange(1, 3)):
            chunks.append((rnd.choice(history) + rnd.choice(pool), None, None))
        rnd.shuffle(chunks)
        text = rnd.choice(starts)
        facts = []
        for i, (chunk, f, p) in enumerate(chunks):
            text += (" " if i == 0 else rnd.choice(["; ", ". "])) + chunk
            if f:
                end = len(text.encode())
                facts.append(dict(f, span=[end - len(p.encode()), end]))
        text += ". " + (
            "A companion is waiting near reception."
            if dev
            else "Personal items are with the family."
        )
        yield {"id": "long-" + row["id"], "input": text, "facts": facts}


def targets(row):
    groups = {EXPERT[f["field"]] for f in row["facts"]}
    return [int(x in groups) for x in NAMES]


def encode(rows):
    from collections import Counter

    counter = Counter()
    for row in rows:
        raw = row["input"].encode()
        for a, b in segments(row["input"]):
            labels = {
                EXPERT[f["field"]]
                for f in row["facts"]
                if a < f["span"][1] and f["span"][0] < b
            }
            counter[features(raw[a:b]), tuple(int(x in labels) for x in NAMES)] += 1
    return counter


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--train", type=Path, required=True)
    parser.add_argument("--dev", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args(argv)
    train = list(read(args.train, ("train-", "curriculum-")))
    dev = list(read(args.dev, ("dev-",)))
    if len(train) < 12000 or len(dev) < 4000:
        raise ValueError("Expected full synthetic TRAIN and DEV splits")
    args.output.mkdir(parents=True)
    for name, rows in (
        ("train", random.Random(314).sample(train, 12000)),
        ("dev", dev),
    ):
        with (args.output / f"{name}-long.jsonl").open("w", encoding="utf-8") as stream:
            for row in augment(rows, name == "dev"):
                print(json.dumps(row, sort_keys=True, ensure_ascii=False), file=stream)


if __name__ == "__main__":
    main()
