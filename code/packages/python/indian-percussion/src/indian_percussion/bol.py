"""Deterministic zero-regex *Bol* parser and *Tala* renderer (`IND04`).

- Zero regular expressions (**CWE-1333**)
- Zero recursion (**CWE-674**)
- Bounded input length (``MAX_BOL_BYTES = 16_384``), token count
  (``MAX_BOL_TOKENS = 2_048``), subdivision density (``MAX_SUBDIV = 16``),
  and bracket depth (``MAX_GROUP_DEPTH = 4``) (**CWE-400**)
- Zero allocations inside ``process_sample``
"""

from __future__ import annotations

import math
from collections.abc import Sequence
from dataclasses import dataclass
from enum import Enum

from indian_percussion.drums import (
    Dholak,
    DholakConfig,
    DholakStroke,
    Ghatam,
    GhatamConfig,
    GhatamStroke,
    Kanjira,
    KanjiraConfig,
    KanjiraStroke,
    Mridangam,
    MridangamConfig,
    MridangamStroke,
    Pakhawaj,
    PakhawajConfig,
    PakhawajStroke,
)
from indian_percussion.error import (
    MAX_BOL_BYTES,
    MAX_BOL_TOKENS,
    MAX_GROUP_DEPTH,
    MAX_SUBDIV,
    SUBNORMAL_THRESHOLD,
    U64_MAX,
    PercussionError,
    validate_output_list,
    validate_positive_range_finite,
    validate_range_finite,
    validate_sample_rate,
    validate_tempo_bpm,
    validate_unit,
)
from indian_percussion.tabla import (
    Tabla,
    TablaConfig,
    TablaStroke,
)

_ASCII_WHITESPACE: frozenset[int] = frozenset({9, 10, 12, 13, 32})
_DELIMITERS: frozenset[int] = _ASCII_WHITESPACE | frozenset({44, 124, 91, 93})
_U64_HALF_FLOAT: float = float(U64_MAX) * 0.5


class Bol(Enum):
    """Canonical *Bol* syllable tokens across all six IND04 instruments."""

    REST = "Rest"
    DHA = "Dha"
    DHIN = "Dhin"
    TIN = "Tin"
    TA = "Ta"
    NA = "Na"
    TUN = "Tun"
    TE = "Te"
    TI = "Ti"
    RE = "Re"
    GE = "Ge"
    GHE = "Ghe"
    KE = "Ke"
    KA = "Ka"
    KAT = "Kat"
    TIT = "Tit"
    TIRAKIT = "Tirakit"
    THA = "Tha"
    THOM = "Thom"
    NAM = "Nam"
    CHAPU = "Chapu"
    GUMKI = "Gumki"
    KI = "Ki"
    RA = "Ra"

    @classmethod
    def parse_token(cls, token: str, byte_pos: int) -> Bol:
        """Parse a single ASCII *bol* syllable case-insensitively without regexes."""
        if not isinstance(token, str):
            raise PercussionError.syntax_error(byte_pos, "bol token must be a str")
        if token in ("-", "."):
            return cls.REST
        if not token.isascii():
            raise PercussionError.syntax_error(
                byte_pos, "non-ASCII character in bol token"
            )
        parsed = _BOL_TOKEN_TABLE.get(token.lower())
        if parsed is None:
            raise PercussionError.syntax_error(
                byte_pos, f"unknown bol token '{token}'"
            )
        return parsed


_BOL_TOKEN_TABLE: dict[str, Bol] = {
    "dha": Bol.DHA,
    "dhin": Bol.DHIN,
    "tin": Bol.TIN,
    "ta": Bol.TA,
    "na": Bol.NA,
    "tun": Bol.TUN,
    "te": Bol.TE,
    "ti": Bol.TI,
    "re": Bol.RE,
    "ge": Bol.GE,
    "ghe": Bol.GHE,
    "ke": Bol.KE,
    "ka": Bol.KA,
    "kat": Bol.KAT,
    "tit": Bol.TIT,
    "tirakit": Bol.TIRAKIT,
    "tha": Bol.THA,
    "thom": Bol.THOM,
    "nam": Bol.NAM,
    "chapu": Bol.CHAPU,
    "gumki": Bol.GUMKI,
    "ki": Bol.KI,
    "ra": Bol.RA,
}


