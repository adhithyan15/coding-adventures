#!/usr/bin/env python3
"""Rehearse the map family's versioned Go closure in an isolated file proxy.

The repository manifests are *read only*. This tool reads one exact Git tree,
rewrites copies of seven go.mod files, and tests the benchmark module as a
no-replace consumer of six provisional v0.0.1 modules. The generated proxy is
local evidence, never a public release or a proposed version number.
"""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path, PurePosixPath
import re
import subprocess
import sys
import zipfile


PREFIX = "github.com/adhithyan15/coding-adventures/code/packages/go/"
VERSION = "v0.0.1"
SOURCE_DIR = "code/packages/go"
DEPENDENCIES = (
    "hash-functions",
    "hash-map",
    "separate-chaining-hash-map",
    "open-addressing-hash-map",
    "concurrent-hash-map",
    "concurrent-hash-map-variants",
)
CONSUMER = "hash-map-variants-bench"
EXPECTED_REQUIRES = {
    "hash-functions": set(),
    "hash-map": set(),
    "separate-chaining-hash-map": {"hash-functions"},
    "open-addressing-hash-map": {"hash-functions"},
    "concurrent-hash-map": {"hash-map"},
    "concurrent-hash-map-variants": {
        "separate-chaining-hash-map",
        "open-addressing-hash-map",
        "hash-functions",  # indirect in the source manifest
    },
    CONSUMER: set(DEPENDENCIES),
}
SHA_RE = re.compile(r"[0-9a-f]{40}\Z")
REQUIRE_RE = re.compile(r"^\s*([A-Za-z0-9./_-]+)\s+(v\S+)(?:\s|$)")


def git(repo: Path, *args: str) -> bytes:
    return subprocess.check_output(["git", "-C", str(repo), *args])


def source_files(repo: Path, commit: str, name: str) -> dict[str, bytes]:
    """Read only ordinary tracked files below one known module directory."""
    base = f"{SOURCE_DIR}/{name}/"
    raw = git(repo, "ls-tree", "-r", "-z", commit, "--", base)
    files: dict[str, bytes] = {}
    for record in raw.split(b"\0"):
        if not record:
            continue
        metadata, path_bytes = record.split(b"\t", 1)
        mode, kind, _oid = metadata.decode("ascii").split(" ")
        if kind != "blob" or mode not in ("100644", "100755"):
            raise ValueError(f"non-ordinary source entry in {name}")
        path = path_bytes.decode("utf-8")
        if not path.startswith(base):
            raise ValueError(f"entry escapes {base}")
        relative = path.removeprefix(base)
        parts = PurePosixPath(relative).parts
        if (
            not parts
            or relative.startswith("/")
            or any(p in (".", "..") for p in parts)
        ):
            raise ValueError(f"unsafe source path in {name}")
        files[relative] = git(repo, "show", f"{commit}:{path}")
    if "go.mod" not in files:
        raise ValueError(f"missing go.mod in {name}")
    return files


def rewrite_manifest(name: str, original: bytes) -> bytes:
    """Repoint only known sibling requirements in a temporary manifest copy."""
    text = original.decode("utf-8")
    expected_module = PREFIX + name
    if not re.search(r"(?m)^module " + re.escape(expected_module) + r"\s*$", text):
        raise ValueError(f"unexpected module path for {name}")
    lines: list[str] = []
    requires: set[str] = set()
    replacements: set[str] = set()
    in_replace = False
    for line in text.splitlines(keepends=True):
        stripped = line.strip()
        if in_replace:
            if stripped == ")":
                in_replace = False
                continue
            if stripped and not stripped.startswith("//"):
                replacements.add(check_replacement(stripped))
            continue
        if stripped == "replace (":
            in_replace = True
            continue
        if stripped.startswith("replace "):
            replacements.add(check_replacement(stripped.removeprefix("replace ")))
            continue
        match = REQUIRE_RE.match(stripped.removeprefix("require "))
        if match:
            module, version = match.groups()
            if not module.startswith(PREFIX):
                raise ValueError(f"external requirement in {name}: {module}")
            sibling = module.removeprefix(PREFIX)
            if sibling not in EXPECTED_REQUIRES[name] or version != "v0.0.0":
                raise ValueError(
                    f"unexpected sibling requirement in {name}: {module} {version}"
                )
            requires.add(sibling)
            line = line.replace(f"{module} {version}", f"{module} {VERSION}", 1)
        lines.append(line)
    if in_replace or requires != EXPECTED_REQUIRES[name]:
        raise ValueError(f"incomplete dependency graph for {name}: {sorted(requires)}")
    if replacements != requires:
        raise ValueError(f"replacement set differs from requirements for {name}")
    rewritten = "".join(lines)
    if re.search(r"(?m)^\s*replace\b", rewritten) or "v0.0.0" in rewritten:
        raise ValueError(f"unresolved local dependency in {name}")
    return rewritten.encode("utf-8")


