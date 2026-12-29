#!/usr/bin/env python3
"""disassemble.py: the MicroPython bytecode each BVM21 workload runs.

Usage: python3 disassemble.py <micropython-source-dir> [workload ...]

For each workload (default: all of workloads/*.py) this takes the
`workload_bytecode` function out of its source, with the module's imports,
compiles it with that MicroPython tree's `mpy-cross` (built first with
`make -C mpy-cross`) and prints `tools/mpy-tool.py -d`'s listing of it.

Why it exists: the BVM21 comparison counts the instructions each
interpreter executes per pin write (Board VM's `toggle` loop is 14 BVM1
instructions; MicroPython's is 17 bytecodes, because its compiler turns
`for n in range(500, 0, -1)` into an inline counter: DUP_TOP, STORE_FAST,
..., POP_JUMP_IF_TRUE). This makes that count something a reader can
regenerate from the same MicroPython source, not something to take on
trust. Only the bytecode variant is extracted: the `native` and `viper`
variants compile to machine code, which has no bytecode to list.

Nothing here touches a board.
"""

from __future__ import annotations

import ast
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent


def bytecode_module(source: str) -> str:
    """The workload's imports and its `workload_bytecode` function, alone."""
    tree = ast.parse(source)
    keep = [
        node
        for node in tree.body
        if isinstance(node, (ast.Import, ast.ImportFrom))
        and not any(alias.name == "micropython" for alias in node.names)
    ]
    functions = [
        node
        for node in tree.body
        if isinstance(node, ast.FunctionDef) and node.name == "workload_bytecode"
    ]
    if len(functions) != 1:
        raise SystemExit("expected exactly one workload_bytecode function")
    if functions[0].decorator_list:
        raise SystemExit("workload_bytecode must not be decorated")
    return ast.unparse(ast.Module(body=keep + functions, type_ignores=[])) + "\n"


def main(argv: list[str]) -> int:
    if len(argv) < 2:
        print(__doc__.split("\n\n")[1], file=sys.stderr)
        return 2
    micropython = Path(argv[1]).resolve()
    mpy_cross = micropython / "mpy-cross/build/mpy-cross"
    mpy_tool = micropython / "tools/mpy-tool.py"
    for tool in (mpy_cross, mpy_tool):
        if not tool.is_file():
            raise SystemExit(f"missing {tool} (build mpy-cross first)")
    names = argv[2:] or sorted(
        p.stem for p in (HERE / "workloads").glob("*.py") if p.stem != "main_template"
    )
    with tempfile.TemporaryDirectory() as scratch:
        for name in names:
            source = (HERE / "workloads" / f"{name}.py").read_text()
            module = Path(scratch) / f"{name}_bytecode.py"
            module.write_text(bytecode_module(source))
            compiled = module.with_suffix(".mpy")
            subprocess.run(
                [str(mpy_cross), "-o", str(compiled), str(module)], check=True
            )
            listing = subprocess.run(
                [sys.executable, "-E", "-s", str(mpy_tool), "-d", str(compiled)],
                check=True,
                capture_output=True,
                text=True,
            ).stdout
            body = listing[listing.index("simple_name: workload_bytecode") :]
            print(f"== {name}: workload_bytecode")
            print(body.rstrip())
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
