"""Replay the virtual BVM1 sensor trace through C, wasm3 and MicroPython."""
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
BENCH = HERE.parents[1]


def main():
    if not __debug__:
        raise SystemExit("checks require Python assertions")
    if len(sys.argv) != 3:
        raise SystemExit("usage: verify.py <emit-directory> <micropython-executable>")
    emit = Path(sys.argv[1]).resolve()
    trace = (emit / "sensor_loop.vmtrace").read_text()
    header, *lines = trace.splitlines()
    assert re.fullmatch("return kind=4 value=1650825547 insns=580", header)
    events = [tuple(map(int, line.split())) for line in lines]
    assert len(events) == 64 and events[0] == (8, 0, 0) and events[-1] == (11, 0, 0)
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        guest = base / "wasm"
        subprocess.run(["bash", HERE / "build_wasm3.sh", "virtual", guest], check=True)
        hosted = guest / "hosted"
        sys.path.insert(0, str(HERE.parent / "wasm"))
        import wasm_module
        module = (guest / "module.wasm").read_bytes()
        assert not wasm_module.problems(module, sensor=True)
        assert wasm_module.problems(module)
        assert wasm_module.problems(module.replace(b"sensor_open", b"sensor_fake"), sensor=True)
        inputs = {"C": [BENCH / "handwritten/sensor_loop.c"],
                  "wasm3": sorted(hosted.glob("*.c"))}
        for target, sources in inputs.items():
            exe = base / target
            subprocess.run([os.environ.get("CC", "cc"), "-O3", "-I", BENCH / "core",
                            "-I", emit, "-I", hosted, HERE / "replay.c", *sources,
                            "-lm", "-o", exe], check=True)
            print(target, flush=True)
            subprocess.run([exe], input=trace, text=True, check=True)
            bad = trace.replace("9 118 0\n", "9 118 1\n")
            assert subprocess.run([exe], text=True, input=bad, capture_output=True).returncode
        script = base / "mp.py"
        driver = (HERE / "sensor_loop.py").read_text()
        replay = (HERE / "replay_mpy.py").read_text()
        script.write_text(f"{driver}\nEVENTS={events!r}\nVALUE=1650825547\n{replay}")
        print("MicroPython", flush=True)
        subprocess.run([sys.argv[2], script], check=True)


if __name__ == "__main__":
    main()