def check_replacement(line: str) -> str:
    pieces = line.split()
    if len(pieces) != 3 or pieces[1] != "=>":
        raise ValueError(f"unexpected replace directive: {line}")
    module, _arrow, target = pieces
    if not module.startswith(PREFIX):
        raise ValueError(f"non-sibling replacement: {line}")
    sibling = module.removeprefix(PREFIX)
    if sibling not in DEPENDENCIES or target != f"../{sibling}":
        raise ValueError(f"unexpected local replacement: {line}")
    return sibling


def write_files(directory: Path, files: dict[str, bytes]) -> None:
    for relative, data in sorted(files.items()):
        target = directory.joinpath(*PurePosixPath(relative).parts)
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)


def write_proxy_module(
    proxy: Path, name: str, files: dict[str, bytes], commit_time: str
) -> None:
    module = PREFIX + name
    version_dir = proxy / module / "@v"
    version_dir.mkdir(parents=True, exist_ok=True)
    (version_dir / "list").write_text(VERSION + "\n", encoding="ascii")
    (version_dir / f"{VERSION}.mod").write_bytes(files["go.mod"])
    (version_dir / f"{VERSION}.info").write_text(
        json.dumps({"Version": VERSION, "Time": commit_time}, separators=(",", ":"))
        + "\n",
        encoding="ascii",
    )
    with zipfile.ZipFile(
        version_dir / f"{VERSION}.zip", "w", compression=zipfile.ZIP_DEFLATED
    ) as archive:
        for relative, data in sorted(files.items()):
            entry = zipfile.ZipInfo(
                f"{module}@{VERSION}/{relative}", date_time=(1980, 1, 1, 0, 0, 0)
            )
            entry.compress_type = zipfile.ZIP_DEFLATED
            entry.external_attr = 0o100644 << 16
            archive.writestr(entry, data)


def json_stream(data: str) -> list[dict[str, object]]:
    decoder = json.JSONDecoder()
    items: list[dict[str, object]] = []
    position = 0
    while position < len(data):
        while position < len(data) and data[position].isspace():
            position += 1
        if position == len(data):
            break
        item, position = decoder.raw_decode(data, position)
        if not isinstance(item, dict):
            raise ValueError("Go JSON stream contains a non-object")
        items.append(item)
    return items


def run_go(
    go_binary: Path,
    consumer: Path,
    env: dict[str, str],
    log_dir: Path,
    label: str,
    *args: str,
) -> str:
    result = subprocess.run(
        [str(go_binary), *args],
        cwd=consumer,
        env=env,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        timeout=600,
        check=False,
    )
    (log_dir / f"{label}.log").write_text(result.stdout, encoding="utf-8")
    if result.returncode:
        raise RuntimeError(
            f"go {' '.join(args)} failed ({result.returncode}); see {label}.log"
        )
    return result.stdout


