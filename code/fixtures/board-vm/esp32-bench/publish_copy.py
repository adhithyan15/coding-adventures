#!/usr/bin/env python3
"""Make a publishable copy of a bench run, with what identifies the hardware
or the host removed.

    publish_copy.py <run-dir> <dest-dir> [--home <path>] [--host <name>]

A run directory is evidence from one physical setup, and some of what it
records identifies that setup rather than describing the experiment: the
ESP32's MAC address, the RA4M1's unique ID, the USB serial numbers of the
boards and their debug bridges, the host's home directory and its name. This
script is built so that one missed spelling cannot leak them:

1. **Allowlist.** Only the files the analysis needs are copied: the board
   output and iteration timings (`raw/*.txt`, `raw/*.csv`), `meta.json`, `environment.txt`, `summary.json`,
   `summary.md` and `PROVENANCE.md`. `bench.log` (compiler, esptool and
   OpenOCD output) and `build/` (images embed host paths; their hashes are in
   `environment.txt`) stay private.
2. **Harvest, from every file.** Identifier values are collected from every
   file of the run, `bench.log` included, in every spelling the tools use:

   | Source line                          | Harvested            |
   |--------------------------------------|----------------------|
   | `mac=0200aa000001`, `"mac": "…"`     | the MAC              |
   | `MAC:  02:00:aa:00:00:01` (esptool)  | the MAC              |
   | `uid=0123…`, `"uid": "…"`            | the RA4M1 unique ID  |
   | `CMSIS-DAP: Serial# = …` (OpenOCD)   | the bridge serial    |
   | `/dev/cu.usbmodem…`, `SER=…`         | the USB serial       |
   | `/dev/serial/by-id/…`                | the device name      |

3. **Replace every variant.** Each value is replaced in the allowlisted files
   case-insensitively, a MAC with or without `:` or `-` between its bytes.
4. **Re-seal.** A boot line is part of a chunk the board sealed with
   `#SUM <fnv1a>`, and the analysis uses a boot chunk only if its sum
   verifies. A chunk that verified before redaction is sealed again over its
   redacted bytes; one that did not keeps its original, still-wrong sum.
5. **Check, independently of steps 2 and 3.** The copy, its file names and
   its `REDACTIONS.md` are scanned for anything shaped like an identifier,
   whether or not step 2 found it: a MAC written with separators, a
   `mac`/`uid`/`serial`/`SN`/`SER` field (prefixed names included) or a USB
   `iSerial` descriptor not followed by `REDACTED`, a device path, a home
   path, an email address, the host's names (host name, macOS ComputerName
   and LocalHostName), the user name, or any harvested value in any
   spelling.
   The copy must also parse exactly as the original on every trial, event,
   intact/corrupt verdict, boot field that was not redacted and host meta
   value. If anything fails, the copy is deleted and the script exits with
   an error.

The Pico's `chip_id` is the RP2040's model-and-revision register, the same on
every RP2040, and the ESP32's `chip_rev` is its silicon revision, so they
stay.
"""

from __future__ import annotations

import argparse
import getpass
import hashlib
import json
import os
import re
import shutil
import socket
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import analyze

# --- What is published ------------------------------------------------------

TOP_LEVEL_FILES = {
    "meta.json",
    "environment.txt",
    "summary.json",
    "summary.md",
    "PROVENANCE.md",
}
REDACTED = b"REDACTED"
REDACTED_FIELDS = ("mac", "uid")


RAW_SUFFIXES = {".txt", ".csv"}
# A sweep's flashed controls (BVM21a): what the board sent (.txt) and the
# source uploaded to it. compare_interp.py judges them again, so a copy
# without them could not be compared.
CONTROL_SUFFIXES = {".txt", ".js", ".py"}


def published(rel: Path) -> bool:
    """The allowlist: board output and iteration timings under raw/, the
    controls under controls/, and the top-level records. Anything else under
    raw/ or controls/ is an error (see make_copy): evidence must not be
    dropped silently."""
    if len(rel.parts) == 1:
        return rel.name in TOP_LEVEL_FILES
    suffixes = {"raw": RAW_SUFFIXES, "controls": CONTROL_SUFFIXES}
    return len(rel.parts) == 2 and rel.suffix in suffixes.get(rel.parts[0], ())


