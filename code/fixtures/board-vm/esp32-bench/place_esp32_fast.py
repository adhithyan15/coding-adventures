"""Place Xtensa's generated fast jump tables and ownership helpers in RAM."""

import json
from pathlib import Path
import re
import subprocess
import sys


def sections(prefix: str, archive: Path) -> dict[str, int]:
    report = subprocess.check_output([f"{prefix}-objdump", "-h", archive], text=True)
    return {name: int(size, 16) for name, size in
            re.findall(r"^\s*\d+\s+(\S+)\s+([a-f0-9]+)\s+", report, re.MULTILINE)}


def place(prefix: str, archive: Path):
    before = sections(prefix, archive)
    renamed = {}

    def move(source_prefix, identifier, destination, required=True):
        matches = [name for name in before if name.startswith(source_prefix) and identifier in name]
        if len(matches) > 1 or (required and not matches):
            raise ValueError(f"expected one {source_prefix} section for {identifier}, got {matches}")
        if matches:
            renamed[matches[0]] = destination

    for symbol, stem in (
        ("13free_slot_for", "free_slot"),
        ("8pin_busy", "pin_busy"),
        ("9tombstone", "tombstone"),
    ):
        move(".text.", symbol, f".iram1.board_vm_{stem}")
        move(".literal.", symbol, f".iram1.board_vm_{stem}.literal", required=False)

    move(".rodata.", "12execute_fast", ".dram1.board_vm_fast_table")
    move(".rodata.", "10slice_fast", ".dram1.board_vm_finish_table", required=False)
    move(".rodata.", "bench_embedded_run", ".dram1.board_vm_invoke_table", required=False)
    output = archive.with_suffix(".placed.a")
    arguments = [item for old, new in renamed.items() for item in ("--rename-section", f"{old}={new}")]
    subprocess.run([f"{prefix}-objcopy", *arguments, archive, output], check=True)
    after = sections(prefix, output)
    for old, new in renamed.items():
        if old in after or after.get(new) != before[old]:
            raise ValueError(f"incomplete placement of {old}")
    output.replace(archive)
    archive.with_name("fast-placement.json").write_text(json.dumps(
        {new: {"old": old, "bytes": before[old]} for old, new in renamed.items()}, indent=2
    ) + "\n")


if __name__ == "__main__":
    tool_prefix, input_archive = sys.argv[1:]
    place(tool_prefix, Path(input_archive))
