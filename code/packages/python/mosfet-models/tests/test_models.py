"""Tests for MOSFET models."""

from __future__ import annotations

import math
import re
from collections.abc import Callable, Iterator
from contextlib import contextmanager

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

from mosfet_models import (
    MOSFET,
    Level1Model,
    Level1Params,
    MosfetType,
    evaluate_level1,
)


class _Approx:
    def __init__(self, expected: float, rel: float = 1e-6, abs_tol: float = 1e-12) -> None:
        self.expected = expected
        self.rel = rel
        self.abs_tol = abs_tol

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, (int, float)):
            return False
        return math.isclose(float(other), self.expected, rel_tol=self.rel, abs_tol=self.abs_tol)

    def __repr__(self) -> str:
        return f"_Approx({self.expected!r}, rel={self.rel!r}, abs_tol={self.abs_tol!r})"


def _approx(expected: float, rel: float = 1e-6, abs_tol: float = 1e-12) -> _Approx:
    return _Approx(expected, rel=rel, abs_tol=abs_tol)


@contextmanager
def _raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
    match: str | None = None,
) -> Iterator[None]:
    try:
        yield
    except exc_type as exc:
        if match is not None and not re.search(match, str(exc)):
            raise AssertionError(
                f"Pattern {match!r} did not match {str(exc)!r}"
            ) from exc
        return
    raise AssertionError(f"Expected {exc_type} to be raised")


def make_default_nmos() -> MOSFET:
    return MOSFET(type=MosfetType.NMOS, model=Level1Model(Level1Params()))


# ---- Region detection ----


def test_cutoff_region_returns_zero_id():
    """V_GS < V_t with subthreshold disabled -> Id ≈ 0."""
    p = Level1Params(VT0=0.5, subthreshold_enable=False)
    r = evaluate_level1(p, V_GS=0.2, V_DS=1.8, V_BS=0.0)
    assert r.Id == 0.0
    assert r.region == "cutoff"


def test_subthreshold_region_returns_small_id():
    """V_GS just below V_t with subthreshold enabled -> small Id > 0."""
    p = Level1Params(VT0=0.5, subthreshold_enable=True)
    r = evaluate_level1(p, V_GS=0.4, V_DS=1.8, V_BS=0.0)
    assert r.region == "subthreshold"
    assert 0 < r.Id < 1e-6  # small but nonzero


def test_triode_region():
    """V_GS > V_t but V_DS small -> triode."""
    p = Level1Params(VT0=0.42)
    r = evaluate_level1(p, V_GS=1.8, V_DS=0.1, V_BS=0.0)
    assert r.region == "triode"
    assert r.Id > 0


def test_saturation_region():
    """V_GS > V_t and V_DS > V_GS - V_t -> saturation."""
    p = Level1Params(VT0=0.42)
    r = evaluate_level1(p, V_GS=1.8, V_DS=1.8, V_BS=0.0)
    assert r.region == "saturation"
    assert r.Id > 0


# ---- Quantitative ----


def test_saturation_id_formula():
    """In saturation: Id = (KP/2) × (W/L) × V_OV² × (1 + λ V_DS)."""
    p = Level1Params(
        VT0=0.5, KP=200e-6, W=1e-6, L=100e-9, LAMBDA=0.0, GAMMA=0.0,
        subthreshold_enable=False,
    )
    V_OV = 1.5 - 0.5  # = 1.0
    expected = (200e-6 / 2) * (1e-6 / 100e-9) * 1.0 * 1.0
    r = evaluate_level1(p, V_GS=1.5, V_DS=1.5, V_BS=0.0)
    assert abs(r.Id - expected) / expected < 0.01


def test_triode_id_formula():
    """Triode: Id = β × (V_OV V_DS - V_DS²/2) × (1 + λ V_DS)."""
    p = Level1Params(
        VT0=0.5, KP=200e-6, W=1e-6, L=100e-9, LAMBDA=0.0, GAMMA=0.0,
        subthreshold_enable=False,
    )
    V_OV = 1.5 - 0.5  # = 1.0
    V_DS = 0.2
    beta = 200e-6 * (1e-6 / 100e-9)
    expected = beta * (V_OV * V_DS - V_DS * V_DS / 2)
    r = evaluate_level1(p, V_GS=1.5, V_DS=V_DS, V_BS=0.0)
    assert abs(r.Id - expected) / expected < 0.01


