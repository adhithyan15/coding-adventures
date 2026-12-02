from __future__ import annotations

from collections.abc import Callable, Iterator
from contextlib import contextmanager
from typing import Any

from coding_adventures_test_bootstrap import (
    PASS,
    Ctx,
    HarnessVerdict,
    Suite,
    expect,
    run_main,
)

import barcode_1d


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    def _body(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _body


@contextmanager
def _patch_attr(target: object, name: str, replacement: Any) -> Iterator[None]:
    original = getattr(target, name)
    setattr(target, name, replacement)
    try:
        yield
    finally:
        setattr(target, name, original)


def test_build_scene() -> None:
    scene = barcode_1d.build_scene("HELLO-123", symbology="code39")
    assert scene.width > 0
    assert scene.height == barcode_1d.DEFAULT_RENDER_CONFIG.bar_height
    assert scene.background == "#ffffff"


_ADDITIONAL_SYMBOLOGIES = [
    ("codabar", "40156"),
    ("code128", "Code 128"),
    ("ean13", "400638133393"),
    ("itf", "123456"),
    ("upca", "03600029145"),
]


def _check_additional_symbology(symbology: str, data: str) -> None:
    scene = barcode_1d.build_scene(data, symbology=symbology)
    assert scene.width > 0
    assert scene.metadata["symbology"]


def test_current_backend_probe() -> None:
    assert barcode_1d.current_backend() in {"metal", None}


def test_build_scene_rejects_unsupported_symbology() -> None:
    expect(lambda: barcode_1d.build_scene("HELLO-123", symbology="qr")).to_raise(
        barcode_1d.UnsupportedSymbologyError
    )


def test_render_pixels_fails_without_native_backend() -> None:
    with _patch_attr(barcode_1d, "current_backend", lambda: None):
        expect(lambda: barcode_1d.render_pixels("HELLO-123", symbology="code39")).to_raise(
            barcode_1d.BackendUnavailableError
        )


def test_render_pixels_reports_missing_native_module() -> None:
    def fake_import(_module_name: str) -> Any:
        raise ImportError("native extension missing")

    with (
        _patch_attr(barcode_1d, "current_backend", lambda: "metal"),
        _patch_attr(barcode_1d.importlib, "import_module", fake_import),
    ):
        expect(lambda: barcode_1d.render_pixels("HELLO-123", symbology="code39")).to_raise(
            barcode_1d.BackendUnavailableError
        )


def test_render_png_uses_codec_module() -> None:
    class FakeVmModule:
        @staticmethod
        def render(_scene: Any) -> Any:
            return barcode_1d.PixelContainer(
                2, 1, bytes([0, 0, 0, 255, 255, 255, 255, 255])
            )

    class FakeCodecModule:
        @staticmethod
        def encode(pixels: Any) -> bytes:
            return b"PNG:" + pixels.data

    def fake_import(module_name: str) -> Any:
        if module_name == "paint_vm_metal_native":
            return FakeVmModule()
        if module_name == "paint_codec_png_native":
            return FakeCodecModule()
        raise AssertionError(f"unexpected module import: {module_name}")

    with (
        _patch_attr(barcode_1d, "current_backend", lambda: "metal"),
        _patch_attr(barcode_1d.importlib, "import_module", fake_import),
    ):
        png = barcode_1d.render_png("HELLO-123", symbology="code39")
    assert png.startswith(b"PNG:")


def test_render_png_when_backend_is_available() -> None:
    if barcode_1d.current_backend() != "metal":
        return

    png = barcode_1d.render_png("HELLO-123", symbology="code39")
    assert png[:8] == b"\x89PNG\r\n\x1a\n"
    assert len(png) > 100


def build_suite() -> Suite:
    """Register all barcode-1d tests on a deterministic TAP v14 Suite."""
    suite = Suite()
    for fn in (
        test_build_scene,
        test_current_backend_probe,
        test_build_scene_rejects_unsupported_symbology,
        test_render_pixels_fails_without_native_backend,
        test_render_pixels_reports_missing_native_module,
        test_render_png_uses_codec_module,
        test_render_png_when_backend_is_available,
    ):
        suite.add(f"barcode-1d/{fn.__name__}", _wrap(fn))

    for symbology, data in _ADDITIONAL_SYMBOLOGIES:
        suite.add(
            f"barcode-1d/build_scene_{symbology}",
            _wrap(lambda s=symbology, d=data: _check_additional_symbology(s, d)),
        )

    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
