"""Run the session adapter without device nodes, radios, OS APIs or a child process."""

import unittest
from collections import deque
from contextlib import contextmanager
from zlib import crc32

from delivery_queue import CompletionUnknown, Receipt, Target, Unavailable
from physical_delivery import PhysicalProvider

ESP32 = Target("fixture-esp32", "esp32-devkit-v1")
READY = f"READY {ESP32.unit} {ESP32.profile} 12345678 7"
MODULE = b"BVM1"
ACK = f"RECEIPT 7 {len(MODULE)} {crc32(MODULE):08x}"


class FakeClient:
    def __init__(self, replies):
        self.replies = deque(replies)
        self.sent = []

    def send(self, line):
        self.sent.append(line)

    def receive(self, timeout):
        reply = self.replies.popleft()
        if isinstance(reply, Exception):
            raise reply
        return reply


class FakeOs:
    def __init__(self, client):
        self.client = client
        self.usb_addresses = set()
        self.opened = []
        self.closed = 0
        self.permission_denied = False

    def usb_present(self, address):
        return address in self.usb_addresses

    @contextmanager
    def open_client(self, route, address):
        self.opened.append((route, address))
        if self.permission_denied:
            raise PermissionError("Bluetooth permission denied by host")
        try:
            yield self.client
        finally:
            self.closed += 1


class HostProviderTests(unittest.TestCase):
    def test_platform_specific_endpoints_share_a_logical_session(self):
        for address in ("COM7", "/dev/ttyUSB1", "/dev/cu.usbserial-test"):
            with self.subTest(address=address):
                host = FakeOs(FakeClient([READY, ACK]))
                host.usb_addresses.add(address)
                with PhysicalProvider(host, "usb", address).open_for_load(
                    ESP32
                ) as session:
                    self.assertEqual(session.peer, ESP32)
                    self.assertEqual(
                        session.load(7, MODULE), Receipt(7, len(MODULE), crc32(MODULE))
                    )
                self.assertEqual(host.client.sent, [f"LOAD 7 {MODULE.hex()}"])
                self.assertEqual(host.opened, [("usb", address)])
                self.assertEqual(host.closed, 1)

    def test_absent_port_can_return_with_a_different_address(self):
        host = FakeOs(FakeClient([READY]))
        with self.assertRaises(Unavailable):
            with PhysicalProvider(host, "usb", "COM7").open_for_load(ESP32):
                self.fail("absent USB port must not open")
        self.assertEqual(host.opened, [])
        host.usb_addresses.add("COM12")
        with PhysicalProvider(host, "usb", "COM12").open_for_load(ESP32) as session:
            self.assertEqual(session.peer, ESP32)
        self.assertEqual(host.client.sent, [])

    def test_host_denial_and_post_send_disconnect_have_distinct_outcomes(self):
        host = FakeOs(FakeClient([READY, EOFError("disconnected")]))
        host.permission_denied = True
        provider = PhysicalProvider(host, "ble", ESP32.unit)
        with self.assertRaises(PermissionError):
            with provider.open_for_load(ESP32):
                self.fail("denied Bluetooth access must not open")
        self.assertEqual(host.client.sent, [])
        host.permission_denied = False
        with provider.open_for_load(ESP32) as session:
            with self.assertRaises(CompletionUnknown):
                session.load(7, MODULE)
        self.assertEqual(host.closed, 1)
        self.assertEqual(host.client.sent, [f"LOAD 7 {MODULE.hex()}"])


if __name__ == "__main__":
    unittest.main()
