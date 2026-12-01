"""Regenerate or verify and execute all six native-source showcase lanes."""

import argparse
import itertools
import json
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
WORKSPACE = HERE.parents[2]
LANES = {
    "rust": "majority.rs",
    "go": "majority.go",
    "python": "majority.py",
    "typescript": "majority.ts",
    "c": "majority.c",
    "cpp": "majority.cpp",
}
INPUTS = tuple(itertools.product((False, True), repeat=3))
EXPECTED = "".join(str(int(sum(bits) >= 2)) for bits in INPUTS)


def run(*argv: str, directory: Path = HERE) -> str:
    """A missing tool, failed compile, or failed run makes verification fail."""
    return subprocess.check_output(argv, cwd=directory, text=True, timeout=120)


def compile_emitter() -> Path:
    """Use Cargo's reported artifact path, including with a custom target dir."""
    messages = run(
        "cargo", "build", "--locked", "--manifest-path", str(WORKSPACE / "Cargo.toml"),
        "-p", "coding_adventures_warrant_grammar", "--example", "emit_bool_model",
        "--message-format=json",
    )
    for line in messages.splitlines():
        message = json.loads(line)
        if (message.get("reason") == "compiler-artifact"
                and message["target"]["name"] == "emit_bool_model"
                and message["executable"]):
            return Path(message["executable"])
    raise RuntimeError("Cargo did not report the emitter executable")


def call_list(name: str, *, python: bool = False) -> str:
    literals = ("False", "True") if python else ("false", "true")
    return ", ".join(
        f"{name}({', '.join(literals[bit] for bit in bits)})" for bits in INPUTS
    )


def execute(lane: str, basename: str, directory: Path) -> str:
    """Only the harness varies here. The function is the exact saved source."""
    snake = call_list("majority_of_three")
    if lane == "python":
        calls = call_list("majority_of_three", python=True)
        return run(
            sys.executable, "-B", "-c",
            f"from majority import majority_of_three; "
            f"print(''.join(str(int(value)) for value in ({calls})))",
            directory=directory,
        ).strip()
    if lane == "typescript":
        run(
            "npm", "exec", "--yes", "--package=typescript@5.9.3", "--", "tsc",
            "--strict", "--target", "ES2022", "--module", "commonjs", basename,
            directory=directory,
        )
        calls = call_list("majorityOfThree")
        return run(
            "node", "-e", f"const {{ majorityOfThree }} = require('./majority.js'); "
            f"console.log([{calls}].map(Number).join(''));",
            directory=directory,
        ).strip()
    if lane == "go":
        calls = call_list("MajorityOfThree")
        (directory / "runner_test.go").write_text(
            "package warrantmodel\nimport (\"fmt\"; \"testing\")\n"
            f"func TestTruthTable(t *testing.T) {{ for _, bit := range []bool{{{calls}}} "
            "{ if bit { fmt.Print(1) } else { fmt.Print(0) } }; fmt.Println() }\n",
            encoding="utf-8",
        )
        result = run(
            "go", "test", "-count=1", "-v", basename, "runner_test.go", directory=directory
        )
        return result.splitlines()[1]

    output = directory / ("truth-table.exe" if sys.platform == "win32" else "truth-table")
    if lane == "rust":
        (directory / "runner.rs").write_text(
            f"mod majority; use majority::majority_of_three; "
            f"fn main() {{ for bit in [{snake}] {{ print!(\"{{}}\", u8::from(bit)); }} }}\n",
            encoding="utf-8",
        )
        run("rustc", "--edition=2021", "-Dwarnings", "runner.rs", "-o", str(output),
            directory=directory)
    else:
        compiler, standard = ("cc", "c11") if lane == "c" else ("c++", "c++17")
        harness = f"runner.{lane}"
        (directory / harness).write_text(
            "#include <stdbool.h>\n#include <stdio.h>\n"
            "bool majority_of_three(bool, bool, bool);\n"
            f"int main(void) {{ const bool actual[] = {{{snake}}}; "
            "for (unsigned i = 0; i < sizeof(actual) / sizeof(actual[0]); ++i) "
            "putchar(actual[i] ? '1' : '0'); return 0; }\n",
            encoding="utf-8",
        )
        run(compiler, f"-std={standard}", "-Wall", "-Wextra", "-Werror", harness, basename,
            "-o", str(output), directory=directory)
    return run(str(output), directory=directory).strip()


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--write", action="store_true", help="refresh the six source snapshots")
    args = parser.parse_args()
    binary = compile_emitter()
    refresh: dict[Path, bytes] = {}
    with tempfile.TemporaryDirectory(prefix="warrant-source-showcase-") as tmp:
        directory = Path(tmp)
        for lane, basename in LANES.items():
            emitted = subprocess.check_output(
                [str(binary), str(HERE / "majority.warrant"), lane], timeout=30
            )
            snapshot = HERE / "generated" / basename
            if snapshot.parent.is_symlink() or snapshot.is_symlink():
                raise SystemExit(f"{lane}: refusing a linked source snapshot")
            if args.write:
                refresh[snapshot] = emitted
            elif snapshot.read_bytes() != emitted:
                raise SystemExit(f"{lane}: stale generated source. Run verify.py --write.")
            (directory / basename).write_bytes(emitted)
            actual = execute(lane, basename, directory)
            if actual != EXPECTED:
                raise SystemExit(f"{lane}: got {actual!r}, expected {EXPECTED}")
            print(f"{lane}: 8/8 Boolean combinations ({actual})", flush=True)
    for snapshot, content in refresh.items():
        snapshot.parent.mkdir(exist_ok=True)
        snapshot.write_bytes(content)


if __name__ == "__main__":
    main()
