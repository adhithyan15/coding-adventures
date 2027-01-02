"""Download one exact Flutter SDK, verify it, and put it on PATH.

Why this exists
===============

The release workflows used ``subosito/flutter-action``: somebody else's program
running in the jobs that build the apps users download.  A compromised copy of
it could put anything into a shipped app.  It was asked for Flutter 3.44.0, but
the bytes it unpacked were checked by nothing we control.

What it does
============

::

    pick the archive for this runner (RUNNER_OS, RUNNER_ARCH)
    download it from storage.googleapis.com
    hash it ---- differs from the pinned SHA-256? ----> stop, nothing unpacked
    unpack  ---- only files, directories and inward-pointing links
    run     ---- `flutter --version` must say 3.44.0
    append flutter/bin to GITHUB_PATH, so later steps find `flutter` and `dart`

The version and digests are constants, not inputs: there is nothing a caller
(or whoever dispatches a release) can inject.  The digests are committed here
rather than fetched at run time, because a server that can replace an archive
can replace the list of digests beside it.

Where the digests come from
===========================

Flutter publishes one index per operating system::

    https://storage.googleapis.com/flutter_infra_release/releases/releases_<os>.json

with ``<os>`` one of ``linux``, ``windows`` or ``macos``.  Each entry names an
``archive`` and its ``sha256``.  To move to another version, change ``VERSION``
and the three rows of ``ARCHIVES`` from those files.  ``ci.yml`` and
``visicalc.yml`` pin Flutter separately; move them together.

Links inside the archive
========================

Apple frameworks are built from symbolic links, for example::

    FlutterMacOS.framework/Versions/Current -> A
    FlutterMacOS.framework/Headers          -> Versions/Current/Headers

so links cannot simply be refused.  They are instead made *after* every file
has been written (so no file is ever written through a link), only if their
target is relative and stays inside ``flutter/``, and each is then resolved
once more on disk, which catches chains of links that only escape together.

Run it as ``python3 -I code/scripts/ci/install_flutter.py``.  Only the standard
library is used, so any runner Python will do.
"""

from __future__ import annotations

import hashlib
import http.client
import json
import os
import posixpath
import shutil
import stat
import subprocess
import tarfile
import tempfile
import time
import urllib.request
import zipfile
from collections.abc import Callable, Mapping
from pathlib import Path, PurePosixPath
from typing import BinaryIO

VERSION = "3.44.0"
BASE_URL = "https://storage.googleapis.com/flutter_infra_release/releases/"
#: (RUNNER_OS, RUNNER_ARCH) -> (archive below BASE_URL, its SHA-256).
#: Only the runners the release jobs use: ``ubuntu-latest``, ``windows-latest``
#: and ``macos-latest`` (which is Apple silicon).
ARCHIVES = {
    ("Linux", "X64"): (
        f"stable/linux/flutter_linux_{VERSION}-stable.tar.xz",
        "e1ec95e6c550458a34de93580cb85dac24da0e9bedb9bb42811f050ac5a0c7d5",
    ),
    ("Windows", "X64"): (
        f"stable/windows/flutter_windows_{VERSION}-stable.zip",
        "88da00194893bf9543fc47c0bf31e6de978d49ffdb9c2f6e30c46dde0116c768",
    ),
    ("macOS", "ARM64"): (
        f"stable/macos/flutter_macos_arm64_{VERSION}-stable.zip",
        "0d4d1d3f379d18aff392291be6871d63bf090a9e81078d4c4bc84e6208603dca",
    ),
}
#: The single top-level directory of every Flutter archive.
ROOT = "flutter"
ATTEMPTS = 3
#: The real archives are 1.5 to 2.2 GB; refuse to fill the disk with more.
MAX_BYTES = 3 * 1024 * 1024 * 1024
#: No link target in a real SDK comes close to this.
MAX_LINK_BYTES = 4096
#: Names Windows treats as devices, whatever extension follows.
DEVICES = frozenset(
    ["CON", "PRN", "AUX", "NUL"]
    + [f"{port}{number}" for port in ("COM", "LPT") for number in range(10)]
)


class SetupError(Exception):
    """Flutter could not be installed safely."""