def test_id_increases_with_vgs_in_saturation():
    p = Level1Params()
    assert p.U0 == 600.0
    r1 = evaluate_level1(p, V_GS=0.8, V_DS=1.8)
    r2 = evaluate_level1(p, V_GS=1.4, V_DS=1.8)
    assert r2.Id > r1.Id


def test_lambda_increases_id_with_vds():
    p = Level1Params(LAMBDA=0.1, subthreshold_enable=False)
    r1 = evaluate_level1(p, V_GS=1.8, V_DS=1.0)
    r2 = evaluate_level1(p, V_GS=1.8, V_DS=1.8)
    assert r2.Id > r1.Id


# ---- Body effect ----


def test_body_effect_raises_threshold():
    p_no_body = Level1Params(VT0=0.42, GAMMA=0.0, subthreshold_enable=False)
    p_with_body = Level1Params(VT0=0.42, GAMMA=0.4, subthreshold_enable=False)
    r1 = evaluate_level1(p_no_body, V_GS=1.0, V_DS=1.8, V_BS=-1.0)
    r2 = evaluate_level1(p_with_body, V_GS=1.0, V_DS=1.8, V_BS=-1.0)
    # With body effect, V_BS=-1V raises V_t -> smaller Id
    assert r2.Id < r1.Id


# ---- Small-signal parameters ----


def test_gm_in_saturation():
    """gm = β × V_OV × (1 + λ V_DS)."""
    p = Level1Params(VT0=0.5, KP=200e-6, W=1e-6, L=100e-9, LAMBDA=0.0,
                     GAMMA=0.0, subthreshold_enable=False)
    r = evaluate_level1(p, V_GS=1.5, V_DS=1.5, V_BS=0.0)
    expected_gm = 200e-6 * (1e-6 / 100e-9) * 1.0
    assert abs(r.gm - expected_gm) / expected_gm < 0.01


def test_gds_increases_with_lambda():
    p_no = Level1Params(LAMBDA=0.0, subthreshold_enable=False)
    p_yes = Level1Params(LAMBDA=0.1, subthreshold_enable=False)
    r_no = evaluate_level1(p_no, V_GS=1.8, V_DS=1.8)
    r_yes = evaluate_level1(p_yes, V_GS=1.8, V_DS=1.8)
    assert r_yes.gds > r_no.gds


def test_lateral_diffusion_uses_effective_channel_length():
    base = Level1Params(
        L=1e-6, CGBO=2e-6, subthreshold_enable=False
    )
    diffused = Level1Params(
        L=1e-6, LD=0.1e-6, CGBO=2e-6, subthreshold_enable=False
    )

    nominal = evaluate_level1(base, V_GS=1.8, V_DS=1.8)
    shortened = evaluate_level1(diffused, V_GS=1.8, V_DS=1.8)

    assert shortened.Id / nominal.Id == _approx(1.25)
    assert shortened.Cgb / nominal.Cgb == _approx(0.8)
    assert shortened.Cgs < nominal.Cgs


def test_lateral_diffusion_validates_effective_channel_length():
    for ld in (-1e-9, float("inf"), 0.5e-6):
        with _raises(
            ValueError,
            match=r"MOSFET LD must be finite and non-negative with L - 2\*LD > 0",
        ):
            evaluate_level1(Level1Params(L=1e-6, LD=ld), V_GS=1.8, V_DS=1.8)


def test_oxide_thickness_scales_intrinsic_gate_capacitance():
    def capacitance(tox):
        return evaluate_level1(
            Level1Params(W=2e-6, L=1e-6, TOX=tox),
            V_GS=1.8,
            V_DS=1.8,
        ).Cgs

    assert capacitance(50e-9) / capacitance(100e-9) == _approx(2.0)


def test_oxide_thickness_validates_positive_finite_value():
    for tox in (float("nan"), 0.0, -1e-9):
        with _raises(ValueError, match="MOSFET TOX must be finite and positive"):
            evaluate_level1(Level1Params(TOX=tox), V_GS=1.8, V_DS=1.8)


def test_surface_mobility_validates_non_negative_finite_value():
    for surface_mobility in (float("nan"), -1.0):
        with _raises(
            ValueError,
            match="MOSFET U0 must be finite and non-negative",
        ):
            evaluate_level1(
                Level1Params(U0=surface_mobility),
                V_GS=1.8,
                V_DS=1.8,
            )


def test_drain_resistance_rejects_negative_value():
    with _raises(
        ValueError,
        match="MOSFET RD must be finite and non-negative",
    ):
        evaluate_level1(Level1Params(RD=-1.0), V_GS=1.8, V_DS=1.8)


