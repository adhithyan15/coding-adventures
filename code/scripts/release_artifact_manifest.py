#!/usr/bin/env python3
"""Record what a build job produced, and check it in the job that publishes.

Build and publish run on different machines. The build job runs package code and
build backends; the publish job holds a credential and runs neither. What
crosses between them is an uploaded artifact:

    release/
      manifest.json     {"version": 1, "files": {"<name>": "<sha256>"}}
      dist/<name>...    the files to upload

and, over a second channel (a job output), the sha256 of ``manifest.json``.

``write`` runs in the build job; ``verify`` runs in the publish job before any
credential is used.

What this protects against
==========================

* a file added to, dropped from, or changed in the artifact between the jobs;
* a build that produced something other than what the release tag names: each
  file's name **and the name and version recorded inside it** must be the tag's
  package and version. That expectation comes from ``parse-tag``, not from the
  build job, so a hostile build cannot use this run to publish another project.

What it does NOT protect against
================================

A compromised build job writes the artifact *and* its manifest. Malicious
*contents* under the right name and version pass every check here. The split
keeps such code away from the publishing credential; it does not make the
built files trustworthy.

Standard library only, except that a gem's spec is read by the runner's own
RubyGems (``read_gem_spec.rb``). Nothing in an archive is executed or extracted.
"""

from __future__ import annotations

import argparse
import email.message
import email.parser
import hashlib
import json
import os
import re
import subprocess
import sys
import tarfile
import zipfile
from collections.abc import Callable
from pathlib import Path

#: PEP 440, as written in the specification's appendix.
PEP440 = re.compile(
    r"v?(?:(?P<epoch>[0-9]+)!)?(?P<release>[0-9]+(?:\.[0-9]+)*)"
    r"(?:[-_.]?(?P<pre_l>alpha|a|beta|b|preview|pre|c|rc)[-_.]?(?P<pre_n>[0-9]+)?)?"
    r"(?:-(?P<post_n1>[0-9]+)|[-_.]?(?P<post_l>post|rev|r)[-_.]?(?P<post_n2>[0-9]+)?)?"
    r"(?:[-_.]?(?P<dev_l>dev)[-_.]?(?P<dev_n>[0-9]+)?)?",
    re.IGNORECASE,
)
PRE_SPELLING = {"alpha": "a", "beta": "b", "c": "rc", "pre": "rc", "preview": "rc"}
#: Large enough for any metadata file, small enough to stop a decompression bomb.
METADATA_LIMIT = 8 * 1024 * 1024


class ManifestError(Exception):
    """The artifact is not what may be published."""


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for block in iter(lambda: handle.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def flat_files(directory: Path) -> list[Path]:
    """The regular files of ``directory``; anything else is refused."""
    if not directory.is_dir():
        raise ManifestError(f"not a directory: {directory}")
    paths = sorted(directory.iterdir())
    if not paths:
        raise ManifestError(f"nothing was built into {directory}")
    for path in paths:
        if path.is_symlink() or not path.is_file():
            raise ManifestError(f"not a regular file: {path.name}")
        if re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._+-]*", path.name) is None:
            raise ManifestError(f"unexpected characters in a file name: {path.name!r}")
    return paths


def write_manifest(dist: Path, out: Path) -> str:
    """Write the manifest for ``dist``; return the manifest's own sha256."""
    files = {path.name: sha256_file(path) for path in flat_files(dist)}
    out.write_text(
        json.dumps({"version": 1, "files": files}, sort_keys=True), encoding="utf-8"
    )
    return sha256_file(out)


def check_manifest(dist: Path, manifest: Path, expected_sha256: str) -> list[Path]:
    """The files of ``dist``, if they are exactly what the manifest lists."""
    if sha256_file(manifest) != expected_sha256:
        raise ManifestError("manifest.json is not the one the build job reported")
    document = json.loads(manifest.read_text(encoding="utf-8"))
    if not isinstance(document, dict) or document.get("version") != 1:
        raise ManifestError("manifest.json is not a version-1 manifest")
    listed = document.get("files")
    paths = flat_files(dist)
    if not isinstance(listed, dict) or set(listed) != {p.name for p in paths}:
        raise ManifestError(
            f"file set differs from the manifest: found {[p.name for p in paths]}"
        )
    for path in paths:
        if sha256_file(path) != listed[path.name]:
            raise ManifestError(f"sha256 differs from the manifest: {path.name}")
    return paths


