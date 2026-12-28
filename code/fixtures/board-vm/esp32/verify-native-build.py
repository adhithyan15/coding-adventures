"""Check the pinned ESP32 Arduino native GPIO fixture at its linked call boundary."""

import argparse
import hashlib
import json
import re
import shlex
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory


def inspect_setup(disassembly: str, level: int) -> None:
    # Xtensa windowed calls pass the pin and mode or level in a10 and a11.
    # This deliberately admits just the optimized setup shape of this fixture.
    _, found, setup = disassembly.partition("<_Z5setupv>:")
    if not found:
        raise ValueError("linked image has no setup symbol")
    operations = []
    for line in setup.splitlines():
        if match := re.fullmatch(r"\s*[0-9a-f]+:\s+[0-9a-f]+\s+(.+)", line):
            operations.append(" ".join(match[1].replace(",", " ").split()))
    expected = [
        r"entry a1 \d+",
        r"movi(?:\.n)? a11 3",
        r"movi(?:\.n)? a10 2",
        r"call8 [0-9a-f]+ <__pinMode>",
        rf"movi(?:\.n)? a11 {level}",
        r"movi(?:\.n)? a10 2",
        r"call8 [0-9a-f]+ <__digitalWrite>",
        r"retw(?:\.n)?",
    ]
    if len(operations) != len(expected) or any(
        re.fullmatch(pattern, operation) is None
        for pattern, operation in zip(expected, operations)
    ):
        raise ValueError(
            f"setup does not perform the expected GPIO2 level-{level} write"
        )


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("build", type=Path)
    parser.add_argument("sketch")
    parser.add_argument("level", choices=("high", "low"))
    parser.add_argument("--objdump", default="xtensa-esp-elf-objdump")
    parser.add_argument("--esptool", default="esptool")
    args = parser.parse_args()
    if not re.fullmatch(r"[A-Za-z_][A-Za-z_0-9]*", args.sketch):
        parser.error("expected the Arduino sketch directory name")
    name = f"{args.sketch}.ino"
    elf = args.build / f"{name}.elf"
    image = args.build / f"{name}.bin"

    def objdump(option: str) -> str:
        return subprocess.run(
            [args.objdump, option, elf],
            check=True,
            capture_output=True,
            text=True,
            timeout=30,
        ).stdout

    inspect_setup(objdump("--disassemble=_Z5setupv"), int(args.level == "high"))
    if re.search(r"board_vm_|bench_vm_|BoardVmDevice", objdump("-t")):
        raise ValueError("linked sketch unexpectedly contains a Board VM symbol")

    commands = json.loads((args.build / "compile_commands.json").read_text())
    sketch = next(
        command for command in commands if Path(command["file"]).name == f"{name}.cpp"
    )
    arguments = sketch.get("arguments") or shlex.split(sketch["command"])
    if "-Os" not in arguments:
        raise ValueError("sketch was not compiled with -Os")
    binary = image.read_bytes()
    with TemporaryDirectory() as scratch:
        rebuilt = Path(scratch) / "native.bin"
        # This is the Arduino 3.3.13 app-image recipe for the tested 4 MB profile.
        subprocess.run(
            [
                args.esptool,
                "--chip",
                "esp32",
                "elf2image",
                "--flash-mode",
                "dio",
                "--flash-freq",
                "80m",
                "--flash-size",
                "4MB",
                "--elf-sha256-offset",
                "0xb0",
                "-o",
                rebuilt,
                elf,
            ],
            check=True,
            capture_output=True,
            text=True,
            timeout=30,
        )
        if binary != rebuilt.read_bytes():
            raise ValueError("flash image differs from the checked ELF's rebuilt image")
    print(f"GPIO2 {args.level.upper()} with -Os, {len(binary)} bytes")
    with elf.open("rb") as stream:
        print(f"ELF SHA-256 {hashlib.file_digest(stream, 'sha256').hexdigest()}")
    print(f"Image SHA-256 {hashlib.sha256(binary).hexdigest()}")


if __name__ == "__main__":
    main()
