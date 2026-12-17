"""Closed NN59 read protocol. Injected callbacks are caller capabilities.

Matching fences are observations, not an atomic snapshot or write authority.
No network/clock services are acquired by this module. Raw JSON/body budgets
are distinct from transport memory and hard wall-clock liveness guarantees.
"""

from __future__ import annotations

import json
import math
import re

from .lifecycle import ContractError, compact_bytes
from .release_descriptor import CAPS

BASE = "/repos/adhithyan15/coding-adventures/"
TAG_PATTERN = r"nn59-affine-v1-([0-9a-f]{40})-[a-z0-9][a-z0-9-]{0,31}"
ABSENT = object()


def _need(condition, message):
    if not condition:
        raise ContractError("release read: " + message)


def _sha(value):
    _need(type(value) is str and re.fullmatch(r"[0-9a-f]{40}", value) is not None, "invalid SHA")
    return value


def validate_relative_path(path):
    _need(type(path) is str and len(path) <= 220 and path.startswith(BASE), "path/origin rejected")
    tail = path[len(BASE) :]
    if re.fullmatch(r"(?:releases/tags/|git/ref/tags/)" + TAG_PATTERN, tail):
        return
    if re.fullmatch(r"git/tags/[0-9a-f]{40}", tail):
        return
    match = re.fullmatch(r"releases/([1-9][0-9]{0,15})/assets\?per_page=100&page=[12]", tail)
    _need(match is not None and int(match[1]) <= 2**53 - 1, "endpoint rejected")


def _pairs(pairs):
    result = {}
    for key, value in pairs:
        _need(key not in result, "duplicate upstream JSON key")
        result[key] = value
    return result


def _number(token, integer=False):
    _need(len(token) <= 24, "numeric token exceeds bound")
    value = int(token) if integer else float(token)
    _need(integer or math.isfinite(value), "nonfinite JSON number")
    return value


def _constant(_token):
    raise ContractError("release read: nonfinite JSON constant")


def _raw_json(body):
    try:
        text = body.decode("utf-8")
        depth = 0
        quoted = escaped = False
        for char in text:
            if quoted:
                if escaped:
                    escaped = False
                elif char == "\\":
                    escaped = True
                elif char == '"':
                    quoted = False
            elif char == '"':
                quoted = True
            elif char in "[{":
                depth += 1
                _need(depth <= 8, "upstream JSON too deep")
            elif char in "]}":
                depth -= 1
                _need(depth >= 0, "unbalanced upstream JSON")
        _need(not quoted and depth == 0, "unterminated upstream JSON")
        return json.loads(text, object_pairs_hook=_pairs, parse_int=lambda t: _number(t, True), parse_float=_number, parse_constant=_constant)
    except (ValueError, UnicodeError, RecursionError) as exc:
        raise ContractError("release read: invalid upstream JSON") from exc


def _object(value):
    _need(type(value) is dict, "upstream object required")
    return value


def read_release_state_capsule(tag, *, get, now):
    """Return only a bounded observed capsule; real classifier remains separate."""
    _need(type(tag) is str and len(tag) <= 90, "invalid tag type/size")
    match = re.fullmatch(TAG_PATTERN, tag)
    _need(match is not None and callable(get) and callable(now), "invalid tag/capabilities")
    source = match[1]
    start = now()
    _need(type(start) in (int, float) and math.isfinite(start), "invalid clock")
    last = start
    calls = total = 0

    def clock():
        nonlocal last
        value = now()
        _need(type(value) in (int, float) and math.isfinite(value) and value >= last and value - start < 30, "observed deadline/clock violation")
        last = value
        return value

    def fetch(path, allow_absent=False):
        nonlocal calls, total
        validate_relative_path(path)
        remaining = 30 - (clock() - start)
        _need(calls < 16, "GET count exceeded")
        calls += 1
        response = get(path, max_bytes=65536, timeout_seconds=min(3, remaining))
        clock()
        _need(type(response) is tuple and len(response) == 2, "transport response shape")
        status, body = response
        _need(type(status) is int and 100 <= status <= 599, "transport status type")
        _need(type(body) is bytes and len(body) <= 65536, "response body cap/type")
        total += len(body)
        _need(total <= 1048576, "aggregate body cap")
        _need(status == 200 or (status == 404 and allow_absent), "HTTP error is not absence")
        value = _raw_json(body)
        if status == 404:
            _need(type(value) is dict and value.get("message") == "Not Found", "unqualified404")
            return ABSENT
        return value

    def observe():
        release = fetch(BASE + "releases/tags/" + tag, True)
        ref = fetch(BASE + "git/ref/tags/" + tag, True)
        target = None
        if ref is not ABSENT:
            obj = _object(_object(ref).get("object"))
            seen = set()
            while obj.get("type") == "tag":
                sha = _sha(obj.get("sha"))
                _need(len(seen) < 4 and sha not in seen, "tag peel limit/cycle")
                seen.add(sha)
                obj = _object(_object(fetch(BASE + "git/tags/" + sha)).get("object"))
            _need(obj.get("type") == "commit", "tag must target commit")
            target = _sha(obj.get("sha"))
        if release is ABSENT:
            _need(target is None, "orphan tag collision")
            return {"format": "NN59-release-state-v1", "repository": "adhithyan15/coding-adventures", "tag_target": None, "release": None}, None
        release = _object(release)
        identity = release.get("id")
        _need(type(identity) is int and 0 < identity <= 2**53 - 1, "invalid release ID")
        _need(target == source and release.get("tag_name") == tag and release.get("target_commitish") == source, "source/tag mismatch")
        for key, wanted in (("immutable", True), ("draft", False), ("prerelease", False)):
            _need(type(release.get(key)) is bool and release[key] is wanted, "unconfirmed release flags")
        assets = fetch(BASE + f"releases/{identity}/assets?per_page=100&page=1")
        terminal = fetch(BASE + f"releases/{identity}/assets?per_page=100&page=2")
        _need(type(assets) is list and len(assets) == 11 and type(terminal) is list and not terminal, "incomplete/extra asset pages")
        names = set(CAPS) | {"release-descriptor.json"}
        seen = set()
        projected = []
        for asset in assets:
            asset = _object(asset)
            name = asset.get("name")
            _need(type(name) is str and name in names and name not in seen, "unknown/duplicate asset")
            seen.add(name)
            size, digest = asset.get("size"), asset.get("digest")
            _need(asset.get("state") == "uploaded" and type(size) is int and 0 < size <= 110592, "unconfirmed asset state/size")
            _need(type(digest) is str and re.fullmatch(r"sha256:[0-9a-f]{64}", digest) is not None, "unconfirmed asset digest")
            projected.append({"name": name, "state": "uploaded", "size": size, "digest": digest})
        projected.sort(key=lambda row: row["name"])
        return {
            "format": "NN59-release-state-v1",
            "repository": "adhithyan15/coding-adventures",
            "tag_target": target,
            "release": {"tag_name": tag, "target_commitish": source, "immutable": True, "draft": False, "prerelease": False, "assets": projected},
        }, identity

    first = observe()
    second = observe()
    _need(first == second, "cross-request drift")
    raw = compact_bytes(first[0])
    _need(len(raw) <= 8192, "capsule exceeds cap")
    return raw
