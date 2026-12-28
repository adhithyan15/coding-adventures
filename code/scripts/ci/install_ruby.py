"""Download one exact prebuilt Ruby, verify it, and put it on PATH.

Why this exists
===============

``publish.yml`` builds the gem that is pushed to RubyGems, and it used
``ruby/setup-ruby`` to get a Ruby: somebody else's program running in a job
whose output users download.  This script does the one thing that was needed
from it, and nothing else.

What it does
============

::

    download ruby-3.4.12-ubuntu-24.04-x64.tar.gz from ruby/ruby-builder
    hash it ---- differs from the SHA-256 below? ----> stop, nothing unpacked
    check every entry ---- anything odd? -----------> stop, nothing unpacked
    unpack into /opt/hostedtoolcache/Ruby/3.4.12/x64
    run     ---- `ruby -v` must say 3.4.12, and `gem --version` must run
    append its bin/ to GITHUB_PATH, so later steps find this `ruby` first

The version and digest are constants, not inputs: there is nothing a caller
(or whoever dispatches a release) can inject.

Where the trust comes from, and where it stops
==============================================

The archive is the prebuilt Ruby that ``ruby/setup-ruby`` itself downloads.
``ruby/ruby-builder`` publishes **no signed digest** for it, so ``SHA256`` is
*trust on first use*: it is the hash of the file as downloaded on 2026-12-28.
The pin guarantees that a release never runs bytes other than those.  It does
not prove that those bytes were built honestly.

What was checked when the pin was made:

* ``ruby -v`` reports ``3.4.12 (2026-10-23 revision 366f5fdc00)``, the commit
  that the ``v3_4_12`` tag of ``ruby/ruby`` names.
* The 967 ``.rb`` files under ``lib/ruby/3.4.0`` that have a source file at
  that tag are byte-identical to it.  Three more (under ``digest/`` and
  ``io/console/``) match their ``ext/`` sources.  The rest are generated at
  build time.
* ``ruby-builder`` builds with ``ruby-build``, whose 3.4.12 recipe pins the
  official source tarball at the SHA-256 ruby-lang.org publishes.

Not checked: the compiled binaries and extensions, the generated files, and
the bundled gems.

To move to another version, change ``VERSION`` and the pin together: download
the new asset, repeat the checks above, and record its ``sha256sum``.  Keep
``VERSION`` equal to ``ruby`` in ``mise.toml`` (a test insists).

Why the install directory is fixed
==================================

This Ruby was configured with ``--prefix=/opt/hostedtoolcache/Ruby/3.4.12/x64``
and its library search paths are compiled in.  Unpacked anywhere else it
cannot find its own standard library.  That prefix is the tool cache of
GitHub's Ubuntu runners, so the jobs that call this pin ``ubuntu-24.04``.

Run it as ``python3 -I code/scripts/ci/install_ruby.py``.  Only the standard
library is used, so any runner Python will do.
"""

from __future__ import annotations

import hashlib
import http.client
import os
import shutil
import subprocess
import tarfile
import tempfile
import time
import urllib.request
from collections.abc import Callable, Mapping
from dataclasses import dataclass
from pathlib import Path, PurePosixPath
from typing import BinaryIO

VERSION = "3.4.12"
TOOL_CACHE = Path("/opt/hostedtoolcache")
ATTEMPTS = 3
#: The real archive is about 42 MB; refuse to fill the disk with anything else.
MAX_BYTES = 200 * 1024 * 1024


@dataclass(frozen=True)
class Pin:
    """One downloadable Ruby: where it is, and exactly which bytes it must be."""

    url: str
    sha256: str
    #: The single top-level directory inside the archive.
    root: str


#: Keyed by (``RUNNER_OS``, ``RUNNER_ARCH``).  Add a row only for a platform a
#: release job really uses.
PINS: Mapping[tuple[str, str], Pin] = {
    ("Linux", "X64"): Pin(
        url=(
            "https://github.com/ruby/ruby-builder/releases/download/"
            f"ruby-{VERSION}/ruby-{VERSION}-ubuntu-24.04-x64.tar.gz"
        ),
        sha256="c711e610c39b1e341138e78a2adeecd378e7b4ded326ae8ff601d3ea29443f2b",
        root="x64",
    ),
}


class SetupError(Exception):
    """Ruby could not be installed safely."""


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


