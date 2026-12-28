"""BVM21: derive an Arduino UNO R4 WiFi board for MicroPython's renesas-ra
port from its EK_RA4M1 board (the same RA4M1 chip).

    python3 uno_r4_board.py <copy-of-EK_RA4M1-board-dir>

MicroPython has no UNO R4 board, so this is an unofficial port, and every
difference from EK_RA4M1 is listed here, applied as an exact text
replacement that must match exactly once (or the build stops):

| What            | EK_RA4M1                    | UNO R4 WiFi                          |
| --------------- | --------------------------- | ------------------------------------ |
| CPU clock       | 12 MHz crystal, PLL to 48   | HOCO at 48 MHz (no main crystal)     |
| REPL            | SCI0 on P411/P410           | SCI9 on P109/P110, to the USB bridge |
| SCI interrupts  | slots 0-3 serve SCI0        | the same slots serve SCI9            |
| Image           | at 0x0000                   | at 0x4000, after Arduino's bootloader |
| LED             | P106 (the Uno's D4)         | P102 (the Uno's D13, its LED)        |
| User switch     | P105                        | none (P105 is the Uno's D3)          |
| RTC clock       | sub-clock crystal           | LOCO                                 |
| Interrupts      | unmasked at reset           | unmasked at early init: the Arduino  |
|                 |                             | bootloader hands over with them masked |
| Thumb emitter   | off, to save flash          | on: @native and @viper are measured  |
| Built-in modules| as the port sets them       | nine unused ones left out (LEVEL)    |
| Frozen modules  | an SD card driver           | none                                 |
| ROM filesystem  | a 12 KB region (unused)     | none: the image ends at 0x37000      |
| GC heap         | 18,816 bytes                | 12,800: the bench's 6.3 KB trace     |
|                 |                             | buffer (528 events, as in BVM20)      |

The interpreter is configured as on the ESP32 and Pico (the
EXTRA_FEATURES level, computed goto): only modules the workloads do not
import are left out.

The clock settings are those of the Arduino core's own FSP configuration
for this board (variants/UNOWIFIR4, bsp_clock_cfg.h), except that the
PLL's source is disabled (see main()).
"""

from __future__ import annotations

import sys
from pathlib import Path

# Fewer built-in modules; the interpreter's speed options kept as at the
# port's default level.
# The Arduino bootloader jumps to the image with interrupts masked; the
# port expects the reset state (none masked), and without SysTick it waits
# forever in its first delay (found over SWD: SysTick pending, never taken).
EARLY_INIT = (
    "// BVM21: undo the Arduino bootloader's interrupt mask (after ra_init).\n"
    "#define MICROPY_BOARD_EARLY_INIT() \\\n"
    '    do { __asm volatile ("msr basepri, %0\\n cpsie i" :: "r" (0) : "memory"); } while (0)\n'
)
LEVEL = (
    "// BVM21: built-in modules the workloads do not import are left out,\n"
    "// to fit in the flash the bootloader leaves. The interpreter itself is\n"
    "// configured as on the other boards (the EXTRA_FEATURES level).\n"
    "#define MICROPY_PY_FRAMEBUF         (0)\n"
    "#define MICROPY_PY_DEFLATE          (0)\n"
    "#define MICROPY_PY_RE               (0)\n"
    "#define MICROPY_PY_UCTYPES          (0)\n"
    "#define MICROPY_PY_JSON             (0)\n"
    "#define MICROPY_PY_HASHLIB          (0)\n"
    "#define MICROPY_PY_CRYPTOLIB        (0)\n"
    "#define MICROPY_PY_BINASCII         (0)\n"
    "#define MICROPY_PY_ASYNCIO          (0)\n"
    "#define MICROPY_PY_RANDOM           (0)\n"
)


def edit(path: Path, *pairs: tuple[str, str]) -> None:
    text = path.read_text()
    for old, new in pairs:
        count = text.count(old)
        if count != 1:
            raise SystemExit(f"{path.name}: expected one {old!r}, found {count}")
        text = text.replace(old, new)
    path.write_text(text)


