#!/usr/bin/env python3
"""Refuse to run cargo near the crates.io token unless its config is known.

    python3 -I code/scripts/release_cargo_config.py --package-dir "$PKG_DIR"

Cargo reads ``.cargo/config`` and ``.cargo/config.toml`` from its working
directory and every directory above it. Many keys there run a program or move
the credential: ``build.rustc``, ``build.rustc-wrapper``, ``credential-provider``,
``http.proxy``, ``source``, ``alias``, ``env``, ``include``, and cargo keeps
gaining more. A list of bad keys is therefore never complete. This is an
allowlist: a config is accepted only if it parses to nothing, or to exactly

    [target.x86_64-pc-windows-msvc]
    linker = "rust-lld"

which is all the repository's workspace needs. Everything else refuses.

Checked: every ``.cargo`` directory from the package up to the checkout root,
and every one anywhere under ``code/packages/rust``. ``$CARGO_HOME`` belongs to
the runner, not to the checkout.
"""

from __future__ import annotations

import argparse
import os
import sys
from pathlib import Path

import tomllib

ALLOWED = ({}, {"target": {"x86_64-pc-windows-msvc": {"linker": "rust-lld"}}})
WORKSPACE = "code/packages/rust"


class ConfigError(Exception):
    """A cargo configuration that is not on the allowlist."""


def config_directories(root: Path, package_dir: Path) -> list[Path]:
    """The ``.cargo`` directories that may exist and matter."""
    root = root.resolve()
    package = (root / package_dir).resolve()
    if not package.is_dir() or not package.is_relative_to(root):
        raise ConfigError(f"not a package directory of this checkout: {package_dir}")
    found = [package, *package.parents]
    found = [d / ".cargo" for d in found if d.is_relative_to(root)]
    for directory, names, files in os.walk(root / WORKSPACE):
        if ".cargo" in names or ".cargo" in files:
            found.append(Path(directory) / ".cargo")
    return sorted(set(found))


def check(root: Path, package_dir: Path) -> None:
    for directory in config_directories(root, package_dir):
        if directory.is_symlink() or (directory.exists() and not directory.is_dir()):
            raise ConfigError(f"{directory} is not a plain directory")
        for path in (directory / "config", directory / "config.toml"):
            if path.is_symlink():
                raise ConfigError(f"{path} is a symbolic link")
            if not path.exists():
                continue
            try:
                document = tomllib.loads(path.read_text(encoding="utf-8"))
            except (ValueError, OSError) as error:
                raise ConfigError(f"{path} cannot be read as TOML") from error
            if document not in ALLOWED:
                raise ConfigError(f"{path} is not the allowed cargo configuration")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--package-dir", type=Path, required=True)
    parser.add_argument("--root", type=Path, default=Path.cwd())
    args = parser.parse_args(argv)
    try:
        check(args.root, args.package_dir)
    except (ConfigError, OSError) as error:
        print(f"::error::cargo configuration refused: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