@dataclass(frozen=True, slots=True)
class BolEvent:
    """Flattened *Bol* event with deterministic beat offset and velocity."""

    bol: Bol
    beat_offset: float
    beat_duration: float
    velocity: float
    vibhag_start: bool

    def __post_init__(self) -> None:
        if not isinstance(self.bol, Bol):
            raise PercussionError.invalid_configuration("bol must be a Bol enum")
        off = validate_range_finite("beat_offset", self.beat_offset, 0.0, 1.0e9)
        dur = validate_positive_range_finite(
            "beat_duration", self.beat_duration, SUBNORMAL_THRESHOLD, 1.0e9
        )
        vel = validate_unit("velocity", self.velocity)
        if not isinstance(self.vibhag_start, bool):
            raise PercussionError.invalid_configuration(
                "vibhag_start must be a bool"
            )
        object.__setattr__(self, "beat_offset", off)
        object.__setattr__(self, "beat_duration", dur)
        object.__setattr__(self, "velocity", vel)


@dataclass(slots=True)
class BolSequence:
    """Parsed *Bol* sequence with total length in beats."""

    events: list[BolEvent]
    total_beats: float

    def __post_init__(self) -> None:
        if isinstance(
            self.events, str | bytes | bytearray | memoryview
        ) or not isinstance(self.events, Sequence):
            raise PercussionError.invalid_configuration(
                "events must be a sequence of BolEvent"
            )
        if len(self.events) > MAX_BOL_TOKENS:
            raise PercussionError.limit_exceeded(
                "MAX_BOL_TOKENS", len(self.events), MAX_BOL_TOKENS
            )
        total = validate_range_finite("total_beats", self.total_beats, 0.0, 1.0e9)
        clean_events: list[BolEvent] = []
        for ev in self.events:
            if not isinstance(ev, BolEvent):
                raise PercussionError.invalid_configuration(
                    "all items in events must be BolEvent instances"
                )
            clean_events.append(ev)
        self.events = clean_events
        self.total_beats = total


def parse_bols(input_text: str) -> BolSequence:
    """Parse *Bol* notation iteratively with zero regexes and zero recursion.

    Supports spaces, newlines, commas ``,``, vibhag bars ``|``, rests ``-``,
    and ``[...]`` rhythmic subdivisions (up to ``MAX_GROUP_DEPTH = 4`` levels
    and ``MAX_SUBDIV = 16`` items per group).
    """
    if not isinstance(input_text, str):
        raise PercussionError.syntax_error(0, "bol input must be a str")
    raw_bytes = input_text.encode("utf-8")
    if len(raw_bytes) > MAX_BOL_BYTES:
        raise PercussionError.limit_exceeded(
            "MAX_BOL_BYTES", len(raw_bytes), MAX_BOL_BYTES
        )

    stack: list[list[tuple[str, object, bool]]] = [[]]
    token_count = 0
    next_vibhag = False
    i = 0
    n = len(raw_bytes)

    while i < n:
        b = raw_bytes[i]
        if b in _ASCII_WHITESPACE or b == 44:
            i += 1
            continue
        if b == 124:
            next_vibhag = True
            i += 1
            continue
        if b == 91:
            if len(stack) > MAX_GROUP_DEPTH:
                raise PercussionError.limit_exceeded(
                    "MAX_GROUP_DEPTH", len(stack), MAX_GROUP_DEPTH
                )
            stack.append([])
            i += 1
            continue
        if b == 93:
            if len(stack) <= 1:
                raise PercussionError.syntax_error(i, "unexpected closing ']'")
            group = stack.pop()
            if not group:
                raise PercussionError.syntax_error(
                    i, "empty rhythmic subdivision '[]'"
                )
            if len(group) > MAX_SUBDIV:
                raise PercussionError.limit_exceeded(
                    "MAX_SUBDIV", len(group), MAX_SUBDIV
                )
            stack[-1].append(("group", group, False))
            i += 1
            continue

        start = i
        while i < n:
            c = raw_bytes[i]
            if c in _DELIMITERS:
                break
            if c >= 128 or c < 32 or c == 127:
                raise PercussionError.syntax_error(
                    i, "invalid non-ASCII or control byte in bol sequence"
                )
            i += 1

        token_count += 1
        if token_count > MAX_BOL_TOKENS:
            raise PercussionError.limit_exceeded(
                "MAX_BOL_TOKENS", token_count, MAX_BOL_TOKENS
            )

        word = raw_bytes[start:i].decode("ascii")
        bol = Bol.parse_token(word, start)
        stack[-1].append(("leaf", bol, next_vibhag))
        next_vibhag = False

    if len(stack) != 1:
        raise PercussionError.syntax_error(n, "unclosed '[' group")

    top = stack.pop()
    total_beats = float(len(top))
    events: list[BolEvent] = []

    # Iterative DFS flattening using explicit work stack in reverse push order.
    work: list[tuple[tuple[str, object, bool], float, float]] = []
    for idx in range(len(top) - 1, -1, -1):
        work.append((top[idx], float(idx), 1.0))

    while work:
        item, beat_offset, beat_duration = work.pop()
        kind, payload, vibhag_start = item
        if kind == "leaf":
            bol_val = payload
            assert isinstance(bol_val, Bol)
            if bol_val is Bol.REST:
                velocity = 0.0
            elif vibhag_start or beat_offset == 0.0:
                velocity = 0.94
            else:
                velocity = 0.80
            events.append(
                BolEvent(
                    bol=bol_val,
                    beat_offset=beat_offset,
                    beat_duration=beat_duration,
                    velocity=velocity,
                    vibhag_start=vibhag_start,
                )
            )
        else:
            children = payload
            assert isinstance(children, list)
            count = len(children)
            sub_dur = beat_duration / float(count)
            for sub_idx in range(count - 1, -1, -1):
                sub_start = beat_offset + float(sub_idx) * sub_dur
                work.append((children[sub_idx], sub_start, sub_dur))

    return BolSequence(events=events, total_beats=total_beats)


