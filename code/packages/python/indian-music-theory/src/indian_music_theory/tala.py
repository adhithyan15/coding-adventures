"""Tala rhythmic cycle engine and deterministic Tihai solver (`IND01`)."""

from __future__ import annotations

import math
from dataclasses import dataclass
from enum import Enum

from indian_music_theory.error import (
    U8_MAX,
    U64_MAX,
    MusicTheoryError,
    validate_finite_range,
    validate_int_range,
    validate_sequence,
)
from indian_music_theory.shruti import RationalRatio

MAX_TALA_BEATS: int = 1_000_000
"""Maximum allowed Tala cycle beat count (**CWE-400**)."""

MAX_TIHAI_BEATS: int = 1_000_000
"""Maximum allowed Tihai phrase or gap beat count (**CWE-400**)."""

MAX_TIHAI_RESULTS: int = 4096
"""Maximum Tihai candidate results returned by ``find_tihai_candidates``."""


@dataclass(frozen=True, slots=True)
class BeatMarker:
    """Beat marker within a *Tala* cycle (*Avartan*)."""

    kind: str
    clap_number: int | None = None

    def __post_init__(self) -> None:
        if self.kind not in ("Sam", "Tali", "Khali", "Beat"):
            raise MusicTheoryError.invalid_input(
                f"invalid BeatMarker kind '{self.kind}'"
            )
        if self.kind == "Tali":
            validate_int_range("clap_number", self.clap_number, 0, U8_MAX)
        elif self.clap_number is not None:
            raise MusicTheoryError.invalid_input(
                "clap_number is only valid for Tali markers"
            )

    @classmethod
    def sam(cls) -> BeatMarker:
        """Construct a *Sam* (first beat) marker."""
        return cls("Sam")

    @classmethod
    def tali(cls, clap_number: int) -> BeatMarker:
        """Construct a *Tali* (clapped accent) marker."""
        return cls("Tali", validate_int_range("clap_number", clap_number, 0, U8_MAX))

    @classmethod
    def khali(cls) -> BeatMarker:
        """Construct a *Khali* (unclapped wave) marker."""
        return cls("Khali")

    @classmethod
    def beat(cls) -> BeatMarker:
        """Construct an unaccented beat marker."""
        return cls("Beat")


@dataclass(frozen=True, slots=True)
class AngaKind:
    """Structural division type (*Vibhag* for Hindustani, *Anga* for Carnatic)."""

    kind: str
    aksharams: int | None = None

    def __post_init__(self) -> None:
        if self.kind not in (
            "Vibhag",
            "Laghu",
            "Drutam",
            "Anudrutam",
            "Chapu",
        ):
            raise MusicTheoryError.invalid_input(
                f"invalid AngaKind '{self.kind}'"
            )
        if self.kind == "Laghu":
            validate_int_range("aksharams", self.aksharams, 0, U8_MAX)
        elif self.aksharams is not None:
            raise MusicTheoryError.invalid_input(
                "aksharams is only valid for Laghu"
            )

    @classmethod
    def vibhag(cls) -> AngaKind:
        """Hindustani *Vibhag* division."""
        return cls("Vibhag")

    @classmethod
    def laghu(cls, count: int) -> AngaKind:
        """Carnatic *Laghu* division."""
        return cls("Laghu", validate_int_range("count", count, 0, U8_MAX))

    @classmethod
    def drutam(cls) -> AngaKind:
        """Carnatic *Drutam* division."""
        return cls("Drutam")

    @classmethod
    def anudrutam(cls) -> AngaKind:
        """Carnatic *Anudrutam* division."""
        return cls("Anudrutam")

    @classmethod
    def chapu(cls) -> AngaKind:
        """Carnatic *Chapu* asymmetric division."""
        return cls("Chapu")


@dataclass(frozen=True, slots=True)
class TalaDivision:
    """One structural division (*Vibhag* or *Anga*) inside a *Tala*."""

    beats: int
    start_marker: BeatMarker
    anga: AngaKind

    def __post_init__(self) -> None:
        validate_int_range("beats", self.beats, 1, MAX_TALA_BEATS)
        if not isinstance(self.start_marker, BeatMarker):
            raise MusicTheoryError.invalid_input(
                "start_marker must be a BeatMarker"
            )
        if not isinstance(self.anga, AngaKind):
            raise MusicTheoryError.invalid_input("anga must be an AngaKind")


class Laya(Enum):
    """Classical tempo tier (*Laya*)."""

    VILAMBIT = "Vilambit"
    MADHYA = "Madhya"
    DRUT = "Drut"

    def default_bpm(self) -> float:
        """Return canonical representative tempo in BPM."""
        if self is Laya.VILAMBIT:
            return 45.0
        if self is Laya.MADHYA:
            return 100.0
        return 200.0


