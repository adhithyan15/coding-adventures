"""Writing a board program in Python.

::

    p = Program()
    led = p.gpio_open(13, "output")
    with p.repeat(5):
        p.write(led, True)
        p.sleep_ms(100)
        p.write(led, False)
        p.sleep_ms(100)
    p.close(led)
    session.upload(module_bytes=p.to_module())

None of this runs on the board.  It runs here, once, and each call writes down
the instructions it stands for.  A ``with p.repeat(...)`` block therefore
writes its body once, with a jump back; a Python ``for`` would write the body
out again for every turn.

===========================  ===============================================
Python                       words written
===========================  ===============================================
``led = p.gpio_open(2)``     ``push_u8:2 push_u8:1 call:gpio_open local_set:0``
``p.write(led, True)``       ``local_get:0 push_true call:gpio_write``
===========================  ===============================================

The words are the ones of the session protocol's ``upload .. asm``, and the
same Rust assembler turns them into a module and validates it.
"""

from __future__ import annotations

from collections.abc import Iterator
from contextlib import contextmanager
from typing import Any

from . import board_vm_native as _native

PIN_MODES = {"input": 0, "output": 1, "input_pullup": 2, "input_pulldown": 3}
_COUNTER_MAX = {"u8": 0xFF, "u16": 0xFFFF}
# The VM has eight local slots.
MAX_LOCALS = 8


def _check(name: str, value: Any, low: int, high: int) -> int:
    if not isinstance(value, int) or isinstance(value, bool) or not low <= value <= high:
        raise ValueError(f"{name} must be an int in {low}..{high}, got {value!r}")
    return value


def _words_for(operand: Any) -> list[str]:
    """The words that leave ``operand`` on the stack.

    A constant takes the narrowest push that holds it.
    """
    if isinstance(operand, Value):
        return list(operand.words)
    if operand is True or operand is False:
        return ["push_true" if operand else "push_false"]
    number = _check("a board value", operand, 0, 0xFFFF_FFFF)
    width = 8 if number <= 0xFF else 16 if number <= 0xFFFF else 32
    return [f"push_u{width}:{number}"]


class Value:
    """A value the board will compute."""

    def __init__(self, words: list[str]) -> None:
        self.words = tuple(words)

    def _then(self, other: Any, word: str) -> Value:
        return Value([*self.words, *_words_for(other), word])

    def __add__(self, other: Any) -> Value:
        return self._then(other, "add_u32")

    def __sub__(self, other: Any) -> Value:
        return self._then(other, "sub_u32")

    def __mul__(self, other: Any) -> Value:
        return self._then(other, "mul_u32")

    def __and__(self, other: Any) -> Value:
        return self._then(other, "and_u32")

    def __or__(self, other: Any) -> Value:
        return self._then(other, "or_u32")

    def __xor__(self, other: Any) -> Value:
        return self._then(other, "xor_u32")

    def __lshift__(self, other: Any) -> Value:
        return self._then(other, "shl_u32")

    def __rshift__(self, other: Any) -> Value:
        return self._then(other, "shr_u32")

    def __eq__(self, other: object) -> Value:  # type: ignore[override]
        return self._then(other, "eq_u32")

    def __lt__(self, other: Any) -> Value:
        return self._then(other, "lt_u32")

    __hash__ = None  # type: ignore[assignment]

    def __ne__(self, other: object) -> bool:
        raise TypeError("a board value has no !=; use (a ^ b).nonzero()")

    def __bool__(self) -> bool:
        # ``if value == 0:`` would take the branch on the host, always.
        raise TypeError("a board value is not known until the board runs")

    def nonzero(self) -> Value:
        """True when the value is not zero."""
        return Value([*self.words, "nez_u32"])

    def to_u32(self) -> Value:
        """A boolean (such as a pin level) as 0 or 1."""
        return Value([*self.words, "bool_to_u32"])