# --- Step 2: harvest --------------------------------------------------------

HEX_PAIR = rb"[0-9A-Fa-f]{2}"
HEX4 = rb"[0-9A-Fa-f]{4}"
# A MAC: six hex pairs with ":" or "-" or nothing between them, or Cisco's
# three dotted groups of four.
MAC_VALUE = (
    rb"((?:"
    + HEX_PAIR
    + rb"(?:[:-]?"
    + HEX_PAIR
    + rb"){5}|"
    + HEX4
    + rb"\."
    + HEX4
    + rb"\."
    + HEX4
    + rb"))(?![0-9A-Fa-f])"
)
# Field names that carry an identifier. Shared by the harvest (which needs
# a value after them) and the shape check (which refuses any value after
# them that is not exactly REDACTED). Not anchored at the start, so prefixed
# names (wifi_mac, ra4m1_uid, usb_sn) match too, and " ", "_" or "-" may
# join their words. chip_id is deliberately absent: on these boards it names
# the chip model, not the unit.
J = rb"[ _-]?"
NOT_ALNUM_BEFORE = rb"(?<![A-Za-z0-9])"
MAC_NAME = rb"mac(?:" + J + rb"addr(?:ess)?)?"
ID_NAME = rb"(?:uid|unique" + J + rb"id|flash" + J + rb"id)"
SERIAL_NAME = (
    rb"(?:serial(?:#|"
    + J
    + rb"(?:number|no|short))?|_SN|"
    + NOT_ALNUM_BEFORE
    + rb"SN|_SER|"
    + NOT_ALNUM_BEFORE
    + rb"SER)"
)
# Between a name and its value: "=" or ":", with optional quotes (single,
# double, or JSON-escaped) on either side.
QUOTE = rb"""(?:\\?["'])?"""
SEP = QUOTE + rb"\s*[=:]\s*" + QUOTE
# A whole value, internal separators included, so "uid=ab12-cd34-ef56" is
# replaced whole and not only up to the first "-".
ID_VALUE = rb"([0-9A-Fa-f]{8,}(?:[-.: ][0-9A-Fa-f]{4,})*)"
SERIAL_VALUE = rb"([0-9A-Za-z](?:[0-9A-Za-z._:-]*[0-9A-Za-z])?)"

HARVEST = [
    # mac=…, MAC: …, "mac": "…", 'mac': '…', wifi_mac=…, MAC address: …
    ("mac", re.compile(rb"(?i)" + MAC_NAME + SEP + MAC_VALUE)),
    # uid=…, ra4m1_uid=…, unique-id: …, flash_id=…
    ("id", re.compile(rb"(?i)" + ID_NAME + SEP + ID_VALUE)),
    # OpenOCD "Serial# = …"; serial_number=…; ID_SERIAL_SHORT=…; SN=…; SER=…
    ("id", re.compile(rb"(?i)" + SERIAL_NAME + SEP + SERIAL_VALUE)),
    # "serial number X", with no "=" or ":", when X holds a digit
    (
        "id",
        re.compile(
            rb"(?i)serial" + J + rb"(?:number|no)\s+((?=\S*\d)[0-9A-Za-z._:-]{4,})"
        ),
    ),
    # lsusb -v: "iSerial    3 …"
    ("id", re.compile(rb"(?i)iSerial\s+\d+\s+([0-9A-Za-z_-]{4,})")),
    # macOS port names carry the USB serial (usbmodem adds an interface
    # digit, which harvest() also strips)
    ("port", re.compile(rb"(?i)(?:usbmodem|usbserial-|wchusbserial)([0-9A-Za-z]{6,})")),
    # Linux stable names carry vendor, product and serial
    ("id", re.compile(rb"/dev/serial/by-id/(\S+)")),
]
# Values shorter than this are not harvested: too likely to be ordinary
# data, and replacing them would change the measurements.
MIN_VALUE = 6


def norm(value: bytes) -> bytes:
    """Lower case, no separators: how values are compared."""
    return re.sub(rb"[:.\-_\s]", b"", value.lower())