def main(board: Path) -> None:
    edit(
        board / "mpconfigboard.h",
        ('"EK-RA4M1"', '"Arduino UNO R4 WiFi (BVM21, unofficial)"'),
        (
            "#define MICROPY_EMIT_THUMB          (0)",
            "#define MICROPY_EMIT_THUMB          (1)",
        ),
        (
            "#define MICROPY_HW_RTC_SOURCE       (0)",
            "#define MICROPY_HW_RTC_SOURCE       (1)",
        ),
        (
            "#define MICROPY_HW_UART0_TX         (pin_P411) // REPL",
            "#define MICROPY_HW_UART9_TX         (pin_P109) // REPL, to the USB bridge",
        ),
        (
            "#define MICROPY_HW_UART0_RX         (pin_P410) // REPL",
            "#define MICROPY_HW_UART9_RX         (pin_P110) // REPL, to the USB bridge",
        ),
        (
            "#define MICROPY_HW_UART_REPL        HW_UART_0",
            "#define MICROPY_HW_UART_REPL        HW_UART_9",
        ),
        (
            "#define MICROPY_HW_HAS_SWITCH       (1)",
            "#define MICROPY_HW_HAS_SWITCH       (0)",
        ),
        (
            "#define MICROPY_HW_LED1             (pin_P106)",
            "#define MICROPY_HW_LED1             (pin_P102)",
        ),
        (
            "// module config\n",
            "// module config\n" + LEVEL + EARLY_INIT,
        ),
    )
    edit(
        board / "ra_cfg" / "fsp_cfg" / "bsp" / "bsp_cfg.h",
        ("#define BSP_CFG_HEAP_BYTES (0x4980)", "#define BSP_CFG_HEAP_BYTES (0x3200)"),
    )
    # The four interrupt slots EK_RA4M1 gives SCI0 now serve SCI9: the
    # driver (ra/ra_sci.c) enables a channel when VECTOR_NUMBER_SCIn_* is
    # defined, and the slot's event selects the peripheral.
    pairs = []
    for irq in ("RXI", "TXI", "TEI", "ERI"):
        pairs.append(
            (
                f"BSP_PRV_IELS_ENUM(EVENT_SCI0_{irq})",
                f"BSP_PRV_IELS_ENUM(EVENT_SCI9_{irq})",
            )
        )
    edit(board / "ra_gen" / "vector_data.c", *pairs)
    pairs = []
    for irq in ("RXI", "TXI", "TEI", "ERI"):
        pairs.append(
            (f"#define VECTOR_NUMBER_SCI0_{irq} ", f"#define VECTOR_NUMBER_SCI9_{irq} ")
        )
        pairs.append((f"#define SCI0_{irq}_IRQn ", f"#define SCI9_{irq}_IRQn "))
    edit(board / "ra_gen" / "vector_data.h", *pairs)
    edit(
        board / "ra_gen" / "bsp_clock_cfg.h",
        ("#define BSP_CFG_XTAL_HZ (12000000)", "#define BSP_CFG_XTAL_HZ (0)"),
        # Not just unused: this FSP (4.4.0) counts the PLL as in use whenever
        # its source is the main oscillator, then waits at boot for a crystal
        # the Uno does not have (found stuck in bsp_clock_init over SWD).
        (
            "#define BSP_CFG_PLL_SOURCE (BSP_CLOCKS_SOURCE_CLOCK_MAIN_OSC)",
            "#define BSP_CFG_PLL_SOURCE (BSP_CLOCKS_CLOCK_DISABLED)",
        ),
        ("#define BSP_CFG_HOCO_FREQUENCY (0)", "#define BSP_CFG_HOCO_FREQUENCY (4)"),
        (
            "#define BSP_CFG_CLOCK_SOURCE (BSP_CLOCKS_SOURCE_CLOCK_PLL)",
            "#define BSP_CFG_CLOCK_SOURCE (BSP_CLOCKS_SOURCE_CLOCK_HOCO)",
        ),
        (
            "#define BSP_CFG_UCK_SOURCE (BSP_CLOCKS_SOURCE_CLOCK_PLL)",
            "#define BSP_CFG_UCK_SOURCE (BSP_CLOCKS_SOURCE_CLOCK_HOCO)",
        ),
    )
    # The image goes after the bootloader's 16 KB and ends where the
    # filesystem starts, as on EK_RA4M1.
    ld = board / "uno_r4_wifi.ld"
    ld.write_text((board / "ra4m1_ek.ld").read_text())
    edit(
        ld,
        (
            "FLASH (rx)         : ORIGIN = 0x00000000, LENGTH = 0x00034000",
            "FLASH (rx)         : ORIGIN = 0x00004000, LENGTH = 0x00033000",
        ),
        # The ROM filesystem is compiled out (MICROPY_VFS_ROM is 0), so its
        # 12 KB go to the image; the region stays, empty, for its symbols.
        (
            "FLASH_ROMFS (r)    : ORIGIN = 0x00034000, LENGTH = 0x00003000",
            "FLASH_ROMFS (r)    : ORIGIN = 0x00037000, LENGTH = 0x00000000",
        ),
    )
    # No frozen modules (EK_RA4M1 freezes an SD card driver).
    (board / "manifest.py").write_text("# BVM21: nothing frozen.\n")
    edit(
        board / "mpconfigboard.mk",
        (
            "LD_FILES = boards/EK_RA4M1/ra4m1_ek.ld",
            "LD_FILES = $(BOARD_DIR)/uno_r4_wifi.ld",
        ),
        (
            "FROZEN_MANIFEST ?= boards/EK_RA4M1/manifest.py",
            "FROZEN_MANIFEST ?= $(BOARD_DIR)/manifest.py",
        ),
    )


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    main(Path(sys.argv[1]))
