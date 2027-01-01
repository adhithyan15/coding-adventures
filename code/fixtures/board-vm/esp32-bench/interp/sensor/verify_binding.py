"""Exercise the optional bvmbench sensor binding and real chunk parser offline."""
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE.parents[1]), str(HERE.parents[2] / "devices")]
import bmp388_reference
import check_sensor


def main():
    if not __debug__:
        raise SystemExit("checks require Python assertions")
    exe, emit, output = map(Path, sys.argv[1:])
    output.mkdir(exist_ok=True)
    script = output / "virtual-binding.py"
    script.write_text((HERE / "sensor_loop.py").read_text()
                      + f"\nREGISTERS={bmp388_reference.registers()!r}\n"
                      + (HERE / "virtual_binding.py").read_text())
    result = subprocess.run([exe, script], capture_output=True, timeout=10, check=True)
    (output / "framed.bin").write_bytes(result.stdout)
    # The real host removes the NUL frame terminators before storing text.
    reset, boot, first, second, done, exit_msg, trailing = result.stdout.split(b"\0")
    assert reset.startswith(b"#BVMRESET board=virtual ") and not trailing
    assert done.startswith(b"#BVMDONE") and exit_msg.startswith(b"#BVMEXIT")
    raw = output / "virtual-sealed.txt"
    raw.write_bytes(b"#HOSTMETA trials=2\n" + boot + first + second + done)
    verified = check_sensor.check(raw)
    assert verified["board"] == "virtual" and verified["verified_conversions"] == 2
    expected = [tuple(map(int, line.split())) for line in
                (emit / "sensor_loop.vmtrace").read_text().splitlines()[1:]]
    trials = check_sensor.analyze.parse_collect(raw)[2]
    for trial in trials:
        assert [tuple(row[:3]) for row in trial["events"]] == expected
    damaged = output / "virtual-damaged.txt"
    damaged.write_bytes(raw.read_bytes().replace(b"10 118 80 ", b"10 118 81 ", 1))
    try:
        check_sensor.check(damaged)
    except ValueError:
        pass
    else:
        raise AssertionError("corrupted conversion accepted")
    print("Two sealed MicroPython conversions match the BVM trace. Damaged trial refused.")


if __name__ == "__main__":
    main()
