from coding_adventures_test_bootstrap import Suite, register_namespace, run_main
from paint_instructions import paint_rect, paint_scene

from paint_vm_metal_native import available, render, supported_runtime


def test_runtime_probe_matches_availability() -> None:
    if supported_runtime():
        assert available()
    else:
        assert not available()


def test_render_rect_scene() -> None:
    if not available():
        # Platform skip, kept explicit.  The native Metal renderer only exists
        # on macOS arm64 (see ``supported_runtime``); everywhere else
        # ``available()`` is False and there is nothing to render with.  This
        # is the same early return the original suite had, and
        # ``test_runtime_probe_matches_availability`` above still pins down
        # that ``available()`` is False on those hosts.
        return

    scene = paint_scene(
        40,
        20,
        [paint_rect(10, 0, 20, 20, "#000000")],
        "#ffffff",
    )
    pixels = render(scene)
    assert pixels.width == 40
    assert pixels.height == 20
    assert tuple(pixels.data[0:4]) == (255, 255, 255, 255)


def register_tests(suite: Suite) -> None:
    """Register every test in this module into ``suite``."""
    register_namespace(suite, "paint-vm-metal-native", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
