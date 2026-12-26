#!/usr/bin/env python3
"""The parts of OIDC trusted publishing that PyPI and crates.io share.

How trusted publishing works
============================

::

    publish job (id-token: write)
      1. GET  $ACTIONS_ID_TOKEN_REQUEST_URL&audience=<registry>
              Authorization: Bearer $ACTIONS_ID_TOKEN_REQUEST_TOKEN
         <-  {"value": "<a signed JWT saying which repo/workflow/env this is>"}
      2. POST <registry token endpoint>  with that JWT
         <-  {"token": "<a short-lived upload token>"}
      3. upload with the token

This replaces two third-party actions (``pypa/gh-action-pypi-publish`` and
``rust-lang/crates-io-auth-action``), so no outside code runs next to the
credential for steps 1 and 2.

Rules this module keeps
=======================

* Neither token is ever written to a file, ``$GITHUB_ENV``, ``$GITHUB_OUTPUT``
  or a command line. The upload token stays in our script (PyPI) or reaches
  one child process, cargo, through its environment (crates.io).
* Error messages carry the HTTP status and the registry's own error strings,
  never a raw response body, and every known secret is scrubbed from them.
* HTTP redirects are refused, so a ``Authorization`` header or JWT is never
  forwarded to a second host.
* The HTTP client is a parameter (``Http``), so tests pass a fake and nothing
  is patched.

Standard library only: this runs in a job that must not install anything
beyond what it uploads with.
"""

from __future__ import annotations

import http.client
import json
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Callable, Mapping

#: ``http(method, url, headers, body) -> (status, response body)``.
Http = Callable[[str, str, Mapping[str, str], "bytes | None"], tuple[int, bytes]]

#: crates.io refuses requests without a User-Agent.
USER_AGENT = "coding-adventures-release-gate"

#: Environment variables cargo has no use for. With the first two it
#: could mint further OIDC tokens of its own.
#: Removing them is a second layer only: a child can still read its parent's
#: /proc/<pid>/environ.
RUNNER_SECRETS = (
    "ACTIONS_ID_TOKEN_REQUEST_URL",
    "ACTIONS_ID_TOKEN_REQUEST_TOKEN",
    "ACTIONS_RUNTIME_TOKEN",
    "GITHUB_TOKEN",
)


class PublishError(Exception):
    """A user-facing failure. Its message is safe to print."""


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args: object, **kwargs: object) -> None:
        return None  # urllib then raises HTTPError with the 3xx status


def urllib_http(
    method: str, url: str, headers: Mapping[str, str], body: bytes | None
) -> tuple[int, bytes]:
    """The production ``Http``: one request, no redirects, 300 s per socket wait."""
    opener = urllib.request.build_opener(_NoRedirect)
    request = urllib.request.Request(url, data=body, method=method)
    for name, value in headers.items():
        request.add_header(name, value)
    try:
        with opener.open(request, timeout=300) as response:
            return response.status, response.read()
    except urllib.error.HTTPError as error:
        # Reading an error body can itself fail, and this handler's siblings
        # below would not catch it.
        try:
            return error.code, error.read()
        except (OSError, ValueError, http.client.HTTPException):
            return error.code, b""
    except (urllib.error.URLError, TimeoutError, OSError) as error:
        # The reason can describe the host or TLS failure, never our headers.
        reason = getattr(error, "reason", type(error).__name__)
        raise PublishError(f"request failed: {reason}") from None
    except (ValueError, http.client.HTTPException) as error:
        # http.client quotes a bad header value, i.e. a credential, in its
        # ValueError. Only the exception's type is reported.
        raise PublishError(f"request failed: {type(error).__name__}") from None


def scrub(text: str, secrets: tuple[str, ...]) -> str:
    for secret in secrets:
        if secret:
            text = text.replace(secret, "***")
    return text


def excerpt(text: str, secrets: tuple[str, ...]) -> str:
    """``text`` scrubbed, on one line and cut short, in that order.

    Cutting first could split a secret, leaving a prefix that no longer matches.
    A single line cannot start a ``::workflow-command::``.
    """
    return " ".join(scrub(text, secrets).split())[:500]


def server_errors(body: bytes, secrets: tuple[str, ...]) -> str:
    """The registry's error strings, and nothing else from the body.

    PyPI answers ``{"message": ..., "errors": [{"code", "description"}]}``;
    crates.io answers ``{"errors": [{"detail": ...}]}``.
    """
    try:
        document = json.loads(body)
        found = [document.get("message")]
        for error in document.get("errors") or []:
            found += [error.get(key) for key in ("code", "description", "detail")]
    except (ValueError, AttributeError, TypeError):
        return "no error detail"
    text = "; ".join(item for item in found if isinstance(item, str))
    return excerpt(text, secrets) or "no error detail"


def request_json(
    http: Http,
    what: str,
    method: str,
    url: str,
    headers: Mapping[str, str],
    body: object = None,
    secrets: tuple[str, ...] = (),
) -> dict:
    """One JSON exchange that fails closed with a scrubbed message."""
    all_headers = {"User-Agent": USER_AGENT, "Accept": "application/json", **headers}
    data = None
    if body is not None:
        data = json.dumps(body).encode()
        all_headers["Content-Type"] = "application/json"
    status, response = http(method, url, all_headers, data)
    if status != 200:
        detail = server_errors(response, secrets)
        raise PublishError(f"{what} failed: HTTP {status}: {detail}")
    try:
        document = json.loads(response)
    except ValueError:
        raise PublishError(f"{what} failed: the response is not JSON") from None
    if not isinstance(document, dict):
        raise PublishError(f"{what} failed: the response is not a JSON object")
    return document


def token_field(document: dict, key: str, what: str) -> str:
    """A non-empty, single-line token from ``document[key]``."""
    value = document.get(key)
    if not isinstance(value, str) or not value or value.split() != [value]:
        raise PublishError(f"{what} failed: the response carries no usable token")
    return value


def github_oidc_token(audience: str, env: Mapping[str, str], http: Http) -> str:
    """The job's identity JWT for ``audience`` (needs ``id-token: write``)."""
    url = env.get("ACTIONS_ID_TOKEN_REQUEST_URL", "")
    bearer = env.get("ACTIONS_ID_TOKEN_REQUEST_TOKEN", "")
    if not url or not bearer:
        raise PublishError("no OIDC endpoint: the job needs `id-token: write`")
    if not url.startswith("https://"):
        raise PublishError("the OIDC request URL is not https")
    separator = "&" if "?" in url else "?"
    what = "GitHub OIDC token request"
    document = request_json(
        http,
        what,
        "GET",
        f"{url}{separator}audience={urllib.parse.quote(audience, safe='')}",
        {"Authorization": f"Bearer {bearer}"},
        secrets=(bearer,),
    )
    return token_field(document, "value", what)


def say(line: str) -> None:
    """Print now. stdout is a pipe on a runner, so Python would hold lines back
    (``-I`` ignores PYTHONUNBUFFERED) while a child writes to it directly."""
    print(line, flush=True)


def mask(token: str, env: Mapping[str, str], emit: Callable[[str], None]) -> None:
    """Ask the runner to hide ``token`` should an uploader ever echo it."""
    if env.get("GITHUB_ACTIONS") == "true":
        emit(f"::add-mask::{token}")


def child_env(env: Mapping[str, str], extra: Mapping[str, str]) -> dict[str, str]:
    """``env`` without the runner's own credentials, plus ``extra``."""
    kept = {k: v for k, v in env.items() if k.upper() not in RUNNER_SECRETS}
    return {**kept, **extra}
