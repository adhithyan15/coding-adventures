"""Train an optional scoped quotation specialist within each existing page."""

import json
from argparse import ArgumentParser
from collections import Counter
from pathlib import Path
from random import Random

from . import train_prose
from .enclosed import CUE, DIM, contexts, features, quote_windows, sigmoid
from .pool import load
from .schema import GROUPS

TRAIN = {
    "current": [
        ("Pt reports ", " on arrival"),
        ("At bedside the nurse observed ", " in the patient"),
        ("History from the patient today includes ", " in the current episode"),
        ("Witness confirms for the patient ", " in this encounter"),
        ("Arrival finding ", " applies to this patient"),
        ("The patient's description is ", " in the new visit"),
        ("Triage record quotes ", " from the patient today"),
        ("At triage, current complaint ", " was reported to staff"),
        ("EMS reports ", " for the patient at the current visit"),
        ("Arriving today, the patient endorsed ", " before evaluation"),
        ("The intake field reads ", " as a current observation"),
        ("Arrival note records ", " on the patient, not on the caregiver"),
        ("Earlier today the patient noted ", " for this episode"),
        ("Arrival update quotes ", " and refers to the patient now"),
    ],
    "other": [
        ("Intake quotes ", " as the caregiver's own symptom"),
        ("A family member describes ", " in herself"),
        ("The other patient's chart mentions ", " by mistake"),
        ("This belongs to the visitor: ", " and is unrelated to the patient"),
        ("Companion's report includes ", " when asked about the companion"),
        ("Arrival intake repeats ", " about the sibling, not this patient"),
        ("Quoted report: ", " belongs to the patient's father"),
        ("The relative said ", " about themselves"),
    ],
    "past": [
        ("Previous admission noted ", " which resolved"),
        ("Copied old chart says ", " from last year"),
        ("Note cites ", " as historical history only"),
        ("At the remote visit the record showed ", " and now it is resolved"),
        ("Intake reviews ", " from a past encounter"),
        ("The recorded phrase ", " belongs to the last hospital stay"),
        ("History review repeats ", " from a previous discharge"),
        ("Chart mentions ", " at a prior visit rather than today"),
    ],
    "hypothetical": [
        ("Return precautions mention ", " if it develops"),
        ("Nurse discussed ", " as a possible future warning"),
        ("Protocol says to ask about ", " should symptoms start"),
        ("Discussed ", " only as a hypothetical"),
        ("The handout advises to watch for ", " or call if it begins"),
        ("The wording ", " is a question, not a finding"),
        ("The clinician would recheck if ", " developed"),
        ("Asked about ", " but no response was documented"),
    ],
    "admin": [
        ("Practice worksheet uses ", " as an example"),
        ("The printed card shows ", " in its training text"),
        ("This stock checkbox label is ", " with no response"),
        ("The template has an entry for ", " and it is unmarked"),
        ("Registration screen displays ", " as help text"),
        ("The orientation sheet quotes ", " as a sample answer"),
        ("Clerk copied ", " into a mock form"),
        ("The field label reads ", " and was left blank"),
    ],
    "corrected": [
        ("An initial fragment says ", " but the entry was corrected"),
        ("Chart text shows ", " and was entered in error"),
        ("Correction withdraws ", " from this encounter"),
        ("The RN retracts ", " because it was a wrong chart entry"),
        ("Earlier note contained ", " before a correction was filed"),
        ("The postscript disavows ", " because it belongs to another person"),
        ("The pasted report of ", " was superseded and withdrawn"),
        ("The chart first said ", " and then the author corrected it"),
    ],
}
SELECT = {
    "current": [
        ("Current encounter summary: ", " per the individual in triage"),
        ("The patient confirms ", " today"),
        ("On the arrival sheet ", " describes today's patient"),
        ("Main concern in this visit is ", " reported by the patient"),
    ],
    "other": [
        ("The companion volunteers ", " in reference to herself"),
        ("Clerk pastes ", " from the father's account, not the patient"),
        ("At arrival the spouse says ", " about his own condition"),
    ],
    "past": [
        ("A chart from a year ago notes ", " with no current recurrence"),
        ("Previous discharge note records ", " as a resolved event"),
        ("The nurse reads ", " from a historical record"),
    ],
    "hypothetical": [
        ("The advice card says ", " may develop later"),
        ("Exercise asks whether ", " would warrant follow-up"),
        ("The instructions mention ", " only if it happens"),
    ],
    "admin": [
        ("The worksheet shows ", " as an illustrative example"),
        ("A mandatory checkbox is labeled ", " but nobody answered it"),
        ("Printed orientation script lists ", " as stock wording"),
    ],
    "corrected": [
        ("The clinician invalidates ", " as an old assignment"),
        ("The arrival note retracts ", " after identifying a wrong entry"),
        ("Scratch the chart line ", " which was entered in error"),
    ],
}