_MAP_BOL_TABLA: dict[Bol, TablaStroke] = {
    Bol.DHA: TablaStroke.DHA,
    Bol.DHIN: TablaStroke.DHIN,
    Bol.TIN: TablaStroke.TIN,
    Bol.TA: TablaStroke.TA,
    Bol.NA: TablaStroke.NA,
    Bol.NAM: TablaStroke.NA,
    Bol.CHAPU: TablaStroke.NA,
    Bol.TUN: TablaStroke.TUN,
    Bol.TE: TablaStroke.TE,
    Bol.TI: TablaStroke.TI,
    Bol.RE: TablaStroke.RE,
    Bol.RA: TablaStroke.RE,
    Bol.GE: TablaStroke.GE,
    Bol.GUMKI: TablaStroke.GE,
    Bol.GHE: TablaStroke.GHE,
    Bol.THOM: TablaStroke.GHE,
    Bol.KE: TablaStroke.KE,
    Bol.KI: TablaStroke.KE,
    Bol.THA: TablaStroke.KE,
    Bol.KA: TablaStroke.KA,
    Bol.KAT: TablaStroke.KAT,
    Bol.TIT: TablaStroke.TIT,
    Bol.TIRAKIT: TablaStroke.TIRAKIT,
    Bol.REST: TablaStroke.RE,
}

_MAP_BOL_MRIDANGAM: dict[Bol, MridangamStroke] = {
    Bol.THA: MridangamStroke.THA,
    Bol.KE: MridangamStroke.THA,
    Bol.KA: MridangamStroke.THA,
    Bol.KAT: MridangamStroke.THA,
    Bol.THOM: MridangamStroke.THOM,
    Bol.GE: MridangamStroke.THOM,
    Bol.GHE: MridangamStroke.THOM,
    Bol.NAM: MridangamStroke.NAM,
    Bol.NA: MridangamStroke.NAM,
    Bol.TUN: MridangamStroke.NAM,
    Bol.DHIN: MridangamStroke.DHIN,
    Bol.DHA: MridangamStroke.DHIN,
    Bol.CHAPU: MridangamStroke.CHAPU,
    Bol.TIN: MridangamStroke.CHAPU,
    Bol.GUMKI: MridangamStroke.GUMKI,
    Bol.KI: MridangamStroke.KI,
    Bol.TI: MridangamStroke.KI,
    Bol.TE: MridangamStroke.KI,
    Bol.TA: MridangamStroke.TA,
    Bol.RE: MridangamStroke.TA,
    Bol.RA: MridangamStroke.TA,
    Bol.TIT: MridangamStroke.TA,
    Bol.TIRAKIT: MridangamStroke.TA,
    Bol.REST: MridangamStroke.TA,
}