def test_source_resistance_rejects_negative_value():
    with _raises(
        ValueError,
        match="MOSFET RS must be finite and non-negative",
    ):
        evaluate_level1(Level1Params(RS=-1.0), V_GS=1.8, V_DS=1.8)


def test_sheet_resistance_rejects_negative_value():
    with _raises(
        ValueError,
        match="MOSFET RSH must be finite and non-negative",
    ):
        evaluate_level1(Level1Params(RSH=-1.0), V_GS=1.8, V_DS=1.8)


def test_drain_squares_rejects_negative_value():
    with _raises(
        ValueError,
        match="MOSFET NRD must be finite and non-negative",
    ):
        evaluate_level1(Level1Params(NRD=-1.0), V_GS=1.8, V_DS=1.8)


def test_source_squares_rejects_negative_value():
    with _raises(
        ValueError,
        match="MOSFET NRS must be finite and non-negative",
    ):
        evaluate_level1(Level1Params(NRS=-1.0), V_GS=1.8, V_DS=1.8)


def test_drain_area_scales_bottom_junction_capacitance():
    result = evaluate_level1(
        Level1Params(CBD=1.0e-12, CJ=2.0e-3, AD=3.0e-9, MJ=0.0),
        V_GS=1.8,
        V_DS=0.0,
    )
    assert result.Cbd == _approx(7.0e-12)


def test_drain_perimeter_scales_sidewall_junction_capacitance():
    result = evaluate_level1(
        Level1Params(CBD=1.0e-12, PD=3.0e-6, CJSW=2.0e-6, MJ=0.0),
        V_GS=1.8,
        V_DS=0.0,
    )
    assert result.Cbd == _approx(7.0e-12)


def test_source_area_scales_bottom_junction_capacitance():
    result = evaluate_level1(
        Level1Params(CBS=1.0e-12, CJ=2.0e-3, AS=3.0e-9, MJ=0.0),
        V_GS=1.8,
        V_DS=0.0,
    )
    assert result.Cbs == _approx(7.0e-12)


def test_source_perimeter_scales_sidewall_junction_capacitance():
    result = evaluate_level1(
        Level1Params(CBS=1.0e-12, PS=3.0e-6, CJSW=2.0e-6, MJ=0.0),
        V_GS=1.8,
        V_DS=0.0,
    )
    assert result.Cbs == _approx(7.0e-12)


def test_sidewall_grading_coefficient_shapes_reverse_bias_capacitance():
    result = evaluate_level1(
        Level1Params(PD=1.0e-6, CJSW=4.0e-6, MJ=0.0, MJSW=0.5, PB=1.0),
        V_GS=0.0,
        V_DS=1.0,
    )
    assert result.Cbd == _approx(4.0e-12 / (2.0 ** 0.5))


def test_drain_geometry_rejects_negative_values():
    cases = [
        (Level1Params(AD=-1.0), "MOSFET AD must be finite and non-negative"),
        (Level1Params(AS=-1.0), "MOSFET AS must be finite and non-negative"),
        (Level1Params(PD=-1.0), "MOSFET PD must be finite and non-negative"),
        (Level1Params(PS=-1.0), "MOSFET PS must be finite and non-negative"),
        (Level1Params(CJ=-1.0), "MOSFET CJ must be finite and non-negative"),
        (Level1Params(CJSW=-1.0), "MOSFET CJSW must be finite and non-negative"),
        (Level1Params(MJSW=-1.0), "MOSFET MJSW must be finite and non-negative"),
    ]
    for params, message in cases:
        with _raises(ValueError, match=message):
            evaluate_level1(params, V_GS=1.8, V_DS=1.8)


def test_overlap_and_bulk_capacitances_are_reported():
    p = Level1Params(
        W=2e-6,
        L=1e-6,
        CGSO=3e-10,
        CGDO=4e-10,
        CGBO=5e-10,
        CBS=6e-12,
        CBD=7e-12,
        subthreshold_enable=False,
    )
    r = evaluate_level1(p, V_GS=0.0, V_DS=0.0)

    assert r.Cgs >= 3e-10 * 2e-6
    assert r.Cgd == 4e-10 * 2e-6
    assert r.Cgb == 5e-10 * 1e-6
    assert r.Cbs == 6e-12
    assert r.Cbd == 7e-12


