"""Western scale/mode snap and self-contained 22-Shruti / Raga microtonal
lock (``AUD09``, ``IND01``).

Provides self-contained 22-Shruti just-intonation rational tables, 10
Hindustani *Thaats*, 72 Carnatic *Melakartas*, and 17 canonical *Ragas*
(*Aroha*/*Avaroha*) without external dependencies, supporting both 12-TET MIDI
snapping and MPE microtonal Shruti mode. Snapping is strictly idempotent.
"""

from __future__ import annotations

import math
from collections.abc import Sequence
from dataclasses import dataclass
from enum import Enum
from typing import ClassVar

from audio_midi_editing.budget import WorkBudget, resolve_work_budget
from audio_midi_editing.error import (
    DEFAULT_MPE_BEND_RANGE_SEMITONES,
    ELEMENT_BYTES_NOTE,
    MAX_MPE_BEND_RANGE_SEMITONES,
    MidiEditError,
    canonicalize_f64,
    rust_round,
    validate_data7,
    validate_int_no_bool,
    validate_sequence_bounds,
)
from audio_midi_editing.note import PianoRollNote, validate_note_slice

SHRUTI_COUNT: int = 22
MIN_SA_HZ: float = 20.0
MAX_SA_HZ: float = 2_000.0
DEFAULT_SA_HZ: float = 261.625_565_300_598_6

# Canonical 22-Shruti rational pitch ratios (num, den) relative to Sa = 1/1.
SHRUTI_RATIOS: tuple[tuple[int, int], ...] = (
    (1, 1),      # 0: Sa
    (256, 243),  # 1: r1
    (16, 15),    # 2: r2
    (10, 9),     # 3: R1
    (9, 8),      # 4: R2
    (32, 27),    # 5: g1
    (6, 5),      # 6: g2
    (5, 4),      # 7: G1
    (81, 64),    # 8: G2
    (4, 3),      # 9: M1
    (27, 20),    # 10: M2
    (45, 32),    # 11: m1
    (729, 512),  # 12: m2
    (3, 2),      # 13: Pa
    (128, 81),   # 14: d1
    (8, 5),      # 15: d2
    (5, 3),      # 16: D1
    (27, 16),    # 17: D2
    (16, 9),     # 18: n1
    (9, 5),      # 19: n2
    (15, 8),     # 20: N1
    (243, 128),  # 21: N2
)

SHRUTI_TO_12TET: tuple[int, ...] = (
    0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 8, 8, 9, 9, 10, 10, 11, 11
)


def shruti_cents(index: int) -> float:
    """Return exact just-intonation cent offset for Shruti ``index`` in ``0..22``."""
    idx = validate_int_no_bool("shruti_index", index)
    if idx < 0 or idx >= SHRUTI_COUNT:
        raise MidiEditError.invalid_parameter(
            "shruti_index", f"shruti index {idx} out of 0..{SHRUTI_COUNT}"
        )
    num, den = SHRUTI_RATIOS[idx]
    return 1200.0 * math.log2(float(num) / float(den))


def validate_sa_hz(sa_hz: float) -> float:
    """Validate tonic *Sa* reference frequency in ``[20.0, 2000.0]`` Hz."""
    c = canonicalize_f64("sa_hz", sa_hz)
    if c < MIN_SA_HZ or c > MAX_SA_HZ:
        raise MidiEditError.invalid_parameter(
            "sa_hz", f"sa_hz {c} out of [{MIN_SA_HZ}, {MAX_SA_HZ}]"
        )
    return c


