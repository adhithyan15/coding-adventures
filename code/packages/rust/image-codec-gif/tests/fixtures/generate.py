#!/usr/bin/env python3
"""Regenerate and verify the GIF interoperability fixtures (IC07 §13, #23224).

Two directories, two directions:

* ``independent/NAME.gif``  written by an encoder that is NOT this crate
  (Pillow or ImageMagick).  ``NAME.gray`` is what Pillow decodes it to, one
  byte per pixel.  These test our decoder.
* ``encoder/NAME.gif``      written by ``encode_gif`` from the same pixels.
  This script does not write them; ``--verify`` checks that two decoders that
  are NOT this crate (Pillow, and giflib through ctypes) read them exactly.
  These test our encoder.

Usage (from the crate directory):
    python3 tests/fixtures/generate.py            # rewrite independent/
    python3 tests/fixtures/generate.py --verify   # check encoder/
"""

import ctypes
import ctypes.util
import pathlib
import subprocess
import sys

from PIL import Image

HERE = pathlib.Path(__file__).resolve().parent
INDEPENDENT = HERE / "independent"
ENCODER = HERE / "encoder"


def xorshift(seed):
    """The 32-bit xorshift generator used by the #23224 reproduction."""
    state = seed
    while True:
        state ^= (state << 13) & 0xFFFFFFFF
        state ^= state >> 17
        state ^= (state << 5) & 0xFFFFFFFF
        yield state


def cases():
    """Yield (name, tool, width, height, gray_bytes).

    Gray values are spread over 0..255 so that every level is distinct.
    Order matters: one generator is shared across all noise images.
    """
    rng = xorshift(7)

    def noise(w, h, levels):
        return bytes((next(rng) % levels) * 255 // (levels - 1) for _ in range(w * h))

    # ImageMagick picks a small lzw_minimum_code_size for few colours, so
    # these cross every width from 3 bits upward.
    yield "magick-4x16", "magick", 16, 16, noise(16, 16, 4)
    yield "magick-4x100", "magick", 100, 100, noise(100, 100, 4)
    yield "magick-4x200", "magick", 200, 200, noise(200, 200, 4)
    # ImageMagick quantizes gray input to at most 64 levels.
    yield "magick-64x100", "magick", 100, 100, noise(100, 100, 64)
    # Pillow always uses lzw_minimum_code_size 8: widths 9, 10, 11, 12.
    yield "pillow-ramp16", "pillow", 16, 16, bytes((i * 97) % 256 for i in range(256))
    yield "pillow-solid200", "pillow", 200, 200, bytes([128]) * 40000
    yield "pillow-noise32", "pillow", 32, 32, noise(32, 32, 256)
    yield "pillow-noise48", "pillow", 48, 48, noise(48, 48, 256)
    yield "pillow-noise100", "pillow", 100, 100, noise(100, 100, 256)


def pillow_gray(path):
    with Image.open(path) as image:
        return image.size, image.convert("RGB").convert("L").tobytes()


def giflib_gray(path):
    """Decode the first frame with giflib (DGifSlurp) and return gray bytes."""
    lib = ctypes.CDLL(ctypes.util.find_library("gif") or "libgif.so.7")

    class Color(ctypes.Structure):
        _fields_ = [("r", ctypes.c_ubyte), ("g", ctypes.c_ubyte), ("b", ctypes.c_ubyte)]

    class ColorMap(ctypes.Structure):
        _fields_ = [("count", ctypes.c_int), ("bits", ctypes.c_int),
                    ("sort", ctypes.c_bool), ("colors", ctypes.POINTER(Color))]

    class ImageDesc(ctypes.Structure):
        _fields_ = [("left", ctypes.c_int), ("top", ctypes.c_int),
                    ("width", ctypes.c_int), ("height", ctypes.c_int),
                    ("interlace", ctypes.c_bool), ("colormap", ctypes.POINTER(ColorMap))]

    class SavedImage(ctypes.Structure):
        _fields_ = [("desc", ImageDesc), ("raster", ctypes.POINTER(ctypes.c_ubyte)),
                    ("ext_count", ctypes.c_int), ("ext", ctypes.c_void_p)]

    class GifFile(ctypes.Structure):
        _fields_ = [("swidth", ctypes.c_int), ("sheight", ctypes.c_int),
                    ("sres", ctypes.c_int), ("sbg", ctypes.c_int),
                    ("aspect", ctypes.c_ubyte), ("scolormap", ctypes.POINTER(ColorMap)),
                    ("image_count", ctypes.c_int), ("image", ImageDesc),
                    ("saved", ctypes.POINTER(SavedImage))]

    lib.DGifOpenFileName.restype = ctypes.POINTER(GifFile)
    error = ctypes.c_int(0)
    gif = lib.DGifOpenFileName(str(path).encode(), ctypes.byref(error))
    assert gif, f"giflib cannot open {path}: {error.value}"
    assert lib.DGifSlurp(gif) == 1, f"giflib cannot decode {path}"
    saved = gif.contents.saved[0]
    palette = gif.contents.scolormap.contents.colors
    size = saved.desc.width * saved.desc.height
    pixels = bytes(palette[saved.raster[i]].r for i in range(size))
    lib.DGifCloseFile(gif, ctypes.byref(error))
    return pixels


def generate():
    INDEPENDENT.mkdir(exist_ok=True)
    for name, tool, width, height, gray in cases():
        path = INDEPENDENT / f"{name}.gif"
        if tool == "pillow":
            Image.frombytes("L", (width, height), gray).save(path, "GIF", interlace=False)
        else:
            pgm = b"P5 %d %d 255\n" % (width, height) + gray
            subprocess.run(["convert", "pgm:-", "-strip", f"gif:{path}"], input=pgm, check=True)
        size, decoded = pillow_gray(path)
        assert size == (width, height) and decoded == gray, name
        assert giflib_gray(path) == gray, name
        (INDEPENDENT / f"{name}.gray").write_bytes(decoded)
        print(f"wrote {name} ({path.stat().st_size} bytes)")


def verify():
    failed = 0
    for name, _tool, width, height, gray in cases():
        path = ENCODER / f"{name}.gif"
        for label, decode in (("pillow", lambda p: pillow_gray(p)[1]), ("giflib", giflib_gray)):
            try:
                ok = decode(path) == gray
                detail = "" if ok else "pixels differ"
            except (AssertionError, OSError, SyntaxError, ValueError) as error:
                ok, detail = False, str(error)
            failed += not ok
            print(f"{'ok  ' if ok else 'FAIL'} {label:6} {name} {detail}")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    verify() if "--verify" in sys.argv[1:] else generate()
