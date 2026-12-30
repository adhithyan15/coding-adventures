"""Scope and UTF-8 evidence helpers for an optional enclosed-span reader."""

import re
from itertools import pairwise
from math import exp
from zlib import crc32

from . import prose
from .schema import EXPERT

ENCLOSED = re.compile(
    rb"\(([^()]+)\)|\xe2\x80\x9c([^\r\n]+?)\xe2\x80\x9d|\"([^\"\r\n]+)\""
)
DIM = 1024
ENDS = re.compile(rb"[.;!?](?=\s|$)|\n")
CUE = tuple(
    re.compile(r"\b(?:" + x + r")\b", re.I)
    for x in (
        "history|historical|old|previous|prior|remote|last year|past|resolved|previous admission",
        "relative|family|caregiver|daughter|son|husband|wife|father|mother|brother|sister|visitor|bystander|companion|spouse",
        "training|template|sample|example|exercise|instruction|questionnaire|checklist|protocol|checkbox|illustration|help text|paperwork|educational|printed|policy|mock|practice",
        "if|would|could|possible future|hypothetical|watch for|return for|warning|conditional|when to|should develop",
        r"correction|corrected|retract\w*|erroneous|wrong chart|wrong person|misentered|supersed\w*|entered in error|clarified|disavow\w*|scratch that|withdraws",
        "current|today|now|this visit|patient|pt|here|this encounter|at present|at arrival|at triage|this episode|just now",
        r"observ\w*|report\w*|document\w*|confirm\w*|describ\w*|note\w*|record\w*|den\w*|stat\w*|endors\w*|witness\w*",
        "own|belongs to|other person|not the patient|unrelated|different person|rather than|not a finding|not assigned|wrong encounter",
        "intake|triage|assessment|arrival|bedside|chief complaint|current concern|new finding|reason for visit|repeat reading",
        r"copied|quoted|excerpt\w*|placeholder|script|printout|stock|draft|form|clerk",
    )
)


def quote_windows(raw):
    for m in ENCLOSED.finditer(raw):
        first = next(i for i in (1, 2, 3) if m[i] is not None)
        begin, end = m.span(first)
        text = raw[begin:end]
        clean = text.strip()
        if not clean:
            continue
        a = begin + len(text) - len(text.lstrip())
        b = a + len(clean)
        segment = raw.rfind(b";", 0, m.start()) + 1
        prior = raw[segment : m.start()].decode().strip().casefold()
        # The exact mention stays byte-identical. The context feature can
        # see the adjoining source clause without incorporating its bytes.
        ctx = (
            bool(prior),
            bool(prose.INTRO.search(prior)),
            bool(prose.HISTORY.search(prior)),
        )
        yield a, b, raw[a:b], ctx


def contexts(raw):
    out = {}
    for m in ENCLOSED.finditer(raw):
        ix = next(i for i in (1, 2, 3) if m[i] is not None)
        x, y = m.span(ix)
        text = raw[x:y]
        clean = text.strip()
        if not clean:
            continue
        a = x + len(text) - len(text.lstrip())
        b = a + len(clean)
        left = 0
        for bound in ENDS.finditer(raw, 0, m.start()):
            left = bound.end()
        bound = ENDS.search(raw, m.end())
        right = bound.start() if bound else len(raw)
        out[a, b] = (
            raw[left : m.start()].decode().strip().casefold(),
            raw[m.end() : right].decode().strip().casefold(),
        )
    return out


def features(left, right):
    vals = {}
    for side, context in enumerate((left, right)):
        words = re.findall(r"[\w']+", context)
        for word in words:
            vals[crc32(f"{side}:{word}".encode()) % DIM] = 1.0
        for a, b in pairwise(words):
            vals[crc32(f"{side}:{a} {b}".encode()) % DIM] = 1.0
        for i, regex in enumerate(CUE):
            if regex.search(context):
                vals[DIM + side * len(CUE) + i] = 2.25
    return vals


def sigmoid(model, vec):
    z = model["bias"] + sum(model["weight"][i] * x for i, x in vec.items())
    return 1 / (1 + exp(-max(-50, min(50, z))))


class EnclosureRequest:
    """A request retains features and candidate scores, never expert weights."""

    def __init__(self, raw, config):
        self.config = config
        self.options = []
        self.votes = {}
        model = config["scope"]
        surroundings = contexts(raw)
        for begin, end, buf, context in quote_windows(raw):
            if context[-1]:
                continue
            left, right = surroundings[begin, end]
            if sigmoid(model, features(left, right)) < model["threshold"]:
                continue
            vec = prose.vector(buf, context)
            cues = {
                prose.FIELD_NAMES[index - prose.HASH]
                for index, _ in vec
                if prose.HASH <= index < prose.HASH + len(prose.FIELD_NAMES)
            }
            if cues:
                self.options.append((begin, end, vec, cues))

    def score_page(self, group, payload):
        if not self.options:
            return
        reader = payload["_enclosed_reader"]
        for begin, end, vec, cues in self.options:
            if not any(EXPERT[field] == group for field in cues):
                continue
            score, label = prose.infer(reader, vec)
            if label is not None and score >= self.config["confidence"]:
                field, value = label.split(":", 1)
                if field in cues:
                    vote = (score, field, value, len(cues))
                    previous = self.votes.get((begin, end))
                    if previous is None or vote > previous:
                        self.votes[begin, end] = vote

    def combine(self, prior):
        selected = list(prior)
        for (begin, end), (_, field, value, cue_count) in sorted(
            self.votes.items(), key=lambda entry: entry[1][0], reverse=True
        ):
            fact = {"field": field, "value": value, "span": [begin, end]}
            overlaps = [
                index
                for index, old in enumerate(selected)
                if old["span"][0] < end and begin < old["span"][1]
            ]
            if not overlaps:
                if cue_count == 1:
                    selected.append(fact)
            elif len(overlaps) == 1:
                index = overlaps[0]
                old = selected[index]
                if (field, value) == (old["field"], old["value"]) and old["span"][
                    0
                ] <= begin < end <= old["span"][1]:
                    selected[index] = fact
        return selected