class WesternScale(Enum):
    """Canonical Western 12-TET scales and modes."""

    MAJOR = (0, 2, 4, 5, 7, 9, 11)
    NATURAL_MINOR = (0, 2, 3, 5, 7, 8, 10)
    HARMONIC_MINOR = (0, 2, 3, 5, 7, 8, 11)
    MELODIC_MINOR = (0, 2, 3, 5, 7, 9, 11)
    DORIAN = (0, 2, 3, 5, 7, 9, 10)
    PHRYGIAN = (0, 1, 3, 5, 7, 8, 10)
    LYDIAN = (0, 2, 4, 6, 7, 9, 11)
    MIXOLYDIAN = (0, 2, 4, 5, 7, 9, 10)
    LOCRIAN = (0, 1, 3, 5, 6, 8, 10)
    PENTATONIC_MAJOR = (0, 2, 4, 7, 9)
    PENTATONIC_MINOR = (0, 3, 5, 7, 10)
    BLUES = (0, 3, 5, 6, 7, 10)
    WHOLE_TONE = (0, 2, 4, 6, 8, 10)
    CHROMATIC = (0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11)

    Major = MAJOR
    NaturalMinor = NATURAL_MINOR
    HarmonicMinor = HARMONIC_MINOR
    MelodicMinor = MELODIC_MINOR
    Dorian = DORIAN
    Phrygian = PHRYGIAN
    Lydian = LYDIAN
    Mixolydian = MIXOLYDIAN
    Locrian = LOCRIAN
    PentatonicMajor = PENTATONIC_MAJOR
    PentatonicMinor = PENTATONIC_MINOR
    Blues = BLUES
    WholeTone = WHOLE_TONE
    Chromatic = CHROMATIC

    def semitones(self) -> tuple[int, ...]:
        """Pitch-class semitone offsets in ``0..12`` relative to root."""
        return self.value


class RagaDirection(Enum):
    """Which Raga swara set to enforce when snapping to a Raga."""

    ASCENDING = "Ascending"
    DESCENDING = "Descending"
    BOTH = "Both"

    Ascending = "Ascending"
    Descending = "Descending"
    Both = "Both"


class Thaat(Enum):
    """The 10 canonical Hindustani *Thaats*."""

    BILAWAL = (0, 4, 7, 9, 13, 16, 20)
    KALYAN = (0, 4, 7, 11, 13, 16, 20)
    KHAMAJ = (0, 4, 7, 9, 13, 16, 18)
    BHAIRAV = (0, 1, 7, 9, 13, 14, 20)
    POORVI = (0, 2, 7, 11, 13, 15, 20)
    MARWA = (0, 2, 7, 11, 13, 16, 20)
    KAFI = (0, 3, 6, 9, 13, 16, 18)
    ASAVARI = (0, 4, 5, 9, 13, 14, 18)
    BHAIRAVI = (0, 2, 5, 9, 13, 15, 18)
    TODI = (0, 1, 5, 12, 13, 14, 20)

    Bilawal = BILAWAL
    Kalyan = KALYAN
    Khamaj = KHAMAJ
    Bhairav = BHAIRAV
    Poorvi = POORVI
    Marwa = MARWA
    Kafi = KAFI
    Asavari = ASAVARI
    Bhairavi = BHAIRAVI
    Todi = TODI


class RagaId(Enum):
    """Canonical Hindustani and Carnatic ragas."""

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

    Yaman = YAMAN
    Bhairav = BHAIRAV
    Bhairavi = BHAIRAVI
    Bhimpalasi = BHIMPALASI
    DarbariKanada = DARBARI_KANADA
    Malkauns = MALKAUNS
    Bageshri = BAGESHRI
    Khamaj = KHAMAJ
    Todi = TODI
    Kalyani = KALYANI
    Shankarabharanam = SHANKARABHARANAM
    Kharaharapriya = KHARAHARAPRIYA
    Mayamalavagowla = MAYAMALAVAGOWLA
    Mohanam = MOHANAM
    Hamsadhwani = HAMSADHWANI
    Desh = DESH
    Bhoopali = BHOOPALI


