"""Property-based tests using inline SplitMix64 PRNG (zero external dependencies)."""

from __future__ import annotations

import math

from coding_adventures_test_bootstrap import (
    Suite,
    register_namespace,
    run_main,
)

from indian_percussion import (
    MAX_BOL_TOKENS,
    MAX_TEMPO_BPM,
    MIN_TEMPO_BPM,
    SUBNORMAL_THRESHOLD,
    U64_MAX,
    BayanConfig,
    DayanConfig,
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
    PercussionInstrument,
    Tabla,
    TablaConfig,
    TablaStroke,
    TalaRenderer,
    parse_bols,
)


class _SplitMix64:
    def __init__(self, seed: int) -> None:
        self.state = seed & U64_MAX

    def next_u64(self) -> int:
        self.state = (self.state + 0x9E37_79B9_7F4A_7C15) & U64_MAX
        z = self.state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & U64_MAX
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & U64_MAX
        return z ^ (z >> 31)

    def bounded(self, n: int) -> int:
        threshold = (U64_MAX + 1 - n) % n
        while True:
            x = self.next_u64()
            if x >= threshold:
                return x % n

    def unit(self) -> float:
        return (self.next_u64() >> 11) / float(1 << 53)


def _assert_audio_hygienic(buf: list[float]) -> None:
    for s in buf:
        assert math.isfinite(s), f"non-finite sample {s}"
        assert -1.0 <= s <= 1.0, f"sample {s} out of [-1, 1]"
        assert s == 0.0 or abs(s) >= SUBNORMAL_THRESHOLD, f"subnormal sample {s:e}"
        if s == 0.0:
            assert not math.copysign(1.0, s) < 0.0, "negative zero emitted"


def test_pbt_all_instruments_passive_bounded_and_deterministic() -> None:
    rng = _SplitMix64(0x1D04_BEEF_CAFE_0001)
    tabla_strokes = (
        TablaStroke.DHA,
        TablaStroke.DHIN,
        TablaStroke.TIT,
        TablaStroke.TIRAKIT,
    )
    mridangam_strokes = tuple(MridangamStroke)
    pakhawaj_strokes = tuple(PakhawajStroke)
    ghatam_strokes = tuple(GhatamStroke)
    kanjira_strokes = tuple(KanjiraStroke)
    dholak_strokes = tuple(DholakStroke)

    for _ in range(40):
        sr = 8_000.0 + rng.unit() * 184_000.0
        max_f = min(sr * 0.30, 1_200.0)
        f_treble = 120.0 + rng.unit() * max(max_f - 120.0, 40.0)
        f_bass = 45.0 + rng.unit() * 100.0
        seed = rng.next_u64()

        t_cfg = TablaConfig(
            dayan=DayanConfig(
                fundamental_hz=f_treble,
                syahi_harmonics=rng.unit(),
                damping=rng.unit(),
                seed=seed,
            ),
            bayan=BayanConfig(
                fundamental_hz=f_bass,
                cavity_hz=f_bass * 1.35,
                cavity_coupling=rng.unit() * 0.85,
                heel_pressure=rng.unit(),
                damping=rng.unit(),
                seed=seed ^ 1,
            ),
            dayan_level=0.5 + rng.unit(),
            bayan_level=0.5 + rng.unit(),
        )
        t1 = Tabla(sr, t_cfg)
        t2 = Tabla(sr, t_cfg)
        ts = tabla_strokes[rng.bounded(len(tabla_strokes))]
        vel = 0.1 + rng.unit() * 0.9
        t1.trigger(ts, vel)
        t2.trigger(ts, vel)
        b1 = [0.0] * 512
        b2 = [0.0] * 512
        t1.render_block(b1)
        t2.render_block(b2)
        assert b1 == b2
        _assert_audio_hygienic(b1)
        assert t1.max_pole_radius() < 1.0

        m = Mridangam(
            sr,
            MridangamConfig(
                treble_hz=f_treble,
                bass_hz=f_bass,
                cavity_hz=f_bass * 1.3,
                cavity_coupling=rng.unit() * 0.85,
                gumki_pressure=rng.unit(),
                damping=rng.unit(),
                seed=seed,
            ),
        )
        m.trigger(mridangam_strokes[rng.bounded(len(mridangam_strokes))], vel)
        m.render_block(b1)
        _assert_audio_hygienic(b1)
        assert m.max_pole_radius() < 1.0

        p = Pakhawaj(
            sr,
            PakhawajConfig(
                dayan_hz=f_treble * 0.7,
                bayan_hz=f_bass,
                cavity_hz=f_bass * 1.3,
                cavity_coupling=rng.unit() * 0.85,
                gumki_pressure=rng.unit(),
                damping=rng.unit(),
                seed=seed,
            ),
        )
        p.trigger(pakhawaj_strokes[rng.bounded(len(pakhawaj_strokes))], vel)
        p.render_block(b1)
        _assert_audio_hygienic(b1)
        assert p.max_pole_radius() < 1.0

        g = Ghatam(
            sr,
            GhatamConfig(
                shell_hz=f_treble,
                cavity_hz=f_bass,
                cavity_coupling=rng.unit() * 0.85,
                gumki_pressure=rng.unit(),
                damping=rng.unit(),
                seed=seed,
            ),
        )
        g.trigger(ghatam_strokes[rng.bounded(len(ghatam_strokes))], vel)
        g.render_block(b1)
        _assert_audio_hygienic(b1)
        assert g.max_pole_radius() < 1.0

        k = Kanjira(
            sr,
            KanjiraConfig(
                fundamental_hz=f_bass,
                pitch_bend=rng.unit(),
                jingle_mix=rng.unit(),
                damping=rng.unit(),
                seed=seed,
            ),
        )
        k.trigger(kanjira_strokes[rng.bounded(len(kanjira_strokes))], vel)
        k.render_block(b1)
        _assert_audio_hygienic(b1)
        assert k.max_pole_radius() < 1.0

        d = Dholak(
            sr,
            DholakConfig(
                chaati_hz=f_treble,
                dugga_hz=f_bass,
                cavity_hz=f_bass * 1.3,
                cavity_coupling=rng.unit() * 0.85,
                bass_bend=rng.unit(),
                damping=rng.unit(),
                seed=seed,
            ),
        )
        d.trigger(dholak_strokes[rng.bounded(len(dholak_strokes))], vel)
        d.render_block(b1)
        _assert_audio_hygienic(b1)
        assert d.max_pole_radius() < 1.0


