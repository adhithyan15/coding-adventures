"""placement.py on made-up objdump output.

python3 test_placement.py
"""

from __future__ import annotations

import contextlib
import io
import subprocess
import unittest

import placement

ESP32 = """
400d9f30 g     F .flash.text	00000a10 luaV_execute
40081234 l     F .iram0.text	00000100 run_code_slice_with_const_pool
3ffb0000 l     O .dram0.data	00000004 luaV_execute_count
400d0100 l     F .flash.text	00000100 vm_exec.constprop.0
"""


class Placement(unittest.TestCase):
    def test_a_function_is_named_with_its_section_and_memory(self):
        found = placement.find(ESP32, "esp32", "^luaV_execute$")
        self.assertEqual(
            placement.lines(found),
            [
                "dispatch_symbol=luaV_execute",
                "dispatch_address=0x400d9f30",
                "dispatch_section=.flash.text",
                "dispatch_region=flash",
            ],
        )

    def test_iram_and_clones_and_mixed(self):
        iram = placement.find(ESP32, "esp32", "run_code_slice")
        self.assertIn("dispatch_region=iram", placement.lines(iram))
        clone = placement.find(ESP32, "esp32", r"^vm_exec(\..*)?$")
        self.assertEqual(clone[0][0], "vm_exec.constprop.0")
        both = placement.find(ESP32, "esp32", "luaV_execute$|run_code_slice")
        self.assertIn("dispatch_region=mixed", placement.lines(both))

    def test_each_board_knows_its_own_memories(self):
        line = "10001000 g     F .text	00000100 f\n20000100 g     F .data	00000100 g\n"
        self.assertEqual(
            [f[3] for f in placement.find(line, "pico", "^[fg]$")], ["flash", "ram"]
        )
        uno = "00004100 g     F .text	00000100 f\n"
        self.assertEqual(placement.find(uno, "uno_r4", "f")[0][3], "flash")

    def test_a_linker_veneer_is_not_the_function(self):
        symbols = (
            "1000a19c g     F .text\t00000010 __Thumbv6MABSLongThunk_run_code_slice\n"
            "20000000 g     F .data\t00000400 run_code_slice\n"
        )
        found = placement.find(symbols, "pico", "run_code_slice")
        self.assertEqual([f[3] for f in found], ["ram"])

    def test_nothing_is_guessed(self):
        with self.assertRaisesRegex(ValueError, "no function"):
            placement.find(ESP32, "esp32", "^vm_loop$")
        # A data symbol is not a function.
        with self.assertRaisesRegex(ValueError, "no function"):
            placement.find(ESP32, "esp32", "luaV_execute_count")
        with self.assertRaisesRegex(ValueError, "no code memory"):
            placement.find("90000000 g     F .x	00000100 f\n", "esp32", "f")

    def test_main_fails_when_objdump_does(self):
        def fake(command, **_):
            return subprocess.CompletedProcess(command, 1, "", "no such file")

        with contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(
                placement.main(["p", "od", "x.elf", "esp32", "f"], fake), 1
            )
            self.assertEqual(placement.main(["p", "od", "x.elf", "nope", "f"], fake), 2)


if __name__ == "__main__":
    unittest.main()
