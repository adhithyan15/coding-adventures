"""Anonymous fixed-origin stdlib binding, not a hard wall-clock sandbox.

Only body bytes are capped here. DNS/TLS/header allocations, blocking reads
and interrupted-system-call behavior require separate live qualification.
"""

import math
import re
import ssl
from urllib.error import HTTPError
from urllib.request import HTTPRedirectHandler, HTTPSHandler, ProxyHandler, Request, build_opener

from .lifecycle import ContractError
from .release_read import validate_relative_path


class _NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        raise ContractError("release HTTP: redirects rejected")


def anonymous_github_get(path, *, max_bytes, timeout_seconds):
    validate_relative_path(path)
    if type(max_bytes) is not int or not 0 < max_bytes <= 65536:
        raise ContractError("release HTTP: invalid body bound")
    if type(timeout_seconds) not in (int, float) or not math.isfinite(timeout_seconds) or not 0 < timeout_seconds <= 3:
        raise ContractError("release HTTP: invalid timeout")
    request = Request(
        "https://api.github.com" + path,
        headers={"Accept": "application/vnd.github+json", "X-GitHub-Api-Version": "2022-11-28", "User-Agent": "NN59-read-only-v1"},
        method="GET",
    )
    opener = build_opener(ProxyHandler({}), _NoRedirect(), HTTPSHandler(context=ssl.create_default_context()))
    try:
        response = opener.open(request, timeout=timeout_seconds)
    except HTTPError as exc:
        response = exc
    with response:
        status = response.code
        if type(status) is not int or 300 <= status <= 399:
            raise ContractError("release HTTP: invalid/redirect status")
        length = response.headers.get("Content-Length")
        if length is not None and (type(length) is not str or re.fullmatch(r"[0-9]{1,20}", length) is None or int(length) > max_bytes):
            raise ContractError("release HTTP: declared body exceeds bound")
        body = response.read(max_bytes + 1)
        if type(body) is not bytes or len(body) > max_bytes:
            raise ContractError("release HTTP: response body exceeds bound")
        return status, body
