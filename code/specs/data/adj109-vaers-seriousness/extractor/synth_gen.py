"""synth_gen.py -- synthetic gold narratives for the cited-inference extractor.

See SYNTHETIC-DATA.md for the design. In one line: the generator composes a
narrative from parts it chose, tracking a byte cursor as it writes, so every
gold span (criterion phrase and each attribute cue) is exact by construction.
No lexicon, cue rule, or reporter flag decides a label; the composition does.

    python3 synth_gen.py --seed 1 --count 200 --out synth.jsonl
    python3 synth_gen.py --seed 1 --count 200 --check

Standard library only. Output is JSON Lines, one record per narrative, byte
offsets into the UTF-8 encoding of ``text`` (the ser_core.py convention).
"""

from __future__ import annotations

import argparse
import json
import random
import sys

KINDS = (
    "death",
    "life_threatening",
    "hospitalised",
    "hospital_prolonged",
    "disability",
    "congenital_anomaly",
)
POLARITIES = ("affirmed", "negated", "uncertain")
SUBJECTS = ("patient", "other_person")
TIMINGS = ("after_event", "before_event", "unspecified")


class Sentence:
    """One sentence as labelled parts, rendered to text with byte spans.

    Parts are (text, role) pairs. Roles: ``plain``, ``criterion``,
    ``cue:polarity``, ``cue:subject``, ``cue:timing``. Rendering joins the
    parts, capitalises the first letter, and records the byte span and the
    exact substring of every non-plain part, so spans can never drift from
    the text they cite.
    """

    def __init__(self) -> None:
        self.parts: list[tuple[str, str]] = []

    def add(self, text: str, role: str = "plain") -> "Sentence":
        if text:
            self.parts.append((text, role))
        return self

    def render(self, byte_cursor: int) -> tuple[str, dict[str, list]]:
        texts = [t for t, _ in self.parts]
        if texts:
            first = texts[0]
            for i, ch in enumerate(first):
                if ch.isalpha():
                    texts[0] = first[:i] + ch.upper() + first[i + 1 :]
                    break
        spans: dict[str, list] = {}
        cursor = byte_cursor
        for (raw, role), text in zip(self.parts, texts):
            width = len(text.encode("utf-8"))
            if role != "plain":
                spans.setdefault(role, []).append(
                    {"span": [cursor, cursor + width], "quote": text}
                )
            cursor += width
            del raw
        return "".join(texts), spans


# ---------------------------------------------------------------------------
# Vocabulary. Subject phrases are recorded as the subject cue span, so an
# other-person statement cites the bytes that make it someone else's outcome.
# ---------------------------------------------------------------------------

PATIENT_SUBJECTS = ["she", "he", "the patient", "my daughter", "my son", "the child"]
OTHER_SUBJECTS = ["her mother", "his brother", "another patient", "a coworker", "the patient's father"]
AFTER_TIMING = ["two days after the vaccine", "the next morning", "six hours after the shot", "later that evening"]
BEFORE_TIMING = ["in 2015, years before the vaccine", "long before this vaccination", "back in 2019"]

NOISE = [
    "the vaccine was given in the left arm at the clinic",
    "no problems were noted during the 15 minute wait",
    "she takes a daily vitamin and no other medicines",
    "the lot number was written on the card",
    "he felt tired that evening and went to bed early",
    "a mild fever of 100.4 was recorded at home",
    "the school nurse sent a note home the same day",
    "breakfast was normal and appetite was fine",
    "the arm was a little sore where the needle went in",
    "we drove home and he watched tv for the rest of the day",
]

# Criterion words that assert nothing: instructions, questions, checklists.
DISTRACTORS = [
    "we were told to return to the hospital at once if breathing became difficult",
    "the leaflet says a serious reaction can cause death in rare cases",
    "the nurse asked whether he had ever been hospitalized before",
    "the form asks about disability benefits, which do not apply here",
    "instructions said to call 911 for any life-threatening symptoms",
    "nobody in the family has a congenital anomaly that we know of",
]


# ---------------------------------------------------------------------------
# Criterion clauses. Each polarity form is built from labelled parts, so the
# negation or uncertainty wording is itself a cited cue span. The criterion
# span covers only the criterion phrase, never the cues around it.
# ---------------------------------------------------------------------------

