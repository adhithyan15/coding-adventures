//! # Releasing the Uno R4 WiFi's PWM, DAC and buses
//!
//! BVM22 ("Run-time faults and release") asks every release to return what
//! it names to the safe state, and treats a release that fails as a resource
//! still driven: the runtime keeps it recorded and refuses every run until a
//! release succeeds. So a release that can never succeed is not a small bug.
//! It locks the board until a power cycle.
//!
//! That is what happened here before this module. The C++ bridge
//! (`uno_r4_wifi_pwm_bridge.cpp`) keeps its own Arduino pin table, holding
//! only the header (D0 to D19), and its `release_pin` answers false for any
//! pin beyond it. Two releases handed it pins beyond it:
//!
//! | release            | pins       | why they are not in the bridge's table |
//! |--------------------|------------|-----------------------------------------|
//! | `close_uart(0)`    | D22, D23   | the WiFi's Serial1 (P109, P110)         |
//! | `close_i2c(1)`     | D26, D27   | the Qwiic bus, Wire1 (P400, P401)       |
//!
//! The fix is per row. Serial1 is configured by this firmware's own register
//! writes (`board-vm-uno-r4-uart`), so it is released by the same registers,
//! not through the table. Wire1 could never have worked: the Arduino core's
//! `TwoWire::cfg_pins` refuses a pin index at or beyond `PINS_COUNT`, which
//! is this table's length, so `Wire1.begin()` never configures anything.
//! Opening the Qwiic bus is now refused, and closing it has nothing to undo.
//!
//! This module is the policy, written against [`UnoR4WifiReleasePort`], a
//! narrow trait over the bridge's release entry points and the Serial1
//! release. The board's backend implements the trait with the real bridge;
//! the tests implement it with a model of the bridge that answers false for
//! a pin beyond the table, as the C++ does, and check that no release ever
//! reaches one. The C++ checks its own tables at compile time
//! (`static_assert`s after its pin table), and the tests here read the C++
//! source to keep its tables and [`UNO_R4_WIFI_BRIDGE_PIN_COUNT`] equal.

use board_vm_runtime::HalError;
use board_vm_uno_r4::{
    UNO_R4_HEADER_I2C_BUS, UNO_R4_HEADER_SPI_BUS, UNO_R4_QWIIC_I2C_BUS,
    UNO_R4_WIFI_D22_D23_UART_BUS, UNO_R4_WIFI_HEADER_UART_BUS, UNO_R4_WIFI_MODULE_UART_BUS,
};

/// The length of the C++ bridge's pin table (`g_pin_cfg`): D0 to D19. A pin
/// at or beyond it cannot be configured or released through the bridge.
pub const UNO_R4_WIFI_BRIDGE_PIN_COUNT: u8 = 20;

/// The release operations the WiFi backend needs, and nothing else. Each
/// answers `true` only when every pin involved is back in the safe state.
pub trait UnoR4WifiReleasePort {
    /// The bridge's `board_vm_uno_r4_pwm_release`: stop the pin's PWM and
    /// undrive it.
    fn pwm_release(&mut self, pin: u8) -> bool;
    /// The bridge's `board_vm_uno_r4_dac_release`: stop and close the DAC
    /// and undrive its pin.
    fn dac_release(&mut self, pin: u8) -> bool;
    /// The bridge's `board_vm_uno_r4_i2c_close`: end the bus and undrive its
    /// SCL and SDA.
    fn i2c_close(&mut self, bus: u8) -> bool;
    /// The bridge's `board_vm_uno_r4_spi_close`: end the bus and undrive its
    /// pins and every chip select it drove.
    fn spi_close(&mut self, bus: u8) -> bool;
    /// Stop SCI9 and undrive D22 and D23, by register (they are not in the
    /// bridge's table).
    fn serial1_release(&mut self) -> bool;
}

fn released(ok: bool) -> Result<(), HalError> {
    if ok {
        Ok(())
    } else {
        Err(HalError::BoardFault)
    }
}

/// Which I2C buses this backend can open: only the header bus.
pub fn open_i2c(bus: u8) -> Result<(), HalError> {
    match bus {
        b if b == UNO_R4_HEADER_I2C_BUS.bus => Ok(()),
        // Listed for the board, but outside the bridge's pin table, so the
        // core cannot configure it (see the module comment).
        b if b == UNO_R4_QWIIC_I2C_BUS.bus => Err(HalError::UnsupportedMode),
        _ => Err(HalError::InvalidPin),
    }
}

