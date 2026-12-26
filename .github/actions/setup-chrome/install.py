"""Download one exact Chrome for Testing build, verify it, and unpack it.

Run by ``action.yml`` next to this file, with ``python -I`` and only the
standard library of Python 3.11 or later (for ``hashlib.file_digest``).
Everything it needs arrives in environment variables that the GitHub runner
sets, plus ``CHROME_VERSION`` from the caller.

The order is the point of the program::

    version  ->  expected SHA-256 (checksums.json)   unknown version: stop
    download ->  actual SHA-256                      different: stop
    zip      ->  only plain files under chrome-<platform>/
    chrome   ->  must report the version we asked for

Nothing from the archive is written, let alone run, before its digest matches.
"""

from __future__ import annotations

import hashlib
import http.client
import json
import os
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import time
import urllib.request
import zipfile
from collections.abc import Callable, Mapping
from pathlib import Path, PurePosixPath

HERE = Path(__file__).resolve().parent
CHECKSUMS = HERE / "checksums.json"
#: The bucket Google publishes Chrome for Testing to.
BASE_URL = "https://storage.googleapis.com/chrome-for-testing-public"
VERSION = re.compile(r"[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+")
#: (RUNNER_OS, RUNNER_ARCH) -> Chrome for Testing platform name.
PLATFORMS = {("Linux", "X64"): "linux64", ("Windows", "X64"): "win64"}
ATTEMPTS = 3
#: ``hashlib.file_digest``, used to check the archive, first appeared here.
MIN_PYTHON = (3, 11)
#: The real archives are about 200 MB; refuse to fill the disk with anything else.
MAX_BYTES = 600 * 1024 * 1024


class SetupError(Exception):
    """Chrome could not be installed safely."""


def expected_digest(version: str, platform: str, checksums: Path) -> str:
    if VERSION.fullmatch(version) is None:
        raise SetupError(f"chrome-version must be four numbers, got {version!r}")
    table = json.loads(checksums.read_text(encoding="utf-8"))
    digest = table.get(version, {}).get(platform)
    if digest is None:
        raise SetupError(f"no reviewed checksum for Chrome {version} on {platform}")
    return digest


def download(url: str, target: Path, opener: Callable = urllib.request.urlopen,
             pause: Callable[[float], None] = time.sleep) -> None:
    """Fetch ``url``, retrying network failures. Integrity is checked later."""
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


def verify(archive: Path, digest: str) -> None:
    with archive.open("rb") as handle:
        actual = hashlib.file_digest(handle, "sha256").hexdigest()
    if actual != digest:
        raise SetupError(f"SHA-256 mismatch: expected {digest}, got {actual}")


def unpack(archive: Path, prefix: str, destination: Path) -> None:
    """Write the files under ``prefix/`` into ``destination``.

    ``zipfile`` forgets Unix permissions, so they are restored here (without
    set-uid and friends). Links and names that leave the prefix are refused.
    """
    with zipfile.ZipFile(archive) as bundle:
        for entry in bundle.infolist():
            path = PurePosixPath(entry.filename)
            mode = entry.external_attr >> 16
            if (path.is_absolute() or ".." in path.parts or "\\" in entry.filename
                    or ":" in entry.filename or path.parts[:1] != (prefix,)
                    or stat.S_ISLNK(mode)):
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


def reported_version(binary: Path, platform: str) -> str:
    """Ask the installed browser which version it is."""
    if platform == "win64":
        # chrome.exe prints nothing for --version; read the file's metadata.
        # The path travels in the environment, not inside the command text.
        command = ["powershell", "-NoProfile", "-NonInteractive", "-Command",
                   "(Get-Item -LiteralPath $env:CHROME_BINARY).VersionInfo.ProductVersion"]
    else:
        command = [str(binary), "--version"]
    done = subprocess.run(command, check=True, capture_output=True, text=True, timeout=60,
                          env={**os.environ, "CHROME_BINARY": str(binary)})
    match = VERSION.search(done.stdout)
    if match is None:
        raise SetupError(f"Chrome did not report a version: {done.stdout!r}")
    return match[0]


def install(env: Mapping[str, str], checksums: Path = CHECKSUMS,
            fetch: Callable[[str, Path], None] = download,
            ask_version: Callable[[Path, str], str] = reported_version) -> Path:
    runner = (env.get("RUNNER_OS", ""), env.get("RUNNER_ARCH", ""))
    platform = PLATFORMS.get(runner)
    if platform is None:
        raise SetupError(f"unsupported runner {runner}; add it and its checksum")
    version = env.get("CHROME_VERSION", "")
    digest = expected_digest(version, platform, checksums)
    missing = [n for n in ("RUNNER_TOOL_CACHE", "GITHUB_OUTPUT", "GITHUB_PATH")
               if not env.get(n)]
    if missing:
        raise SetupError(f"missing environment variables: {', '.join(missing)}")

    destination = Path(env["RUNNER_TOOL_CACHE"]) / "chrome-for-testing" / version / "x64"
    with tempfile.TemporaryDirectory(dir=env.get("RUNNER_TEMP") or None) as scratch:
        archive = Path(scratch) / "chrome.zip"
        fetch(f"{BASE_URL}/{version}/{platform}/chrome-{platform}.zip", archive)
        verify(archive, digest)
        # Never reuse an earlier directory: only verified bytes may be run.
        if destination.exists():
            shutil.rmtree(destination)
        destination.mkdir(parents=True)
        unpack(archive, f"chrome-{platform}", destination)

    binary = destination / ("chrome.exe" if platform == "win64" else "chrome")
    if not binary.is_file():
        raise SetupError(f"Chrome executable is missing: {binary}")
    actual = ask_version(binary, platform)
    if actual != version:
        raise SetupError(f"installed Chrome reports {actual}, not {version}")
    with open(env["GITHUB_OUTPUT"], "a", encoding="utf-8") as out:
        out.write(f"chrome-path={binary}\nchrome-version={actual}\n")
    with open(env["GITHUB_PATH"], "a", encoding="utf-8") as out:
        out.write(f"{destination}\n")
    return binary


def main(env: Mapping[str, str] = os.environ,
         python: tuple[int, ...] = tuple(sys.version_info[:3])) -> int:
    # Say so up front, rather than fail with a traceback after the download.
    if python < MIN_PYTHON:
        found = ".".join(map(str, python))
        print(f"::error::setup-chrome: needs Python 3.11 or later, got {found}")
        return 1
    try:
        binary = install(env)
    except (SetupError, OSError, ValueError, zipfile.BadZipFile,
            subprocess.SubprocessError) as error:
        print(f"::error::setup-chrome: {error}")
        return 1
    print(f"Installed {binary}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