class Layakari(Enum):
    """Rhythmic density multiplier (*Layakari*) as an exact rational ratio."""

    BARABAR = "Barabar"
    DUGUN = "Dugun"
    TIGUN = "Tigun"
    CHAUGUN = "Chaugun"
    AADI = "Aadi"
    KUADI = "Kuadi"
    BIADI = "Biadi"

    def ratio(self) -> RationalRatio:
        """Return the exact rational speed multiplier for this *Layakari*."""
        return _LAYAKARI_RATIOS[self]


_LAYAKARI_RATIOS: dict[Layakari, RationalRatio] = {
    Layakari.BARABAR: RationalRatio(1, 1),
    Layakari.DUGUN: RationalRatio(2, 1),
    Layakari.TIGUN: RationalRatio(3, 1),
    Layakari.CHAUGUN: RationalRatio(4, 1),
    Layakari.AADI: RationalRatio(3, 2),
    Layakari.KUADI: RationalRatio(5, 4),
    Layakari.BIADI: RationalRatio(7, 4),
}


class TalaId(Enum):
    """Identifiers for the 12 canonical Hindustani and Carnatic *Talas*."""

    TEENTAL = "Teental"
    EKTAAL = "Ektaal"
    JHAPTAAL = "Jhaptaal"
    RUPAK = "Rupak"
    DADRA = "Dadra"
    KEHERWA = "Keherwa"
    ADA_CHAUTAAL = "AdaChautaal"
    DHAMAR = "Dhamar"
    ADI_TALA = "AdiTala"
    RUPAKA_CARNATIC = "RupakaCarnatic"
    MISRA_CHAPU = "MisraChapu"
    KHANDA_CHAPU = "KhandaChapu"


@dataclass(frozen=True, slots=True)
class Tala:
    """Definition of a canonical *Tala*."""

    id: TalaId
    name: str
    total_beats: int
    divisions: tuple[TalaDivision, ...]

    def __post_init__(self) -> None:
        if not isinstance(self.id, TalaId):
            raise MusicTheoryError.invalid_input("id must be a TalaId enum")
        if not isinstance(self.name, str):
            raise MusicTheoryError.invalid_input("name must be a str")
        total = validate_int_range("total_beats", self.total_beats, 1, MAX_TALA_BEATS)
        raw_divs = validate_sequence(
            "divisions", self.divisions, max_len=MAX_TALA_BEATS
        )
        divs: list[TalaDivision] = []
        beat_sum = 0
        for d in raw_divs:
            if not isinstance(d, TalaDivision):
                raise MusicTheoryError.invalid_input(
                    "all divisions must be TalaDivision instances"
                )
            beat_sum += d.beats
            if beat_sum > MAX_TALA_BEATS:
                raise MusicTheoryError.capacity_exceeded(
                    f"sum of division beats exceeds MAX_TALA_BEATS ({MAX_TALA_BEATS})"
                )
            divs.append(d)
        if beat_sum != total:
            raise MusicTheoryError.invalid_input(
                f"sum of division beats ({beat_sum}) != total_beats ({total})"
            )
        object.__setattr__(self, "divisions", tuple(divs))

    def beat_markers(self) -> list[BeatMarker]:
        """Expand the full per-beat marker sequence of length ``total_beats``."""
        markers: list[BeatMarker] = []
        for div in self.divisions:
            for beat_in_div in range(div.beats):
                if beat_in_div == 0:
                    markers.append(div.start_marker)
                else:
                    markers.append(BeatMarker.beat())
        return markers

    def cycle_duration_seconds(self, bpm: float, layakari: Layakari) -> float:
        """Return duration of one *Avartan* in seconds at ``bpm`` and ``layakari``."""
        tempo = validate_finite_range("bpm", bpm, 10.0, 1000.0, flush_ftz=False)
        if not isinstance(layakari, Layakari):
            raise MusicTheoryError.invalid_input(
                "layakari must be a Layakari enum"
            )
        mult = layakari.ratio().to_f64()
        secs = float(self.total_beats) * 60.0 / (tempo * mult)
        if not math.isfinite(secs) or secs <= 0.0:
            raise MusicTheoryError.overflow("invalid cycle duration")
        return secs


_VIBHAG = AngaKind.vibhag()
_CHAPU = AngaKind.chapu()
_DRUTAM = AngaKind.drutam()