/// Which UART buses this backend can open: only Serial1 (D22, D23).
pub fn open_uart(bus: u8) -> Result<(), HalError> {
    match bus {
        b if b == UNO_R4_WIFI_D22_D23_UART_BUS.bus => Ok(()),
        b if b == UNO_R4_WIFI_HEADER_UART_BUS.bus || b == UNO_R4_WIFI_MODULE_UART_BUS.bus => {
            Err(HalError::UnsupportedMode)
        }
        _ => Err(HalError::InvalidPin),
    }
}

pub fn release_pwm(port: &mut impl UnoR4WifiReleasePort, pin: u8) -> Result<(), HalError> {
    released(port.pwm_release(pin))
}

pub fn release_dac(port: &mut impl UnoR4WifiReleasePort, pin: u8) -> Result<(), HalError> {
    released(port.dac_release(pin))
}

/// The header bus goes to the bridge. The Qwiic bus was never opened
/// ([`open_i2c`] refuses it), so there is nothing to undo.
pub fn close_i2c(port: &mut impl UnoR4WifiReleasePort, bus: u8) -> Result<(), HalError> {
    match bus {
        b if b == UNO_R4_HEADER_I2C_BUS.bus => released(port.i2c_close(b)),
        b if b == UNO_R4_QWIIC_I2C_BUS.bus => Ok(()),
        _ => Err(HalError::InvalidPin),
    }
}

pub fn close_spi(port: &mut impl UnoR4WifiReleasePort, bus: u8) -> Result<(), HalError> {
    match bus {
        b if b == UNO_R4_HEADER_SPI_BUS.bus => released(port.spi_close(b)),
        _ => Err(HalError::InvalidPin),
    }
}

/// Serial1 is released by register. The header UART and the module UART
/// were never opened ([`open_uart`] refuses them): the header pins are
/// released as GPIO, and the module link is left alone.
pub fn close_uart(port: &mut impl UnoR4WifiReleasePort, bus: u8) -> Result<(), HalError> {
    match bus {
        b if b == UNO_R4_WIFI_D22_D23_UART_BUS.bus => released(port.serial1_release()),
        b if b == UNO_R4_WIFI_HEADER_UART_BUS.bus || b == UNO_R4_WIFI_MODULE_UART_BUS.bus => Ok(()),
        _ => Err(HalError::InvalidPin),
    }
}

#[cfg(test)]
mod tests {
    //! The bridge model mirrors the C++: the same tables, and `release_pin`
    //! answering false beyond the pin table. The source-reading tests keep
    //! the model's tables equal to the C++ ones.

    extern crate std;

    use super::*;
    use board_vm_uno_r4::{
        UNO_R4_CAN_BUSES, UNO_R4_DIGITAL_PINS, UNO_R4_WIFI_I2C_BUSES, UNO_R4_WIFI_UART_BUSES,
    };
    use std::string::String;
    use std::vec::Vec;

    const BRIDGE_SOURCE: &str = include_str!("uno_r4_wifi_pwm_bridge.cpp");

    // The model's copies of the C++ tables.
    const MODEL_PWM_PINS: [u8; 6] = [3, 5, 6, 9, 10, 11];
    const MODEL_DAC_PIN: u8 = 14;
    const MODEL_HEADER_SPI_PINS: [u8; 3] = [13, 11, 12];
    /// (bus, SCL, SDA): the header bus only.
    const MODEL_I2C_SLOTS: [(u8, u8, u8); 1] = [(0, 19, 18)];

    #[derive(Default)]
    struct BridgeModel {
        /// Every pin handed to the C++ `release_pin`, in order.
        release_pin_calls: Vec<u8>,
        serial1_releases: u32,
    }

    impl BridgeModel {
        /// The C++ `release_pin`: false for a pin beyond the table.
        fn release_pin(&mut self, pin: u8) -> bool {
            self.release_pin_calls.push(pin);
            pin < UNO_R4_WIFI_BRIDGE_PIN_COUNT
        }
    }