def check_entries(members: list[tarfile.TarInfo], root: str) -> None:
    """Refuse the whole archive unless every entry is harmless.

    Three kinds of entry are allowed, which is all the real archive holds:

    ===========  ====================================================
    directory    inside ``root/``
    file         inside ``root/``
    symlink      pointing at a *file in its own directory*, by name
                 (``libruby.so.3.4 -> libruby.so.3.4.12``)
    ===========  ====================================================

    A link that names only a sibling cannot leave the tree.  Nothing may be
    listed twice, or lie "beneath" a file or a link, so no write can be
    redirected.  Hard links, devices and pipes are refused.
    """
    by_path: dict[PurePosixPath, tarfile.TarInfo] = {}
    for entry in members:
        path = PurePosixPath(entry.name)
        if (
            path.is_absolute()
            or ".." in path.parts
            or "\\" in entry.name
            or path.parts[:1] != (root,)
            or not (entry.isdir() or entry.isreg() or entry.issym())
            or path in by_path
        ):
            raise SetupError(f"unsafe archive entry {entry.name!r}")
        by_path[path] = entry

    for path, entry in by_path.items():
        for parent in path.parents:
            above = by_path.get(parent)
            if above is not None and not above.isdir():
                raise SetupError(f"unsafe archive entry {entry.name!r}")
        if entry.issym():
            link = entry.linkname
            target = by_path.get(path.parent / link)
            if (
                link in ("", ".", "..")
                or "/" in link
                or "\\" in link
                or target is None
                or not target.isreg()
            ):
                raise SetupError(f"unsafe symlink {entry.name!r} -> {link!r}")


def unpack(archive: BinaryIO, root: str, destination: Path) -> None:
    """Write what is under ``root/`` into ``destination``, after checking it all.

    Only the permission bits ``rwxr-xr-x`` are honoured: no set-uid, and
    nothing group- or world-writable.
    """
    with tarfile.open(fileobj=archive, mode="r:gz") as bundle:
        members = bundle.getmembers()
        check_entries(members, root)
        links = []
        for entry in members:
            target = destination.joinpath(*PurePosixPath(entry.name).parts[1:])
            if entry.isdir():
                target.mkdir(parents=True, exist_ok=True)
                continue
            target.parent.mkdir(parents=True, exist_ok=True)
            if entry.issym():
                links.append((target, entry.linkname))
                continue
            source = bundle.extractfile(entry)
            with source, target.open("xb") as out:
                shutil.copyfileobj(source, out)
            target.chmod(entry.mode & 0o755)
        # Links are made last, so no file is ever written through one.
        for target, link in links:
            target.symlink_to(link)


def reported_versions(binaries: Path) -> tuple[str, str]:
    """Run the installed ``ruby -v`` and ``gem --version``."""

    def run(*command: str) -> str:
        done = subprocess.run(
            list(command), check=True, capture_output=True, text=True, timeout=120
        )
        return done.stdout.strip()

    return (
        run(str(binaries / "ruby"), "-v"),
        run(str(binaries / "gem"), "--version"),
    )


def install(
    env: Mapping[str, str],
    pins: Mapping[tuple[str, str], Pin] = PINS,
    tool_cache: Path = TOOL_CACHE,
    fetch: Callable[[str, Path], None] = download,
    ask_versions: Callable[[Path], tuple[str, str]] = reported_versions,
) -> Path:
    """Install into the runner's tool cache and return the ``bin`` directory."""
    needed = ("RUNNER_OS", "RUNNER_ARCH", "RUNNER_TOOL_CACHE", "GITHUB_PATH")
    missing = [name for name in needed if not env.get(name)]
    if missing:
        raise SetupError(f"missing environment variables: {', '.join(missing)}")
    platform = (env["RUNNER_OS"], env["RUNNER_ARCH"])
    pin = pins.get(platform)
    if pin is None:
        raise SetupError(f"no pinned Ruby for {platform}")
    if Path(env["RUNNER_TOOL_CACHE"]) != tool_cache:
        raise SetupError(f"this Ruby only runs from a tool cache at {tool_cache}")

    destination = tool_cache / "Ruby" / VERSION / pin.root
    # A private, freshly made directory: nothing else can have put a file there.
    with tempfile.TemporaryDirectory(dir=env.get("RUNNER_TEMP") or None) as scratch:
        archive = Path(scratch) / "ruby.tar.gz"
        fetch(pin.url, archive)
        with archive.open("rb") as handle:
            verify(handle, pin.sha256)
            # Never reuse an earlier directory: only verified bytes may be run.
            if destination.is_symlink():
                destination.unlink()
            elif destination.exists():
                shutil.rmtree(destination)
            destination.mkdir(parents=True)
            unpack(handle, pin.root, destination)

    binaries = destination / "bin"
    ruby_version, _gem_version = ask_versions(binaries)
    if not ruby_version.startswith(f"ruby {VERSION} "):
        raise SetupError(f"installed Ruby reports {ruby_version!r}, not {VERSION}")
    with open(env["GITHUB_PATH"], "a", encoding="utf-8") as out:
        out.write(f"{binaries}\n")
    return binaries


def main(env: Mapping[str, str] = os.environ) -> int:
    try:
        binaries = install(env)
    except (SetupError, OSError, tarfile.TarError, subprocess.SubprocessError) as error:
        print(f"::error::install_ruby: {error}")
        return 1
    print(f"Installed Ruby {VERSION} in {binaries}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
