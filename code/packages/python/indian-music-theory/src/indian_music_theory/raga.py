"""Hindustani Thaats, Carnatic 72-Melakarta system, and canonical Ragas (`IND01`)."""

from __future__ import annotations

from dataclasses import dataclass
from enum import Enum

from indian_music_theory.error import (
    I8_MAX,
    I8_MIN,
    I32_MAX,
    I32_MIN,
    U8_MAX,
    MusicTheoryError,
    validate_int_range,
    validate_sequence,
)
from indian_music_theory.shruti import (
    RationalRatio,
    shruti_frequency_hz,
    shruti_ratio,
)

THAAT_COUNT: int = 10
"""Total number of Hindustani *Thaats* in the Bhatkhande system."""

MELAKARTA_COUNT: int = 72
"""Total number of Carnatic *Melakarta* parent ragas."""

CHAKRA_COUNT: int = 12
"""Total number of Carnatic *Chakras*."""


class Tradition(Enum):
    """Classical Indian music tradition."""

    HINDUSTANI = "Hindustani"
    CARNATIC = "Carnatic"


class Swara(Enum):
    """Twelve Hindustani *Swara* pitch categories."""

    SA = "Sa"
    KOMAL_RE = "KomalRe"
    SHUDDHA_RE = "ShuddhaRe"
    KOMAL_GA = "KomalGa"
    SHUDDHA_GA = "ShuddhaGa"
    SHUDDHA_MA = "ShuddhaMa"
    TIVRA_MA = "TivraMa"
    PA = "Pa"
    KOMAL_DHA = "KomalDha"
    SHUDDHA_DHA = "ShuddhaDha"
    KOMAL_NI = "KomalNi"
    SHUDDHA_NI = "ShuddhaNi"

    def symbol(self) -> str:
        """Return canonical Bhatkhande notation symbol."""
        return _SWARA_SYMBOLS[self]

    def default_shruti_index(self) -> int:
        """Return default 22-Shruti index (``0..21``) for this swara."""
        return _SWARA_DEFAULT_SHRUTI[self]


_SWARA_SYMBOLS: dict[Swara, str] = {
    Swara.SA: "S",
    Swara.KOMAL_RE: "r",
    Swara.SHUDDHA_RE: "R",
    Swara.KOMAL_GA: "g",
    Swara.SHUDDHA_GA: "G",
    Swara.SHUDDHA_MA: "M",
    Swara.TIVRA_MA: "M'",
    Swara.PA: "P",
    Swara.KOMAL_DHA: "d",
    Swara.SHUDDHA_DHA: "D",
    Swara.KOMAL_NI: "n",
    Swara.SHUDDHA_NI: "N",
}

_SWARA_DEFAULT_SHRUTI: dict[Swara, int] = {
    Swara.SA: 0,
    Swara.KOMAL_RE: 2,
    Swara.SHUDDHA_RE: 4,
    Swara.KOMAL_GA: 6,
    Swara.SHUDDHA_GA: 7,
    Swara.SHUDDHA_MA: 9,
    Swara.TIVRA_MA: 11,
    Swara.PA: 13,
    Swara.KOMAL_DHA: 15,
    Swara.SHUDDHA_DHA: 16,
    Swara.KOMAL_NI: 18,
    Swara.SHUDDHA_NI: 20,
}


class Thaat(Enum):
    """The 10 canonical Hindustani *Thaats*."""

    BILAWAL = "Bilawal"
    KALYAN = "Kalyan"
    KHAMAJ = "Khamaj"
    BHAIRAV = "Bhairav"
    POORVI = "Poorvi"
    MARWA = "Marwa"
    KAFI = "Kafi"
    ASAVARI = "Asavari"
    BHAIRAVI = "Bhairavi"
    TODI = "Todi"


@dataclass(frozen=True, slots=True)
class ThaatInfo:
    """Metadata and 7-swara scale definition for a Hindustani *Thaat*."""

    thaat: Thaat
    name: str
    swaras: tuple[Swara, ...]
    shruti_indices: tuple[int, ...]