class Local(Value):
    """A local slot: reading it is a value, ``Program.set`` stores into it."""

    def __init__(self, slot: int) -> None:
        self.slot = slot
        super().__init__([f"local_get:{slot}"])


class Program:
    """A board program being written.

    ``max_stack`` declares more stack than the program needs; the assembler
    computes what it needs when this is ``None``.
    """

    def __init__(self, *, max_stack: int | None = None) -> None:
        self._max_stack = max_stack
        self._words: list[str] = []
        self._locals = 0
        self._labels = 0
        self._ended = False

    def gpio_open(self, pin: int, mode: str = "output") -> Local:
        if mode not in PIN_MODES:
            raise ValueError(f"unknown pin mode {mode!r}")
        _check("pin", pin, 0, 0xFF)
        self._emit(f"push_u8:{pin}", f"push_u8:{PIN_MODES[mode]}", "call:gpio_open")
        return self._store(self._new_local())

    def write(self, pin: Local, level: Any) -> None:
        self._emit(*pin.words, *_words_for(level), "call:gpio_write")

    def read(self, pin: Local) -> Value:
        """The pin's level, as a boolean value."""
        return Value([*pin.words, "call:gpio_read"])

    def close(self, pin: Local) -> None:
        self._emit(*pin.words, "call:gpio_close")

    def sleep_ms(self, milliseconds: int) -> None:
        _check("sleep_ms", milliseconds, 0, 0xFFFF)
        self._emit(f"push_u16:{milliseconds}", "call:time_sleep_ms")

    def var(self, initial: Any, *, width: str | None = None) -> Local:
        """A new local holding ``initial``, a constant or a value."""
        if width is None:
            self._emit(*_words_for(initial))
        else:
            bits = {"u16": 16, "u32": 32}[width]
            _check(f"a {width} constant", initial, 0, (1 << bits) - 1)
            self._emit(f"push_{width}:{initial}")
        return self._store(self._new_local())

    def set(self, local: Local, value: Any) -> None:
        self._emit(*_words_for(value))
        self._store(local)

    @contextmanager
    def repeat(self, times: int, *, counter: str = "u16") -> Iterator[Local]:
        """Run the block's instructions ``times`` times.

        The ``with`` target is the down-counter: ``times`` on the first turn,
        1 on the last.  ``counter`` is the width of the constant that loads it.
        """
        if counter not in _COUNTER_MAX:
            raise ValueError("counter must be 'u8' or 'u16'")
        _check("a repeat count", times, 1, _COUNTER_MAX[counter])
        self._emit(f"push_{counter}:{times}")
        count = self._store(self._new_local())
        self._labels += 1
        label = f"loop{self._labels}"
        self._emit(f"label:{label}")
        yield count
        self._emit(*count.words, "push_u8:1", "sub_u32")
        self._store(count)
        self._emit(*count.words, "nez_u32", f"jump_if_true:{label}")

    def return_value(self, value: Any) -> None:
        """End the program and report ``value`` in the run report."""
        self._emit(*_words_for(value), "return_top")
        self._ended = True

    def finish(self) -> Program:
        if not self._ended:
            self._words.append("halt")
            self._ended = True
        return self

    @property
    def assembly(self) -> str:
        """The assembly, as one line."""
        return " ".join(self._words)

    def to_module(self, assembler: Any = _native) -> bytes:
        """The BVM1 module.  The default assembler is Rust's ``board-vm-asm``."""
        self.finish()
        return assembler.assemble(self.assembly, self._max_stack or 0)

    def _emit(self, *words: str) -> None:
        if self._ended:
            raise ValueError("the program has already ended")
        self._words.extend(words)

    def _new_local(self) -> Local:
        if self._locals >= MAX_LOCALS:
            raise ValueError(f"a program has {MAX_LOCALS} locals")
        self._locals += 1
        return Local(self._locals - 1)

    def _store(self, local: Local) -> Local:
        self._emit(f"local_set:{local.slot}")
        return local
