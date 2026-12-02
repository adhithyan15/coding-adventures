from __future__ import annotations

import io
import zipfile
from collections.abc import Callable

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

from jvm_jar_decoder import decode_jar


def test_decode_jar_splits_classes_resources_and_manifest() -> None:
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as archive:
        archive.writestr("META-INF/MANIFEST.MF", "Manifest-Version: 1.0\n")
        archive.writestr("Example.class", b"\xCA\xFE\xBA\xBE")
        archive.writestr("config/app.properties", b"mode=test")

    jar = decode_jar(buffer.getvalue())

    assert jar.manifest == "Manifest-Version: 1.0\n"
    assert [entry.path for entry in jar.class_entries] == ["Example.class"]
    assert [entry.path for entry in jar.resource_entries] == ["config/app.properties"]


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def build_suite() -> Suite:
    """Collect all JVM JAR decoder tests into a deterministic Suite."""
    suite = Suite()
    for name, obj in list(globals().items()):
        if name.startswith("test_") and callable(obj):
            suite.add(name, _wrap(obj))
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
