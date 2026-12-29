"""Pure structured-state-first authoring with explicit realization ancestry.

The catalog and grammar are assistant-authored supervision. A matching quote is
an engineering invariant, not independent evidence that our label is medically
correct. Templates are assigned to splits before any composition takes place.
"""
from __future__ import annotations

import random
import string

import core
from pointer.contract import ATTRIBUTES, checked_record

TIER = "assistant_synthetic_unreviewed"
STATES = (("fact", "affirmed", "certain"), ("fact", "denied", "certain"),
          ("uncertainty", "affirmed", "possible"), ("query", "unknown", "unknown"))


def validate_catalog(catalog: dict) -> None:
    if (not isinstance(catalog, dict) or catalog.get("version") != 1
            or catalog.get("tier") != TIER or catalog.get("default_subject") != "patient"):
        raise core.Invalid("unsupported synthetic catalog/provenance")
    concepts = catalog.get("concepts")
    families = catalog.get("families")
    if not isinstance(concepts, list) or not 1 <= len(concepts) <= 128:
        raise core.Invalid("invalid concept catalog size")
    if not isinstance(families, list) or not 3 <= len(families) <= 128:
        raise core.Invalid("invalid realization catalog size")
    seen = set()
    for concept in concepts:
        if set(concept) != {"predicate", "value", "aliases"}:
            raise core.Invalid("invalid concept fields")
        for name in ("predicate", "value"):
            if not isinstance(concept[name], str) or not core.ATOM.fullmatch(concept[name]):
                raise core.Invalid("invalid concept atom")
        key = (concept["predicate"], concept["value"])
        if key in seen:
            raise core.Invalid("duplicate concept")
        seen.add(key)
        if not isinstance(concept["aliases"], list) or not 1 <= len(concept["aliases"]) <= 16:
            raise core.Invalid("invalid concept aliases")
        for alias in concept["aliases"]:
            core.text(alias, "alias", 100)
    if set(catalog.get("subjects", {})) != {"patient", "mother", "father"}:
        raise core.Invalid("invalid subject inventory")
    if set(catalog.get("times", {})) != set(core.TIMES):
        raise core.Invalid("invalid time inventory")
    for choices in [*catalog["subjects"].values(), *catalog["times"].values()]:
        if (not isinstance(choices, list) or not 1 <= len(choices) <= 16
                or any(not isinstance(x, str) or len(x.encode()) > 100 for x in choices)):
            raise core.Invalid("invalid qualifier aliases")
    seen = set()
    splits = set()
    for family in families:
        if (set(family) != {"id", "split", "template"}
                or not isinstance(family["id"], str) or not core.ATOM.fullmatch(family["id"])
                or family["id"] in seen or family["split"] not in {"train", "dev", "test"}):
            raise core.Invalid("invalid realization family")
        seen.add(family["id"])
        splits.add(family["split"])
        core.text(family["template"], "template", 256)
        fields = []
        for _, name, spec, conversion in string.Formatter().parse(family["template"]):
            if name is not None:
                if name not in {"subject", "time", "phrase"} or spec or conversion:
                    raise core.Invalid("template contains unsupported substitution")
                fields.append(name)
        if sorted(fields) != ["phrase", "subject", "time"]:
            raise core.Invalid("template must name each field exactly once")
    if splits != {"train", "dev", "test"}:
        raise core.Invalid("catalog needs all three splits")


def clause(catalog: dict, split: str, rng: random.Random) -> tuple[str, dict, dict]:
    """Choose meaning first. Only then select lexical realization and layout."""
    concept = rng.choice(catalog["concepts"])
    kind, polarity, certainty = rng.choice(STATES)
    subject = rng.choices(("patient", "mother", "father"), (7, 2, 1))[0]
    times = ["current", "historical"]
    if concept["predicate"] == "medication":
        times.append("planned")
    if kind == "query":
        times.append("unspecified")
    time = rng.choice(times)
    item = dict(kind=kind, subject=subject, predicate=concept["predicate"], value=concept["value"],
                polarity=polarity, certainty=certainty, time=time)
    alias = rng.choice(concept["aliases"])
    medication = concept["predicate"] == "medication"
    if kind == "query":
        # A bare medication question is a topic, not established medication use
        # or an inferred request to prescribe/check interactions.
        phrase = alias + "?"
    elif kind == "uncertainty":
        phrase = rng.choice(("possible ", "maybe ", "poss ", "uncertain ")) + ("on " if medication else "") + alias
    elif polarity == "denied":
        phrase = (rng.choice(("not on ", "denies taking ", "no current use of ")) + alias if medication
                  else rng.choice(("no ", "denies ", "negative for ")) + alias)
    else:
        phrase = (rng.choice(("on ", "taking ", "uses ")) if medication else "") + alias
    # "Current use" would contradict historical/planned qualifiers. Keep the
    # denial independent of time; its enclosing qualifier supplies the scope.
    phrase = phrase.replace("no current use of ", "no use of ")
    subject_word = rng.choice(catalog["subjects"][subject])
    time_word = rng.choice(catalog["times"][time])
    if time == "current" and kind != "query" and rng.randrange(4) == 0:
        time_word = ""  # Declared shorthand convention: unmarked assertion is current.
    family = rng.choice([f for f in catalog["families"] if f["split"] == split])
    # Train-only refinement after the recorded plain-note development failures.
    # Retain the original RNG path for dev/test so their frozen bytes do not
    # change. These are declared subject/time defaults, not clinical deductions.
    if split == "train" and rng.randrange(5) < 3:
        family = next(f for f in catalog["families"] if f["id"] == "subject_time")
        if subject == "patient":
            subject_word = ""
        if time == "current" and kind != "query":
            time_word = ""
        if (concept["value"] == "methotrexate" and kind == "fact" and polarity == "affirmed"
                and time == "current" and rng.randrange(2) == 0):
            phrase += rng.choice((" qwk", " weekly", " once weekly"))
    text = " ".join(family["template"].format(subject=subject_word, time=time_word, phrase=phrase).split())
    origin = {"id": core.digest(core.canonical({"family": family["id"], "text": text, "meaning": item})),
              "family": family["id"], "text": text, "meaning": item}
    return text, item, origin