    impl UnoR4WifiReleasePort for BridgeModel {
        fn pwm_release(&mut self, pin: u8) -> bool {
            MODEL_PWM_PINS.contains(&pin) && self.release_pin(pin)
        }
        fn dac_release(&mut self, pin: u8) -> bool {
            pin == MODEL_DAC_PIN && self.release_pin(pin)
        }
        fn i2c_close(&mut self, bus: u8) -> bool {
            match MODEL_I2C_SLOTS.iter().find(|slot| slot.0 == bus) {
                Some(&(_, scl, sda)) => {
                    let scl = self.release_pin(scl);
                    let sda = self.release_pin(sda);
                    scl && sda
                }
                None => false,
            }
        }
        fn spi_close(&mut self, bus: u8) -> bool {
            if bus != 0 {
                return false;
            }
            // Like the C++: every pin is tried, even after one fails.
            let mut all = true;
            for pin in MODEL_HEADER_SPI_PINS {
                all &= self.release_pin(pin);
            }
            all
        }
        fn serial1_release(&mut self) -> bool {
            self.serial1_releases += 1;
            true
        }
    }

    /// Every release the board can ask for on the WiFi (every PWM pin, the
    /// DAC, every listed bus) succeeds against the model, and no pin given
    /// to `release_pin` is beyond the table. Before the fix, Serial1 and
    /// the Qwiic bus both failed here.
    #[test]
    fn every_wifi_release_succeeds_and_stays_inside_the_bridge_table() {
        let mut bridge = BridgeModel::default();
        for descriptor in UNO_R4_DIGITAL_PINS.iter() {
            if descriptor.supports_pwm {
                assert_eq!(release_pwm(&mut bridge, descriptor.arduino_pin), Ok(()));
            }
            if descriptor.supports_dac {
                assert_eq!(release_dac(&mut bridge, descriptor.arduino_pin), Ok(()));
            }
        }
        for bus in UNO_R4_WIFI_I2C_BUSES.iter() {
            assert_eq!(close_i2c(&mut bridge, bus.bus), Ok(()), "{}", bus.name);
        }
        assert_eq!(close_spi(&mut bridge, UNO_R4_HEADER_SPI_BUS.bus), Ok(()));
        for bus in UNO_R4_WIFI_UART_BUSES.iter() {
            assert_eq!(close_uart(&mut bridge, bus.bus), Ok(()), "{}", bus.name);
        }
        assert!(!bridge.release_pin_calls.is_empty());
        for &pin in &bridge.release_pin_calls {
            assert!(pin < UNO_R4_WIFI_BRIDGE_PIN_COUNT, "release_pin({pin})");
        }
        assert_eq!(bridge.serial1_releases, 1);
        // The backend has no CAN (its CAN slot is `Absent`): the board
        // answers its close itself and it never reaches the bridge.
        assert_eq!(UNO_R4_CAN_BUSES.len(), 1);
    }

    /// The buses that cannot be opened are refused at open, so their close
    /// has nothing to undo; an unlisted bus is not a bus.
    #[test]
    fn only_the_buses_the_bridge_can_drive_open() {
        assert_eq!(open_i2c(0), Ok(()));
        assert_eq!(open_i2c(1), Err(HalError::UnsupportedMode));
        assert_eq!(open_i2c(2), Err(HalError::InvalidPin));
        assert_eq!(open_uart(0), Ok(()));
        assert_eq!(open_uart(1), Err(HalError::UnsupportedMode));
        assert_eq!(open_uart(2), Err(HalError::UnsupportedMode));
        assert_eq!(open_uart(3), Err(HalError::InvalidPin));

        let mut bridge = BridgeModel::default();
        assert_eq!(close_i2c(&mut bridge, 2), Err(HalError::InvalidPin));
        assert_eq!(close_spi(&mut bridge, 1), Err(HalError::InvalidPin));
        assert_eq!(close_uart(&mut bridge, 3), Err(HalError::InvalidPin));
        assert!(bridge.release_pin_calls.is_empty());
        assert_eq!(bridge.serial1_releases, 0);
    }

    /// A bridge answer of false is a failed release, never a silent Ok.
    #[test]
    fn a_bridge_that_cannot_release_is_a_board_fault() {
        let mut bridge = BridgeModel::default();
        assert_eq!(release_pwm(&mut bridge, 4), Err(HalError::BoardFault));
        assert_eq!(release_dac(&mut bridge, 15), Err(HalError::BoardFault));
    }

    // ## The model's tables are the C++ tables