def test_bulk_junction_capacitance_uses_pb_mj_for_reverse_bias():
    p = Level1Params(
        CBS=4e-12,
        CBD=8e-12,
        PB=1.0,
        MJ=0.5,
        subthreshold_enable=False,
    )
    r = evaluate_level1(p, V_GS=0.0, V_DS=2.0, V_BS=-1.0)

    assert r.Cbs == _approx(4e-12 / (2.0 ** 0.5))
    assert r.Cbd == _approx(8e-12 / (4.0 ** 0.5))

def test_bulk_junction_capacitance_uses_continuous_forward_bias_transition():
    early = Level1Params(
        CBS=4e-12, PB=1.0, MJ=0.5, FC=0.4, subthreshold_enable=False
    )
    below = evaluate_level1(early, V_GS=0.0, V_DS=0.0, V_BS=0.4 - 1e-9)
    above = evaluate_level1(early, V_GS=0.0, V_DS=0.0, V_BS=0.4 + 1e-9)
    later = evaluate_level1(
        Level1Params(
            CBS=4e-12, PB=1.0, MJ=0.5, FC=0.8, subthreshold_enable=False
        ),
        V_GS=0.0,
        V_DS=0.0,
        V_BS=0.7,
    )
    transitioned = evaluate_level1(
        early, V_GS=0.0, V_DS=0.0, V_BS=0.7
    )

    assert below.Cbs == _approx(above.Cbs, rel=1e-8)
    assert later.Cbs > transitioned.Cbs


def test_bulk_junction_capacitance_rejects_invalid_forward_bias_coefficient():
    for fc in (float("nan"), -0.1, 1.0):
        with _raises(ValueError, match=r"MOSFET FC must be finite and in \[0, 1\)"):
            evaluate_level1(
                Level1Params(CBS=1e-12, FC=fc),
                V_GS=0.0,
                V_DS=0.0,
                V_BS=0.0,
            )


# ---- MOSFET wrapper ----


def test_nmos_wrapper_passes_through():
    nmos = make_default_nmos()
    r = nmos.dc(V_GS=1.8, V_DS=1.8)
    assert r.Id > 0


def test_pmos_wrapper_flips_sign():
    pmos = MOSFET(type=MosfetType.PMOS, model=Level1Model(Level1Params()))
    # Apply PMOS-style operating point: gate below source.
    r = pmos.dc(V_GS=-1.8, V_DS=-1.8)
    # PMOS with V_GS=-1.8 should produce negative Id (flowing source-to-drain).
    assert r.Id < 0
    assert r.region == "saturation"


def test_pmos_wrapper_in_cutoff():
    pmos = MOSFET(type=MosfetType.PMOS, model=Level1Model(Level1Params(
        VT0=0.42, subthreshold_enable=False
    )))
    r = pmos.dc(V_GS=-0.2, V_DS=-1.8)
    assert r.Id == 0.0
    assert r.region == "cutoff"


# ---- Edge cases ----


def test_zero_vds_returns_zero_in_triode():
    p = Level1Params(subthreshold_enable=False)
    r = evaluate_level1(p, V_GS=1.8, V_DS=0.0, V_BS=0.0)
    assert r.Id == 0.0


def test_subthreshold_id_grows_exponentially_with_vgs():
    p = Level1Params(VT0=0.5, subthreshold_enable=True, N_SUB=1.0)
    r1 = evaluate_level1(p, V_GS=0.30, V_DS=1.8, V_BS=0.0)
    r2 = evaluate_level1(p, V_GS=0.35, V_DS=1.8, V_BS=0.0)
    # 50 mV / V_T(0.0259) = 1.93; exp(1.93) ≈ 6.9
    ratio = r2.Id / r1.Id
    assert 5.0 < ratio < 10.0


def test_default_params_match_spec():
    p = Level1Params()
    assert p.VT0 == 0.42
    assert p.KP == 220e-6
    assert p.W == 1e-6
    assert p.L == 130e-9
    assert p.JS == 0.0
    assert p.KF == 0.0
    assert p.AF == 1.0


def test_rejects_negative_bulk_junction_saturation_current_density():
    with _raises(ValueError, match="MOSFET JS must be finite and non-negative"):
        evaluate_level1(Level1Params(JS=-1.0), V_GS=1.0, V_DS=1.0)


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def build_suite() -> Suite:
    """Collect all mosfet-models tests into one deterministic Suite."""
    suite = Suite()
    for name, obj in list(globals().items()):
        if name.startswith("test_") and callable(obj):
            suite.add(name, _wrap(obj))
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