def project_name(name: str) -> str:
    """PEP 503 normalisation: ``A_b.c`` and ``a-b-c`` are one project."""
    return re.sub(r"[-_.]+", "-", name).lower()


def pep440(version: str) -> str:
    """The canonical spelling, as build backends put it in file names."""
    match = PEP440.fullmatch(version.strip())
    if match is None:
        raise ManifestError(f"not a PEP 440 version: {version!r}")
    release = ".".join(str(int(n)) for n in match["release"].split("."))
    out = f"{int(match['epoch'])}!{release}" if int(match["epoch"] or 0) else release
    if match["pre_l"]:
        letter = match["pre_l"].lower()
        out += f"{PRE_SPELLING.get(letter, letter)}{int(match['pre_n'] or 0)}"
    if match["post_l"] or match["post_n1"]:
        out += f".post{int(match['post_n1'] or match['post_n2'] or 0)}"
    if match["dev_l"]:
        out += f".dev{int(match['dev_n'] or 0)}"
    return out


def core_metadata(path: Path) -> email.message.Message:
    """The core metadata inside a wheel or sdist (also what gets uploaded)."""
    if path.name.endswith(".whl"):
        with zipfile.ZipFile(path) as archive:
            infos = archive.infolist()
            names = [info.filename for info in infos]
            found = [
                i for i in infos
                if re.fullmatch(r"[^/]+\.dist-info/METADATA", i.filename)
            ]
            if len(names) != len(set(names)) or len(found) != 1:
                raise ManifestError(f"{path.name}: ambiguous wheel contents")
            if found[0].file_size > METADATA_LIMIT:
                raise ManifestError(f"{path.name}: metadata is too large")
            data = archive.read(found[0])
    else:
        with tarfile.open(path, "r:gz") as archive:
            found = [
                m for m in archive.getmembers()
                if re.fullmatch(r"[^/]+/PKG-INFO", m.name)
            ]
            if len(found) != 1 or not found[0].isfile() or found[0].size > METADATA_LIMIT:
                raise ManifestError(f"{path.name}: expected exactly one PKG-INFO")
            data = archive.extractfile(found[0]).read()
    return email.parser.Parser().parsestr(data.decode("utf-8"))


def metadata_of(path: Path) -> tuple[str, str]:
    """``(Name, Version)`` from inside a wheel or sdist."""
    headers = core_metadata(path)
    names, versions = headers.get_all("Name", []), headers.get_all("Version", [])
    if len(names) != 1 or len(versions) != 1:
        raise ManifestError(f"{path.name}: needs exactly one Name and one Version")
    return names[0].strip(), versions[0].strip()


def check_python(
    paths: list[Path],
    package: str,
    version: str,
    package_dir: str,
    min_wheels: int,
    max_wheels: int | None = None,
) -> None:
    """One sdist plus wheels, all of the tagged project and version."""
    allowed = {project_name(package)}
    if package_dir.startswith("code/programs/"):
        allowed.add(project_name(package) + "-program")  # their naming rule
    want = pep440(version)
    wheels = [p for p in paths if p.name.endswith(".whl")]
    sdists = [p for p in paths if p.name.endswith(".tar.gz")]
    if len(wheels) + len(sdists) != len(paths) or len(sdists) != 1:
        raise ManifestError("expected exactly one .tar.gz and otherwise only wheels")
    if len(wheels) < min_wheels or (max_wheels is not None and len(wheels) > max_wheels):
        raise ManifestError(f"unexpected number of wheels: {len(wheels)}")
    for path in paths:
        if path.name.endswith(".whl"):
            parts = path.name[: -len(".whl")].split("-")
            if len(parts) not in (5, 6):
                raise ManifestError(f"not a wheel file name: {path.name}")
            file_name, file_version = parts[0], parts[1]
        else:
            file_name, _, file_version = path.name[: -len(".tar.gz")].rpartition("-")
        inner_name, inner_version = metadata_of(path)
        for name, found in ((file_name, file_version), (inner_name, inner_version)):
            if project_name(name) not in allowed or pep440(found) != want:
                raise ManifestError(
                    f"{path.name} is {name} {found}, not {package} {want}"
                )