# Exact (aroha_shrutis, avaroha_shrutis) matching indian-music-theory/src/raga.rs.
_RAGA_SHRUTIS: dict[RagaId, tuple[tuple[int, ...], tuple[int, ...]]] = {
    RagaId.YAMAN: ((20, 4, 7, 11, 16, 20, 0), (0, 20, 16, 13, 11, 7, 4, 0)),
    RagaId.BHAIRAV: ((0, 1, 7, 9, 13, 14, 20, 0), (0, 20, 14, 13, 9, 7, 1, 0)),
    RagaId.BHAIRAVI: ((0, 2, 5, 9, 13, 15, 18, 0), (0, 18, 15, 13, 9, 5, 2, 0)),
    RagaId.BHIMPALASI: ((18, 0, 6, 9, 13, 18, 0), (0, 18, 16, 13, 9, 6, 3, 0)),
    RagaId.DARBARI_KANADA: (
        (0, 4, 5, 9, 13, 14, 18, 0),
        (0, 14, 18, 13, 9, 13, 5, 9, 4, 0),
    ),
    RagaId.MALKAUNS: ((0, 5, 9, 15, 18, 0), (0, 18, 15, 9, 5, 0)),
    RagaId.BAGESHRI: (
        (18, 0, 6, 9, 16, 18, 0),
        (0, 18, 16, 9, 13, 16, 9, 6, 3, 0),
    ),
    RagaId.KHAMAJ: ((0, 7, 9, 13, 16, 20, 0), (0, 18, 16, 13, 9, 7, 4, 0)),
    RagaId.TODI: ((0, 1, 5, 12, 14, 20, 0), (0, 20, 14, 13, 12, 5, 1, 0)),
    RagaId.KALYANI: ((0, 4, 7, 11, 13, 16, 20, 0), (0, 20, 16, 13, 11, 7, 4, 0)),
    RagaId.SHANKARABHARANAM: (
        (0, 4, 7, 9, 13, 16, 20, 0),
        (0, 20, 16, 13, 9, 7, 4, 0),
    ),
    RagaId.KHARAHARAPRIYA: (
        (0, 4, 6, 9, 13, 16, 18, 0),
        (0, 18, 16, 13, 9, 6, 4, 0),
    ),
    RagaId.MAYAMALAVAGOWLA: (
        (0, 2, 7, 9, 13, 15, 20, 0),
        (0, 20, 15, 13, 9, 7, 2, 0),
    ),
    RagaId.MOHANAM: ((0, 4, 7, 13, 16, 0), (0, 16, 13, 7, 4, 0)),
    RagaId.HAMSADHWANI: ((0, 4, 7, 13, 20, 0), (0, 20, 13, 7, 4, 0)),
    RagaId.DESH: ((0, 4, 9, 13, 20, 0), (0, 18, 16, 13, 9, 7, 4, 0)),
    RagaId.BHOOPALI: ((0, 4, 7, 13, 16, 0), (0, 16, 13, 7, 4, 0)),
}


def melakarta_shruti_indices(number: int) -> tuple[int, ...]:
    """Compute the 7 canonical 22-Shruti indices for Carnatic *Melakarta* ``1..=72``."""
    num = validate_int_no_bool("melakarta_number", number)
    if num < 1 or num > 72:
        raise MidiEditError.invalid_parameter(
            "melakarta_number", f"melakarta_number {num} out of 1..=72"
        )
    z = num - 1
    m = 1 if num <= 36 else 2
    p = (z % 36) // 6
    u = z % 6

    rg_pairs = ((1, 1), (1, 2), (1, 3), (2, 2), (2, 3), (3, 3))
    r, g = rg_pairs[p]
    d, n = rg_pairs[u]

    r_idx = {1: 2, 2: 4, 3: 6}[r]
    g_idx = {1: 4, 2: 6, 3: 7}[g]
    m_idx = 9 if m == 1 else 11
    d_idx = {1: 15, 2: 16, 3: 18}[d]
    n_idx = {1: 16, 2: 18, 3: 20}[n]
    return (0, r_idx, g_idx, m_idx, 13, d_idx, n_idx)