THAAT_TABLE: tuple[ThaatInfo, ...] = (
    ThaatInfo(
        thaat=Thaat.BILAWAL,
        name="Bilawal",
        swaras=(
            Swara.SA,
            Swara.SHUDDHA_RE,
            Swara.SHUDDHA_GA,
            Swara.SHUDDHA_MA,
            Swara.PA,
            Swara.SHUDDHA_DHA,
            Swara.SHUDDHA_NI,
        ),
        shruti_indices=(0, 4, 7, 9, 13, 16, 20),
    ),
    ThaatInfo(
        thaat=Thaat.KALYAN,
        name="Kalyan",
        swaras=(
            Swara.SA,
            Swara.SHUDDHA_RE,
            Swara.SHUDDHA_GA,
            Swara.TIVRA_MA,
            Swara.PA,
            Swara.SHUDDHA_DHA,
            Swara.SHUDDHA_NI,
        ),
        shruti_indices=(0, 4, 7, 11, 13, 16, 20),
    ),
    ThaatInfo(
        thaat=Thaat.KHAMAJ,
        name="Khamaj",
        swaras=(
            Swara.SA,
            Swara.SHUDDHA_RE,
            Swara.SHUDDHA_GA,
            Swara.SHUDDHA_MA,
            Swara.PA,
            Swara.SHUDDHA_DHA,
            Swara.KOMAL_NI,
        ),
        shruti_indices=(0, 4, 7, 9, 13, 16, 18),
    ),
    ThaatInfo(
        thaat=Thaat.BHAIRAV,
        name="Bhairav",
        swaras=(
            Swara.SA,
            Swara.KOMAL_RE,
            Swara.SHUDDHA_GA,
            Swara.SHUDDHA_MA,
            Swara.PA,
            Swara.KOMAL_DHA,
            Swara.SHUDDHA_NI,
        ),
        shruti_indices=(0, 1, 7, 9, 13, 14, 20),
    ),
    ThaatInfo(
        thaat=Thaat.POORVI,
        name="Poorvi",
        swaras=(
            Swara.SA,
            Swara.KOMAL_RE,
            Swara.SHUDDHA_GA,
            Swara.TIVRA_MA,
            Swara.PA,
            Swara.KOMAL_DHA,
            Swara.SHUDDHA_NI,
        ),
        shruti_indices=(0, 2, 7, 11, 13, 15, 20),
    ),
    ThaatInfo(
        thaat=Thaat.MARWA,
        name="Marwa",
        swaras=(
            Swara.SA,
            Swara.KOMAL_RE,
            Swara.SHUDDHA_GA,
            Swara.TIVRA_MA,
            Swara.PA,
            Swara.SHUDDHA_DHA,
            Swara.SHUDDHA_NI,
        ),
        shruti_indices=(0, 2, 7, 11, 13, 16, 20),
    ),
    ThaatInfo(
        thaat=Thaat.KAFI,
        name="Kafi",
        swaras=(
            Swara.SA,
            Swara.SHUDDHA_RE,
            Swara.KOMAL_GA,
            Swara.SHUDDHA_MA,
            Swara.PA,
            Swara.SHUDDHA_DHA,
            Swara.KOMAL_NI,
        ),
        shruti_indices=(0, 3, 6, 9, 13, 16, 18),
    ),
    ThaatInfo(
        thaat=Thaat.ASAVARI,
        name="Asavari",
        swaras=(
            Swara.SA,
            Swara.SHUDDHA_RE,
            Swara.KOMAL_GA,
            Swara.SHUDDHA_MA,
            Swara.PA,
            Swara.KOMAL_DHA,
            Swara.KOMAL_NI,
        ),
        shruti_indices=(0, 4, 5, 9, 13, 14, 18),
    ),
    ThaatInfo(
        thaat=Thaat.BHAIRAVI,
        name="Bhairavi",
        swaras=(
            Swara.SA,
            Swara.KOMAL_RE,
            Swara.KOMAL_GA,
            Swara.SHUDDHA_MA,
            Swara.PA,
            Swara.KOMAL_DHA,
            Swara.KOMAL_NI,
        ),
        shruti_indices=(0, 2, 5, 9, 13, 15, 18),
    ),
    ThaatInfo(
        thaat=Thaat.TODI,
        name="Todi",
        swaras=(
            Swara.SA,
            Swara.KOMAL_RE,
            Swara.KOMAL_GA,
            Swara.TIVRA_MA,
            Swara.PA,
            Swara.KOMAL_DHA,
            Swara.SHUDDHA_NI,
        ),
        shruti_indices=(0, 1, 5, 12, 13, 14, 20),
    ),
)

_THAAT_BY_ENUM: dict[Thaat, ThaatInfo] = {
    info.thaat: info for info in THAAT_TABLE
}


def thaat_info(thaat: Thaat) -> ThaatInfo:
    """Look up a Hindustani *Thaat* definition."""
    if not isinstance(thaat, Thaat):
        raise MusicTheoryError.invalid_input("thaat must be a Thaat enum")
    return _THAAT_BY_ENUM[thaat]


CHAKRA_NAMES: tuple[str, ...] = (
    "Indu",
    "Netra",
    "Agni",
    "Veda",
    "Bana",
    "Rutu",
    "Rishi",
    "Vasu",
    "Brahma",
    "Disi",
    "Rudra",
    "Aditya",
)
"""12 Carnatic Melakarta *Chakra* names (6 Melakartas per Chakra)."""

MELAKARTA_NAMES: tuple[str, ...] = (
    "Kanakangi",
    "Ratnangi",
    "Ganamurti",
    "Vanaspati",
    "Manavati",
    "Tanarupi",
    "Senavati",
    "Hanumatodi",
    "Dhenuka",
    "Natakapriya",
    "Kokilapriya",
    "Rupavati",
    "Gayakapriya",
    "Vakulabharanam",
    "Mayamalavagowla",
    "Chakravakam",
    "Suryakantam",
    "Hatakambari",
    "Jhankaradhwani",
    "Natabhairavi",
    "Keeravani",
    "Kharaharapriya",
    "Gourimanohari",
    "Varunapriya",
    "Mararanjani",
    "Charukesi",
    "Sarasangi",
    "Harikambhoji",
    "Dheerasankarabharanam",
    "Naganandini",
    "Yagapriya",
    "Ragavardhani",
    "Gangeyabhushani",
    "Vagadheeswari",
    "Shulini",
    "Chalanata",
    "Salagam",
    "Jalarnavam",
    "Jhalavarali",
    "Navaneetam",
    "Pavani",
    "Raghupriya",
    "Gavambhodi",
    "Bhavapriya",
    "Shubhapantuvarali",
    "Shadvidamargini",
    "Suvarnangi",
    "Divyamani",
    "Dhavalambari",
    "Namanarayani",
    "Kamavardhani",
    "Ramapriya",
    "Gamanashrama",
    "Vishwambari",
    "Shamalangi",
    "Shanmukhapriya",
    "Simhendramadhyamam",
    "Hemavati",
    "Dharmavati",
    "Neetimati",
    "Kantamani",
    "Rishabhapriya",
    "Latangi",
    "Vachaspati",
    "Mechakalyani",
    "Chitrambari",
    "Sucharitra",
    "Jyotiswarupini",
    "Dhatuvardhani",
    "Nasikabhushani",
    "Kosalam",
    "Rasikapriya",
)
"""Canonical 72 Carnatic *Melakarta* names (``number - 1`` indexed)."""

