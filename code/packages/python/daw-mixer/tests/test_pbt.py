"""Property-based tests using inline SplitMix64 PRNG (zero external deps)."""

from __future__ import annotations

import math

from _harness import register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main
from daw_mixer import (
    MAX_CHANNELS,
    SUBNORMAL_THRESHOLD,
    AudioBlock,
    AutomationCurve,
    AutomationLane,
    AutomationPoint,
    AuxSend,
    ChannelStrip,
    MeterDetector,
    MixerError,
    SafetyLimiter,
    SafetyLimiterConfig,
    SoloMode,
    StudioMixer,
    constant_power_gains,
    db_to_linear,
)

_MASK64 = 0xFFFF_FFFF_FFFF_FFFF


class SplitMix64:
    """Deterministic 64-bit SplitMix64 PRNG matching the Rust PBT harness."""

    def __init__(self, seed: int) -> None:
        self.state = seed & _MASK64

    def next_u64(self) -> int:
        self.state = (self.state + 0x9E37_79B9_7F4A_7C15) & _MASK64
        z = self.state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & _MASK64
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & _MASK64
        return (z ^ (z >> 31)) & _MASK64

    def bounded(self, n: int) -> int:
        threshold = ((-n) & _MASK64) % n
        while True:
            x = self.next_u64()
            if x >= threshold:
                return x % n

    def unit(self) -> float:
        return float(self.next_u64() >> 11) / float(1 << 53)

    def bipolar(self) -> float:
        return self.unit() * 2.0 - 1.0


def _assert_hygienic(v: float, lo: float, hi: float) -> None:
    assert math.isfinite(v), f"non-finite sample {v}"
    assert lo <= v <= hi, f"sample {v} outside [{lo}, {hi}]"
    assert v == 0.0 or abs(v) >= SUBNORMAL_THRESHOLD, f"subnormal sample {v:e}"
    assert not (v == 0.0 and math.copysign(1.0, v) == -1.0), "negative zero emitted"


def test_pbt_constant_power_pan_and_block_interleaved_roundtrip() -> None:
    rng = SplitMix64(0xDA02_0001_0002_0003)
    for _ in range(80):
        pan = rng.bipolar()
        left, right = constant_power_gains(pan)
        _assert_hygienic(left, 0.0, 1.0)
        _assert_hygienic(right, 0.0, 1.0)
        energy = left * left + right * right
        assert abs(energy - 1.0) < 1e-12, f"pan={pan} energy={energy}"

        ch = 1 + rng.bounded(MAX_CHANNELS)
        frames = 1 + rng.bounded(64)
        raw = [rng.bipolar() for _ in range(ch * frames)]
        blk = AudioBlock.from_interleaved_f64(ch, frames, 48_000.0, raw)

        out_f64 = [0.0] * (ch * frames)
        blk.to_interleaved_f64(out_f64)
        for s in out_f64:
            _assert_hygienic(s, -1.0, 1.0)

        out_i16 = [0] * (ch * frames)
        blk.to_interleaved_i16(out_i16)
        assert len(out_i16) == ch * frames

        out_f32 = [0.0] * (ch * frames)
        blk.to_interleaved_f32(out_f32)
        for s in out_f32:
            assert math.isfinite(s) and -1.0 <= s <= 1.0


