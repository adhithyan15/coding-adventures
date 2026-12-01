"""Exact integer tempo-map and tick <-> microsecond / sample conversion (DAW03)."""

from __future__ import annotations

import math
from collections.abc import Sequence
from dataclasses import dataclass

from midi_core.error import (
    DEFAULT_TEMPO_US_PER_QUARTER,
    MAX_PPQN,
    MAX_SAMPLE_RATE_HZ,
    MAX_TEMPO_CHANGES,
    MAX_TEMPO_US_PER_QUARTER,
    MIN_PPQN,
    MIN_SAMPLE_RATE_HZ,
    MIN_TEMPO_US_PER_QUARTER,
    MidiError,
    checked_u64,
    checked_u128_add,
    checked_u128_mul,
    flush_denormal,
    require_finite_float,
    require_u16,
    require_u32,
    require_u64,
    round_half_away,
)
from midi_core.midi import MetaEvent
from midi_core.smf import MidiFile, TicksPerQuarter

_MICROS_PER_SECOND: int = 1_000_000


def validate_ppqn(ppqn: int) -> int:
    """Validate PPQN (``1..=32_767``, rejecting zero against CWE-369)."""
    p = require_u16("ppqn", ppqn)
    if p < MIN_PPQN or p > MAX_PPQN:
        raise MidiError.invalid_parameter(
            "ppqn", f"PPQN {p} out of range {MIN_PPQN}..={MAX_PPQN}"
        )
    return p


def validate_tempo_us(us_per_quarter: int) -> int:
    """Validate ``SetTempo`` in microseconds per quarter note."""
    us = require_u32("us_per_quarter", us_per_quarter)
    if us < MIN_TEMPO_US_PER_QUARTER or us > MAX_TEMPO_US_PER_QUARTER:
        raise MidiError.invalid_parameter(
            "us_per_quarter",
            f"tempo {us} us/quarter out of range "
            f"{MIN_TEMPO_US_PER_QUARTER}..={MAX_TEMPO_US_PER_QUARTER}",
        )
    return us


def validate_sample_rate(sample_rate_hz: int) -> int:
    """Validate audio sample rate in Hertz (``1..=384_000``)."""
    sr = require_u32("sample_rate_hz", sample_rate_hz)
    if sr < MIN_SAMPLE_RATE_HZ or sr > MAX_SAMPLE_RATE_HZ:
        raise MidiError.invalid_parameter(
            "sample_rate_hz",
            f"sample rate {sr} Hz out of range "
            f"{MIN_SAMPLE_RATE_HZ}..={MAX_SAMPLE_RATE_HZ}",
        )
    return sr


def bpm_to_us_per_quarter(bpm: float) -> int:
    """Convert a finite BPM to microseconds per quarter note (``1..=16_777_215``)."""
    val = flush_denormal(require_finite_float("bpm", bpm))
    if val <= 0.0:
        raise MidiError.invalid_parameter(
            "bpm", f"BPM must be finite and positive, got {bpm}"
        )
    us_f64 = round_half_away(60_000_000.0 / val)
    if (
        not math.isfinite(us_f64)
        or us_f64 < float(MIN_TEMPO_US_PER_QUARTER)
        or us_f64 > float(MAX_TEMPO_US_PER_QUARTER)
    ):
        raise MidiError.invalid_parameter(
            "bpm",
            f"BPM {val} yields out-of-range MIDI tempo {us_f64} us/quarter",
        )
    return int(us_f64)


@dataclass(frozen=True, slots=True)
class MicrosCount:
    """Validated elapsed microseconds returned by ``ticks_to_micros_count``."""

    micros: int


@dataclass(frozen=True, slots=True)
class SampleCount:
    """Validated discrete sample frame count returned by ``ticks_to_sample_count``."""

    samples: int


def ticks_to_micros_checked(
    delta_ticks: int, ppqn: int, us_per_quarter: int
) -> int:
    """Exact integer conversion of ``delta_ticks`` to microseconds at constant tempo."""
    ticks = require_u64("delta_ticks", delta_ticks)
    p = validate_ppqn(ppqn)
    us = validate_tempo_us(us_per_quarter)
    num = checked_u128_mul(ticks, us, "ticks_to_micros numerator")
    micros = num // p
    return checked_u64(micros, "ticks_to_micros result")


