"""Tests for the ALGOL 60 to WASM command-line entry point."""

from __future__ import annotations

import io
from contextlib import redirect_stderr, redirect_stdout
from dataclasses import dataclass
from pathlib import Path
from tempfile import TemporaryDirectory

from _bootstrap_helpers import wrap_test
from coding_adventures_test_bootstrap import Suite
from wasm_runtime import WasmRuntime

from algol_wasm_compiler import MAX_SOURCE_LENGTH
from algol_wasm_compiler.cli import main

_FIXTURE_DIR = Path(__file__).with_name("fixtures")


@dataclass(frozen=True)
class _CliCapture:
    code: int
    out: str
    err: str


def _run_cli(argv: list[str]) -> _CliCapture:
    stdout_buf = io.StringIO()
    stderr_buf = io.StringIO()
    with redirect_stdout(stdout_buf), redirect_stderr(stderr_buf):
        code = main(argv)
    return _CliCapture(
        code=code,
        out=stdout_buf.getvalue(),
        err=stderr_buf.getvalue(),
    )


def test_cli_compiles_source_file_to_explicit_output() -> None:
    with TemporaryDirectory() as raw_tmp:
        tmp_path = Path(raw_tmp)
        source_path = tmp_path / "answer.alg"
        output_path = tmp_path / "dist" / "answer.wasm"
        source_path.write_text("begin integer result; result := 7 end")

        captured = _run_cli([str(source_path), "--output", str(output_path)])
        assert captured.code == 0
        assert captured.out == f"{output_path}\n"
        assert captured.err == ""
        assert output_path.read_bytes().startswith(b"\x00asm")
        assert WasmRuntime().load_and_run(output_path.read_bytes(), "_start", []) == [7]


def test_cli_defaults_to_wasm_suffix() -> None:
    with TemporaryDirectory() as raw_tmp:
        tmp_path = Path(raw_tmp)
        source_path = tmp_path / "default.alg"
        output_path = tmp_path / "default.wasm"
        source_path.write_text("begin integer result; result := 3 + 4 end")

        captured = _run_cli([str(source_path), "--quiet"])
        assert captured.code == 0
        assert captured.out == ""
        assert captured.err == ""
        assert WasmRuntime().load_and_run(output_path.read_bytes(), "_start", []) == [7]


def test_cli_reports_compile_errors_without_writing_output() -> None:
    with TemporaryDirectory() as raw_tmp:
        tmp_path = Path(raw_tmp)
        source_path = tmp_path / "bad.alg"
        output_path = tmp_path / "bad.wasm"
        source_path.write_text("begin integer result; result := false end")

        captured = _run_cli([str(source_path), "-o", str(output_path)])
        assert captured.code == 1
        assert captured.out == ""
        assert "algol60-wasm: [type-check]" in captured.err
        assert not output_path.exists()


def test_cli_rejects_oversized_files_before_parsing() -> None:
    with TemporaryDirectory() as raw_tmp:
        tmp_path = Path(raw_tmp)
        source_path = tmp_path / "too-large.alg"
        output_path = tmp_path / "too-large.wasm"
        source_path.write_text("x" * (MAX_SOURCE_LENGTH + 1))

        captured = _run_cli([str(source_path), "-o", str(output_path)])
        assert captured.code == 1
        assert captured.out == ""
        assert "algol60-wasm: [source]" in captured.err
        assert not output_path.exists()


def test_cli_uses_cli_builder_help() -> None:
    captured = _run_cli(["--help"])
    assert captured.code == 0
    assert "USAGE" in captured.out
    assert "algol60-wasm [OPTIONS] [COMMAND] <SOURCE>" in captured.out
    assert "COMMANDS" in captured.out
    assert "run" in captured.out
    assert "GLOBAL OPTIONS" in captured.out
    assert captured.err == ""


def test_cli_reports_cli_builder_parse_errors() -> None:
    captured = _run_cli(["--definitely-not-a-flag"])
    assert captured.code == 2
    assert captured.out == ""
    assert "algol60-wasm: error[unknown_flag]" in captured.err


def test_cli_run_executes_compiled_program_without_writing_wasm() -> None:
    with TemporaryDirectory() as raw_tmp:
        tmp_path = Path(raw_tmp)
        source_path = tmp_path / "run.alg"
        output_path = tmp_path / "run.wasm"
        source_path.write_text(
            "begin integer result; result := 7; "
            "print('RUN'); output(' '); print(result) end"
        )

        captured = _run_cli(["run", str(source_path)])
        assert captured.code == 0
        assert captured.out == "RUN 7"
        assert captured.err == ""
        assert not output_path.exists()


def test_cli_run_executes_full_surface_fixture_in_python_wasm_runtime() -> None:
    with TemporaryDirectory() as raw_tmp:
        tmp_path = Path(raw_tmp)
        source_path = tmp_path / "full-surface.alg"
        source_path.write_text((_FIXTURE_DIR / "full-surface.alg").read_text())

        captured = _run_cli(["run", str(source_path), "--print-result"])
        assert captured.code == 0
        assert captured.out == "COMPLETE 81"
        assert captured.err == "result: 81\n"


def test_cli_run_can_print_start_result() -> None:
    with TemporaryDirectory() as raw_tmp:
        tmp_path = Path(raw_tmp)
        source_path = tmp_path / "result.alg"
        source_path.write_text("begin integer result; result := 9 end")

        captured = _run_cli(["run", str(source_path), "--print-result"])
        assert captured.code == 0
        assert captured.out == ""
        assert captured.err == "result: 9\n"


def test_cli_run_reports_instruction_budget_traps() -> None:
    with TemporaryDirectory() as raw_tmp:
        tmp_path = Path(raw_tmp)
        source_path = tmp_path / "spin.alg"
        source_path.write_text("begin loop: goto loop end")

        captured = _run_cli(["run", str(source_path), "--max-instructions", "32"])
        assert captured.code == 1
        assert captured.out == ""
        assert "algol60-wasm: [run]" in captured.err
        assert "instruction budget exhausted" in captured.err


def test_cli_run_rejects_nonpositive_instruction_budget() -> None:
    with TemporaryDirectory() as raw_tmp:
        tmp_path = Path(raw_tmp)
        source_path = tmp_path / "budget.alg"
        source_path.write_text("begin integer result; result := 1 end")

        captured = _run_cli(["run", str(source_path), "--max-instructions", "0"])
        assert captured.code == 1
        assert captured.out == ""
        assert (
            "algol60-wasm: [run] --max-instructions must be at least 1"
            in captured.err
        )


def register(suite: Suite) -> None:
    """Register all CLI tests into ``suite``."""
    for fn in (
        test_cli_compiles_source_file_to_explicit_output,
        test_cli_defaults_to_wasm_suffix,
        test_cli_reports_compile_errors_without_writing_output,
        test_cli_rejects_oversized_files_before_parsing,
        test_cli_uses_cli_builder_help,
        test_cli_reports_cli_builder_parse_errors,
        test_cli_run_executes_compiled_program_without_writing_wasm,
        test_cli_run_executes_full_surface_fixture_in_python_wasm_runtime,
        test_cli_run_can_print_start_result,
        test_cli_run_reports_instruction_budget_traps,
        test_cli_run_rejects_nonpositive_instruction_budget,
    ):
        suite.add(f"test_algol_wasm_cli/{fn.__name__}", wrap_test(fn))
