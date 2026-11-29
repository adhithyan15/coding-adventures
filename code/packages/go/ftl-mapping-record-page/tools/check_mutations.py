"""Run clean-controlled semantic mutations for the metadata-page profile."""

from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
FILES = ("go.mod", "record_page.go", "record_page_test.go", "encode_slot_test.go", "envelope_test.go")
DEPENDENCIES = {
    "ftl-mapping-record": ("go.mod", "record.go"),
    "nand-page-program-cuts": ("go.mod", "program.go"),
}
MUTATIONS = (
    (
        "slot-terminal-marker-not-zero",
        "TestEncodeSlotMatchesPortableFrames",
        "terminal marker=ff, want 00",
        "payload[ftlmappingrecord.FrameSize] = 0",
        "payload[ftlmappingrecord.FrameSize] = 0xff",
    ),
    (
        "slot-frame-byte-changed",
        "TestEncodeSlotMatchesPortableFrames",
        "frame changed for",
        "copy(payload[:ftlmappingrecord.FrameSize], frame[:])",
        "copy(payload[:ftlmappingrecord.FrameSize], frame[:])\n\tpayload[0] ^= 0xff",
    ),
    (
        "program-omits-commit-marker-byte",
        "TestEncodeSlotMatchesPortableFrames",
        "completed page differs from EncodeSlot",
        "return nandpageprogramcuts.Apply(pageSize, before, payload[:], cut)",
        (
            "if cut.Kind == nandpageprogramcuts.Complete {\n"
            "\t\tpayload[ftlmappingrecord.FrameSize] = 0xff\n"
            "\t}\n"
            "\treturn nandpageprogramcuts.Apply(pageSize, before, payload[:], cut)"
        ),
    ),
    (
        "write-marker-on-strict-prefix",
        "TestStrictPrefixesNeverCommitTerminalMarker",
        "strict prefix wrote terminal commit byte",
        "return nandpageprogramcuts.Apply(pageSize, before, payload[:], cut)",
        (
            "outcome, err := nandpageprogramcuts.Apply(pageSize, before, payload[:], cut)\n"
            "\tif err == nil && cut.Kind == nandpageprogramcuts.AfterPrefix && outcome.State.Programmed {\n"
            "\t\toutcome.State.Bytes[ftlmappingrecord.FrameSize] = 0\n"
            "\t}\n"
            "\treturn outcome, err"
        ),
    ),
    (
        "show-crc-identical-spent-prefix",
        "TestSequence406CRCFFPrefixRemainsSpent",
        "must remain spent",
        "if terminal == 0xff {\n\t\treturn zero, Spent, nil\n\t}",
        (
            "if terminal == 0xff {\n"
            "\t\tvar frame [ftlmappingrecord.FrameSize]byte\n"
            "\t\tcopy(frame[:], page.Bytes[:ftlmappingrecord.FrameSize])\n"
            "\t\treturn frame, Committed, nil\n"
            "\t}"
        ),
    ),
    (
        "acknowledge-after-media-cut",
        "TestAfterMediaCommitsWithoutAcknowledgement",
        "AfterMedia acknowledgement=true",
        "return nandpageprogramcuts.Apply(pageSize, before, payload[:], cut)",
        (
            "outcome, err := nandpageprogramcuts.Apply(pageSize, before, payload[:], cut)\n"
            "\tif err == nil && cut.Kind == nandpageprogramcuts.AfterMedia {\n"
            "\t\toutcome.Acknowledged = true\n"
            "\t}\n"
            "\treturn outcome, err"
        ),
    ),
    (
        "expose-frame-before-terminal-commit",
        "TestFullFramePrefixIsNotCommitted",
        "full 52-byte mapping prefix exposed uncommitted frame",
        "if terminal == 0xff {\n\t\treturn zero, Spent, nil\n\t}",
        (
            "if terminal == 0xff {\n"
            "\t\tvar frame [ftlmappingrecord.FrameSize]byte\n"
            "\t\tcopy(frame[:], page.Bytes[:ftlmappingrecord.FrameSize])\n"
            "\t\treturn frame, Committed, nil\n"
            "\t}"
        ),
    ),
)


def run(
    go: str, directory: Path, test: str | None = None
) -> subprocess.CompletedProcess[str]:
    command = [go, "test", "-count=1"]
    if test:
        command.extend(("-run", f"^{test}$"))
    command.append("./...")
    environment = os.environ.copy()
    environment.update({"GOTOOLCHAIN": "local", "GOWORK": "off", "GOPROXY": "off"})
    return subprocess.run(
        command,
        cwd=directory,
        env=environment,
        text=True,
        capture_output=True,
        check=False,
        timeout=60,
    )


def replace_one(path: Path, old: str, new: str) -> None:
    source = path.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise RuntimeError(
            f"expected exactly one mutation anchor in {path.name}: {old!r}"
        )
    path.write_text(source.replace(old, new, 1), encoding="utf-8")


def materialize(destination: Path) -> Path:
    destination.mkdir(parents=True)
    for dependency, files in DEPENDENCIES.items():
        target = destination / dependency
        target.mkdir()
        for name in files:
            shutil.copy2(PACKAGE.parent / dependency / name, target / name)
    package = destination / PACKAGE.name
    package.mkdir()
    for name in FILES:
        shutil.copy2(PACKAGE / name, package / name)
    return package


def main() -> int:
    go = os.environ.get("GO", "go")
    with tempfile.TemporaryDirectory(
        prefix="ftl-mapping-record-page-mutations-"
    ) as temporary:
        root = Path(temporary)
        clean = materialize(root / "clean")
        baseline = run(go, clean)
        if baseline.returncode != 0:
            raise RuntimeError(
                "clean control failed:\n" + baseline.stdout + baseline.stderr
            )
        print("clean control passed")
        for name, test, witness, old, new in MUTATIONS:
            variant = materialize(root / name)
            replace_one(variant / "record_page.go", old, new)
            result = run(go, variant, test)
            output = result.stdout + result.stderr
            if (
                result.returncode != 1
                or f"--- FAIL: {test}" not in output
                or witness not in output
            ):
                raise RuntimeError(
                    f"{name} did not fail at its exact assertion:\n{output}"
                )
            print(f"killed {name}: {witness}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
