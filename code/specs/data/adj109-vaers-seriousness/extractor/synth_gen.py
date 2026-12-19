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
_PHRASES: dict[str, list[str]] = {
    "death": ["died", "passed away", "was pronounced dead at the scene"],
    "life_threatening": ["had a life-threatening reaction", "went into anaphylactic shock", "stopped breathing and needed epinephrine"],
    "hospitalised": ["was hospitalized", "was admitted to the hospital", "spent three days in hospital"],
    "hospital_prolonged": ["had to stay in hospital five extra days", "remained in hospital longer than expected"],
    "disability": ["was left unable to walk", "has permanent nerve damage in that arm", "lost the use of the left hand"],
    "congenital_anomaly": ["was born with a heart defect", "has a congenital heart anomaly"],
}

# Uncertain forms are explicit (cue, criterion, plain tail) triples. The
# criterion span must contain only the criterion phrase: no modal, no
# trailing clause. A test pins every triple's criterion text.
_UNCERTAIN: dict[str, list[tuple[str, str, str]]] = {
    "death": [("may not", "survive the night", ""), ("might", "die", ", the doctor said")],
    "life_threatening": [("may be developing", "a life-threatening reaction", ""), ("might", "stop breathing", ", we were warned")],
    "hospitalised": [("may need to be", "admitted to the hospital", ""), ("might need", "hospital care overnight", "")],
    "hospital_prolonged": [("may have to", "stay in hospital longer", ""), ("might need", "a longer hospital stay", "")],
    "disability": [("may", "lose some use of that arm", ""), ("might", "never walk the same again", "")],
    "congenital_anomaly": [("may have", "a heart defect", ", tests are pending"), ("may have", "a congenital anomaly", "")],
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
        cue, phrase, tail = rng.choice(_UNCERTAIN[kind])
        s.add(cue, "cue:polarity")
        s.add(" ")
        s.add(phrase, "criterion")
        s.add(tail)
    else:
        s.add(rng.choice(_PHRASES[kind]), "criterion")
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

def _slice_ok(raw: bytes, item: object) -> bool:
    """True only for a well-shaped {span: [lo, hi], quote: str} that slices.

    Records read back from disk are untrusted input: every type is checked
    before use, and any malformed shape is a plain False, never a crash.
    """
    if not isinstance(item, dict):
        return False
    span, quote = item.get("span"), item.get("quote")
    if not isinstance(span, list) or len(span) != 2:
        return False
    lo, hi = span
    if not isinstance(lo, int) or not isinstance(hi, int) or isinstance(lo, bool) or isinstance(hi, bool):
        return False
    if not isinstance(quote, str) or not (0 <= lo < hi <= len(raw)):
        return False
    try:
        return raw[lo:hi].decode("utf-8") == quote
    except UnicodeDecodeError:
        return False


def validate_record(rec: object) -> list[str]:
    if not isinstance(rec, dict) or not isinstance(rec.get("text"), str):
        return ["record is not an object with a text string"]
    if not isinstance(rec.get("inferences"), list):
        return ["record inferences is not a list"]
    problems: list[str] = []
    try:
        raw = rec["text"].encode("utf-8")
    except UnicodeEncodeError:
        return ["record text is not encodable as UTF-8 (lone surrogate?)"]
    all_spans: list[tuple[int, int]] = []
    for inf in rec["inferences"]:
        if not isinstance(inf, dict):
            problems.append(f"inference is not an object: {inf!r}")
            continue
        if inf.get("kind") not in KINDS:
            problems.append(f"unknown kind {inf.get('kind')!r}")
        if inf.get("polarity") not in POLARITIES:
            problems.append(f"unknown polarity {inf.get('polarity')!r}")
        if inf.get("subject") not in SUBJECTS:
            problems.append(f"unknown subject {inf.get('subject')!r}")
        if inf.get("timing") not in TIMINGS:
            problems.append(f"unknown timing {inf.get('timing')!r}")
        crit = inf.get("criterion_span")
        if _slice_ok(raw, crit):
            all_spans.append(tuple(crit["span"]))  # type: ignore[union-attr]
        else:
            problems.append(f"criterion span does not slice: {crit!r}")
        cues = inf.get("cue_spans", {})
        if not isinstance(cues, dict):
            problems.append("cue_spans is not an object")
            cues = {}
        for role, items in cues.items():
            if role not in ("polarity", "subject", "timing"):
                problems.append(f"unknown cue role {role!r}")
            if not isinstance(items, list) or not items:
                problems.append(f"empty cue list for role {role!r}")
                continue
            for item in items:
                if _slice_ok(raw, item):
                    all_spans.append(tuple(item["span"]))  # type: ignore[union-attr]
                else:
                    problems.append(f"cue span does not slice: {item!r}")
        if inf.get("polarity") in ("negated", "uncertain") and not cues.get("polarity"):
            problems.append("non-affirmed inference without a polarity cue")
        if inf.get("subject") == "other_person" and not cues.get("subject"):
            problems.append("other-person inference without a subject cue")
        if inf.get("timing") in ("after_event", "before_event") and not cues.get("timing"):
            problems.append("timed inference without a timing cue")
    ordered = sorted(all_spans)
    for (a_lo, a_hi), (b_lo, b_hi) in zip(ordered, ordered[1:]):
        if b_lo < a_hi:
            problems.append(f"spans overlap: {(a_lo, a_hi)} vs {(b_lo, b_hi)}")
    return problems


def expressible_cells() -> set[tuple[str, str, str, str]]:
    """Every kind x polarity x subject x timing cell the templates can emit.

    Congenital-anomaly templates name the baby, who is the patient, so its
    other-person cells are unreachable by design (stated in SYNTHETIC-DATA.md).
    """
    return {(k, p, s, t) for k in KINDS for p in POLARITIES
            for s in SUBJECTS for t in TIMINGS
            if not (k == "congenital_anomaly" and s == "other_person")}


def check_records(records: list[dict], seed: int, count: int) -> list[str]:
    problems: list[str] = []
    for i, rec in enumerate(records):
        problems += [f"record {i}: {p}" for p in validate_record(rec)]
    again = generate(seed, count)
    if json.dumps(again, sort_keys=True) != json.dumps(records, sort_keys=True):
        problems.append("regeneration with the same seed is not identical")
    if count >= 1000:
        # Balance floors from SYNTHETIC-DATA.md are only meaningful at scale:
        # every expressible cell appears, at least a third of records carry a
        # distractor, and at least a fifth carry two or more inferences.
        cells = {(i["kind"], i["polarity"], i["subject"], i["timing"])
                 for r in records for i in r["inferences"]}
        missing = expressible_cells() - cells
        if missing:
            problems.append(f"cells missing at count {count}: {sorted(missing)[:5]}")
        distracted = sum("distractor" in r["recipe"] for r in records)
        if distracted < count // 3:
            problems.append(f"distractor floor missed: {distracted}/{count}")
        multi = sum(len(r["inferences"]) >= 2 for r in records)
        if multi < count // 5:
            problems.append(f"multi-inference floor missed: {multi}/{count}")
    return problems


def check_jsonl(lines: list[str]) -> list[str]:
    """Validate emitted JSONL read back from disk, record by record.

    Beyond per-record shape, each record is regenerated from its stored
    seed and must match exactly, so relabelling, dropping, or duplicating
    records is caught. At 1000 or more lines the balance floors apply too.
    """
    problems: list[str] = []
    records: list[dict] = []
    seen_seeds: list[int] = []
    for n, line in enumerate(lines):
        if not line.strip():
            continue
        try:
            rec = json.loads(line)
        except (json.JSONDecodeError, RecursionError, ValueError) as exc:
            problems.append(f"line {n}: invalid JSON: {exc!r}")
            continue
        try:
            problems += [f"line {n}: {p}" for p in validate_record(rec)]
            seed = rec.get("seed") if isinstance(rec, dict) else None
            if not isinstance(seed, int) or isinstance(seed, bool):
                problems.append(f"line {n}: missing or non-integer seed")
            elif make_record(random.Random(seed), seed) != rec:
                problems.append(f"line {n}: record does not regenerate from its seed")
            else:
                records.append(rec)
                seen_seeds.append(seed)
        except (KeyError, TypeError, ValueError, AttributeError) as exc:
            problems.append(f"line {n}: malformed record: {exc!r}")
    if not records and not problems:
        problems.append("file contains no records")
    if seen_seeds:
        # generate() emits consecutive seeds, so duplicates, reordering, and
        # mid-file drops all break the run. A drop at the very end keeps the
        # run consecutive; that needs --expect-count (see main).
        expected = list(range(seen_seeds[0], seen_seeds[0] + len(seen_seeds)))
        if seen_seeds != expected:
            problems.append("seeds are not one consecutive run (duplicate, gap, or reorder)")
    if len(lines) >= 1000 and records:
        cells = {(i["kind"], i["polarity"], i["subject"], i["timing"])
                 for r in records for i in r["inferences"]}
        missing = expressible_cells() - cells
        if missing:
            problems.append(f"cells missing: {sorted(missing)[:5]}")
        distracted = sum("distractor" in r["recipe"] for r in records)
        if distracted < len(records) // 3:
            problems.append(f"distractor floor missed: {distracted}/{len(records)}")
        multi = sum(len(r["inferences"]) >= 2 for r in records)
        if multi < len(records) // 5:
            problems.append(f"multi-inference floor missed: {multi}/{len(records)}")
    return problems


MAX_COUNT = 1_000_000


def _publish(lines: list[str], out: str, force: bool) -> str | None:
    """Write validated JSONL atomically. Returns an error string or None.

    Refuses directories and symlinks, refuses to overwrite without
    ``force``, and never truncates the old file: the new content lands in
    a same-directory temporary file first and is renamed over the target
    only after every line is written.
    """
    import os
    import tempfile

    if os.path.isdir(out):
        return f"output path is a directory: {out}"
    if os.path.islink(out):
        return f"output path is a symlink, refusing to follow it: {out}"
    if os.path.exists(out) and not force:
        return f"output exists (pass --force to overwrite): {out}"
    directory = os.path.dirname(os.path.abspath(out))
    tmp = None
    published = False
    try:
        fd, tmp = tempfile.mkstemp(prefix=".synth-", dir=directory)
        with os.fdopen(fd, "w", encoding="utf-8") as fh:
            for line in lines:
                fh.write(line)
        if force:
            os.replace(tmp, out)
        else:
            # No-replace publish: hard-link fails if the target appeared
            # after the existence check above, closing the race. Parent
            # path components are not inspected; only the final name is.
            os.link(tmp, out)
            os.unlink(tmp)
        published = True
    except OSError as exc:
        return f"cannot write {out}: {exc}"
    finally:
        if tmp is not None and not published:
            try:
                os.unlink(tmp)
            except OSError:
                pass
    return None


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--count", type=int, default=200)
    ap.add_argument("--out", default=None, help="output JSONL path (default: stdout)")
    ap.add_argument("--force", action="store_true", help="overwrite an existing --out file")
    ap.add_argument("--check", action="store_true", help="validate generated records, write nothing")
    ap.add_argument("--check-file", default=None, metavar="PATH",
                    help="validate an emitted JSONL file read from disk")
    ap.add_argument("--expect-count", type=int, default=None,
                    help="with --check-file: exact record count expected "
                         "(catches truncation at the end of the file)")
    args = ap.parse_args(argv)

    if args.check_file:
        try:
            with open(args.check_file, encoding="utf-8") as fh:
                lines = fh.readlines()
        except (OSError, UnicodeDecodeError) as exc:
            print(f"cannot read {args.check_file}: {exc}", file=sys.stderr)
            return 2
        problems = check_jsonl(lines)
        if args.expect_count is not None:
            present = sum(1 for line in lines if line.strip())
            if present != args.expect_count:
                problems.append(
                    f"expected {args.expect_count} records, file has {present}")
        for p in problems:
            print(f"PROBLEM: {p}", file=sys.stderr)
        print(f"synth-v1: {len(lines)} lines, {len(problems)} problem(s)")
        return 1 if problems else 0

    if not 1 <= args.count <= MAX_COUNT:
        print(f"--count must be within 1..{MAX_COUNT}", file=sys.stderr)
        return 2
    records = generate(args.seed, args.count)
    # Nothing is emitted, to stdout or to a file, unless it validates.
    problems = check_records(records, args.seed, args.count)
    if problems:
        for p in problems:
            print(f"PROBLEM: {p}", file=sys.stderr)
        print(f"synth-v1: {args.count} records, {len(problems)} problem(s), nothing written")
        return 1
    if args.check:
        print(f"synth-v1: {args.count} records, 0 problem(s)")
        return 0
    lines = [json.dumps(r) + "\n" for r in records]
    if args.out:
        error = _publish(lines, args.out, args.force)
        if error:
            print(error, file=sys.stderr)
            return 2
    else:
        sys.stdout.writelines(lines)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