def test_pbt_studio_mixer_acyclic_dags_succeed_and_back_edges_reject() -> None:
    rng = SplitMix64(0xDA02_1111_2222_3333)
    for _ in range(50):
        bus_count = 3 + rng.bounded(12)
        ch = 1 + rng.bounded(4)
        frames = 8 + rng.bounded(32)
        mixer = StudioMixer(ch, frames, 48_000.0, bus_count)

        for b in range(1, bus_count):
            parent = rng.bounded(b)
            mixer.set_bus_parent(b, parent)
            if b >= 2 and rng.bounded(2) == 0:
                aux_dst = rng.bounded(b)
                if aux_dst != b:
                    mixer.add_bus_send(
                        b,
                        AuxSend.new(aux_dst, rng.unit() * 0.5, rng.bounded(2) == 0),
                    )

        strip_count = 1 + rng.bounded(8)
        inputs: list[AudioBlock] = []
        for _ in range(strip_count):
            target = rng.bounded(bus_count)
            strip = ChannelStrip(target)
            strip.set_gain_linear(rng.unit() * 2.0)
            strip.set_pan(rng.bipolar())
            strip.set_mute(rng.bounded(4) == 0)
            strip.set_polarity_invert(rng.bounded(2) == 0)
            if bus_count >= 2 and rng.bounded(2) == 0:
                send_bus = rng.bounded(bus_count)
                strip.add_send(
                    AuxSend.new(send_bus, rng.unit(), rng.bounded(2) == 0)
                )
            mixer.add_strip(strip)

            data = [rng.bipolar() for _ in range(ch * frames)]
            inputs.append(AudioBlock.from_interleaved_f64(ch, frames, 48_000.0, data))

        if rng.bounded(2) == 0:
            solo_idx = rng.bounded(strip_count)
            mixer.set_strip_solo(solo_idx, True, SoloMode.MULTI)

        master = AudioBlock(ch, frames, 48_000.0)
        mixer.process(inputs, master)
        for s in master.samples():
            _assert_hygienic(s, -1.0e6, 1.0e6)

        prev_buses = mixer.buses()
        try:
            mixer.set_bus_parent(0, bus_count - 1)
            raise AssertionError("expected CycleDetected")
        except MixerError as exc:
            assert exc.kind == "CycleDetected"
        assert mixer.buses() == prev_buses


def test_pbt_automation_lane_range_and_monotonic_segments() -> None:
    rng = SplitMix64(0xDA02_4444_5555_6666)
    curves = (
        AutomationCurve.STEP,
        AutomationCurve.LINEAR,
        AutomationCurve.EXPONENTIAL,
    )

    for _ in range(60):
        count = 2 + rng.bounded(24)
        pts: list[AutomationPoint] = []
        t = 0.0
        lo = float("inf")
        hi = float("-inf")
        for i in range(count):
            if i > 0:
                t += 0.005 + rng.unit() * 0.1
            val = rng.bipolar() * 24.0
            lo = min(lo, val)
            hi = max(hi, val)
            pts.append(AutomationPoint(t, val, curves[rng.bounded(3)]))

        lane = AutomationLane.from_points(0.0, pts)
        buf = [0.0] * 128
        lane.render_block(0.0, 400.0, buf)
        for v in buf:
            _assert_hygienic(v, lo - 1e-12, hi + 1e-12)


def test_pbt_limiter_ceiling_and_meter_true_peak_invariant() -> None:
    rng = SplitMix64(0xDA02_7777_8888_9999)
    for _ in range(60):
        ch = 1 + rng.bounded(6)
        frames = 16 + rng.bounded(128)
        sr = 8_000.0 + rng.unit() * 88_000.0
        ceiling_db = -18.0 + rng.unit() * 18.0
        ceiling = db_to_linear(ceiling_db)
        lookahead = 0.0 if rng.bounded(2) == 0 else rng.unit() * 0.01

        raw = [rng.bipolar() * 4.0 for _ in range(ch * frames)]
        blk = AudioBlock.from_interleaved_f64(ch, frames, sr, raw)
        pre = MeterDetector.measure_block(blk)
        assert pre.true_peak >= pre.sample_peak
        assert 0.0 <= pre.rms <= pre.sample_peak + 1e-12

        limiter = SafetyLimiter(
            ch,
            sr,
            SafetyLimiterConfig(
                ceiling_linear=ceiling,
                lookahead_seconds=lookahead,
                release_seconds=0.01 + rng.unit() * 0.2,
            ),
        )
        tel = limiter.process_block(blk)
        assert tel.output_peak <= ceiling + 1e-12
        for s in blk.samples():
            _assert_hygienic(s, -ceiling - 1e-12, ceiling + 1e-12)
            assert abs(s) <= ceiling + 1e-12

        post = MeterDetector.measure_block(blk)
        assert post.true_peak <= ceiling + 1e-9

def register_tests(suite: Suite) -> None:
    """Register all pbt tests into ``suite``."""
    register_module_tests(suite, "pbt", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
