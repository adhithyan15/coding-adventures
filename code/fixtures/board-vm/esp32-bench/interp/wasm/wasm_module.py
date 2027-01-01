"""BVM21: check a workload's WebAssembly module, and embed it as C.

    python3 wasm_module.py check <module.wasm>
    python3 wasm_module.py header <module.wasm> <out.h> [--writable]

A workload module may hold only what a benchmark workload needs, so that no
runtime is measured doing something the others are not asked to do. `check`
reads the binary (it does not trust the compiler's flags to have produced
it) and refuses, with exit status 1 and every reason, a module that has:

* an import other than the five effects of workloads/bvm_imports.h, or one
  of them with another signature;
* no exported function "workload" of type [] -> [] or [] -> [i32], or any
  other export than it and the linker's "memory";
* a linear memory with an initial size other than 0 pages (the workloads
  use none: every value lives in locals), or more than one memory;
* a start function, a data segment, an element segment, a global, a table
  of more than one entry, or a section this reader does not know. (wasm-ld
  always emits a one-entry function table whose only entry is null; with
  no element segment nothing can be called through it.)

`header` writes the module as a C array (bvm_wasm_module, of
bvm_wasm_module_len bytes) after checking it, with its size and SHA-256 in a
comment. With --writable the array is not const: WAMR's loader requires a
buffer it may modify. Run with python3 -I; it imports nothing outside the
standard library and reads only the file it is given.

The binary format, in brief (WebAssembly core specification, section 5):

    magic "\\0asm", version 1, then sections: id (1 byte), size (LEB128),
    body. Numbers are unsigned LEB128: 7 bits a byte, low first, the top
    bit set on every byte but the last.
"""

from __future__ import annotations

import hashlib
import sys
from pathlib import Path

# The five effects (workloads/bvm_imports.h): name -> (params, results), as
# WebAssembly value type codes. 0x7F is i32.
I32 = 0x7F
IMPORTS = {
    "gpio_open": ((I32, I32), ()),
    "gpio_write": ((I32, I32), ()),
    "gpio_read": ((I32,), (I32,)),
    "gpio_close": ((I32,), ()),
    "sleep_ms": ((I32,), ()),
}
WORKLOAD_TYPES = {((), ()), ((), (I32,))}

SECTION_NAMES = {
    0: "custom",
    1: "type",
    2: "import",
    3: "function",
    4: "table",
    5: "memory",
    6: "global",
    7: "export",
    8: "start",
    9: "element",
    10: "code",
    11: "data",
    12: "data count",
}


class Reader:
    """A cursor over bytes that refuses to read past the end."""

    def __init__(self, data: bytes):
        self.data, self.pos = data, 0

    def byte(self) -> int:
        if self.pos >= len(self.data):
            raise ValueError("truncated")
        b = self.data[self.pos]
        self.pos += 1
        return b

    def uleb(self) -> int:
        """An unsigned LEB128 u32: at most 5 bytes, at most 2^32 - 1.

        The fifth byte may carry only 4 more bits; a longer encoding, or a
        value past 32 bits, is not a u32 and the module is refused (a
        runtime might read it differently from this check).
        """
        result = 0
        for shift in (0, 7, 14, 21, 28):
            b = self.byte()
            result |= (b & 0x7F) << shift
            if not b & 0x80:
                if result > 0xFFFFFFFF:
                    raise ValueError("LEB128 number above 2^32 - 1")
                return result
        raise ValueError("LEB128 number too long")

    def take(self, n: int) -> bytes:
        if n < 0 or self.pos + n > len(self.data):
            raise ValueError("truncated")
        out = self.data[self.pos : self.pos + n]
        self.pos += n
        return out

    def name(self) -> str:
        return self.take(self.uleb()).decode("utf-8")

    def done(self) -> bool:
        return self.pos == len(self.data)


def limits_flags(body: Reader) -> int:
    """A table's or memory's limits flags: 0 (minimum) or 1 (and maximum).

    Other values (shared memory, 64-bit memory) are proposals a runtime may
    read differently, so they are refused rather than skipped.
    """
    flags = body.byte()
    if flags not in (0, 1):
        raise ValueError(f"limits flags {flags:#x}, not 0 or 1")
    return flags


def problems(data: bytes, *, sensor: bool = False) -> list[str]:
    """Every reason the module is not a workload module; empty if it is."""
    try:
        return _problems(data, sensor=sensor)
    except (ValueError, UnicodeDecodeError) as e:
        return [f"malformed module: {e}"]


