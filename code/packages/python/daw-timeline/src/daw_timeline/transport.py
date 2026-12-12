"""Bar / Beat / Indian Tala transport, time signature, and tempo map (DAW04)."""

from __future__ import annotations

import math
from bisect import bisect_right
from collections.abc import Sequence
from dataclasses import dataclass
from enum import Enum

from daw_timeline.error import (
    MAX_TALA_MATRAS,
    MAX_TALA_VIBHAGS,
    MAX_TEMPO_POINTS,
    MAX_TIME_SIG_NUM,
    U64_BOUND_F64,
    TimelineError,
    checked_mul_u64,
    round_half_away,
    try_u64,
    validate_ppqn,
    validate_sample_rate,
    validate_sample_rate_u32,
    validate_tempo_bpm,
    validate_tempo_bpm_x100,
    validate_u8,
    validate_u64,
)


class TransportState(Enum):
    """Transport playback / recording state."""

    STOPPED = "Stopped"
    PLAYING = "Playing"
    PAUSED = "Paused"
    RECORDING = "Recording"

    Stopped = STOPPED
    Playing = PLAYING
    Paused = PAUSED
    Recording = RECORDING


_VALID_DENOMINATORS: frozenset[int] = frozenset({1, 2, 4, 8, 16, 32})


@dataclass(frozen=True, slots=True)
class TimeSignature:
    """Validated time signature (num in 1..=64, den in {1,2,4,8,16,32})."""

    numerator: int
    denominator: int

    def __post_init__(self) -> None:
        num = validate_u8("numerator", self.numerator)
        if num == 0 or num > MAX_TIME_SIG_NUM:
            raise TimelineError.invalid_parameter(
                "numerator",
                f"numerator {num} out of range 1..={MAX_TIME_SIG_NUM}",
            )
        den = validate_u8("denominator", self.denominator)
        if den not in _VALID_DENOMINATORS:
            raise TimelineError.invalid_parameter(
                "denominator",
                f"denominator {den} must be in {{1, 2, 4, 8, 16, 32}}",
            )
        object.__setattr__(self, "numerator", num)
        object.__setattr__(self, "denominator", den)

    @classmethod
    def new(cls, numerator: int, denominator: int) -> TimeSignature:
        """Construct and validate a TimeSignature."""
        return cls(numerator=numerator, denominator=denominator)

    def ticks_per_beat(self, ppqn: int) -> int:
        """Ticks per beat ((ppqn * 4) // denominator), rejecting 0-tick beats."""
        valid = TimeSignature.new(self.numerator, self.denominator)
        ppqn_v = validate_ppqn(ppqn)
        tpb = (ppqn_v * 4) // valid.denominator
        if tpb == 0:
            raise TimelineError.invalid_parameter(
                "ppqn",
                f"ppqn {ppqn_v} with denominator {valid.denominator} "
                f"yields 0 ticks per beat",
            )
        return tpb

    def ticks_per_bar(self, ppqn: int) -> int:
        """Ticks per bar (ticks_per_beat * numerator), checked against u64."""
        tpb = self.ticks_per_beat(ppqn)
        return checked_mul_u64(tpb, self.numerator, "TimeSignature::ticks_per_bar")


@dataclass(frozen=True, slots=True)
class BarBeatTick:
    """1-based bar/beat and 0-based tick-in-beat coordinate."""

    bar: int
    beat: int
    tick: int


@dataclass(frozen=True, slots=True)
class SampleCount:
    """Validated sample count returned by ticks_to_sample_count."""

    samples: int


@dataclass(frozen=True, slots=True)
class TalaStep:
    """Validated Tala cycle step returned by tala_position_at_tick."""

    avartan: int
    matra: int
    tick_in_matra: int


