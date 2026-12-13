"""Tests for RawPackager."""

from __future__ import annotations

from _harness import assert_raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from code_packager import CodeArtifact, RawPackager, Target, UnsupportedTargetError


class TestRawPackager:
    def setup_method(self):
        self.p = RawPackager()

    def test_passes_bytes_through(self, raw_artifact):
        result = self.p.pack(raw_artifact)
        assert result == raw_artifact.native_bytes

    def test_empty_bytes(self):
        a = CodeArtifact(native_bytes=b"", entry_point=0, target=Target.raw())
        assert self.p.pack(a) == b""

    def test_large_blob(self):
        code = bytes(range(256)) * 100
        a = CodeArtifact(native_bytes=code, entry_point=0, target=Target.raw(arch="x86_64"))
        assert self.p.pack(a) == code

    def test_file_extension(self):
        assert self.p.file_extension(Target.raw()) == ".bin"

    def test_wrong_format_raises(self):
        a = CodeArtifact(
            native_bytes=b"\x90",
            entry_point=0,
            target=Target.linux_x64(),  # elf64, not raw
        )
        assert_raises(UnsupportedTargetError, lambda: self.p.pack(a))

    def test_all_raw_arch_variants(self):
        for arch in ["unknown", "i4004", "i8008", "x86_64", "arm64", "wasm32"]:
            a = CodeArtifact(native_bytes=b"\xaa", entry_point=0, target=Target.raw(arch=arch))
            assert self.p.pack(a) == b"\xaa"


def register_tests(suite: Suite) -> None:
    """Register all raw tests into ``suite``."""
    register_module_tests(suite, "raw", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
