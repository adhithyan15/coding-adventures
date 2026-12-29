#!/usr/bin/env python3
"""Tests for publish_copy.py, using the line shapes the real tools print.

Run: python3 test_publish_copy.py

Every identifier here is made up. Each test builds a small run directory in
a temporary folder: a sealed boot chunk and one sealed trace chunk per board
output file, plus the logs and records a real run has.
"""

from __future__ import annotations

import hashlib
import json
import shutil
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import analyze
import publish_copy

MAC = "02:00:aa:00:00:01"  # locally administered: no vendor
MAC_FLAT = MAC.replace(":", "")
UID = "00112233445566778899aabbccddeeff"
BRIDGE = "0000fakebridge1"  # OpenOCD "Serial# =" form
PORT_SERIAL = "FAKEPORT00001"  # the macOS port-name form of a USB serial
HOME = "/Users/someone"
HOST = "benchhost"


def sealed(lines: list[str]) -> str:
    body = "".join(line + "\n" for line in lines)
    return body + f"#SUM {analyze.fnv1a(body.encode())}\n"


def collect_file(boot_extra: str) -> str:
    boot = sealed(
        [f"#BVMBOOT board=esp32 mode=native wl=toggle cpu_hz=240000000 {boot_extra}"]
    )
    trace = sealed(
        ["#BVMTRACE status=0 kind=0 value=0", "1 2 1 100 120", "1 2 0 180 200"]
    )
    meta = "#HOSTMETA board=esp32 mode=native wl=toggle trials=1 baud=115200\n"
    return meta + boot + trace


def make_run(
    root: Path, boot_extra: str = f"mac={MAC_FLAT}", extra_files: dict | None = None
) -> Path:
    run = root / "run"
    (run / "raw").mkdir(parents=True)
    (run / "build").mkdir()
    (run / "raw" / "native-toggle.txt").write_text(collect_file(boot_extra))
    (run / "raw" / "footprint-native-toggle.txt").write_text("program_bytes=1000\n")
    (run / "meta.json").write_text(json.dumps({"board": "esp32", "status": "complete"}))
    (run / "environment.txt").write_text(
        f"## board\n#BVMBOOT board=esp32 {boot_extra}\nrustc=1.100.0\n"
    )
    (run / "summary.json").write_text(
        json.dumps({"cells": [{"boot": {"mac": MAC_FLAT, "uid": UID}}]})
    )
    (run / "summary.md").write_text("# BVM20 results\n")
    (run / "bench.log").write_text(
        f"Compiling firmware ({HOME}/src/repo)\n"
        f"Connected to ESP32 on /dev/cu.usbserial-0001:\n"
        f"MAC:                {MAC}\n"
        f"Info : CMSIS-DAP: Serial# = {BRIDGE}\n"
        f"New upload port: /dev/cu.usbmodem{PORT_SERIAL} (serial)\n"
        f"built on {HOST}.local\n"
    )
    (run / "build" / "image.bin").write_bytes(b"\x00" + HOME.encode())
    for name, text in (extra_files or {}).items():
        path = run / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
    return run


class PublishCopyTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def publish(self, run: Path) -> Path:
        dest = self.root / "copy"
        publish_copy.make_copy(run, dest, HOME, HOST)
        return dest

    def all_bytes(self, dest: Path) -> bytes:
        return b"".join(
            p.read_bytes() + str(p).encode() for p in dest.rglob("*") if p.is_file()
        )

    def test_a_clean_copy_has_no_identifier_and_parses_as_the_original(self):
        run = make_run(self.root, f"mac={MAC_FLAT} uid={UID}")
        dest = self.publish(run)
        data = self.all_bytes(dest).lower()
        for value in (
            MAC_FLAT,
            MAC,
            UID.lower(),
            BRIDGE.lower(),
            PORT_SERIAL.lower(),
            HOME.lower(),
            HOST,
        ):
            self.assertNotIn(value.encode(), data)
        self.assertIsNone(
            publish_copy.same_analysis(
                run / "raw/native-toggle.txt", dest / "raw/native-toggle.txt"
            )
        )
        boot, _, trials, _ = analyze.parse_collect(dest / "raw/native-toggle.txt")
        self.assertEqual(boot["mac"], "REDACTED")
        self.assertTrue(trials[0]["intact"])

    def test_controls_are_published_redacted_and_still_match_their_record(self):
        control = collect_file(f"mac={MAC_FLAT}")
        recorded = hashlib.sha256(control.encode()).hexdigest()
        for claimed in (recorded, "0" * 64):
            with self.subTest(claimed=claimed[:4]):
                meta = {
                    "board": "esp32",
                    "controls": {
                        "mix255": {"raw": "controls/c.txt", "sha256": claimed}
                    },
                }
                run = make_run(
                    self.root / claimed[:4],
                    extra_files={
                        "controls/c.txt": control,
                        "controls/mix255.py": "def f():\n    pass\n",
                        "meta.json": json.dumps(meta),
                    },
                )
                dest = self.root / claimed[:4] / "copy"
                publish_copy.make_copy(run, dest, HOME, HOST)
                copied = (dest / "controls" / "c.txt").read_bytes()
                self.assertNotIn(MAC_FLAT.encode(), copied)
                got = json.loads((dest / "meta.json").read_text())
                got = got["controls"]["mix255"]["sha256"]
                if claimed == recorded:
                    self.assertEqual(got, hashlib.sha256(copied).hexdigest())
                else:  # a record that never matched is not repaired
                    self.assertEqual(got, claimed)
                self.assertTrue((dest / "controls" / "mix255.py").exists())

    def test_an_unexpected_file_among_the_controls_stops_the_copy(self):
        run = make_run(self.root, extra_files={"controls/x.bin": "x"})
        with self.assertRaisesRegex(SystemExit, "unexpected file under controls/"):
            self.publish(run)

    def test_logs_and_build_output_are_not_published(self):
        dest = self.publish(make_run(self.root))
        self.assertFalse((dest / "bench.log").exists())
        self.assertFalse((dest / "build").exists())
        self.assertTrue((dest / "REDACTIONS.md").exists())

    def test_spellings_harvested_from_the_log_are_replaced_in_published_files(self):
        # The colon MAC, the bridge serial and the port serial appear only in
        # bench.log's shapes, then in a published file in other spellings.
        extra = {
            "PROVENANCE.md": f"board {MAC.upper()} bridge {BRIDGE.upper()} "
            f"port {PORT_SERIAL.lower()} dashed {MAC.replace(':', '-')}\n"
        }
        dest = self.publish(make_run(self.root, extra_files=extra))
        text = (dest / "PROVENANCE.md").read_text()
        self.assertEqual(text.count("REDACTED"), 4, text)

    def test_an_identifier_no_rule_harvested_still_stops_the_copy(self):
        # A MAC under a field name no harvest rule knows: the shape check
        # must catch it, and no copy may be left behind.
        run = make_run(
            self.root, extra_files={"PROVENANCE.md": "station 0a:1b:2c:3d:4e:5f\n"}
        )
        with self.assertRaises(SystemExit) as caught:
            self.publish(run)
        self.assertIn("MAC", str(caught.exception))
        self.assertFalse((self.root / "copy").exists())

    def test_an_unredacted_identifier_field_stops_the_copy(self):
        run = make_run(
            self.root,
            extra_files={"PROVENANCE.md": '{"serialNumber": "AB12"}\n'},
        )
        with self.assertRaises(SystemExit):
            self.publish(run)
        self.assertFalse((self.root / "copy").exists())

    def test_other_identifier_spellings_are_harvested_and_replaced(self):
        # Spellings a security review found passing an earlier version.
        lines = [
            "serial=FAKESER001",
            '{"serial": "FAKESER002"}',
            "USB Serial: FAKESER003",
            "iSerial    3 FAKESER004",
            "SN=FAKESER005",
            "ra4m1_uid=00112233445566778899aabbccddee00",
            "unique_id: 0011223344556677",
            "flashid: 8899aabbccddeeff",
            "MAC address: 0200aa000002",
        ]
        run = make_run(
            self.root, extra_files={"PROVENANCE.md": "\n".join(lines) + "\n"}
        )
        text = (self.publish(run) / "PROVENANCE.md").read_text()
        self.assertEqual(text.count("REDACTED"), len(lines), text)
        self.assertNotIn("FAKESER", text)

    def test_spellings_from_the_third_review_are_replaced(self):
        lines = [
            "ID_SERIAL_SHORT=FAKESER010",
            "{'serial_number': 'FAKESER011'}",
            "{'mac': '0200aa000009'}",
            "usb_sn=FAKESER012",
            "USB_SER=FAKESER013",
            "serial-number: FAKESER014",
            "unique-id: 0011223344556677",
            "mac-address: 02-00-aa-00-00-0a",
            '{\\"serial\\": \\"FAKESER015\\"}',
            "serial number FAKESER016",
            "mac=0200.aa00.000b",
        ]
        run = make_run(
            self.root, extra_files={"PROVENANCE.md": "\n".join(lines) + "\n"}
        )
        text = (self.publish(run) / "PROVENANCE.md").read_text()
        self.assertEqual(text.count("REDACTED"), len(lines), text)
        for gone in ("FAKESER", "0011223344556677", "aa00", "aa-00", "aa0000"):
            self.assertNotIn(gone, text)

    def test_grouped_values_are_replaced_whole(self):
        lines = [
            "uid=0123abcd-cafef00d-0badc0de-feedface",
            "uid: 0123abcd cafef00d 0badc0de feedface",
            "serial=FAKESER017.TAIL9999",
        ]
        run = make_run(
            self.root, extra_files={"PROVENANCE.md": "\n".join(lines) + "\n"}
        )
        text = (self.publish(run) / "PROVENANCE.md").read_text()
        self.assertEqual(text, "uid=REDACTED\nuid: REDACTED\nserial=REDACTED\n")

    def test_a_value_glued_to_redacted_stops_the_copy(self):
        for line in (
            "x=REDACTED-cafef00d",
            "note REDACTED.TAIL9999",
            "id REDACTED cafef00d",
        ):
            run = make_run(self.root, extra_files={"PROVENANCE.md": line + "\n"})
            with self.assertRaises(SystemExit, msg=line):
                self.publish(run)
            shutil.rmtree(run)

    def test_a_dotted_mac_stops_the_copy(self):
        run = make_run(
            self.root, extra_files={"PROVENANCE.md": "station 0200.aa00.000c\n"}
        )
        with self.assertRaises(SystemExit):
            self.publish(run)

    def test_the_bare_serial_of_a_usbmodem_port_is_replaced(self):
        # macOS appends an interface digit to the USB serial in the port name.
        run = make_run(
            self.root,
            extra_files={
                "PROVENANCE.md": "bridge FAKEPORT00002\n",
                "extra.log": "port /dev/cu.usbmodemFAKEPORT000021\n",
            },
        )
        self.assertEqual(
            (self.publish(run) / "PROVENANCE.md").read_text(), "bridge REDACTED\n"
        )

    def test_a_windows_home_path_stops_the_copy(self):
        run = make_run(
            self.root, extra_files={"PROVENANCE.md": "C:\\Users\\someone\\bench\n"}
        )
        with self.assertRaises(SystemExit):
            self.publish(run)

    def test_a_json_escaped_computer_name_is_replaced(self):
        name = "Someone\u2019s Bench Mac"
        run = make_run(
            self.root,
            extra_files={"summary.json": '{"host": "Someone\\u2019s Bench Mac"}'},
        )
        dest = self.root / "copy"
        publish_copy.make_copy(run, dest, HOME, HOST, (name,))
        self.assertEqual((dest / "summary.json").read_text(), '{"host": "LOCAL"}')

    def test_a_failed_copy_leaves_no_staging_directory(self):
        run = make_run(
            self.root, extra_files={"PROVENANCE.md": "station 0a:1b:2c:3d:4e:5f\n"}
        )
        with self.assertRaises(SystemExit):
            self.publish(run)
        self.assertEqual(
            [p.name for p in self.root.iterdir() if p.name.startswith(".publish")], []
        )

    def test_an_email_address_stops_the_copy(self):
        run = make_run(
            self.root, extra_files={"PROVENANCE.md": "by someone@example.org\n"}
        )
        with self.assertRaises(SystemExit):
            self.publish(run)

    def test_the_user_and_computer_names_are_replaced(self):
        run = make_run(
            self.root,
            extra_files={"PROVENANCE.md": "user someuser on Someone's Bench Mac\n"},
        )
        dest = self.root / "copy"
        publish_copy.make_copy(
            run, dest, HOME, HOST, ("someuser", "Someone's Bench Mac")
        )
        self.assertEqual((dest / "PROVENANCE.md").read_text(), "user LOCAL on LOCAL\n")

    def test_a_too_short_local_name_is_refused(self):
        with self.assertRaises(SystemExit):
            publish_copy.make_copy(
                make_run(self.root), self.root / "copy", HOME, HOST, ("ab",)
            )

    def test_a_device_path_in_a_published_file_stops_the_copy(self):
        run = make_run(self.root, extra_files={"PROVENANCE.md": "port /dev/ttyACM0\n"})
        with self.assertRaises(SystemExit):
            self.publish(run)

    def test_an_identifier_in_a_file_name_stops_the_copy(self):
        run = make_run(self.root, extra_files={f"raw/{MAC_FLAT}.txt": collect_file("")})
        with self.assertRaises(SystemExit) as caught:
            self.publish(run)
        self.assertIn("name", str(caught.exception))

    def test_the_host_name_in_another_case_is_replaced(self):
        dest = self.publish(
            make_run(self.root, extra_files={"PROVENANCE.md": f"on {HOST.upper()}\n"})
        )
        self.assertIn("HOST", (dest / "PROVENANCE.md").read_text())
        self.assertNotIn(HOST.upper(), (dest / "PROVENANCE.md").read_text())

    def test_a_chunk_that_was_already_corrupt_stays_corrupt(self):
        run = make_run(self.root)
        raw = run / "raw/native-toggle.txt"
        raw.write_text(raw.read_text().replace("1 2 0 180 200", "1 2 0 180 201"))
        dest = self.publish(run)
        _, _, trials, _ = analyze.parse_collect(dest / "raw/native-toggle.txt")
        self.assertFalse(trials[0]["intact"])

    def test_iteration_timings_are_published(self):
        run = make_run(
            self.root,
            extra_files={"raw/iterate-live.csv": "edit,seconds,ok\n0,0.017,1\n"},
        )
        dest = self.publish(run)
        self.assertEqual(
            (dest / "raw/iterate-live.csv").read_text(), "edit,seconds,ok\n0,0.017,1\n"
        )

    def test_an_unexpected_file_under_raw_is_refused_not_dropped(self):
        run = make_run(self.root, extra_files={"raw/scope-capture.bin": "x"})
        with self.assertRaises(SystemExit) as caught:
            self.publish(run)
        self.assertIn("unexpected", str(caught.exception))

    def test_a_symlinked_raw_directory_is_refused(self):
        run = make_run(self.root)
        elsewhere = self.root / "elsewhere"
        (run / "raw").rename(elsewhere)
        (run / "raw").symlink_to(elsewhere)
        with self.assertRaises(SystemExit):
            self.publish(run)
        self.assertFalse((self.root / "copy").exists())

    def test_a_run_with_no_board_output_is_refused(self):
        run = make_run(self.root)
        (run / "raw/native-toggle.txt").unlink()
        with self.assertRaises(SystemExit):
            self.publish(run)

    def test_a_destination_inside_the_run_is_refused(self):
        run = make_run(self.root)
        with self.assertRaises(SystemExit):
            publish_copy.make_copy(run, run / "copy", HOME, HOST)
        self.assertFalse((run / "copy").exists())

    def test_disabled_home_or_host_is_refused(self):
        run = make_run(self.root)
        for home, host in (("/", HOST), ("", HOST), (HOME, "ab")):
            with self.assertRaises(SystemExit):
                publish_copy.make_copy(run, self.root / "copy", home, host)

    def test_a_trailing_slash_on_home_still_redacts_bare_home_paths(self):
        run = make_run(self.root, extra_files={"PROVENANCE.md": f"built in {HOME}\n"})
        dest = self.root / "copy"
        publish_copy.make_copy(run, dest, HOME + "/", HOST)
        self.assertEqual((dest / "PROVENANCE.md").read_text(), "built in ~\n")


if __name__ == "__main__":
    unittest.main()