def ticks_to_sample_count(
    delta_ticks: int,
    ppqn: int,
    tempo_bpm_x100: int,
    sample_rate_hz: int,
) -> SampleCount:
    """Exact integer conversion of delta_ticks to sample frames at fixed BPM*100."""
    dt = validate_u64("delta_ticks", delta_ticks)
    ppqn_v = validate_ppqn(ppqn)
    bpm_x100 = validate_tempo_bpm_x100(tempo_bpm_x100)
    sr = validate_sample_rate_u32(sample_rate_hz)

    num = dt * 6_000 * sr
    den = ppqn_v * bpm_x100
    samples = try_u64(num // den, "ticks_to_sample_count result")
    return SampleCount(samples=samples)


def tick_to_bar_beat_tick(
    tick: int,
    ppqn: int,
    numerator: int,
    denominator: int,
) -> BarBeatTick:
    """Decompose an absolute tick into 1-based (bar, beat) and 0-based tick."""
    t = validate_u64("tick", tick)
    ppqn_v = validate_ppqn(ppqn)
    sig = TimeSignature.new(numerator, denominator)
    tpb = sig.ticks_per_beat(ppqn_v)
    tpbar = tpb * sig.numerator

    bar = try_u64(1 + t // tpbar, "tick_to_bar_beat_tick bar")
    rem_bar = t % tpbar
    beat = try_u64(1 + rem_bar // tpb, "tick_to_bar_beat_tick beat")
    tick_in_beat = try_u64(rem_bar % tpb, "tick_to_bar_beat_tick tick")
    return BarBeatTick(bar=bar, beat=beat, tick=tick_in_beat)


def tala_position_at_tick(
    tick: int,
    matra_ticks: int,
    tala_matras: int,
) -> TalaStep:
    """Warrant-bound Tala cycle decomposition (avartan >= 1, matra in 1..=N)."""
    t = validate_u64("tick", tick)
    mt = validate_u64("matra_ticks", matra_ticks)
    if mt == 0:
        raise TimelineError.invalid_parameter(
            "matra_ticks", "matra_ticks must be >= 1"
        )
    tm = validate_u8("tala_matras", tala_matras)
    if tm == 0 or tm > MAX_TALA_MATRAS:
        raise TimelineError.invalid_parameter(
            "tala_matras",
            f"tala_matras {tm} out of range 1..={MAX_TALA_MATRAS}",
        )
    cycle = mt * tm
    avartan = try_u64(1 + t // cycle, "tala_position_at_tick avartan")
    rem_cycle = t % cycle
    matra = 1 + rem_cycle // mt
    tick_in_matra = try_u64(rem_cycle % mt, "tala_position_at_tick tick_in_matra")
    return TalaStep(avartan=avartan, matra=matra, tick_in_matra=tick_in_matra)


class VibhagMarker(Enum):
    """Beat-stress marker for an Indian Tala vibhag."""

    SAM = "Sam"
    TALI = "Tali"
    KHALI = "Khali"

    Sam = SAM
    Tali = TALI
    Khali = KHALI


class TalaPreset(Enum):
    """Classical Indian Tala presets."""

    TEENTAL = "Teental"
    JHAPTAAL = "Jhaptaal"
    RUPAK = "Rupak"
    ADI = "Adi"
    EKTAAL = "Ektaal"
    DADRA = "Dadra"
    KEHERWA = "Keherwa"

    Teental = TEENTAL
    Jhaptaal = JHAPTAAL
    Rupak = RUPAK
    Adi = ADI
    Ektaal = EKTAAL
    Dadra = DADRA
    Keherwa = KEHERWA


_TALA_PRESET_SPECS: dict[TalaPreset, tuple[tuple[int, VibhagMarker], ...]] = {
    TalaPreset.TEENTAL: (
        (4, VibhagMarker.SAM),
        (4, VibhagMarker.TALI),
        (4, VibhagMarker.KHALI),
        (4, VibhagMarker.TALI),
    ),
    TalaPreset.JHAPTAAL: (
        (2, VibhagMarker.SAM),
        (3, VibhagMarker.TALI),
        (2, VibhagMarker.KHALI),
        (3, VibhagMarker.TALI),
    ),
    TalaPreset.RUPAK: (
        (3, VibhagMarker.KHALI),
        (2, VibhagMarker.TALI),
        (2, VibhagMarker.TALI),
    ),
    TalaPreset.ADI: (
        (4, VibhagMarker.SAM),
        (2, VibhagMarker.TALI),
        (2, VibhagMarker.TALI),
    ),
    TalaPreset.EKTAAL: (
        (2, VibhagMarker.SAM),
        (2, VibhagMarker.KHALI),
        (2, VibhagMarker.TALI),
        (2, VibhagMarker.KHALI),
        (2, VibhagMarker.TALI),
        (2, VibhagMarker.TALI),
    ),
    TalaPreset.DADRA: (
        (3, VibhagMarker.SAM),
        (3, VibhagMarker.KHALI),
    ),
    TalaPreset.KEHERWA: (
        (4, VibhagMarker.SAM),
        (4, VibhagMarker.KHALI),
    ),
}


@dataclass(frozen=True, slots=True)
class TalaVibhag:
    """Single Vibhag (subdivision) inside a TalaGrid."""

    start_matra: int
    matra_count: int
    marker: VibhagMarker


@dataclass(frozen=True, slots=True)
class TalaPosition:
    """Full Tala position including vibhag and Sam/Tali/Khali marker flags."""

    avartan: int
    matra: int
    vibhag: int
    tick_in_matra: int
    is_sam: bool
    is_vibhag_start: bool
    marker: VibhagMarker


class TalaGrid:
    """Indian Tala beat-cycle grid with Matra, Vibhag, and marker tracking."""

    __slots__ = ("_matra_ticks", "_total_matras", "_vibhags")

    def __init__(
        self,
        matra_ticks: int,
        total_matras: int,
        vibhags: tuple[TalaVibhag, ...],
    ) -> None:
        self._matra_ticks = matra_ticks
        self._total_matras = total_matras
        self._vibhags = vibhags

    @classmethod
    def from_preset(cls, preset: TalaPreset, matra_ticks: int) -> TalaGrid:
        """Construct a TalaGrid from a standard classical preset."""
        if not isinstance(preset, TalaPreset):
            raise TimelineError.invalid_parameter(
                "preset", f"expected TalaPreset, got {type(preset).__name__}"
            )
        return cls.custom(matra_ticks, _TALA_PRESET_SPECS[preset])

    @classmethod
    def custom(
        cls, matra_ticks: int, vibhags: Sequence[tuple[int, VibhagMarker]]
    ) -> TalaGrid:
        """Construct and validate a custom TalaGrid from (count, marker) pairs."""
        mt = validate_u64("matra_ticks", matra_ticks)
        if mt == 0:
            raise TimelineError.invalid_parameter(
                "matra_ticks", "matra_ticks must be >= 1"
            )
        if isinstance(vibhags, (str, bytes)) or not isinstance(vibhags, Sequence):
            raise TimelineError.invalid_parameter(
                "vibhags", "vibhags must be a sequence of (count, VibhagMarker)"
            )
        if len(vibhags) == 0:
            raise TimelineError.invalid_parameter(
                "vibhags", "TalaGrid requires at least 1 vibhag"
            )
        if len(vibhags) > MAX_TALA_VIBHAGS:
            raise TimelineError.limit_exceeded(
                "MAX_TALA_VIBHAGS", len(vibhags), MAX_TALA_VIBHAGS
            )

        total = 0
        built: list[TalaVibhag] = []
        for item in vibhags:
            if not isinstance(item, tuple) or len(item) != 2:
                raise TimelineError.invalid_parameter(
                    "vibhags", "each vibhag entry must be a (count, VibhagMarker) tuple"
                )
            raw_count, marker = item
            count = validate_u8("vibhags", raw_count)
            if count == 0 or count > 16:
                raise TimelineError.invalid_parameter(
                    "vibhags", f"vibhag matra count {count} out of range 1..=16"
                )
            if not isinstance(marker, VibhagMarker):
                raise TimelineError.invalid_parameter(
                    "vibhags",
                    f"expected VibhagMarker, got {type(marker).__name__}",
                )
            start_matra = total + 1
            total += count
            if total > MAX_TALA_MATRAS:
                raise TimelineError.limit_exceeded(
                    "MAX_TALA_MATRAS", total, MAX_TALA_MATRAS
                )
            built.append(
                TalaVibhag(start_matra=start_matra, matra_count=count, marker=marker)
            )

        return cls(mt, total, tuple(built))

    def matra_ticks(self) -> int:
        return self._matra_ticks

    def total_matras(self) -> int:
        return self._total_matras

    def vibhags(self) -> tuple[TalaVibhag, ...]:
        return self._vibhags

    def position_at_tick(self, tick: int) -> TalaPosition:
        """Resolve full TalaPosition at tick."""
        step = tala_position_at_tick(tick, self._matra_ticks, self._total_matras)
        vibhag_idx = 1
        marker = VibhagMarker.SAM
        vibhag_start_matra = 1
        for idx, v in enumerate(self._vibhags):
            end_matra = v.start_matra + v.matra_count
            if v.start_matra <= step.matra < end_matra:
                vibhag_idx = idx + 1
                marker = v.marker
                vibhag_start_matra = v.start_matra
                break
        is_sam = step.matra == 1 and step.tick_in_matra == 0
        is_vibhag_start = (
            step.matra == vibhag_start_matra and step.tick_in_matra == 0
        )
        return TalaPosition(
            avartan=step.avartan,
            matra=step.matra,
            vibhag=vibhag_idx,
            tick_in_matra=step.tick_in_matra,
            is_sam=is_sam,
            is_vibhag_start=is_vibhag_start,
            marker=marker,
        )

    def clone(self) -> TalaGrid:
        return TalaGrid(self._matra_ticks, self._total_matras, self._vibhags)

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, TalaGrid):
            return NotImplemented
        return (
            self._matra_ticks == other._matra_ticks
            and self._total_matras == other._total_matras
            and self._vibhags == other._vibhags
        )


class TempoCurve(Enum):
    """Segment interpolation mode for TempoPoint."""

    CONSTANT = "Constant"
    LINEAR_RAMP = "LinearRamp"

    Constant = CONSTANT
    LinearRamp = LINEAR_RAMP


@dataclass(frozen=True, slots=True)
class TempoPoint:
    """Validated tempo automation point (bpm in [20.0, 400.0])."""

    tick: int
    bpm: float
    curve: TempoCurve

    def __post_init__(self) -> None:
        tick = validate_u64("tick", self.tick)
        bpm = validate_tempo_bpm(self.bpm)
        if not isinstance(self.curve, TempoCurve):
            raise TimelineError.invalid_parameter(
                "curve", f"expected TempoCurve, got {type(self.curve).__name__}"
            )
        object.__setattr__(self, "tick", tick)
        object.__setattr__(self, "bpm", bpm)

    @classmethod
    def new(cls, tick: int, bpm: float, curve: TempoCurve) -> TempoPoint:
        """Construct and validate a TempoPoint."""
        return cls(tick=tick, bpm=bpm, curve=curve)


class TempoMap:
    """Piecewise-constant / linear-ramp tempo map bounded to MAX_TEMPO_POINTS."""

    __slots__ = ("_points", "_ticks")

    def __init__(self, initial_bpm: float) -> None:
        pt = TempoPoint.new(0, initial_bpm, TempoCurve.CONSTANT)
        self._points: list[TempoPoint] = [pt]
        self._ticks: list[int] = [0]

    @classmethod
    def new(cls, initial_bpm: float) -> TempoMap:
        """Construct a single-point constant tempo map anchored at tick 0."""
        return cls(initial_bpm)

    @classmethod
    def from_points(cls, points: Sequence[TempoPoint]) -> TempoMap:
        """Construct and validate a multi-point tempo map."""
        if isinstance(points, (str, bytes)) or not isinstance(points, Sequence):
            raise TimelineError.invalid_parameter(
                "points", "points must be a sequence of TempoPoint"
            )
        if len(points) == 0:
            raise TimelineError.invalid_parameter(
                "points", "TempoMap requires at least 1 tempo point at tick 0"
            )
        if len(points) > MAX_TEMPO_POINTS:
            raise TimelineError.limit_exceeded(
                "MAX_TEMPO_POINTS", len(points), MAX_TEMPO_POINTS
            )

        clean: list[TempoPoint] = []
        ticks: list[int] = []
        for i, pt in enumerate(points):
            if not isinstance(pt, TempoPoint):
                raise TimelineError.invalid_parameter(
                    "points", f"expected TempoPoint, got {type(pt).__name__}"
                )
            p = TempoPoint.new(pt.tick, pt.bpm, pt.curve)
            if i == 0:
                if p.tick != 0:
                    raise TimelineError.invalid_parameter(
                        "points", f"first tempo point must be at tick 0, got {p.tick}"
                    )
            elif p.tick <= clean[i - 1].tick:
                raise TimelineError.invalid_parameter(
                    "points",
                    f"tempo point ticks must be strictly increasing "
                    f"({p.tick} <= {clean[i - 1].tick})",
                )
            clean.append(p)
            ticks.append(p.tick)

        obj = cls.__new__(cls)
        obj._points = clean
        obj._ticks = ticks
        return obj

    def set_point(self, point: TempoPoint) -> None:
        """Transactionally insert or update a tempo point at point.tick."""
        if not isinstance(point, TempoPoint):
            raise TimelineError.invalid_parameter(
                "point", f"expected TempoPoint, got {type(point).__name__}"
            )
        p = TempoPoint.new(point.tick, point.bpm, point.curve)
        idx = bisect_right(self._ticks, p.tick)
        if idx > 0 and self._ticks[idx - 1] == p.tick:
            self._points[idx - 1] = p
            return
        if len(self._points) >= MAX_TEMPO_POINTS:
            raise TimelineError.limit_exceeded(
                "MAX_TEMPO_POINTS", len(self._points) + 1, MAX_TEMPO_POINTS
            )
        self._points.insert(idx, p)
        self._ticks.insert(idx, p.tick)

    def points(self) -> tuple[TempoPoint, ...]:
        """Tempo points in strictly ascending tick order."""
        return tuple(self._points)

    def segment_index(self, tick: int) -> int:
        """Index of the active tempo segment containing tick."""
        t = validate_u64("tick", tick)
        pos = bisect_right(self._ticks, t)
        return pos - 1 if pos > 0 else 0

    def tempo_at_tick(self, tick: int) -> float:
        """Instantaneous BPM at tick."""
        t = validate_u64("tick", tick)
        idx = self.segment_index(t)
        p0 = self._points[idx]
        if p0.curve == TempoCurve.LINEAR_RAMP and idx + 1 < len(self._points):
            p1 = self._points[idx + 1]
            span = float(p1.tick - p0.tick)
            dt = float(t - p0.tick)
            frac = min(max(dt / span, 0.0), 1.0)
            return p0.bpm + (p1.bpm - p0.bpm) * frac
        return p0.bpm

    def tick_to_seconds(self, tick: int, ppqn: int) -> float:
        """Exact elapsed seconds from tick 0 to tick across all tempo segments."""
        t = validate_u64("tick", tick)
        ppqn_v = validate_ppqn(ppqn)
        ppqn_f = float(ppqn_v)
        secs = 0.0
        n = len(self._points)
        for i in range(n):
            p0 = self._points[i]
            if t <= p0.tick:
                break
            seg_end = min(t, self._points[i + 1].tick) if i + 1 < n else t
            delta = float(seg_end - p0.tick)
            if p0.curve == TempoCurve.LINEAR_RAMP and i + 1 < n:
                p1 = self._points[i + 1]
                full_span = float(p1.tick - p0.tick)
                b_end = p0.bpm + (p1.bpm - p0.bpm) * (delta / full_span)
                db = b_end - p0.bpm
                if abs(db) <= 1.0e-6:
                    b_mid = 0.5 * (p0.bpm + b_end)
                    secs += (delta * 60.0) / (ppqn_f * b_mid)
                else:
                    secs += (delta * 60.0 / (ppqn_f * db)) * math.log(
                        b_end / p0.bpm
                    )
            else:
                secs += (delta * 60.0) / (ppqn_f * p0.bpm)
        return secs

    def clone(self) -> TempoMap:
        return TempoMap.from_points(self._points)

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, TempoMap):
            return NotImplemented
        return self._points == other._points


class Transport:
    """Transport state, time signature, cycle loop region, tempo map, and Tala."""

    __slots__ = (
        "_state",
        "_ppqn",
        "_sample_rate_hz",
        "_position_ticks",
        "_sub_tick_phase",
        "_position_samples",
        "_loop_enabled",
        "_loop_start_tick",
        "_loop_end_tick",
        "_time_signature",
        "_tempo_map",
        "_tala",
    )

    def __init__(
        self, ppqn: int, sample_rate_hz: float, initial_bpm: float
    ) -> None:
        ppqn_v = validate_ppqn(ppqn)
        sr = validate_sample_rate(sample_rate_hz)
        tempo_map = TempoMap.new(initial_bpm)
        time_signature = TimeSignature.new(4, 4)
        default_loop_end = time_signature.ticks_per_bar(ppqn_v)
        tala = TalaGrid.from_preset(TalaPreset.TEENTAL, ppqn_v)

        self._state = TransportState.STOPPED
        self._ppqn = ppqn_v
        self._sample_rate_hz = sr
        self._position_ticks = 0
        self._sub_tick_phase = 0.0
        self._position_samples = 0
        self._loop_enabled = False
        self._loop_start_tick = 0
        self._loop_end_tick = default_loop_end
        self._time_signature = time_signature
        self._tempo_map = tempo_map
        self._tala = tala

    @classmethod
    def new(
        cls, ppqn: int, sample_rate_hz: float, initial_bpm: float
    ) -> Transport:
        """Construct a validated Transport in Stopped state at tick 0."""
        return cls(ppqn, sample_rate_hz, initial_bpm)

    def state(self) -> TransportState:
        return self._state

    def ppqn(self) -> int:
        return self._ppqn

    def sample_rate_hz(self) -> float:
        return self._sample_rate_hz

    def position_ticks(self) -> int:
        return self._position_ticks

    def sub_tick_phase(self) -> float:
        return self._sub_tick_phase

    def position_samples(self) -> int:
        return self._position_samples

    def loop_enabled(self) -> bool:
        return self._loop_enabled

    def loop_start_tick(self) -> int:
        return self._loop_start_tick

    def loop_end_tick(self) -> int:
        return self._loop_end_tick

    def time_signature(self) -> TimeSignature:
        return self._time_signature

    def tempo_map(self) -> TempoMap:
        return self._tempo_map

    def tala(self) -> TalaGrid:
        return self._tala

    def set_state(self, state: TransportState) -> None:
        """Set transport state. Stopping resets playhead ticks/samples to 0."""
        if not isinstance(state, TransportState):
            raise TimelineError.invalid_parameter(
                "state", f"expected TransportState, got {type(state).__name__}"
            )
        self._state = state
        if state == TransportState.STOPPED:
            self._position_ticks = 0
            self._sub_tick_phase = 0.0
            self._position_samples = 0

    def locate_tick(self, tick: int) -> None:
        """Seek playhead position in ticks, updating samples transactionally."""
        t = validate_u64("tick", tick)
        secs = self._tempo_map.tick_to_seconds(t, self._ppqn)
        prod = secs * self._sample_rate_hz
        if not math.isfinite(prod) or prod < 0.0 or prod >= U64_BOUND_F64:
            raise TimelineError.arithmetic_overflow("Transport::locate_tick samples")
        samples_i = round_half_away(prod)
        if samples_i < 0 or float(samples_i) >= U64_BOUND_F64:
            raise TimelineError.arithmetic_overflow("Transport::locate_tick samples")
        self._position_ticks = t
        self._sub_tick_phase = 0.0
        self._position_samples = samples_i

    def set_loop_region(self, start_tick: int, end_tick: int) -> None:
        """Set cycle/loop bounds, enforcing loop_start_tick < loop_end_tick."""
        start = validate_u64("start_tick", start_tick)
        end = validate_u64("end_tick", end_tick)
        if start >= end:
            raise TimelineError.invalid_parameter(
                "loop_end_tick",
                f"loop_start_tick ({start}) must be < loop_end_tick ({end})",
            )
        self._loop_start_tick = start
        self._loop_end_tick = end

    def set_loop_enabled(self, enabled: bool) -> None:
        """Enable or disable cycle looping (verifying start < end)."""
        if not isinstance(enabled, bool):
            raise TimelineError.invalid_parameter(
                "loop_enabled", "loop_enabled must be bool"
            )
        if enabled and self._loop_start_tick >= self._loop_end_tick:
            raise TimelineError.invalid_parameter(
                "loop_enabled",
                "cannot enable loop with loop_start_tick >= loop_end_tick",
            )
        self._loop_enabled = enabled

    def set_time_signature(self, sig: TimeSignature) -> None:
        """Transactionally set time signature."""
        if not isinstance(sig, TimeSignature):
            raise TimelineError.invalid_parameter(
                "time_signature",
                f"expected TimeSignature, got {type(sig).__name__}",
            )
        valid = TimeSignature.new(sig.numerator, sig.denominator)
        valid.ticks_per_bar(self._ppqn)
        self._time_signature = valid

    def set_tempo_map(self, tempo_map: TempoMap) -> None:
        """Transactionally replace the tempo map."""
        if not isinstance(tempo_map, TempoMap):
            raise TimelineError.invalid_parameter(
                "tempo_map", f"expected TempoMap, got {type(tempo_map).__name__}"
            )
        self._tempo_map = TempoMap.from_points(tempo_map.points())

    def set_tala(self, tala: TalaGrid) -> None:
        """Transactionally replace the Tala grid."""
        if not isinstance(tala, TalaGrid):
            raise TimelineError.invalid_parameter(
                "tala", f"expected TalaGrid, got {type(tala).__name__}"
            )
        pairs = [(v.matra_count, v.marker) for v in tala.vibhags()]
        self._tala = TalaGrid.custom(tala.matra_ticks(), pairs)

    def current_bar_beat_tick(self) -> BarBeatTick:
        """Current bar/beat/tick at position_ticks."""
        return tick_to_bar_beat_tick(
            self._position_ticks,
            self._ppqn,
            self._time_signature.numerator,
            self._time_signature.denominator,
        )

    def current_tala_position(self) -> TalaPosition:
        """Current Indian Tala position at position_ticks."""
        return self._tala.position_at_tick(self._position_ticks)

    def _commit_cursor(
        self, position_ticks: int, sub_tick_phase: float, position_samples: int
    ) -> None:
        self._position_ticks = position_ticks
        self._sub_tick_phase = 0.0 if sub_tick_phase == 0.0 else sub_tick_phase
        self._position_samples = position_samples

    def clone(self) -> Transport:
        copy = Transport.__new__(Transport)
        copy._state = self._state
        copy._ppqn = self._ppqn
        copy._sample_rate_hz = self._sample_rate_hz
        copy._position_ticks = self._position_ticks
        copy._sub_tick_phase = self._sub_tick_phase
        copy._position_samples = self._position_samples
        copy._loop_enabled = self._loop_enabled
        copy._loop_start_tick = self._loop_start_tick
        copy._loop_end_tick = self._loop_end_tick
        copy._time_signature = self._time_signature
        copy._tempo_map = self._tempo_map.clone()
        copy._tala = self._tala.clone()
        return copy

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, Transport):
            return NotImplemented
        return (
            self._state == other._state
            and self._ppqn == other._ppqn
            and self._sample_rate_hz == other._sample_rate_hz
            and self._position_ticks == other._position_ticks
            and self._sub_tick_phase == other._sub_tick_phase
            and self._position_samples == other._position_samples
            and self._loop_enabled == other._loop_enabled
            and self._loop_start_tick == other._loop_start_tick
            and self._loop_end_tick == other._loop_end_tick
            and self._time_signature == other._time_signature
            and self._tempo_map == other._tempo_map
            and self._tala == other._tala
        )