# kind -> (affirmed phrases, negated tails after "did not"/"was not", base verb forms)
# Negation uses one frame per kind below instead of a generic transform, so
# every sentence stays grammatical without a grammar engine.
_PHRASES: dict[str, dict[str, list[str]]] = {
    "death": {
        "affirmed": ["died", "passed away", "was pronounced dead at the scene"],
        "uncertain": ["may not survive the night", "might die, the doctor said"],
    },
    "life_threatening": {
        "affirmed": ["had a life-threatening reaction", "went into anaphylactic shock", "stopped breathing and needed epinephrine"],
        "uncertain": ["may be developing a life-threatening reaction", "might stop breathing, we were warned"],
    },
    "hospitalised": {
        "affirmed": ["was hospitalized", "was admitted to the hospital", "spent three days in hospital"],
        "uncertain": ["may need to be admitted to the hospital", "might need hospital care overnight"],
    },
    "hospital_prolonged": {
        "affirmed": ["had to stay in hospital five extra days", "remained in hospital longer than expected"],
        "uncertain": ["may have to stay in hospital longer", "might need a longer hospital stay"],
    },
    "disability": {
        "affirmed": ["was left unable to walk", "has permanent nerve damage in that arm", "lost the use of the left hand"],
        "uncertain": ["may lose some use of that arm", "might never walk the same again"],
    },
    "congenital_anomaly": {
        "affirmed": ["was born with a heart defect", "has a congenital heart anomaly"],
        "uncertain": ["may have a heart defect, tests are pending", "may have a congenital anomaly"],
    },
}

# Negated forms: "{subject} {neg-cue} {tail}" reads correctly for every kind.
_NEGATED: dict[str, list[tuple[str, str]]] = {
    "death": [("did not", "die"), ("never", "stopped breathing for good")],
    "life_threatening": [("did not", "have a life-threatening reaction"), ("never", "stopped breathing")],
    "hospitalised": [("was not", "admitted to the hospital"), ("never", "needed hospital care")],
    "hospital_prolonged": [("did not", "need a longer hospital stay"), ("was not", "kept in hospital any longer")],
    "disability": [("did not", "lose the use of that arm"), ("has no", "lasting disability")],
    "congenital_anomaly": [("showed no", "sign of a congenital anomaly"), ("did not", "have a birth defect")],
}


def criterion_sentence(rng: random.Random, kind: str, polarity: str,
                       subject: str, timing: str) -> Sentence:
    """One criterion statement with labelled criterion and cue spans."""
    s = Sentence()
    if kind == "congenital_anomaly":
        subj = rng.choice(["the baby", "the infant", "our baby"])
    else:
        subj = rng.choice(PATIENT_SUBJECTS if subject == "patient" else OTHER_SUBJECTS)
    s.add(subj, "cue:subject")
    s.add(" ")
    if polarity == "negated":
        cue, tail = rng.choice(_NEGATED[kind])
        s.add(cue, "cue:polarity")
        s.add(" ")
        s.add(tail, "criterion")
    elif polarity == "uncertain":
        phrase = rng.choice(_PHRASES[kind]["uncertain"])
        # The modal ("may"/"might"/"suspect") is the polarity cue; the rest of
        # the clause after it is the criterion phrase.
        cut = phrase.index(" ") + 1
        s.add(phrase[:cut].rstrip(), "cue:polarity")
        s.add(" ")
        s.add(phrase[cut:], "criterion")
    else:
        s.add(rng.choice(_PHRASES[kind]["affirmed"]), "criterion")
    if timing == "after_event":
        s.add(" ")
        s.add(rng.choice(AFTER_TIMING), "cue:timing")
    elif timing == "before_event":
        s.add(" ")
        s.add(rng.choice(BEFORE_TIMING), "cue:timing")
    s.add(".")
    return s


def plain_sentence(text: str) -> Sentence:
    s = Sentence()
    s.add(text)
    s.add(".")
    return s


# ---------------------------------------------------------------------------
# Record assembly. Blocks are shuffled; the recipe records the order so any
# record can be replayed and eyeballed.
# ---------------------------------------------------------------------------

