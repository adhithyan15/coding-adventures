"""Source evidence to router labels: absence is negative only when complete.

The application owns segmentation, annotation provenance and model execution.
This module never guesses labels from clinical words or reads a model itself.
"""

from dataclasses import dataclass


@dataclass(frozen=True)
class Window:
    """Half-open original UTF-8 byte interval; blocked context remains visible."""

    start: int
    end: int
    eligible: bool = True


@dataclass(frozen=True)
class Fact:
    """Independent reference evidence, never a router/expert prediction."""

    expert: str
    start: int
    end: int
    quote: str


@dataclass(frozen=True)
class Target:
    """Labels align with the explicit expert registry; None means masked."""

    text: str
    window: Window
    labels: tuple[bool | None, ...]
    facts: tuple[int, ...]
    experts: tuple[str, ...]


def _registry(experts):
    if (type(experts) is not tuple or not 1 <= len(experts) <= 32
            or any(type(e) is not str or not 1 <= len(e) <= 64 for e in experts)
            or len(set(experts)) != len(experts)):
        raise ValueError("invalid closed expert registry")


def _span(source, start, end):
    if (type(start) is not int or type(end) is not int
            or not 0 <= start < end <= len(source)):
        raise ValueError("invalid source byte interval")
    # Decoding both boundaries prevents a span inside a multibyte code point.
    source[:start].decode("utf-8")
    return source[start:end].decode("utf-8")


def project(source, windows, facts, experts, complete):
    """Build masked targets and fail instead of silently dropping gold spans.

    A complete annotation claim permits negatives for that expert. Incomplete
    annotations still permit observed positives, but not fabricated negatives.
    The caller must retain completeness and source provenance in its data pin.
    """
    _registry(experts)
    if type(source) is not bytes or not 1 <= len(source) <= 65536:
        raise ValueError("source must be bounded UTF-8 bytes")
    source.decode("utf-8")
    if (type(windows) is not tuple or len(windows) > 512
            or type(facts) is not tuple or len(facts) > 4096
            or type(complete) is not tuple or len(complete) > len(experts)
            or any(type(e) is not str for e in complete)
            or len(set(complete)) != len(complete)
            or any(e not in experts for e in complete)):
        raise ValueError("invalid annotation populations")
    texts = []
    previous = 0
    for w in windows:
        if type(w) is not Window or type(w.eligible) is not bool:
            raise ValueError("invalid source window")
        text = _span(source, w.start, w.end)
        if w.start < previous or (w.eligible and w.end - w.start > 128):
            raise ValueError("overlapping or oversized eligible window")
        previous = w.end
        texts.append(text)
    counts = [[0] * len(experts) for _ in windows]
    seen = set()
    for fact in facts:
        if type(fact) is not Fact or fact.expert not in experts:
            raise ValueError("invalid reference expert")
        text = _span(source, fact.start, fact.end)
        key = (fact.expert, fact.start, fact.end)
        if type(fact.quote) is not str or text != fact.quote or key in seen:
            raise ValueError("reference quote mismatch or duplicate")
        seen.add(key)
        owners = [i for i, w in enumerate(windows)
                  if w.start <= fact.start and fact.end <= w.end]
        if len(owners) != 1:
            raise ValueError("reference fact lacks a single containing window")
        counts[owners[0]][experts.index(fact.expert)] += 1
    return tuple(Target(texts[i], w, tuple(
        None if not w.eligible else (True if counts[i][j] else
                                    False if e in complete else None)
        for j, e in enumerate(experts)), tuple(counts[i]), experts)
        for i, w in enumerate(windows))


def dispatch_metrics(targets, predictions, experts):
    """Count window labels and source-frame dispatch, not reader correctness.

    Blocked gold remains in the overall denominator. Its separate eligible
    denominator distinguishes segmentation/context limitations from router misses.
    Unknown selected labels are visible but cannot be scored as false positives.
    """
    _registry(experts)
    if (type(targets) is not tuple or type(predictions) is not tuple
            or len(targets) > 512 or len(targets) != len(predictions)):
        raise ValueError("prediction population mismatch")
    result = {e: dict(tp=0, fp=0, fn=0, unknown_selected=0, blocked_selected=0,
                     gold_frames=0, eligible_gold_frames=0, routed_gold_frames=0)
              for e in experts}
    total_facts = 0
    for target, chosen in zip(targets, predictions, strict=True):
        if (type(target) is not Target or type(target.window) is not Window
                or type(target.window.eligible) is not bool
                or type(target.experts) is not tuple or target.experts != experts
                or type(target.labels) is not tuple or type(target.facts) is not tuple
                or len(target.labels) != len(experts) or len(target.facts) != len(experts)
                or any(x is not None and type(x) is not bool for x in target.labels)
                or any(type(n) is not int or not 0 <= n <= 4096 for n in target.facts)
                or type(chosen) is not tuple or len(chosen) > len(experts)
                or any(type(e) is not str for e in chosen)
                or len(set(chosen)) != len(chosen)
                or any(e not in experts for e in chosen)):
            raise ValueError("malformed targets or dispatch")
        total_facts += sum(target.facts)
        if total_facts > 4096:
            raise ValueError("per-note reference fact budget exceeded")
        for e, label, count in zip(experts, target.labels, target.facts, strict=True):
            eligible = target.window.eligible
            if ((not eligible and label is not None)
                    or (eligible and ((count > 0) != (label is True)))):
                raise ValueError("fact count and supervised label disagree")
            m = result[e]
            selected = e in chosen
            m['gold_frames'] += count
            if not eligible:
                m['blocked_selected'] += int(selected)
                continue
            m['eligible_gold_frames'] += count
            m['routed_gold_frames'] += count * selected
            m['tp'] += int(label is True and selected)
            m['fp'] += int(label is False and selected)
            m['fn'] += int(label is True and not selected)
            m['unknown_selected'] += int(label is None and selected)
    return result