def test_pbt_bol_parser_and_tala_renderer_invariants() -> None:
    rng = _SplitMix64(0x1D04_1234_5678_9ABC)
    syllables = (
        "Dha",
        "Dhin",
        "Tin",
        "Ta",
        "Na",
        "Tun",
        "Te",
        "Ti",
        "Re",
        "Ge",
        "Ke",
        "Kat",
        "Tit",
        "Tirakit",
        "Tha",
        "Thom",
        "Nam",
        "Chapu",
        "Gumki",
        "Ki",
        "Ra",
        "-",
    )

    for iteration in range(40):
        parts: list[str] = []
        beats = 4 + rng.bounded(12)
        for b in range(beats):
            if b > 0 and b % 4 == 0:
                parts.append(" | ")
            elif b > 0:
                parts.append(" ")
            if rng.bounded(4) == 0:
                sub = 2 + rng.bounded(4)
                inner = " ".join(
                    syllables[rng.bounded(len(syllables))] for _ in range(sub)
                )
                parts.append(f"[{inner}]")
            else:
                parts.append(syllables[rng.bounded(len(syllables))])
        expr = "".join(parts)

        seq = parse_bols(expr)
        assert len(seq.events) <= MAX_BOL_TOKENS
        assert abs(seq.total_beats - float(beats)) < 1e-9
        for idx in range(len(seq.events) - 1):
            assert seq.events[idx + 1].beat_offset >= seq.events[idx].beat_offset

        sr = 24_000.0 + rng.unit() * 24_000.0
        tempo = MIN_TEMPO_BPM + rng.unit() * (MAX_TEMPO_BPM - MIN_TEMPO_BPM)
        mod = iteration % 6
        if mod == 0:
            inst = PercussionInstrument.tabla_default(sr)
        elif mod == 1:
            inst = PercussionInstrument.mridangam_default(sr)
        elif mod == 2:
            inst = PercussionInstrument.pakhawaj_default(sr)
        elif mod == 3:
            inst = PercussionInstrument.ghatam_default(sr)
        elif mod == 4:
            inst = PercussionInstrument.kanjira_default(sr)
        else:
            inst = PercussionInstrument.dholak_default(sr)

        renderer = TalaRenderer(sr, tempo, expr, True, inst)
        block = [0.0] * 1_024
        for _ in range(8):
            renderer.render_block(block)
            _assert_audio_hygienic(block)
        assert renderer.max_pole_radius() < 1.0


def register_tests(suite: Suite) -> None:
    """Register every ``test_*`` function of this module into ``suite``."""
    register_namespace(suite, "indian-percussion/test_pbt", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
