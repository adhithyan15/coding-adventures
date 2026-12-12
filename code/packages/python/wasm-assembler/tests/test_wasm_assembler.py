from __future__ import annotations

import re
from collections.abc import Callable, Iterator
from contextlib import contextmanager

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main
from wasm_runtime import WasiConfig, WasiHost, WasmRuntime

from wasm_assembler import WasmAssemblerError, assemble, parse_assembly


def test_assemble_simple_function_and_run_it() -> None:
    assembly = """
.type 0 params=none results=i32
.export function answer 0
.func 0 type=0 locals=i32,i32
  i32.const 42
  local.set 1
  local.get 1
  return
  end
.endfunc
"""

    wasm_bytes = assemble(assembly)
    result = WasmRuntime().load_and_run(wasm_bytes, "answer", [])
    assert result == [42]


def test_parse_assembly_with_memory_and_data() -> None:
    assembly = """
.type 0 params=none results=i32
.memory 0 min=1 max=none
.export memory memory 0
.func 0 type=0 locals=none
  i32.const 0
  return
  end
.endfunc
.data 0 offset=0 bytes=4E,69,62
"""

    module = parse_assembly(assembly)
    assert len(module.memories) == 1
    assert module.data[0].data == b"Nib"


def test_assemble_memory_load_with_block_syntax() -> None:
    assembly = """
.type 0 params=none results=i32
.memory 0 min=1 max=none
.export function read_answer 0
.export memory memory 0
.func 0 type=0 locals=none
  block void
  end
  i32.const 0
  i32.load align=2 offset=4
  return
  end
.endfunc
.data 0 offset=4 bytes=2A,00,00,00
"""

    wasm_bytes = assemble(assembly)
    result = WasmRuntime().load_and_run(wasm_bytes, "read_answer", [])
    assert result == [42]


def test_unterminated_function_raises() -> None:
    assembly = """
.type 0 params=none results=i32
.func 0 type=0 locals=none
  i32.const 1
"""

    with _raises(WasmAssemblerError, match="unterminated"):
        parse_assembly(assembly)


def test_unknown_instruction_raises() -> None:
    assembly = """
.type 0 params=none results=i32
.func 0 type=0 locals=none
  totally.fake
.endfunc
"""

    with _raises(WasmAssemblerError, match="unknown instruction"):
        parse_assembly(assembly)


def test_parse_imported_function_and_run_it() -> None:
    assembly = """
.type 0 params=i32,i32,i32,i32 results=i32
.type 1 params=none results=i32
.import function wasi_snapshot_preview1 fd_write type=0
.memory 0 min=1 max=none
.export function _start 1
.export memory memory 0
.func 0 type=1 locals=i32,i32,i32,i32,i32
  i32.const 12
  i32.const 67
  i32.store8 align=0 offset=0
  i32.const 0
  i32.const 12
  i32.store align=2 offset=0
  i32.const 4
  i32.const 1
  i32.store align=2 offset=0
  i32.const 1
  i32.const 0
  i32.const 1
  i32.const 8
  call 0
  local.set 1
  local.get 1
  return
  end
.endfunc
"""

    output: list[str] = []
    runtime = WasmRuntime(host=WasiHost(config=WasiConfig(stdout=output.append)))
    wasm_bytes = assemble(assembly)
    assert runtime.load_and_run(wasm_bytes, "_start", []) == [0]
    assert output == ["C"]


@contextmanager
def _raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
    match: str | None = None,
) -> Iterator[None]:
    try:
        yield
    except exc_type as exc:
        if match is not None and not re.search(match, str(exc)):
            raise AssertionError(
                f"Pattern {match!r} did not match {str(exc)!r}"
            ) from exc
        return
    raise AssertionError(f"Expected {exc_type} to be raised")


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
    """Collect all wasm-assembler tests into a deterministic ``Suite``."""
    suite = Suite()
    for name, obj in list(globals().items()):
        if name.startswith("test_") and callable(obj):
            suite.add(name, _wrap(obj))
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
