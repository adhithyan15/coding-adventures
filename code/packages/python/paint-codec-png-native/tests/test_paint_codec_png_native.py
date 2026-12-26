from coding_adventures_test_bootstrap import Suite, register_namespace, run_main
from pixel_container import PixelContainer

from paint_codec_png_native import available, encode


def test_available_when_extension_is_loaded() -> None:
    assert available()


def test_encode_png() -> None:
    pixels = PixelContainer(width=1, height=1, data=bytearray([0, 0, 0, 255]))
    png = encode(pixels)
    assert png[:8] == b"\x89PNG\r\n\x1a\n"


def register_tests(suite: Suite) -> None:
    """Register every test in this module into ``suite``."""
    register_namespace(suite, "paint-codec-png-native", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
