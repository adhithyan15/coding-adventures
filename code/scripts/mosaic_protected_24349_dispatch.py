"""Collect requested extern contexts for PR 24349 from protected main."""

from __future__ import annotations

import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path, PurePosixPath
from urllib.request import HTTPRedirectHandler, Request, build_opener

REPO = "adhithyan15/coding-adventures"
REMOTE = f"https://github.com/{REPO}.git"
PR = 24349
OID = re.compile(r"[0-9a-f]{40}")
GIT_ENV = {
    "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull,
    "GIT_NO_REPLACE_OBJECTS": "1", "GIT_NO_LAZY_FETCH": "1", "GIT_TERMINAL_PROMPT": "0",
}
SCRIPT = "code/scripts/mosaic_protected_24349_dispatch.py"
LAUNCHER = "code/scripts/mosaic_protected_extern_issuer.py"
SEEDER = "code/scripts/mosaic_cargo_cache_seed.py"
PIN = "code/specs/data/mosaic-24349-toolchain.json"
TRUSTED_FILES = (
    SCRIPT, LAUNCHER, SEEDER, PIN, "code/scripts/mosaic_capability_policy.py",
    "code/scripts/cargo_lockfiles.py",
)
CRATE = "code/packages/rust/cli-builder"
HOST = "x86_64-unknown-linux-gnu"
VERSION = "1.100.0"
PROGRAMS = tuple(f"code/programs/rust/{name}" for name in (
    "closurec", "cowsay", "grammar-tools", "unix-tools",
))
LOCKS = ("code/packages/rust/Cargo.lock", *(f"{program}/Cargo.lock" for program in PROGRAMS))
MAX_INPUT = 2 * 1024 * 1024
# Reviewed Cargo censuses for the ADJ bounded-source dependency and the
# audio-time-pitch workspace member, independently or together.
# All profiles retain the exact five-lock crates.io archive inventory.
APPROVED_INPUT_PROFILES = frozenset({
    (2105, "3498041245485886421a040e73fafcaae956ba19089b42d8a3ef2d78505f1bf1"),
    (2106, "9597e1f9d4ce611d73c771a213df4f0f1f497a2317f8933388e10a28d0a292f3"),
    (2105, "02646f95ffffa9781c8d67a85d5da07bdbcb79a30d9c7698f3c15c044d3038ce"),
    (2106, "983f03cdc57a3d4c2ed6e9fe55a500c6305ca9f5bfa043573a75a844a032ef2d"),
})


class EvidenceError(Exception):
    """A required authority, input or identity could not be established."""


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def read_file(path, limit=MAX_INPUT):
    with path.open("rb") as source:
        data = source.read(limit + 1)
    if len(data) > limit:
        raise EvidenceError("input exceeds the protected bound")
    return data


def api(path):
    request = Request(
        f"https://api.github.com/repos/{REPO}/{path}",
        headers={"Accept": "application/vnd.github+json", "User-Agent": "protected-extern-evidence"},
    )
    with build_opener(NoRedirect).open(request, timeout=20) as response:
        data = response.read(MAX_INPUT + 1)
    if len(data) > MAX_INPUT:
        raise EvidenceError("official response exceeds the protected bound")
    return json.loads(data)


def oid(value):
    if not isinstance(value, str) or not OID.fullmatch(value):
        raise EvidenceError("expected a full Git object ID")
    return value


def official_snapshot(base, reviewed_head, expected_tree, read=api):
    if oid(read("git/ref/heads/main")["object"]["sha"]) != base:
        raise EvidenceError("protected main moved")
    pr = read(f"pulls/{PR}")
    if (
        pr["number"] != PR or pr["state"] != "open" or pr["mergeable"] is not True
        or pr["base"]["ref"] != "main" or pr["base"]["repo"]["full_name"] != REPO
        or oid(pr["base"]["sha"]) != base or pr["head"]["repo"]["full_name"] != REPO
        or oid(pr["head"]["sha"]) != reviewed_head or base == reviewed_head
    ):
        raise EvidenceError("official PR does not match the requested review")
    merge = oid(pr["merge_commit_sha"])
    data = read(f"git/commits/{merge}")
    if (oid(data["sha"]) != merge or oid(data["tree"]["sha"]) != expected_tree
            or [oid(p["sha"]) for p in data["parents"]] != [base, reviewed_head]):
        raise EvidenceError("official synthetic merge has different parents or tree")
    return {"base": base, "head": reviewed_head, "merge": merge, "tree": expected_tree}