def harvest(run: Path) -> tuple[set[bytes], set[bytes]]:
    """(MACs as 12 lowercase hex digits, other identifiers as found)."""
    macs, ids = set(), set()
    for path in run.rglob("*"):
        rel = path.relative_to(run)
        if rel.parts[0] == "build" or path.is_symlink() or not path.is_file():
            continue
        data = path.read_bytes()
        for kind, pattern in HARVEST:
            for m in pattern.finditer(data):
                value = m.group(1)
                if value.upper().startswith(REDACTED):
                    continue
                if kind == "mac":
                    macs.add(norm(value))
                    continue
                if len(value) >= MIN_VALUE:
                    ids.add(value)
                # usbmodem<serial><interface digit>: the bare serial too.
                if kind == "port" and len(value) - 1 >= MIN_VALUE:
                    ids.add(value[:-1])
    return macs, ids


# --- Step 3: replace --------------------------------------------------------


def variants(macs: set[bytes], ids: set[bytes]) -> list[re.Pattern]:
    """One case-insensitive pattern per value; a MAC with any separators."""
    out = []
    for mac in macs:
        pairs = [re.escape(mac[i : i + 2]) for i in range(0, 12, 2)]
        out.append(re.compile(b"(?i)" + rb"[:.-]?".join(pairs)))
    for value in sorted(ids, key=len, reverse=True):
        out.append(re.compile(b"(?i)" + re.escape(value)))
    return out


def redactor(patterns: list[re.Pattern], home: bytes, names: list[tuple[bytes, bytes]]):
    """`names` pairs a local name (host, computer or user name) with its
    replacement. Longest first, so a computer name that contains the user
    name is replaced whole."""
    home_re = re.compile(b"(?i)" + re.escape(home)) if home else None
    name_res = [
        (re.compile(b"(?i)" + re.escape(value)), label)
        for value, label in sorted(names, key=lambda n: len(n[0]), reverse=True)
    ]

    def redact(data: bytes) -> bytes:
        for pattern in patterns:
            data = pattern.sub(REDACTED, data)
        if home_re:
            data = home_re.sub(b"~", data)
        for name_re, label in name_res:
            data = name_re.sub(label, data)
        return data

    return redact


# --- Step 4: re-seal --------------------------------------------------------


