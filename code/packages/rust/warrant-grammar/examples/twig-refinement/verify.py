"""Generate and execute TW06's finite consequence kernel, with no skipped lanes."""

import argparse
import hashlib
import itertools
import json
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
WORKSPACE = HERE.parents[2]
REPO = WORKSPACE.parents[2]
WARRANT = REPO / "code/specs/twig-refinement-branch-consequence.warrant"
GENERATED = HERE / "generated"
LANES = {"rust": "rs", "go": "go", "python": "py", "typescript": "ts", "c": "c", "cpp": "cpp"}
BOOLEAN_CASES = tuple(itertools.product((False, True), repeat=3))
DOMAIN = (-2, -1, 0, 1, 2)
INTEGER_CASES = tuple((x < 1, y < 1, x >= 1) for x in DOMAIN for y in DOMAIN)
CASES = BOOLEAN_CASES + INTEGER_CASES
# Count guard successes independently of the model's Boolean expression tree.
EXPECTED = "".join(str(int(sum((left, right)) == 2 or fact)) for left, right, fact in CASES) + "\n"
VERSION_ARGS = {tool: ("--version",) for tool in ("cargo", "rustc", "cc", "c++", "node")}
VERSION_ARGS["go"] = ("version",)


def run(*argv: str, directory: Path = HERE) -> str:
    """Missing tools, failed compilation and failed execution are errors."""
    return subprocess.check_output(argv, cwd=directory, text=True, timeout=180)


def compile_emitter() -> Path:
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


def calls(name: str, *, python: bool = False) -> str:
    literals = ("False", "True") if python else ("false", "true")
    return ", ".join(
        f"{name}({', '.join(literals[bit] for bit in bits)})" for bits in CASES
    )


