"""Download one exact Gradle distribution, verify it, and put it on PATH.

Why this exists
===============

The release workflows used ``gradle/actions/setup-gradle``: somebody else's
program running in the jobs that build the apps users download.  It was given
no version, so it did not even install Gradle -- the builds ran whatever the
runner image shipped, and nothing checked those bytes.

What it does
============

::

    download gradle-9.9.4-bin.zip from services.gradle.org
    hash it ---- differs from SHA256 below? ----> stop, nothing is unpacked
    unpack  ---- only plain files under gradle-9.9.4/ are written
    run     ---- `gradle --version` must say 9.9.4
    append its bin/ to GITHUB_PATH, so later steps find this `gradle` first

The version and digest are constants, not inputs: there is nothing a caller
(or whoever dispatches a release) can inject.  The digest is committed here
rather than fetched beside the zip, because a server that can replace one can
replace both.

To move to another version, change both constants, taking the digest from
``https://services.gradle.org/distributions/gradle-<version>-bin.zip.sha256``.

Run it as ``python3 -I code/scripts/ci/install_gradle.py`` after Java is set
up.  Only the standard library is used, so any runner Python will do.
"""

from __future__ import annotations

import hashlib
import http.client
import os
import re
import shutil
import stat
import subprocess
import tempfile
import time
import urllib.request
import zipfile
from collections.abc import Callable, Mapping
from pathlib import Path, PurePosixPath
from typing import BinaryIO

VERSION = "9.9.4"
#: SHA-256 of gradle-9.9.4-bin.zip, as Gradle publishes it.
SHA256 = "b2e9488498a2495d12f499d55c9a16fc48b1961ef051d384e13276e333de9f9b"
URL = f"https://services.gradle.org/distributions/gradle-{VERSION}-bin.zip"
ATTEMPTS = 3
#: The real archive is about 150 MB; refuse to fill the disk with anything else.
MAX_BYTES = 500 * 1024 * 1024


class SetupError(Exception):
    """Gradle could not be installed safely."""


def download(
    url: str,
    target: Path,
    opener: Callable = urllib.request.urlopen,
    pause: Callable[[float], None] = time.sleep,
) -> None:
    """Fetch ``url``, retrying network failures.  Integrity is checked later."""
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


def unpack(archive: BinaryIO, prefix: str, destination: Path) -> None:
    """Write the files under ``prefix/`` into ``destination``.

    ``zipfile`` forgets Unix permissions, so they are restored here (without
    set-uid and friends).  Links and names that leave the prefix are refused.
    """
    with zipfile.ZipFile(archive) as bundle:
        for entry in bundle.infolist():
            path = PurePosixPath(entry.filename)
            mode = entry.external_attr >> 16
            if (
                path.is_absolute()
                or ".." in path.parts
                or "\\" in entry.filename
                or ":" in entry.filename
                or path.parts[:1] != (prefix,)
                or stat.S_ISLNK(mode)
            ):
                raise SetupError(f"unsafe archive entry {entry.filename!r}")
            target = destination.joinpath(*path.parts[1:])
            if entry.is_dir():
                target.mkdir(parents=True, exist_ok=True)
                continue
            target.parent.mkdir(parents=True, exist_ok=True)
            with bundle.open(entry) as source, target.open("xb") as out:
                shutil.copyfileobj(source, out)
            if mode & 0o777:
                target.chmod(mode & 0o777)


def reported_version(launcher: Path) -> str:
    """Ask the installed Gradle which version it is (this needs Java)."""
    done = subprocess.run(
        [str(launcher), "--no-daemon", "--version"],
        check=True,
        capture_output=True,
        text=True,
        timeout=300,
    )
    match = re.search(r"^Gradle (\S+)\s*$", done.stdout, re.MULTILINE)
    if match is None:
        raise SetupError(f"Gradle did not report a version: {done.stdout!r}")
    return match[1]


def install(
    env: Mapping[str, str],
    digest: str = SHA256,
    fetch: Callable[[str, Path], None] = download,
    ask_version: Callable[[Path], str] = reported_version,
) -> Path:
    """Install into the runner's tool cache and return the ``bin`` directory."""
    missing = [n for n in ("RUNNER_TOOL_CACHE", "GITHUB_PATH") if not env.get(n)]
    if missing:
        raise SetupError(f"missing environment variables: {', '.join(missing)}")

    destination = Path(env["RUNNER_TOOL_CACHE"]) / "gradle-first-party" / VERSION
    # A private, freshly made directory: nothing else can have put a file there.
    with tempfile.TemporaryDirectory(dir=env.get("RUNNER_TEMP") or None) as scratch:
        archive = Path(scratch) / "gradle.zip"
        fetch(URL, archive)
        with archive.open("rb") as handle:
            verify(handle, digest)
            # Never reuse an earlier directory: only verified bytes may be run.
            if destination.exists():
                shutil.rmtree(destination)
            destination.mkdir(parents=True)
            unpack(handle, f"gradle-{VERSION}", destination)

    binaries = destination / "bin"
    # Windows runs gradle.bat; Git Bash and Unix run the `gradle` shell script.
    launcher = binaries / ("gradle.bat" if env.get("RUNNER_OS") == "Windows" else "gradle")
    if not launcher.is_file():
        raise SetupError(f"Gradle launcher is missing: {launcher}")
    launcher.chmod(0o755)
    actual = ask_version(launcher)
    if actual != VERSION:
        raise SetupError(f"installed Gradle reports {actual}, not {VERSION}")
    with open(env["GITHUB_PATH"], "a", encoding="utf-8") as out:
        out.write(f"{binaries}\n")
    return binaries


def main(env: Mapping[str, str] = os.environ) -> int:
    try:
        binaries = install(env)
    except (
        SetupError,
        OSError,
        zipfile.BadZipFile,
        subprocess.SubprocessError,
    ) as error:
        print(f"::error::install_gradle: {error}")
        return 1
    print(f"Installed Gradle {VERSION} in {binaries}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