def child(command, directory, env, timeout=30, stdin=None, output=subprocess.PIPE):
    # Candidate-controlled diagnostics never become workflow commands.
    result = subprocess.run(
        command, cwd=directory, env=env, timeout=timeout, input=stdin,
        stdin=subprocess.DEVNULL if stdin is None else None, stdout=output,
        stderr=subprocess.DEVNULL, check=False, close_fds=True,
    )
    if result.returncode:
        raise EvidenceError(f"{Path(command[0]).name} failed in the protected step")
    return result.stdout


def git(root, *args, timeout=30, stdin=None, hydrate=False):
    env = {"PATH": os.defpath, "HOME": str(root.parent), **GIT_ENV}
    if hydrate:
        env.pop("GIT_NO_LAZY_FETCH")
    return child([
        "/usr/bin/git", "-c", "core.hooksPath=/dev/null", "-c", "core.fsmonitor=false",
        "-c", "submodule.recurse=false", *args,
    ], root, env, timeout, stdin)


def checkout(root, commit, patterns):
    git(root, "sparse-checkout", "set", "--no-cone", "--stdin", stdin="\n".join(patterns).encode() + b"\n")
    # No contributor program, build or checkout action runs. Missing data
    # needed by the pinned offline metadata collector fails closed.
    git(root, "checkout", "--quiet", "--detach", commit, timeout=420, hydrate=True)
    if git(root, "rev-parse", "HEAD^{commit}").decode().strip() != commit:
        raise EvidenceError("local checkout differs from its authenticated commit")


def verify_native(lines, subject):
    if lines.decode().split() != [subject[key] for key in ("merge", "tree", "base", "head")]:
        raise EvidenceError("native Git merge object differs from the official snapshot")


def cargo_input_map(listing):
    approved_rows = []
    extra = []
    for record in listing.split(b"\0"):
        if not record:
            continue
        meta, name = record.split(b"\t", 1)
        mode, kind, identity = meta.decode("ascii").split()
        if mode in ("120000", "160000"):
            raise EvidenceError("the protected checkout cannot contain a link or submodule")
        path = PurePosixPath(name.decode())
        cargo_config = path.parent.name == ".cargo" and path.name in ("config", "config.toml")
        if path.name in ("Cargo.toml", "Cargo.lock") or str(path) == "mise.toml" or cargo_config:
            if kind != "blob" or mode != "100644":
                raise EvidenceError("Cargo inputs must be regular non-executable files")
            oid(identity)
            approved_rows.append(record)
        elif (path.name in ("rust-toolchain", "rust-toolchain.toml", ".gitattributes")
              or (path.parent.name == ".cargo" and path.name.startswith("credentials"))):
            extra.append(record)
    return approved_rows, extra


def approved_inputs(issuer, subject, snapshot):
    options = ("ls-tree", "-r", "-z", "--full-tree")
    approved, approved_extra = cargo_input_map(git(issuer, *options, snapshot["base"], timeout=60))
    candidate, candidate_extra = cargo_input_map(git(subject, *options, snapshot["merge"], timeout=60))
    digest = hashlib.sha256(b"".join(row + b"\0" for row in approved)).hexdigest()
    if ((len(approved), digest) not in APPROVED_INPUT_PROFILES
            or approved != candidate or approved_extra != candidate_extra):
        raise EvidenceError("the complete Cargo input map differs from approved main")
    return digest


def verify_issuer(issuer, base, running):
    for path in TRUSTED_FILES:
        item = issuer / path
        if item.resolve() != item or not item.is_file():
            raise EvidenceError("an issuer prerequisite is missing or redirected in protected main")
        expected = git(issuer, "cat-file", "blob", f"{base}:{path}")
        if read_file(item) != expected or (path == SCRIPT and read_file(running) != expected):
            raise EvidenceError("the executed issuer source differs from protected main")