@dataclass(frozen=True, slots=True)
class ScaleSnapMode:
    """Target scale or raga constraint for ``snap_notes_to_scale``."""

    kind: str
    root_pitch_class: int = 0
    western_scale: WesternScale = WesternScale.MAJOR
    tonic_sa_midi: int = 60
    thaat_value: Thaat = Thaat.BILAWAL
    melakarta_number: int = 1
    raga_id: RagaId = RagaId.YAMAN
    direction: RagaDirection = RagaDirection.BOTH
    shruti_indices: tuple[int, ...] = ()

    def __post_init__(self) -> None:
        if self.kind == "Western":
            rpc = validate_int_no_bool("root_pitch_class", self.root_pitch_class)
            if rpc < 0 or rpc > 11:
                raise MidiEditError.invalid_parameter(
                    "root_pitch_class", f"root_pitch_class {rpc} out of 0..=11"
                )
            if not isinstance(self.western_scale, WesternScale):
                raise MidiEditError.invalid_parameter(
                    "scale",
                    f"expected WesternScale, got {type(self.western_scale).__name__}",
                )
            object.__setattr__(self, "root_pitch_class", rpc)
        elif self.kind == "Thaat":
            _ = validate_data7("tonic_sa_midi", self.tonic_sa_midi)
            if not isinstance(self.thaat_value, Thaat):
                raise MidiEditError.invalid_parameter(
                    "thaat",
                    f"expected Thaat, got {type(self.thaat_value).__name__}",
                )
        elif self.kind == "Melakarta":
            _ = validate_data7("tonic_sa_midi", self.tonic_sa_midi)
            _ = melakarta_shruti_indices(self.melakarta_number)
        elif self.kind == "Raga":
            _ = validate_data7("tonic_sa_midi", self.tonic_sa_midi)
            if not isinstance(self.raga_id, RagaId):
                raise MidiEditError.invalid_parameter(
                    "raga_id",
                    f"expected RagaId, got {type(self.raga_id).__name__}",
                )
            if not isinstance(self.direction, RagaDirection):
                raise MidiEditError.invalid_parameter(
                    "direction",
                    f"expected RagaDirection, got {type(self.direction).__name__}",
                )
        elif self.kind == "CustomShrutis":
            _ = validate_data7("tonic_sa_midi", self.tonic_sa_midi)
            seq = validate_sequence_bounds(
                self.shruti_indices, "shruti_indices", SHRUTI_COUNT
            )
            if len(seq) == 0:
                raise MidiEditError.invalid_parameter(
                    "shruti_indices",
                    f"shruti_indices length 0 must be in 1..={SHRUTI_COUNT}",
                )
            validated: list[int] = []
            for idx_pos, sh in enumerate(seq):
                val = validate_int_no_bool(f"shruti_indices[{idx_pos}]", sh)
                if val < 0 or val >= SHRUTI_COUNT:
                    raise MidiEditError.invalid_parameter(
                        "shruti_index",
                        f"shruti index {val} out of 0..{SHRUTI_COUNT}",
                    )
                validated.append(val)
            object.__setattr__(self, "shruti_indices", tuple(validated))
        else:
            raise MidiEditError.invalid_parameter(
                "kind", f"unsupported ScaleSnapMode kind {self.kind!r}"
            )

    @classmethod
    def western(
        cls, root_pitch_class: int, scale: WesternScale
    ) -> ScaleSnapMode:
        return cls(
            kind="Western", root_pitch_class=root_pitch_class, western_scale=scale
        )

    @classmethod
    def thaat(cls, tonic_sa_midi: int, thaat: Thaat) -> ScaleSnapMode:
        return cls(kind="Thaat", tonic_sa_midi=tonic_sa_midi, thaat_value=thaat)

    @classmethod
    def melakarta(
        cls, tonic_sa_midi: int, melakarta_number: int
    ) -> ScaleSnapMode:
        return cls(
            kind="Melakarta",
            tonic_sa_midi=tonic_sa_midi,
            melakarta_number=melakarta_number,
        )

    @classmethod
    def raga(
        cls,
        tonic_sa_midi: int,
        raga_id: RagaId,
        direction: RagaDirection = RagaDirection.BOTH,
    ) -> ScaleSnapMode:
        return cls(
            kind="Raga",
            tonic_sa_midi=tonic_sa_midi,
            raga_id=raga_id,
            direction=direction,
        )

    @classmethod
    def custom_shrutis(
        cls, tonic_sa_midi: int, shruti_indices: Sequence[int]
    ) -> ScaleSnapMode:
        seq = validate_sequence_bounds(
            shruti_indices, "shruti_indices", SHRUTI_COUNT
        )
        return cls(
            kind="CustomShrutis",
            tonic_sa_midi=tonic_sa_midi,
            shruti_indices=tuple(seq),  # type: ignore[arg-type]
        )

    Western = western
    Thaat = thaat
    Melakarta = melakarta
    Raga = raga
    CustomShrutis = custom_shrutis