def record(catalog: dict, split: str, index: int, seed: int, context: int = 128) -> dict:
    if split not in {"train", "dev", "test"} or type(index) is not int or index < 0:
        raise core.Invalid("invalid synthetic record selection")
    if type(context) is not int or not 96 <= context <= 512:
        raise core.Invalid("synthetic context must be 96..512 bytes")
    rng = random.Random(f"assistant-synthetic-v1:{seed}:{split}:{index}")
    text, items, origins = "", [], []
    for _ in range(rng.randint(1, 4)):
        rendered, item, origin = clause(catalog, split, rng)
        separator = rng.choice(("; ", "\n", "\t", ";")) if text else ""
        start = len((text + separator).encode())
        if start + len(rendered.encode()) > context:
            continue
        text += separator + rendered
        items.append({**item, "start": start, "end": len(text.encode())})
        origins.append(origin)
    if not items:
        raise core.Invalid("no authored clause fits context")
    row = {"id": f"{split}-{seed}-{index}", "text": text, "items": items, "split": split,
           "tier": TIER, "origins": origins}
    checked_record(row)
    return row


def normalized(text: str) -> str:
    return " ".join(text.casefold().split())


def audit(records: list[dict], catalog: dict) -> dict:
    """Check stored ancestry, meaning and byte provenance, not just file hashes."""
    validate_catalog(catalog)
    families = {f["id"]: f["split"] for f in catalog["families"]}
    seen_rows, seen_clauses, ids = {}, {}, set()
    counts = {s: 0 for s in ("train", "dev", "test")}
    states = {}
    concepts = {(c["predicate"], c["value"]) for c in catalog["concepts"]}
    for row in records:
        checked_record(row)
        split = row.get("split")
        if row.get("tier") != TIER or split not in counts or row.get("id") in ids:
            raise core.Invalid("invalid tier/split/duplicate record identity")
        ids.add(row["id"])
        counts[split] += 1
        key = normalized(row["text"])
        if key in seen_rows:
            raise core.Invalid("duplicate normalized composition")
        seen_rows[key] = split
        if len(row.get("origins", [])) != len(row["items"]):
            raise core.Invalid("one origin required per clause")
        for origin, item in zip(row["origins"], row["items"], strict=True):
            meaning = {name: item[name] for name in ATTRIBUTES}
            expected_origin = core.digest(core.canonical({"family": origin["family"], "text": origin["text"], "meaning": meaning}))
            if (families.get(origin["family"]) != split or origin["meaning"] != meaning
                    or origin["id"] != expected_origin or (item["predicate"], item["value"]) not in concepts
                    or row["text"].encode()[item["start"]:item["end"]].decode() != origin["text"]):
                raise core.Invalid("clause ancestry/meaning/pointer differs")
            key = normalized(origin["text"])
            previous = seen_clauses.get(key)
            signature = (split, core.digest(core.canonical(meaning)))
            if previous is not None and previous != signature:
                raise core.Invalid("cross-split or conflicting clause text")
            seen_clauses[key] = signature
            state = item["kind"] + ":" + item["polarity"]
            states[state] = states.get(state, 0) + 1
    return {"records": counts, "distinct_compositions": len(seen_rows), "distinct_clauses": len(seen_clauses),
            "states": states, "families": {s: sorted(k for k, v in families.items() if v == s) for s in counts},
            "evaluation_scope": "synthetic realization-family holdout; shared slot vocabulary and phrase components"}