def lock_plan(root, subject):
    digests = {}
    for path in LOCKS:
        item = root / path
        if item.resolve() != item or not item.is_file():
            raise EvidenceError("a requested lockfile is missing or redirected")
        data = read_file(item)
        if data != git(root, "cat-file", "blob", f"{subject['merge']}:{path}"):
            raise EvidenceError("requested lockfile differs from the merge")
        digests[path] = hashlib.sha256(data).hexdigest()
    return {
        "schema": "mosaic-cargo-lock-plan-v1", "head": subject["merge"],
        "tree": subject["tree"], "locks": digests,
    }


def validate_envelope(evidence, base, snapshot):
    requested = {
        (f"{CRATE}/Cargo.toml", None), *((f"{program}/Cargo.toml", HOST) for program in PROGRAMS),
    }
    contexts = evidence["contexts"]
    actual = {(c["resolution_manifest"], c["resolution_target"]) for c in contexts}
    if (evidence["issuer_commit"] != base or evidence["subject"] != snapshot
            or evidence["scope"] != "requested-contexts-only"
            or evidence["schema"] != "mosaic-protected-extern-evidence-v1"
            or actual != requested or len(contexts) != len(requested)
            or any(c["head"] != snapshot["merge"] or c["crate"] != CRATE
                   or c["module_source"] != f"{CRATE}/src/argv.rs" for c in contexts)):
        raise EvidenceError("launcher output differs from the approved request")


def verify_workflow_identity(base, workflow_sha):
    if oid(workflow_sha) != oid(base):
        raise EvidenceError("the workflow definition differs from protected main")


def validate_cache_receipt(receipt, snapshot, plan_bytes):
    # The seeder checks the locked data. The worker independently binds its
    # receipt to this exact subject, plan, source and approved archive census.
    expected = {
        "schema": "mosaic-cargo-cache-evidence-v1", "head": snapshot["merge"],
        "tree": snapshot["tree"], "lock_plan_sha256": hashlib.sha256(plan_bytes).hexdigest(),
        "locks": 5, "archives": 384, "index_names": 342, "source": "crates.io-https",
    }
    if receipt != expected or any(type(receipt[key]) is not int for key in ("locks", "archives", "index_names")):
        raise EvidenceError("the protected Cargo cache receipt differs from the approved plan")