@dataclass(frozen=True, slots=True)
class TuningOutputMode:
    """Output tuning mode for ``snap_notes_to_scale``."""

    kind: str
    sa_hz: float = DEFAULT_SA_HZ
    bend_range_semitones: int = DEFAULT_MPE_BEND_RANGE_SEMITONES

    def __post_init__(self) -> None:
        if self.kind == "TwelveTetMidi":
            return
        if self.kind == "MpeShrutiMicrotonal":
            sa = validate_sa_hz(self.sa_hz)
            br = validate_int_no_bool(
                "bend_range_semitones", self.bend_range_semitones
            )
            if br < 1 or br > MAX_MPE_BEND_RANGE_SEMITONES:
                raise MidiEditError.invalid_parameter(
                    "bend_range_semitones",
                    (
                        f"bend_range_semitones {br} out of "
                        f"1..={MAX_MPE_BEND_RANGE_SEMITONES}"
                    ),
                )
            object.__setattr__(self, "sa_hz", sa)
            object.__setattr__(self, "bend_range_semitones", br)
            return
        raise MidiEditError.invalid_parameter(
            "kind", f"unsupported TuningOutputMode kind {self.kind!r}"
        )

    TwelveTetMidi: ClassVar[TuningOutputMode]

    @classmethod
    def mpe_shruti_microtonal(
        cls,
        sa_hz: float = DEFAULT_SA_HZ,
        bend_range_semitones: int = DEFAULT_MPE_BEND_RANGE_SEMITONES,
    ) -> TuningOutputMode:
        return cls(
            kind="MpeShrutiMicrotonal",
            sa_hz=sa_hz,
            bend_range_semitones=bend_range_semitones,
        )

    MpeShrutiMicrotonal = mpe_shruti_microtonal


TuningOutputMode.TwelveTetMidi = TuningOutputMode("TwelveTetMidi")


def _build_shruti_scale(
    tonic_sa_midi: int, indices: Sequence[int]
) -> tuple[int, tuple[float, ...], tuple[int, ...]]:
    present = [False] * SHRUTI_COUNT
    for idx in indices:
        present[idx] = True
    octave_cents: list[float] = []
    tet_present = [False] * 12
    for idx, flag in enumerate(present):
        if flag:
            octave_cents.append(shruti_cents(idx))
            tet_present[SHRUTI_TO_12TET[idx]] = True
    tet12 = tuple(semi for semi, flag in enumerate(tet_present) if flag)
    return tonic_sa_midi, tuple(octave_cents), tet12


def _resolve_scale(
    mode: ScaleSnapMode,
) -> tuple[int, tuple[float, ...], tuple[int, ...]]:
    if not isinstance(mode, ScaleSnapMode):
        raise MidiEditError.invalid_parameter(
            "mode", f"expected ScaleSnapMode, got {type(mode).__name__}"
        )
    if mode.kind == "Western":
        semis = mode.western_scale.semitones()
        cents = tuple(float(s) * 100.0 for s in semis)
        return mode.root_pitch_class, cents, semis
    if mode.kind == "Thaat":
        return _build_shruti_scale(mode.tonic_sa_midi, mode.thaat_value.value)
    if mode.kind == "Melakarta":
        return _build_shruti_scale(
            mode.tonic_sa_midi, melakarta_shruti_indices(mode.melakarta_number)
        )
    if mode.kind == "Raga":
        aroha, avaroha = _RAGA_SHRUTIS[mode.raga_id]
        if mode.direction == RagaDirection.ASCENDING:
            indices = aroha
        elif mode.direction == RagaDirection.DESCENDING:
            indices = avaroha
        else:
            indices = aroha + avaroha
        return _build_shruti_scale(mode.tonic_sa_midi, indices)
    return _build_shruti_scale(mode.tonic_sa_midi, mode.shruti_indices)