_PURVANGA_PAIRS: tuple[tuple[int, int], ...] = (
    (1, 1),
    (1, 2),
    (1, 3),
    (2, 2),
    (2, 3),
    (3, 3),
)

_UTTARANGA_PAIRS: tuple[tuple[int, int], ...] = (
    (1, 1),
    (1, 2),
    (1, 3),
    (2, 2),
    (2, 3),
    (3, 3),
)


@dataclass(frozen=True, slots=True)
class MelakartaSwaras:
    """Swara variant indices ``(R, G, M, D, N)`` of a Carnatic *Melakarta*."""

    r: int
    g: int
    m: int
    d: int
    n: int

    def __post_init__(self) -> None:
        validate_int_range("r", self.r, 0, U8_MAX)
        validate_int_range("g", self.g, 0, U8_MAX)
        validate_int_range("m", self.m, 0, U8_MAX)
        validate_int_range("d", self.d, 0, U8_MAX)
        validate_int_range("n", self.n, 0, U8_MAX)

    def to_shruti_indices(self) -> tuple[int, ...]:
        """Map Carnatic swara variants ``(S, R, G, M, P, D, N)`` to Shruti indices."""
        r_idx = 2 if self.r == 1 else (4 if self.r == 2 else 6)
        g_idx = 4 if self.g == 1 else (6 if self.g == 2 else 7)
        m_idx = 9 if self.m == 1 else 11
        d_idx = 15 if self.d == 1 else (16 if self.d == 2 else 18)
        n_idx = 16 if self.n == 1 else (18 if self.n == 2 else 20)
        return (0, r_idx, g_idx, m_idx, 13, d_idx, n_idx)


@dataclass(frozen=True, slots=True)
class MelakartaInfo:
    """Full metadata for one of the 72 Carnatic *Melakarta* ragas."""

    number: int
    name: str
    chakra_index: int
    chakra_name: str
    swaras: MelakartaSwaras
    shruti_indices: tuple[int, ...]


def melakarta_swaras(number: int) -> MelakartaSwaras:
    """Algorithmically compute the swaras of Carnatic *Melakarta* ``1..=72``."""
    num = validate_int_range("number", number, 0, U8_MAX)
    if num == 0 or num > MELAKARTA_COUNT:
        raise MusicTheoryError.invalid_input(
            f"melakarta number must be in 1..={MELAKARTA_COUNT}, got {num}"
        )
    z = num - 1
    m = 1 if num <= 36 else 2
    p = (z % 36) // 6
    u = z % 6
    r, g = _PURVANGA_PAIRS[p]
    d, n = _UTTARANGA_PAIRS[u]
    return MelakartaSwaras(r=r, g=g, m=m, d=d, n=n)


def melakarta_info(number: int) -> MelakartaInfo:
    """Look up full metadata for Carnatic *Melakarta* ``number`` in ``1..=72``."""
    swaras = melakarta_swaras(number)
    idx = number - 1
    chakra_zero = idx // 6
    return MelakartaInfo(
        number=number,
        name=MELAKARTA_NAMES[idx],
        chakra_index=chakra_zero + 1,
        chakra_name=CHAKRA_NAMES[chakra_zero],
        swaras=swaras,
        shruti_indices=swaras.to_shruti_indices(),
    )


@dataclass(frozen=True, slots=True)
class SwaraStep:
    """One step in a raga's *Aroha*, *Avaroha*, or *Pakad* with Shruti index."""

    swara: Swara
    shruti_index: int
    octave_offset: int = 0

    def __post_init__(self) -> None:
        if not isinstance(self.swara, Swara):
            raise MusicTheoryError.invalid_input("swara must be a Swara enum")
        validate_int_range("shruti_index", self.shruti_index, 0, U8_MAX)
        validate_int_range("octave_offset", self.octave_offset, I8_MIN, I8_MAX)

    def ratio(self) -> RationalRatio:
        """Resolve exact rational ratio in ``[1/1, 2/1)`` for this step's Shruti."""
        return shruti_ratio(self.shruti_index)

    def frequency_hz(self, sa_hz: float, base_octave: int = 0) -> float:
        """Resolve frequency in Hertz relative to ``sa_hz``."""
        base_oct = validate_int_range(
            "base_octave", base_octave, I32_MIN, I32_MAX
        )
        total_octave = base_oct + self.octave_offset
        if total_octave < I32_MIN or total_octave > I32_MAX:
            raise MusicTheoryError.overflow("octave offset overflow")
        return shruti_frequency_hz(self.shruti_index, sa_hz, total_octave)


class RagaId(Enum):
    """Identifiers for canonical Hindustani and Carnatic ragas."""

    YAMAN = "Yaman"
    BHAIRAV = "Bhairav"
    BHAIRAVI = "Bhairavi"
    BHIMPALASI = "Bhimpalasi"
    DARBARI_KANADA = "DarbariKanada"
    MALKAUNS = "Malkauns"
    BAGESHRI = "Bageshri"
    KHAMAJ = "Khamaj"
    TODI = "Todi"
    KALYANI = "Kalyani"
    SHANKARABHARANAM = "Shankarabharanam"
    KHARAHARAPRIYA = "Kharaharapriya"
    MAYAMALAVAGOWLA = "Mayamalavagowla"
    MOHANAM = "Mohanam"
    HAMSADHWANI = "Hamsadhwani"
    DESH = "Desh"
    BHOOPALI = "Bhoopali"


