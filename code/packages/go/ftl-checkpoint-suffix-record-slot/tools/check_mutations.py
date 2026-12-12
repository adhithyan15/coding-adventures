"""Run isolated controls for FTLR dispatch and frame retention."""

from __future__ import annotations

import json
import os
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "slot.go"
MUTATIONS = (
    (
        "dispatch-spent-ftlr",
        "TestInspectSpentFTLRControl",
        "spent FTLR must not dispatch to a codec",
        "if legacy.State != ftlmappingrecordpage.Committed {",
        "if legacy.State != ftlmappingrecordpage.Committed && !(legacy.State == ftlmappingrecordpage.Spent && string(page.Bytes[:4]) == \"FTLR\") {",
    ),
    (
        "drop-final-frame-byte",
        "TestInspectFTLRExactFrameControl",
        "FTLR frame ownership bytes",
        "observation := Observation{State: state, Family: LeadEraseIntent, LeadIntent: lead}\n\tcopy(observation.Frame[:], page.Bytes[:frameSize])",
        "observation := Observation{State: state, Family: LeadEraseIntent, LeadIntent: lead}\n\tcopy(observation.Frame[:frameSize-1], page.Bytes[:frameSize-1])",
    ),
)


def run(go: str, overlay: Path | None = None, test: str | None = None) -> subprocess.CompletedProcess[str]:
    command = [go, "test", "-count=1"]
    if overlay is not None:
        command.append(f"-overlay={overlay}")
    if test:
        command.extend(("-v", "-run", f"^{test}$"))
    command.append("./...")
    environment = os.environ.copy()
    environment.update({"GOTOOLCHAIN": "local", "GOWORK": "off", "GOPROXY": "off"})
    return subprocess.run(command, cwd=PACKAGE, env=environment, text=True, capture_output=True, check=False, timeout=90)


def main() -> int:
    go = os.environ.get("GO", "go")
    baseline = run(go)
    if baseline.returncode:
        raise RuntimeError("clean package suite failed:\n" + baseline.stdout + baseline.stderr)
    print("clean package suite: PASS")
    for name, test, witness, old, new in MUTATIONS:
        source = SOURCE.read_text(encoding="utf-8")
        if source.count(old) != 1:
            raise RuntimeError(f"expected one exact mutation anchor for {name}: {old!r}")
        with tempfile.TemporaryDirectory(prefix=f"suffix-slot-{name}-") as temporary:
            root = Path(temporary)
            mutated = root / "slot.go"
            mutated.write_text(source.replace(old, new, 1), encoding="utf-8")
            overlay = root / "overlay.json"
            overlay.write_text(json.dumps({"Replace": {str(SOURCE): str(mutated)}}), encoding="utf-8")
            result = run(go, overlay, test)
            output = result.stdout + result.stderr
            if result.returncode != 1 or f"--- FAIL: {test}" not in output or witness not in output:
                raise RuntimeError(f"{name} missed its intended assertion:\n{output}")
            print(f"killed {name}: {witness}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
