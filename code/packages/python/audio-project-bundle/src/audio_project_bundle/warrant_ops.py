"""Exact-domain integer validation operations matching
``code/specs/audio-project-bundle.warrant`` (``AUD10`` / ``VER04h`` / ``VER15``).

All 8 functions operate purely in checked ``U64`` arithmetic with zero heap
allocation of unbounded buffers, zero floating-point math, and strict
``__post_init__`` invariant checks on every result dataclass.
"""

from __future__ import annotations

from dataclasses import dataclass

from audio_project_bundle.error import (
    MAX_ALLOC_BYTES,
    MAX_ASSETS,
    MAX_EDL_EVENTS,
    MAX_JOURNAL_ENTRIES,
    MAX_LABELS,
    MAX_MANIFEST_BYTES,
    MAX_PATH_BYTES,
    MAX_PATH_SEGMENTS,
    MAX_SEGMENT_BYTES,
    MAX_WORK_BUDGET,
    U64_MAX,
    BundleError,
    validate_u64,
)


@dataclass(frozen=True, slots=True)
class ManifestByteCount:
    """Validated manifest byte length in ``[1, MAX_MANIFEST_BYTES]``."""

    bytes: int

    def __post_init__(self) -> None:
        b = validate_u64("bytes", self.bytes)
        if b == 0:
            raise BundleError.invalid_input(
                "bytes", "manifest byte length must be >= 1"
            )
        if b > MAX_MANIFEST_BYTES:
            raise BundleError.limit_exceeded(
                "MAX_MANIFEST_BYTES", b, MAX_MANIFEST_BYTES
            )


@dataclass(frozen=True, slots=True)
class AssetCount:
    """Validated asset count in ``[0, MAX_ASSETS]``."""

    assets: int

    def __post_init__(self) -> None:
        a = validate_u64("assets", self.assets)
        if a > MAX_ASSETS:
            raise BundleError.limit_exceeded("MAX_ASSETS", a, MAX_ASSETS)


@dataclass(frozen=True, slots=True)
class JournalStep:
    """Validated journal append step."""

    count_after: int
    next_seq: int

    def __post_init__(self) -> None:
        c = validate_u64("count_after", self.count_after)
        n = validate_u64("next_seq", self.next_seq)
        if c == 0 or c > MAX_JOURNAL_ENTRIES:
            raise BundleError.limit_exceeded(
                "MAX_JOURNAL_ENTRIES", c, MAX_JOURNAL_ENTRIES
            )
        if n == 0:
            raise BundleError.invalid_input("next_seq", "must be >= 1")


@dataclass(frozen=True, slots=True)
class ChainStep:
    """Validated journal chain verification step."""

    next_seq: int

    def __post_init__(self) -> None:
        n = validate_u64("next_seq", self.next_seq)
        if n == 0 or n > MAX_JOURNAL_ENTRIES:
            raise BundleError.limit_exceeded(
                "MAX_JOURNAL_ENTRIES", n, MAX_JOURNAL_ENTRIES
            )


@dataclass(frozen=True, slots=True)
class PathBounds:
    """Validated canonical relative path shape bounds."""

    path_bytes: int
    segments: int

    def __post_init__(self) -> None:
        pb = validate_u64("path_bytes", self.path_bytes)
        segs = validate_u64("segments", self.segments)
        if pb == 0 or segs == 0:
            raise BundleError.invalid_input(
                "path_bounds", "path_bytes and segments must be >= 1"
            )
        if pb > MAX_PATH_BYTES:
            raise BundleError.limit_exceeded(
                "MAX_PATH_BYTES", pb, MAX_PATH_BYTES
            )
        if segs > MAX_PATH_SEGMENTS:
            raise BundleError.limit_exceeded(
                "MAX_PATH_SEGMENTS", segs, MAX_PATH_SEGMENTS
            )
        if pb < 2 * segs - 1:
            raise BundleError.invalid_input(
                "path_bounds", "inconsistent path byte length and segment count"
            )


@dataclass(frozen=True, slots=True)
class BudgetStep:
    """Validated resource budget step."""

    used_after: int
    remaining: int

    def __post_init__(self) -> None:
        u = validate_u64("used_after", self.used_after)
        r = validate_u64("remaining", self.remaining)
        if u + r > MAX_WORK_BUDGET:
            raise BundleError.limit_exceeded(
                "MAX_WORK_BUDGET", u + r, MAX_WORK_BUDGET
            )


def validate_manifest_bytes_u64(len_bytes: int) -> ManifestByteCount:
    """Validate serialized manifest byte length in ``1..=MAX_MANIFEST_BYTES``."""
    n = validate_u64("len_bytes", len_bytes)
    if n == 0:
        raise BundleError.invalid_input(
            "len_bytes", "manifest byte length must be >= 1"
        )
    if n > MAX_MANIFEST_BYTES:
        raise BundleError.limit_exceeded(
            "MAX_MANIFEST_BYTES", n, MAX_MANIFEST_BYTES
        )
    return ManifestByteCount(bytes=n)


def validate_asset_budget_u64(
    current_assets: int, delta_assets: int
) -> AssetCount:
    """Validate adding ``delta_assets`` to ``current_assets`` without overflow."""
    cur = validate_u64("current_assets", current_assets)
    delta = validate_u64("delta_assets", delta_assets)
    total = cur + delta
    if total > U64_MAX:
        raise BundleError.arithmetic_overflow("asset budget")
    if total > MAX_ASSETS:
        raise BundleError.limit_exceeded("MAX_ASSETS", total, MAX_ASSETS)
    return AssetCount(assets=total)


