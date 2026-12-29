"""Recover controlled synthetic router gold from finished source, never a model.

The grammar is an explicit authoring contract, not general medical understanding.
All source, catalog and storage authority remain with the caller supplying bytes.
"""

import json
import re
from dataclasses import dataclass
from hashlib import sha256

ATTRIBUTES = ("kind", "predicate", "value", "polarity", "certainty", "subject", "time")
EXPERTS = ("mycin", "medication_allergy")
SEPARATORS = (" ~~ ", " || ", " // ")
PATTERNS = (
    r"(?P<subject>patient|mother|father) (?P<time>now|previously|planned): (?P<body>.+)",
    r"For (?P<subject>patient|mother|father), (?P<time>now|previously|planned): (?P<body>.+)",
    r"(?P<time>now|previously|planned); (?P<subject>patient|mother|father) -> (?P<body>.+)",
)
METADATA = (
    r'Export fields \["([^"]+)" & "([^"]+)"\]; not a patient claim\.',
    r'Index labels: "([^"]+)" / "([^"]+)"; no patient assertion\.',
    r'Quoted schema terms "([^"]+)" \+ "([^"]+)" only; no clinical assertion\.',
)
STATES = (
    ("reports ", "fact", "affirmed", "certain", "."),
    ("denies ", "fact", "denied", "certain", "."),
    ("possibly ", "uncertainty", "affirmed", "possible", "."),
    ("asks about ", "query", "unknown", "unknown", "?"),
)
TIMES = (("now", "current"), ("previously", "historical"), ("planned", "planned"))


@dataclass(frozen=True)
class Concept:
    expert: str
    predicate: str
    value: str
    aliases: tuple[str, ...]


def catalog(entries):
    """Validate an immutable closed lexicon; a missing entry is not a negative."""
    if type(entries) is not tuple or not 1 <= len(entries) <= 128:
        raise ValueError("bounded concept tuple required")
    keys, aliases = set(), {}
    for c in entries:
        if (
            type(c) is not Concept
            or c.expert not in EXPERTS
            or c.predicate
            not in (("mycin_observation",) if c.expert == EXPERTS[0] else ("medication", "allergy"))
            or type(c.value) is not str
            or not 1 <= len(c.value) <= 64
            or type(c.aliases) is not tuple
            or not 1 <= len(c.aliases) <= 32
        ):
            raise ValueError("invalid concept or ontology crosswalk")
        key = (c.predicate, c.value)
        if key in keys:
            raise ValueError("duplicate concept identity")
        keys.add(key)
        for alias in c.aliases:
            if (
                type(alias) is not str
                or not 1 <= len(alias.encode()) <= 64
                or any(x in alias for x in ("\n", "\r", '"', *SEPARATORS))
            ):
                raise ValueError("unsupported alias source syntax")
            old = aliases.get(alias.casefold())
            if old is not None and old != c:
                raise ValueError("ambiguous catalog alias")
            aliases[alias.casefold()] = c
    return aliases


@dataclass(frozen=True)
class Reference:
    expert: str
    predicate: str
    value: str
    kind: str
    polarity: str
    certainty: str
    subject: str
    time: str
    start: int
    end: int
    quote: str


@dataclass(frozen=True)
class Recovered:
    source: bytes
    family: str
    items: tuple[Reference, ...]
    metadata_pair: tuple[tuple[str, str], ...]
    meaning: str
    complete: tuple[str, ...] = EXPERTS


def positive_meaning(items):
    if (
        type(items) is not tuple
        or not 1 <= len(items) <= 2
        or any(
            type(i) is not Reference
            or any(
                type(getattr(i, k)) is not str or not 1 <= len(getattr(i, k)) <= 64
                for k in ATTRIBUTES
            )
            for i in items
        )
    ):
        raise ValueError("bounded positive references required")
    payload = sorted(tuple(getattr(item, k) for k in ATTRIBUTES) for item in items)
    return sha256(
        json.dumps(payload, separators=(",", ":"), ensure_ascii=False).encode()
    ).hexdigest()


def negative_meaning(pair):
    if (
        type(pair) is not tuple
        or len(pair) != 2
        or any(
            type(p) is not tuple
            or len(p) != 2
            or any(type(s) is not str or not 1 <= len(s) <= 64 for s in p)
            for p in pair
        )
        or pair[0] == pair[1]
    ):
        raise ValueError("two distinct quoted concepts required")
    return sha256(
        json.dumps(["metadata", sorted(pair)], separators=(",", ":")).encode()
    ).hexdigest()


def partition(meaning):
    if type(meaning) is not str or re.fullmatch("[0-9a-f]{64}", meaning) is None:
        raise ValueError("canonical meaning digest required")
    value = int(meaning[:8], 16) % 10
    return "dev" if value == 0 else "test" if value == 1 else "train"


def fingerprint(text):
    if type(text) is not str or not 1 <= len(text) <= 65536 or len(text.encode()) > 65536:
        raise ValueError("bounded source text required")
    return sha256(" ".join(text.casefold().split()).encode()).hexdigest()


def recover(source, entries):
    """Parse every clause and derive its expert/attributes and byte evidence.

    Non-ASCII prefix and repeated quotation offsets are computed incrementally;
    source.find(quote) would incorrectly bind repeated clauses to occurrence zero.
    """
    aliases = catalog(entries)
    if type(source) is not bytes or not 1 <= len(source) <= 128:
        raise ValueError("one bounded UTF-8 event required")
    text = source.decode("utf-8")
    body = text.removeprefix("記録 ")
    for index, pattern in enumerate(METADATA):
        found = re.fullmatch(pattern, body)
        if found:
            concepts = [aliases.get(s.casefold()) for s in found.groups()]
            if any(c is None for c in concepts):
                raise ValueError("unknown quoted metadata concept")
            pair = tuple(sorted((c.predicate, c.value) for c in concepts))
            return Recovered(
                source, ("train", "dev", "test")[index], (), pair, negative_meaning(pair)
            )
    for index, (separator, pattern) in enumerate(zip(SEPARATORS, PATTERNS, strict=True)):
        parts = text.split(separator)
        if not 1 <= len(parts) <= 2:
            continue
        records, offset = [], 0
        for number, part in enumerate(parts):
            parsed = part.removeprefix("記録 ") if number == 0 else part
            match = re.fullmatch(pattern, parsed)
            if match is None:
                break
            fields = match.groupdict()
            state = next(
                (
                    s
                    for s in STATES
                    if fields["body"].startswith(s[0]) and fields["body"].endswith(s[4])
                ),
                None,
            )
            if state is None:
                break
            alias = fields["body"][len(state[0]) : -1]
            concept = aliases.get(alias.casefold())
            if concept is None:
                break
            end = offset + len(part.encode())
            records.append(
                Reference(
                    concept.expert,
                    concept.predicate,
                    concept.value,
                    *state[1:4],
                    fields["subject"],
                    dict(TIMES)[fields["time"]],
                    offset,
                    end,
                    part,
                )
            )
            offset = end + len(separator.encode())
        else:
            return Recovered(
                source,
                ("train", "dev", "test")[index],
                tuple(records),
                (),
                positive_meaning(tuple(records)),
            )
    raise ValueError("unparsed or unknown source; no incomplete gold emitted")
