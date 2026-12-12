"""Golden end-to-end ALGOL programs executed through the local WASM runtime."""

from __future__ import annotations

from dataclasses import dataclass
from functools import partial
from pathlib import Path

from _bootstrap_helpers import wrap_test
from coding_adventures_test_bootstrap import Suite
from wasm_runtime import WasiConfig, WasiHost, WasmRuntime

from algol_wasm_compiler import compile_source


@dataclass(frozen=True)
class GoldenFixture:
    """Expected runtime behavior for a golden ALGOL program."""

    name: str
    result: list[int]
    stdout: str


_FIXTURE_DIR = Path(__file__).with_name("fixtures")
_GOLDEN_FIXTURES = (
    GoldenFixture(name="showcase", result=[12], stdout="ALGOL 2 7.000"),
    GoldenFixture(name="jensens-device", result=[30], stdout=""),
    GoldenFixture(name="control-flow", result=[7], stdout="FLOW 7"),
    GoldenFixture(name="convergence", result=[39], stdout="CONVERGE 39"),
    GoldenFixture(name="standard-real-math", result=[478], stdout="MATH 478"),
    GoldenFixture(name="full-surface", result=[81], stdout="COMPLETE 81"),
    GoldenFixture(name="switch-actuals", result=[42], stdout="SWITCH 42"),
    GoldenFixture(name="typed-comparisons", result=[31], stdout="READY 31"),
    GoldenFixture(name="recursive-lexical", result=[125], stdout="RECURSE 125"),
    GoldenFixture(name="procedure-formal-closure", result=[25], stdout="FORMAL 25"),
    GoldenFixture(name="nonlocal-unwind", result=[42], stdout="UNWIND 42"),
    GoldenFixture(name="dynamic-array-bounds", result=[63], stdout="DYNAMIC 63"),
    GoldenFixture(name="by-name-mixed-scalars", result=[27], stdout="BYNAME 27"),
    GoldenFixture(
        name="noninteger-by-name",
        result=[111111111],
        stdout="TYPED LAZY 111111111",
    ),
    GoldenFixture(name="runtime-guards", result=[0], stdout=""),
    GoldenFixture(name="storage-semantics", result=[737], stdout="STORAGE 737"),
    GoldenFixture(name="edge-semantics", result=[65], stdout="EDGE 65"),
    GoldenFixture(
        name="by-name-designators",
        result=[1111111111],
        stdout="DESIG 1111111111",
    ),
)


def _run_golden_fixture(fixture: GoldenFixture) -> None:
    source = (_FIXTURE_DIR / f"{fixture.name}.alg").read_text()
    compiled = compile_source(source)
    captured: list[str] = []
    runtime = WasmRuntime(host=WasiHost(config=WasiConfig(stdout=captured.append)))

    assert runtime.load_and_run(compiled.binary, "_start", []) == fixture.result
    assert "".join(captured) == fixture.stdout


def register(suite: Suite) -> None:
    """Register every golden ALGOL fixture test into ``suite``."""
    for fixture in _GOLDEN_FIXTURES:
        suite.add(
            f"test_algol_wasm_fixtures/{fixture.name}",
            wrap_test(partial(_run_golden_fixture, fixture)),
        )