@dataclass(frozen=True, slots=True)
class Raga:
    """Canonical Raga definition with *Aroha*, *Avaroha*, *Vadi*, *Samvadi*, *Pakad*."""

    id: RagaId
    name: str
    tradition: Tradition
    thaat: Thaat | None
    melakarta: int | None
    aroha: tuple[SwaraStep, ...]
    avaroha: tuple[SwaraStep, ...]
    vadi: Swara
    samvadi: Swara
    pakad: tuple[SwaraStep, ...]
    praahara: str

    def __post_init__(self) -> None:
        if not isinstance(self.id, RagaId):
            raise MusicTheoryError.invalid_input("id must be a RagaId enum")
        if not isinstance(self.name, str):
            raise MusicTheoryError.invalid_input("name must be a str")
        if not isinstance(self.tradition, Tradition):
            raise MusicTheoryError.invalid_input("tradition must be a Tradition enum")
        if self.thaat is not None and not isinstance(self.thaat, Thaat):
            raise MusicTheoryError.invalid_input("thaat must be a Thaat or None")
        if self.melakarta is not None:
            validate_int_range("melakarta", self.melakarta, 1, MELAKARTA_COUNT)
        if not isinstance(self.vadi, Swara) or not isinstance(self.samvadi, Swara):
            raise MusicTheoryError.invalid_input("vadi/samvadi must be Swara enums")
        if not isinstance(self.praahara, str):
            raise MusicTheoryError.invalid_input("praahara must be a str")
        for attr in ("aroha", "avaroha", "pakad"):
            raw = validate_sequence(attr, getattr(self, attr), max_len=128)
            steps: list[SwaraStep] = []
            for s in raw:
                if not isinstance(s, SwaraStep):
                    raise MusicTheoryError.invalid_input(
                        f"all {attr} entries must be SwaraStep instances"
                    )
                steps.append(s)
            object.__setattr__(self, attr, tuple(steps))

    def aroha_frequencies_hz(self, sa_hz: float) -> list[float]:
        """Compute frequencies in Hz for every step of the *Aroha*."""
        return [step.frequency_hz(sa_hz, 0) for step in self.aroha]

    def avaroha_frequencies_hz(self, sa_hz: float) -> list[float]:
        """Compute frequencies in Hz for every step of the *Avaroha*."""
        return [step.frequency_hz(sa_hz, 0) for step in self.avaroha]


_YAMAN_AROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SHUDDHA_NI, 20, -1),
    SwaraStep(Swara.SHUDDHA_RE, 4, 0),
    SwaraStep(Swara.SHUDDHA_GA, 7, 0),
    SwaraStep(Swara.TIVRA_MA, 11, 0),
    SwaraStep(Swara.SHUDDHA_DHA, 16, 0),
    SwaraStep(Swara.SHUDDHA_NI, 20, 0),
    SwaraStep(Swara.SA, 0, 1),
)
_YAMAN_AVAROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 1),
    SwaraStep(Swara.SHUDDHA_NI, 20, 0),
    SwaraStep(Swara.SHUDDHA_DHA, 16, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.TIVRA_MA, 11, 0),
    SwaraStep(Swara.SHUDDHA_GA, 7, 0),
    SwaraStep(Swara.SHUDDHA_RE, 4, 0),
    SwaraStep(Swara.SA, 0, 0),
)
_YAMAN_PAKAD: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SHUDDHA_NI, 20, -1),
    SwaraStep(Swara.SHUDDHA_RE, 4, 0),
    SwaraStep(Swara.SHUDDHA_GA, 7, 0),
    SwaraStep(Swara.SHUDDHA_RE, 4, 0),
    SwaraStep(Swara.SA, 0, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.TIVRA_MA, 11, 0),
    SwaraStep(Swara.SHUDDHA_GA, 7, 0),
    SwaraStep(Swara.SHUDDHA_RE, 4, 0),
    SwaraStep(Swara.SA, 0, 0),
)

_BHAIRAV_AROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 0),
    SwaraStep(Swara.KOMAL_RE, 1, 0),
    SwaraStep(Swara.SHUDDHA_GA, 7, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.KOMAL_DHA, 14, 0),
    SwaraStep(Swara.SHUDDHA_NI, 20, 0),
    SwaraStep(Swara.SA, 0, 1),
)
_BHAIRAV_AVAROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 1),
    SwaraStep(Swara.SHUDDHA_NI, 20, 0),
    SwaraStep(Swara.KOMAL_DHA, 14, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.SHUDDHA_GA, 7, 0),
    SwaraStep(Swara.KOMAL_RE, 1, 0),
    SwaraStep(Swara.SA, 0, 0),
)
_BHAIRAV_PAKAD: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SHUDDHA_GA, 7, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.KOMAL_DHA, 14, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.SHUDDHA_GA, 7, 0),
    SwaraStep(Swara.KOMAL_RE, 1, 0),
    SwaraStep(Swara.SA, 0, 0),
)

