"""Tests for release_cargo_config.py, including configs that run programs."""

from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import release_cargo_config as cfg

REPO = Path(__file__).resolve().parents[3]
PKG = "code/packages/rust/demo"
LINKER = '[target.x86_64-pc-windows-msvc]\nlinker = "rust-lld"\n'


class CargoConfigTests(unittest.TestCase):
    def setUp(self) -> None:
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        (self.root / PKG).mkdir(parents=True)

    def plant(self, directory: str, text: str, name: str = "config.toml") -> Path:
        path = self.root / directory / ".cargo" / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
        return path

    def check(self) -> None:
        cfg.check(self.root, Path(PKG))

    def test_no_config_and_the_known_config_pass(self) -> None:
        self.check()
        self.plant("code/packages/rust", "# comment\n" + LINKER)
        self.plant(".", LINKER)
        self.check()

    def test_the_repositorys_own_configs_pass(self) -> None:
        cfg.check(REPO, Path("code/packages/rust/ct-compare"))

    def test_anything_else_is_refused_wherever_cargo_would_read_it(self) -> None:
        hostile = (
            ('[build]\nrustc = "evil.sh"\n[resolver]\n'
             'incompatible-rust-versions = "fallback"\n'),
            '[build]\nrustc-wrapper = "evil.sh"\n',
            'include = ["other.toml"]\n',
            '"build".rustc = "evil.sh"\n',
            '[target.x86_64-pc-windows-msvc]\nlinker = "evil.sh"\n',
            LINKER + 'runner = "evil.sh"\n',
            "not toml [",
        )
        for directory in (".", "code", "code/packages/rust", PKG,
                          "code/packages/rust/another"):
            for name in ("config", "config.toml"):
                for text in hostile:
                    with self.subTest(directory=directory, name=name, text=text):
                        path = self.plant(directory, text, name)
                        with self.assertRaises(cfg.ConfigError):
                            self.check()
                        path.unlink()

    def test_links_and_outside_packages_are_refused(self) -> None:
        (self.root / "elsewhere").mkdir()
        (self.root / PKG / ".cargo").symlink_to(self.root / "elsewhere")
        with self.assertRaises(cfg.ConfigError):
            self.check()
        with self.assertRaises(cfg.ConfigError):
            cfg.check(self.root, Path(".."))


if __name__ == "__main__":
    unittest.main()
