"""Tests for paint_instructions."""

from __future__ import annotations

from collections.abc import Callable

from coding_adventures_test_bootstrap import (
    PASS,
    Ctx,
    HarnessVerdict,
    Suite,
    run_main,
)
from paint_instructions import PaintScene, paint_rect, paint_scene


def test_rect_builder() -> None:
    rect = paint_rect(1, 2, 3, 4, metadata={"role": "bar"})
    assert rect.kind == "rect"
    assert rect.metadata["role"] == "bar"


def test_scene_builder() -> None:
    scene = paint_scene(10, 20, [paint_rect(0, 0, 5, 6)])
    assert isinstance(scene, PaintScene)
    assert scene.width == 10
    assert scene.height == 20


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def build_suite() -> Suite:
    """Collect all paint_instructions tests into a deterministic Suite."""
    suite = Suite()
    suite.add("test_rect_builder", _wrap(test_rect_builder))
    suite.add("test_scene_builder", _wrap(test_scene_builder))
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