_BHAIRAVI_AROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 0),
    SwaraStep(Swara.KOMAL_RE, 2, 0),
    SwaraStep(Swara.KOMAL_GA, 5, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.KOMAL_DHA, 15, 0),
    SwaraStep(Swara.KOMAL_NI, 18, 0),
    SwaraStep(Swara.SA, 0, 1),
)
_BHAIRAVI_AVAROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 1),
    SwaraStep(Swara.KOMAL_NI, 18, 0),
    SwaraStep(Swara.KOMAL_DHA, 15, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.KOMAL_GA, 5, 0),
    SwaraStep(Swara.KOMAL_RE, 2, 0),
    SwaraStep(Swara.SA, 0, 0),
)
_BHAIRAVI_PAKAD: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.KOMAL_GA, 5, 0),
    SwaraStep(Swara.KOMAL_RE, 2, 0),
    SwaraStep(Swara.SA, 0, 0),
    SwaraStep(Swara.KOMAL_DHA, 15, -1),
    SwaraStep(Swara.KOMAL_NI, 18, -1),
    SwaraStep(Swara.SA, 0, 0),
)

_BHIMPALASI_AROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.KOMAL_NI, 18, -1),
    SwaraStep(Swara.SA, 0, 0),
    SwaraStep(Swara.KOMAL_GA, 6, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.KOMAL_NI, 18, 0),
    SwaraStep(Swara.SA, 0, 1),
)
_BHIMPALASI_AVAROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 1),
    SwaraStep(Swara.KOMAL_NI, 18, 0),
    SwaraStep(Swara.SHUDDHA_DHA, 16, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.KOMAL_GA, 6, 0),
    SwaraStep(Swara.SHUDDHA_RE, 3, 0),
    SwaraStep(Swara.SA, 0, 0),
)
_BHIMPALASI_PAKAD: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.KOMAL_NI, 18, -1),
    SwaraStep(Swara.SA, 0, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.KOMAL_GA, 6, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.KOMAL_GA, 6, 0),
    SwaraStep(Swara.SHUDDHA_RE, 3, 0),
    SwaraStep(Swara.SA, 0, 0),
)

_DARBARI_AROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 0),
    SwaraStep(Swara.SHUDDHA_RE, 4, 0),
    SwaraStep(Swara.KOMAL_GA, 5, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.KOMAL_DHA, 14, 0),
    SwaraStep(Swara.KOMAL_NI, 18, 0),
    SwaraStep(Swara.SA, 0, 1),
)
_DARBARI_AVAROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 1),
    SwaraStep(Swara.KOMAL_DHA, 14, 0),
    SwaraStep(Swara.KOMAL_NI, 18, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.KOMAL_GA, 5, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.SHUDDHA_RE, 4, 0),
    SwaraStep(Swara.SA, 0, 0),
)
_DARBARI_PAKAD: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.KOMAL_GA, 5, 0),
    SwaraStep(Swara.SHUDDHA_RE, 4, 0),
    SwaraStep(Swara.SA, 0, 0),
    SwaraStep(Swara.KOMAL_DHA, 14, -1),
    SwaraStep(Swara.KOMAL_NI, 18, -1),
    SwaraStep(Swara.SA, 0, 0),
)

_MALKAUNS_AROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 0),
    SwaraStep(Swara.KOMAL_GA, 5, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.KOMAL_DHA, 15, 0),
    SwaraStep(Swara.KOMAL_NI, 18, 0),
    SwaraStep(Swara.SA, 0, 1),
)
_MALKAUNS_AVAROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 1),
    SwaraStep(Swara.KOMAL_NI, 18, 0),
    SwaraStep(Swara.KOMAL_DHA, 15, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.KOMAL_GA, 5, 0),
    SwaraStep(Swara.SA, 0, 0),
)
_MALKAUNS_PAKAD: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.KOMAL_GA, 5, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.KOMAL_DHA, 15, 0),
    SwaraStep(Swara.KOMAL_NI, 18, 0),
    SwaraStep(Swara.KOMAL_DHA, 15, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.KOMAL_GA, 5, 0),
    SwaraStep(Swara.SA, 0, 0),
)

_BAGESHRI_AROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.KOMAL_NI, 18, -1),
    SwaraStep(Swara.SA, 0, 0),
    SwaraStep(Swara.KOMAL_GA, 6, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.SHUDDHA_DHA, 16, 0),
    SwaraStep(Swara.KOMAL_NI, 18, 0),
    SwaraStep(Swara.SA, 0, 1),
)
_BAGESHRI_AVAROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 1),
    SwaraStep(Swara.KOMAL_NI, 18, 0),
    SwaraStep(Swara.SHUDDHA_DHA, 16, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.SHUDDHA_DHA, 16, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.KOMAL_GA, 6, 0),
    SwaraStep(Swara.SHUDDHA_RE, 3, 0),
    SwaraStep(Swara.SA, 0, 0),
)
_BAGESHRI_PAKAD: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SHUDDHA_DHA, 16, 0),
    SwaraStep(Swara.KOMAL_NI, 18, 0),
    SwaraStep(Swara.SA, 0, 1),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.SHUDDHA_DHA, 16, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.KOMAL_GA, 6, 0),
    SwaraStep(Swara.SHUDDHA_RE, 3, 0),
    SwaraStep(Swara.SA, 0, 0),
)

_KHAMAJ_AROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 0),
    SwaraStep(Swara.SHUDDHA_GA, 7, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.SHUDDHA_DHA, 16, 0),
    SwaraStep(Swara.SHUDDHA_NI, 20, 0),
    SwaraStep(Swara.SA, 0, 1),
)
_KHAMAJ_AVAROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 1),
    SwaraStep(Swara.KOMAL_NI, 18, 0),
    SwaraStep(Swara.SHUDDHA_DHA, 16, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.SHUDDHA_GA, 7, 0),
    SwaraStep(Swara.SHUDDHA_RE, 4, 0),
    SwaraStep(Swara.SA, 0, 0),
)
_KHAMAJ_PAKAD: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SHUDDHA_GA, 7, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.SHUDDHA_DHA, 16, 0),
    SwaraStep(Swara.KOMAL_NI, 18, 0),
    SwaraStep(Swara.SHUDDHA_DHA, 16, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.SHUDDHA_GA, 7, 0),
)

