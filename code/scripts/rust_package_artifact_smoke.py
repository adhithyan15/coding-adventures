#!/usr/bin/env python3
"""Build, inspect and consume a local Rust .crate artifact without publishing."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib

REPOSITORY = "https://github.com/adhithyan15/coding-adventures"
CONSUMERS = {
    "manchester-baby-simulator": """use manchester_baby_simulator::{encode_instruction, BabySimulator, Function};
fn main() {
    let stop = encode_instruction(Function::Stop, 0).to_le_bytes();
    let result = BabySimulator::new().execute(&stop, 1).unwrap();
    assert!(result.halted);
    assert_eq!(result.steps, 1);
}
""",
    "edsac-simulator": """use edsac_simulator::{encode_order, EdsacSimulator, Length, Opcode};
fn main() {
    let mut machine = EdsacSimulator::new();
    let program = [encode_order(Opcode::A, 10, Length::Short), encode_order(Opcode::Z, 0, Length::Short)];
    machine.load_words(&program, 0).unwrap();
    machine.write_memory(10, 1).unwrap();
    assert!(machine.run(10).unwrap().halted);
}
""",
}


def run(args: list[str], cwd: Path, quiet: bool = False) -> str:
    # cargo prints UTF-8 everywhere. Without an explicit encoding, text mode
    # decodes with the locale's code page, which on a Windows runner is cp1252:
    # a workspace member's name or description containing, say, "ā" (bytes
    # C4 81) then fails to decode, because 0x81 has no cp1252 character, and
    # the reader thread dies, leaving stdout as None. So decode as UTF-8, and
    # fail loudly (errors="strict") on anything that is not.
    result = subprocess.run(
        args,
        cwd=cwd,
        check=False,
        text=True,
        encoding="utf-8",
        errors="strict",
        capture_output=True,
    )
    if not quiet or result.returncode:
        if result.stdout:
            print(result.stdout, end="")
        if result.stderr:
            print(result.stderr, end="", file=sys.stderr)
    if result.returncode:
        raise subprocess.CalledProcessError(result.returncode, args)
    return result.stdout


def member_destination(root: Path, name: str) -> Path:
    if "\\" in name or ":" in name:
        raise ValueError(f"platform-specific archive path: {name}")
    relative = PurePosixPath(name)
    if relative.is_absolute() or not relative.parts or ".." in relative.parts:
        raise ValueError(f"unsafe archive path: {name}")
    resolved_root = root.resolve()
    target = root.joinpath(*relative.parts).resolve()
    try:
        target.relative_to(resolved_root)
    except ValueError as exc:
        raise ValueError(f"archive member escapes extraction root: {name}") from exc
    return target


def check_path_controls() -> None:
    with tempfile.TemporaryDirectory(prefix="crate-path-control-") as temp:
        root = Path(temp) / "root"
        root.mkdir()
        for name in ("../escape", "/absolute", "C:/drive", "C:\\drive", "\\\\server\\share"):
            try:
                member_destination(root, name)
            except ValueError:
                continue
            raise SystemExit(f"archive path guard accepted {name!r}")
        outside = Path(temp) / "outside"
        outside.mkdir()
        link = root / "escape-link"
        try:
            link.symlink_to(outside, target_is_directory=True)
        except OSError:
            return
        try:
            member_destination(root, "escape-link/child")
        except ValueError:
            return
        raise SystemExit("archive path guard accepted a resolved symlink escape")


def extract_safely(archive: Path, root: Path) -> None:
    root.mkdir(parents=True)
    with tarfile.open(archive, "r:gz") as package:
        for member in package.getmembers():
            target = member_destination(root, member.name)
            if member.isdir():
                target.mkdir(parents=True, exist_ok=True)
            elif member.isfile():
                target.parent.mkdir(parents=True, exist_ok=True)
                source = package.extractfile(member)
                if source is None:
                    raise SystemExit(f"cannot read archive member {member.name}")
                with source, target.open("wb") as output:
                    shutil.copyfileobj(source, output)
            else:
                raise SystemExit(f"unsupported archive member type: {member.name}")


def archive_bytes(package: tarfile.TarFile, name: str) -> bytes:
    member = package.extractfile(name)
    if member is None:
        raise SystemExit(f"package is missing {name}")
    return member.read()


def main() -> None:
    check_path_controls()
    parser = argparse.ArgumentParser()
    parser.add_argument("--manifest-path", type=Path, required=True)
    manifest = parser.parse_args().manifest_path.resolve()
    package_dir = manifest.parent
    metadata = json.loads(run([
        "cargo", "metadata", "--no-deps", "--format-version=1", "--manifest-path", str(manifest)
    ], package_dir, quiet=True))
    package = next(item for item in metadata["packages"] if Path(item["manifest_path"]).resolve() == manifest)
    name, version = package["name"], package["version"]
    source = CONSUMERS.get(name)
    if source is None:
        raise SystemExit(f"no downstream consumer example is registered for {name}")
    prefix = f"{name}-{version}/"

    # A unique target directory prevents another same-version package invocation
    # from replacing the archive while this process reads, extracts, or hashes it.
    with tempfile.TemporaryDirectory(prefix="rust-package-artifact-") as temp:
        root = Path(temp)
        target = root / "cargo-target"
        run([
            "cargo", "package", "--manifest-path", str(manifest), "--locked", "--offline",
            "--target-dir", str(target),
        ], package_dir)
        archive = target / "package" / f"{name}-{version}.crate"
        if not archive.is_file():
            raise SystemExit(f"Cargo did not create {archive}")

        with tarfile.open(archive, "r:gz") as package_file:
            names = set(package_file.getnames())
            required = {"Cargo.toml", "README.md", "LICENSE", "src/lib.rs", "CHANGELOG.d/_meta.md"}
            missing = sorted(prefix + path for path in required if prefix + path not in names)
            changelogs = sorted(path for path in names if path.startswith(prefix + "CHANGELOG.d/") and path.endswith(".md"))
            if missing or len(changelogs) < 2:
                raise SystemExit(f"package file set incomplete: missing={missing}, changelogs={changelogs}")
            packed_manifest = tomllib.loads(archive_bytes(package_file, prefix + "Cargo.toml").decode("utf-8"))
            packed = packed_manifest["package"]
            if (packed.get("name"), packed.get("version"), packed.get("license")) != (name, version, "MIT"):
                raise SystemExit("packaged identity/version/license differs from Cargo metadata")
            if packed.get("repository") != REPOSITORY or packed.get("homepage") != package.get("homepage"):
                raise SystemExit("packaged repository/homepage metadata mismatch")
            if packed.get("readme") != "README.md" or Path(package["readme"]).name != "README.md":
                raise SystemExit("packaged README metadata mismatch")
            if packed_manifest.get("dependencies") or packed_manifest.get("build-dependencies"):
                raise SystemExit("package gained runtime or build dependencies")
            for target_name, target_tables in packed_manifest.get("target", {}).items():
                if target_tables.get("dependencies") or target_tables.get("build-dependencies"):
                    raise SystemExit(f"package gained target runtime/build dependencies: {target_name}")
            for relative in ("README.md", "LICENSE"):
                if archive_bytes(package_file, prefix + relative) != (package_dir / relative).read_bytes():
                    raise SystemExit(f"packaged {relative} differs from the checkout")
            expected_changelogs = {
                prefix + "CHANGELOG.d/" + path.name: path.read_bytes()
                for path in (package_dir / "CHANGELOG.d").glob("*.md")
            }
            if {path: archive_bytes(package_file, path) for path in expected_changelogs} != expected_changelogs:
                raise SystemExit("packaged changelog shards differ from the checkout")

        unpacked_root = root / "unpacked"
        extract_safely(archive, unpacked_root)
        unpacked = unpacked_root / f"{name}-{version}"
        consumer = root / "consumer"
        (consumer / "src").mkdir(parents=True)
        relative = os.path.relpath(unpacked, consumer).replace(os.sep, "/")
        (consumer / "Cargo.toml").write_text(
            '[package]\nname = "package-consumer-smoke"\nversion = "0.0.0"\nedition = "2021"\n\n'
            f"[dependencies]\n{name} = {{ path = {json.dumps(relative)} }}\n",
            encoding="utf-8",
        )
        (consumer / "src" / "main.rs").write_text(source, encoding="utf-8")
        run(["cargo", "generate-lockfile", "--offline"], consumer)
        run([
            "cargo", "run", "--locked", "--offline", "--target-dir", str(root / "consumer-target")
        ], consumer)
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    print(f"packaged-consumer-readback: {name} {version} sha256={digest}")


if __name__ == "__main__":
    main()