#: What `gem build` puts in a gem. RubyGems also reads a plain `metadata`
#: member, and the later of the two wins, so nothing else is accepted.
GEM_MEMBERS = ("metadata.gz", "data.tar.gz", "checksums.yaml.gz")
#: Gem metadata that tells `gem push` where to send the API key.
GEM_HOST_KEYS = ("allowed_push_host", "default_gem_server")
GEM_HOST = "https://rubygems.org"
SPEC_READER = Path(__file__).resolve().parent / "read_gem_spec.rb"

#: ``read_spec(path) -> {"name": ..., "version": ..., "metadata": {...}}``.
ReadSpec = Callable[[Path], dict]


def rubygems_spec(path: Path) -> dict:
    """The spec as the runner's own RubyGems reads it (see read_gem_spec.rb)."""
    env = {k: v for k, v in os.environ.items() if k not in ("RUBYOPT", "RUBYLIB")}
    done = subprocess.run(
        ["ruby", str(SPEC_READER), str(path.resolve())],
        env=env, capture_output=True, check=False, timeout=120,
    )
    if done.returncode != 0:
        raise ManifestError(f"{path.name}: RubyGems cannot read it")
    return json.loads(done.stdout)


def check_gem(
    paths: list[Path], package: str, version: str, read_spec: ReadSpec = rubygems_spec
) -> None:
    """Exactly one gem, of the tagged name and version, bound for rubygems.org."""
    if len(paths) != 1:
        raise ManifestError("expected exactly one .gem")
    path = paths[0]
    want = version.replace("-", ".pre.")  # Gem::Version's own rewrite
    prefix = f"{package}-{want}"
    platform = re.escape(prefix) + r"-[A-Za-z0-9_-]+\.gem"
    if path.name != f"{prefix}.gem" and not re.fullmatch(platform, path.name):
        raise ManifestError(f"{path.name} is not {prefix}.gem")
    with tarfile.open(path, "r:") as archive:
        members = archive.getmembers()
    names = [member.name for member in members]
    if (
        len(names) != len(set(names))
        or not set(names) <= set(GEM_MEMBERS)
        or not {"metadata.gz", "data.tar.gz"} <= set(names)
        or not all(member.isfile() for member in members)
    ):
        raise ManifestError(f"{path.name}: unexpected gem members {names}")
    spec = read_spec(path)
    if spec["name"] != package or spec["version"] != want:
        raise ManifestError(
            f"{path.name} is {spec['name']!r} {spec['version']!r}, not {package} {want}"
        )
    for key in GEM_HOST_KEYS:
        if spec["metadata"].get(key, GEM_HOST) != GEM_HOST:
            raise ManifestError(f"{path.name}: {key} must be {GEM_HOST} or absent")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    write = commands.add_parser("write")
    write.add_argument("release", type=Path, help="directory holding dist/")
    verify = commands.add_parser("verify")
    verify.add_argument("release", type=Path)
    verify.add_argument("--manifest-sha256", required=True)
    verify.add_argument("--kind", choices=("pypi", "gem"), required=True)
    verify.add_argument("--package", required=True)
    verify.add_argument("--version", required=True)
    verify.add_argument("--package-dir", default="")
    verify.add_argument("--min-wheels", type=int, default=1)
    verify.add_argument("--max-wheels", type=int)
    args = parser.parse_args(argv)
    dist, manifest = args.release / "dist", args.release / "manifest.json"
    try:
        if args.command == "write":
            digest = write_manifest(dist, manifest)
            line = f"manifest_sha256={digest}"
            output = os.environ.get("GITHUB_OUTPUT")
            if output:
                with open(output, "a", encoding="utf-8") as handle:
                    handle.write(line + "\n")
            print(line)
        else:
            if {p.name for p in args.release.iterdir()} != {"dist", "manifest.json"}:
                raise ManifestError("the artifact holds more than dist/ and manifest.json")
            paths = check_manifest(dist, manifest, args.manifest_sha256)
            if args.kind == "pypi":
                check_python(
                    paths, args.package, args.version, args.package_dir,
                    args.min_wheels, args.max_wheels,
                )
            else:
                check_gem(paths, args.package, args.version)
            print(f"verified {len(paths)} file(s): {', '.join(p.name for p in paths)}")
    except (
        ManifestError, OSError, ValueError, subprocess.TimeoutExpired,
        tarfile.TarError, zipfile.BadZipFile, EOFError,
    ) as error:
        print(f"release artifact refused: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
