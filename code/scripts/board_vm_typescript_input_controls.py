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
        "test_name": "public decode snapshots subclass input without caller-owned hooks",
        "assertion": "public decode must not consult caller-owned typed-array hooks",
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
        "name": "response-required bit on reply",
        "source": "session.ts",
        "original": (
            '        if (response.flags !== FLAG_IS_RESPONSE) {\n'
            '          throw new BoardVmError("UnexpectedResponse", "response flags do not match the success response form");\n'
            "        }\n"
        ),
        "replacement": "",
        "test_file": "session.test.mjs",
        "test_name": "request response identity requires the matching ID, type, and response-only flags",
        "assertion": "response-required success",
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
    {
        "name": "COBS code slot off-by-one",
        "source": "codec.ts",
        "original": (
            "if (byte === 0) {\n"
            "      setDataViewUint8(outputView, codeIndex, code);"
        ),
        "replacement": (
            "if (byte === 0) {\n"
            "      setDataViewUint8(outputView, codeIndex + 1, code);"
        ),
        "test_file": "codec.test.mjs",
        "test_name": "COBS patch slots match independent exact zero and nonzero boundary bytes",
        "assertion": "COBS patch slot mixed transition before zero run",
    },
    {
        "name": "validation field copy drops value",
        "source": "validation.ts",
        "original": "value: descriptor.value as unknown,",
        "replacement": "value: undefined,",
        "test_file": "codec.test.mjs",
        "test_name": "field validation copies allowlisted data fields with ordinary descriptors",
        "assertion": "field validation output descriptor",
    },
    {
        "name": "validation record descriptor loses enumerable flag",
        "source": "validation.ts",
        "original": "enumerable: true,\n        configurable: true,",
        "replacement": "enumerable: false,\n        configurable: true,",
        "test_file": "codec.test.mjs",
        "test_name": "field validation copies allowlisted data fields with ordinary descriptors",
        "assertion": "field validation output descriptor",
    },
    {
        "name": "PROGRAM_BEGIN format 2 accepted",
        "source": "payload.ts",
        "original": "  const format = reader.u8();\n  if (format !== 0x01) throw new BoardVmError(\"UnsupportedValue\", \"unsupported PROGRAM_BEGIN format\", format);",
        "replacement": "  const format = reader.u8();\n  if (false) throw new BoardVmError(\"UnsupportedValue\", \"unsupported PROGRAM_BEGIN format\", format);",
        "test_file": "upload_payload.test.mjs",
        "test_name": "PROGRAM_BEGIN rejects unsupported format 2",
        "assertion": "UnsupportedValue format byte 2",
    },
    {
        "name": "PROGRAM_BEGIN trailing bytes accepted",
        "source": "payload.ts",
        "original": "  const programCrc32 = reader.u32();\n  reader.finish();\n  return { programId, format: 0x01, totalLen, programCrc32 };",
        "replacement": "  const programCrc32 = reader.u32();\n  return { programId, format: 0x01, totalLen, programCrc32 };",
        "test_file": "upload_payload.test.mjs",
        "test_name": "PROGRAM_BEGIN rejects trailing bytes",
        "assertion": "BEGIN TrailingBytes",
    },
    {
        "name": "PROGRAM_CHUNK trailing bytes accepted",
        "source": "payload.ts",
        "original": "  const bytes = reader.byteArray();\n  reader.finish();\n  return { programId, offset, bytes };",
        "replacement": "  const bytes = reader.byteArray();\n  return { programId, offset, bytes };",
        "test_file": "upload_payload.test.mjs",
        "test_name": "PROGRAM_CHUNK rejects trailing bytes",
        "assertion": "CHUNK TrailingBytes",
    },
    {
        "name": "PROGRAM_END trailing bytes accepted",
        "source": "payload.ts",
        "original": (
            "  const result = { programId: reader.u16() };\n"
            "  reader.finish();\n"
            "  return result;"
        ),
        "replacement": (
            "  const result = { programId: reader.u16() };\n"
            "  return result;"
        ),
        "test_file": "upload_payload.test.mjs",
        "test_name": "PROGRAM_END rejects trailing bytes",
        "assertion": "TrailingBytes",
    },
    {
        "name": "PROGRAM_CHUNK payload bound bypassed",
        "source": "payload.ts",
        "original": 'if (size > max) throw new BoardVmError("PayloadTooLarge", "PROGRAM_CHUNK payload exceeds maxFramePayload");',
        "replacement": 'if (false) throw new BoardVmError("PayloadTooLarge", "PROGRAM_CHUNK payload exceeds maxFramePayload");',
        "test_file": "upload_payload.test.mjs",
        "test_name": "PROGRAM_CHUNK enforces exact payload ceiling before copying",
        "assertion": "M=135 one-over case must be rejected",
    },
    {
        "name": "payload decoder input snapshot omitted",
        "source": "payload.ts",
        "original": "this.input = copyUint8Array(input, inputLength);",
        "replacement": "this.input = input;",
        "test_file": "upload_payload.test.mjs",
        "test_name": "PROGRAM_CHUNK decoder returns owned bytes",
        "assertion": "decoded chunk must be independent of caller input",
    },
    {
        "name": "PROGRAM_CHUNK size boundary off by one",
        "source": "payload.ts",
        "original": "candidate -= 1;",
        "replacement": "candidate -= 2;",
        "test_file": "upload_payload.test.mjs",
        "test_name": "maxProgramChunkBytes matches independent exhaustive ULEB bounds",
        "assertion": "M=135",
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


def regular_files_under(root: Path) -> list[Path]:
    if root.is_symlink() or not root.is_dir():
        raise RuntimeError(f"expected an owned directory for the evidence closure: {root}")
    files: list[Path] = []
    for current, directories, names in os.walk(root, followlinks=False):
        current_path = Path(current)
        for name in directories + names:
            candidate = current_path / name
            if candidate.is_symlink():
                raise RuntimeError(f"refusing symlink in evidence closure: {candidate}")
        files.extend(current_path / name for name in names)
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


def tsc_list_files(node: str, tsc: Path, config: Path, package_root: Path) -> list[Path]:
    argv = [node, str(tsc), "--listFilesOnly", "-p", str(config)]
    code, stdout, _ = run_bounded("TypeScript input list", argv, package_root)
    if code != 0:
        raise RuntimeError("pinned TypeScript compiler could not list the active config input closure")
    files: list[Path] = []
    for line in stdout.splitlines():
        item = Path(line.strip())
        if not line.strip():
            continue
        if not item.is_absolute():
            item = (package_root / item).resolve(strict=True)
        if item.is_symlink() or not item.is_file():
            raise RuntimeError(f"tsc --listFilesOnly returned a non-regular input: {item}")
        files.append(item.resolve(strict=True))
    if not files or len(set(files)) != len(files):
        raise RuntimeError("tsc --listFilesOnly input list was empty or duplicated")
    return sorted(files)


def copy_project_evidence(package_root: Path, destination: Path) -> None:
    destination.mkdir(parents=True, exist_ok=False)
    for name in ("src", "tests", "dist"):
        shutil.copytree(package_root / name, destination / name, symlinks=False)
    for source, target in (
        (package_root / "package.json", destination / "package.json"),
        (package_root / "package-lock.json", destination / "package-lock.json"),
        (package_root / "tsconfig.json", destination / "tsconfig.json"),
        (package_root.parent / "tsconfig.base.json", destination.parent / "tsconfig.base.json"),
    ):
        shutil.copyfile(source, target)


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
    parser.add_argument(
        "--evidence-dir",
        type=Path,
        default=Path(os.environ["BOARD_VM_TS_INPUT_CONTROL_EVIDENCE_DIR"])
        if os.environ.get("BOARD_VM_TS_INPUT_CONTROL_EVIDENCE_DIR")
        else None,
        help="retain each compiled mutant project and pre-run hashes in a fresh external directory",
    )
    args = parser.parse_args()
    package_root = args.package_root.resolve(strict=True)
    if package_root.name != "board-vm-client" or not (package_root / "package-lock.json").is_file():
        raise RuntimeError("package_root must identify the locked board-vm-client package")
    os.chdir(package_root)
    source_root = package_root / "src"
    tests_root = package_root / "tests"
    base_config = package_root.parent / "tsconfig.base.json"
    node = shutil.which("node")
    if node is None:
        raise RuntimeError("pinned Node executable is missing from PATH")
    node = str(Path(node).resolve(strict=True))
    node_code, node_out, node_err = run_bounded("Node version", [node, "--version"], package_root)
    if node_code != 0 or node_out.strip() != "v22.23.5":
        raise RuntimeError(f"expected Node v22.23.5; saw {node_out.strip()!r}; {node_err.strip()}")

    source_paths = files_under(source_root, ".ts")
    test_paths = [tests_root / name for name in ("codec.test.mjs", "session.test.mjs", "upload_payload.test.mjs", "byte_input_helpers.mjs")]
    # Record the real TypeScript input set emitted by the locked compiler.
    dist_paths = files_under(package_root / "dist", ".js")
    typescript_root = package_root / "node_modules" / "typescript"
    tsc = typescript_root / "bin" / "tsc"
    compiler_inputs = tsc_list_files(node, tsc, package_root / "tsconfig.json", package_root)
    compiler_js = files_under(typescript_root, ".js")
    support_paths = [
        package_root / "package.json",
        package_root / "package-lock.json",
        package_root / "tsconfig.json",
        base_config,
        *test_paths,
        *dist_paths,
        *compiler_inputs,
        *compiler_js,
        typescript_root / "package.json",
        Path(node),
        tsc,
        Path(__file__).resolve(strict=True),
        Path(__file__).with_name("warrant_negctl.py").resolve(strict=True),
    ]
    print(f"node_path={node}")
    print(f"node_version={node_out.strip()}")
    for path in support_paths:
        relative, digest = hash_file(path)
        print(f"closure {relative} sha256={digest}")
    compiler_digest, compiler_rows = framed_hash(package_root, [p for p in compiler_inputs if p.is_relative_to(package_root)])
    print(f"tsc_list_files_inputs={len(compiler_inputs)}")
    print(f"tsc_list_files_package_inputs={len(compiler_rows)}")
    print(f"tsc_list_files_package_sha256={compiler_digest}")
    for path in compiler_inputs:
        _, digest = hash_file(path)
        print(f"tsc_input {path} sha256={digest}")
    compiler_tool_digest, compiler_tool_rows = framed_hash(typescript_root, compiler_js)
    print(f"typescript_compiler_js_files={len(compiler_tool_rows)}")
    print(f"typescript_compiler_js_sha256={compiler_tool_digest}")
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

    if not tsc.is_file() or not base_config.is_file():
        raise RuntimeError("locked TypeScript compiler or inherited base config is missing")

    evidence_root = args.evidence_dir.resolve() if args.evidence_dir is not None else None
    if evidence_root is not None:
        if evidence_root.exists() or evidence_root.is_symlink() or not evidence_root.parent.is_dir() or evidence_root.parent.is_symlink():
            raise RuntimeError("evidence directory must be fresh and its parent an existing regular directory")
        evidence_root.mkdir()
        print(f"retained_evidence_dir={evidence_root}")

    for case in CASES:
        with tempfile.TemporaryDirectory(prefix="board-vm-ts-input-mutant-") as temporary:
            scratch = Path(temporary).resolve(strict=True)
            project = scratch / "code" / "packages" / "typescript" / "board-vm-client"
            project.parent.mkdir(parents=True)
            shutil.copytree(source_root, project / "src", symlinks=False)
            shutil.copytree(tests_root, project / "tests", symlinks=False)
            shutil.copytree(package_root / "node_modules", project / "node_modules", symlinks=False)
            shutil.copyfile(package_root / "package.json", project / "package.json")
            shutil.copyfile(package_root / "package-lock.json", project / "package-lock.json")
            shutil.copyfile(package_root / "tsconfig.json", project / "tsconfig.json")
            shutil.copyfile(base_config, project.parent / "tsconfig.base.json")

            source_path = project / "src" / case["source"]
            before = source_path.read_text(encoding="utf-8")
            mutant = replace_exactly_once(before, case["original"], case["replacement"], case["name"])
            source_path.write_text(mutant, encoding="utf-8", newline="\n")
            print(f"{case['name']}: baseline_source_sha256={sha256(before.encode('utf-8'))}")
            print(f"{case['name']}: mutant_source_sha256={sha256(mutant.encode('utf-8'))}")

            config_path = project / "tsconfig.json"
            compile_argv = [node, str(tsc), "-p", str(config_path)]
            code, _, _ = run_bounded(f"compile {case['name']}", compile_argv, package_root)
            if code != 0:
                raise RuntimeError(f"{case['name']}: isolated mutant did not compile")

            run_project = project
            evidence_case: Path | None = None
            if evidence_root is not None:
                case_slug = case["name"].replace(" ", "-")
                evidence_case = evidence_root / case_slug
                evidence_case.mkdir()
                copy_project_evidence(project, evidence_case / "project")
                evidence_config = evidence_case / "project" / "tsconfig.json"
                sibling_base = evidence_case / "tsconfig.base.json"
                copied = evidence_case / "project"
                evidence_files = regular_files_under(copied)
                relative_files = [(p.relative_to(copied).as_posix(), sha256(p.read_bytes())) for p in evidence_files]
                manifest = {
                    "case": case["name"],
                    "test_name": case["test_name"],
                    "expected_semantic_assertion": case["assertion"],
                    "command": [node, "--test", f"--test-name-pattern={case['test_name']}", str(copied / "tests" / case["test_file"])],
                    "cwd": str(package_root),
                    "production_source_sha256": source_digest,
                    "node_sha256": sha256(Path(node).read_bytes()),
                    "typescript_compiler_js_sha256": compiler_tool_digest,
                    "typescript_compiler_js_files": compiler_tool_rows,
                    "tsc_launcher_sha256": sha256(tsc.read_bytes()),
                    "compiler_inputs": [
                        {"path": str(p), "sha256": sha256(p.read_bytes())} for p in compiler_inputs
                    ],
                    "mutant_project_files_before_run": relative_files,
                    "mutant_project_sha256": sha256(json.dumps(relative_files, separators=(",", ":")).encode("utf-8")),
                    "base_config_sha256": sha256(sibling_base.read_bytes()),
                    "config": str(evidence_config),
                    "base_config": str(sibling_base),
                }
                (evidence_case / "pre-run-manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
                run_project = copied

            mutant_argv = test_argv(node, case["test_name"], run_project / "tests" / case["test_file"])
            code, stdout, stderr = run_bounded(f"mutant {case['name']}", mutant_argv, package_root)
            if code == 0:
                raise RuntimeError(f"{case['name']}: source mutant escaped its control")
            require_named_semantic_failure(stdout, case["test_name"], case["assertion"], case["name"])
            if evidence_case is not None:
                (evidence_case / "mutant.stdout.txt").write_text(stdout, encoding="utf-8")
                (evidence_case / "mutant.stderr.txt").write_text(stderr, encoding="utf-8")
                copied = evidence_case / "project"
                after_files = [(p.relative_to(copied).as_posix(), sha256(p.read_bytes())) for p in regular_files_under(copied)]
                if after_files != relative_files:
                    raise RuntimeError(f"{case['name']}: retained mutant artifacts changed during execution")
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
