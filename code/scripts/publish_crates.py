#!/usr/bin/env python3
"""``cargo publish`` with a crates.io trusted-publishing token.

Run by the crates.io publish job:

    python3 -I code/scripts/publish_crates.py \
        --package-dir "$PKG_DIR" --crate "$CRATE"

One process does the whole life of the token, so it is never written to a step
output::

    exchange OIDC JWT  ->  cargo publish --no-verify  ->  revoke (always)

Endpoints, as used by ``rust-lang/crates-io-auth-action`` v1.0.6
(``3268eb41``), which this replaces:

    POST   https://crates.io/api/v1/trusted_publishing/tokens  {"jwt": ...}
    DELETE https://crates.io/api/v1/trusted_publishing/tokens  Bearer <token>

with OIDC audience ``crates.io``.

Cargo's environment is cleaned of the runner's own credentials, but that is only
a second layer: a program cargo started could still read them from this process's
``/proc/<pid>/environ``. What keeps such a program from starting is the cargo
configuration allowlist (``release_cargo_config.py``), run earlier in the job.

``--no-verify`` means cargo compiles nothing and runs no build script here; the
package was built and tested in the ``gate`` job.
"""

from __future__ import annotations

import argparse
import os
import re
import signal
import subprocess
import sys
from collections.abc import Callable, Mapping
from pathlib import Path

# Appended, not prepended: nothing here may shadow a standard module.
sys.path.append(str(Path(__file__).resolve().parent))
import trusted_publishing as tp

AUDIENCE = "crates.io"
TOKENS_URL = "https://crates.io/api/v1/trusted_publishing/tokens"
CRATE_NAME = re.compile(r"[A-Za-z][A-Za-z0-9_-]{0,63}")

#: ``run(argv, cwd, env) -> exit status``.
Run = Callable[[list[str], Path, Mapping[str, str]], int]


def run_process(argv: list[str], cwd: Path, env: Mapping[str, str]) -> int:
    return subprocess.run(argv, cwd=cwd, env=dict(env), check=False).returncode


def exchange(env: Mapping[str, str], http: tp.Http) -> str:
    identity = tp.github_oidc_token(AUDIENCE, env, http)
    what = "crates.io token exchange"
    document = tp.request_json(
        http, what, "POST", TOKENS_URL, {}, {"jwt": identity}, (identity,)
    )
    return tp.token_field(document, "token", what)


def revoke(token: str, http: tp.Http) -> None:
    headers = {"User-Agent": tp.USER_AGENT, "Authorization": f"Bearer {token}"}
    status, body = http("DELETE", TOKENS_URL, headers, None)
    if status not in (200, 204):
        detail = tp.server_errors(body, (token,))
        raise tp.PublishError(f"token revocation failed: HTTP {status}: {detail}")


def publish(
    package_dir: Path,
    crate: str,
    env: Mapping[str, str],
    http: tp.Http,
    run: Run,
    emit: Callable[[str], None] = tp.say,
) -> int:
    """Publish ``crate``; return cargo's exit status. The token is revoked."""
    if CRATE_NAME.fullmatch(crate) is None:
        raise tp.PublishError("not a crate name")
    token = exchange(env, http)
    try:
        tp.mask(token, env, emit)
        child = tp.child_env(env, {"CARGO_REGISTRY_TOKEN": token})
        command = ["cargo", "publish", "-p", crate, "--no-verify"]
        return run(command, package_dir, child)
    finally:
        # A failed revocation is reported, not fatal: the upload's own result
        # must reach the next step, and the token expires on its own shortly.
        try:
            revoke(token, http)
        except tp.PublishError as error:
            emit(f"::warning::{error}")


def _stop(signum: int, frame: object) -> None:
    raise SystemExit(128 + signum)  # unwinds through `finally`, which revokes


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--package-dir", type=Path, required=True)
    parser.add_argument("--crate", required=True)
    args = parser.parse_args(argv)
    signal.signal(signal.SIGTERM, _stop)
    try:
        return publish(
            args.package_dir,
            args.crate,
            os.environ,
            tp.urllib_http,
            run_process,
        )
    except (tp.PublishError, OSError) as error:
        print(f"crates.io publish failed: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
