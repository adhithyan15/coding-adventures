#!/usr/bin/env python3
"""Seed a fresh Cargo sparse cache from an exact protected lock plan.

The protected caller authenticates the plan and checkout. Online seeding uses
only crates.io HTTPS. Offline seeding requires protected index provenance and
checks every locked archive and record again. This tool never invokes Cargo.

The plan schema ``mosaic-cargo-lock-plan-v1`` binds ``head`` and ``tree`` to
``locks``, a map from tracked Cargo.lock paths to their exact SHA-256 digests.
Run with ``python3 -I``. The protected worker controls the plan, checkout and
exclusive parent of the fresh Cargo home, and owns any offline seed cache.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import ssl
import subprocess
import sys
import tempfile
import tomllib
from collections import defaultdict
from contextlib import contextmanager
from pathlib import Path, PurePosixPath
from urllib.parse import quote
from urllib.request import HTTPSHandler, HTTPRedirectHandler, ProxyHandler, build_opener

REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
CACHE_ID = "index.crates.io-1949cf8c6b5b557f"
CACHE_HEADER = b"\x03\x02\x00\x00\x00"
OID = re.compile(r"[0-9a-f]{40}")
SHA256 = re.compile(r"[0-9a-f]{64}")
CRATE = re.compile(r"[A-Za-z0-9][A-Za-z0-9_-]{0,127}")
VERSION = re.compile(r"[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?")
MAX_PLAN = 64 * 1024
MAX_LOCK = 4 * 1024 * 1024
MAX_INDEX = 16 * 1024 * 1024
MAX_ARCHIVE = 64 * 1024 * 1024
GIT_ENV = {
    "PATH": os.defpath, "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull,
    "GIT_NO_REPLACE_OBJECTS": "1", "GIT_NO_LAZY_FETCH": "1", "GIT_TERMINAL_PROMPT": "0",
}


class CacheSeedError(Exception):
    """The lock plan or registry input did not match its approved identity."""


def unique_object(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise CacheSeedError("duplicate JSON property in plan or index")
    return obj


def matches(pattern, value):
    return isinstance(value, str) and pattern.fullmatch(value) is not None


def read_bounded(handle, limit):
    data = handle.read(limit + 1)
    if len(data) > limit:
        raise CacheSeedError("cache input exceeds its byte limit")
    return data


def read_regular(path, limit):
    if path.resolve() != path or not path.is_file():
        raise CacheSeedError(f"missing or redirected input: {path}")
    with path.open("rb") as handle:
        return read_bounded(handle, limit)


def git(checkout, *args):
    result = subprocess.run(
        ["/usr/bin/git", "-C", str(checkout), *args], env=GIT_ENV, stdin=subprocess.DEVNULL,
        capture_output=True, check=False, timeout=30,
    )
    if result.returncode:
        raise CacheSeedError(f"Git {args[0]} could not verify the approved checkout")
    return result.stdout


def merge_lock_registry(body, name, records):
    lock_data = tomllib.loads(body.decode())
    packages = lock_data.get("package")
    if lock_data.get("version") not in (3, 4) or not isinstance(packages, list):
        raise CacheSeedError(f"unsupported Cargo lock format: {name}")
    for entry in packages:
        if not isinstance(entry, dict):
            raise CacheSeedError(f"invalid locked package in {name}")
        if "source" not in entry:
            continue
        if entry["source"] != REGISTRY:
            raise CacheSeedError(f"unapproved locked source in {name}")
        crate, version, expected = (entry.get(key) for key in ("name", "version", "checksum"))
        if not (matches(CRATE, crate) and matches(VERSION, version) and matches(SHA256, expected)):
            raise CacheSeedError(f"invalid crates.io identity in {name}")
        if records[crate].setdefault(version, expected) != expected:
            raise CacheSeedError(f"locked checksums disagree for {crate} {version}")


def read_plan(checkout, path):
    if not path.is_absolute() or path.is_relative_to(checkout):
        raise CacheSeedError("approved lock plan must be outside the subject checkout")
    data = read_regular(path, MAX_PLAN)
    plan = json.loads(data, object_pairs_hook=unique_object)
    if (not isinstance(plan, dict) or set(plan) != {"schema", "head", "tree", "locks"}
            or plan["schema"] != "mosaic-cargo-lock-plan-v1" or not matches(OID, plan["head"])
            or not matches(OID, plan["tree"]) or not isinstance(plan["locks"], dict) or not plan["locks"]):
        raise CacheSeedError("invalid approved lock plan")
    if Path(git(checkout, "rev-parse", "--show-toplevel").decode().strip()) != checkout:
        raise CacheSeedError("subject is not the exact repository root")
    if git(checkout, "show", "-s", "--format=%H %T", "HEAD").decode().split() != [plan["head"], plan["tree"]]:
        raise CacheSeedError("subject commit or tree differs from the lock plan")
    records = defaultdict(dict)
    for name, digest in sorted(plan["locks"].items()):
        lock = PurePosixPath(name)
        if (lock.as_posix() != name or lock.is_absolute() or lock.name != "Cargo.lock"
                or re.fullmatch(r"[A-Za-z0-9._/-]+", name) is None or ".." in lock.parts or not matches(SHA256, digest)):
            raise CacheSeedError("invalid lock path or digest in plan")
        tracked = git(checkout, "ls-tree", "-lz", plan["head"], "--", name)
        header, _, path = tracked.partition(b"\t")
        fields = header.split()
        if len(fields) != 4 or fields[:2] != [b"100644", b"blob"] or path != name.encode() + b"\0":
            raise CacheSeedError(f"lock is not a tracked regular file: {name}")
        body = read_regular(checkout / name, MAX_LOCK)
        if (fields[3] != str(len(body)).encode() or hashlib.sha256(body).hexdigest() != digest
                or git(checkout, "cat-file", "blob", f"{plan['head']}:{name}") != body):
            raise CacheSeedError(f"lock differs from its approved checkout bytes: {name}")
        merge_lock_registry(body, name, records)
    if not records or len({name.lower() for name in records}) != len(records):
        raise CacheSeedError("empty or case-ambiguous registry plan")
    return plan, hashlib.sha256(data).hexdigest(), records


def sparse_path(crate):
    name = crate.lower()
    if len(name) <= 2:
        return f"{len(name)}/{name}"
    if len(name) == 3:
        return f"3/{name[0]}/{name}"
    return f"{name[:2]}/{name[2:4]}/{name}"


def offline_rows(data):
    if not data.startswith(CACHE_HEADER) or not data.endswith(b"\0"):
        raise CacheSeedError("unexpected Cargo sparse cache format")
    fields = data[len(CACHE_HEADER):-1].split(b"\0")
    if not fields[0].startswith(b"etag: ") or len(fields) % 2 != 1:
        raise CacheSeedError("invalid Cargo sparse cache fields")
    return zip(fields[1::2], fields[2::2], strict=True)


def verify_index_rows(crate, locked, rows):
    verified = []
    found = set()
    for version_key, row in rows:
        record = json.loads(row, object_pairs_hook=unique_object)
        if not isinstance(record, dict) or record.get("name") != crate:
            raise CacheSeedError(f"wrong sparse index package identity for {crate}")
        version, digest = record.get("vers"), record.get("cksum")
        if (not matches(VERSION, version) or not matches(SHA256, digest)
                or (version_key is not None and version_key != version.encode()) or version in found or b"\0" in row):
            raise CacheSeedError(f"invalid or duplicate sparse index version for {crate}")
        if version in locked and locked[version] != digest:
            raise CacheSeedError(f"sparse index checksum differs for {crate} {version}")
        found.add(version)
        verified.extend((version.encode(), row))
    if not locked.keys() <= found:
        raise CacheSeedError(f"missing locked index records for {crate}: {', '.join(sorted(locked.keys() - found))}")
    return verified


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


class RegistryInput:
    def __init__(self, cache):
        self.cache = cache
        if cache is None:
            tls = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
            tls.load_verify_locations(cafile="/etc/ssl/certs/ca-certificates.crt")
            self.network = build_opener(ProxyHandler({}), HTTPSHandler(context=tls), NoRedirect())

    def index(self, crate, locked):
        tail = sparse_path(crate)
        if self.cache is not None:
            data = read_regular(self.cache / "registry/index" / CACHE_ID / ".cache" / tail, MAX_INDEX)
            verify_index_rows(crate, locked, offline_rows(data))
            return data
        with self.network.open(f"https://index.crates.io/{tail}", timeout=30) as response:
            data = read_bounded(response, MAX_INDEX)
        rows = verify_index_rows(crate, locked, ((None, row) for row in data.splitlines()))
        # Cargo 1.100 uses sparse cache v3 and index format v2.
        tag = hashlib.sha256(data).hexdigest().encode()
        return CACHE_HEADER + b"\0".join([b'etag: "' + tag + b'"', *rows]) + b"\0"

    @contextmanager
    def archive(self, crate, version):
        basename = f"{crate}-{version}.crate"
        if self.cache is None:
            url = f"https://static.crates.io/crates/{quote(crate, safe='')}/{quote(basename, safe='')}"
            with self.network.open(url, timeout=30) as response:
                yield response
        else:
            path = self.cache / "registry/cache" / CACHE_ID / basename
            if path.resolve() != path or not path.is_file():
                raise CacheSeedError(f"missing or redirected archive: {basename}")
            with path.open("rb") as handle:
                yield handle


def quarantine_archive(source, quarantine, expected, name):
    observed = hashlib.sha256()
    with quarantine.open("xb") as handle:
        while chunk := source.read(65536):
            if handle.tell() + len(chunk) > MAX_ARCHIVE:
                raise CacheSeedError(f"archive exceeds its byte limit: {name}")
            observed.update(chunk)
            handle.write(chunk)
    if observed.hexdigest() != expected:
        raise CacheSeedError(f"locked archive checksum differs: {name}")


def seed_cache(checkout, plan_path, destination, source):
    if (not destination.is_absolute() or destination.resolve() != destination or os.path.lexists(destination)
            or destination.is_relative_to(checkout) or not destination.parent.is_dir()):
        raise CacheSeedError("Cargo home must be a new canonical directory outside the subject")
    if source is not None and (not source.is_absolute() or source.resolve() != source or not source.is_dir()
                               or source.is_relative_to(checkout) or destination.is_relative_to(source)):
        raise CacheSeedError("source cache must be a separate protected directory")
    plan, plan_digest, records = read_plan(checkout, plan_path)
    registry = RegistryInput(source)
    with tempfile.TemporaryDirectory(prefix="cargo-seed-", dir=destination.parent) as temp:
        scratch = Path(temp)
        pending = scratch / "home"
        pending.mkdir(mode=0o700)
        index = pending / "registry/index" / CACHE_ID
        archives = pending / "registry/cache" / CACHE_ID
        index.mkdir(parents=True)
        archives.mkdir(parents=True)
        (index / "config.json").write_text(json.dumps({"dl": "https://static.crates.io/crates", "api": "https://crates.io"}) + "\n")
        quarantine = scratch / "archive"
        for crate, locked in sorted(records.items()):
            path = index / ".cache" / sparse_path(crate)
            data = registry.index(crate, locked)
            path.parent.mkdir(exist_ok=True, parents=True)
            path.write_bytes(data)
            for version, digest in sorted(locked.items()):
                name = f"{crate}-{version}.crate"
                with registry.archive(crate, version) as archive:
                    quarantine_archive(archive, quarantine, digest, name)
                quarantine.rename(archives / name)
        # The protected worker owns this private output parent exclusively.
        if read_plan(checkout, plan_path)[1] != plan_digest or os.path.lexists(destination):
            raise CacheSeedError("approved plan or Cargo home changed during seeding")
        pending.rename(destination)
    return {"schema": "mosaic-cargo-cache-evidence-v1", "head": plan["head"], "tree": plan["tree"],
            "lock_plan_sha256": plan_digest, "locks": len(plan["locks"]), "index_names": len(records),
            "archives": sum(map(len, records.values())), "source": "offline-cache" if source else "crates.io-https"}


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    for name in ("checkout", "lock-plan", "cargo-home"):
        parser.add_argument(f"--{name}", type=Path, required=True)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--source-cache", type=Path)
    source.add_argument("--download-crates-io", action="store_true")
    args = parser.parse_args()
    try:
        if not sys.flags.isolated:
            raise CacheSeedError("run cache seeding with python3 -I")
        result = seed_cache(args.checkout.resolve(), args.lock_plan, args.cargo_home, args.source_cache)
    except (CacheSeedError, OSError, ValueError, RecursionError, subprocess.SubprocessError) as error:
        print(f"verified Cargo cache unavailable: {json.dumps(str(error))}", file=sys.stderr)
        return 2
    print(json.dumps(result, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main())
