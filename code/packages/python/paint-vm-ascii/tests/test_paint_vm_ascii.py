from __future__ import annotations

from collections.abc import Callable

from coding_adventures_test_bootstrap import (
    PASS,
    Ctx,
    HarnessVerdict,
    Suite,
    run_main,
)
from paint_instructions import paint_rect, paint_scene
from paint_vm_ascii import AsciiOptions, __version__, render


def test_version() -> None:
    assert __version__ == "0.1.0"


def test_render_filled_rect() -> None:
    scene = paint_scene(3, 2, [paint_rect(0, 0, 2, 1, "#000000")])
    result = render(scene, AsciiOptions(scale_x=1, scale_y=1))
    assert "\u2588" in result


def test_transparent_rect_is_empty() -> None:
    scene = paint_scene(3, 2, [paint_rect(0, 0, 2, 1, "transparent")])
    result = render(scene, AsciiOptions(scale_x=1, scale_y=1))
    assert result == ""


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
    """Collect all paint_vm_ascii tests into a deterministic Suite."""
    suite = Suite()
    suite.add("test_version", _wrap(test_version))
    suite.add("test_render_filled_rect", _wrap(test_render_filled_rect))
    suite.add("test_transparent_rect_is_empty", _wrap(test_transparent_rect_is_empty))
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
