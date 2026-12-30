"""Package and verify the narrow MosaicBook Native developer preview."""

from __future__ import annotations

import argparse
import hashlib
from io import BytesIO
import json
from pathlib import Path
import plistlib
import re
import shutil
import stat
import subprocess
from tempfile import TemporaryDirectory
from zipfile import BadZipFile, ZIP_DEFLATED, ZipFile, ZipInfo

BUNDLE = "MosaicBook Native.app"
EXECUTABLE = "Contents/MacOS/MosaicBookNative"
PLIST = "Contents/Info.plist"
STORIES = "Contents/Resources/Button.stories.json"
SEAL = "Contents/_CodeSignature/CodeResources"
APP_MEMBERS = (EXECUTABLE, PLIST, STORIES, SEAL)
MANIFEST = "release.json"
MAX_BYTES = 16 * 1024 * 1024
PREVIEW = re.compile(
    r"(0\.(?:0|[1-9][0-9]{0,3})\.(?:0|[1-9][0-9]{0,3}))-preview\.([1-9][0-9]{0,3})"
)
COMMIT = re.compile(r"[0-9a-f]{40}")


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def artifact_name(version: str) -> str:
    if PREVIEW.fullmatch(version) is None:
        raise ValueError("expected a version of the form 0.MINOR.PATCH-preview.N")
    return f"mosaicbook-native-v{version}-macos-arm64.zip"


def read_bounded(path: Path) -> bytes:
    with path.open("rb") as stream:
        data = stream.read(MAX_BYTES + 1)
    if len(data) > MAX_BYTES:
        raise ValueError(f"{path.name} exceeds the preview size limit")
    return data


def manifest(files: dict[str, bytes], version: str, commit: str) -> bytes:
    payload = {
        "schema": "mosaicbook-native-preview-v1",
        "version": version,
        "source_commit": commit,
        "platform": "macos-arm64",
        "minimum_macos": "14.0",
        "signature": "ad-hoc",
        "notarized": False,
        "files": {name: sha256(data) for name, data in files.items()},
    }
    return (json.dumps(payload, indent=2, sort_keys=True) + "\n").encode()


def member_mode(name: str) -> int:
    return 0o755 if name == f"{BUNDLE}/{EXECUTABLE}" else 0o644


def write_archive(path: Path, members: dict[str, bytes]) -> None:
    with ZipFile(path, "x") as archive:
        for name, data in sorted(members.items()):
            entry = ZipInfo(name)  # Fixed DOS epoch, independent of source mtimes.
            entry.create_system = 3  # Preserve executable mode on macOS.
            entry.external_attr = (stat.S_IFREG | member_mode(name)) << 16
            archive.writestr(entry, data, compress_type=ZIP_DEFLATED, compresslevel=9)


def read_archive(data: bytes, version: str, commit: str) -> dict[str, bytes]:
    expected = {f"{BUNDLE}/{name}" for name in APP_MEMBERS}
    with ZipFile(BytesIO(data)) as archive:
        entries = archive.infolist()
        if len(entries) != len(expected) + 1 or {
            entry.filename for entry in entries
        } != expected | {MANIFEST}:
            raise ValueError("unexpected, missing or duplicate ZIP member")
        for entry in entries:
            mode = stat.S_IFREG | member_mode(entry.filename)
            if entry.external_attr >> 16 != mode or entry.file_size > MAX_BYTES:
                raise ValueError("invalid ZIP member type, permission or size")
        members = {name: archive.read(name) for name in expected}
        if archive.read(MANIFEST) != manifest(members, version, commit):
            raise ValueError(
                "release source identity, signature status or file hashes differ"
            )
    return members


def check_plist(data: bytes, version: str) -> None:
    fields = plistlib.loads(data)
    match = PREVIEW.fullmatch(version)
    if match is None or any(
        fields.get(key) != value
        for key, value in {
            "CFBundleExecutable": "MosaicBookNative",
            "CFBundleIdentifier": "org.coding-adventures.mosaicbook.native",
            "CFBundleShortVersionString": match[1],
            "CFBundleVersion": match[2],
            "LSMinimumSystemVersion": "14.0",
        }.items()
    ):
        raise ValueError("bundle identity, preview version or minimum OS differs")