_TODI_AROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 0),
    SwaraStep(Swara.KOMAL_RE, 1, 0),
    SwaraStep(Swara.KOMAL_GA, 5, 0),
    SwaraStep(Swara.TIVRA_MA, 12, 0),
    SwaraStep(Swara.KOMAL_DHA, 14, 0),
    SwaraStep(Swara.SHUDDHA_NI, 20, 0),
    SwaraStep(Swara.SA, 0, 1),
)
_TODI_AVAROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 1),
    SwaraStep(Swara.SHUDDHA_NI, 20, 0),
    SwaraStep(Swara.KOMAL_DHA, 14, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.TIVRA_MA, 12, 0),
    SwaraStep(Swara.KOMAL_GA, 5, 0),
    SwaraStep(Swara.KOMAL_RE, 1, 0),
    SwaraStep(Swara.SA, 0, 0),
)
_TODI_PAKAD: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.KOMAL_DHA, 14, -1),
    SwaraStep(Swara.SHUDDHA_NI, 20, -1),
    SwaraStep(Swara.SA, 0, 0),
    SwaraStep(Swara.KOMAL_RE, 1, 0),
    SwaraStep(Swara.KOMAL_GA, 5, 0),
    SwaraStep(Swara.KOMAL_RE, 1, 0),
    SwaraStep(Swara.SA, 0, 0),
)

_KALYANI_AROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 0),
    SwaraStep(Swara.SHUDDHA_RE, 4, 0),
    SwaraStep(Swara.SHUDDHA_GA, 7, 0),
    SwaraStep(Swara.TIVRA_MA, 11, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.SHUDDHA_DHA, 16, 0),
    SwaraStep(Swara.SHUDDHA_NI, 20, 0),
    SwaraStep(Swara.SA, 0, 1),
)
_KALYANI_PAKAD: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SHUDDHA_GA, 7, 0),
    SwaraStep(Swara.TIVRA_MA, 11, 0),
    SwaraStep(Swara.SHUDDHA_DHA, 16, 0),
    SwaraStep(Swara.SHUDDHA_NI, 20, 0),
    SwaraStep(Swara.SA, 0, 1),
)

_SHANKARABHARANAM_AROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 0),
    SwaraStep(Swara.SHUDDHA_RE, 4, 0),
    SwaraStep(Swara.SHUDDHA_GA, 7, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.SHUDDHA_DHA, 16, 0),
    SwaraStep(Swara.SHUDDHA_NI, 20, 0),
    SwaraStep(Swara.SA, 0, 1),
)
_SHANKARABHARANAM_AVAROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 1),
    SwaraStep(Swara.SHUDDHA_NI, 20, 0),
    SwaraStep(Swara.SHUDDHA_DHA, 16, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.SHUDDHA_GA, 7, 0),
    SwaraStep(Swara.SHUDDHA_RE, 4, 0),
    SwaraStep(Swara.SA, 0, 0),
)

_KHARAHARAPRIYA_AROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 0),
    SwaraStep(Swara.SHUDDHA_RE, 4, 0),
    SwaraStep(Swara.KOMAL_GA, 6, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.SHUDDHA_DHA, 16, 0),
    SwaraStep(Swara.KOMAL_NI, 18, 0),
    SwaraStep(Swara.SA, 0, 1),
)
_KHARAHARAPRIYA_AVAROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 1),
    SwaraStep(Swara.KOMAL_NI, 18, 0),
    SwaraStep(Swara.SHUDDHA_DHA, 16, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.KOMAL_GA, 6, 0),
    SwaraStep(Swara.SHUDDHA_RE, 4, 0),
    SwaraStep(Swara.SA, 0, 0),
)

_MAYAMALAVAGOWLA_AROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 0),
    SwaraStep(Swara.KOMAL_RE, 2, 0),
    SwaraStep(Swara.SHUDDHA_GA, 7, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.KOMAL_DHA, 15, 0),
    SwaraStep(Swara.SHUDDHA_NI, 20, 0),
    SwaraStep(Swara.SA, 0, 1),
)
_MAYAMALAVAGOWLA_AVAROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 1),
    SwaraStep(Swara.SHUDDHA_NI, 20, 0),
    SwaraStep(Swara.KOMAL_DHA, 15, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.SHUDDHA_GA, 7, 0),
    SwaraStep(Swara.KOMAL_RE, 2, 0),
    SwaraStep(Swara.SA, 0, 0),
)

_MOHANAM_AROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 0),
    SwaraStep(Swara.SHUDDHA_RE, 4, 0),
    SwaraStep(Swara.SHUDDHA_GA, 7, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.SHUDDHA_DHA, 16, 0),
    SwaraStep(Swara.SA, 0, 1),
)
_MOHANAM_AVAROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 1),
    SwaraStep(Swara.SHUDDHA_DHA, 16, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.SHUDDHA_GA, 7, 0),
    SwaraStep(Swara.SHUDDHA_RE, 4, 0),
    SwaraStep(Swara.SA, 0, 0),
)

_HAMSADHWANI_AROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 0),
    SwaraStep(Swara.SHUDDHA_RE, 4, 0),
    SwaraStep(Swara.SHUDDHA_GA, 7, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.SHUDDHA_NI, 20, 0),
    SwaraStep(Swara.SA, 0, 1),
)
_HAMSADHWANI_AVAROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 1),
    SwaraStep(Swara.SHUDDHA_NI, 20, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.SHUDDHA_GA, 7, 0),
    SwaraStep(Swara.SHUDDHA_RE, 4, 0),
    SwaraStep(Swara.SA, 0, 0),
)

