#!/usr/bin/env python3
"""Upload already-built distributions to PyPI with trusted publishing.

Run by the PyPI publish jobs after ``release_artifact_manifest.py verify``:

    python3 -I code/scripts/publish_pypi.py --dist "$RUNNER_TEMP/release/dist"

It exchanges the job's OIDC identity for a short-lived PyPI token (see
``trusted_publishing.py``) and uploads each file itself. Nothing is built and
nothing is installed: no third-party code is in the process that holds the token.

The upload
==========

One ``multipart/form-data`` POST per file to PyPI's upload API
(https://docs.pypi.org/api/upload/), authenticated as ``__token__``. PyPI takes
a release's metadata from the *form fields*, not from the file, so every core
metadata header is sent along. The field names and shapes follow twine 7.0.0
(``package.py`` and ``repository.py``)::

    Classifier: a        ->  classifiers=a         (repeated)
    Requires-Dist: x     ->  requires_dist=x       (repeated)
    Project-URL: L, u    ->  project_urls="L, u"   (repeated)
    License-File: f      ->  license_file=f        (repeated)
    message body         ->  description

One difference from ``pypa/gh-action-pypi-publish``: that action also signs
PEP 740 attestations. This script uploads without them.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import os
import re
import secrets
import sys
from collections.abc import Callable, Mapping
from pathlib import Path

# Appended, not prepended: nothing here may shadow a standard module.
sys.path.append(str(Path(__file__).resolve().parent))
import release_artifact_manifest as ram
import trusted_publishing as tp

AUDIENCE = "pypi"
MINT_URL = "https://pypi.org/_/oidc/mint-token"
UPLOAD_URL = "https://upload.pypi.org/legacy/"

#: Header -> form field, for headers that appear once.
SINGLE = {
    name: name.lower().replace("-", "_")
    for name in (
        "Metadata-Version", "Summary", "Home-Page", "Download-URL", "Author",
        "Author-email", "Maintainer", "Maintainer-email", "License",
        "License-Expression", "Keywords", "Requires-Python",
        "Description-Content-Type",
    )
}
#: Header -> form field, sent once per occurrence.
REPEATED = {
    "Classifier": "classifiers",
    "Platform": "platform",
    "Supported-Platform": "supported_platform",
    "Requires-Dist": "requires_dist",
    "Provides-Dist": "provides_dist",
    "Obsoletes-Dist": "obsoletes_dist",
    "Requires-External": "requires_external",
    "Project-URL": "project_urls",
    "Provides-Extra": "provides_extra",
    "Dynamic": "dynamic",
    "License-File": "license_file",
}


def mint_token(env: Mapping[str, str], http: tp.Http) -> str:
    identity = tp.github_oidc_token(AUDIENCE, env, http)
    what = "PyPI token exchange"
    document = tp.request_json(
        http, what, "POST", MINT_URL, {}, {"token": identity}, (identity,)
    )
    return tp.token_field(document, "token", what)


def form_fields(path: Path) -> list[tuple[str, str]]:
    """The upload form for one distribution, without the file itself."""
    metadata = ram.core_metadata(path)
    name, version = ram.metadata_of(path)
    content = path.read_bytes()
    wheel = path.name.endswith(".whl")
    fields = [
        (":action", "file_upload"),
        ("protocol_version", "1"),
        ("name", re.sub(r"[^A-Za-z0-9.]+", "-", name)),
        ("version", version),
        ("filetype", "bdist_wheel" if wheel else "sdist"),
        ("pyversion", path.name[: -len(".whl")].split("-")[-3] if wheel else "source"),
        ("sha256_digest", hashlib.sha256(content).hexdigest()),
        ("blake2_256_digest", hashlib.blake2b(content, digest_size=32).hexdigest()),
    ]
    for header, field in SINGLE.items():
        value = metadata.get(header)
        if value and value != "UNKNOWN":
            if field == "keywords":
                value = ", ".join(word.strip() for word in value.split(","))
            fields.append((field, value))
    for header, field in REPEATED.items():
        fields += [(field, value) for value in metadata.get_all(header, [])]
    description = metadata.get_payload() or metadata.get("Description")
    if description:
        fields.append(("description", description))
    return fields


def multipart(
    fields: list[tuple[str, str]], file_name: str, content: bytes, boundary: str
) -> bytes:
    """A ``multipart/form-data`` body with the fields, then the file."""

    def part(disposition: str, value: bytes) -> bytes:
        if boundary.encode() in value:
            raise tp.PublishError("the multipart boundary occurs in the upload")
        head = f"--{boundary}\r\nContent-Disposition: form-data; {disposition}\r\n"
        return head.encode() + b"\r\n" + value + b"\r\n"

    # Field names are this module's constants and the file name was validated
    # by the manifest check, so neither can break out of its header.
    parts = [part(f'name="{name}"', value.encode()) for name, value in fields]
    parts.append(part(f'name="content"; filename="{file_name}"', content))
    return b"".join(parts) + f"--{boundary}--\r\n".encode()


def upload(path: Path, token: str, http: tp.Http) -> None:
    boundary = secrets.token_hex(32)
    body = multipart(form_fields(path), path.name, path.read_bytes(), boundary)
    basic = base64.b64encode(f"__token__:{token}".encode()).decode()
    headers = {
        "User-Agent": tp.USER_AGENT,
        "Authorization": f"Basic {basic}",
        "Content-Type": f"multipart/form-data; boundary={boundary}",
    }
    status, response = http("POST", UPLOAD_URL, headers, body)
    if status != 200:
        # PyPI explains a refused upload in the body. It is shown scrubbed, on
        # one line (so it cannot issue workflow commands) and cut short.
        text = tp.scrub(response.decode("utf-8", "replace"), (token, basic))
        detail = " ".join(text.split())[:500]
        raise tp.PublishError(f"upload of {path.name} failed: HTTP {status}: {detail}")


def publish(
    dist: Path,
    env: Mapping[str, str],
    http: tp.Http,
    emit: Callable[[str], None] = print,
) -> None:
    """Upload every file in ``dist``, wheels before the source archive."""
    paths = ram.flat_files(dist)
    if not all(p.name.endswith((".whl", ".tar.gz")) for p in paths):
        raise tp.PublishError(f"{dist} must hold only wheels and source archives")
    paths.sort(key=lambda p: (not p.name.endswith(".whl"), p.name))
    for path in paths:  # read every file's metadata before asking for a token
        form_fields(path)
    token = mint_token(env, http)
    tp.mask(token, env, emit)
    for path in paths:
        upload(path, token, http)
        emit(f"uploaded {path.name}")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--dist", type=Path, required=True)
    args = parser.parse_args(argv)
    try:
        publish(args.dist, os.environ, tp.urllib_http)
    except (tp.PublishError, ram.ManifestError, OSError, ValueError) as error:
        print(f"PyPI publish failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