CANONICAL_TALAS: tuple[Tala, ...] = (
    Tala(
        id=TalaId.TEENTAL,
        name="Teental",
        total_beats=16,
        divisions=(
            TalaDivision(4, BeatMarker.sam(), _VIBHAG),
            TalaDivision(4, BeatMarker.tali(2), _VIBHAG),
            TalaDivision(4, BeatMarker.khali(), _VIBHAG),
            TalaDivision(4, BeatMarker.tali(3), _VIBHAG),
        ),
    ),
    Tala(
        id=TalaId.EKTAAL,
        name="Ektaal",
        total_beats=12,
        divisions=(
            TalaDivision(2, BeatMarker.sam(), _VIBHAG),
            TalaDivision(2, BeatMarker.khali(), _VIBHAG),
            TalaDivision(2, BeatMarker.tali(2), _VIBHAG),
            TalaDivision(2, BeatMarker.khali(), _VIBHAG),
            TalaDivision(2, BeatMarker.tali(3), _VIBHAG),
            TalaDivision(2, BeatMarker.tali(4), _VIBHAG),
        ),
    ),
    Tala(
        id=TalaId.JHAPTAAL,
        name="Jhaptaal",
        total_beats=10,
        divisions=(
            TalaDivision(2, BeatMarker.sam(), _VIBHAG),
            TalaDivision(3, BeatMarker.tali(2), _VIBHAG),
            TalaDivision(2, BeatMarker.khali(), _VIBHAG),
            TalaDivision(3, BeatMarker.tali(3), _VIBHAG),
        ),
    ),
    Tala(
        id=TalaId.RUPAK,
        name="Rupak",
        total_beats=7,
        divisions=(
            TalaDivision(3, BeatMarker.khali(), _VIBHAG),
            TalaDivision(2, BeatMarker.tali(2), _VIBHAG),
            TalaDivision(2, BeatMarker.tali(3), _VIBHAG),
        ),
    ),
    Tala(
        id=TalaId.DADRA,
        name="Dadra",
        total_beats=6,
        divisions=(
            TalaDivision(3, BeatMarker.sam(), _VIBHAG),
            TalaDivision(3, BeatMarker.khali(), _VIBHAG),
        ),
    ),
    Tala(
        id=TalaId.KEHERWA,
        name="Keherwa",
        total_beats=8,
        divisions=(
            TalaDivision(4, BeatMarker.sam(), _VIBHAG),
            TalaDivision(4, BeatMarker.khali(), _VIBHAG),
        ),
    ),
    Tala(
        id=TalaId.ADA_CHAUTAAL,
        name="Ada Chautaal",
        total_beats=14,
        divisions=(
            TalaDivision(2, BeatMarker.sam(), _VIBHAG),
            TalaDivision(2, BeatMarker.tali(2), _VIBHAG),
            TalaDivision(2, BeatMarker.khali(), _VIBHAG),
            TalaDivision(2, BeatMarker.tali(3), _VIBHAG),
            TalaDivision(2, BeatMarker.khali(), _VIBHAG),
            TalaDivision(2, BeatMarker.tali(4), _VIBHAG),
            TalaDivision(2, BeatMarker.khali(), _VIBHAG),
        ),
    ),
    Tala(
        id=TalaId.DHAMAR,
        name="Dhamar",
        total_beats=14,
        divisions=(
            TalaDivision(5, BeatMarker.sam(), _VIBHAG),
            TalaDivision(2, BeatMarker.tali(2), _VIBHAG),
            TalaDivision(3, BeatMarker.khali(), _VIBHAG),
            TalaDivision(4, BeatMarker.tali(3), _VIBHAG),
        ),
    ),
    Tala(
        id=TalaId.ADI_TALA,
        name="Adi Tala",
        total_beats=8,
        divisions=(
            TalaDivision(4, BeatMarker.sam(), AngaKind.laghu(4)),
            TalaDivision(2, BeatMarker.tali(2), _DRUTAM),
            TalaDivision(2, BeatMarker.tali(3), _DRUTAM),
        ),
    ),
    Tala(
        id=TalaId.RUPAKA_CARNATIC,
        name="Rupaka",
        total_beats=3,
        divisions=(
            TalaDivision(1, BeatMarker.sam(), _DRUTAM),
            TalaDivision(2, BeatMarker.tali(2), AngaKind.laghu(4)),
        ),
    ),
    Tala(
        id=TalaId.MISRA_CHAPU,
        name="Misra Chapu",
        total_beats=7,
        divisions=(
            TalaDivision(3, BeatMarker.sam(), _CHAPU),
            TalaDivision(2, BeatMarker.tali(2), _CHAPU),
            TalaDivision(2, BeatMarker.tali(3), _CHAPU),
        ),
    ),
    Tala(
        id=TalaId.KHANDA_CHAPU,
        name="Khanda Chapu",
        total_beats=5,
        divisions=(
            TalaDivision(2, BeatMarker.sam(), _CHAPU),
            TalaDivision(1, BeatMarker.tali(2), _CHAPU),
            TalaDivision(2, BeatMarker.tali(3), _CHAPU),
        ),
    ),
)

