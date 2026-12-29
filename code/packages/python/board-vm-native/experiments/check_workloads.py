"""Are the Python programs the Rust bench host's programs, byte for byte?

    PYTHONPATH=src python3 experiments/check_workloads.py <scratch-dir>

Builds ``bvm-bench`` (the bench's own host program) into <scratch-dir>, has it
emit mix, toggle, pulse and edit0..edit9, and compares each module with the one
built here.  Exits 1 on any difference.
"""

import pathlib
import subprocess
import sys

from board_vm_native import workloads

if len(sys.argv) != 2:
    sys.exit("usage: check_workloads.py <scratch-dir>")
scratch = pathlib.Path(sys.argv[1])
manifest = (
    pathlib.Path(__file__).resolve().parents[4]
    / "fixtures/board-vm/esp32-bench/host/Cargo.toml"
)
modules = scratch / "modules"
target = scratch / "bench-target"
names = ["mix", "toggle", "pulse"] + [f"edit{edit}" for edit in range(10)]

subprocess.run(
    ["cargo", "build", "--locked", "-q", "--manifest-path", manifest, "--target-dir", target],
    check=True,
)
subprocess.run(
    [target / "debug/bvm-bench", "emit", modules, *names],
    check=True,
    stdout=subprocess.DEVNULL,
)

different = 0
for name in names:
    if name.startswith("edit"):
        program = workloads.toggle(workloads.edit_count(int(name.removeprefix("edit"))))
    else:
        program = getattr(workloads, name)()
    ours = program.to_module()
    theirs = (modules / f"{name}.bvm").read_bytes()
    same = ours == theirs
    different += not same
    print(
        f"{name}: {len(ours)} bytes, Rust {len(theirs)} bytes: "
        f"{'identical' if same else 'DIFFERENT'}"
    )
print(f"{len(names) - different} of {len(names)} modules identical")
sys.exit(1 if different else 0)