def snap_notes_to_scale(
    notes: Sequence[PianoRollNote],
    mode: ScaleSnapMode,
    tuning: TuningOutputMode,
    budget: WorkBudget | None = None,
) -> list[PianoRollNote]:
    """Snap ``notes`` to a Western scale or 22-Shruti/Raga lock (idempotent)."""
    if not isinstance(tuning, TuningOutputMode):
        raise MidiEditError.invalid_parameter(
            "tuning",
            f"expected TuningOutputMode, got {type(tuning).__name__}",
        )
    tonic_midi, octave_cents, tet12_semitones = _resolve_scale(mode)
    b = resolve_work_budget(budget)
    valid_notes = validate_note_slice(notes, b)

    b.reserve_output(len(valid_notes), ELEMENT_BYTES_NOTE, len(valid_notes))
    out: list[PianoRollNote] = []

    for n in valid_notes:
        if tuning.kind == "TwelveTetMidi":
            best_midi: int | None = None
            best_dist = 1 << 30
            orig = n.note
            approx_oct = (orig - tonic_midi) // 12
            for oct_idx in range(approx_oct - 1, approx_oct + 2):
                for semi in tet12_semitones:
                    cand = tonic_midi + oct_idx * 12 + semi
                    if 0 <= cand <= 127:
                        d = abs(cand - orig)
                        if d < best_dist or (
                            d == best_dist
                            and (best_midi is None or cand < best_midi)
                        ):
                            best_dist = d
                            best_midi = cand
            if best_midi is None:
                raise MidiEditError.out_of_bounds(
                    "no valid MIDI note in 0..=127 for scale"
                )
            snapped_note = best_midi
            snapped_bend = 0.0
        else:
            in_cents = float(n.note - tonic_midi) * 100.0 + n.pitch_bend_cents
            min_oct = (-tonic_midi) // 12 - 1
            max_oct = (127 - tonic_midi) // 12 + 1

            best_dist_f = math.inf
            best_midi_f: int | None = None
            best_bend_f = 0.0

            for oct_idx in range(min_oct, max_oct + 1):
                for sc in octave_cents:
                    target_cents = float(oct_idx) * 1200.0 + sc
                    semitone_offset = rust_round(target_cents / 100.0)
                    cand_midi = tonic_midi + semitone_offset
                    if cand_midi < 0 or cand_midi > 127:
                        continue
                    dist = abs(target_cents - in_cents)
                    residual = canonicalize_f64(
                        "pitch_bend_cents",
                        target_cents - float(semitone_offset) * 100.0,
                    )
                    if dist + 1.0e-9 < best_dist_f or (
                        abs(dist - best_dist_f) <= 1.0e-9
                        and (best_midi_f is None or cand_midi < best_midi_f)
                    ):
                        best_dist_f = dist
                        best_midi_f = cand_midi
                        best_bend_f = residual

            if best_midi_f is None:
                raise MidiEditError.out_of_bounds(
                    "no valid MPE MIDI note in 0..=127 for scale"
                )
            snapped_note = best_midi_f
            snapped_bend = best_bend_f

        out.append(
            PianoRollNote.with_mpe(
                n.start_tick,
                n.duration_ticks,
                n.channel,
                snapped_note,
                n.velocity,
                snapped_bend,
                n.timbre_cc74,
                n.pressure,
            )
        )

    return out
