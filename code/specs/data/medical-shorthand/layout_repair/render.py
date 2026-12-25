"""Vary syntax while keeping meaning and its complete qualifying span together.

The BIO reader previously learned that semicolons often end a fact. These
examples make an internal semicolon a field separator as often as a note
separator. Every clause explicitly owns a person and time. The independent
reader below recovers those fields and the state from finished text, so a
correct pointer alone cannot conceal a swapped label.
"""
import random
import re

import core
from pointer.contract import ATTRIBUTES, checked_record
from source_curriculum.render import AXES, SUBJECTS, TIMES, intended, phrase

# Format and recognition expressions are authored separately. Recognition does
# not consult the intended item; it recovers semantic attributes from the quote.
S = r"(?P<s>patient|pt|self|mother|mom|father|dad)"
T = r"(?P<t>currently|now|today|previously|prior|last year)"
P = r"(?P<p>.+)"
TRAIN = (
    ("{s} | time={t} | {p}", S + r" \| time=" + T + r" \| " + P),
    ("Chart of {s}: {p}; timing: {t}", r"Chart of " + S + r": " + P + r"; timing: " + T),
    ("subject={s}; time={t}; finding={p}", r"subject=" + S + r"; time=" + T + r"; finding=" + P),
    ("{p}; subject={s}; time={t}", P + r"; subject=" + S + r"; time=" + T),
    ("time={t}; {p}; subject={s}", r"time=" + T + r"; " + P + r"; subject=" + S),
    ("{t} | {s} | {p}", T + r" \| " + S + r" \| " + P),
    ("{p} | time={t} | for {s}", P + r" \| time=" + T + r" \| for " + S),
    ("{s}: {p} [time={t}]", S + r": " + P + r" \[time=" + T + r"\]"),
    ("For {s} [{t}]: {p}", r"For " + S + r" \[" + T + r"\]: " + P),
    ("{t}; {p}; recorded for {s}", T + r"; " + P + r"; recorded for " + S),
    ("{p} -- person: {s}; when: {t}", P + r" -- person: " + S + r"; when: " + T),
    ("Chart of {s} ({t}): {p}", r"Chart of " + S + r" \(" + T + r"\): " + P),
    ("finding: {p}; timing: {t}; person: {s}", r"finding: " + P + r"; timing: " + T + r"; person: " + S),
    ("{s} / when: {t} / {p}", S + r" / when: " + T + r" / " + P),
    ("{p} – {s}, {t}", P + r" – " + S + r", " + T),
    ("timing: {t}; person: {s}; {p}", r"timing: " + T + r"; person: " + S + r"; " + P),
)
DEV = (
    ("Chart of {s} | {p} | timing: {t}", r"Chart of " + S + r" \| " + P + r" \| timing: " + T),
    ("{p} [person: {s}; time={t}]", P + r" \[person: " + S + r"; time=" + T + r"\]"),
    ("when: {t} / {s}: {p}", r"when: " + T + r" / " + S + r": " + P),
)
TEST = (
    ("time={t}; Chart of {s}: {p}", r"time=" + T + r"; Chart of " + S + r": " + P),
    ("{s} [{p}]; timing: {t}", S + r" \[" + P + r"\]; timing: " + T),
    ("{p} / when: {t} / person: {s}", P + r" / when: " + T + r" / person: " + S),
)


def alias_index(catalog):
    result = {}
    for concept in catalog['concepts']:
        for alias in concept['aliases']:
            result.setdefault(alias.casefold(), set()).add((concept['predicate'], concept['value']))
    return result