def checksum_line(digest: str, name: str) -> str:
    return f"{digest}  {name}\n"


def pack(bundle: Path, output: Path, version: str, commit: str) -> None:
    name = artifact_name(version)
    with TemporaryDirectory(prefix="mosaicbook-bundle-") as temporary:
        staged = Path(temporary) / BUNDLE
        # Copy only the app payload. The input bundle may contain stale signatures
        # or build intermediates, none of which belong in the release.
        for relative in (EXECUTABLE, PLIST, STORIES):
            source = bundle / relative
            if not source.is_file() or source.resolve() != bundle.resolve() / relative:
                raise ValueError(f"expected a regular bundle file at {relative}")
            target = staged / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, target)
            target.chmod(member_mode(f"{BUNDLE}/{relative}"))

        short_version, build = version.split("-preview.")
        fields = plistlib.loads((staged / PLIST).read_bytes())
        fields.update(CFBundleShortVersionString=short_version, CFBundleVersion=build)
        (staged / PLIST).write_bytes(plistlib.dumps(fields))
        check_plist((staged / PLIST).read_bytes(), version)

        # Seal the staged app after setting version metadata. Ad hoc signatures
        # require no distribution credentials and do not provide Developer ID.
        subprocess.run(["codesign", "--force", "--sign", "-", str(staged)], check=True)
        files = {
            f"{BUNDLE}/{relative}": read_bounded(staged / relative)
            for relative in APP_MEMBERS
        }
        output.mkdir()
        archive_path = output / name
        write_archive(
            archive_path, {**files, MANIFEST: manifest(files, version, commit)}
        )
        (output / "SHA256SUMS").write_text(
            checksum_line(sha256(read_bounded(archive_path)), name)
        )


def verify(
    assets: Path,
    output: Path,
    version: str,
    commit: str,
    archive_sha256: str | None = None,
) -> None:
    name = artifact_name(version)
    archive = read_bounded(assets / name)
    digest = sha256(archive)
    if archive_sha256 is not None:
        if re.fullmatch(r"[0-9a-f]{64}", archive_sha256) is None:
            raise ValueError("expected a lowercase archive SHA-256 digest")
        if digest != archive_sha256:
            raise ValueError("archive SHA-256 differs from supplied digest")
    if read_bounded(assets / "SHA256SUMS") != checksum_line(digest, name).encode():
        raise ValueError("ZIP checksum differs")
    files = read_archive(archive, version, commit)
    check_plist(files[f"{BUNDLE}/{PLIST}"], version)

    output.mkdir()
    for name, data in files.items():
        target = output / name
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
        target.chmod(member_mode(name))

    bundle = output / BUNDLE
    executable = bundle / EXECUTABLE
    architectures = subprocess.run(
        ["lipo", str(executable), "-archs"], check=True, text=True, capture_output=True
    )
    if architectures.stdout.split() != ["arm64"]:
        raise ValueError("expected exactly one arm64 executable slice")
    subprocess.run(["codesign", "--verify", "--strict", str(bundle)], check=True)
    signature = subprocess.run(
        ["codesign", "--display", "--verbose=2", str(bundle)],
        check=True,
        text=True,
        capture_output=True,
    )
    if "Signature=adhoc" not in signature.stderr.splitlines():
        raise ValueError("expected an ad hoc bundle signature")
    print(digest)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("pack", "verify"))
    parser.add_argument("--input", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--archive-sha256")
    args = parser.parse_args()
    if COMMIT.fullmatch(args.commit) is None:
        parser.error("expected a complete lowercase Git source commit")
    try:
        command = pack if args.mode == "pack" else verify
        if args.mode == "pack":
            command(args.input, args.output, args.version, args.commit)
        else:
            command(
                args.input,
                args.output,
                args.version,
                args.commit,
                args.archive_sha256,
            )
    except (BadZipFile, OSError, ValueError, subprocess.SubprocessError) as error:
        parser.exit(1, f"MosaicBook preview {args.mode} failed: {error}\n")


if __name__ == "__main__":
    main()