def reseal(data: bytes, redact) -> tuple[bytes, int]:
    """Redact a board output file chunk by chunk, sealing again every chunk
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


# --- Step 5: check ----------------------------------------------------------

# A value that is anything but REDACTED standing alone: any value at all, or
# REDACTED with more of a value attached ("REDACTED-cafe", "REDACTED.TAIL").
NOT_EXACTLY_REDACTED = rb"(?!REDACTED(?![-.:_]?[0-9A-Za-z]))[0-9A-Za-z]"

SHAPES = [
    (
        "a MAC address",
        re.compile(
            rb"(?i)(?<![0-9a-f])[0-9a-f]{2}([:-])[0-9a-f]{2}(?:\1[0-9a-f]{2}){4}(?![0-9a-f])"
        ),
    ),
    (
        "an identifier field",
        re.compile(
            rb"(?i)(?:"
            + MAC_NAME
            + rb"|"
            + ID_NAME
            + rb"|"
            + SERIAL_NAME
            + rb")"
            + SEP
            + NOT_EXACTLY_REDACTED
        ),
    ),
    (
        "a serial number",
        re.compile(
            rb"(?i)serial" + J + rb"(?:number|no)\s+(?=\S*\d)" + NOT_EXACTLY_REDACTED
        ),
    ),
    (
        "a USB serial descriptor",
        re.compile(rb"(?i)iSerial\s+\d+\s+" + NOT_EXACTLY_REDACTED),
    ),
    (
        "a dotted MAC address",
        re.compile(
            rb"(?i)(?<![0-9a-f.])[0-9a-f]{4}\.[0-9a-f]{4}\.[0-9a-f]{4}(?![0-9a-f])"
        ),
    ),
    (
        "a value glued to REDACTED",
        # Attached ("REDACTED-cafe"), or a space and a hex group that looks
        # like the rest of a grouped ID ("REDACTED cafef00d"); a space and a
        # word ("mac=REDACTED uid=...") is ordinary.
        re.compile(rb"(?i)REDACTED(?:[-.:_]?[0-9A-Za-z]| [0-9A-Fa-f]{8})"),
    ),
    (
        "an email address",
        re.compile(
            rb"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}"
        ),
    ),
    (
        "a device path",
        re.compile(
            rb"(?i)usbmodem|usbserial|wchusbserial|/dev/serial/|/dev/cu\.|/dev/tty"
        ),
    ),
    ("a home path", re.compile(rb"(?i)/Users/|/home/|[A-Z]:\\{1,2}Users\\{1,2}")),
]


def leaks(
    data: bytes,
    macs: set[bytes],
    ids: set[bytes],
    home: bytes,
    names: list[tuple[bytes, bytes]],
) -> list[str]:
    found = [what for what, shape in SHAPES if shape.search(data)]
    flat = norm(data)
    for value in macs | {norm(v) for v in ids}:
        if len(value) >= 6 and value in flat:
            found.append("a harvested identifier")
    if home.lower() in data.lower():
        found.append("the home directory")
    for value, _ in names:
        if value.lower() in data.lower():
            found.append("a local host or user name")
    return found


def same_analysis(original: Path, copy: Path) -> str | None:
    """None if the copy parses exactly as the original does, apart from the
    redacted boot fields; otherwise what differs."""
    boot_a, meta_a, trials_a, boots_a = analyze.parse_collect(original)
    boot_b, meta_b, trials_b, boots_b = analyze.parse_collect(copy)

    def scrub(fields):
        if fields is None:
            return None
        return {k: v for k, v in fields.items() if k not in REDACTED_FIELDS}

    if scrub(boot_a) != scrub(boot_b):
        return "boot line"
    if [scrub(x) for x in boots_a] != [scrub(x) for x in boots_b]:
        return "boot lines"
    if meta_a != meta_b:
        return "host meta"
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
    return None


# --- Driver -----------------------------------------------------------------


def make_copy(
    run: Path, dest: Path, home: str, host: str, also: tuple[str, ...] = ()
) -> int:
    """Write the copy; return how many board output files were checked.
    `also` holds further local names to remove (the user name, the computer's
    other names). Raises SystemExit, leaving no copy, on any failure."""
    run = run.resolve()
    home = home.rstrip("/")
    if len(home) < 2:
        raise SystemExit("--home must name a directory, not '' or '/'")
    if len(host) < 3:
        raise SystemExit("--host must be the host's name (3 characters or more)")
    for name in also:
        if len(name) < 3:
            raise SystemExit(
                f"local name {name!r} is too short to redact safely; "
                "pass --user or --also explicitly"
            )
    names = []
    for name, label in [(host, b"HOST")] + [(n, b"LOCAL") for n in also]:
        # As written, and as JSON writes it ("Someone\u2019s Mac").
        for form in {name, json.dumps(name)[1:-1]}:
            names.append((form.encode(), label))
    if run.is_symlink() or not (run / "meta.json").is_file():
        raise SystemExit(f"{run}: not a run directory (no meta.json)")
    if dest.exists() or dest.is_symlink():
        raise SystemExit(f"{dest} exists; refusing to overwrite it")
    if dest.resolve().is_relative_to(run):
        raise SystemExit(
            f"{dest} is inside the run; the copy would change the evidence"
        )

    macs, ids = harvest(run)
    redact = redactor(variants(macs, ids), home.encode(), names)

    # Build in a hidden staging directory beside dest and rename it into
    # place only after every check has passed: a copy interrupted half-way
    # (a signal, a full disk) never looks like a finished one.
    final = dest
    final.parent.mkdir(parents=True, exist_ok=True)
    dest = Path(tempfile.mkdtemp(prefix=".publish-incomplete-", dir=final.parent))
    try:
        report, collect_files = [], []
        # The controls' digests that redaction changed, old to new, for the
        # copy's meta.json. ("controls/" sorts before "meta.json".)
        resealed_controls: dict[bytes, bytes] = {}
        for path in sorted(run.rglob("*")):
            rel = path.relative_to(run)
            if path.is_symlink():
                raise SystemExit(f"{rel}: a symlink; refusing to follow it")
            if path.is_dir():
                continue
            if not published(rel):
                if rel.parts[0] in ("raw", "controls"):
                    raise SystemExit(
                        f"{rel}: unexpected file under {rel.parts[0]}/; "
                        "not dropping evidence silently"
                    )
                continue
            if not path.is_file():
                raise SystemExit(f"{rel}: not a regular file")
            data = path.read_bytes()
            target = dest / rel
            target.parent.mkdir(parents=True, exist_ok=True)
            is_collect = (
                rel.parts[0] in ("raw", "controls")
                and rel.suffix == ".txt"
                and not rel.name.startswith("footprint")
            )
            if is_collect:
                new, resealed = reseal(data, redact)
                collect_files.append(rel)
            else:
                new, resealed = redact(data), 0
            if rel.parts[0] == "controls" and new != data:
                before, after = (
                    hashlib.sha256(d).hexdigest().encode() for d in (data, new)
                )
                resealed_controls[before] = after
            # Only a digest that named the original file is replaced, so a
            # record that never matched still does not.
            if rel.as_posix() == "meta.json":
                for before, after in resealed_controls.items():
                    new = new.replace(before, after)
            target.write_bytes(new)
            if new != data:
                note = (
                    f"redacted; {resealed} chunk(s) sealed again"
                    if is_collect
                    else "redacted"
                )
                report.append(f"| `{rel}` | {note} |")
        if not collect_files:
            raise SystemExit(f"{run}: no board output under raw/ to publish")

        for rel in collect_files:
            diff = same_analysis(run / rel, dest / rel)
            if diff is not None:
                raise SystemExit(f"{rel}: the copy parses differently ({diff})")

        (dest / "REDACTIONS.md").write_text(
            "# Redactions\n\n"
            "Made by `publish_copy.py`. Board MAC addresses and unique IDs, USB "
            "and debug-bridge serial numbers, device paths, the host's home "
            "directory and its name are replaced (see the script's header). "
            "Chunks that verified before redaction are sealed again over their "
            "redacted bytes; the script checked that this copy parses exactly as "
            "the original on every trial, event and verdict. Not published: "
            "`bench.log` (host tool output) and `build/` (image hashes are in "
            "`environment.txt`).\n\n"
            "| File | Change |\n| --- | --- |\n" + "\n".join(report) + "\n"
        )

        for path in dest.rglob("*"):
            rel = path.relative_to(dest)
            for what in leaks(str(rel).encode(), macs, ids, home.encode(), names):
                raise SystemExit(f"{rel}: its name contains {what}")
            if path.is_file():
                for what in leaks(path.read_bytes(), macs, ids, home.encode(), names):
                    raise SystemExit(f"{rel}: contains {what}")
        if final.exists() or final.is_symlink():
            raise SystemExit(f"{final} appeared while copying; refusing to replace it")
        os.rename(dest, final)
    except BaseException:
        try:
            shutil.rmtree(dest)
        except FileNotFoundError:
            pass
        except OSError as error:
            raise SystemExit(
                f"the copy failed, and its staging directory {dest} could not be "
                f"removed ({error}); delete it by hand"
            ) from error
        raise
    return len(collect_files)


def macos_names() -> list[str]:
    """The Mac's ComputerName and LocalHostName, which can differ from
    gethostname(). Empty elsewhere."""
    if sys.platform != "darwin":
        return []
    names = []
    for key in ("ComputerName", "LocalHostName"):
        result = subprocess.run(
            ["/usr/sbin/scutil", "--get", key],
            capture_output=True,
            text=True,
            check=False,
        )
        if result.returncode != 0 or not result.stdout.strip():
            raise SystemExit(
                f"scutil could not read the {key}; pass the Mac's names with "
                "--also so they can be removed"
            )
        names.append(result.stdout.strip())
    return names


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("run", type=Path)
    ap.add_argument("dest", type=Path)
    ap.add_argument("--home", default=os.path.expanduser("~"))
    ap.add_argument("--host", default=socket.gethostname().split(".")[0])
    ap.add_argument("--user", default=getpass.getuser())
    ap.add_argument(
        "--also",
        action="append",
        default=None,
        help="another local name to remove, on top of the user name and (on "
        "macOS) the ComputerName and LocalHostName",
    )
    a = ap.parse_args()
    also = [a.user] + macos_names() + (a.also or [])
    # An empty or short name is kept here so make_copy refuses it.
    also = tuple(dict.fromkeys(n for n in also if n.lower() != a.host.lower()))
    n = make_copy(a.run, a.dest, a.home, a.host, also)
    print(f"wrote {a.dest} ({n} board output files checked)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
