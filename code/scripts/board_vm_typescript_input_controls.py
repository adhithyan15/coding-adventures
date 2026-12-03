"""Run bounded source mutants for the TypeScript Board VM client.

This validation controller lives outside the npm package: it is a build-time
tool, not part of the published runtime API. It compiles each source mutant in
an exclusively owned temporary directory and judges the intended named TAP
assertion using the repository's process-tree supervisor.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import sys
import tempfile
from pathlib import Path

from warrant_negctl import run_command

CASES = (
    {
        "name": "caller subarray species hook",
        "source": "validation.ts",
        "original": "const boundedView = new Uint8Array(backing, byteOffset, copyLength);",
        "replacement": "const boundedView = Uint8Array.prototype.subarray.call(value, 0, copyLength) as Uint8Array;",
        "test_file": "codec.test.mjs",
        "test_name": "byte snapshots ignore subclass hooks and copy exact prefixes from offset views",
        "assertion": "copy must not consult caller-owned typed-array hooks",
    },
    {
        "name": "injected chunk length property",
        "source": "session.ts",
        "original": "const chunkLength = uint8ArrayLength(chunk);",
        "replacement": "const chunkLength = chunk.length === 0 ? uint8ArrayLength(chunk) : chunk.length;",
        "test_file": "session.test.mjs",
        "test_name": "session snapshots injected chunks using intrinsic view bounds",
        "assertion": "session must snapshot without consulting chunk properties or species",
    },
    {
        "name": "option Proxy early rejection",
        "source": "validation.ts",
        "original": (
            '    if (utilTypes.isProxy(value)) {\n'
            '      throw new BoardVmError("InvalidField", `${label} must not be a Proxy`);\n'
            "    }\n"
        ),
        "replacement": "",
        "test_file": "session.test.mjs",
        "test_name": "option record proxies are rejected before reflection",
        "assertion": "proxy input must be rejected before invoking reflection traps",
    },
)


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def hash_file(path: Path) -> tuple[str, str]:
    if path.is_symlink() or not path.is_file():
        raise RuntimeError(f"expected an owned regular file for the source receipt: {path}")
    return path.as_posix(), sha256(path.read_bytes())


def files_under(root: Path, suffix: str) -> list[Path]:
    if root.is_symlink() or not root.is_dir():
        raise RuntimeError(f"expected an owned directory for the source closure: {root}")
    files: list[Path] = []
    for current, directories, names in os.walk(root, followlinks=False):
        current_path = Path(current)
        for name in directories + names:
            candidate = current_path / name
            if candidate.is_symlink():
                raise RuntimeError(f"refusing symlink in source closure: {candidate}")
        files.extend(current_path / name for name in names if name.endswith(suffix))
    return sorted(files, key=lambda path: path.relative_to(root).as_posix())


def framed_hash(root: Path, files: list[Path]) -> tuple[str, list[tuple[str, str]]]:
    digest = hashlib.sha256()
    rows: list[tuple[str, str]] = []
    for path in files:
        relative = path.relative_to(root).as_posix()
        content = path.read_bytes()
        rows.append((relative, sha256(content)))
        digest.update(relative.encode("utf-8"))
        digest.update(b"\0")
        digest.update(content)
        digest.update(b"\0")
    return digest.hexdigest(), rows


def emit(label: str, argv: list[str], cwd: Path, result: tuple[int, str, str, str | None, bool]) -> None:
    code, stdout, stderr, launch_error, timed_out = result
    print(f"{label}: cwd={cwd}")
    print(f"{label}: argv={json.dumps(argv, ensure_ascii=True)}")
    print(f"{label}: exit={code} timeout={timed_out} launch_error={launch_error!r}")
    if stdout:
        print(f"{label}: stdout\n{stdout.rstrip()}")
    if stderr:
        print(f"{label}: stderr\n{stderr.rstrip()}")


def run_bounded(label: str, argv: list[str], cwd: Path) -> tuple[int, str, str]:
    result = run_command(argv, timeout=30)
    emit(label, argv, cwd, result)
    code, stdout, stderr, launch_error, timed_out = result
    if launch_error or timed_out:
        raise RuntimeError(f"{label}: child launch failed or exceeded 30-second process-tree deadline")
    return code, stdout, stderr


def replace_exactly_once(source: str, before: str, after: str, label: str) -> str:
    first = source.find(before)
    if first < 0 or source.find(before, first + len(before)) >= 0:
        raise RuntimeError(f"{label}: source guard missing or ambiguous")
    return source[:first] + after + source[first + len(before) :]


def test_argv(node: str, name: str, test_file: Path) -> list[str]:
    return [node, "--test", f"--test-name-pattern={name}", str(test_file)]


def require_named_pass(stdout: str, test_name: str, label: str) -> None:
    expected = f" - {test_name}"
    if not any(line.startswith("ok ") and line.endswith(expected) for line in stdout.splitlines()):
        raise RuntimeError(f"{label}: named positive TAP test did not pass")


def require_named_semantic_failure(
    stdout: str, test_name: str, assertion: str, label: str
) -> None:
    expected = f" - {test_name}"
    if not any(line.startswith("not ok ") and line.endswith(expected) for line in stdout.splitlines()):
        raise RuntimeError(f"{label}: failure was not the named TAP case")
    if assertion not in stdout:
        raise RuntimeError(f"{label}: failure did not reach its named semantic assertion")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("package_root", type=Path)
    args = parser.parse_args()
    package_root = args.package_root.resolve(strict=True)
    if package_root.name != "board-vm-client" or not (package_root / "package-lock.json").is_file():
        raise RuntimeError("package_root must identify the locked board-vm-client package")
    os.chdir(package_root)
    source_root = package_root / "src"
    tests_root = package_root / "tests"
    node = shutil.which("node")
    if node is None:
        raise RuntimeError("pinned Node executable is missing from PATH")
    node = str(Path(node).resolve(strict=True))
    node_code, node_out, node_err = run_bounded("Node version", [node, "--version"], package_root)
    if node_code != 0 or node_out.strip() != "v22.23.5":
        raise RuntimeError(f"expected Node v22.23.5; saw {node_out.strip()!r}; {node_err.strip()}")

    source_paths = files_under(source_root, ".ts")
    test_paths = [tests_root / name for name in ("codec.test.mjs", "session.test.mjs", "byte_input_helpers.mjs")]
    # Keep the exact executed JavaScript and compiler launcher in the receipt.
    dist_paths = files_under(package_root / "dist", ".js")
    typescript_root = package_root / "node_modules" / "typescript"
    node_types_root = package_root / "node_modules" / "@types" / "node"
    toolchain_paths = [
        *files_under(typescript_root, ".js"),
        *files_under(typescript_root, ".d.ts"),
        *files_under(node_types_root, ".d.ts"),
        typescript_root / "package.json",
        node_types_root / "package.json",
    ]
    support_paths = [
        package_root / "package.json",
        package_root / "package-lock.json",
        package_root / "tsconfig.json",
        *test_paths,
        *dist_paths,
        *toolchain_paths,
        Path(node),
        typescript_root / "bin" / "tsc",
        Path(__file__).resolve(strict=True),
        Path(__file__).with_name("warrant_negctl.py").resolve(strict=True),
    ]
    print(f"node_path={node}")
    print(f"node_version={node_out.strip()}")
    for path in support_paths:
        relative, digest = hash_file(path)
        print(f"closure {relative} sha256={digest}")
    toolchain_digest, toolchain_rows = framed_hash(package_root, toolchain_paths)
    print(f"compiler_typings_closure_files={len(toolchain_rows)}")
    print(f"compiler_typings_closure_sha256={toolchain_digest}")
    source_digest, source_rows = framed_hash(source_root, source_paths)
    print(f"production_source_sha256={source_digest}")
    for relative, digest in source_rows:
        print(f"source {relative} sha256={digest}")

    for case in CASES:
        argv = test_argv(node, case["test_name"], tests_root / case["test_file"])
        code, stdout, _ = run_bounded(f"positive {case['name']}", argv, package_root)
        if code != 0:
            raise RuntimeError(f"{case['name']}: positive control failed")
        require_named_pass(stdout, case["test_name"], case["name"])

    tsc = package_root / "node_modules" / "typescript" / "bin" / "tsc"
    type_roots = package_root / "node_modules" / "@types"
    if not tsc.is_file() or not type_roots.is_dir():
        raise RuntimeError("locked TypeScript compiler or Node typings are missing")

    for case in CASES:
        with tempfile.TemporaryDirectory(prefix="board-vm-ts-input-mutant-") as temporary:
            scratch = Path(temporary).resolve(strict=True)
            copied_source = scratch / "src"
            copied_tests = scratch / "tests"
            shutil.copytree(source_root, copied_source, symlinks=False)
            copied_tests.mkdir()
            for test_path in test_paths:
                shutil.copyfile(test_path, copied_tests / test_path.name)

            source_path = copied_source / case["source"]
            before = source_path.read_text(encoding="utf-8")
            mutant = replace_exactly_once(before, case["original"], case["replacement"], case["name"])
            source_path.write_text(mutant, encoding="utf-8", newline="\n")
            print(f"{case['name']}: baseline_source_sha256={sha256(before.encode('utf-8'))}")
            print(f"{case['name']}: mutant_source_sha256={sha256(mutant.encode('utf-8'))}")

            (scratch / "package.json").write_text('{"type":"module"}\n', encoding="utf-8")
            config = {
                "compilerOptions": {
                    "target": "ES2022",
                    "module": "Node16",
                    "moduleResolution": "Node16",
                    "strict": True,
                    "esModuleInterop": True,
                    "skipLibCheck": True,
                    "forceConsistentCasingInFileNames": True,
                    "declaration": True,
                    "declarationMap": True,
                    "sourceMap": True,
                    "types": ["node"],
                    "typeRoots": [str(type_roots)],
                    "rootDir": "src",
                    "outDir": "dist",
                },
                "include": ["src/**/*.ts"],
            }
            config_path = scratch / "tsconfig.json"
            config_path.write_text(json.dumps(config, indent=2) + "\n", encoding="utf-8")
            compile_argv = [node, str(tsc), "-p", str(config_path)]
            code, _, _ = run_bounded(f"compile {case['name']}", compile_argv, package_root)
            if code != 0:
                raise RuntimeError(f"{case['name']}: isolated mutant did not compile")

            mutant_argv = test_argv(node, case["test_name"], copied_tests / case["test_file"])
            code, stdout, _ = run_bounded(f"mutant {case['name']}", mutant_argv, package_root)
            if code == 0:
                raise RuntimeError(f"{case['name']}: source mutant escaped its control")
            require_named_semantic_failure(stdout, case["test_name"], case["assertion"], case["name"])
            print(f"{case['name']}: EXPECTED_SEMANTIC_FAILURE")

    final_paths = files_under(source_root, ".ts")
    final_digest, final_rows = framed_hash(source_root, final_paths)
    if final_paths != source_paths or final_digest != source_digest or final_rows != source_rows:
        raise RuntimeError("production source changed during isolated mutation qualification")
    print(f"production_source_sha256_after={final_digest}")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except RuntimeError as error:
        print(f"board-vm-typescript-input-controls: {error}", file=sys.stderr)
        raise SystemExit(1)