def download(
    url: str,
    target: Path,
    opener: Callable = urllib.request.urlopen,
    pause: Callable[[float], None] = time.sleep,
) -> None:
    """Stream ``url`` to a file, retrying failures.  Integrity is checked later."""
    for attempt in range(1, ATTEMPTS + 1):
        try:
            with opener(url, timeout=120) as response, target.open("wb") as out:
                size = 0
                while chunk := response.read(1024 * 1024):
                    size += len(chunk)
                    if size > MAX_BYTES:
                        raise SetupError(f"download is larger than {MAX_BYTES} bytes")
                    out.write(chunk)
            return
        except (OSError, http.client.HTTPException) as error:
            if attempt == ATTEMPTS:
                raise SetupError(f"could not download {url}: {error}") from error
            pause(5 * attempt)


def verify(archive: BinaryIO, digest: str) -> None:
    """Hash the open file, then rewind it.

    The caller unpacks from this same handle, so the bytes that were checked
    are the bytes that are read: swapping the path in between changes nothing.
    """
    hasher = hashlib.sha256()
    while chunk := archive.read(1024 * 1024):
        hasher.update(chunk)
    if hasher.hexdigest() != digest:
        raise SetupError(
            f"SHA-256 mismatch: expected {digest}, got {hasher.hexdigest()}"
        )
    archive.seek(0)


def safe_parts(name: str) -> tuple[str, ...]:
    """Split an entry name, refusing anything that could leave ``flutter/``.

    =====================  ================================
    refused                because
    =====================  ================================
    ``/etc/passwd``        absolute
    ``flutter/../x``       climbs out
    ``flutter\\x``          a separator on Windows
    ``flutter/c:x``        a drive or a stream on Windows
    ``other/x``            not under the one expected root
    ``flutter/x.``         Windows drops a final dot or space
    ``flutter/nul.txt``    a device on Windows
    =====================  ================================
    """
    path = PurePosixPath(name)
    if (
        path.is_absolute()
        or ".." in path.parts
        or "\\" in name
        or ":" in name
        or "\0" in name
        or path.parts[:1] != (ROOT,)
        or any(
            part.rstrip(". ") != part
            or part.split(".")[0].rstrip(" ").upper() in DEVICES
            for part in path.parts
        )
    ):
        raise SetupError(f"unsafe archive entry {name!r}")
    return path.parts


def check_link(parts: tuple[str, ...], target: str) -> None:
    """A link must be relative and, read lexically, stay under ``flutter/``."""
    resolved = posixpath.normpath(posixpath.join(*parts[:-1], target))
    if (
        len(parts) < 2
        or not target
        or target.startswith("/")
        or "\\" in target
        or ":" in target
        or "\0" in target
        or resolved.split("/")[0] != ROOT
    ):
        raise SetupError(f"unsafe link {'/'.join(parts)!r} -> {target!r}")


def write_file(source: BinaryIO, target: Path, mode: int) -> None:
    """Create one new file.  ``x`` refuses to overwrite an earlier entry."""
    target.parent.mkdir(parents=True, exist_ok=True)
    with target.open("xb") as out:
        shutil.copyfileobj(source, out, 1024 * 1024)
    # Permissions only: set-uid, set-gid and sticky bits are dropped.
    if mode & 0o777:
        target.chmod(mode & 0o777)


def unpack_zip(archive: BinaryIO, destination: Path, links: list) -> None:
    """The Windows and macOS archives.  ``zipfile`` forgets Unix modes."""
    with zipfile.ZipFile(archive) as bundle:
        for entry in bundle.infolist():
            parts = safe_parts(entry.filename)
            mode = entry.external_attr >> 16
            if stat.S_ISLNK(mode):
                # A zip stores a link as a file whose content is the target.
                if entry.file_size > MAX_LINK_BYTES:
                    raise SetupError(f"unsafe link {entry.filename!r}")
                links.append((parts, bundle.read(entry).decode("utf-8")))
            elif entry.is_dir():
                destination.joinpath(*parts).mkdir(parents=True, exist_ok=True)
            else:
                with bundle.open(entry) as source:
                    write_file(source, destination.joinpath(*parts), mode)


def unpack_tar(archive: BinaryIO, destination: Path, links: list) -> None:
    """The Linux archive, read front to back (xz cannot seek cheaply)."""
    with tarfile.open(fileobj=archive, mode="r|xz") as bundle:
        for member in bundle:
            parts = safe_parts(member.name)
            if member.issym():
                links.append((parts, member.linkname))
            elif member.isdir():
                destination.joinpath(*parts).mkdir(parents=True, exist_ok=True)
            elif member.isreg():
                source = bundle.extractfile(member)
                write_file(source, destination.joinpath(*parts), member.mode)
            else:
                # Hard links, devices and pipes have no business in an SDK.
                raise SetupError(f"unsafe archive entry {member.name!r}")


