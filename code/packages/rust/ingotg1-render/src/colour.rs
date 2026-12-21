//! # Pins to colour: the Tiny VGA mapping, and the 8-bit channels of the PPM
//!
//! The chip shows 6-bit colour `C = RRGGBB`, two bits per channel, so 64 colours (spec 5,
//! "Why 6-bit colour"). The Tiny Tapeout VGA pins carry those six bits in a fixed order that
//! interleaves the two bits of each channel with the sync wires (the "Tiny VGA" PMOD order):
//!
//! ```text
//!   uo_out bit   0    1    2    3       4    5    6    7
//!   pin name     R1   G1   B1   vsync_n  R0   G0   B0   hsync_n
//!   colour bit   c5   c3   c1   (sync)    c4   c2   c0   (sync)
//! ```
//!
//! So the two high bits of red are `c5` (R1) and `c4` (R0), and the blue pair is `c1` (B1) and
//! `c0` (B0). The table is the netlist's own [`ingotg1_netlist::UO_COLOUR_BIT`], not a copy, so
//! the renderer and the chip cannot disagree about the order.
//!
//! ## From the six bits to 8-bit channels
//!
//! A two-bit channel value `k` in `0..=3` becomes `k * 85` in `0..=255`, so the four levels are
//! `0, 85, 170, 255`. That gives a truth table for one channel:
//!
//! | bits (MSB first) | level `k` | 8-bit value |
//! |---|---:|---:|
//! | `00` | 0 | 0 |
//! | `01` | 1 | 85 |
//! | `10` | 2 | 170 |
//! | `11` | 3 | 255 |
//!
//! The colour `C` is then `(red, green, blue) = (C >> 4, (C >> 2) & 3, C & 3)` in those levels
//! (spec 8). Every other module uses this one function, so a pixel means the same thing in the
//! PPM, in the comparison and in the closed form.
//!
//! ```
//! use ingotg1_render::colour::{colour_of_pins, rgb};
//!
//! // Solid red of S1 is C = 48 = 0b11_00_00: R1 and R0 high, so the pins are bits 0 and 4.
//! assert_eq!(colour_of_pins(0b0001_0001), 48);
//! assert_eq!(rgb(48), [255, 0, 0]);
//! ```

use ingotg1_netlist::UO_COLOUR_BIT;

/// The six colour bits `RRGGBB` (`0..=63`) carried by a `uo_out` byte, by the Tiny VGA order.
pub fn colour_of_pins(uo: u8) -> u8 {
    let mut c = 0u8;
    for (pin, bit) in UO_COLOUR_BIT.iter().enumerate() {
        if let Some(bit) = bit {
            c |= ((uo >> pin) & 1) << bit;
        }
    }
    c
}

/// The 8-bit channel value of a two-bit level: `level * 85`.
pub fn channel(level: u8) -> u8 {
    (level & 3) * 85
}

/// The 8-bit `[red, green, blue]` of a six-bit colour `C` (`C` above 63 is masked to 6 bits).
pub fn rgb(c: u8) -> [u8; 3] {
    let c = c & 63;
    [channel(c >> 4), channel((c >> 2) & 3), channel(c & 3)]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every one of the 64 colours survives the pin round trip, and only those six pins carry
    /// colour: the two sync pins are ignored whatever their level.
    #[test]
    fn every_colour_round_trips_through_the_pins_and_sync_is_ignored() {
        for c in 0u8..64 {
            // Put the six colour bits on their pins, then set both sync pins both ways.
            let mut uo = 0u8;
            for (pin, bit) in UO_COLOUR_BIT.iter().enumerate() {
                if let Some(bit) = bit {
                    uo |= ((c >> bit) & 1) << pin;
                }
            }
            assert_eq!(colour_of_pins(uo), c);
            assert_eq!(
                colour_of_pins(uo | 0x88),
                c,
                "sync pins do not change colour"
            );
        }
    }

    /// The pin order of the Tiny VGA PMOD, written out by hand (not from the table).
    #[test]
    fn the_pin_order_is_the_tiny_vga_order() {
        assert_eq!(colour_of_pins(1 << 0), 1 << 5, "R1 is c5");
        assert_eq!(colour_of_pins(1 << 4), 1 << 4, "R0 is c4");
        assert_eq!(colour_of_pins(1 << 1), 1 << 3, "G1 is c3");
        assert_eq!(colour_of_pins(1 << 5), 1 << 2, "G0 is c2");
        assert_eq!(colour_of_pins(1 << 2), 1 << 1, "B1 is c1");
        assert_eq!(colour_of_pins(1 << 6), 1, "B0 is c0");
    }

    /// The channel truth table of the module doc, and the 64 colours' channel split.
    #[test]
    fn channels_are_two_bit_levels_times_85() {
        assert_eq!(
            (0..4).map(channel).collect::<Vec<_>>(),
            vec![0, 85, 170, 255]
        );
        assert_eq!(rgb(0), [0, 0, 0]);
        assert_eq!(rgb(63), [255, 255, 255]);
        assert_eq!(rgb(12), [0, 255, 0], "green is C >> 2 & 3 = 3");
        assert_eq!(rgb(3), [0, 0, 255], "blue is C & 3 = 3");
        assert_eq!(rgb(64 + 48), rgb(48), "only the low six bits are colour");
    }
}