def examples(bank, templates, seed, n):
    rng = Random(seed)
    result = []
    neg = [k for k in templates if k != "current"]
    for pair, phrase in enumerate(rng.choices(sorted(bank), k=n)):
        other = neg[pair % len(neg)]
        pairs = (("“", "”"), ("(", ")"), ('"', '"'))
        safe = [(a, b) for a, b in pairs if a not in phrase and b not in phrase]
        if not safe:
            continue
        left, right = rng.choice(safe)
        for label, cat in ((1, "current"), (0, other)):
            pre, tail = rng.choice(templates[cat])
            begin = ("☞ Registration complete. " + pre + left).encode()
            raw = (
                begin
                + phrase.encode()
                + (right + tail + ". Next item pending.").encode()
            )
            result.append(
                {
                    "id": f"scope-{seed}-{pair:05d}-{label}",
                    "input": raw.decode(),
                    "a": len(begin),
                    "b": len(begin) + len(phrase.encode()),
                    "label": label,
                    "group": cat,
                }
            )
    return result


EXPERT_FRAMES = (
    ("Intake captures ", " in this encounter"),
    ("Bedside account includes ", " per the visitor who provided the history"),
    ("The patient account says ", ", at presentation"),
    ("Arrival description lists ", ", transcribed into the current note"),
)
PAST = (
    "Previous chart only describes ",
    "This is a family history example ",
    "A past encounter lists ",
    "A visitor's own past report includes ",
)
NEUTRAL = (
    "paperwork still pending",
    "transport team reached reception",
    "companion is waiting outside",
    "chair requested at reception",
    "identification confirmed",
    "doorway cleared",
    "forms unsigned",
)
DELIMITERS = (("“", "”"), ("(", ")"), ('"', '"'))


def exact_phrases(row):
    raw = row["input"].encode()
    return [(raw[slice(*f["span"])].decode(), f) for f in row["facts"]]


def render(source, templates, seed):
    rng = Random(seed)
    distractors = sorted({p for r in source for p, _ in exact_phrases(r)})
    output = []
    for row in source:
        entries = exact_phrases(row)
        entries.extend(
            (rng.choice(distractors), None) for _ in range(1 + rng.randrange(2))
        )
        entries.append((rng.choice(NEUTRAL), False))
        rng.shuffle(entries)
        note = bytearray("🗂 Intake coordinator recording the following. ".encode())
        facts = []
        for phrase, tag in entries:
            if tag is None:
                lead, tail = rng.choice(PAST), ", outside this encounter"
            elif tag is False:
                lead, tail = "Desk note reads ", ", administrative"
            else:
                lead, tail = rng.choice(templates)
            left, right = rng.choice(DELIMITERS)
            note.extend((lead + left).encode())
            start = len(note)
            note.extend(phrase.encode())
            if tag:
                facts.append(tag | {"span": [start, len(note)]})
            note.extend((right + tail + "; ").encode())
        output.append(
            {"id": "long-" + row["id"], "input": note.decode(), "facts": facts}
        )
    return output


def ex_vector(record):
    return features(*contexts(record["input"].encode())[record["a"], record["b"]])


def fit(training):
    import numpy as np

    unique = Counter(
        (tuple(sorted(ex_vector(x).items())), x["label"]) for x in training
    )
    x = np.zeros((len(unique), DIM + 2 * len(CUE)), np.float32)
    y = np.zeros(len(unique), np.float32)
    w = np.zeros(len(unique), np.float32)
    for j, ((feat, label), count) in enumerate(unique.items()):
        for i, v in feat:
            x[j, i] = v
        y[j] = label
        w[j] = min(4, count**0.25)
    param = np.zeros(x.shape[1], np.float32)
    bias = 0.0
    for _ in range(650):
        logit = x @ param + bias
        residual = w * (1 / (1 + np.exp(-logit)) - y)
        param -= 0.1 * (x.T @ residual / len(y) + 0.00055 * param)
        bias -= float(0.1 * residual.mean())
    return {"weight": param.tolist(), "bias": bias, "unique_contexts": len(unique)}


