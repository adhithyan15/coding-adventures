from __future__ import annotations

import re
import sys

from coding_adventures_test_bootstrap import (
    Suite,
    parametrize,
    raises,
    register_namespace,
    run_main,
)

import window_native as window_native_module
from window_native import (
    LogicalSize,
    PhysicalSize,
    RenderTargetKind,
    SurfacePreference,
    WindowError,
    create_window,
)


def test_surface_preference_values_match_shared_contract() -> None:
    assert SurfacePreference.DEFAULT == 0
    assert SurfacePreference.METAL == 1
    assert SurfacePreference.DIRECT2D == 2
    assert SurfacePreference.CAIRO == 3
    assert SurfacePreference.CANVAS2D == 4


def test_render_target_kind_strings_are_stable() -> None:
    assert RenderTargetKind.APPKIT.value == "appkit"
    assert RenderTargetKind.WIN32.value == "win32"
    assert RenderTargetKind.BROWSER_CANVAS.value == "browser-canvas"


INVALID_SIZES = [
    (-1.0, 240.0),
    (320.0, -1.0),
    (float("inf"), 240.0),
    (320.0, float("nan")),
]


def check_create_window_rejects_invalid_sizes_before_native_boundary(
    width: float,
    height: float,
) -> None:
    with raises(WindowError, match="finite, non-negative"):
        create_window(width=width, height=height, visible=False)


def test_create_hidden_window_and_query_basic_state() -> None:
    if sys.platform != "darwin":
        # Platform skip: this smoke path needs a real AppKit window, so it only
        # runs on macOS.  Not run on Linux/Windows.
        return
    window = create_window(
        title="Python window-native smoke test",
        width=320.0,
        height=240.0,
        preferred_surface=SurfacePreference.METAL,
        visible=False,
    )

    try:
        assert window.id() >= 1
        assert window.logical_size() == LogicalSize(320.0, 240.0)
        assert window.physical_size() == PhysicalSize(320, 240)
        assert window.scale_factor() == 1.0
        assert window.render_target_kind() is RenderTargetKind.APPKIT
        window.set_title("Updated from the test suite")
        window.request_redraw()
        window.set_visible(False)
        window.close()
        window.close()
    finally:
        window.close()


def test_create_window_raises_on_unsupported_platforms() -> None:
    if sys.platform == "darwin":
        # Platform skip: macOS supports windows, so the unsupported-platform
        # error is only checked on non-macOS hosts.
        return
    with raises(WindowError, match=re.compile("only wired for AppKit|only available on Apple")):
        create_window(title="unsupported")


BAD_WIDTHS = ["wide", object(), None]


def check_create_window_rejects_non_numeric_widths(
    bad_width: object,
) -> None:
    with raises(TypeError, match="width must be numeric"):
        create_window(width=bad_width, height=120.0)


def test_module_exports_remain_stable() -> None:
    assert window_native_module.__all__ == [
        "LogicalSize",
        "PhysicalSize",
        "RenderTargetKind",
        "SurfacePreference",
        "Window",
        "WindowError",
        "create_window",
    ]


def register_tests(suite: Suite) -> None:
    """Register every test in this module into ``suite``."""
    register_namespace(suite, "window-native", globals())
    parametrize(
        suite,
        "window-native/test_create_window_rejects_invalid_sizes",
        INVALID_SIZES,
        check_create_window_rejects_invalid_sizes_before_native_boundary,
        ids=["neg_width", "neg_height", "inf_width", "nan_height"],
    )
    parametrize(
        suite,
        "window-native/test_create_window_rejects_non_numeric_widths",
        BAD_WIDTHS,
        check_create_window_rejects_non_numeric_widths,
        ids=["str", "object", "none"],
    )


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
