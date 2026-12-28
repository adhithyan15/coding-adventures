"""Host test of the BVM21 MicroPython workloads.

Each workload exists three times (bytecode, native, viper) and must do
exactly what the independent oracle (../../oracle.py) says every BVM20 build
does. The board runs them under MicroPython; this test runs the same source
under CPython, so a wrong edit to any variant fails here before it costs a
flash and a run.

CPython has no MicroPython, so the test supplies what the source imports,
through the globals it is executed with (nothing global is patched):

| Name           | On the board                     | Here                            |
| -------------- | -------------------------------- | ------------------------------- |
| `micropython`  | the emitter decorators           | decorators that change nothing  |
| `bvmbench`     | the C module's effect hooks      | hooks that record (kind, pin, arg) |
| `uint`         | viper's 32-bit machine integer   | `U32`, which wraps at 2**32     |

What it cannot check: the emitters themselves (that `@micropython.viper`
compiles this source the same way). The board run checks that, against the
same oracle, in analyze.py.

Run: python3 test_workloads.py
"""

from __future__ import annotations

import builtins
import importlib.util
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent


def _load_oracle():
    # Loaded from its file, so no import path is changed for anyone else.
    spec = importlib.util.spec_from_file_location(
        "oracle", HERE.parents[1] / "oracle.py"
    )
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


oracle = _load_oracle()

WORKLOADS = ("toggle", "mix", "pulse")
VARIANTS = ("bytecode", "native", "viper")
MASK = 0xFFFF_FFFF


class U32:
    """Viper's uint: an unsigned 32-bit integer whose arithmetic wraps."""

    __slots__ = ("v",)

    def __init__(self, v):
        self.v = int(v) & MASK

    def _op(self, other, f):
        return U32(f(self.v, int(other)))

    def __add__(self, o):
        return self._op(o, lambda a, b: a + b)

    __radd__ = __add__

    def __mul__(self, o):
        return self._op(o, lambda a, b: a * b)

    __rmul__ = __mul__

    def __xor__(self, o):
        return self._op(o, lambda a, b: a ^ b)

    def __rshift__(self, o):
        return self._op(o, lambda a, b: a >> b)

    def __int__(self):
        return self.v

    __index__ = __int__


class FakeBoard:
    """The bvmbench hooks, recording effects as the bench core numbers them,
    and refusing what the C module refuses."""

    def __init__(self):
        self.events = []
        self.open = {}

    def gpio_open(self, pin, mode):
        if pin in self.open or mode not in (1, 2):
            raise OSError("EINVAL")
        self.open[pin] = mode
        self.events.append((1, pin, mode))

    def gpio_write(self, pin, level):
        level = int(level)
        if self.open.get(pin) != 1 or level not in (0, 1):
            raise OSError("EINVAL")
        self.events.append((2, pin, level))

    def gpio_read(self, pin):
        if self.open.get(pin) != 2:
            raise OSError("EINVAL")
        self.events.append((3, pin, 1))  # a pull-up with nothing attached
        return 1

    def gpio_close(self, pin):
        if pin not in self.open:
            raise OSError("EINVAL")
        del self.open[pin]
        self.events.append((4, pin, 0))

    def sleep_ms(self, ms):
        if ms < 0:
            raise OSError("EINVAL")
        self.events.append((5, 0, ms))


class Namespace:
    def __init__(self, **attrs):
        self.__dict__.update(attrs)


def load(workload: str, board: FakeBoard) -> dict:
    """Execute a workload's source with fake imports; return its globals."""
    return load_source((HERE / "workloads" / f"{workload}.py").read_text(), board)


def load_source(src: str, board: FakeBoard | None = None) -> dict:
    """Execute source with the board's imports faked; return its globals."""
    board = board or FakeBoard()
    fakes = {
        "micropython": Namespace(native=lambda f: f, viper=lambda f: f),
        "bvmbench": board,
    }

    def fake_import(name, *args, **kwargs):
        if name in fakes:
            return fakes[name]
        raise ImportError(f"the board has no module {name}")

    env = {"__builtins__": dict(vars(builtins), __import__=fake_import, uint=U32)}
    # Only this repository's workload files and this file's own literals are
    # executed, never input from outside.
    exec(compile(src, "<source>", "exec"), env)  # noqa: S102
    return env


def run(workload: str, variant: str, board: FakeBoard | None = None):
    """(effects, return) of one variant, in the oracle's terms."""
    board = board or FakeBoard()
    result = load(workload, board)[f"workload_{variant}"]()
    ret = (0, 0) if result is None else (4, int(result) & MASK)
    return board.events, ret


class Workloads(unittest.TestCase):
    def test_every_variant_matches_the_oracle(self):
        for wl in WORKLOADS:
            for v in VARIANTS:
                with self.subTest(workload=wl, variant=v):
                    self.assertEqual(run(wl, v), oracle.expected(wl))

    def test_every_variant_leaves_every_pin_closed(self):
        for wl in WORKLOADS:
            for v in VARIANTS:
                board = FakeBoard()
                run(wl, v, board)
                self.assertEqual(board.open, {}, f"{wl} {v}")

    def test_the_viper_type_wraps(self):
        # Negative control for U32: without the wrap, mix's viper variant
        # would diverge from the oracle, so this test is what makes the
        # comparison above mean something for viper.
        self.assertEqual(int(U32(MASK) + 1), 0)
        self.assertEqual(int(U32(0x8000_0000) * 2), 0)

    def test_a_workload_cannot_import_what_the_board_lacks(self):
        with self.assertRaises(ImportError):
            load_source("import os\n")

    def test_the_fake_board_refuses_what_the_module_refuses(self):
        board = FakeBoard()
        with self.assertRaises(OSError):
            board.gpio_write(2, 1)  # not open
        board.gpio_open(2, 1)
        with self.assertRaises(OSError):
            board.gpio_write(2, 2)  # not a level
        with self.assertRaises(OSError):
            board.gpio_read(2)  # an output
        with self.assertRaises(OSError):
            board.gpio_open(2, 1)  # already open
        with self.assertRaises(OSError):
            board.sleep_ms(-1)

    def test_a_changed_variant_is_caught(self):
        # Negative control: one edited constant must fail the oracle check.
        src = (HERE / "workloads" / "toggle.py").read_text()
        board = FakeBoard()
        env = load_source(
            src.replace("range(500, 0, -1)", "range(499, 0, -1)", 1), board
        )
        env["workload_bytecode"]()
        self.assertNotEqual((board.events, (0, 0)), oracle.expected("toggle"))


def _load_disassemble():
    spec = importlib.util.spec_from_file_location(
        "disassemble", HERE / "disassemble.py"
    )
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class Disassembly(unittest.TestCase):
    """disassemble.py lists only `workload_bytecode`, with its imports."""

    def test_each_workload_reduces_to_its_bytecode_function(self):
        extract = _load_disassemble().bytecode_module
        for path in sorted((HERE / "workloads").glob("*.py")):
            if path.stem == "main_template":
                continue
            module = extract(path.read_text())
            self.assertIn("def workload_bytecode", module, path.name)
            self.assertNotIn("workload_native", module, path.name)
            self.assertNotIn("workload_viper", module, path.name)
            self.assertNotIn("micropython", module, path.name)
            compile(module, path.name, "exec")

    def test_a_missing_or_decorated_function_is_refused(self):
        extract = _load_disassemble().bytecode_module
        with self.assertRaises(SystemExit):
            extract("import bvmbench\n")
        with self.assertRaises(SystemExit):
            extract("@micropython.native\ndef workload_bytecode():\n    pass\n")


if __name__ == "__main__":
    unittest.main()