_MAP_BOL_PAKHAWAJ: dict[Bol, PakhawajStroke] = {
    Bol.TA: PakhawajStroke.TA,
    Bol.TIN: PakhawajStroke.TA,
    Bol.TUN: PakhawajStroke.TA,
    Bol.NA: PakhawajStroke.NA,
    Bol.NAM: PakhawajStroke.NA,
    Bol.CHAPU: PakhawajStroke.NA,
    Bol.DHIN: PakhawajStroke.DHIN,
    Bol.DHA: PakhawajStroke.DHA,
    Bol.KAT: PakhawajStroke.KAT,
    Bol.KE: PakhawajStroke.KAT,
    Bol.KA: PakhawajStroke.KAT,
    Bol.THA: PakhawajStroke.KAT,
    Bol.THOM: PakhawajStroke.THOM,
    Bol.GUMKI: PakhawajStroke.THOM,
    Bol.GE: PakhawajStroke.GE,
    Bol.GHE: PakhawajStroke.GE,
    Bol.TI: PakhawajStroke.TI,
    Bol.TE: PakhawajStroke.TI,
    Bol.TIT: PakhawajStroke.TI,
    Bol.TIRAKIT: PakhawajStroke.TI,
    Bol.RA: PakhawajStroke.RA,
    Bol.RE: PakhawajStroke.RA,
    Bol.KI: PakhawajStroke.KI,
    Bol.REST: PakhawajStroke.KI,
}

_MAP_BOL_GHATAM: dict[Bol, GhatamStroke] = {
    Bol.THA: GhatamStroke.THA,
    Bol.GE: GhatamStroke.THA,
    Bol.GHE: GhatamStroke.THA,
    Bol.THOM: GhatamStroke.THA,
    Bol.DHA: GhatamStroke.THA,
    Bol.KI: GhatamStroke.KI,
    Bol.KE: GhatamStroke.KI,
    Bol.KA: GhatamStroke.KI,
    Bol.TI: GhatamStroke.KI,
    Bol.TE: GhatamStroke.KI,
    Bol.RE: GhatamStroke.KI,
    Bol.RA: GhatamStroke.KI,
    Bol.KAT: GhatamStroke.KI,
    Bol.TA: GhatamStroke.TA,
    Bol.NA: GhatamStroke.TA,
    Bol.TIT: GhatamStroke.TA,
    Bol.TIRAKIT: GhatamStroke.TA,
    Bol.NAM: GhatamStroke.NAM,
    Bol.TIN: GhatamStroke.NAM,
    Bol.TUN: GhatamStroke.NAM,
    Bol.CHAPU: GhatamStroke.NAM,
    Bol.GUMKI: GhatamStroke.GUMKI,
    Bol.DHIN: GhatamStroke.GUMKI,
    Bol.REST: GhatamStroke.GUMKI,
}

_MAP_BOL_KANJIRA: dict[Bol, KanjiraStroke] = {
    Bol.TA: KanjiraStroke.TA,
    Bol.NA: KanjiraStroke.TA,
    Bol.TIT: KanjiraStroke.TA,
    Bol.TIRAKIT: KanjiraStroke.TA,
    Bol.THA: KanjiraStroke.THA,
    Bol.GE: KanjiraStroke.THA,
    Bol.GHE: KanjiraStroke.THA,
    Bol.THOM: KanjiraStroke.THA,
    Bol.DHA: KanjiraStroke.THA,
    Bol.DHIN: KanjiraStroke.THA,
    Bol.KI: KanjiraStroke.KI,
    Bol.KE: KanjiraStroke.KI,
    Bol.KA: KanjiraStroke.KI,
    Bol.TI: KanjiraStroke.KI,
    Bol.TE: KanjiraStroke.KI,
    Bol.RE: KanjiraStroke.KI,
    Bol.RA: KanjiraStroke.KI,
    Bol.KAT: KanjiraStroke.KI,
    Bol.NAM: KanjiraStroke.NAM,
    Bol.TIN: KanjiraStroke.NAM,
    Bol.TUN: KanjiraStroke.NAM,
    Bol.CHAPU: KanjiraStroke.NAM,
    Bol.GUMKI: KanjiraStroke.GUMKI,
    Bol.REST: KanjiraStroke.GUMKI,
}