_DESH_AROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 0),
    SwaraStep(Swara.SHUDDHA_RE, 4, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.SHUDDHA_NI, 20, 0),
    SwaraStep(Swara.SA, 0, 1),
)
_DESH_AVAROHA: tuple[SwaraStep, ...] = (
    SwaraStep(Swara.SA, 0, 1),
    SwaraStep(Swara.KOMAL_NI, 18, 0),
    SwaraStep(Swara.SHUDDHA_DHA, 16, 0),
    SwaraStep(Swara.PA, 13, 0),
    SwaraStep(Swara.SHUDDHA_MA, 9, 0),
    SwaraStep(Swara.SHUDDHA_GA, 7, 0),
    SwaraStep(Swara.SHUDDHA_RE, 4, 0),
    SwaraStep(Swara.SA, 0, 0),
)

CANONICAL_RAGAS: tuple[Raga, ...] = (
    Raga(
        id=RagaId.YAMAN,
        name="Yaman",
        tradition=Tradition.HINDUSTANI,
        thaat=Thaat.KALYAN,
        melakarta=65,
        aroha=_YAMAN_AROHA,
        avaroha=_YAMAN_AVAROHA,
        vadi=Swara.SHUDDHA_GA,
        samvadi=Swara.SHUDDHA_NI,
        pakad=_YAMAN_PAKAD,
        praahara="First Prahar of Night (6 PM - 9 PM)",
    ),
    Raga(
        id=RagaId.BHAIRAV,
        name="Bhairav",
        tradition=Tradition.HINDUSTANI,
        thaat=Thaat.BHAIRAV,
        melakarta=15,
        aroha=_BHAIRAV_AROHA,
        avaroha=_BHAIRAV_AVAROHA,
        vadi=Swara.KOMAL_DHA,
        samvadi=Swara.KOMAL_RE,
        pakad=_BHAIRAV_PAKAD,
        praahara="Early Morning (6 AM - 9 AM)",
    ),
    Raga(
        id=RagaId.BHAIRAVI,
        name="Bhairavi",
        tradition=Tradition.HINDUSTANI,
        thaat=Thaat.BHAIRAVI,
        melakarta=8,
        aroha=_BHAIRAVI_AROHA,
        avaroha=_BHAIRAVI_AVAROHA,
        vadi=Swara.SHUDDHA_MA,
        samvadi=Swara.SA,
        pakad=_BHAIRAVI_PAKAD,
        praahara="Morning / Concluding Raga",
    ),
    Raga(
        id=RagaId.BHIMPALASI,
        name="Bhimpalasi",
        tradition=Tradition.HINDUSTANI,
        thaat=Thaat.KAFI,
        melakarta=22,
        aroha=_BHIMPALASI_AROHA,
        avaroha=_BHIMPALASI_AVAROHA,
        vadi=Swara.SHUDDHA_MA,
        samvadi=Swara.SA,
        pakad=_BHIMPALASI_PAKAD,
        praahara="Afternoon (12 PM - 3 PM)",
    ),
    Raga(
        id=RagaId.DARBARI_KANADA,
        name="Darbari Kanada",
        tradition=Tradition.HINDUSTANI,
        thaat=Thaat.ASAVARI,
        melakarta=20,
        aroha=_DARBARI_AROHA,
        avaroha=_DARBARI_AVAROHA,
        vadi=Swara.SHUDDHA_RE,
        samvadi=Swara.PA,
        pakad=_DARBARI_PAKAD,
        praahara="Midnight (12 AM - 3 AM)",
    ),
    Raga(
        id=RagaId.MALKAUNS,
        name="Malkauns",
        tradition=Tradition.HINDUSTANI,
        thaat=Thaat.BHAIRAVI,
        melakarta=None,
        aroha=_MALKAUNS_AROHA,
        avaroha=_MALKAUNS_AVAROHA,
        vadi=Swara.SHUDDHA_MA,
        samvadi=Swara.SA,
        pakad=_MALKAUNS_PAKAD,
        praahara="Late Night (12 AM - 3 AM)",
    ),
    Raga(
        id=RagaId.BAGESHRI,
        name="Bageshri",
        tradition=Tradition.HINDUSTANI,
        thaat=Thaat.KAFI,
        melakarta=22,
        aroha=_BAGESHRI_AROHA,
        avaroha=_BAGESHRI_AVAROHA,
        vadi=Swara.SHUDDHA_MA,
        samvadi=Swara.SA,
        pakad=_BAGESHRI_PAKAD,
        praahara="Second Prahar of Night (9 PM - 12 AM)",
    ),
    Raga(
        id=RagaId.KHAMAJ,
        name="Khamaj",
        tradition=Tradition.HINDUSTANI,
        thaat=Thaat.KHAMAJ,
        melakarta=28,
        aroha=_KHAMAJ_AROHA,
        avaroha=_KHAMAJ_AVAROHA,
        vadi=Swara.SHUDDHA_GA,
        samvadi=Swara.SHUDDHA_NI,
        pakad=_KHAMAJ_PAKAD,
        praahara="Second Prahar of Night (9 PM - 12 AM)",
    ),
    Raga(
        id=RagaId.TODI,
        name="Todi",
        tradition=Tradition.HINDUSTANI,
        thaat=Thaat.TODI,
        melakarta=45,
        aroha=_TODI_AROHA,
        avaroha=_TODI_AVAROHA,
        vadi=Swara.KOMAL_DHA,
        samvadi=Swara.KOMAL_GA,
        pakad=_TODI_PAKAD,
        praahara="Late Morning (9 AM - 12 PM)",
    ),
    Raga(
        id=RagaId.KALYANI,
        name="Kalyani",
        tradition=Tradition.CARNATIC,
        thaat=Thaat.KALYAN,
        melakarta=65,
        aroha=_KALYANI_AROHA,
        avaroha=_YAMAN_AVAROHA,
        vadi=Swara.SHUDDHA_GA,
        samvadi=Swara.SHUDDHA_NI,
        pakad=_KALYANI_PAKAD,
        praahara="Evening",
    ),
    Raga(
        id=RagaId.SHANKARABHARANAM,
        name="Shankarabharanam",
        tradition=Tradition.CARNATIC,
        thaat=Thaat.BILAWAL,
        melakarta=29,
        aroha=_SHANKARABHARANAM_AROHA,
        avaroha=_SHANKARABHARANAM_AVAROHA,
        vadi=Swara.SHUDDHA_GA,
        samvadi=Swara.SHUDDHA_NI,
        pakad=_SHANKARABHARANAM_AROHA,
        praahara="Anytime",
    ),
    Raga(
        id=RagaId.KHARAHARAPRIYA,
        name="Kharaharapriya",
        tradition=Tradition.CARNATIC,
        thaat=Thaat.KAFI,
        melakarta=22,
        aroha=_KHARAHARAPRIYA_AROHA,
        avaroha=_KHARAHARAPRIYA_AVAROHA,
        vadi=Swara.SHUDDHA_RE,
        samvadi=Swara.PA,
        pakad=_KHARAHARAPRIYA_AROHA,
        praahara="Anytime",
    ),
    Raga(
        id=RagaId.MAYAMALAVAGOWLA,
        name="Mayamalavagowla",
        tradition=Tradition.CARNATIC,
        thaat=Thaat.BHAIRAV,
        melakarta=15,
        aroha=_MAYAMALAVAGOWLA_AROHA,
        avaroha=_MAYAMALAVAGOWLA_AVAROHA,
        vadi=Swara.KOMAL_RE,
        samvadi=Swara.KOMAL_DHA,
        pakad=_MAYAMALAVAGOWLA_AROHA,
        praahara="Dawn / Pedagogical",
    ),
    Raga(
        id=RagaId.MOHANAM,
        name="Mohanam",
        tradition=Tradition.CARNATIC,
        thaat=Thaat.BILAWAL,
        melakarta=28,
        aroha=_MOHANAM_AROHA,
        avaroha=_MOHANAM_AVAROHA,
        vadi=Swara.SHUDDHA_GA,
        samvadi=Swara.SHUDDHA_DHA,
        pakad=_MOHANAM_AROHA,
        praahara="Evening",
    ),
    Raga(
        id=RagaId.HAMSADHWANI,
        name="Hamsadhwani",
        tradition=Tradition.CARNATIC,
        thaat=Thaat.BILAWAL,
        melakarta=29,
        aroha=_HAMSADHWANI_AROHA,
        avaroha=_HAMSADHWANI_AVAROHA,
        vadi=Swara.SHUDDHA_GA,
        samvadi=Swara.SHUDDHA_NI,
        pakad=_HAMSADHWANI_AROHA,
        praahara="Evening / Invocation",
    ),
    Raga(
        id=RagaId.DESH,
        name="Desh",
        tradition=Tradition.HINDUSTANI,
        thaat=Thaat.KHAMAJ,
        melakarta=28,
        aroha=_DESH_AROHA,
        avaroha=_DESH_AVAROHA,
        vadi=Swara.SHUDDHA_RE,
        samvadi=Swara.PA,
        pakad=_DESH_AVAROHA,
        praahara="Second Prahar of Night (9 PM - 12 AM)",
    ),
    Raga(
        id=RagaId.BHOOPALI,
        name="Bhoopali",
        tradition=Tradition.HINDUSTANI,
        thaat=Thaat.KALYAN,
        melakarta=65,
        aroha=_MOHANAM_AROHA,
        avaroha=_MOHANAM_AVAROHA,
        vadi=Swara.SHUDDHA_GA,
        samvadi=Swara.SHUDDHA_DHA,
        pakad=_MOHANAM_AVAROHA,
        praahara="First Prahar of Night (6 PM - 9 PM)",
    ),
)

_RAGA_BY_ID: dict[RagaId, Raga] = {raga.id: raga for raga in CANONICAL_RAGAS}


def get_raga(raga_id: RagaId) -> Raga:
    """Retrieve a canonical raga by ``RagaId``."""
    if not isinstance(raga_id, RagaId):
        raise MusicTheoryError.invalid_input("raga_id must be a RagaId enum")
    return _RAGA_BY_ID[raga_id]


def find_raga_by_name(name: str) -> Raga:
    """Find a canonical raga by ASCII case-insensitive name (bounded, no regex)."""
    if not isinstance(name, str):
        raise MusicTheoryError.invalid_input("raga name must be a str")
    trimmed = name.strip()
    if not trimmed or len(trimmed) > 128 or len(trimmed.encode("utf-8")) > 128:
        raise MusicTheoryError.invalid_input("raga name must be 1..=128 bytes")
    if trimmed.isascii():
        folded = trimmed.lower()
        for raga in CANONICAL_RAGAS:
            if raga.name.lower() == folded:
                return raga
    raise MusicTheoryError.invalid_input(f"unknown canonical raga '{trimmed}'")