def validate_journal_step_u64(
    current_count: int, expected_seq: int, entry_seq: int
) -> JournalStep:
    """Validate appending one journal entry at ``entry_seq``."""
    cur = validate_u64("current_count", current_count)
    exp = validate_u64("expected_seq", expected_seq)
    ent = validate_u64("entry_seq", entry_seq)
    if cur >= MAX_JOURNAL_ENTRIES:
        raise BundleError.limit_exceeded(
            "MAX_JOURNAL_ENTRIES", cur, MAX_JOURNAL_ENTRIES
        )
    if ent != exp:
        raise BundleError.sequence_error(exp, ent)
    next_seq = exp + 1
    if next_seq > U64_MAX:
        raise BundleError.arithmetic_overflow("journal sequence")
    return JournalStep(count_after=cur + 1, next_seq=next_seq)


def verify_chain_step_u64(
    prev_tag: int, expected_tag: int, seq: int, expected_seq: int
) -> ChainStep:
    """Verify one chained journal step's sequence number and checksum tag parity."""
    ptag = validate_u64("prev_tag", prev_tag)
    etag = validate_u64("expected_tag", expected_tag)
    s = validate_u64("seq", seq)
    es = validate_u64("expected_seq", expected_seq)
    if s != es:
        raise BundleError.sequence_error(es, s)
    if ptag != etag:
        raise BundleError.checksum_mismatch(s)
    if s >= MAX_JOURNAL_ENTRIES:
        raise BundleError.limit_exceeded(
            "MAX_JOURNAL_ENTRIES", s, MAX_JOURNAL_ENTRIES
        )
    return ChainStep(next_seq=s + 1)


def validate_path_bounds_u64(
    path_bytes: int, segments: int, max_seg_bytes: int
) -> PathBounds:
    """Validate relative path size and segment bounds (**CWE-22 / CWE-400**)."""
    pb = validate_u64("path_bytes", path_bytes)
    segs = validate_u64("segments", segments)
    msb = validate_u64("max_seg_bytes", max_seg_bytes)
    if pb == 0 or segs == 0 or msb == 0:
        raise BundleError.invalid_input(
            "path_bounds",
            "path_bytes, segments, and max_seg_bytes must be >= 1",
        )
    if pb > MAX_PATH_BYTES:
        raise BundleError.limit_exceeded("MAX_PATH_BYTES", pb, MAX_PATH_BYTES)
    if segs > MAX_PATH_SEGMENTS:
        raise BundleError.limit_exceeded(
            "MAX_PATH_SEGMENTS", segs, MAX_PATH_SEGMENTS
        )
    if msb > MAX_SEGMENT_BYTES:
        raise BundleError.limit_exceeded(
            "MAX_SEGMENT_BYTES", msb, MAX_SEGMENT_BYTES
        )
    min_bytes = 2 * segs - 1
    if pb < min_bytes or msb > pb:
        raise BundleError.invalid_input(
            "path_bounds", "inconsistent path byte length and segment count"
        )
    return PathBounds(path_bytes=pb, segments=segs)


def validate_work_budget_u64(
    spent_work: int, charge_work: int, max_work: int
) -> BudgetStep:
    """Validate charging ``charge_work`` onto ``spent_work`` against ``max_work``."""
    spent = validate_u64("spent_work", spent_work)
    charge = validate_u64("charge_work", charge_work)
    cap = validate_u64("max_work", max_work)
    if cap > MAX_WORK_BUDGET:
        raise BundleError.limit_exceeded(
            "MAX_WORK_BUDGET", cap, MAX_WORK_BUDGET
        )
    if spent > cap:
        raise BundleError.work_budget_exhausted(charge, 0)
    nxt = spent + charge
    if nxt > U64_MAX:
        raise BundleError.arithmetic_overflow("work budget")
    if nxt > cap:
        raise BundleError.work_budget_exhausted(charge, cap - spent)
    return BudgetStep(used_after=nxt, remaining=cap - nxt)


def validate_alloc_budget_u64(
    used_bytes: int, charge_bytes: int, max_alloc_bytes: int
) -> BudgetStep:
    """Validate charging ``charge_bytes`` onto ``used_bytes`` against cap."""
    used = validate_u64("used_bytes", used_bytes)
    charge = validate_u64("charge_bytes", charge_bytes)
    cap = validate_u64("max_alloc_bytes", max_alloc_bytes)
    if cap > MAX_ALLOC_BYTES:
        raise BundleError.limit_exceeded("MAX_ALLOC_BYTES", cap, MAX_ALLOC_BYTES)
    if used > cap:
        raise BundleError.limit_exceeded("MAX_ALLOC_BYTES", used, cap)
    nxt = used + charge
    if nxt > U64_MAX:
        raise BundleError.arithmetic_overflow("allocation budget")
    if nxt > cap:
        raise BundleError.limit_exceeded("MAX_ALLOC_BYTES", nxt, cap)
    return BudgetStep(used_after=nxt, remaining=cap - nxt)


def validate_edl_label_bounds_u64(
    edl_events: int, label_count: int
) -> tuple[int, int]:
    """Validate CMX 3600 EDL event count and Audacity label count against caps."""
    edl = validate_u64("edl_events", edl_events)
    lbl = validate_u64("label_count", label_count)
    if edl > MAX_EDL_EVENTS:
        raise BundleError.limit_exceeded(
            "MAX_EDL_EVENTS", edl, MAX_EDL_EVENTS
        )
    if lbl > MAX_LABELS:
        raise BundleError.limit_exceeded("MAX_LABELS", lbl, MAX_LABELS)
    return (edl, lbl)