def stats(scored_rows, t):
    c = Counter()
    for label, p, kind in scored_rows:
        c["gold_pos" if label else "gold_neg"] += 1
        if p >= t:
            c["true_pos" if label else "false_pos"] += 1
            c["accepted_" + kind] += 1
    return dict(c)


def _read_split(path, prefixes):
    records = [
        json.loads(line) for line in path.read_text(encoding="utf-8").splitlines()
    ]
    if not records or not all(row["id"].startswith(prefixes) for row in records):
        raise ValueError(f"Unexpected or empty split: {path}")
    return records


def _write_json(path, data):
    path.write_text(
        json.dumps(data, sort_keys=True, allow_nan=False) + chr(10), encoding="utf-8"
    )


def _train_scope(original, dev, output):
    original_bank = {phrase for row in original for phrase, _ in exact_phrases(row)}
    dev_bank = {phrase for row in dev for phrase, _ in exact_phrases(row)}
    if {p.casefold() for p in original_bank} & {p.casefold() for p in dev_bank}:
        raise ValueError("The scope TRAIN and DEV phrase sets intersect")
    model = fit(examples(original_bank, TRAIN, 172301, 4000))
    select = examples(dev_bank, SELECT, 172302, 1500)
    scores = [(r["label"], sigmoid(model, ex_vector(r)), r["group"]) for r in select]
    points = (
        0.50,
        0.55,
        0.60,
        0.65,
        0.70,
        0.75,
        0.80,
        0.85,
        0.90,
        0.93,
        0.95,
        0.97,
        0.98,
        0.99,
        0.995,
        0.999,
    )
    grid = {t: stats(scores, t) for t in points}
    eligible = [t for t in points if grid[t].get("false_pos", 0) * 200 <= len(select)]
    if not eligible:
        raise RuntimeError(
            "No training-derived threshold cleared the DEV attribution gate"
        )
    model["threshold"] = max(
        eligible,
        key=lambda t: (grid[t].get("true_pos", 0), -grid[t].get("false_pos", 0), t),
    )
    _write_json(
        output / "scope-dev.json", {"threshold": model["threshold"], "grid": grid}
    )
    return model


def main(argv=None):
    parser = ArgumentParser(description=__doc__)
    for name in ("train", "curriculum", "dev", "base", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args(argv)
    original = _read_split(args.train, "train-")
    curriculum = _read_split(args.curriculum, ("train-", "curriculum-"))
    dev = _read_split(args.dev, "dev-")
    args.output.mkdir(parents=True)
    model = _train_scope(original, dev, args.output)
    expanded = [r for r in curriculum if r["id"].startswith("curriculum-")]
    rng = Random(2956)
    picked = rng.sample(original, 4000) + rng.sample(expanded, 6000)
    rng.shuffle(picked)
    training = args.output / "enclosed-train.jsonl"
    with training.open("w", encoding="utf-8") as stream:
        for row in render(picked, EXPERT_FRAMES, 72571):
            print(json.dumps(row, ensure_ascii=False, sort_keys=True), file=stream)
    intermediate = args.output / "fit"
    train_prose.main(
        [
            "--train",
            str(training),
            "--base",
            str(args.base),
            "--out",
            str(intermediate),
            "--require-cue",
        ],
        window_source=quote_windows,
        epochs=64,
    )
    export = args.output / "model"
    export.mkdir()
    for group in GROUPS:
        name = f"{group}.json"
        page = load(args.base / name)
        page["_enclosed_reader"] = load(intermediate / "model" / name)["_span_reader"]
        _write_json(export / name, page)
    (export / "router.json").write_bytes((args.base / "router.json").read_bytes())
    config = load(args.base / "selective.json")
    config["enclosure"] = {"scope": model, "confidence": 0.97}
    _write_json(export / "selective.json", config)


if __name__ == "__main__":
    main()