_TALA_BY_ID: dict[TalaId, Tala] = {tala.id: tala for tala in CANONICAL_TALAS}


def get_tala(tala_id: TalaId) -> Tala:
    """Look up a canonical *Tala* by ``TalaId``."""
    if not isinstance(tala_id, TalaId):
        raise MusicTheoryError.invalid_input("tala_id must be a TalaId enum")
    return _TALA_BY_ID[tala_id]


@dataclass(frozen=True, slots=True)
class TihaiPlan:
    """Solution emitted by ``tihai_solve`` for a 3-repetition *Tihai*."""

    total_span: int
    cycles_spanned: int
    start_beat: int


def tihai_solve(
    total_beats: int,
    phrase_beats: int,
    gap_beats: int,
) -> TihaiPlan:
    """Deterministically solve a *Tihai* landing cleanly on *Sam* (beat ``0``)."""
    t = validate_int_range("total_beats", total_beats, 0, U64_MAX)
    p = validate_int_range("phrase_beats", phrase_beats, 0, U64_MAX)
    g = validate_int_range("gap_beats", gap_beats, 0, U64_MAX)

    if t == 0 or t > MAX_TALA_BEATS:
        raise MusicTheoryError.invalid_input(
            f"total_beats must be in 1..={MAX_TALA_BEATS}, got {t}"
        )
    if p == 0 or p > MAX_TIHAI_BEATS:
        raise MusicTheoryError.invalid_input(
            f"phrase_beats must be in 1..={MAX_TIHAI_BEATS}, got {p}"
        )
    if g > MAX_TIHAI_BEATS:
        raise MusicTheoryError.invalid_input(
            f"gap_beats must be <= {MAX_TIHAI_BEATS}, got {g}"
        )

    p3 = p * 3
    g2 = g * 2
    total_span = p3 + g2
    if total_span > U64_MAX:
        raise MusicTheoryError.overflow("tihai total_span overflow")

    cycles_num = total_span + t - 1
    if cycles_num > U64_MAX:
        raise MusicTheoryError.overflow("tihai cycles numerator overflow")
    cycles_spanned = cycles_num // t

    cycle_total = cycles_spanned * t
    if cycle_total > U64_MAX:
        raise MusicTheoryError.overflow("tihai cycle_total overflow")
    start_beat = (cycle_total - total_span) % t

    return TihaiPlan(
        total_span=total_span,
        cycles_spanned=cycles_spanned,
        start_beat=start_beat,
    )


def find_tihai_candidates(
    total_beats: int,
    max_cycles: int,
    max_gap: int,
    exact_sam_start_only: bool,
) -> list[tuple[int, int, TihaiPlan]]:
    """Enumerate valid ``(phrase_beats, gap_beats, TihaiPlan)`` candidates."""
    t = validate_int_range("total_beats", total_beats, 0, U64_MAX)
    cycles = validate_int_range("max_cycles", max_cycles, 0, U64_MAX)
    gap_limit = validate_int_range("max_gap", max_gap, 0, U64_MAX)
    if not isinstance(exact_sam_start_only, bool):
        raise MusicTheoryError.invalid_input(
            "exact_sam_start_only must be a bool"
        )

    if t == 0 or t > MAX_TALA_BEATS:
        raise MusicTheoryError.invalid_input(
            "total_beats must be in 1..=MAX_TALA_BEATS"
        )
    if cycles == 0 or cycles > 64:
        raise MusicTheoryError.invalid_input("max_cycles must be in 1..=64")
    if gap_limit > 128:
        raise MusicTheoryError.invalid_input("max_gap must be <= 128")

    max_span = min(t * cycles, MAX_TIHAI_BEATS)
    results: list[tuple[int, int, TihaiPlan]] = []
    max_phrase = max_span // 3

    for phrase in range(1, max_phrase + 1):
        for gap in range(0, gap_limit + 1):
            span = 3 * phrase + 2 * gap
            if span > max_span:
                break
            plan = tihai_solve(t, phrase, gap)
            if exact_sam_start_only and plan.start_beat != 0:
                continue
            if len(results) >= MAX_TIHAI_RESULTS:
                return results
            results.append((phrase, gap, plan))

    return results