def issue(stage, event, base, workflow_sha, run_id, attempt, rustup):
    verify_workflow_identity(base, workflow_sha)
    inputs = json.loads(read_file(event))["inputs"]
    reviewed_head, expected_tree = oid(inputs["expected_head"]), oid(inputs["expected_tree"])
    if not all(re.fullmatch(r"[1-9][0-9]{0,19}", value) for value in (run_id, attempt)):
        raise EvidenceError("invalid hosted run identity")
    snapshot = official_snapshot(base, reviewed_head, expected_tree)
    issuer = stage / "issuer"
    checkout(issuer, base, tuple(f"/{path}" for path in TRUSTED_FILES))
    verify_issuer(issuer, base, Path(__file__).resolve())
    subject = stage / "subject"
    subject.mkdir()
    git(subject, "init", "--quiet", "--template=")
    git(subject, "remote", "add", "origin", REMOTE)
    git(subject, "fetch", "--quiet", "--no-tags", "--no-recurse-submodules", "--depth=2",
        "--filter=blob:none", "origin", snapshot["merge"], timeout=120)
    verify_native(git(subject, "show", "-s", "--format=%H %T %P", snapshot["merge"]), snapshot)
    input_digest = approved_inputs(issuer, subject, snapshot)
    checkout(subject, snapshot["merge"], (
        "/mise.toml", "/.cargo/", "/Cargo.toml", "/Cargo.lock", "/code/.cargo/",
        "/code/packages/.cargo/", "/code/programs/.cargo/", "/code/programs/rust/.cargo/",
        "/code/packages/rust/", *(f"/{program}/" for program in PROGRAMS),
    ))
    plan = stage / "lock-plan.json"
    plan_bytes = json.dumps(lock_plan(subject, snapshot), sort_keys=True).encode()
    plan.write_bytes(plan_bytes)
    cache = stage / "cargo-home"
    python = "/usr/bin/python3"
    clean = {"PATH": os.defpath, "HOME": str(stage), **GIT_ENV}
    cache_result = stage / "cache-receipt.json"
    with cache_result.open("xb") as output:
        child([python, "-IB", str(issuer / SEEDER), "--checkout", str(subject), "--lock-plan", str(plan),
               "--cargo-home", str(cache), "--download-crates-io"], stage, clean, 780, output=output)
    cache_receipt = json.loads(read_file(cache_result, limit=4096))
    validate_cache_receipt(cache_receipt, snapshot, plan_bytes)
    if read_file(plan) != plan_bytes:
        raise EvidenceError("the approved lock plan changed during seeding")
    pin = json.loads(read_file(issuer / PIN))
    if pin.get("version") != VERSION or pin.get("host") != HOST:
        raise EvidenceError("unexpected protected toolchain pin")
    # The hosted agent supplies its bootstrap executable. The authenticated
    # launcher verifies the independently pinned compiler files before use.
    rustup = rustup.resolve(strict=True)
    if not rustup.is_file() or rustup.is_relative_to(stage):
        raise EvidenceError("the hosted rustup executable is unavailable")
    rustup_home = stage / "rustup"
    child([str(rustup), "toolchain", "install", f"{VERSION}-{HOST}", "--profile", "minimal", "--no-self-update"],
          stage, {**clean, "RUSTUP_HOME": str(rustup_home), "CARGO_HOME": str(stage / "rustup-cargo-home")},
          240, output=subprocess.DEVNULL)
    args = [python, "-IB", str(issuer / LAUNCHER), "--root", str(subject), "--issuer-root", str(issuer),
            "--issuer-commit", base, "--trusted-toolchain", str(rustup_home / "toolchains" / f"{VERSION}-{HOST}"),
            "--toolchain-fingerprints", str(issuer / PIN), "--trusted-cargo-home", str(cache),
            "--crate", CRATE, "--module", "argv", "--target", HOST, "--timeout", "420"]
    for key, value in snapshot.items():
        args.extend([f"--{key}", value])
    for program in PROGRAMS:
        args.extend(["--resolve-from", program])
    result = stage / "issuer-output.json"
    with result.open("xb") as output:
        child(args, stage, clean, 440, output=output)
    evidence = json.loads(read_file(result))
    validate_envelope(evidence, base, snapshot)
    if official_snapshot(base, reviewed_head, expected_tree) != snapshot:
        raise EvidenceError("official snapshot moved while collecting evidence")
    verify_native(git(subject, "show", "-s", "--format=%H %T %P", "HEAD"), snapshot)
    verify_issuer(issuer, base, Path(__file__).resolve())
    artifact = {"schema": "mosaic-protected-24349-run-v1", "repository": REPO, "pr": PR,
                "workflow": ".github/workflows/mosaic_protected_24349.yml",
                "workflow_sha": workflow_sha, "run_id": run_id, "run_attempt": attempt,
                "cargo_input_map_sha256": input_digest, "cache_receipt": cache_receipt,
                "evidence": evidence}
    out = json.dumps(artifact, sort_keys=True).encode()
    if len(out) > MAX_INPUT:
        raise EvidenceError("artifact exceeds the protected size bound")
    with (stage / "evidence.json").open("xb") as output:
        output.write(out)


if __name__ == "__main__":
    try:
        stage, event, base, workflow_sha, identity, attempt, rustup = sys.argv[1:]
        issue(Path(stage).resolve(strict=True), Path(event), base, workflow_sha, identity, attempt, Path(rustup))
    except (EvidenceError, KeyError, TypeError, OSError, ValueError, subprocess.SubprocessError):
        sys.exit("Protected extern evidence unavailable. No artifact was issued.")