def unpack(archive: BinaryIO, name: str, destination: Path) -> None:
    """Unpack ``name`` into the empty directory ``destination``."""
    links: list[tuple[tuple[str, ...], str]] = []
    extract = unpack_zip if name.endswith(".zip") else unpack_tar
    extract(archive, destination, links)

    # Every file is on disk; only now do links come into being.
    for parts, target in links:
        check_link(parts, target)
    made = []
    for parts, target in links:
        link = destination.joinpath(*parts)
        # The parent must be a real directory, not something reached by a link.
        if any(
            destination.joinpath(*parts[:i]).is_symlink() for i in range(1, len(parts))
        ):
            raise SetupError(f"unsafe link {'/'.join(parts)!r} is below a link")
        link.parent.mkdir(parents=True, exist_ok=True)
        # Fails if anything is already there.
        link.symlink_to(target)
        made.append(link)

    inside = os.path.realpath(destination / ROOT)
    for link in made:
        real = os.path.realpath(link)
        if os.path.commonpath([inside, real]) != inside:
            raise SetupError(f"unsafe link {link} resolves to {real}")


def reported_version(launcher: Path) -> str:
    """Ask the installed Flutter which version it is."""
    done = subprocess.run(
        [str(launcher), "--suppress-analytics", "--version", "--machine"],
        check=True,
        capture_output=True,
        text=True,
        timeout=600,
    )
    # A first run may print progress before the JSON object.
    start = done.stdout.find("{")
    try:
        return json.JSONDecoder().raw_decode(done.stdout[start:])[0]["frameworkVersion"]
    except (ValueError, KeyError) as error:
        raise SetupError(
            f"Flutter did not report a version: {done.stdout!r}"
        ) from error


def install(
    env: Mapping[str, str],
    archives: Mapping[tuple[str, str], tuple[str, str]] = ARCHIVES,
    fetch: Callable[[str, Path], None] = download,
    extract: Callable[[BinaryIO, str, Path], None] = unpack,
    ask_version: Callable[[Path], str] = reported_version,
) -> Path:
    """Install into the runner's tool cache and return the ``bin`` directory."""
    needed = ("RUNNER_OS", "RUNNER_ARCH", "RUNNER_TOOL_CACHE", "GITHUB_PATH")
    missing = [n for n in needed if not env.get(n)]
    if missing:
        raise SetupError(f"missing environment variables: {', '.join(missing)}")
    runner = (env["RUNNER_OS"], env["RUNNER_ARCH"])
    if runner not in archives:
        raise SetupError(f"no pinned Flutter archive for runner {runner}")
    name, digest = archives[runner]

    # Kept short: Windows paths inside the SDK are already over 200 characters.
    destination = Path(env["RUNNER_TOOL_CACHE"]) / "flutter-fp" / VERSION
    # A private, freshly made directory: nothing else can have put a file there.
    with tempfile.TemporaryDirectory(dir=env.get("RUNNER_TEMP") or None) as scratch:
        archive = Path(scratch) / "flutter-archive"
        fetch(BASE_URL + name, archive)
        with archive.open("rb") as handle:
            verify(handle, digest)
            # Never reuse an earlier directory: only verified bytes may be run.
            if destination.exists():
                shutil.rmtree(destination)
            destination.mkdir(parents=True)
            try:
                extract(handle, name, destination)
            except BaseException:
                shutil.rmtree(destination, ignore_errors=True)
                raise

    binaries = destination / ROOT / "bin"
    # Windows runs flutter.bat; Unix runs the `flutter` shell script.
    launcher = binaries / ("flutter.bat" if runner[0] == "Windows" else "flutter")
    if not launcher.is_file():
        raise SetupError(f"Flutter launcher is missing: {launcher}")
    actual = ask_version(launcher)
    if actual != VERSION:
        raise SetupError(f"installed Flutter reports {actual}, not {VERSION}")
    with open(env["GITHUB_PATH"], "a", encoding="utf-8") as out:
        out.write(f"{binaries}\n")
    return binaries


def main(env: Mapping[str, str] = os.environ) -> int:
    try:
        binaries = install(env)
    except (
        SetupError,
        OSError,
        UnicodeDecodeError,
        zipfile.BadZipFile,
        tarfile.TarError,
        subprocess.SubprocessError,
    ) as error:
        print(f"::error::install_flutter: {error}")
        return 1
    print(f"Installed Flutter {VERSION} in {binaries}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
