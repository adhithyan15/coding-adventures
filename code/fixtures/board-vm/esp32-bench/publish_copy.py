#!/usr/bin/env python3
"""Make a publishable copy of a bench run, with what identifies the hardware
or the host removed.

    publish_copy.py <run-dir> <dest-dir> [--home <path>] [--host <name>]

A run directory is evidence from one physical setup, and some of what it
records identifies that setup rather than describing the experiment:

| Field                         | Where                           | Replaced by        |
|-------------------------------|---------------------------------|--------------------|
| ESP32 MAC address (`mac=`)    | boot lines, environment, summary| `mac=REDACTED`     |
| RA4M1 unique ID (`uid=`)      | boot lines, environment, summary| `uid=REDACTED`     |
| USB serial in a port name     | logs, meta.json                 | `usbmodemREDACTED` |
| The host's home directory     | logs, meta.json, environment    | `~`                |
| The host's name               | anywhere                        | `HOST`             |

The Pico's `chip_id` is the RP2040's model-and-revision register, the same
on every RP2040, so it stays.

A boot line is part of a chunk the board sealed with `#SUM <fnv1a>`, and the
analysis uses a boot chunk only if its sum verifies (the boot line carries
the clock every timing is converted with). So a chunk that verified before
redaction is sealed again over its redacted bytes, and a chunk that did not
verify keeps its original, still-wrong sum. The copy is then parsed the way
`analyze.py` parses the original and must agree with it on every trial,
every event, every intact/corrupt verdict and every boot field that was not
redacted; and no original identifier may remain anywhere in the copy. If any
of that fails, the copy is deleted and the script exits with an error.

Not copied: `build/`. Linked images embed host paths, and each image's
SHA-256 is already in `environment.txt`.
"""

from __future__ import annotations

import argparse
import os
import re
import shutil
import socket
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import analyze

TEXT_SUFFIXES = {".txt", ".json", ".md", ".log", ".csv"}
SKIP_DIRS = {"build"}
REDACTED_FIELDS = ("mac", "uid")
FIELD = re.compile(rb"\b(mac|uid)=([0-9A-Fa-f:]+)")
# The same fields as the analysis writes them into summary.json.
JSON_FIELD = re.compile(rb'"(mac|uid)"(\s*:\s*)"([0-9A-Fa-f:]+)"')
USB_SERIAL = re.compile(rb"(usbmodem|usbserial-)([0-9A-Za-z]{5,})")


def redactor(home: bytes, host: bytes):
    """Return redact(bytes) -> bytes, and the set of original values seen."""
    seen: set[bytes] = set()

    def redact(data: bytes) -> bytes:
        for m in FIELD.finditer(data):
            seen.add(m.group(2))
        data = FIELD.sub(lambda m: m.group(1) + b"=REDACTED", data)
        for m in JSON_FIELD.finditer(data):
            seen.add(m.group(3))
        data = JSON_FIELD.sub(
            lambda m: b'"%s"%s"REDACTED"' % (m.group(1), m.group(2)), data
        )
        for m in USB_SERIAL.finditer(data):
            seen.add(m.group(2))
        data = USB_SERIAL.sub(lambda m: m.group(1) + b"REDACTED", data)
        if home:
            data = data.replace(home, b"~")
        if host:
            data = data.replace(host, b"HOST")
        return data

    return redact, seen


def reseal(data: bytes, redact) -> tuple[bytes, int]:
    """Redact a board collect file chunk by chunk, sealing again every chunk
    that verified before. Mirrors analyze.parse_collect's chunking: a chunk
    is every non-#HOST line since the last "#SUM" line."""
    out: list[bytes] = []
    chunk_old = bytearray()
    chunk_new = bytearray()
    resealed = 0
    lines = data.split(b"\n")
    tail = lines.pop()  # bytes after the last newline, kept as they are
    for raw in lines:
        if raw.startswith(b"#HOST"):
            out.append(redact(raw))
            continue
        if raw.startswith(b"#SUM "):
            value = raw[5:].decode("latin-1")
            ok = analyze.is_number(value) and int(value) == analyze.fnv1a(
                bytes(chunk_old)
            )
            if ok and chunk_new != chunk_old:
                out.append(b"#SUM %d" % analyze.fnv1a(bytes(chunk_new)))
                resealed += 1
            else:
                out.append(raw)
            chunk_old.clear()
            chunk_new.clear()
            continue
        new = redact(raw)
        chunk_old += raw + b"\n"
        chunk_new += new + b"\n"
        out.append(new)
    out.append(redact(tail))
    return b"\n".join(out), resealed