def execute(lane: str, directory: Path, tsc: Path) -> str:
    """Compile/load the saved generated source unchanged; add only a caller."""
    name = "false_branch_fact_holds"
    snake = calls(name)
    source = "consequence." + LANES[lane]
    if lane == "python":
        return run(
            sys.executable, "-B", "-c",
            f"from consequence import {name}; "
            f"print(''.join(str(int(value)) for value in ({calls(name, python=True)})))",
            directory=directory,
        )
    if lane == "typescript":
        run("node", str(tsc), "--strict", "--target", "ES2022", "--module", "commonjs",
            source, directory=directory)
        camel = "falseBranchFactHolds"
        return run(
            "node", "-e", f"const {{ {camel} }} = require('./consequence.js'); "
            f"console.log([{calls(camel)}].map(Number).join(''));", directory=directory,
        )
    if lane == "go":
        (directory / "runner_test.go").write_text(
            'package warrantmodel\nimport ("fmt"; "testing")\n'
            'func TestConsequence(t *testing.T) { fmt.Print("RESULT:"); '
            f'for _, bit := range []bool{{{calls("FalseBranchFactHolds")}}} '
            '{ if bit { fmt.Print(1) } else { fmt.Print(0) } }; fmt.Println() }\n',
            encoding="utf-8",
        )
        binary = directory / ("go-tests.exe" if sys.platform == "win32" else "go-tests")
        run("go", "test", "-c", "-o", str(binary), source, "runner_test.go", directory=directory)
        output = run(str(binary), "-test.v", directory=directory)
        records = [line.removeprefix("RESULT:") for line in output.splitlines()
                   if line.startswith("RESULT:")]
        if len(records) != 1:
            raise RuntimeError("Go runner did not produce exactly one result record")
        return records[0] + "\n"

    binary = directory / ("consequence.exe" if sys.platform == "win32" else "consequence")
    if lane == "rust":
        (directory / "runner.rs").write_text(
            f"mod consequence; use consequence::{name}; "
            f'fn main() {{ for bit in [{snake}] {{ print!("{{}}", u8::from(bit)); }} '
            'println!(); }\n', encoding="utf-8",
        )
        run("rustc", "--edition=2021", "-Dwarnings", "runner.rs", "-o", str(binary),
            directory=directory)
    else:
        compiler, standard = ("cc", "c11") if lane == "c" else ("c++", "c++17")
        runner = "runner." + LANES[lane]
        (directory / runner).write_text(
            '#include <stdbool.h>\n#include <stdio.h>\n'
            f"bool {name}(bool, bool, bool);\n"
            f"int main(void) {{ const bool actual[] = {{{snake}}}; "
            "for (unsigned i = 0; i < sizeof(actual) / sizeof(actual[0]); ++i) "
            "putchar(actual[i] ? '1' : '0'); putchar('\\n'); return 0; }\n",
            encoding="utf-8",
        )
        run(compiler, f"-std={standard}", "-Wall", "-Wextra", "-Werror", runner, source,
            "-o", str(binary), directory=directory)
    return run(str(binary), directory=directory)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--typescript-compiler", type=Path, required=True,
                        help="installed TypeScript 5.9.3 bin/tsc or lib/tsc.js; no download")
    parser.add_argument("--regenerate", action="store_true", help="explicitly rewrite snapshots")
    parser.add_argument("--receipt", type=Path, help="write a local source/tool/result receipt")
    parser.add_argument("--evidence-dir", type=Path,
                        help="new directory retaining actual execution sources/binaries")
    args = parser.parse_args()
    if EXPECTED[8:-1].count("0") != 6:
        raise SystemExit("integer witness domain must contain six refutations")
    tools = {tool: {"path": shutil.which(tool), "version": run(tool, *arguments).strip()}
             for tool, arguments in VERSION_ARGS.items()}
    if not tools["go"]["version"].startswith("go version go"):
        raise SystemExit("go on PATH is not the Go compiler toolchain")
    tsc = args.typescript_compiler.resolve(strict=True)
    if run("node", str(tsc), "--version").strip() != "Version 5.9.3":
        raise SystemExit("expected installed TypeScript 5.9.3")
    if args.evidence_dir:
        args.evidence_dir.mkdir(parents=True, exist_ok=False)
    emitter = compile_emitter()
    if GENERATED.is_symlink():
        raise SystemExit("refusing a linked generated-source directory")
    if args.regenerate:
        GENERATED.mkdir(exist_ok=True)
    results = {}
    with tempfile.TemporaryDirectory(prefix="twig-refinement-warrant-") as temporary:
        root = Path(temporary)
        for lane, suffix in LANES.items():
            emitted = subprocess.check_output([str(emitter), str(WARRANT), lane], timeout=30)
            snapshot = GENERATED / ("consequence." + suffix)
            if snapshot.is_symlink():
                raise SystemExit(f"{lane}: refusing a linked source snapshot")
            if args.regenerate:
                snapshot.write_bytes(emitted)
            if snapshot.read_bytes() != emitted:
                raise SystemExit(f"{lane}: stale generated source")
            directory = root / lane
            directory.mkdir()
            (directory / snapshot.name).write_bytes(emitted)
            actual = execute(lane, directory, tsc)
            if actual != EXPECTED:
                raise SystemExit(f"{lane}: got {actual!r}, expected {EXPECTED!r}")
            results[lane] = {"source_sha256": hashlib.sha256(emitted).hexdigest(),
                             "observed": actual.rstrip("\n"), "boolean_cases": 8,
                             "integer_witness_cases": 25}
            print(f"{lane}: 8/8 Boolean triples + 25/25 integer witnesses", flush=True)

        # Mutate the generated implementation, not the oracle or production Twig.
        source = (GENERATED / "consequence.rs").read_text(encoding="utf-8")
        if source.count("&&") != 1:
            raise SystemExit("expected exactly one conjunction for the kernel mutant")
        directory = root / "rust-mutant"
        directory.mkdir()
        target = directory / "consequence.rs"
        target.write_text(source.replace("&&", "||", 1), encoding="utf-8")
        mutant = execute("rust", directory, tsc)  # Compile failure is not a killed mutant.
        if len(mutant) != len(EXPECTED) or mutant == EXPECTED:
            raise SystemExit("compiled generated-kernel mutant was not meaningfully rejected")
        mismatches = sum(a != b for a, b in zip(mutant, EXPECTED, strict=True))
        shutil.copytree(directory, root / "rust-mutant-executed")
        target.write_text(source, encoding="utf-8")
        if execute("rust", directory, tsc) != EXPECTED:
            raise SystemExit("restored generated kernel failed its unchanged oracle")
        print(f"rust generated-kernel mutant: rejected ({mismatches} mismatches); restore passed")
        execution_files = {
            str(path.relative_to(root)): hashlib.sha256(path.read_bytes()).hexdigest()
            for path in sorted(root.rglob("*")) if path.is_file()
        }
        if args.evidence_dir:
            shutil.copytree(root, args.evidence_dir / "execution")

    receipt = {
        "warrant_sha256": hashlib.sha256(WARRANT.read_bytes()).hexdigest(),
        "emitter_sha256": hashlib.sha256(emitter.read_bytes()).hexdigest(),
        "typescript_sha256": hashlib.sha256(tsc.read_bytes()).hexdigest(),
        "tools": tools,
        "python": sys.version, "results": results, "mutant_mismatches": mismatches,
        "source_commit": run("git", "rev-parse", "HEAD", directory=REPO).strip(),
        "verifier_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "execution_files": execution_files,
        "toolchain_scope": "Recorded versions/entrypoints; not a proof of the full system TCB.",
        "scope": "Finite generated consequence kernel; production Twig binding is not established.",
    }
    if args.receipt:
        args.receipt.write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