_MAP_BOL_DHOLAK: dict[Bol, DholakStroke] = {
    Bol.NA: DholakStroke.NA,
    Bol.NAM: DholakStroke.NA,
    Bol.CHAPU: DholakStroke.NA,
    Bol.TA: DholakStroke.TA,
    Bol.TE: DholakStroke.TA,
    Bol.TI: DholakStroke.TA,
    Bol.RE: DholakStroke.TA,
    Bol.RA: DholakStroke.TA,
    Bol.TIT: DholakStroke.TA,
    Bol.TIRAKIT: DholakStroke.TA,
    Bol.TIN: DholakStroke.TIN,
    Bol.TUN: DholakStroke.TIN,
    Bol.GE: DholakStroke.GE,
    Bol.GHE: DholakStroke.GE,
    Bol.THOM: DholakStroke.GE,
    Bol.GUMKI: DholakStroke.GE,
    Bol.DHA: DholakStroke.DHA,
    Bol.DHIN: DholakStroke.DHIN,
    Bol.KE: DholakStroke.KE,
    Bol.KA: DholakStroke.KE,
    Bol.KAT: DholakStroke.KE,
    Bol.THA: DholakStroke.KE,
    Bol.KI: DholakStroke.KE,
    Bol.REST: DholakStroke.KE,
}

InstrumentUnion = Tabla | Mridangam | Pakhawaj | Ghatam | Kanjira | Dholak


class PercussionInstrument:
    """Instrument selector wrapper for ``TalaRenderer``."""

    __slots__ = ("_inner",)

    def __init__(self, instrument: InstrumentUnion) -> None:
        if not isinstance(
            instrument,
            Tabla | Mridangam | Pakhawaj | Ghatam | Kanjira | Dholak,
        ):
            raise PercussionError.invalid_configuration(
                "instrument must be Tabla, Mridangam, Pakhawaj, "
                "Ghatam, Kanjira, or Dholak"
            )
        self._inner: InstrumentUnion = instrument.clone()

    def clone(self) -> PercussionInstrument:
        """Return an independent deep copy of this ``PercussionInstrument``."""
        return PercussionInstrument(self._inner)

    @property
    def inner(self) -> InstrumentUnion:
        """Return a defensive copy of the underlying instrument."""
        return self._inner.clone()

    @classmethod
    def tabla_default(cls, sample_rate_hz: float) -> PercussionInstrument:
        """Construct a default ``Tabla`` at ``sample_rate_hz``."""
        return cls(Tabla(sample_rate_hz, TablaConfig()))

    @classmethod
    def mridangam_default(cls, sample_rate_hz: float) -> PercussionInstrument:
        """Construct a default ``Mridangam`` at ``sample_rate_hz``."""
        return cls(Mridangam(sample_rate_hz, MridangamConfig()))

    @classmethod
    def pakhawaj_default(cls, sample_rate_hz: float) -> PercussionInstrument:
        """Construct a default ``Pakhawaj`` at ``sample_rate_hz``."""
        return cls(Pakhawaj(sample_rate_hz, PakhawajConfig()))

    @classmethod
    def ghatam_default(cls, sample_rate_hz: float) -> PercussionInstrument:
        """Construct a default ``Ghatam`` at ``sample_rate_hz``."""
        return cls(Ghatam(sample_rate_hz, GhatamConfig()))

    @classmethod
    def kanjira_default(cls, sample_rate_hz: float) -> PercussionInstrument:
        """Construct a default ``Kanjira`` at ``sample_rate_hz``."""
        return cls(Kanjira(sample_rate_hz, KanjiraConfig()))

    @classmethod
    def dholak_default(cls, sample_rate_hz: float) -> PercussionInstrument:
        """Construct a default ``Dholak`` at ``sample_rate_hz``."""
        return cls(Dholak(sample_rate_hz, DholakConfig()))

    def trigger_bol(self, bol: Bol, velocity: float) -> None:
        """Trigger a parsed ``Bol`` on the underlying instrument."""
        if not isinstance(bol, Bol):
            raise PercussionError.invalid_configuration("expected Bol")
        if bol is Bol.REST:
            return
        if isinstance(self._inner, Tabla):
            self._inner.trigger(_MAP_BOL_TABLA[bol], velocity)
        elif isinstance(self._inner, Mridangam):
            self._inner.trigger(_MAP_BOL_MRIDANGAM[bol], velocity)
        elif isinstance(self._inner, Pakhawaj):
            self._inner.trigger(_MAP_BOL_PAKHAWAJ[bol], velocity)
        elif isinstance(self._inner, Ghatam):
            self._inner.trigger(_MAP_BOL_GHATAM[bol], velocity)
        elif isinstance(self._inner, Kanjira):
            self._inner.trigger(_MAP_BOL_KANJIRA[bol], velocity)
        else:
            self._inner.trigger(_MAP_BOL_DHOLAK[bol], velocity)

    def process_sample(self) -> float:
        """Advance the underlying instrument by one sample."""
        return self._inner.process_sample()

    def reset(self) -> None:
        """Reset resonator state to silence."""
        self._inner.reset()

    def sample_rate_hz(self) -> float:
        """Configured sample rate in Hertz of the underlying instrument."""
        return self._inner.sample_rate_hz()

    def max_pole_radius(self) -> float:
        """Maximum modal pole radius across the instrument (``< 1.0``)."""
        return self._inner.max_pole_radius()

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, PercussionInstrument):
            return NotImplemented
        return self._inner == other._inner