    /// The text between `start` and the next `end`, after the one place
    /// `start` occurs.
    fn section(start: &str, end: &str) -> &'static str {
        let source: &'static str = BRIDGE_SOURCE;
        assert_eq!(source.matches(start).count(), 1, "{start}");
        let from = source.find(start).unwrap() + start.len();
        let length = source[from..].find(end).unwrap();
        &source[from..from + length]
    }

    fn numbers(text: &str) -> Vec<u8> {
        text.split(|c: char| !c.is_ascii_digit())
            .filter(|word| !word.is_empty())
            .map(|word| word.parse().unwrap())
            .collect()
    }

    #[test]
    fn the_cpp_pin_table_has_exactly_the_header_pins() {
        let table = section("const PinMuxCfg_t g_pin_cfg[] = {", "};");
        let entries = table.matches("{BSP_IO_PORT_").count();
        assert_eq!(entries, usize::from(UNO_R4_WIFI_BRIDGE_PIN_COUNT));
        assert!(BRIDGE_SOURCE.contains("constexpr unsigned int kBridgePinCount = 20;"));
        // The compile-time checks are there.
        for check in [
            "static_assert(sizeof(g_pin_cfg) / sizeof(g_pin_cfg[0]) == kBridgePinCount",
            "static_assert(all_in_table(kPwmPins)",
            "static_assert(all_in_table(kHeaderSpiPins)",
            "static_assert(kDacPin < kBridgePinCount",
            "static_assert(WIRE_SCL_PIN < kBridgePinCount && WIRE_SDA_PIN < kBridgePinCount",
        ] {
            assert!(BRIDGE_SOURCE.contains(check), "{check}");
        }
    }

    #[test]
    fn the_cpp_release_tables_match_the_model() {
        assert_eq!(
            numbers(section("constexpr uint8_t kPwmPins[] = {", "}")),
            MODEL_PWM_PINS
        );
        assert_eq!(
            numbers(section("constexpr uint8_t kDacPin = ", ";")),
            [MODEL_DAC_PIN]
        );
        assert_eq!(
            numbers(section("constexpr uint8_t kHeaderSpiPins[] = {", "}")),
            MODEL_HEADER_SPI_PINS
        );
        // One I2C slot, the header bus on the variant's WIRE pins (18 SDA,
        // 19 SCL in the descriptor crate), and no Wire1 slot.
        let slots: String = section("I2cSlot g_i2c_slots[] = {", "};").into();
        assert_eq!(slots.matches('{').count(), 2, "{slots}");
        assert!(slots.contains("{0, WIRE_SCL_PIN, WIRE_SDA_PIN"));
        assert!(!slots.contains("WIRE1"));
        assert_eq!(
            (UNO_R4_HEADER_I2C_BUS.scl_pin, UNO_R4_HEADER_I2C_BUS.sda_pin),
            (MODEL_I2C_SLOTS[0].1, MODEL_I2C_SLOTS[0].2)
        );
        // The PWM table is the descriptor crate's PWM pins.
        let descriptor_pwm: Vec<u8> = UNO_R4_DIGITAL_PINS
            .iter()
            .filter(|d| d.supports_pwm)
            .map(|d| d.arduino_pin)
            .collect();
        assert_eq!(descriptor_pwm, MODEL_PWM_PINS);
    }

    /// BVM22, "Unrecorded state": an ADC read leaves no pin analog-enabled.
    /// In the C++ read, once the pin is analog-enabled, nothing returns
    /// before `release_pin(pin)`: the body after the enable holds exactly one
    /// `return`, and it comes after the release and answers with it.
    #[test]
    fn an_adc_read_releases_its_pin_on_every_path() {
        let start = BRIDGE_SOURCE
            .find("extern \"C\" bool board_vm_uno_r4_adc_read(")
            .expect("the ADC read");
        let body = &BRIDGE_SOURCE[start..];
        let body = &body[..body.find("\n}\n").expect("its end")];
        let enable = body
            .find("IOPORT_CFG_ANALOG_ENABLE")
            .expect("the analog enable");
        let after = &body[enable..];
        let release = after.find("release_pin(pin)").expect("the release");
        assert_eq!(after.matches("return").count(), 1, "{after}");
        let answer = after.find("return").unwrap();
        assert!(answer > release, "{after}");
        assert!(after[answer..].contains("released"), "{after}");
    }
}