def ticks_to_micros_count(
    delta_ticks: int, ppqn: int, us_per_quarter: int
) -> MicrosCount:
    """Checked wrapper returning ``MicrosCount`` for Warrant composite binding."""
    return MicrosCount(
        micros=ticks_to_micros_checked(delta_ticks, ppqn, us_per_quarter)
    )


def ticks_to_samples_checked(
    delta_ticks: int,
    ppqn: int,
    us_per_quarter: int,
    sample_rate_hz: int,
) -> int:
    """Exact integer conversion of ``delta_ticks`` to discrete audio sample frames."""
    ticks = require_u64("delta_ticks", delta_ticks)
    p = validate_ppqn(ppqn)
    us = validate_tempo_us(us_per_quarter)
    sr = validate_sample_rate(sample_rate_hz)
    num = checked_u128_mul(ticks, us, "ticks_to_samples numerator")
    num = checked_u128_mul(num, sr, "ticks_to_samples numerator")
    den = p * _MICROS_PER_SECOND
    samples = num // den
    return checked_u64(samples, "ticks_to_samples result")


def ticks_to_sample_count(
    delta_ticks: int,
    ppqn: int,
    us_per_quarter: int,
    sample_rate_hz: int,
) -> SampleCount:
    """Checked wrapper returning ``SampleCount`` for Warrant composite binding."""
    return SampleCount(
        samples=ticks_to_samples_checked(
            delta_ticks, ppqn, us_per_quarter, sample_rate_hz
        )
    )


def micros_to_ticks_checked(
    micros: int, ppqn: int, us_per_quarter: int
) -> int:
    """Exact integer conversion of ``micros`` to MIDI ticks at constant tempo."""
    m = require_u64("micros", micros)
    p = validate_ppqn(ppqn)
    us = validate_tempo_us(us_per_quarter)
    num = checked_u128_mul(m, p, "micros_to_ticks numerator")
    ticks = num // us
    return checked_u64(ticks, "micros_to_ticks result")


def samples_to_ticks_checked(
    samples: int,
    ppqn: int,
    us_per_quarter: int,
    sample_rate_hz: int,
) -> int:
    """Exact integer conversion of discrete audio ``samples`` to MIDI ticks."""
    s = require_u64("samples", samples)
    p = validate_ppqn(ppqn)
    us = validate_tempo_us(us_per_quarter)
    sr = validate_sample_rate(sample_rate_hz)
    num = checked_u128_mul(s, p, "samples_to_ticks numerator")
    num = checked_u128_mul(num, _MICROS_PER_SECOND, "samples_to_ticks numerator")
    den = us * sr
    ticks = num // den
    return checked_u64(ticks, "samples_to_ticks result")


@dataclass(frozen=True, slots=True)
class TempoChange:
    """A single ``SetTempo`` breakpoint at an absolute MIDI tick position."""

    tick: int
    microseconds_per_quarter: int