def _problems(data: bytes, *, sensor: bool) -> list[str]:
    r = Reader(data)
    allowed = IMPORTS
    if sensor:
        allowed = {
            "sensor_open": ((), (I32,)),
            "sensor_write": ((I32, I32, I32), (I32,)),
            "sensor_read_u8": ((I32,), (I32,)),
            "sensor_close": ((), (I32,)),
            "sleep_ms": ((I32,), ()),
        }
    pending = set(allowed)
    if r.take(4) != b"\0asm" or r.take(4) != b"\x01\0\0\0":
        return ["not a WebAssembly version 1 module"]
    found: list[str] = []
    types: list[tuple[tuple[int, ...], tuple[int, ...]]] = []
    imported_functions = 0
    function_types: list[int] = []
    exports: dict[str, tuple[int, int]] = {}
    memories = 0
    seen: set[int] = set()
    while not r.done():
        sid = r.byte()
        body = Reader(r.take(r.uleb()))
        if sid not in SECTION_NAMES:
            found.append(f"unknown section id {sid}")
            continue
        if sid != 0:
            if sid in seen:
                found.append(f"two {SECTION_NAMES[sid]} sections")
            seen.add(sid)
        if sid == 0:
            body.name()  # custom sections (names, producers) carry no code
            continue
        # Each section this check reads must be read to its end: bytes left
        # over mean the check and a runtime disagree about what it holds.
        must_end = True
        if sid == 1:
            for _ in range(body.uleb()):
                if body.byte() != 0x60:
                    raise ValueError("function type without 0x60")
                params = tuple(body.byte() for _ in range(body.uleb()))
                results = tuple(body.byte() for _ in range(body.uleb()))
                types.append((params, results))
        elif sid == 2:
            for _ in range(body.uleb()):
                module, name, kind = body.name(), body.name(), body.byte()
                if kind != 0:
                    found.append(f"import {module}.{name} is not a function")
                    raise ValueError("cannot read a non-function import")
                index = body.uleb()
                imported_functions += 1
                sig = types[index] if index < len(types) else None
                if sensor and name not in pending:
                    found.append(f"unexpected or duplicate sensor import {name}")
                pending.discard(name)
                if module != "bvm" or name not in allowed:
                    found.append(f"import {module}.{name} is not a bvm effect")
                elif sig != allowed[name]:
                    found.append(
                        f"import bvm.{name} has type {sig}, not {allowed[name]}"
                    )
        elif sid == 3:
            function_types = [body.uleb() for _ in range(body.uleb())]
        elif sid == 4:
            for _ in range(body.uleb()):
                body.byte()  # element type
                flags, minimum = limits_flags(body), body.uleb()
                if flags & 1:
                    body.uleb()
                if minimum > 1:
                    found.append(f"a table with {minimum} entries")
        elif sid == 5:
            count = body.uleb()
            memories += count
            for _ in range(count):
                flags, minimum = limits_flags(body), body.uleb()
                if flags & 1:
                    body.uleb()
                if minimum:
                    found.append(f"linear memory of {minimum} pages, not 0")
        elif sid == 7:
            for _ in range(body.uleb()):
                name, kind, index = body.name(), body.byte(), body.uleb()
                if name in exports:
                    found.append(f"export {name!r} appears twice")
                exports[name] = (kind, index)
        elif sid in (6, 8, 9, 11) and (sid == 8 or body.uleb()):
            found.append(f"a {SECTION_NAMES[sid]} section")
            must_end = False  # refused already; its entries are not read
        else:
            # code (10) and data count (12) are read by the runtimes, not here.
            must_end = sid in (6, 9, 11)  # an empty one: just its count
        if must_end and not body.done():
            raise ValueError(f"bytes left over in the {SECTION_NAMES[sid]} section")
    if sensor and pending:
        found.append(f"missing sensor imports {sorted(pending)}")
    if memories > 1:
        found.append(f"{memories} memories")
    workload = exports.get("workload")
    if workload is None or workload[0] != 0:
        found.append('no exported function "workload"')
    else:
        local = workload[1] - imported_functions
        sig = (
            types[function_types[local]]
            if 0 <= local < len(function_types) and function_types[local] < len(types)
            else None
        )
        if sig not in WORKLOAD_TYPES or (sensor and sig != ((), (I32,))):
            found.append(f'"workload" has type {sig}, not [] -> [] or [] -> [i32]')
    for name, (kind, _) in exports.items():
        if name not in ("workload", "memory") or (name == "memory" and kind != 2):
            found.append(f"unexpected export {name!r}")
    return found


def header(data: bytes, writable: bool) -> str:
    digest = hashlib.sha256(data).hexdigest()
    storage = "" if writable else "const "
    rows = [
        "  " + ", ".join(f"0x{b:02x}" for b in data[i : i + 12]) + ","
        for i in range(0, len(data), 12)
    ]
    return "\n".join(
        [
            f"/* Generated by wasm_module.py: a workload module, {len(data)} bytes,",
            f"   SHA-256 {digest}. */",
            "#ifndef BVM_WASM_MODULE_H",
            "#define BVM_WASM_MODULE_H",
            f"static {storage}unsigned char bvm_wasm_module[] = {{",
            *rows,
            "};",
            f"static const unsigned int bvm_wasm_module_len = {len(data)}u;",
            "#endif",
            "",
        ]
    )


def main(argv: list[str]) -> int:
    if len(argv) >= 3 and argv[1] in ("check", "header"):
        data = Path(argv[2]).read_bytes()
        found = problems(data)
        for p in found:
            print(f"{argv[2]}: {p}", file=sys.stderr)
        if found:
            return 1
        if argv[1] == "check" and len(argv) == 3:
            return 0
        if argv[1] == "header" and len(argv) in (4, 5):
            writable = argv[4:] == ["--writable"]
            if len(argv) == 5 and not writable:
                print(__doc__, file=sys.stderr)
                return 2
            Path(argv[3]).write_text(header(data, writable))
            return 0
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