def rehearse(
    repo: Path, commit: str, expected_tree: str, output: Path, go_binary: Path
) -> dict[str, object]:
    if not SHA_RE.fullmatch(commit) or not SHA_RE.fullmatch(expected_tree):
        raise ValueError("source commit and tree must be full lowercase SHA-1 IDs")
    if not go_binary.is_file() or not os.access(go_binary, os.X_OK):
        raise ValueError("pinned Go executable is unavailable")
    actual_commit = (
        git(repo, "rev-parse", "--verify", f"{commit}^{{commit}}").decode().strip()
    )
    actual_tree = git(repo, "rev-parse", f"{commit}^{{tree}}").decode().strip()
    if actual_commit != commit or actual_tree != expected_tree:
        raise ValueError("source commit/tree mismatch")
    if output.exists():
        raise ValueError("output destination must not exist")
    output.mkdir(parents=True)
    proxy = output / "proxy"
    consumer = output / "consumer"
    log_dir = output / "logs"
    log_dir.mkdir()
    source_time = git(repo, "show", "-s", "--format=%cI", commit).decode().strip()
    # The Go proxy accepts RFC3339 offsets; this commit's exact time is stable.
    for name in (*DEPENDENCIES, CONSUMER):
        files = source_files(repo, commit, name)
        files["go.mod"] = rewrite_manifest(name, files["go.mod"])
        if name == CONSUMER:
            write_files(consumer, files)
        else:
            write_proxy_module(proxy, name, files, source_time)

    env = os.environ.copy()
    env.update(
        {
            "GOPATH": str(output / "gopath"),
            "GOMODCACHE": str(output / "gopath" / "pkg" / "mod"),
            "GOCACHE": str(output / "gocache"),
            "GOPROXY": proxy.resolve().as_uri(),
            "GOSUMDB": "off",
            "GONOPROXY": "",
            "GONOSUMDB": "",
            "GOPRIVATE": "",
            "GOWORK": "off",
            "GOTOOLCHAIN": "local",
            "GOENV": "off",
            "GOFLAGS": "",
            "CGO_ENABLED": "1",  # Go's race detector requires cgo on this Linux host.
        }
    )
    version = run_go(go_binary, consumer, env, log_dir, "version", "version").strip()
    if "go1.26.1" not in version:
        raise ValueError(f"expected pinned Go 1.26.1, got {version}")
    observed_env = json.loads(
        run_go(
            go_binary,
            consumer,
            env,
            log_dir,
            "go-env",
            "env",
            "-json",
            "GOOS",
            "GOARCH",
            "CGO_ENABLED",
            "GOENV",
            "GOFLAGS",
            "GOPROXY",
            "GOSUMDB",
        )
    )
    expected_env = {
        "GOOS": "linux",
        "GOARCH": "amd64",
        "CGO_ENABLED": "1",
        "GOENV": "",  # go env reports an empty value when GOENV=off.
        "GOFLAGS": "",
        "GOPROXY": env["GOPROXY"],
        "GOSUMDB": "off",
    }
    if observed_env != expected_env:
        raise ValueError(
            f"Go environment differs from the pinned local profile: {observed_env}"
        )
    downloads = json_stream(
        run_go(
            go_binary,
            consumer,
            env,
            log_dir,
            "download",
            "mod",
            "download",
            "-json",
            "all",
        )
    )
    modules = json_stream(
        run_go(
            go_binary, consumer, env, log_dir, "modules", "list", "-m", "-json", "all"
        )
    )
    expected = {PREFIX + name for name in DEPENDENCIES}
    downloaded = {str(item.get("Path")): item for item in downloads}
    listed = {str(item.get("Path")): item for item in modules if not item.get("Main")}
    if set(downloaded) != expected or set(listed) != expected:
        raise ValueError("resolved module set differs from the six-module closure")
    cache = Path(env["GOMODCACHE"]).resolve()
    for module in expected:
        download = downloaded[module]
        listing = listed[module]
        if download.get("Version") != VERSION or listing.get("Version") != VERSION:
            raise ValueError(f"wrong provisional version for {module}")
        if (
            not download.get("Sum")
            or not download.get("GoModSum")
            or download.get("Error")
        ):
            raise ValueError(f"missing local download checksum for {module}")
        if "Replace" in listing:
            raise ValueError(f"module unexpectedly replaced: {module}")
        for key, value in (("Zip", download.get("Zip")), ("Dir", listing.get("Dir"))):
            if not value or not Path(str(value)).resolve().is_relative_to(cache):
                raise ValueError(
                    f"{key} for {module} is outside fresh local module cache"
                )
    if "replace" in (consumer / "go.mod").read_text(encoding="utf-8"):
        raise ValueError("temporary consumer manifest still has replace")
    run_go(go_binary, consumer, env, log_dir, "verify", "mod", "verify")
    run_go(go_binary, consumer, env, log_dir, "vet", "vet", "./...")
    run_go(go_binary, consumer, env, log_dir, "build", "build", "./...")
    run_go(
        go_binary, consumer, env, log_dir, "race", "test", "-race", "-count=1", "./..."
    )
    report: dict[str, object] = {
        "source_commit": commit,
        "source_tree": expected_tree,
        "version": VERSION,
        "go_version": version,
        "go_environment": observed_env,
        "proxy": "temporary file-backed Go proxy",
        "sumdb": "off",
        "modules": sorted(expected),
        "consumer": PREFIX + CONSUMER,
        "checks": ["download", "module-list", "verify", "vet", "build", "race-test"],
    }
    (output / "report.json").write_text(
        json.dumps(report, indent=2) + "\n", encoding="utf-8"
    )
    return report


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--source-commit", required=True)
    parser.add_argument("--source-tree", required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--go", type=Path, required=True)
    args = parser.parse_args()
    try:
        report = rehearse(
            args.repo.resolve(),
            args.source_commit,
            args.source_tree,
            args.output.resolve(),
            args.go.resolve(),
        )
    except (
        OSError,
        ValueError,
        RuntimeError,
        subprocess.CalledProcessError,
        subprocess.TimeoutExpired,
    ) as error:
        print(f"closure rehearsal failed: {error}", file=sys.stderr)
        return 1
    print(json.dumps(report, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