def recover(quote, expression, catalog, *, aliases=None):
    match = re.fullmatch(expression, quote)
    if match is None:
        raise core.Invalid("repair quote does not match its declared syntax")
    fields = match.groupdict()
    person = next(k for k, v in SUBJECTS.items() if fields["s"] in v)
    when = next(k for k, v in TIMES.items() if fields["t"] in v)
    text = fields["p"].casefold()
    aliases = alias_index(catalog) if aliases is None else aliases
    kind, polarity, certainty = "fact", "affirmed", "certain"
    if text.endswith("?"):
        kind, polarity, certainty = "query", "unknown", "unknown"
        text = text[:-1]
        for prefix, suffix in (("any ", ""), ("is ", " reported"), ("was ", " found")):
            if text.startswith(prefix) and text.endswith(suffix):
                text = text[len(prefix):len(text) - len(suffix) if suffix else None]
                break
    elif text not in aliases:
        # "No clear source" is itself an alias for the observed unknown-source
        # value. Strip an ADDED cue only when the whole phrase is not an alias.
        for prefixes, state in (
            (("suggestive of ", "possible ", "suspicious for ", "uncertain ", "r/o ", "cannot exclude "),
             ("uncertainty", "affirmed", "possible")),
            (("no evidence of ", "negative for ", "without ", "no "), ("fact", "denied", "certain")),
            (("observed: ", "reported: ", "finding: "), ("fact", "affirmed", "certain")),
        ):
            found = next((p for p in prefixes if text.startswith(p)), None)
            if found is not None:
                text = text[len(found):]
                kind, polarity, certainty = state
                break
    meanings = aliases.get(text, set())
    if len(meanings) != 1:
        raise core.Invalid("repair phrase has ambiguous or unknown literal meaning")
    predicate, value = next(iter(meanings))
    return dict(zip(ATTRIBUTES, (kind, person, predicate, value, polarity, certainty, when), strict=True))


def record(catalog, split, index, seed, *, novel=False, aliases=None):
    if split not in {"train", "dev", "test"} or type(index) is not int or index < 0 or type(seed) is not int or not 0 <= seed < 2**31:
        raise core.Invalid("invalid repair rendering request")
    rng = random.Random(f"layout-repair-v2:{seed}:{split}:{index}:{novel}")
    aliases = alias_index(catalog) if aliases is None else aliases
    pool = (DEV if split == "dev" else TEST) if novel else TRAIN
    concepts = [c for c in catalog["concepts"] if "age_band" not in c["value"]]
    if not concepts:
        raise core.Invalid("repair requires non-age concepts")
    axis = AXES[index % len(AXES)]
    chosen, first_concept = [], rng.choice(concepts)
    for n in range(rng.choice((1, 2, 2, 3))):
        concept = first_concept if index % 2 == 0 else rng.choice(concepts)
        item = intended(concept, rng, axis if n == 0 else rng.choice(AXES[:4]))
        if n == 1 and index % 2 == 0:
            item = {**chosen[0][1], "subject": "mother" if chosen[0][1]["subject"] == "patient" else "patient",
                    "time": "historical" if chosen[0][1]["time"] == "current" else "current"}
        chosen.append((concept, item))
    text, items, layouts = "", [], []
    for concept, item in chosen:
        # Half of seen-layout clauses specifically rehearse the two known hard
        # families. The rest vary punctuation and all six s/t/p field orders.
        family = rng.randrange(2) if not novel and rng.random() < .5 else rng.randrange(len(pool))
        form, expression = pool[family]
        clause = form.format(s=rng.choice(SUBJECTS[item["subject"]]), t=rng.choice(TIMES[item["time"]]),
                             p=phrase(rng.choice(concept["aliases"]), item, rng))
        if recover(clause, expression, catalog, aliases=aliases) != item:
            raise core.Invalid("finished repair text does not independently support its labels")
        separator = rng.choice(("; ", "\n", " | ", "\t")) if text else ""
        start = len((text + separator).encode())
        if start + len(clause.encode()) > 128:
            continue
        text += separator + clause
        items.append({**item, "start": start, "end": len(text.encode())})
        layouts.append(f"{'novel_' + split if novel else 'seen'}_{family}")
    if not items:
        raise core.Invalid("no repair clause fits")
    row = {"id": f"repair-{split}-{seed}-{index}", "text": text, "items": items,
           "split": split, "tier": "assistant_synthetic_unreviewed", "generator": "layout_repair_v2",
           "axis": axis, "layouts": layouts, "novel": novel, "clinical_validation": False}
    checked_record(row)
    return row