class TempoMap:
    """Piecewise-constant SMF tempo map with exact rational conversions."""

    __slots__ = ("_ticks_per_quarter", "_changes")

    def __init__(
        self, ticks_per_quarter: int, changes: Sequence[TempoChange]
    ) -> None:
        ppqn = validate_ppqn(ticks_per_quarter)
        if not isinstance(changes, Sequence) or isinstance(
            changes, str | bytes | bytearray
        ):
            raise MidiError.invalid_parameter(
                "tempo_changes", "changes must be a sequence of TempoChange"
            )
        if len(changes) > MAX_TEMPO_CHANGES:
            raise MidiError.limit_exceeded(
                "MAX_TEMPO_CHANGES", len(changes), MAX_TEMPO_CHANGES
            )
        normalized: list[TempoChange] = []
        for entry in changes:
            if not isinstance(entry, TempoChange):
                raise MidiError.invalid_parameter(
                    "tempo_changes", "entries must be TempoChange instances"
                )
            tick = require_u64("tick", entry.tick)
            us = validate_tempo_us(entry.microseconds_per_quarter)
            if normalized:
                last = normalized[-1]
                if tick < last.tick:
                    raise MidiError.invalid_parameter(
                        "tempo_changes",
                        f"tempo map ticks must be non-decreasing: {tick} < {last.tick}",
                    )
                if tick == last.tick:
                    normalized[-1] = TempoChange(tick=tick, microseconds_per_quarter=us)
                    continue
            elif tick > 0:
                normalized.append(
                    TempoChange(
                        tick=0, microseconds_per_quarter=DEFAULT_TEMPO_US_PER_QUARTER
                    )
                )
            normalized.append(TempoChange(tick=tick, microseconds_per_quarter=us))

        if not normalized:
            normalized.append(
                TempoChange(
                    tick=0, microseconds_per_quarter=DEFAULT_TEMPO_US_PER_QUARTER
                )
            )
        if len(normalized) > MAX_TEMPO_CHANGES:
            raise MidiError.limit_exceeded(
                "MAX_TEMPO_CHANGES", len(normalized), MAX_TEMPO_CHANGES
            )
        self._ticks_per_quarter: int = ppqn
        self._changes: list[TempoChange] = normalized

    @classmethod
    def new(
        cls, ticks_per_quarter: int, changes: Sequence[TempoChange]
    ) -> TempoMap:
        """Construct a validated ``TempoMap``."""
        return cls(ticks_per_quarter, changes)

    @classmethod
    def from_midi_file(cls, file: MidiFile) -> TempoMap:
        """Extract a ``TempoMap`` from ``SetTempo`` (``FF 51 03``) Meta events."""
        if not isinstance(file, MidiFile):
            raise MidiError.invalid_parameter(
                "file", "TempoMap.from_midi_file requires a MidiFile"
            )
        file.validate()
        if not isinstance(file.division, TicksPerQuarter):
            raise MidiError.invalid_parameter(
                "division",
                "TempoMap requires TicksPerQuarter (PPQN) time division",
            )
        ppqn = validate_ppqn(file.division.ppqn)
        raw_changes: list[TempoChange] = []
        for track in file.tracks:
            abs_tick = 0
            for event in track.events:
                delta = require_u32("delta_ticks", event.delta_ticks)
                abs_tick = checked_u64(abs_tick + delta, "tempo extraction tick sum")
                meta = event.kind.as_meta()
                if isinstance(meta, MetaEvent.SetTempo):
                    if len(raw_changes) >= MAX_TEMPO_CHANGES:
                        raise MidiError.limit_exceeded(
                            "MAX_TEMPO_CHANGES",
                            len(raw_changes) + 1,
                            MAX_TEMPO_CHANGES,
                        )
                    raw_changes.append(
                        TempoChange(
                            tick=abs_tick,
                            microseconds_per_quarter=meta.microseconds_per_quarter,
                        )
                    )
        raw_changes.sort(key=lambda c: c.tick)
        return cls(ppqn, raw_changes)

    def ticks_per_quarter(self) -> int:
        """Return the PPQN resolution of this tempo map."""
        return self._ticks_per_quarter

    def changes(self) -> list[TempoChange]:
        """Return a copy of the normalized strictly increasing tempo-change entries."""
        return list(self._changes)

    def _integrated_tick_us_num(self, tick: int) -> int:
        target = require_u64("tick", tick)
        acc = 0
        n = len(self._changes)
        for idx in range(n):
            seg_start = self._changes[idx].tick
            if target <= seg_start:
                break
            seg_end = (
                min(self._changes[idx + 1].tick, target)
                if idx + 1 < n
                else target
            )
            seg_ticks = seg_end - seg_start
            term = checked_u128_mul(
                seg_ticks,
                self._changes[idx].microseconds_per_quarter,
                "tempo map segment numerator",
            )
            acc = checked_u128_add(acc, term, "tempo map accumulated numerator")
        return acc

    def tick_to_micros(self, tick: int) -> int:
        """Convert an absolute MIDI ``tick`` into elapsed microseconds."""
        num = self._integrated_tick_us_num(tick)
        micros = num // self._ticks_per_quarter
        return checked_u64(micros, "TempoMap::tick_to_micros result")

    def tick_to_samples(self, tick: int, sample_rate_hz: int) -> int:
        """Convert an absolute MIDI ``tick`` into elapsed audio sample frames."""
        sr = validate_sample_rate(sample_rate_hz)
        num = checked_u128_mul(
            self._integrated_tick_us_num(tick),
            sr,
            "TempoMap::tick_to_samples numerator",
        )
        den = self._ticks_per_quarter * _MICROS_PER_SECOND
        samples = num // den
        return checked_u64(samples, "TempoMap::tick_to_samples result")

    def micros_to_tick(self, micros: int) -> int:
        """Convert elapsed ``micros`` back into the corresponding MIDI tick."""
        m = require_u64("micros", micros)
        target_num = checked_u128_mul(
            m, self._ticks_per_quarter, "TempoMap::micros_to_tick target"
        )
        acc = 0
        n = len(self._changes)
        for idx in range(n):
            cur = self._changes[idx]
            us = cur.microseconds_per_quarter
            if idx + 1 < n:
                nxt = self._changes[idx + 1]
                seg_ticks = nxt.tick - cur.tick
                seg_num = checked_u128_mul(
                    seg_ticks, us, "TempoMap::micros_to_tick segment"
                )
                end_acc = checked_u128_add(
                    acc, seg_num, "TempoMap::micros_to_tick accumulate"
                )
                if end_acc > target_num:
                    offset = checked_u64(
                        (target_num - acc) // us, "TempoMap::micros_to_tick offset"
                    )
                    return checked_u64(
                        cur.tick + offset, "TempoMap::micros_to_tick tick"
                    )
                acc = end_acc
            else:
                offset = checked_u64(
                    (target_num - acc) // us, "TempoMap::micros_to_tick tail offset"
                )
                return checked_u64(
                    cur.tick + offset, "TempoMap::micros_to_tick tail tick"
                )
        return 0  # pragma: no cover - normalized always has >= 1 entry

    def samples_to_tick(self, samples: int, sample_rate_hz: int) -> int:
        """Convert elapsed audio ``samples`` back into MIDI ticks."""
        s = require_u64("samples", samples)
        sr = validate_sample_rate(sample_rate_hz)
        target_num = checked_u128_mul(
            s, self._ticks_per_quarter, "TempoMap::samples_to_tick target"
        )
        target_num = checked_u128_mul(
            target_num, _MICROS_PER_SECOND, "TempoMap::samples_to_tick target"
        )
        acc = 0
        n = len(self._changes)
        for idx in range(n):
            cur = self._changes[idx]
            rate_factor = cur.microseconds_per_quarter * sr
            if idx + 1 < n:
                nxt = self._changes[idx + 1]
                seg_ticks = nxt.tick - cur.tick
                seg_num = checked_u128_mul(
                    seg_ticks, rate_factor, "TempoMap::samples_to_tick segment"
                )
                end_acc = checked_u128_add(
                    acc, seg_num, "TempoMap::samples_to_tick accumulate"
                )
                if end_acc > target_num:
                    offset = checked_u64(
                        (target_num - acc) // rate_factor,
                        "TempoMap::samples_to_tick offset",
                    )
                    return checked_u64(
                        cur.tick + offset, "TempoMap::samples_to_tick tick"
                    )
                acc = end_acc
            else:
                offset = checked_u64(
                    (target_num - acc) // rate_factor,
                    "TempoMap::samples_to_tick tail offset",
                )
                return checked_u64(
                    cur.tick + offset, "TempoMap::samples_to_tick tail tick"
                )
        return 0  # pragma: no cover - normalized always has >= 1 entry

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, TempoMap):
            return False
        return (
            self._ticks_per_quarter == other._ticks_per_quarter
            and self._changes == other._changes
        )