def make_record(rng: random.Random, seed: int) -> dict:
    n_crit = rng.choices([0, 1, 2, 3], weights=[2, 5, 3, 1])[0]
    blocks: list[tuple[str, Sentence, dict | None]] = []
    for _ in range(rng.randint(1, 3)):
        blocks.append(("noise", plain_sentence(rng.choice(NOISE)), None))
    if rng.random() < 0.4:
        blocks.append(("distractor", plain_sentence(rng.choice(DISTRACTORS)), None))
    recipe_extra: list[dict] = []
    for _ in range(n_crit):
        kind = rng.choice(KINDS)
        polarity = rng.choice(POLARITIES)
        subject = rng.choice(SUBJECTS)
        timing = rng.choice(TIMINGS)
        if kind == "congenital_anomaly":
            subject = "patient"  # the baby is the patient in these templates
        sent = criterion_sentence(rng, kind, polarity, subject, timing)
        meta = {"kind": kind, "polarity": polarity, "subject": subject, "timing": timing}
        blocks.append((f"criterion:{kind}:{polarity}:{subject}:{timing}", sent, meta))
        recipe_extra.append(meta)
    rng.shuffle(blocks)

    text_parts: list[str] = []
    inferences: list[dict] = []
    recipe: list[str] = []
    cursor = 0
    for name, sent, meta in blocks:
        if text_parts:
            sep = rng.choice([" ", " ", "  ", "\n"])
            text_parts.append(sep)
            cursor += len(sep.encode("utf-8"))
        rendered, spans = sent.render(cursor)
        text_parts.append(rendered)
        cursor += len(rendered.encode("utf-8"))
        recipe.append(name)
        if meta is not None:
            cues = {
                role.split(":", 1)[1]: items
                for role, items in spans.items()
                if role.startswith("cue:")
            }
            inferences.append({
                **meta,
                "criterion_span": spans["criterion"][0],
                "cue_spans": cues,
            })
    inferences.sort(key=lambda inf: inf["criterion_span"]["span"][0])
    return {"text": "".join(text_parts), "inferences": inferences,
            "seed": seed, "recipe": recipe}


def generate(seed: int, count: int) -> list[dict]:
    return [make_record(random.Random(seed * 1_000_003 + i), seed * 1_000_003 + i)
            for i in range(count)]


# ---------------------------------------------------------------------------
# Self-checks: the generator proves its own gold, or fails closed.
# ---------------------------------------------------------------------------

def _slice_ok(raw: bytes, item: dict) -> bool:
    lo, hi = item["span"]
    if not (0 <= lo < hi <= len(raw)):
        return False
    try:
        return raw[lo:hi].decode("utf-8") == item["quote"]
    except UnicodeDecodeError:
        return False


def validate_record(rec: dict) -> list[str]:
    problems: list[str] = []
    raw = rec["text"].encode("utf-8")
    crit_spans = []
    for inf in rec["inferences"]:
        if inf["kind"] not in KINDS:
            problems.append(f"unknown kind {inf['kind']!r}")
        if not _slice_ok(raw, inf["criterion_span"]):
            problems.append(f"criterion span does not slice: {inf['criterion_span']}")
        crit_spans.append(tuple(inf["criterion_span"]["span"]))
        cues = inf.get("cue_spans", {})
        for items in cues.values():
            for item in items:
                if not _slice_ok(raw, item):
                    problems.append(f"cue span does not slice: {item}")
        if inf["polarity"] in ("negated", "uncertain") and "polarity" not in cues:
            problems.append("non-affirmed inference without a polarity cue")
        if inf["subject"] == "other_person" and "subject" not in cues:
            problems.append("other-person inference without a subject cue")
        if inf["timing"] in ("after_event", "before_event") and "timing" not in cues:
            problems.append("timed inference without a timing cue")
    ordered = sorted(crit_spans)
    for (a_lo, a_hi), (b_lo, _b_hi) in zip(ordered, ordered[1:]):
        if b_lo < a_hi:
            problems.append(f"criterion spans overlap: {(a_lo, a_hi)} vs {(b_lo, _b_hi)}")
    return problems


def check_records(records: list[dict], seed: int, count: int) -> list[str]:
    problems: list[str] = []
    for i, rec in enumerate(records):
        problems += [f"record {i}: {p}" for p in validate_record(rec)]
    again = generate(seed, count)
    if json.dumps(again, sort_keys=True) != json.dumps(records, sort_keys=True):
        problems.append("regeneration with the same seed is not identical")
    if count >= 200:
        kinds = {inf["kind"] for r in records for inf in r["inferences"]}
        if kinds != set(KINDS):
            problems.append(f"kinds missing at count {count}: {set(KINDS) - kinds}")
        distracted = sum("distractor" in r["recipe"] for r in records)
        if distracted < count // 5:
            problems.append(f"distractor floor missed: {distracted}/{count}")
    return problems


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--count", type=int, default=200)
    ap.add_argument("--out", default=None, help="output JSONL path (default: stdout)")
    ap.add_argument("--check", action="store_true", help="validate instead of writing")
    args = ap.parse_args(argv)
    records = generate(args.seed, args.count)
    if args.check:
        problems = check_records(records, args.seed, args.count)
        for p in problems:
            print(f"PROBLEM: {p}", file=sys.stderr)
        print(f"synth-v1: {args.count} records, {len(problems)} problem(s)")
        return 1 if problems else 0
    lines = "".join(json.dumps(r) + "\n" for r in records)
    if args.out:
        with open(args.out, "w", encoding="utf-8") as fh:
            fh.write(lines)
    else:
        sys.stdout.write(lines)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