def same_analysis(original: Path, copy: Path) -> str | None:
    """None if the copy parses exactly as the original does, apart from the
    redacted boot fields; otherwise what differs."""
    a = analyze.parse_collect(original)
    b = analyze.parse_collect(copy)
    boot_a, meta_a, trials_a, boots_a = a
    boot_b, meta_b, trials_b, boots_b = b

    def scrub(fields):
        if fields is None:
            return None
        return {k: v for k, v in fields.items() if k not in REDACTED_FIELDS}

    if scrub(boot_a) != scrub(boot_b):
        return "boot line"
    if [scrub(x) for x in boots_a] != [scrub(x) for x in boots_b]:
        return "boot lines"
    if len(trials_a) != len(trials_b):
        return "trial count"
    for i, (x, y) in enumerate(zip(trials_a, trials_b)):
        if (x["hdr"], x["events"], x["intact"], x.get("host")) != (
            y["hdr"],
            y["events"],
            y["intact"],
            y.get("host"),
        ):
            return f"trial {i}"
    if set(meta_a) != set(meta_b):
        return "host meta fields"
    return None


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("run", type=Path)
    ap.add_argument("dest", type=Path)
    ap.add_argument("--home", default=os.path.expanduser("~"))
    ap.add_argument("--host", default=socket.gethostname().split(".")[0])
    a = ap.parse_args()
    run = a.run.resolve()
    if not (run / "meta.json").is_file():
        raise SystemExit(f"{run}: not a run directory (no meta.json)")
    if a.dest.exists():
        raise SystemExit(f"{a.dest} exists; refusing to overwrite it")
    home = a.home.encode() if len(a.home) > 1 else b""
    host = a.host.encode() if len(a.host) >= 3 else b""
    redact, seen = redactor(home, host)

    a.dest.mkdir(parents=True)
    try:
        report = []
        collect_files = []
        for path in sorted(run.rglob("*")):
            rel = path.relative_to(run)
            if rel.parts[0] in SKIP_DIRS or path.is_dir():
                continue
            if path.is_symlink() or not path.is_file():
                raise SystemExit(f"{rel}: not a regular file")
            if path.suffix not in TEXT_SUFFIXES:
                report.append(f"| `{rel}` | not copied (not text) |")
                continue
            data = path.read_bytes()
            target = a.dest / rel
            target.parent.mkdir(parents=True, exist_ok=True)
            is_collect = rel.parts[0] == "raw" and not rel.name.startswith("footprint")
            if is_collect:
                new, resealed = reseal(data, redact)
                collect_files.append(rel)
            else:
                new, resealed = redact(data), 0
            target.write_bytes(new)
            if new != data:
                note = (
                    f"redacted; {resealed} chunk(s) sealed again"
                    if is_collect
                    else "redacted"
                )
                report.append(f"| `{rel}` | {note} |")

        for rel in collect_files:
            diff = same_analysis(run / rel, a.dest / rel)
            if diff is not None:
                raise SystemExit(f"{rel}: the copy parses differently ({diff})")

        leaks = [v for v in seen | {home, host} if v]
        for path in a.dest.rglob("*"):
            if path.is_file():
                data = path.read_bytes()
                for value in leaks:
                    if value in data:
                        raise SystemExit(
                            f"{path.relative_to(a.dest)}: an identifier survived"
                        )

        (a.dest / "REDACTIONS.md").write_text(
            "# Redactions\n\n"
            f"Made by `publish_copy.py` from run `{run.name}`. Board MAC addresses "
            "and unique IDs, USB serial numbers in port names, the host's home "
            "directory and host name are replaced (see the script's header). "
            "Chunks that verified before redaction are sealed again over their "
            "redacted bytes; the script checked that this copy parses exactly as "
            "the original on every trial, event and verdict. `build/` is not "
            "included; image hashes are in `environment.txt`.\n\n"
            "| File | Change |\n| --- | --- |\n" + "\n".join(report) + "\n"
        )
    except BaseException:
        shutil.rmtree(a.dest, ignore_errors=True)
        raise
    print(f"wrote {a.dest} ({len(collect_files)} board output files checked)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