@dataclass(frozen=True, slots=True)
class _ScheduledStroke:
    sample_offset: int
    bol: Bol
    velocity: float


class TalaRenderer:
    """Tempo-locked *Tala* sequence renderer producing clean, finite audio."""

    __slots__ = (
        "_sample_rate_hz",
        "_tempo_bpm",
        "_looping",
        "_sequence",
        "_schedule",
        "_cycle_samples",
        "_sample_pos",
        "_event_cursor",
        "_instrument",
    )

    def __init__(
        self,
        sample_rate_hz: float,
        tempo_bpm: float,
        bol_notation: str,
        looping: bool,
        instrument: PercussionInstrument,
    ) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        if not isinstance(looping, bool):
            raise PercussionError.invalid_configuration("looping must be a bool")
        if not isinstance(instrument, PercussionInstrument):
            raise PercussionError.invalid_configuration(
                "instrument must be a PercussionInstrument"
            )
        if abs(sr - instrument.sample_rate_hz()) > 1.0e-6:
            raise PercussionError.invalid_configuration(
                f"TalaRenderer sample_rate_hz ({sr}) does not match instrument "
                f"sample_rate_hz ({instrument.sample_rate_hz()})"
            )
        bpm = validate_tempo_bpm(tempo_bpm)
        sequence = parse_bols(bol_notation)
        schedule, cycle_samples = self._compile_schedule(sr, bpm, sequence)

        self._sample_rate_hz: float = sr
        self._tempo_bpm: float = bpm
        self._looping: bool = looping
        self._sequence: BolSequence = sequence
        self._schedule: list[_ScheduledStroke] = schedule
        self._cycle_samples: int = cycle_samples
        self._sample_pos: int = 0
        self._event_cursor: int = 0
        self._instrument: PercussionInstrument = instrument.clone()

    def clone(self) -> TalaRenderer:
        """Return an independent deep copy of this ``TalaRenderer``."""
        copy = TalaRenderer.__new__(TalaRenderer)
        copy._sample_rate_hz = self._sample_rate_hz
        copy._tempo_bpm = self._tempo_bpm
        copy._looping = self._looping
        copy._sequence = BolSequence(
            events=list(self._sequence.events),
            total_beats=self._sequence.total_beats,
        )
        copy._schedule = list(self._schedule)
        copy._cycle_samples = self._cycle_samples
        copy._sample_pos = self._sample_pos
        copy._event_cursor = self._event_cursor
        copy._instrument = self._instrument.clone()
        return copy

    @staticmethod
    def _compile_schedule(
        sr: float, bpm: float, sequence: BolSequence
    ) -> tuple[list[_ScheduledStroke], int]:
        samples_per_beat = (sr * 60.0) / bpm
        if not math.isfinite(samples_per_beat) or samples_per_beat <= 0.0:
            raise PercussionError.non_finite_output()
        cycle_f = float(round(sequence.total_beats * samples_per_beat))
        if (
            not math.isfinite(cycle_f)
            or cycle_f < 0.0
            or cycle_f > _U64_HALF_FLOAT
        ):
            raise PercussionError.out_of_range(
                "tala_cycle_samples",
                "computed tala cycle length exceeds u64 range",
            )
        cycle_samples = int(cycle_f)
        schedule: list[_ScheduledStroke] = []
        for ev in sequence.events:
            if ev.bol is Bol.REST:
                continue
            offset_f = float(round(ev.beat_offset * samples_per_beat))
            if (
                not math.isfinite(offset_f)
                or offset_f < 0.0
                or offset_f > _U64_HALF_FLOAT
            ):
                raise PercussionError.non_finite_output()
            sample_offset = int(offset_f)
            if cycle_samples > 0 and ev.beat_offset < sequence.total_beats:
                sample_offset = min(sample_offset, cycle_samples - 1)
            schedule.append(
                _ScheduledStroke(
                    sample_offset=sample_offset,
                    bol=ev.bol,
                    velocity=ev.velocity,
                )
            )
        return schedule, cycle_samples

    def load_bols(self, bol_notation: str) -> None:
        """Replace the *Bol* pattern atomically (resetting playback cursor to 0)."""
        sequence = parse_bols(bol_notation)
        schedule, cycle_samples = self._compile_schedule(
            self._sample_rate_hz, self._tempo_bpm, sequence
        )
        self._sequence = sequence
        self._schedule = schedule
        self._cycle_samples = cycle_samples
        self._sample_pos = 0
        self._event_cursor = 0
        self._instrument.reset()

    def set_tempo_bpm(self, tempo_bpm: float) -> None:
        """Update *Tala* tempo in BPM (``[20.0, 400.0]``) atomically."""
        bpm = validate_tempo_bpm(tempo_bpm)
        schedule, cycle_samples = self._compile_schedule(
            self._sample_rate_hz, bpm, self._sequence
        )
        self._tempo_bpm = bpm
        self._schedule = schedule
        self._cycle_samples = cycle_samples
        self._sample_pos = 0
        self._event_cursor = 0

    def tempo_bpm(self) -> float:
        """Current validated tempo in BPM."""
        return self._tempo_bpm

    def cycle_samples(self) -> int:
        """Total duration of one *Tala* cycle in samples."""
        return self._cycle_samples

    def sequence(self) -> BolSequence:
        """Return a defensive copy of the parsed *Bol* sequence."""
        return BolSequence(
            events=list(self._sequence.events),
            total_beats=self._sequence.total_beats,
        )

    def max_pole_radius(self) -> float:
        """Maximum modal pole radius of the underlying instrument (``< 1.0``)."""
        return self._instrument.max_pole_radius()

    def reset(self) -> None:
        """Reset playback position and instrument resonators."""
        self._sample_pos = 0
        self._event_cursor = 0
        self._instrument.reset()

    def process_sample(self) -> float:
        """Advance the *Tala* renderer by one sample."""
        while self._event_cursor < len(self._schedule):
            ev = self._schedule[self._event_cursor]
            if ev.sample_offset <= self._sample_pos:
                if ev.sample_offset == self._sample_pos:
                    self._instrument.trigger_bol(ev.bol, ev.velocity)
                self._event_cursor += 1
            else:
                break

        sample = self._instrument.process_sample()
        if self._sample_pos < U64_MAX:
            self._sample_pos += 1
        if (
            self._looping
            and self._cycle_samples > 0
            and self._sample_pos >= self._cycle_samples
        ):
            self._sample_pos = 0
            self._event_cursor = 0
        return sample

    def render_block(self, output: list[float]) -> None:
        """Render a block of audio (``len(output) <= MAX_BLOCK_SAMPLES``)."""
        count = validate_output_list(output)
        rendered = [self.process_sample() for _ in range(count)]
        output[:] = rendered

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, TalaRenderer):
            return NotImplemented
        return (
            self._sample_rate_hz == other._sample_rate_hz
            and self._tempo_bpm == other._tempo_bpm
            and self._looping == other._looping
            and self._sequence == other._sequence
            and self._schedule == other._schedule
            and self._cycle_samples == other._cycle_samples
            and self._sample_pos == other._sample_pos
            and self._event_cursor == other._event_cursor
            and self._instrument == other._instrument
        )
